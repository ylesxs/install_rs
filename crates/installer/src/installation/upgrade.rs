//! Opt-in upgrades of Electron NSIS installations and their InstallRs successors.
use std::ffi::OsStr;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Component, Path, PathBuf, Prefix};

use install_rs_bundle::{MARKER, RECEIPT, Settings, UNINSTALLER_EXE, parse_config};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
use windows::Win32::System::Registry as reg;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_CommonStartup, FOLDERID_Desktop, FOLDERID_Programs,
    FOLDERID_PublicDesktop, FOLDERID_Startup, IsUserAnAdmin, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

use super::directory::{self, wide_path};
use super::integration::{IntegrationResult, Package, Registration, UNINSTALL_KEY, shell_path};
use crate::i18n::{self, tr};
use crate::ui::wizard::CompletionOption;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Scope {
    #[default]
    User,
    Machine64,
    Machine32,
}

impl Scope {
    pub(super) fn hive(self) -> reg::HKEY {
        match self {
            Self::User => reg::HKEY_CURRENT_USER,
            _ => reg::HKEY_LOCAL_MACHINE,
        }
    }

    pub(super) fn view(self) -> reg::REG_SAM_FLAGS {
        match self {
            Self::User => reg::REG_SAM_FLAGS::default(),
            Self::Machine64 => reg::KEY_WOW64_64KEY,
            Self::Machine32 => reg::KEY_WOW64_32KEY,
        }
    }

    pub(super) fn record(self) -> &'static str {
        match self {
            Self::User => "",
            Self::Machine64 => "install_scope=machine64\n",
            Self::Machine32 => "install_scope=machine32\n",
        }
    }

    pub(super) fn read(config: &str) -> io::Result<Self> {
        match parse_config(config)
            .get("install_scope")
            .map(String::as_str)
        {
            None => Ok(Self::User),
            Some("machine64") => Ok(Self::Machine64),
            Some("machine32") => Ok(Self::Machine32),
            Some(_) => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    pub(crate) fn elevate(self, image: &Path) -> IntegrationResult<bool> {
        // SAFETY: IsUserAnAdmin checks the current process token.
        if self == Self::User || unsafe { IsUserAnAdmin().as_bool() } {
            return Ok(false);
        }
        // Only relaunch this setup (or the installed uninstaller), never a registry command.
        let program = wide_path(&shell_path(image));
        // SAFETY: Both strings are terminated and remain valid until ShellExecute returns.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("runas"),
                PCWSTR(program.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if result.0 as isize <= 32 {
            return Err(tr("upgrade.admin").to_owned());
        }
        Ok(true)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Source {
    Nsis(String),
    InstallRs(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Previous {
    pub(super) scope: Scope,
    pub(crate) root: PathBuf,
    pub(super) source: Source,
}

fn mismatch() -> String {
    tr("registry.installation_mismatch").to_owned()
}

pub(super) fn regular(path: &Path, directory: bool) -> bool {
    path.symlink_metadata().is_ok_and(|meta| {
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
            && if directory {
                meta.is_dir()
            } else {
                meta.is_file()
            }
    })
}

fn nsis_uninstaller(
    root: &Path,
    executable: &str,
    command: &OsStr,
    scope: Scope,
) -> Option<String> {
    let command = command.to_str()?;
    let custom = root.join("uninst.exe");
    if command.eq_ignore_ascii_case(custom.to_str()?)
        || command.eq_ignore_ascii_case(&format!("\"{}\"", custom.display()))
    {
        return Some("uninst.exe".to_owned());
    }
    let name = format!("Uninstall {executable}");
    let mode = if scope == Scope::User {
        "/currentuser"
    } else {
        "/allusers"
    };
    let expected = format!("\"{}\" {mode}", root.join(&name).display());
    command.eq_ignore_ascii_case(&expected).then_some(name)
}

impl Previous {
    pub(super) fn same_folder(&self, path: &Path) -> bool {
        shell_path(&self.root)
            .as_os_str()
            .eq_ignore_ascii_case(shell_path(path))
    }

    // Show the proposed subfolder in the edit before the user starts an update.
    // A manually entered path always remains the exact destination.
    pub(crate) fn picked_directory(&self, mut path: PathBuf, install_folder: &str) -> PathBuf {
        if !self.same_folder(&path)
            && !path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(install_folder))
            && (path.file_name().is_none()
                || path
                    .read_dir()
                    .is_ok_and(|mut entries| matches!(entries.next(), Some(Ok(_)))))
        {
            path.push(install_folder);
        }
        path
    }

    // The edit contains the final directory. Resolve its existing prefix before
    // creating anything, so a junction cannot redirect the update into the source.
    pub(super) fn destination(&self, path: &Path) -> IntegrationResult<PathBuf> {
        let invalid = || tr("upgrade.location").to_owned();
        let resolved = directory::resolve(path).map_err(|e| e.message().to_owned())?;
        let path = shell_path(&resolved.path);
        let parent = &resolved.existing_parent;
        let canonical = shell_path(&parent.canonicalize().map_err(|_| invalid())?);
        if !matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
            || path.file_name().is_none()
            || !canonical
                .as_os_str()
                .eq_ignore_ascii_case(shell_path(parent))
            || !regular(parent, true)
        {
            return Err(invalid());
        }
        let mut target = canonical;
        if resolved.path != *parent {
            target.push(resolved.path.strip_prefix(parent).map_err(|_| invalid())?);
        }
        if target
            .file_name()
            .and_then(OsStr::to_str)
            .is_none_or(|name| name.trim() != name)
        {
            return Err(invalid());
        }
        if self.same_folder(&target) {
            return Ok(target);
        }
        let old = shell_path(&self.root);
        let contains =
            |a: &Path, b: &Path| b.ancestors().any(|p| p.as_os_str().eq_ignore_ascii_case(a));
        if contains(&old, &target) || contains(&target, &old) {
            return Err(invalid());
        }
        if resolved.path == *parent && !empty_directory(&target) {
            return Err(invalid());
        }
        Ok(target)
    }

    pub(crate) fn find(settings: &Settings) -> IntegrationResult<Option<Self>> {
        if !settings.upgrade_electron {
            return Ok(None);
        }
        let guid = settings.app_guid.as_deref().ok_or_else(mismatch)?;
        let mut found = None;
        for scope in [Scope::Machine64, Scope::Machine32, Scope::User] {
            let Some(key) = Registration::open(scope, &format!(r"{UNINSTALL_KEY}\{guid}"), false)?
            else {
                continue;
            };
            // Both WOW64 flags address the same hive on 32-bit Windows.
            if scope == Scope::Machine32 && found.is_some() && !is_64_bit_windows() {
                continue;
            }
            if found.is_some() {
                return Err(tr("upgrade.ambiguous").to_owned());
            }
            found = Some(Self::inspect(settings, scope, &key)?);
        }
        Ok(found)
    }

    fn inspect(settings: &Settings, scope: Scope, key: &Registration) -> IntegrationResult<Self> {
        let guid = settings.app_guid.as_deref().ok_or_else(mismatch)?;
        if key.get(w!("DisplayName"))?.as_deref() != Some(OsStr::new(&settings.product_name)) {
            return Err(mismatch());
        }
        let installed = key.get(w!("InstallRsReceipt"))?.is_some();
        let location = key.get(w!("InstallLocation"))?;
        let location = if installed {
            location.ok_or_else(mismatch)?
        } else {
            let legacy = Registration::open(scope, &format!(r"Software\{guid}"), false)?
                .ok_or_else(mismatch)?;
            let path = legacy.get(w!("InstallLocation"))?.ok_or_else(mismatch)?;
            if location.is_some_and(|other| !other.eq_ignore_ascii_case(&path)) {
                return Err(mismatch());
            }
            path
        };
        let root = PathBuf::from(location);
        if !matches!(root.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
            || root.file_name().is_none()
            || directory::validate(&root).is_err()
            || !regular(&root, true)
            || !shell_path(&root.canonicalize().map_err(|_| mismatch())?)
                .as_os_str()
                .eq_ignore_ascii_case(root.as_os_str())
        {
            return Err(mismatch());
        }
        let exe = settings.app_exe.as_deref().ok_or_else(mismatch)?;
        let source = if installed {
            let old = Package::read(&root)?;
            if old.receipt.scope != scope
                || old.receipt.settings.app_guid != settings.app_guid
                || old.receipt.settings.product_name != settings.product_name
                || !old
                    .receipt
                    .settings
                    .app_exe
                    .as_deref()
                    .is_some_and(|name| name.eq_ignore_ascii_case(exe))
                || key.get(w!("InstallRsId"))?.as_deref() != Some(OsStr::new(&old.id))
            {
                return Err(mismatch());
            }
            Source::InstallRs(old.id)
        } else {
            let command = key.get(w!("UninstallString"))?.ok_or_else(mismatch)?;
            let uninstaller = nsis_uninstaller(&root, exe, &command, scope).ok_or_else(mismatch)?;
            if !regular(&root.join(exe), false)
                || !regular(&root.join(&uninstaller), false)
                || !regular(&root.join("resources"), true)
                || !regular(&root.join("resources/app.asar"), false)
                || [RECEIPT, MARKER, UNINSTALLER_EXE]
                    .iter()
                    .any(|name| root.join(name).symlink_metadata().is_ok())
            {
                return Err(mismatch());
            }
            Source::Nsis(uninstaller)
        };
        Ok(Self {
            root,
            scope,
            source,
        })
    }

    pub(crate) fn elevate(&self, image: &Path) -> IntegrationResult<bool> {
        self.scope.elevate(image)
    }

    pub(super) fn open(&self, settings: &Settings) -> IntegrationResult<Registration> {
        let guid = settings.app_guid.as_deref().ok_or_else(mismatch)?;
        let key = Registration::open(self.scope, &format!(r"{UNINSTALL_KEY}\{guid}"), true)?
            .ok_or_else(mismatch)?;
        if Self::inspect(settings, self.scope, &key)? != *self {
            return Err(mismatch());
        }
        Ok(key)
    }
}

pub(super) fn empty_directory(path: &Path) -> bool {
    regular(path, true)
        && path.canonicalize().is_ok_and(|actual| {
            shell_path(&actual)
                .as_os_str()
                .eq_ignore_ascii_case(shell_path(path))
        })
        && path
            .read_dir()
            .is_ok_and(|mut entries| entries.next().is_none())
}

fn is_64_bit_windows() -> bool {
    cfg!(target_pointer_width = "64") || std::env::var_os("PROCESSOR_ARCHITEW6432").is_some()
}

// NSIS created direct shortcuts, unlike InstallRs links that launch via Uinstall.exe.
// Only manage a known name with the exact target and no additional arguments.
pub(super) fn direct_link(path: &Path, target: &Path, remove: bool) -> IntegrationResult<bool> {
    if !regular(path, false) || !Package::link_matches(path, target, None, "").unwrap_or(false) {
        return Ok(false);
    }
    if remove {
        std::fs::remove_file(path).map_err(|error| i18n::error("link.remove", error))?;
    }
    Ok(true)
}

pub(super) fn legacy_choice(
    package: &Package,
    option: CompletionOption,
    remove: bool,
) -> IntegrationResult<bool> {
    let settings = &package.receipt.settings;
    let name = &settings.product_name;
    let exe = settings.app_exe.as_deref().ok_or_else(mismatch)?;
    let target = shell_path(&package.root.join(exe));
    let (user, public) = match option {
        CompletionOption::Shortcut => (FOLDERID_Desktop, FOLDERID_PublicDesktop),
        CompletionOption::Startup => (FOLDERID_Startup, FOLDERID_CommonStartup),
    };
    let mut found = false;
    let mut folders = vec![user];
    if package.receipt.scope != Scope::User {
        folders.push(public);
    }
    for folder in folders {
        if let Ok(path) = directory::known_folder(&folder) {
            found |= direct_link(&path.join(format!("{name}.lnk")), &target, remove)?;
        }
    }
    if matches!(option, CompletionOption::Startup) {
        const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
        if let Some(key) = Registration::open(Scope::User, RUN, false)? {
            for value in [name.as_str(), exe] {
                let value = wide_path(Path::new(value));
                let value = PCWSTR(value.as_ptr());
                if let Some(command) = key.get(value)?
                    && (command.eq_ignore_ascii_case(target.as_os_str())
                        || command
                            .eq_ignore_ascii_case(OsStr::new(&format!("\"{}\"", target.display()))))
                {
                    found = true;
                    if remove && let Some(key) = Registration::open(Scope::User, RUN, true)? {
                        key.delete(value)?;
                    }
                }
            }
        }
    }
    Ok(found)
}

pub(super) fn legacy_menu(package: &Package, uninstall: bool) -> IntegrationResult {
    let settings = &package.receipt.settings;
    let name = &settings.product_name;
    let exe = settings.app_exe.as_deref().ok_or_else(mismatch)?;
    let folder = if package.receipt.scope == Scope::User {
        FOLDERID_Programs
    } else {
        FOLDERID_CommonPrograms
    };
    let programs = directory::known_folder(&folder)
        .map_err(|error| i18n::error("link.find_user_folder", error))?;
    let group = programs.join(name);
    let target = package.root.join(exe);
    if uninstall {
        direct_link(&programs.join(format!("{name}.lnk")), &target, true)?;
    }
    if regular(&group, true) {
        for prefix in ["卸载 ", "卸载"] {
            direct_link(
                &group.join(format!("{prefix}{name}.lnk")),
                &package.root.join("uninst.exe"),
                true,
            )?;
        }
        if uninstall && direct_link(&group.join(format!("{name}.lnk")), &target, true)? {
            let _ = std::fs::remove_dir(group);
        }
    }
    Ok(())
}

pub(super) fn clear_legacy_location(package: &Package) -> IntegrationResult {
    let settings = &package.receipt.settings;
    if !settings.upgrade_electron {
        return Ok(());
    }
    let guid = settings.app_guid.as_deref().ok_or_else(mismatch)?;
    let scope = package.receipt.scope;
    let path = format!(r"Software\{guid}");
    if let Some(key) = Registration::open(scope, &path, false)?
        && key.get(w!("InstallLocation"))?.as_deref() == Some(shell_path(&package.root).as_os_str())
        && let Some(key) = Registration::open(scope, &path, true)?
    {
        key.delete(w!("InstallLocation"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "set INSTALL_RS_CHECK_SETUP to a packaged EXE with a matching local installation"]
    fn detect_existing_installation_read_only() {
        let path = std::env::var_os("INSTALL_RS_CHECK_SETUP").unwrap();
        let setup = install_rs_bundle::Bundle::open(Path::new(&path))
            .unwrap()
            .unwrap();
        let previous = Previous::find(&setup.settings).unwrap().unwrap();
        println!("{previous:?}");
    }

    #[test]
    fn machine_installations_retain_the_registry_view_for_uninstall() {
        for scope in [Scope::User, Scope::Machine64, Scope::Machine32] {
            assert_eq!(Scope::read(scope.record()).unwrap(), scope);
        }
        assert!(Scope::read("install_scope=unknown").is_err());
    }

    #[test]
    fn recognizes_only_matching_nsis_commands() {
        let root = Path::new(r"D:\Apps\Ping Dev");
        for (cmd, scope, accepted) in [
            (r"D:\Apps\Ping Dev\uninst.exe", Scope::Machine64, true),
            (
                r#""D:\Apps\Ping Dev\Uninstall Ping Dev.exe" /currentuser"#,
                Scope::User,
                true,
            ),
            (
                r#""D:\Apps\Ping Dev\Uninstall Ping Dev.exe" /allusers"#,
                Scope::User,
                false,
            ),
            (r"D:\Apps\Other\uninst.exe", Scope::Machine64, false),
            (r"D:\Apps\Ping Dev\uninst.exe /S", Scope::Machine64, false),
        ] {
            assert_eq!(
                nsis_uninstaller(root, "Ping Dev.exe", OsStr::new(cmd), scope).is_some(),
                accepted
            );
        }
    }
}

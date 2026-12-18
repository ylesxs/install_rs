use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use install_rs_bundle::{LAUNCHER, MARKER};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_DELETE, MoveFileW,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateGuid, CoCreateInstance, IPersistFile, STGM_READ,
};
use windows::Win32::System::Registry as reg;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Startup, IShellLinkW, SLGP_RAWPATH, ShellLink,
};
use windows::core::{Interface, PCWSTR, w};

use crate::i18n::{self, format_text, tr};
use crate::installation::directory::{Apartment, known_folder, wide_path};
use crate::installation::receipt::Receipt;
use crate::ui::wizard::{CompletionOption, CompletionOptions};

const SHORTCUT_NAME: &str = "InstallRs 示例";
pub(crate) const PACKAGE_DIR: &str = "示例包";
pub(crate) const PACKAGE_EXE: &str = LAUNCHER;
pub(crate) const PACKAGE_ID: &str = MARKER;
pub(crate) const REMOVE_ARGUMENT: &str = "--uninstall";
pub(crate) const LAUNCH_ARGUMENT: &str = "--open-sample";
pub(crate) const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

pub(crate) type IntegrationResult<T = ()> = Result<T, String>;

pub(crate) struct Package {
    pub(crate) root: PathBuf,
    pub(crate) id: String,
    pub(crate) receipt: Option<Box<Receipt>>,
}

impl Package {
    pub(crate) fn new(root: PathBuf) -> IntegrationResult<Self> {
        Ok(Self {
            root,
            id: unique_id()?,
            receipt: None,
        })
    }

    pub(crate) fn read(root: &Path) -> IntegrationResult<Self> {
        let metadata = fs::symlink_metadata(root)
            .map_err(|error| i18n::error("package.read_directory", error))?;
        if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(tr("package.moved").to_owned());
        }
        let root = root
            .canonicalize()
            .map_err(|error| i18n::error("package.locate", error))?;
        let receipt =
            Receipt::read(&root).map_err(|error| i18n::error("package.read_receipt", error))?;
        let folder = receipt.as_ref().map_or(PACKAGE_DIR, |receipt| {
            receipt.settings.install_folder.as_str()
        });
        if root.file_name() != Some(OsStr::new(folder)) {
            return Err(tr("package.moved").to_owned());
        }
        let marker = root.join(PACKAGE_ID);
        marker_is_valid(&marker)?;
        let id =
            fs::read_to_string(marker).map_err(|error| i18n::error("package.read_id", error))?;
        if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(tr("package.invalid_id").to_owned());
        }
        Ok(Self {
            root,
            id,
            receipt: receipt.map(Box::new),
        })
    }

    pub(crate) fn executable(&self) -> PathBuf {
        match &self.receipt {
            Some(receipt) => self.root.join(receipt.executable_name()),
            None => self.root.join(PACKAGE_EXE),
        }
    }

    fn uninstall_command(&self) -> OsString {
        let mut command = OsString::from("\"");
        command.push(shell_path(&self.executable()));
        command.push("\" ");
        command.push(REMOVE_ARGUMENT);
        command
    }

    pub(crate) fn lock(&self) -> IntegrationResult<File> {
        let marker = self.root.join(PACKAGE_ID);
        marker_is_valid(&marker)?;
        let mut file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_DELETE.0)
            .open(marker)
            .map_err(|error| i18n::error("package.lock", error))?;
        let mut id = [0; 32];
        file.read_exact(&mut id)
            .map_err(|error| i18n::error("package.read_id", error))?;
        if id.as_slice() != self.id.as_bytes() {
            return Err(tr("package.invalid_id").to_owned());
        }
        Ok(file)
    }

    pub(crate) fn register(&self) -> IntegrationResult {
        self.register_at(UNINSTALL_KEY, reg::REG_OPTION_NON_VOLATILE)
    }

    fn register_at(
        &self,
        parent: &str,
        options: reg::REG_OPEN_CREATE_OPTIONS,
    ) -> IntegrationResult {
        let subkey = self.key_path(parent);
        let mut handle = reg::HKEY::default();
        let mut disposition = reg::REG_CREATE_KEY_DISPOSITION::default();
        let key_name = wide_path(Path::new(&subkey));
        // SAFETY: The key name is NUL-terminated and both output pointers are writable.
        unsafe {
            reg::RegCreateKeyExW(
                reg::HKEY_CURRENT_USER,
                PCWSTR(key_name.as_ptr()),
                None,
                PCWSTR::null(),
                options,
                reg::KEY_READ | reg::KEY_WRITE,
                None,
                &mut handle,
                Some(&mut disposition),
            )
            .ok()
            .map_err(|error| i18n::error("registry.register", error))?;
        }
        let key = Registration(handle);
        if disposition != reg::REG_CREATED_NEW_KEY {
            return Err(tr("registry.already_registered").to_owned());
        }

        let command = self.uninstall_command();
        let settings = self.receipt.as_ref().map(|receipt| &receipt.settings);
        let product = settings.map_or_else(|| tr("app.display_name"), |s| s.product_name.as_str());
        let version = settings
            .and_then(|settings| settings.product_version.as_deref())
            .unwrap_or(env!("CARGO_PKG_VERSION"));
        let result = (|| {
            key.set(w!("DisplayName"), OsStr::new(product))?;
            key.set(w!("DisplayVersion"), OsStr::new(version))?;
            key.set(w!("InstallLocation"), shell_path(&self.root).as_os_str())?;
            key.set(w!("UninstallString"), &command)?;
            if let Some(settings) = settings {
                key.set(w!("InstallRsReceipt"), OsStr::new("1"))?;
                if settings.app_guid.is_some() {
                    key.set(w!("InstallRsId"), OsStr::new(&self.id))?;
                }
                if let Some(publisher) = &settings.product_publisher {
                    key.set(w!("Publisher"), OsStr::new(publisher))?;
                }
            }
            Ok(())
        })();
        drop(key);
        if let Err(error) = result {
            return match self.unregister_at(parent) {
                Ok(()) => Err(error),
                Err(cleanup) => Err(format!("{error}\n{cleanup}")),
            };
        }
        Ok(())
    }

    pub(crate) fn unregister_at(&self, parent: &str) -> IntegrationResult {
        let subkey = wide_path(Path::new(&self.key_path(parent)));
        // SAFETY: The name is a NUL-terminated key specific to this installation.
        unsafe { reg::RegDeleteKeyW(reg::HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr())) }
            .ok()
            .map_err(|error| i18n::error("registry.remove", error))
    }

    fn key_path(&self, parent: &str) -> String {
        if let Some(guid) = self.app_guid() {
            format!(r"{parent}\{guid}")
        } else {
            format!(r"{parent}\InstallRs.Sample.{}", self.id)
        }
    }

    fn app_guid(&self) -> Option<&str> {
        self.receipt.as_ref()?.settings.app_guid.as_deref()
    }

    pub(crate) fn registration(&self, parent: &str) -> IntegrationResult<Registration> {
        let subkey = wide_path(Path::new(&self.key_path(parent)));
        let mut result = reg::HKEY::default();
        // SAFETY: The name is NUL-terminated and the output is writable.
        unsafe {
            reg::RegOpenKeyExW(
                reg::HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                None,
                reg::KEY_READ | reg::KEY_WRITE,
                &mut result,
            )
        }
        .ok()
        .map_err(|error| i18n::error("registry.open", error))?;
        let key = Registration(result);
        let location = shell_path(&self.root);
        if key.get(w!("InstallLocation"))?.as_deref() != Some(location.as_os_str()) {
            return Err(tr("registry.location_mismatch").to_owned());
        }
        if key.get(w!("InstallRsReceipt"))?.is_some() != self.receipt.is_some() {
            return Err(tr("package.invalid_receipt").to_owned());
        }
        if self
            .receipt
            .as_ref()
            .is_some_and(|receipt| receipt.named_uninstaller)
            && key.get(w!("UninstallString"))?.as_deref()
                != Some(self.uninstall_command().as_os_str())
        {
            return Err(tr("registry.installation_mismatch").to_owned());
        }
        if self.app_guid().is_some()
            && key.get(w!("InstallRsId"))?.as_deref() != Some(OsStr::new(&self.id))
        {
            return Err(tr("registry.installation_mismatch").to_owned());
        }
        Ok(key)
    }

    pub(crate) fn apply_choices(&self, choices: CompletionOptions) -> IntegrationResult {
        let _lock = self.lock()?;
        let key = self.registration(UNINSTALL_KEY)?;
        for choice in LinkChoice::ALL {
            self.sync_link(&key, choice, choices.selected(choice.option()), || {
                let id = match choice {
                    LinkChoice::Desktop => &FOLDERID_Desktop,
                    LinkChoice::Startup => &FOLDERID_Startup,
                };
                known_folder(id).map_err(|error| i18n::error("link.find_user_folder", error))
            })
            .map_err(|error| {
                format_text(
                    "link.choice_failed",
                    &[("action", &choice.label()), ("error", &error)],
                )
            })?;
        }
        Ok(())
    }

    fn sync_link(
        &self,
        key: &Registration,
        choice: LinkChoice,
        enabled: bool,
        folder: impl FnOnce() -> IntegrationResult<PathBuf>,
    ) -> IntegrationResult {
        let existing = key.get(choice.value())?.map(PathBuf::from);
        if !enabled {
            return self.remove_link(key, choice, existing);
        }
        let path = match existing {
            Some(path) if path.file_name() == Some(OsStr::new(&choice.filename(self))) => {
                match path.symlink_metadata() {
                    Ok(_) if self.owns_link(&path)? => return Ok(()),
                    Ok(_) => return Err(tr("link.other_link").to_owned()),
                    Err(error) if error.kind() == ErrorKind::NotFound => path,
                    Err(error) => return Err(i18n::error("link.access", error)),
                }
            }
            Some(_) => return Err(tr("link.invalid_name").to_owned()),
            None => {
                let path = folder()?.join(choice.filename(self));
                if path.symlink_metadata().is_ok() {
                    return Err(tr("link.exists").to_owned());
                }
                key.set(choice.value(), path.as_os_str())?;
                path
            }
        };
        self.write_link(&path)
    }

    pub(crate) fn remove_links(&self, key: &Registration) -> IntegrationResult {
        for choice in LinkChoice::ALL {
            let path = key.get(choice.value())?.map(PathBuf::from);
            self.remove_link(key, choice, path)?;
        }
        Ok(())
    }

    fn remove_link(
        &self,
        key: &Registration,
        choice: LinkChoice,
        path: Option<PathBuf>,
    ) -> IntegrationResult {
        let Some(path) = path else {
            return Ok(());
        };
        if path.file_name() != Some(OsStr::new(&choice.filename(self))) {
            return Err(tr("link.invalid_name").to_owned());
        }
        match path.symlink_metadata() {
            Ok(metadata)
                if metadata.is_file()
                    && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 =>
            {
                if self.owns_link(&path)? {
                    fs::remove_file(&path).map_err(|error| i18n::error("link.remove", error))?;
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(i18n::error("link.access", error)),
        }
        key.delete(choice.value())
    }

    fn link_description(&self) -> String {
        format!("{SHORTCUT_NAME} ({})", self.id)
    }

    fn write_link(&self, path: &Path) -> IntegrationResult {
        let _apartment =
            Apartment::enter().map_err(|error| i18n::error("link.initialize", error))?;
        let parent = path.parent().ok_or_else(|| tr("link.find_directory"))?;
        let stage = parent.join(format!("InstallRs-Link-{}", unique_id()?));
        fs::create_dir(&stage).map_err(|error| i18n::error("link.create_temp", error))?;
        let source = stage.join("sample.lnk");
        let result = (|| {
            let target = wide_path(&shell_path(&self.executable()));
            let work = wide_path(&shell_path(&self.root));
            let description = wide_path(Path::new(&self.link_description()));
            let staged_link = wide_path(&source);
            let final_link = wide_path(path);
            // SAFETY: COM is initialized on this thread and all strings outlive the calls.
            unsafe {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                link.SetPath(PCWSTR(target.as_ptr()))?;
                link.SetWorkingDirectory(PCWSTR(work.as_ptr()))?;
                link.SetArguments(w!("--open-sample"))?;
                link.SetDescription(PCWSTR(description.as_ptr()))?;
                link.cast::<IPersistFile>()?
                    .Save(PCWSTR(staged_link.as_ptr()), true)?;
                // MoveFileW preserves any link that already exists at the final location.
                MoveFileW(PCWSTR(staged_link.as_ptr()), PCWSTR(final_link.as_ptr()))
            }
        })();
        let _ = fs::remove_file(&source);
        let cleanup = fs::remove_dir(&stage);
        result.map_err(|error| error.to_string())?;
        cleanup.map_err(|error| i18n::error("link.cleanup_temp", error))
    }

    fn owns_link(&self, path: &Path) -> IntegrationResult<bool> {
        let _apartment =
            Apartment::enter().map_err(|error| i18n::error("link.initialize", error))?;
        let file = wide_path(path);
        let mut target = vec![0; 32768];
        let mut description = [0; 256];
        let mut arguments = [0; 64];
        // SAFETY: COM is initialized and all paths and output buffers stay live during the calls.
        let result = unsafe {
            (|| -> windows::core::Result<()> {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                link.cast::<IPersistFile>()?
                    .Load(PCWSTR(file.as_ptr()), STGM_READ)?;
                link.GetPath(&mut target, null_mut(), SLGP_RAWPATH.0 as u32)?;
                link.GetDescription(&mut description)?;
                link.GetArguments(&mut arguments)
            })()
        };
        result.map_err(|error| i18n::error("link.read_saved", error))?;
        Ok(
            wide_string(&target) == shell_path(&self.executable()).as_os_str()
                && wide_string(&description) == OsStr::new(&self.link_description())
                && wide_string(&arguments) == OsStr::new(LAUNCH_ARGUMENT),
        )
    }
}

pub(crate) struct Registration(reg::HKEY);

impl Registration {
    fn set(&self, name: PCWSTR, value: &OsStr) -> IntegrationResult {
        let value = wide_path(Path::new(value));
        // SAFETY: The name and the terminated UTF-16 value remain valid for this call.
        unsafe {
            reg::RegSetKeyValueW(
                self.0,
                PCWSTR::null(),
                name,
                reg::REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * size_of::<u16>()) as u32,
            )
        }
        .ok()
        .map_err(|error| i18n::error("registry.save_record", error))
    }

    fn get(&self, name: PCWSTR) -> IntegrationResult<Option<OsString>> {
        let mut size = 0;
        // SAFETY: The open key and value name are valid and size is writable.
        let status = unsafe {
            reg::RegGetValueW(
                self.0,
                PCWSTR::null(),
                name,
                reg::RRF_RT_REG_SZ,
                None,
                None,
                Some(&mut size),
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        status
            .ok()
            .map_err(|error| i18n::error("registry.read_record", error))?;
        let mut value = vec![0; (size as usize).div_ceil(size_of::<u16>())];
        // SAFETY: The output buffer is allocated for the reported size.
        unsafe {
            reg::RegGetValueW(
                self.0,
                PCWSTR::null(),
                name,
                reg::RRF_RT_REG_SZ,
                None,
                Some(value.as_mut_ptr().cast()),
                Some(&mut size),
            )
        }
        .ok()
        .map_err(|error| i18n::error("registry.read_record", error))?;
        Ok(Some(wide_string(&value)))
    }

    fn delete(&self, name: PCWSTR) -> IntegrationResult {
        // SAFETY: The handle and name are valid for this call.
        let status = unsafe { reg::RegDeleteValueW(self.0, name) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        status
            .ok()
            .map_err(|error| i18n::error("registry.delete_link_record", error))
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        // SAFETY: This is an owned handle returned by RegOpenKeyExW or RegCreateKeyExW.
        let _ = unsafe { reg::RegCloseKey(self.0) };
    }
}

#[derive(Clone, Copy)]
enum LinkChoice {
    Desktop,
    Startup,
}

impl LinkChoice {
    const ALL: [Self; 2] = [Self::Desktop, Self::Startup];

    fn option(self) -> CompletionOption {
        match self {
            Self::Desktop => CompletionOption::Shortcut,
            Self::Startup => CompletionOption::Startup,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Desktop => tr("link.desktop_action"),
            Self::Startup => tr("link.startup_action"),
        }
    }

    fn value(self) -> PCWSTR {
        match self {
            Self::Desktop => w!("DesktopLink"),
            Self::Startup => w!("StartupLink"),
        }
    }

    fn filename(self, package: &Package) -> String {
        let name = match (&package.receipt, self) {
            (Some(receipt), _) => &receipt.settings.install_folder,
            (None, Self::Desktop) => SHORTCUT_NAME,
            (None, Self::Startup) => "InstallRs 示例启动",
        };
        format!("{name} ({}).lnk", &package.id[..8])
    }
}

fn wide_string(units: &[u16]) -> OsString {
    OsString::from_wide(
        &units[..units
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(units.len())],
    )
}

fn marker_is_valid(path: &Path) -> IntegrationResult {
    let metadata = path
        .symlink_metadata()
        .map_err(|error| i18n::error("package.read_id", error))?;
    if !metadata.is_file()
        || metadata.len() != 32
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
    {
        return Err(tr("package.invalid_id").to_owned());
    }
    Ok(())
}

pub(crate) fn shell_path(path: &Path) -> PathBuf {
    let wide = wide_path(path);
    let path_only = &wide[..wide.len() - 1];
    let unc: Vec<_> = r"\\?\UNC\".encode_utf16().collect();
    let extended: Vec<_> = r"\\?\".encode_utf16().collect();
    if let Some(tail) = path_only.strip_prefix(unc.as_slice()) {
        let network_path: Vec<_> = r"\\".encode_utf16().chain(tail.iter().copied()).collect();
        return OsString::from_wide(&network_path).into();
    }
    OsString::from_wide(
        path_only
            .strip_prefix(extended.as_slice())
            .unwrap_or(path_only),
    )
    .into()
}

pub(crate) fn unique_id() -> IntegrationResult<String> {
    // SAFETY: CoCreateGuid has no caller-owned parameters and can run outside an apartment.
    unsafe { CoCreateGuid() }
        .map(|guid| format!("{:032x}", guid.to_u128()))
        .map_err(|error| i18n::error("package.generate_id", error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installation::maintenance::uninstall;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let path = std::env::current_exe()
                .unwrap()
                .canonicalize()
                .unwrap()
                .with_file_name(format!("integration-{}", unique_id().unwrap()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            if self.0.canonicalize().is_ok_and(|path| path == self.0) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
    }

    struct TestRegistration<'a>(&'a Package);

    impl Drop for TestRegistration<'_> {
        fn drop(&mut self) {
            let _ = self.0.unregister_at("Software");
        }
    }

    #[test]
    fn windows_integration_creates_selected_links_and_uninstalls_only_owned_items() {
        let scratch = Scratch::new();
        let path = scratch.0.join("安装 目录 & 示例");
        let root = path.join(PACKAGE_DIR);
        fs::create_dir_all(root.join("资源")).unwrap();
        let package = Package::new(root).unwrap();
        fs::write(package.root.join(PACKAGE_ID), &package.id).unwrap();
        fs::write(package.executable(), b"launcher").unwrap();
        for name in [
            crate::installation::install::SAMPLE_README,
            crate::installation::install::SAMPLE_IMAGE,
            i18n::INSTALLED_LANGUAGE,
        ] {
            fs::write(package.root.join(name), b"example").unwrap();
        }
        let extra = package.root.join("用户文件.txt");
        fs::write(&extra, b"keep").unwrap();

        package
            .register_at("Software", reg::REG_OPTION_VOLATILE)
            .unwrap();
        let _registration = TestRegistration(&package);
        let key = package.registration("Software").unwrap();
        let command = key.get(w!("UninstallString")).unwrap().unwrap();
        assert_eq!(
            command,
            OsString::from(format!(
                r#""{}" --uninstall"#,
                shell_path(&package.executable()).display()
            ))
        );
        assert!(
            package
                .register_at("Software", reg::REG_OPTION_VOLATILE)
                .is_err()
        );

        let desktop = scratch.0.join("Desktop");
        let startup = scratch.0.join("Startup");
        fs::create_dir(&desktop).unwrap();
        fs::create_dir(&startup).unwrap();
        let desktop_link = desktop.join(LinkChoice::Desktop.filename(&package));
        let startup_link = startup.join(LinkChoice::Startup.filename(&package));
        for choice in LinkChoice::ALL {
            package
                .sync_link(&key, choice, false, || {
                    panic!("unchecked choice resolved a folder")
                })
                .unwrap();
        }
        assert!(!desktop_link.exists() && !startup_link.exists());

        fs::write(&desktop_link, b"other shortcut").unwrap();
        assert!(
            package
                .sync_link(&key, LinkChoice::Desktop, true, || Ok(desktop.clone()))
                .is_err()
        );
        assert_eq!(fs::read(&desktop_link).unwrap(), b"other shortcut");
        fs::remove_file(&desktop_link).unwrap();

        package
            .sync_link(&key, LinkChoice::Desktop, true, || Ok(desktop.clone()))
            .unwrap();
        assert!(package.owns_link(&desktop_link).unwrap());
        assert!(!startup_link.exists());
        package
            .sync_link(&key, LinkChoice::Startup, true, || Ok(startup.clone()))
            .unwrap();
        assert!(package.owns_link(&startup_link).unwrap());
        package
            .sync_link(&key, LinkChoice::Startup, true, || {
                panic!("retry resolved a new folder")
            })
            .unwrap();
        drop(key);

        let helper = scratch.0.join("uninstaller.exe");
        fs::write(&helper, b"launcher").unwrap();
        let language = package.root.join(i18n::INSTALLED_LANGUAGE);
        let held_language = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&language)
            .unwrap();
        let error = uninstall(&package, "Software", &helper, |_| {}).unwrap_err();
        assert!(error.contains(i18n::INSTALLED_LANGUAGE), "{error}");
        assert!(package.registration("Software").is_ok());
        assert_eq!(fs::read(package.executable()).unwrap(), b"launcher");
        drop(held_language);
        assert_eq!(fs::read(language).unwrap(), b"example");

        let mut progress = Vec::new();
        uninstall(&package, "Software", &helper, |percent| {
            progress.push(percent)
        })
        .unwrap();
        assert_eq!(progress, [25, 50, 75, 100]);
        assert!(!desktop_link.exists() && !startup_link.exists());
        assert!(package.registration("Software").is_err());
        assert_eq!(fs::read(extra).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&package.root).unwrap().count(), 1);
    }
}

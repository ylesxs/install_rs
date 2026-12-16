use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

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

use crate::directory::{Apartment, known_folder, wide_path};
use crate::wizard::{CompletionOption, CompletionOptions};

pub(crate) const APP_NAME: &str = "InstallRs 示例";
pub(crate) const PACKAGE_DIR: &str = "示例包";
pub(crate) const PACKAGE_EXE: &str = "InstallRsSample.exe";
pub(crate) const PACKAGE_ID: &str = "InstallRs.id";
pub(crate) const REMOVE_ARGUMENT: &str = "--uninstall";
pub(crate) const LAUNCH_ARGUMENT: &str = "--open-sample";
pub(crate) const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

pub(crate) type IntegrationResult<T = ()> = Result<T, String>;

pub(crate) struct Package {
    pub(crate) root: PathBuf,
    pub(crate) id: String,
}

impl Package {
    pub(crate) fn new(root: PathBuf) -> IntegrationResult<Self> {
        Ok(Self {
            root,
            id: unique_id()?,
        })
    }

    pub(crate) fn read(root: &Path) -> IntegrationResult<Self> {
        let metadata =
            fs::symlink_metadata(root).map_err(|error| format!("无法读取示例包目录：{error}"))?;
        if !metadata.is_dir()
            || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
            || root.file_name() != Some(OsStr::new(PACKAGE_DIR))
        {
            return Err("示例包目录的位置已改变。".to_owned());
        }
        let root = root
            .canonicalize()
            .map_err(|error| format!("无法定位示例包目录：{error}"))?;
        let marker = root.join(PACKAGE_ID);
        marker_is_valid(&marker)?;
        let id =
            fs::read_to_string(marker).map_err(|error| format!("无法读取安装标识：{error}"))?;
        if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("安装标识无效。".to_owned());
        }
        Ok(Self { root, id })
    }

    pub(crate) fn executable(&self) -> PathBuf {
        self.root.join(PACKAGE_EXE)
    }

    pub(crate) fn lock(&self) -> IntegrationResult<File> {
        let marker = self.root.join(PACKAGE_ID);
        marker_is_valid(&marker)?;
        OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_DELETE.0)
            .open(marker)
            .map_err(|error| format!("无法访问安装标识，请检查权限或稍后重试：{error}"))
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
            .map_err(|error| format!("无法写入当前用户的卸载登记：{error}"))?;
        }
        let key = Registration(handle);
        if disposition != reg::REG_CREATED_NEW_KEY {
            return Err("当前用户的卸载登记已存在。".to_owned());
        }

        let mut command = OsString::from("\"");
        command.push(shell_path(&self.executable()));
        command.push("\" ");
        command.push(REMOVE_ARGUMENT);
        let result = key
            .set(w!("DisplayName"), OsStr::new(APP_NAME))
            .and_then(|()| key.set(w!("DisplayVersion"), OsStr::new(env!("CARGO_PKG_VERSION"))))
            .and_then(|()| key.set(w!("InstallLocation"), shell_path(&self.root).as_os_str()))
            .and_then(|()| key.set(w!("UninstallString"), &command));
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
            .map_err(|error| format!("无法清理卸载登记：{error}"))
    }

    fn key_path(&self, parent: &str) -> String {
        format!(r"{parent}\InstallRs.Sample.{}", self.id)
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
        .map_err(|error| format!("无法打开当前用户的卸载登记：{error}"))?;
        let key = Registration(result);
        let location = shell_path(&self.root);
        if key.get(w!("InstallLocation"))?.as_deref() != Some(location.as_os_str()) {
            return Err("卸载登记的目录与此示例包的位置不一致。".to_owned());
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
                known_folder(id).map_err(|error| format!("无法定位当前用户文件夹：{error}"))
            })
            .map_err(|error| format!("{}失败：{error}", choice.label()))?;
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
                    Ok(_) => return Err("登记位置存在其他快捷方式。".to_owned()),
                    Err(error) if error.kind() == ErrorKind::NotFound => path,
                    Err(error) => return Err(error.to_string()),
                }
            }
            Some(_) => return Err("登记的快捷方式名称无效。".to_owned()),
            None => {
                let path = folder()?.join(choice.filename(self));
                if path.symlink_metadata().is_ok() {
                    return Err("目标位置已有同名快捷方式。".to_owned());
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
            return Err("登记的快捷方式名称无效。".to_owned());
        }
        match path.symlink_metadata() {
            Ok(metadata)
                if metadata.is_file()
                    && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 =>
            {
                if self.owns_link(&path)? {
                    fs::remove_file(&path).map_err(|error| format!("无法删除快捷方式：{error}"))?;
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("无法访问快捷方式：{error}")),
        }
        key.delete(choice.value())
    }

    fn link_description(&self) -> String {
        format!("{APP_NAME} ({})", self.id)
    }

    fn write_link(&self, path: &Path) -> IntegrationResult {
        let _apartment =
            Apartment::enter().map_err(|error| format!("无法初始化快捷方式组件：{error}"))?;
        let parent = path.parent().ok_or("无法定位快捷方式目录。")?;
        let stage = parent.join(format!("InstallRs-Link-{}", unique_id()?));
        fs::create_dir(&stage).map_err(|error| format!("无法创建快捷方式临时目录：{error}"))?;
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
        cleanup.map_err(|error| format!("快捷方式已写入，但临时目录清理失败：{error}"))
    }

    fn owns_link(&self, path: &Path) -> IntegrationResult<bool> {
        let _apartment =
            Apartment::enter().map_err(|error| format!("无法初始化快捷方式组件：{error}"))?;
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
        result.map_err(|error| format!("无法读取已登记的快捷方式：{error}"))?;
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
        .map_err(|error| format!("无法保存安装记录：{error}"))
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
            .map_err(|error| format!("无法读取安装记录：{error}"))?;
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
        .map_err(|error| format!("无法读取安装记录：{error}"))?;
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
            .map_err(|error| format!("无法清理快捷方式记录：{error}"))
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
            Self::Desktop => "创建桌面快捷方式",
            Self::Startup => "配置开机自启动",
        }
    }

    fn value(self) -> PCWSTR {
        match self {
            Self::Desktop => w!("DesktopLink"),
            Self::Startup => w!("StartupLink"),
        }
    }

    fn filename(self, package: &Package) -> String {
        let name = match self {
            Self::Desktop => APP_NAME,
            Self::Startup => "InstallRs 示例启动",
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
        .map_err(|error| format!("无法读取安装标识：{error}"))?;
    if !metadata.is_file()
        || metadata.len() != 32
        || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
    {
        return Err("安装标识无效。".to_owned());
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
        .map_err(|error| format!("无法生成安装标识：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maintenance::uninstall;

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
        for (name, _) in crate::install::PAYLOAD {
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

        uninstall(&package, "Software", &std::env::current_exe().unwrap()).unwrap();
        assert!(!desktop_link.exists() && !startup_link.exists());
        assert!(package.registration("Software").is_err());
        assert_eq!(fs::read(extra).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&package.root).unwrap().count(), 1);
    }
}

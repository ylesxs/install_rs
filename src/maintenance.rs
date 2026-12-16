use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, MessageBoxW,
    SW_SHOWNORMAL,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::directory::{Apartment, wide_path};
use crate::install::PAYLOAD;
use crate::integration::{
    IntegrationResult, LAUNCH_ARGUMENT, PACKAGE_EXE, PACKAGE_ID, Package, REMOVE_ARGUMENT,
    UNINSTALL_KEY, shell_path, unique_id,
};

const WORKER_ARGUMENT: &str = "--uninstall-worker";
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub(crate) fn run_if_requested() -> Option<IntegrationResult> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    let image = std::env::current_exe();
    let installed = image
        .as_ref()
        .is_ok_and(|path| path.file_name() == Some(OsStr::new(PACKAGE_EXE)));
    if command.is_none() && !installed {
        return None;
    }
    Some(
        image
            .map_err(|error| format!("无法定位程序：{error}"))
            .and_then(|image| match command.as_deref().and_then(OsStr::to_str) {
                Some(WORKER_ARGUMENT) => {
                    let root = args.next().ok_or("缺少待卸载目录。")?;
                    let id = args.next().ok_or("缺少安装标识。")?;
                    run_worker(&image, Path::new(&root), &id)
                }
                Some(REMOVE_ARGUMENT) => ask_to_uninstall(&image),
                Some(LAUNCH_ARGUMENT) | None if installed => open_sample(&image),
                _ => Err("无法识别示例程序的启动参数。".to_owned()),
            }),
    )
}

fn installed_package(image: &Path) -> IntegrationResult<Package> {
    if image.file_name() != Some(OsStr::new(PACKAGE_EXE)) {
        return Err("请从已安装的示例程序打开此操作。".to_owned());
    }
    Package::read(image.parent().ok_or("无法定位示例包。")?)
}

fn open_sample(image: &Path) -> IntegrationResult {
    let package = installed_package(image)?;
    let readme = wide_path(&shell_path(&package.root.join("使用说明.txt")));
    let _apartment =
        Apartment::enter().map_err(|error| format!("无法初始化文件打开组件：{error}"))?;
    // SAFETY: The file path buffer is NUL-terminated and kept alive during the Shell call.
    let opened = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(readme.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if opened.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!(
            "无法打开示例说明（Shell 错误 {}）。",
            opened.0 as isize
        ))
    }
}

fn ask_to_uninstall(image: &Path) -> IntegrationResult {
    let package = installed_package(image)?;
    package.registration(UNINSTALL_KEY)?;
    let message = HSTRING::from(format!(
        "是否卸载此示例包？\n\n{}",
        shell_path(&package.root).display()
    ));
    // SAFETY: The caption and message live through the confirmation dialog.
    let answer = unsafe {
        MessageBoxW(
            None,
            &message,
            w!("卸载 InstallRs 示例"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        )
    };
    if answer != IDYES {
        return Ok(());
    }

    let temp = std::env::temp_dir()
        .canonicalize()
        .map_err(|error| format!("无法打开当前用户的临时目录：{error}"))?;
    let helper = temp.join(format!(
        "{}{}.exe",
        worker_prefix(&package.id),
        unique_id()?
    ));
    copy_new(image, &helper).map_err(|error| format!("无法准备卸载程序：{error}"))?;
    let started = Command::new(&helper)
        .arg(WORKER_ARGUMENT)
        .arg(&package.root)
        .arg(&package.id)
        .spawn();
    if let Err(error) = started {
        let _ = fs::remove_file(&helper);
        return Err(format!("无法启动卸载程序：{error}"));
    }
    Ok(())
}

fn worker_prefix(id: &str) -> String {
    format!("InstallRs-Uninstall-{id}-")
}

fn run_worker(image: &Path, root: &Path, id: &OsStr) -> IntegrationResult {
    let id = id
        .to_str()
        .filter(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or("卸载程序收到的安装标识无效。")?;
    let temp = std::env::temp_dir()
        .canonicalize()
        .map_err(|error| format!("无法打开当前用户的临时目录：{error}"))?;
    let image = image
        .canonicalize()
        .map_err(|error| format!("无法定位卸载程序：{error}"))?;
    let is_worker = image
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| {
            name.strip_prefix(&worker_prefix(id))
                .and_then(|tail| tail.strip_suffix(".exe"))
                .is_some_and(|suffix| {
                    suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
        });
    if image.parent() != Some(temp.as_path()) || !is_worker {
        return Err("卸载程序的临时路径或安装标识无效。".to_owned());
    }

    let cleanup = delete_worker_on_exit(&image);
    let package = Package::read(root)?;
    if package.id != id {
        return Err("卸载程序与示例包的安装标识不匹配。".to_owned());
    }
    uninstall(&package, UNINSTALL_KEY, &image)?;
    let message = HSTRING::from(match cleanup {
        Ok(()) => "示例包已卸载。".to_owned(),
        Err(error) => format!(
            "示例包已卸载。临时卸载程序无法自动清理：{error}\n{}",
            image.display()
        ),
    });
    // SAFETY: The result string lives until the dialog returns.
    unsafe {
        MessageBoxW(
            None,
            &message,
            w!("卸载 InstallRs 示例"),
            MB_OK | MB_ICONINFORMATION,
        )
    };
    Ok(())
}

pub(crate) fn uninstall(package: &Package, parent_key: &str, helper: &Path) -> IntegrationResult {
    let lock = package.lock()?;
    let key = package.registration(parent_key)?;
    package.remove_links(&key)?;

    let resources = package.root.join("资源");
    let owns_resources = match resources.symlink_metadata() {
        Ok(metadata) => {
            metadata.is_dir() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
        }
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => return Err(format!("无法访问示例资源：{error}")),
    };
    for (name, _) in PAYLOAD {
        let file = package.root.join(name);
        if file.parent() == Some(package.root.as_path()) || owns_resources {
            remove_sample_file(&file)?;
        }
    }
    if owns_resources {
        remove_empty(&resources)?;
    }

    // The installed process starts this helper and exits. Allow a short interval for its image
    // handles to close before removing the installed executable.
    remove_launcher(&package.executable())?;
    drop(key);
    if let Err(error) = package.unregister_at(parent_key) {
        return match copy_new(helper, &package.executable()) {
            Ok(()) => Err(error),
            Err(restore) => Err(format!("{error}\n无法恢复卸载入口程序：{restore}")),
        };
    }
    drop(lock);
    remove_sample_file(&package.root.join(PACKAGE_ID))?;
    remove_empty(&package.root)
}

fn remove_sample_file(path: &Path) -> IntegrationResult {
    match path.symlink_metadata() {
        Ok(metadata)
            if metadata.is_file()
                && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 =>
        {
            fs::remove_file(path).map_err(|error| format!("无法删除 {}：{error}", path.display()))
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("无法检查 {}：{error}", path.display())),
    }
}

fn remove_empty(path: &Path) -> IntegrationResult {
    match fs::remove_dir(path) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DirectoryNotEmpty | ErrorKind::NotFound
            ) =>
        {
            Ok(())
        }
        Err(error) => Err(format!("无法清理目录 {}：{error}", path.display())),
    }
}

fn remove_launcher(path: &Path) -> IntegrationResult {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(error)
                if matches!(error.raw_os_error(), Some(5 | 32)) && Instant::now() < deadline =>
            {
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(format!("无法删除示例程序，请关闭示例程序后重试：{error}")),
        }
    }
}

fn copy_new(source: &Path, target: &Path) -> io::Result<()> {
    let mut source = File::open(source)?;
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)?;
    let result = io::copy(&mut source, &mut output).and_then(|_| output.sync_all());
    drop(output);
    if result.is_err() {
        let _ = fs::remove_file(target);
    }
    result
}

fn delete_worker_on_exit(image: &Path) -> io::Result<()> {
    let mut system = [0; 32768];
    // SAFETY: The caller supplies a writable buffer for the Windows system directory.
    let length = unsafe { GetSystemDirectoryW(Some(&mut system)) } as usize;
    if length == 0 || length >= system.len() {
        return Err(io::Error::last_os_error());
    }
    let powershell = PathBuf::from(OsString::from_wide(&system[..length]))
        .join(r"WindowsPowerShell\v1.0\powershell.exe");
    // The helper's own executable is in use until it exits. Pass the exact temp filename as data.
    Command::new(powershell)
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Wait-Process -Id ([int]$env:INSTALL_RS_CLEANUP_PID) -ErrorAction SilentlyContinue\n\
             Remove-Item -LiteralPath $env:INSTALL_RS_CLEANUP_FILE -ErrorAction SilentlyContinue",
        ])
        .env("INSTALL_RS_CLEANUP_PID", std::process::id().to_string())
        .env("INSTALL_RS_CLEANUP_FILE", shell_path(image))
        .spawn()?;
    Ok(())
}

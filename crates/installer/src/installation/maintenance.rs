use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use install_rs_bundle::{Bundle, RECEIPT, UNINSTALLER_EXE};
use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CoCreateInstance, IDispatch, IServiceProvider,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, IsUserAnAdmin,
    SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellExecuteW,
    ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{BSTR, HSTRING, Interface, PCWSTR, w};

use crate::config::SetupConfig;
use crate::i18n::{self, format_text, tr};
use crate::installation::directory::{Apartment, wide_path};
use crate::installation::integration::{
    IntegrationResult, LAUNCH_ARGUMENT, PACKAGE_ID, Package, REMOVE_ARGUMENT, UNINSTALL_KEY,
    shell_path, unique_id,
};
use crate::ui::window;

const WORKER_ARGUMENT: &str = "--uninstall-worker";
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub(crate) fn run_if_requested(image: &Path, bundle: Option<&Bundle>) -> Option<IntegrationResult> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next();
    let installed = bundle.is_none()
        && image
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(UNINSTALLER_EXE));
    if command.is_none() && !installed {
        return None;
    }
    let mode = command.as_deref().and_then(OsStr::to_str);
    if mode != Some(WORKER_ARGUMENT) {
        let directory = image.parent();
        if let Some(root) = directory.filter(|_| installed) {
            i18n::init_installed(root);
        } else {
            let config = SetupConfig::load(bundle);
            i18n::init_setup(directory, config.language.as_deref(), bundle);
        }
    }
    Some((|| match mode {
        Some(WORKER_ARGUMENT) => {
            let root = args.next().ok_or_else(|| tr("maintenance.missing_root"))?;
            let id = args.next().ok_or_else(|| tr("maintenance.missing_id"))?;
            run_worker(image, Path::new(&root), &id)
        }
        Some(REMOVE_ARGUMENT) | None if installed => open_uninstaller(image),
        Some(LAUNCH_ARGUMENT) if installed => open_application(&installed_package(image)?),
        _ => Err(tr("maintenance.unknown_argument").to_owned()),
    })())
}

fn installed_package(image: &Path) -> IntegrationResult<Package> {
    Package::read(
        image
            .parent()
            .ok_or_else(|| tr("maintenance.find_package"))?,
    )
}

pub(crate) fn open_application(package: &Package) -> IntegrationResult {
    let destination = match package.receipt.settings.app_exe.as_deref() {
        Some(exe) => owned_path(&package.root, exe)?
            .filter(|path| super::upgrade::regular(path, false))
            .ok_or_else(|| tr("maintenance.invalid_entry").to_owned())?,
        None => package.root.clone(),
    };
    let destination = shell_path(&destination);
    let working = destination.parent().unwrap_or(&destination);
    let _apartment =
        Apartment::enter().map_err(|error| i18n::error("maintenance.init_open", error))?;
    // SAFETY: IsUserAnAdmin checks the current process token. An elevated setup
    // asks the desktop shell to open the app in the interactive user's context.
    if unsafe { IsUserAnAdmin().as_bool() } {
        return open_from_desktop(&destination, working)
            .map_err(|error| i18n::error("maintenance.desktop_launch", error));
    }
    let target = wide_path(&destination);
    let working = wide_path(working);
    // SAFETY: The file path buffer is NUL-terminated and kept alive during the Shell call.
    let opened = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR(working.as_ptr()),
            SW_SHOWNORMAL,
        )
    };
    if opened.0 as isize > 32 {
        Ok(())
    } else {
        Err(format_text(
            "maintenance.open_failed",
            &[("code", &(opened.0 as isize))],
        ))
    }
}

fn open_from_desktop(target: &Path, working: &Path) -> windows::core::Result<()> {
    let path = |p: &Path| BSTR::from_wide(&p.as_os_str().encode_wide().collect::<Vec<_>>());
    let empty = VARIANT::default();
    let mut hwnd = 0;
    // SAFETY: The caller holds an STA apartment. All interfaces and input variants
    // remain alive through the synchronous automation calls to the desktop view.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let desktop =
            windows.FindWindowSW(&empty, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
        let browser: IShellBrowser = desktop
            .cast::<IServiceProvider>()?
            .QueryService(&SID_STopLevelBrowser)?;
        let background: IDispatch = browser
            .QueryActiveShellView()?
            .GetItemObject(SVGIO_BACKGROUND)?;
        let shell: IShellDispatch2 = background
            .cast::<IShellFolderViewDual>()?
            .Application()?
            .cast()?;
        shell.ShellExecute(
            &path(target),
            &empty,
            &VARIANT::from(path(working)),
            &VARIANT::from("open"),
            &VARIANT::from(SW_SHOWNORMAL.0),
        )
    }
}

fn open_uninstaller(image: &Path) -> IntegrationResult {
    let package = installed_package(image)?;
    if package.receipt.scope.elevate(image)? {
        return Ok(());
    }
    package.registration(UNINSTALL_KEY)?;

    let temp = std::env::temp_dir()
        .canonicalize()
        .map_err(|error| i18n::error("uninstall.open_temp", error))?;
    let helper = temp.join(format!(
        "{}{}.exe",
        worker_prefix(&package.id),
        unique_id()?
    ));
    copy_new(image, &helper).map_err(|error| i18n::error("uninstall.prepare", error))?;
    // Starting Uinstall.exe from its folder must not leave the worker or its
    // cleanup process holding that folder as their current directory.
    let started = Command::new(&helper)
        .current_dir(&temp)
        .arg(WORKER_ARGUMENT)
        .arg(&package.root)
        .arg(&package.id)
        .spawn();
    if let Err(error) = started {
        let _ = fs::remove_file(&helper);
        return Err(i18n::error("uninstall.start", error));
    }
    Ok(())
}

pub(crate) fn uninstall_title() -> String {
    format_text("uninstall.title", &[("product", &tr("app.display_name"))])
}

fn worker_prefix(id: &str) -> String {
    format!("InstallRs-Uninstall-{id}-")
}

fn run_worker(image: &Path, root: &Path, id: &OsStr) -> IntegrationResult {
    let id = id
        .to_str()
        .filter(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .ok_or_else(|| tr("uninstall.invalid_id"))?;
    let temp = std::env::temp_dir()
        .canonicalize()
        .map_err(|error| i18n::error("uninstall.open_temp", error))?;
    let image = image
        .canonicalize()
        .map_err(|error| i18n::error("uninstall.find_image", error))?;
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
        return Err(tr("uninstall.invalid_worker").to_owned());
    }

    i18n::init_installed(root);
    let cleanup_warning = delete_worker_on_exit(&image).err().map(|error| {
        HSTRING::from(format!(
            "{}\n{}",
            i18n::error("uninstall.worker_cleanup", error),
            shell_path(&image).display()
        ))
    });
    let package = Package::read(root)?;
    if package.id != id {
        return Err(tr("uninstall.id_mismatch").to_owned());
    }
    let config = SetupConfig::parse(&package.receipt.index.config);
    window::run(
        Some(Removal {
            package,
            image,
            cleanup_warning,
        }),
        &config,
        None,
        None,
    )
    .map_err(|error| i18n::error("uninstall.open_window", error))
}

pub(crate) struct Removal {
    package: Package,
    image: PathBuf,
    pub(crate) cleanup_warning: Option<HSTRING>,
}

impl Removal {
    pub(crate) fn start(&self) -> IntegrationResult<RemovalTask> {
        let root = self.package.root.clone();
        let id = self.package.id.clone();
        let helper = self.image.clone();
        let progress = Arc::new(AtomicU8::new(0));
        let report = Arc::clone(&progress);
        let thread = thread::Builder::new()
            .name("uninstaller".to_owned())
            .spawn(move || {
                let package = Package::read(&root)?;
                if package.id != id {
                    return Err(tr("uninstall.id_mismatch").to_owned());
                }
                uninstall(&package, UNINSTALL_KEY, &helper, |percent| {
                    report.store(percent, Ordering::Relaxed);
                })
            })
            .map_err(|error| i18n::error("uninstall.start", error))?;
        Ok(RemovalTask {
            progress,
            thread: Some(thread),
        })
    }
}

pub(crate) struct RemovalTask {
    progress: Arc<AtomicU8>,
    thread: Option<JoinHandle<IntegrationResult>>,
}

impl RemovalTask {
    pub(crate) fn progress(&self) -> u8 {
        self.progress.load(Ordering::Relaxed)
    }

    pub(crate) fn result(&mut self) -> Option<IntegrationResult> {
        if self.thread.as_ref()?.is_finished() {
            return Some(
                self.thread
                    .take()?
                    .join()
                    .unwrap_or_else(|_| Err(tr("uninstall.interrupted").to_owned())),
            );
        }
        None
    }
}

impl Drop for RemovalTask {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub(crate) fn uninstall(
    package: &Package,
    parent_key: &str,
    helper: &Path,
    mut report: impl FnMut(u8),
) -> IntegrationResult {
    let lock = package.lock()?;
    let key = package.registration(parent_key)?;
    package.remove_links(&key)?;
    report(25);

    remove_payload(package)?;
    report(50);

    // The installed process starts this helper and exits. Allow a short interval for its image
    // handles to close before removing the installed executable.
    remove_launcher(&package.executable())?;
    report(75);
    drop(key);
    if let Err(error) = unregister_with_record(package, parent_key) {
        return match copy_new(helper, &package.executable()) {
            Ok(()) => Err(error),
            Err(restore) => Err(format!(
                "{error}\n{}",
                i18n::error("uninstall.restore_launcher", restore)
            )),
        };
    }
    drop(lock);
    remove_owned_file(&package.root.join(PACKAGE_ID))?;
    remove_install_root(&package.root)?;
    report(100);
    Ok(())
}

fn remove_payload(package: &Package) -> IntegrationResult {
    for entry in package.receipt.index.entries.iter().rev() {
        let Some(path) = owned_path(&package.root, &entry.path)? else {
            continue;
        };
        if entry.directory {
            if is_owned_directory(&path)? {
                remove_empty(&path).map_err(|error| directory_error(&path, error))?;
            }
        } else {
            remove_owned_file(&path)?;
        }
    }
    Ok(())
}

pub(super) fn owned_path(root: &Path, name: &str) -> IntegrationResult<Option<PathBuf>> {
    let mut path = root.to_owned();
    let mut parts = name.split('/').peekable();
    while let Some(part) = parts.next() {
        path.push(part);
        if parts.peek().is_some() && !is_owned_directory(&path)? {
            return Ok(None);
        }
    }
    Ok(Some(path))
}

fn is_owned_directory(path: &Path) -> IntegrationResult<bool> {
    match path.symlink_metadata() {
        Ok(metadata) => {
            Ok(metadata.is_dir()
                && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(i18n::error("uninstall.access_resources", error)),
    }
}

fn unregister_with_record(package: &Package, parent_key: &str) -> IntegrationResult {
    let path = package.root.join(RECEIPT);
    let saved_record = fs::read(&path).ok();
    remove_owned_file(&path)?;
    package.unregister_at(parent_key).map_err(|error| {
        if let Some(record) = saved_record
            && let Err(restore) = write_new(&mut record.as_slice(), &path)
        {
            format!(
                "{error}\n{}",
                i18n::error("uninstall.restore_record", restore)
            )
        } else {
            error
        }
    })
}

fn remove_owned_file(path: &Path) -> IntegrationResult {
    match path.symlink_metadata() {
        Ok(metadata)
            if metadata.is_file()
                && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 =>
        {
            fs::remove_file(path).map_err(|error| {
                format_text(
                    "uninstall.remove_file",
                    &[("path", &path.display()), ("error", &error)],
                )
            })
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format_text(
            "uninstall.inspect_file",
            &[("path", &path.display()), ("error", &error)],
        )),
    }
}

fn remove_empty(path: &Path) -> io::Result<()> {
    match fs::remove_dir(path) {
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::DirectoryNotEmpty | ErrorKind::NotFound
            ) =>
        {
            Ok(())
        }
        result => result,
    }
}

fn directory_error(path: &Path, error: io::Error) -> String {
    format_text(
        "uninstall.remove_directory",
        &[("path", &path.display()), ("error", &error)],
    )
}

fn remove_install_root(root: &Path) -> IntegrationResult {
    // Files and registration are already gone. Give short-lived directory
    // handles time to close, but a folder held open by another process can stay.
    let deadline = Instant::now() + Duration::from_millis(250);
    loop {
        match remove_empty(root) {
            Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32) => {
                if Instant::now() >= deadline {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(50));
            }
            result => return result.map_err(|error| directory_error(root, error)),
        }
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
            Err(error) => return Err(i18n::error("uninstall.remove_launcher", error)),
        }
    }
}

fn copy_new(source: &Path, target: &Path) -> io::Result<()> {
    write_new(&mut File::open(source)?, target)
}

fn write_new(source: &mut impl io::Read, target: &Path) -> io::Result<()> {
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)?;
    let result = io::copy(source, &mut output).and_then(|_| output.sync_all());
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

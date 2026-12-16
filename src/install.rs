use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, MoveFileW};
use windows::core::PCWSTR;

use crate::integration::{IntegrationResult, PACKAGE_DIR, PACKAGE_EXE, PACKAGE_ID, Package};
use crate::{WELCOME_IMAGE, directory};

pub(crate) const PAYLOAD: &[(&str, &[u8])] = &[
    (
        "使用说明.txt",
        include_bytes!("../assets/sample/使用说明.txt"),
    ),
    (r"资源\欢迎.png", &WELCOME_IMAGE),
];
const COPY_CHUNK_SIZE: usize = 64 * 1024;
static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub(crate) enum InstallError {
    Cancelled,
    Directory(String),
    Failed(String),
}

impl InstallError {
    fn io(message: &str, error: io::Error) -> Self {
        Self::Failed(io_message(message, error))
    }

    fn directory_io(message: &str, error: io::Error) -> Self {
        Self::Directory(io_message(message, error))
    }
}

fn io_message(message: &str, error: io::Error) -> String {
    match error.raw_os_error() {
        Some(code) => format!("{message}（系统错误 {code}）。"),
        None => format!("{message}。"),
    }
}

type InstallResult<T = ()> = Result<T, InstallError>;

pub(crate) struct InstallTask {
    control: Arc<Control>,
    worker: Option<JoinHandle<InstallResult<Package>>>,
}

impl InstallTask {
    pub(crate) fn start(destination: PathBuf) -> io::Result<Self> {
        let executable = std::env::current_exe()?;
        let control = Arc::new(Control::default());
        let worker_control = Arc::clone(&control);
        let worker = thread::Builder::new()
            .name("installer".to_owned())
            .spawn(move || {
                install(
                    &destination,
                    &worker_control,
                    &executable,
                    Package::register,
                )
            })?;
        Ok(Self {
            control,
            worker: Some(worker),
        })
    }

    pub(crate) fn progress(&self) -> u8 {
        self.control.progress.load(Ordering::Relaxed)
    }

    pub(crate) fn pause(&self) -> bool {
        let mut phase = self.control.phase();
        if *phase != Phase::Copying || self.worker.as_ref().is_none_or(JoinHandle::is_finished) {
            return false;
        }
        *phase = Phase::Paused;
        true
    }

    pub(crate) fn is_paused(&self) -> bool {
        *self.control.phase() == Phase::Paused
    }

    pub(crate) fn answer_cancel(&self, confirmed: bool) {
        let mut phase = self.control.phase();
        if *phase == Phase::Paused {
            *phase = if confirmed {
                Phase::Cancelled
            } else {
                Phase::Copying
            };
            self.control.changed.notify_all();
        }
    }

    pub(crate) fn result(&mut self) -> Option<InstallResult<Package>> {
        if self.worker.as_ref()?.is_finished() {
            return Some(
                self.worker
                    .take()?
                    .join()
                    .unwrap_or_else(|_| Err(InstallError::Failed("安装任务意外中断。".to_owned()))),
            );
        }
        None
    }
}

impl Drop for InstallTask {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            self.control.cancel();
            let _ = worker.join();
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Copying,
    Paused,
    Cancelled,
    Publishing,
}

#[derive(Default)]
struct Control {
    phase: Mutex<Phase>,
    changed: Condvar,
    progress: AtomicU8,
}

impl Control {
    fn phase(&self) -> MutexGuard<'_, Phase> {
        self.phase.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn cancel(&self) {
        let mut phase = self.phase();
        if *phase != Phase::Publishing {
            *phase = Phase::Cancelled;
            self.changed.notify_all();
        }
    }

    fn wait_for_copy(&self) -> InstallResult<MutexGuard<'_, Phase>> {
        let phase = self
            .changed
            .wait_while(self.phase(), |phase| *phase == Phase::Paused)
            .unwrap_or_else(PoisonError::into_inner);
        if *phase == Phase::Cancelled {
            return Err(InstallError::Cancelled);
        }
        Ok(phase)
    }

    fn checkpoint(&self) -> InstallResult {
        drop(self.wait_for_copy()?);
        Ok(())
    }

    fn begin_publish(&self) -> InstallResult {
        *self.wait_for_copy()? = Phase::Publishing;
        Ok(())
    }
}

fn install(
    path: &Path,
    control: &Control,
    executable: &Path,
    register: impl FnOnce(&Package) -> IntegrationResult,
) -> InstallResult<Package> {
    let mut changes = Changes::default();
    let result =
        stage_package(path, control, &mut changes, executable).and_then(|(stage, package)| {
            control.begin_publish()?;
            publish_package(&stage, &package.root)?;
            changes.published(&stage, &package.root);
            register(&package).map_err(InstallError::Failed)?;
            Ok(package)
        });
    let package = changes.finish(result)?;
    control.progress.store(100, Ordering::Relaxed);
    Ok(package)
}

fn stage_package(
    path: &Path,
    control: &Control,
    changes: &mut Changes,
    executable: &Path,
) -> InstallResult<(PathBuf, Package)> {
    control.checkpoint()?;
    let target = prepare_destination(path, control, changes)?;
    match target.join(PACKAGE_DIR).symlink_metadata() {
        Ok(_) => return Err(package_exists()),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(InstallError::directory_io("无法检查安装目录", error)),
    }

    let package = Package::new(target.join(PACKAGE_DIR)).map_err(InstallError::Failed)?;
    let stage = changes.create_stage(&target, control)?;
    write_payload(&stage, control, changes, executable, &package.id)?;
    Ok((stage, package))
}

fn publish_package(stage: &Path, destination: &Path) -> InstallResult {
    let stage_path = directory::wide_path(stage);
    let destination_path = directory::wide_path(destination);
    // SAFETY: Both buffers are NUL-terminated absolute paths and outlive the call.
    // MoveFileW only publishes the staged directory if the destination name is free.
    let moved = unsafe {
        MoveFileW(
            PCWSTR(stage_path.as_ptr()),
            PCWSTR(destination_path.as_ptr()),
        )
    };
    moved.map_err(|error| {
        if destination.symlink_metadata().is_ok() {
            package_exists()
        } else {
            InstallError::directory_io("无法将示例包移入安装目录", error.into())
        }
    })
}

fn prepare_destination(
    path: &Path,
    control: &Control,
    changes: &mut Changes,
) -> InstallResult<PathBuf> {
    let directory = directory::resolve(path)
        .map_err(|_| InstallError::Directory("无法访问安装目录，请检查路径。".to_owned()))?;
    let missing = directory
        .path
        .strip_prefix(&directory.existing_parent)
        .map_err(|_| InstallError::Directory("无法识别安装目录，请检查路径。".to_owned()))?;
    let mut target = directory
        .existing_parent
        .canonicalize()
        .map_err(|error| InstallError::directory_io("无法定位安装目录", error))?;
    for part in missing.components() {
        control.checkpoint()?;
        target.push(part.as_os_str());
        match fs::create_dir(&target) {
            Ok(()) => changes
                .created
                .push(Created::TargetDirectory(target.clone())),
            Err(error)
                if error.kind() == ErrorKind::AlreadyExists
                    && target.symlink_metadata().is_ok_and(|metadata| {
                        metadata.is_dir()
                            && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
                    }) => {}
            Err(error) => {
                return Err(InstallError::directory_io(
                    "无法创建安装目录，请检查写入权限",
                    error,
                ));
            }
        }
    }
    Ok(target)
}

fn package_exists() -> InstallError {
    InstallError::Directory("安装目录中已有「示例包」。请选择其他目录。".to_owned())
}

fn write_payload(
    stage: &Path,
    control: &Control,
    changes: &mut Changes,
    executable: &Path,
    id: &str,
) -> InstallResult {
    control.checkpoint()?;
    let launcher =
        File::open(executable).map_err(|error| InstallError::io("无法打开示例启动程序", error))?;
    let launcher_size = launcher
        .metadata()
        .map_err(|error| InstallError::io("无法读取示例启动程序大小", error))?
        .len();
    let sample_bytes: u64 = PAYLOAD.iter().map(|(_, bytes)| bytes.len() as u64).sum();
    let mut progress = CopyProgress {
        control,
        written: 0,
        total: sample_bytes + launcher_size + id.len() as u64,
    };
    let resources = stage.join("资源");
    fs::create_dir(&resources)
        .map_err(|error| InstallError::directory_io("无法创建示例资源目录", error))?;
    changes.created.push(Created::StageDirectory(resources));
    for (name, data) in PAYLOAD {
        write_file(stage.join(name), *data, changes, &mut progress)?;
    }
    write_file(stage.join(PACKAGE_EXE), launcher, changes, &mut progress)?;
    write_file(
        stage.join(PACKAGE_ID),
        id.as_bytes(),
        changes,
        &mut progress,
    )
}

struct CopyProgress<'a> {
    control: &'a Control,
    written: u64,
    total: u64,
}

fn write_file(
    path: PathBuf,
    mut input: impl Read,
    changes: &mut Changes,
    progress: &mut CopyProgress<'_>,
) -> InstallResult {
    progress.control.checkpoint()?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| InstallError::io("无法创建示例文件", error))?;
    changes.created.push(Created::File(path));
    let mut buffer = [0; COPY_CHUNK_SIZE];
    loop {
        progress.control.checkpoint()?;
        let size = input
            .read(&mut buffer)
            .map_err(|error| InstallError::io("无法读取示例文件", error))?;
        if size == 0 {
            break;
        }
        file.write_all(&buffer[..size])
            .map_err(|error| InstallError::io("无法写入文件，请检查可用空间和写入权限", error))?;
        progress.written += size as u64;
        let percent = (progress.written * 100 / progress.total).min(99) as u8;
        progress.control.progress.store(percent, Ordering::Relaxed);
    }
    file.sync_all()
        .map_err(|error| InstallError::io("无法保存示例文件", error))?;
    Ok(())
}

enum Created {
    File(PathBuf),
    StageDirectory(PathBuf),
    TargetDirectory(PathBuf),
}

#[derive(Default)]
struct Changes {
    created: Vec<Created>,
}

impl Changes {
    fn published(&mut self, stage: &Path, destination: &Path) {
        for entry in &mut self.created {
            if let Created::File(path) | Created::StageDirectory(path) = entry
                && let Ok(relative) = path.strip_prefix(stage)
            {
                *path = destination.join(relative);
            }
        }
    }

    fn finish<T>(&mut self, result: InstallResult<T>) -> InstallResult<T> {
        let error = match result {
            Ok(value) => {
                self.created.clear();
                return Ok(value);
            }
            Err(error) => error,
        };
        let Err(cleanup) = self.rollback() else {
            return Err(error);
        };
        let note = io_message("部分临时文件或目录未能清理，请检查安装目录", cleanup);
        Err(match error {
            InstallError::Cancelled => InstallError::Failed(format!("安装已取消。\n{note}")),
            InstallError::Directory(message) => {
                InstallError::Directory(format!("{message}\n{note}"))
            }
            InstallError::Failed(message) => InstallError::Failed(format!("{message}\n{note}")),
        })
    }

    fn create_stage(&mut self, target: &Path, control: &Control) -> InstallResult<PathBuf> {
        loop {
            control.checkpoint()?;
            let index = NEXT_STAGE.fetch_add(1, Ordering::Relaxed);
            let path = target.join(format!(".install-rs-{}-{index}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    self.created.push(Created::StageDirectory(path.clone()));
                    return Ok(path);
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(InstallError::directory_io(
                        "无法创建临时目录，请检查写入权限",
                        error,
                    ));
                }
            }
        }
    }

    fn rollback(&mut self) -> io::Result<()> {
        let mut first_error = None;
        for entry in self.created.drain(..).rev() {
            let result = match entry {
                Created::File(path) => fs::remove_file(path),
                Created::StageDirectory(path) => fs::remove_dir(path),
                Created::TargetDirectory(path) => fs::remove_dir(path).or_else(|error| {
                    if error.kind() == ErrorKind::DirectoryNotEmpty {
                        Ok(())
                    } else {
                        Err(error)
                    }
                }),
            };
            if let Err(error) = result
                && error.kind() != ErrorKind::NotFound
                && first_error.is_none()
            {
                first_error = Some(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        let _ = self.rollback();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestDirectory(PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
            let mut changes = Changes::default();
            let path = changes
                .create_stage(executable.parent().unwrap(), &Control::default())
                .unwrap();
            changes.created.clear();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            if self.0.canonicalize().is_ok_and(|path| path == self.0) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
    }

    fn install_sample(path: &Path, control: &Control) -> InstallResult<Package> {
        install(path, control, &std::env::current_exe().unwrap(), |_| Ok(()))
    }

    #[test]
    fn installs_complete_payload_and_preserves_existing_files() {
        let test = TestDirectory::new();
        let target = test.0.join("安装 目录");
        fs::create_dir(&target).unwrap();
        let existing = target.join("原有文件.txt");
        fs::write(&existing, b"keep").unwrap();

        let control = Control::default();
        let package = install_sample(&target, &control).unwrap();

        assert_eq!(control.progress.load(Ordering::Relaxed), 100);
        for (name, bytes) in PAYLOAD {
            assert_eq!(
                fs::read(target.join(PACKAGE_DIR).join(name)).unwrap(),
                *bytes
            );
        }
        assert_eq!(fs::read(&existing).unwrap(), b"keep");
        assert!(package.executable().is_file());
        assert_eq!(Package::read(&package.root).unwrap().id, package.id);
        assert_eq!(fs::read_dir(&target).unwrap().count(), 2);
    }

    #[test]
    fn cancellation_after_staging_removes_created_files_and_directories() {
        let test = TestDirectory::new();
        let existing = test.0.join("原有文件.txt");
        fs::write(&existing, b"keep").unwrap();
        let target = test.0.join("新的目录").join("安装 目录");
        let control = Control::default();
        let mut changes = Changes::default();
        let executable = std::env::current_exe().unwrap();
        let (stage, _) = stage_package(&target, &control, &mut changes, &executable).unwrap();
        assert!(stage.join("使用说明.txt").is_file());
        assert_eq!(control.progress.load(Ordering::Relaxed), 99);

        control.cancel();
        let result = changes.finish(control.begin_publish());

        assert!(matches!(result, Err(InstallError::Cancelled)));
        assert!(!test.0.join("新的目录").exists());
        assert_eq!(fs::read(&existing).unwrap(), b"keep");
    }

    #[test]
    fn failure_after_staging_preserves_a_destination_created_during_copy() {
        let test = TestDirectory::new();
        let control = Control::default();
        let mut changes = Changes::default();
        let executable = std::env::current_exe().unwrap();
        let (stage, _) = stage_package(&test.0, &control, &mut changes, &executable).unwrap();
        let destination = test.0.join(PACKAGE_DIR);
        fs::create_dir(&destination).unwrap();
        let existing = destination.join("原有文件.txt");
        fs::write(&existing, b"keep").unwrap();

        let result = changes.finish(publish_package(&stage, &destination));

        assert!(matches!(result, Err(InstallError::Directory(_))));
        assert!(!stage.exists());
        assert_eq!(fs::read(&existing).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&destination).unwrap().count(), 1);
    }

    #[test]
    fn simultaneous_attempts_publish_only_one_complete_package() {
        let test = TestDirectory::new();
        let target = test.0.join("安装 目录");
        thread::scope(|scope| {
            let first = scope.spawn(|| install_sample(&target, &Control::default()));
            let second = scope.spawn(|| install_sample(&target, &Control::default()));
            let results = [first.join().unwrap(), second.join().unwrap()];
            assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
            assert!(
                results
                    .iter()
                    .any(|result| matches!(result, Err(InstallError::Directory(_))))
            );
        });

        for (name, bytes) in PAYLOAD {
            assert_eq!(
                fs::read(target.join(PACKAGE_DIR).join(name)).unwrap(),
                *bytes
            );
        }
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
    }

    #[test]
    fn keeps_existing_files_when_uninstall_registration_fails() {
        let test = TestDirectory::new();
        let keep = test.0.join("原有文件.txt");
        fs::write(&keep, b"keep").unwrap();
        let executable = std::env::current_exe().unwrap();
        let result = install(&test.0, &Control::default(), &executable, |_| {
            Err("卸载登记不可写".to_owned())
        });
        assert!(matches!(result, Err(InstallError::Failed(_))));
        assert_eq!(fs::read(&keep).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&test.0).unwrap().count(), 1);
    }
}

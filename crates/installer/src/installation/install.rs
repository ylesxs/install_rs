use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use install_rs_bundle::{Bundle, RECEIPT, UNINSTALLER_EXE};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, MoveFileW};
use windows::core::PCWSTR;

use crate::WELCOME_IMAGE;
use crate::i18n::{self, INSTALLED_LANGUAGE, format_text, tr};
use crate::installation::directory;
use crate::installation::integration::{
    IntegrationResult, PACKAGE_DIR, PACKAGE_EXE, PACKAGE_ID, Package,
};
use crate::installation::receipt::Receipt;

pub(crate) const SAMPLE_README: &str = "README.txt";
pub(crate) const SAMPLE_IMAGE: &str = r"resources\welcome.png";
pub(crate) const SAMPLE_RESOURCES: &str = "resources";
const COPY_CHUNK_SIZE: usize = 64 * 1024;
static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub(crate) enum InstallError {
    Cancelled,
    Directory(String),
    Failed(String),
}

impl InstallError {
    fn io(key: &'static str, error: io::Error) -> Self {
        Self::Failed(io_message(key, error))
    }

    fn directory_io(key: &'static str, error: io::Error) -> Self {
        Self::Directory(io_message(key, error))
    }
}

fn io_message(key: &'static str, error: io::Error) -> String {
    let message = tr(key);
    match error.raw_os_error() {
        Some(code) => format_text("error.os", &[("message", &message), ("code", &code)]),
        None => format_text("error.simple", &[("message", &message)]),
    }
}

type InstallResult<T = ()> = Result<T, InstallError>;

pub(crate) struct InstallTask {
    control: Arc<Control>,
    worker: Option<JoinHandle<InstallResult<Package>>>,
}

impl InstallTask {
    pub(crate) fn start(destination: PathBuf, bundle: Option<Arc<Bundle>>) -> io::Result<Self> {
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
                    bundle.as_deref(),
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
            return Some(self.worker.take()?.join().unwrap_or_else(|_| {
                Err(InstallError::Failed(tr("install.interrupted").to_owned()))
            }));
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
    bundle: Option<&Bundle>,
    register: impl FnOnce(&Package) -> IntegrationResult,
) -> InstallResult<Package> {
    let mut changes = Changes::default();
    let result = stage_package(path, control, &mut changes, executable, bundle).and_then(
        |(stage, package)| {
            control.begin_publish()?;
            publish_package(&stage, &package.root)?;
            changes.published(&stage, &package.root);
            register(&package).map_err(InstallError::Failed)?;
            Ok(package)
        },
    );
    let package = changes.finish(result)?;
    control.progress.store(100, Ordering::Relaxed);
    Ok(package)
}

fn stage_package(
    path: &Path,
    control: &Control,
    changes: &mut Changes,
    executable: &Path,
    bundle: Option<&Bundle>,
) -> InstallResult<(PathBuf, Package)> {
    control.checkpoint()?;
    let folder = bundle.map_or(PACKAGE_DIR, |bundle| {
        bundle.settings.install_folder.as_str()
    });
    let parent = path
        .parent()
        .filter(|_| {
            bundle.is_some()
                && path
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case(folder))
        })
        .unwrap_or(path);
    let target = prepare_destination(parent, control, changes)?;
    let destination = target.join(folder);
    match destination.symlink_metadata() {
        Ok(_) => return Err(package_exists(folder)),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(InstallError::directory_io("install.inspect_dir", error)),
    }

    let mut package = Package::new(destination).map_err(InstallError::Failed)?;
    let stage = changes.create_stage(&target, control)?;
    if let Some(bundle) = bundle {
        let receipt = Receipt::new(bundle, &i18n::snapshot());
        write_bundle(
            &stage,
            control,
            changes,
            executable,
            bundle,
            &receipt,
            &package.id,
        )?;
        package.receipt = Some(Box::new(receipt));
    } else {
        write_payload(&stage, control, changes, executable, &package.id)?;
    }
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
            package_exists(
                destination
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(PACKAGE_DIR),
            )
        } else {
            InstallError::directory_io("install.publish", error.into())
        }
    })
}

fn prepare_destination(
    path: &Path,
    control: &Control,
    changes: &mut Changes,
) -> InstallResult<PathBuf> {
    let directory = directory::resolve(path)
        .map_err(|_| InstallError::Directory(tr("install.dir_unavailable").to_owned()))?;
    let missing = directory
        .path
        .strip_prefix(&directory.existing_parent)
        .map_err(|_| InstallError::Directory(tr("install.dir_unknown").to_owned()))?;
    let mut target = directory
        .existing_parent
        .canonicalize()
        .map_err(|error| InstallError::directory_io("install.locate_dir", error))?;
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
                return Err(InstallError::directory_io("install.create_dir", error));
            }
        }
    }
    Ok(target)
}

fn package_exists(folder: &str) -> InstallError {
    InstallError::Directory(format_text(
        "install.package_exists",
        &[("folder", &folder)],
    ))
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
        File::open(executable).map_err(|error| InstallError::io("install.open_launcher", error))?;
    let launcher_size = launcher
        .metadata()
        .map_err(|error| InstallError::io("install.launcher_size", error))?
        .len();
    let language = i18n::snapshot();
    let files: [(&str, &[u8]); 3] = [
        (SAMPLE_README, i18n::sample_readme()),
        (SAMPLE_IMAGE, &WELCOME_IMAGE),
        (INSTALLED_LANGUAGE, language.as_bytes()),
    ];
    let sample_bytes: u64 = files.iter().map(|(_, bytes)| bytes.len() as u64).sum();
    let mut progress = CopyProgress {
        control,
        written: 0,
        total: sample_bytes + launcher_size + id.len() as u64,
    };
    let resources = stage.join(SAMPLE_RESOURCES);
    fs::create_dir(&resources)
        .map_err(|error| InstallError::directory_io("install.create_resources", error))?;
    changes.created.push(Created::StageDirectory(resources));
    for (name, data) in files {
        write_file(stage.join(name), data, changes, &mut progress)?;
    }
    write_file(stage.join(PACKAGE_EXE), launcher, changes, &mut progress)?;
    write_file(
        stage.join(PACKAGE_ID),
        id.as_bytes(),
        changes,
        &mut progress,
    )
}

fn write_bundle(
    stage: &Path,
    control: &Control,
    changes: &mut Changes,
    image: &Path,
    bundle: &Bundle,
    receipt: &Receipt,
    id: &str,
) -> InstallResult {
    let mut source =
        File::open(image).map_err(|error| InstallError::io("install.open_launcher", error))?;
    let record = receipt
        .encode()
        .map_err(|error| InstallError::io("install.create_file", error))?;
    let total = bundle
        .settings
        .payload(&bundle.index)
        .map(|(entry, _)| entry.length)
        .chain([bundle.engine_len, record.len() as u64, id.len() as u64])
        .try_fold(0_u64, u64::checked_add)
        .ok_or_else(|| {
            InstallError::io(
                "install.read_file",
                io::Error::new(ErrorKind::InvalidData, "bundle data is too large"),
            )
        })?;
    let mut progress = CopyProgress {
        control,
        written: 0,
        total,
    };
    for (entry, relative) in bundle.settings.payload(&bundle.index) {
        control.checkpoint()?;
        let path = stage.join(relative);
        if entry.directory {
            fs::create_dir(&path)
                .map_err(|error| InstallError::io("install.create_resources", error))?;
            changes.created.push(Created::StageDirectory(path));
        } else {
            let input = bundle
                .open_entry(&mut source, entry)
                .map_err(|error| InstallError::io("install.read_file", error))?;
            write_sized_file(path, input, entry.length, changes, &mut progress)?;
        }
    }
    source
        .seek(SeekFrom::Start(0))
        .map_err(|error| InstallError::io("install.open_launcher", error))?;
    write_sized_file(
        stage.join(UNINSTALLER_EXE),
        source.take(bundle.engine_len),
        bundle.engine_len,
        changes,
        &mut progress,
    )?;
    write_file(
        stage.join(PACKAGE_ID),
        id.as_bytes(),
        changes,
        &mut progress,
    )?;
    write_file(
        stage.join(RECEIPT),
        record.as_slice(),
        changes,
        &mut progress,
    )
}

fn write_sized_file(
    path: PathBuf,
    input: impl Read,
    size: u64,
    changes: &mut Changes,
    progress: &mut CopyProgress<'_>,
) -> InstallResult {
    let start = progress.written;
    write_file(path, input, changes, progress)?;
    if progress.written - start != size {
        return Err(InstallError::io(
            "install.read_file",
            io::Error::from(ErrorKind::UnexpectedEof),
        ));
    }
    Ok(())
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
        .map_err(|error| InstallError::io("install.create_file", error))?;
    changes.created.push(Created::File(path));
    let mut buffer = [0; COPY_CHUNK_SIZE];
    loop {
        progress.control.checkpoint()?;
        let size = input
            .read(&mut buffer)
            .map_err(|error| InstallError::io("install.read_file", error))?;
        if size == 0 {
            break;
        }
        file.write_all(&buffer[..size])
            .map_err(|error| InstallError::io("install.write_file", error))?;
        progress.written += size as u64;
        let percent =
            (u128::from(progress.written) * 100 / u128::from(progress.total)).min(99) as u8;
        progress.control.progress.store(percent, Ordering::Relaxed);
    }
    file.sync_all()
        .map_err(|error| InstallError::io("install.save_file", error))?;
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
        let note = io_message("install.cleanup", cleanup);
        Err(match error {
            InstallError::Cancelled => {
                InstallError::Failed(format!("{}\n{note}", tr("page.cancelled")))
            }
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
                    return Err(InstallError::directory_io("install.create_temp", error));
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
        install(
            path,
            control,
            &std::env::current_exe().unwrap(),
            None,
            |_| Ok(()),
        )
    }

    fn check_sample_files(path: &Path) {
        assert_eq!(
            fs::read(path.join(SAMPLE_README)).unwrap(),
            i18n::sample_readme()
        );
        assert_eq!(
            fs::read(path.join(SAMPLE_IMAGE)).unwrap(),
            &WELCOME_IMAGE[..]
        );
        assert_eq!(
            fs::read_to_string(path.join(INSTALLED_LANGUAGE)).unwrap(),
            i18n::snapshot()
        );
    }

    #[test]
    fn installs_bundle_into_the_selected_product_folder_once() {
        use install_rs_bundle::{Index, write_footer};

        let test = TestDirectory::new();
        let path = test.0.join("installer.exe");
        let index = Index {
            config: "product_name=示例应用 My App".to_owned(),
            entries: Vec::new(),
        };
        let mut image = File::create(&path).unwrap();
        let template = b"installer";
        image.write_all(template).unwrap();
        write_footer(&mut image, template.len() as u64, &index).unwrap();
        drop(image);

        let bundle = Bundle::open(&path).unwrap().unwrap();
        let destination = test.0.join("示例应用 My App");
        let package = install(
            &destination,
            &Control::default(),
            &path,
            Some(&bundle),
            |_| Ok(()),
        )
        .unwrap();

        assert_eq!(package.root, destination);
        let uninstaller = destination.join(UNINSTALLER_EXE);
        assert!(uninstaller.is_file());
        assert_eq!(
            Package::read(&destination).unwrap().executable(),
            uninstaller
        );
        assert!(!destination.join("示例应用 My App").exists());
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
        check_sample_files(&package.root);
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
        let (stage, _) = stage_package(&target, &control, &mut changes, &executable, None).unwrap();
        assert!(stage.join(SAMPLE_README).is_file());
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
        let (stage, _) = stage_package(&test.0, &control, &mut changes, &executable, None).unwrap();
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

        check_sample_files(&target.join(PACKAGE_DIR));
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
    }

    #[test]
    fn keeps_existing_files_when_uninstall_registration_fails() {
        let test = TestDirectory::new();
        let keep = test.0.join("原有文件.txt");
        fs::write(&keep, b"keep").unwrap();
        let executable = std::env::current_exe().unwrap();
        let result = install(&test.0, &Control::default(), &executable, None, |_| {
            Err("卸载登记不可写".to_owned())
        });
        assert!(matches!(result, Err(InstallError::Failed(_))));
        assert_eq!(fs::read(&keep).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&test.0).unwrap().count(), 1);
    }
}

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use install_rs_bundle::{Bundle, RECEIPT, UNINSTALLER_EXE};
use windows::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_DELETE, MoveFileW,
};
use windows::core::PCWSTR;

use crate::i18n::{self, format_text, tr};
use crate::installation::directory;
use crate::installation::integration::{
    IntegrationResult, PACKAGE_ID, Package, Registration, unique_id,
};
use crate::installation::receipt::Receipt;
use crate::installation::upgrade::{Previous, Source};

mod running;

const COPY_CHUNK_SIZE: usize = 64 * 1024;
static NEXT_STAGE: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub(crate) enum InstallError {
    Cancelled,
    Directory(String),
    InUse(String),
    Failed(String),
}

impl InstallError {
    fn in_use() -> Self {
        Self::InUse(format_text(
            "upgrade.in_use",
            &[("product", &tr("app.display_name"))],
        ))
    }

    fn replacing(error: io::Error) -> Self {
        match error.raw_os_error().map(|code| code as u32) {
            Some(code) if code == ERROR_SHARING_VIOLATION.0 || code == ERROR_LOCK_VIOLATION.0 => {
                Self::in_use()
            }
            _ => Self::io("upgrade.busy", error),
        }
    }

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
    pub(crate) fn start(
        destination: PathBuf,
        bundle: Arc<Bundle>,
        previous: Option<Previous>,
    ) -> io::Result<Self> {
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
                    &bundle,
                    previous.as_ref(),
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
    bundle: &Bundle,
    previous: Option<&Previous>,
    register: impl FnOnce(&Package) -> IntegrationResult,
) -> InstallResult<Package> {
    if Previous::find(&bundle.settings)
        .map_err(InstallError::Failed)?
        .as_ref()
        != previous
    {
        return Err(InstallError::Failed(
            tr("registry.installation_mismatch").to_owned(),
        ));
    }
    let mut changes = Changes::default();
    let result = stage_package(path, control, &mut changes, executable, bundle, previous).and_then(
        |(stage, package)| {
            if let Some(previous) = previous {
                // Do not interrupt the application until the replacement is staged and the
                // original registration is still valid. Recheck it after waiting for exit.
                previous
                    .open(&bundle.settings)
                    .map_err(InstallError::Failed)?;
                let exe = bundle.settings.app_exe.as_deref().ok_or_else(|| {
                    InstallError::Failed(tr("registry.installation_mismatch").to_owned())
                })?;
                running::close(&previous.root.join(exe), control)?;
                control.begin_publish()?;
                let key = previous
                    .open(&bundle.settings)
                    .map_err(InstallError::Failed)?;
                replace(
                    &stage,
                    &package,
                    previous,
                    &mut changes,
                    control,
                    |changes| {
                        if !previous.same_folder(&package.root) {
                            package.relocate_integration(previous, &key, changes)?;
                        }
                        package.write_registration(&key, matches!(previous.source, Source::Nsis(_)))
                    },
                )?;
                changes.discard_stage(&stage);
                if !previous.same_folder(&package.root) {
                    // Leave the original directory intact if it still contains user files.
                    let _ = fs::remove_dir(&previous.root);
                } else if matches!(previous.source, Source::Nsis(_)) {
                    // The upgrade is committed. An inaccessible menu must not roll back the payload.
                    let _ = super::upgrade::legacy_menu(&package, false);
                }
            } else {
                control.begin_publish()?;
                publish_package(&stage, &package.root)?;
                changes.published(&stage, &package.root);
                register(&package).map_err(InstallError::Failed)?;
            }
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
    bundle: &Bundle,
    previous: Option<&Previous>,
) -> InstallResult<(PathBuf, Package)> {
    control.checkpoint()?;
    let destination = if let Some(previous) = previous {
        let selected = previous
            .destination(path)
            .map_err(InstallError::Directory)?;
        let destination = prepare_destination(&selected, control, changes)?;
        if !previous.same_folder(&destination) && !super::upgrade::empty_directory(&destination) {
            return Err(InstallError::Directory(tr("upgrade.location").to_owned()));
        }
        destination
    } else {
        let folder = bundle.settings.install_folder.as_str();
        let parent = path
            .parent()
            .filter(|_| {
                path.file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case(folder))
            })
            .unwrap_or(path);
        let destination = prepare_destination(parent, control, changes)?.join(folder);
        match destination.symlink_metadata() {
            Ok(_) => return Err(package_exists(folder)),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(InstallError::directory_io("install.inspect_dir", error)),
        }
        destination
    };

    let folder = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| InstallError::Directory(tr("directory.invalid").to_owned()))?;
    let scope = previous.map(|old| old.scope).unwrap_or_default();
    let receipt = Receipt::new(bundle, &i18n::snapshot(), folder, scope);
    let parent = destination
        .parent()
        .ok_or_else(|| InstallError::Directory(tr("directory.invalid").to_owned()))?;
    let stage = changes.create_stage(parent, control)?;
    let mut package = Package::new(destination, receipt).map_err(InstallError::Failed)?;
    if let Some(Previous {
        source: Source::InstallRs(id),
        ..
    }) = previous
    {
        package.id.clone_from(id);
    }
    write_bundle(
        &stage,
        control,
        changes,
        executable,
        bundle,
        &package.receipt,
        &package.id,
    )?;
    Ok((stage, package))
}

fn publish_package(stage: &Path, destination: &Path) -> InstallResult {
    move_new(stage, destination).map_err(|error| {
        if destination.symlink_metadata().is_ok() {
            let name = destination
                .file_name()
                .unwrap_or(destination.as_os_str())
                .to_string_lossy();
            package_exists(&name)
        } else {
            InstallError::directory_io("install.publish", error)
        }
    })
}

fn move_new(stage: &Path, destination: &Path) -> io::Result<()> {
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
    moved.map_err(Into::into)
}

// Move only known files into a private staging directory. A failed move or registry
// update unwinds the same journal as a cancelled fresh install, in reverse order.
fn replace(
    stage: &Path,
    package: &Package,
    previous: &Previous,
    changes: &mut Changes,
    control: &Control,
    register: impl FnOnce(&mut Changes) -> IntegrationResult,
) -> InstallResult {
    let root = &package.root;
    let moving = !previous.same_folder(root);
    if moving && !super::upgrade::empty_directory(root) {
        return Err(InstallError::Directory(tr("upgrade.location").to_owned()));
    }
    // Keep each rename on its own volume, including when the selected drive changed.
    let backup = changes.create_stage(if moving { &previous.root } else { stage }, control)?;
    let mut save = |name: &str| -> InstallResult {
        let Some(path) =
            super::maintenance::owned_path(&previous.root, name).map_err(InstallError::Failed)?
        else {
            return Ok(());
        };
        match path.symlink_metadata() {
            Ok(meta)
                if meta.is_file()
                    && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            _ => return Err(package_exists(name)),
        }
        // A mapped Electron executable may be renameable while it is running.
        // Package::lock already holds the marker exclusively and allows renaming.
        let _guard = if name == PACKAGE_ID {
            None
        } else {
            Some(
                OpenOptions::new()
                    .write(true)
                    .share_mode(FILE_SHARE_DELETE.0)
                    .open(&path)
                    .map_err(InstallError::replacing)?,
            )
        };
        let saved = backup.join(changes.created.len().to_string());
        move_new(&path, &saved).map_err(InstallError::replacing)?;
        changes.created.push(Created::Saved {
            saved,
            original: path,
        });
        Ok(())
    };
    let entries = &package.receipt.index.entries;
    let _lock;
    let old;
    let previous_entries;
    match &previous.source {
        Source::InstallRs(id) => {
            old = Package::read(&previous.root).map_err(InstallError::Failed)?;
            if old.id != *id {
                return Err(InstallError::Failed(
                    tr("registry.installation_mismatch").to_owned(),
                ));
            }
            _lock = old.lock().map_err(InstallError::Failed)?;
            old.registration(super::integration::UNINSTALL_KEY)
                .map_err(InstallError::Failed)?;
            previous_entries = &old.receipt.index.entries;
            save(UNINSTALLER_EXE)?;
            save(RECEIPT)?;
            if moving {
                save(PACKAGE_ID)?;
            }
        }
        Source::Nsis(uninstaller) => {
            // NSIS has no receipt. Never infer ownership of the entire installation tree.
            save(uninstaller)?;
            previous_entries = entries;
        }
    }
    for entry in previous_entries {
        if !entry.directory {
            save(&entry.path)?;
        }
    }

    let publish = |name: &str, changes: &mut Changes| -> InstallResult {
        let path = root.join(name);
        move_new(&stage.join(name), &path)
            .map_err(|error| InstallError::io("install.publish", error))?;
        changes.created.push(Created::File(path));
        Ok(())
    };
    for entry in entries {
        if entry.directory {
            let path = root.join(&entry.path);
            match fs::create_dir(&path) {
                Ok(()) => changes.created.push(Created::TargetDirectory(path)),
                Err(error)
                    if error.kind() == ErrorKind::AlreadyExists
                        && path.symlink_metadata().is_ok_and(|meta| {
                            meta.is_dir()
                                && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
                        }) => {}
                Err(error) => return Err(InstallError::io("install.create_dir", error)),
            }
        } else {
            publish(&entry.path, changes)?;
        }
    }
    if moving || matches!(previous.source, Source::Nsis(_)) {
        publish(PACKAGE_ID, changes)?;
    }
    publish(UNINSTALLER_EXE, changes)?;
    publish(RECEIPT, changes)?;
    register(changes).map_err(InstallError::Failed)?;
    if moving {
        for entry in previous_entries
            .iter()
            .rev()
            .filter(|entry| entry.directory)
        {
            if let Ok(Some(path)) = super::maintenance::owned_path(&previous.root, &entry.path)
                && super::upgrade::empty_directory(&path)
            {
                let _ = fs::remove_dir(path);
            }
        }
    }
    Ok(())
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
    Saved {
        saved: PathBuf,
        original: PathBuf,
    },
    Registry {
        key: Registration,
        name: OsString,
        value: OsString,
    },
    File(PathBuf),
    StageDirectory(PathBuf),
    TargetDirectory(PathBuf),
}

#[derive(Default)]
pub(super) struct Changes {
    created: Vec<Created>,
}

impl Changes {
    pub(super) fn replace_value(
        &mut self,
        key: Registration,
        name: &OsStr,
        value: OsString,
        replacement: Option<&OsStr>,
    ) -> IntegrationResult {
        let wide = directory::wide_path(Path::new(name));
        match replacement {
            Some(text) => key.set(PCWSTR(wide.as_ptr()), text)?,
            None => key.delete(PCWSTR(wide.as_ptr()))?,
        }
        self.created.push(Created::Registry {
            key,
            name: name.to_owned(),
            value,
        });
        Ok(())
    }

    // Keep original shortcuts beside their source to allow rollback across drives.
    pub(super) fn save_link(&mut self, path: &Path) -> IntegrationResult {
        let saved = path.with_file_name(format!(".install-rs-{}.bak", unique_id()?));
        move_new(path, &saved).map_err(|e| i18n::error("link.remove", e))?;
        self.created.push(Created::Saved {
            saved,
            original: path.to_owned(),
        });
        Ok(())
    }

    pub(super) fn created_link(&mut self, path: &Path) {
        self.created.push(Created::File(path.to_owned()));
    }

    fn discard_stage(&self, stage: &Path) {
        for entry in self.created.iter().rev() {
            match entry {
                Created::Saved { saved, .. } => {
                    let _ = fs::remove_file(saved);
                }
                Created::File(path) if path.starts_with(stage) => {
                    let _ = fs::remove_file(path);
                }
                Created::StageDirectory(path) => {
                    let _ = fs::remove_dir(path);
                }
                _ => {}
            }
        }
    }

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
            InstallError::InUse(message) => InstallError::InUse(format!("{message}\n{note}")),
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
                Created::Saved { saved, original } => move_new(&saved, &original),
                Created::Registry { key, name, value } => {
                    let name = directory::wide_path(Path::new(&name));
                    key.set(PCWSTR(name.as_ptr()), &value)
                        .map_err(io::Error::other)
                }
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

    const APP_FOLDER: &str = "测试应用 My App";
    const PAYLOAD_FILE: &str = "data.txt";
    const PAYLOAD: &[u8] = b"application data for installation tests";

    struct TestBundle {
        _directory: TestDirectory,
        image: PathBuf,
        bundle: Bundle,
    }

    impl TestBundle {
        fn new() -> Self {
            use install_rs_bundle::{Compression, Entry, Index, write_footer};

            let directory = TestDirectory::new();
            let image = directory.0.join("installer.exe");
            let index = Index {
                config: format!("product_name={APP_FOLDER}"),
                entries: vec![Entry::new(
                    PAYLOAD_FILE.to_owned(),
                    false,
                    PAYLOAD.len() as u64,
                )],
            };
            let template = b"installer";
            let mut output = File::create(&image).unwrap();
            output.write_all(template).unwrap();
            output.write_all(PAYLOAD).unwrap();
            write_footer(
                &mut output,
                template.len() as u64,
                &index,
                Compression::Zlib,
            )
            .unwrap();
            drop(output);

            let bundle = Bundle::open(&image).unwrap().unwrap();
            Self {
                _directory: directory,
                image,
                bundle,
            }
        }

        fn install(&self, path: &Path, control: &Control) -> InstallResult<Package> {
            install(path, control, &self.image, &self.bundle, None, |_| Ok(()))
        }
    }

    #[test]
    fn choosing_an_update_folder_suggests_a_safe_destination_before_confirmation() {
        use crate::installation::integration::shell_path;
        let test = TestDirectory::new();
        let parent = shell_path(&test.0);
        let old = Previous {
            root: parent.join("Old"),
            scope: Default::default(),
            source: Source::Nsis("uninst.exe".into()),
        };
        fs::create_dir(&old.root).unwrap();
        fs::write(old.root.join("Chat.exe"), PAYLOAD).unwrap();
        let pick = |path: &Path| old.picked_directory(path.to_owned(), APP_FOLDER);
        assert_eq!(pick(&old.root), old.root);
        let drive = parent.ancestors().last().unwrap();
        assert_eq!(pick(drive), drive.join(APP_FOLDER));
        let custom = parent.join("自选目录");
        fs::create_dir(&custom).unwrap();
        assert_eq!(pick(&custom), custom);
        fs::write(custom.join("keep.txt"), b"existing").unwrap();
        let suggested = custom.join(APP_FOLDER);
        assert_eq!(pick(&custom), suggested);
        assert_eq!(old.destination(&suggested).unwrap(), suggested);
        assert!(!suggested.exists());
        fs::create_dir(&suggested).unwrap();
        fs::write(suggested.join("keep.txt"), b"existing").unwrap();
        assert_eq!(pick(&suggested), suggested);
        assert!(old.destination(&suggested).is_err());
    }

    #[test]
    fn moving_an_install_keeps_its_identity_and_leaves_user_files_behind() {
        use crate::installation::integration::{UNINSTALL_KEY, shell_path, unique_id};
        struct Cleanup(Package);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = self.0.unregister_at(UNINSTALL_KEY);
            }
        }

        let test = TestDirectory::new();
        let mut fixture = TestBundle::new();
        let bundle = &mut fixture.bundle;
        bundle.settings.upgrade_electron = true;
        bundle.settings.app_guid = Some(unique_id().unwrap());
        bundle.settings.app_exe = Some("Chat.exe".into());
        bundle.index.entries[0].path = "Chat.exe".into();
        let original = shell_path(&test.0.join(APP_FOLDER));
        let apply = |path: &Path, previous| {
            install(
                path,
                &Control::default(),
                &fixture.image,
                bundle,
                previous,
                Package::register,
            )
        };
        let first = Cleanup(apply(&original, None).unwrap());
        let old = Previous::find(&bundle.settings).unwrap().unwrap();
        let target = shell_path(&test.0.join("新位置"));
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep.txt"), b"existing").unwrap();
        fs::write(original.join("user.txt"), b"user").unwrap();
        for invalid in [
            &target,
            &original.join("nested"),
            original.parent().unwrap(),
        ] {
            assert!(matches!(
                apply(invalid, Some(&old)),
                Err(InstallError::Directory(_))
            ));
        }
        assert_eq!(fs::read(target.join("keep.txt")).unwrap(), b"existing");
        assert_eq!(Previous::find(&bundle.settings).unwrap().unwrap(), old);
        fs::remove_file(target.join("keep.txt")).unwrap();

        // Simulate a late registration failure after publishing all files, replacing
        // a link and updating an existing registry value. The old app must still work.
        let mut changes = Changes::default();
        let control = Control::default();
        let (stage, staged) = stage_package(
            &target,
            &control,
            &mut changes,
            &fixture.image,
            bundle,
            Some(&old),
        )
        .unwrap();
        let link = original.join("test.lnk");
        fs::write(&link, b"original link").unwrap();
        let prior_key = first.0.registration(UNINSTALL_KEY).unwrap();
        let result = replace(&stage, &staged, &old, &mut changes, &control, |log| {
            log.save_link(&link)?;
            fs::write(&link, b"moved link").unwrap();
            log.created_link(&link);
            log.replace_value(
                prior_key,
                OsStr::new("InstallLocation"),
                original.clone().into_os_string(),
                Some(target.as_os_str()),
            )?;
            Err("registration failed".into())
        });
        assert!(
            matches!(changes.finish(result), Err(InstallError::Failed(message)) if message == "registration failed")
        );
        assert_eq!(fs::read(&link).unwrap(), b"original link");
        fs::remove_file(&link).unwrap();
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        assert_eq!(Previous::find(&bundle.settings).unwrap().unwrap(), old);
        assert_eq!(fs::read(original.join("Chat.exe")).unwrap(), PAYLOAD);
        let moved = apply(&target, Some(&old)).unwrap();
        assert_eq!(shell_path(&moved.root), target);
        assert_eq!(moved.id, first.0.id);
        assert!(moved.registration(UNINSTALL_KEY).is_ok());
        assert_eq!(fs::read(target.join("Chat.exe")).unwrap(), PAYLOAD);
        assert_eq!(fs::read(original.join("user.txt")).unwrap(), b"user");
        assert_eq!(fs::read_dir(&original).unwrap().count(), 1);
        let again = Previous::find(&bundle.settings).unwrap().unwrap();
        assert_eq!(again.root, target);
        let other = shell_path(&test.0.join("new parent/other"));
        let moved = apply(&other, Some(&again)).unwrap();
        assert_eq!(shell_path(&moved.root), other);
        assert!(!target.exists());
        assert!(
            Package::read(&other)
                .unwrap()
                .registration(UNINSTALL_KEY)
                .is_ok()
        );
    }

    #[test]
    fn receipt_upgrade_rejects_untracked_collisions_and_removes_obsolete_files() {
        use crate::installation::integration::{UNINSTALL_KEY, shell_path, unique_id};
        use install_rs_bundle::Entry;

        struct Cleanup(Package);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = self.0.unregister_at(UNINSTALL_KEY);
            }
        }
        let test = TestDirectory::new();
        let mut fixture = TestBundle::new();
        let bundle = &mut fixture.bundle;
        bundle.settings.upgrade_electron = true;
        bundle.settings.app_guid = Some(unique_id().unwrap());
        bundle.settings.app_exe = Some("Chat.exe".into());
        bundle.index.entries[0].path = "Chat.exe".into();
        bundle
            .index
            .entries
            .push(Entry::new("old.dll".into(), false, 0));
        let target = shell_path(&test.0.join(APP_FOLDER));
        let apply = |bundle: &Bundle, previous| {
            install(
                &target,
                &Control::default(),
                &fixture.image,
                bundle,
                previous,
                Package::register,
            )
        };
        let first = Cleanup(apply(bundle, None).unwrap());
        let previous = Previous::find(&bundle.settings).unwrap().unwrap();
        let extra = target.join("user.txt");
        fs::write(&extra, b"user").unwrap();
        bundle.index.entries[1].path = "user.txt".into();
        assert!(apply(bundle, Some(&previous)).is_err());
        assert_eq!(fs::read(&extra).unwrap(), b"user");
        assert!(target.join("old.dll").is_file());
        assert!(first.0.registration(UNINSTALL_KEY).is_ok());

        bundle.index.entries[1].path = "new.dll".into();
        let updated = apply(bundle, Some(&previous)).unwrap();
        assert_eq!(updated.id, first.0.id);
        assert!(target.join("new.dll").is_file());
        assert!(!target.join("old.dll").exists());
        assert_eq!(fs::read(&extra).unwrap(), b"user");
    }

    #[test]
    fn nsis_replacement_rolls_back_locked_files_and_registration_failure() {
        let test = TestDirectory::new();
        let fixture = TestBundle::new();
        let root = test.0.join(APP_FOLDER);
        fs::create_dir(&root).unwrap();
        let old = root.join("uninst.exe");
        let data = root.join(PAYLOAD_FILE);
        let user = root.join("keep.txt");
        fs::write(&old, b"uninstaller").unwrap();
        fs::write(&data, b"old").unwrap();
        fs::write(&user, b"user").unwrap();
        let previous = Previous {
            root: root.clone(),
            source: Source::Nsis("uninst.exe".into()),
            scope: Default::default(),
        };
        for attempt in 0..3 {
            let mut changes = Changes::default();
            let control = Control::default();
            let (stage, package) = stage_package(
                &root,
                &control,
                &mut changes,
                &fixture.image,
                &fixture.bundle,
                Some(&previous),
            )
            .unwrap();
            let _locked = (attempt == 0).then(|| {
                OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&data)
                    .unwrap()
            });
            let result = replace(&stage, &package, &previous, &mut changes, &control, |_| {
                assert_ne!(attempt, 0);
                if attempt == 1 {
                    Err("registry".into())
                } else {
                    Ok(())
                }
            });
            drop(_locked);
            if result.is_ok() {
                changes.discard_stage(&stage);
            }
            assert_eq!(changes.finish(result).is_ok(), attempt == 2);
            assert!(!stage.exists());
            assert_eq!(fs::read(&user).unwrap(), b"user");
            if attempt < 2 {
                assert_eq!(fs::read(&old).unwrap(), b"uninstaller");
                assert_eq!(fs::read(&data).unwrap(), b"old");
                assert!(!package.executable().exists());
            }
        }
        assert!(!old.exists());
        assert_eq!(fs::read(data).unwrap(), PAYLOAD);
        assert!(Package::read(&root).is_ok());
    }

    #[test]
    fn installs_bundle_into_the_selected_product_folder_once() {
        let test = TestDirectory::new();
        let fixture = TestBundle::new();
        let destination = test.0.join(APP_FOLDER);
        let package = fixture.install(&destination, &Control::default()).unwrap();

        assert_eq!(package.root, destination);
        let uninstaller = destination.join(UNINSTALLER_EXE);
        assert!(uninstaller.is_file());
        assert_eq!(
            Package::read(&destination).unwrap().executable(),
            uninstaller
        );
        assert!(!destination.join(APP_FOLDER).exists());
    }

    #[test]
    fn installs_complete_payload_and_preserves_existing_files() {
        let test = TestDirectory::new();
        let target = test.0.join("安装 目录");
        fs::create_dir(&target).unwrap();
        let existing = target.join("原有文件.txt");
        fs::write(&existing, b"keep").unwrap();

        let control = Control::default();
        let package = TestBundle::new().install(&target, &control).unwrap();

        assert_eq!(control.progress.load(Ordering::Relaxed), 100);
        assert_eq!(fs::read(package.root.join(PAYLOAD_FILE)).unwrap(), PAYLOAD);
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
        let fixture = TestBundle::new();
        let (stage, _) = stage_package(
            &target,
            &control,
            &mut changes,
            &fixture.image,
            &fixture.bundle,
            None,
        )
        .unwrap();
        assert!(stage.join(PAYLOAD_FILE).is_file());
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
        let fixture = TestBundle::new();
        let (stage, _) = stage_package(
            &test.0,
            &control,
            &mut changes,
            &fixture.image,
            &fixture.bundle,
            None,
        )
        .unwrap();
        let destination = test.0.join(APP_FOLDER);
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
        let fixture = TestBundle::new();
        thread::scope(|scope| {
            let first = scope.spawn(|| fixture.install(&target, &Control::default()));
            let second = scope.spawn(|| fixture.install(&target, &Control::default()));
            let results = [first.join().unwrap(), second.join().unwrap()];
            assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
            assert!(
                results
                    .iter()
                    .any(|result| matches!(result, Err(InstallError::Directory(_))))
            );
        });

        assert_eq!(
            fs::read(target.join(APP_FOLDER).join(PAYLOAD_FILE)).unwrap(),
            PAYLOAD
        );
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
    }

    #[test]
    fn keeps_existing_files_when_uninstall_registration_fails() {
        let test = TestDirectory::new();
        let keep = test.0.join("原有文件.txt");
        fs::write(&keep, b"keep").unwrap();
        let fixture = TestBundle::new();
        let result = install(
            &test.0,
            &Control::default(),
            &fixture.image,
            &fixture.bundle,
            None,
            |_| Err("卸载登记不可写".to_owned()),
        );
        assert!(matches!(result, Err(InstallError::Failed(_))));
        assert_eq!(fs::read(&keep).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&test.0).unwrap().count(), 1);
    }
}

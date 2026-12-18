use std::env;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use install_rs_bundle::{Entry, Index, Settings, relative_path, write_footer};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, MoveFileW};
use windows::core::PCWSTR;

mod icon;

include!(concat!(env!("OUT_DIR"), "/pack_templates.rs"));

const USAGE: &str = "\
Usage:
  install-rs-pack --resources <directory> --config <file> --output <installer.exe> [--arch x86|x64]

The architecture defaults to x64. The output is a standalone Windows installer.";

struct Arguments {
    resources: PathBuf,
    config: PathBuf,
    output: PathBuf,
    image: &'static [u8],
}

struct Resources {
    entries: Vec<Entry>,
    files: Vec<(PathBuf, u64)>,
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1).peekable();
    if args.peek().is_none_or(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match arguments(args).and_then(|args| pack(&args)) {
        Ok(output) => {
            println!("{}", output.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("install-rs-pack: {error}");
            ExitCode::FAILURE
        }
    }
}

fn arguments(mut args: impl Iterator<Item = OsString>) -> io::Result<Arguments> {
    let mut resources = None;
    let mut config = None;
    let mut output = None;
    let mut arch = None;
    while let Some(flag) = args.next() {
        let target = match flag.to_str() {
            Some("--resources") => &mut resources,
            Some("--config") => &mut config,
            Some("--output") => &mut output,
            Some("--arch") => &mut arch,
            _ => {
                return Err(input_error(format!(
                    "unknown argument '{}'. Use --help.",
                    flag.to_string_lossy()
                )));
            }
        };
        if target.is_some() {
            return Err(input_error(format!(
                "duplicate argument '{}'",
                flag.to_string_lossy()
            )));
        }
        *target = Some(args.next().ok_or_else(|| {
            input_error(format!("missing value for '{}'", flag.to_string_lossy()))
        })?);
    }
    let image = match arch.as_deref().unwrap_or("x64".as_ref()).to_str() {
        Some("x86") => X86,
        Some("x64") => X64,
        _ => return Err(input_error("--arch must be x86 or x64")),
    };
    Ok(Arguments {
        resources: resources
            .map(PathBuf::from)
            .ok_or_else(|| input_error("--resources is required"))?,
        config: config
            .map(PathBuf::from)
            .ok_or_else(|| input_error("--config is required"))?,
        output: output
            .map(PathBuf::from)
            .ok_or_else(|| input_error("--output is required"))?,
        image: image.ok_or_else(|| {
            input_error(
                "installer templates are missing. Build the CLI using scripts/package-cli.ps1.",
            )
        })?,
    })
}

fn pack(args: &Arguments) -> io::Result<PathBuf> {
    if !args
        .output
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"))
    {
        return Err(input_error("--output must end in .exe"));
    }
    let root = args
        .resources
        .canonicalize()
        .map_err(|error| at(&args.resources, error))?;
    let config = args
        .config
        .canonicalize()
        .map_err(|error| at(&args.config, error))?;
    let Resources { entries, files } = resources(&root, &config)?;
    let index = Index {
        config: fs::read_to_string(&config).map_err(|error| at(&config, error))?,
        entries,
    };
    let mut settings = Settings::parse(&index.config)?;
    settings.check(&index)?;
    settings.check_uninstaller_path(&index)?;
    let encoded = index.encode()?;

    let parent = args
        .output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|error| at(parent, error))?;
    let output = fs::canonicalize(parent)
        .map_err(|error| at(&args.output, error))?
        .join(
            args.output
                .file_name()
                .ok_or_else(|| input_error("invalid output filename"))?,
        );
    if output.symlink_metadata().is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("'{}' already exists", output.display()),
        ));
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let stage = output.with_file_name(format!(
        ".install-rs-{}-{timestamp}.tmp",
        std::process::id()
    ));
    let mut template = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stage)
        .map_err(|error| at(&stage, error))?;
    let stage = TemporaryFile(stage);
    template.write_all(args.image)?;
    drop(template);

    if let Some(application) = &settings.app_exe {
        let application = root
            .join(settings.payload_dir.as_deref().unwrap_or(""))
            .join(application);
        icon::inherit(&stage.0, &application).map_err(|error| at(&stage.0, error.into()))?;
    }
    let mut writer = OpenOptions::new().append(true).open(&stage.0)?;
    let engine_len = writer.metadata()?.len();
    for (path, length) in files {
        let mut source = File::open(&path).map_err(|error| at(&path, error))?;
        let copied = io::copy(&mut (&mut source).take(length), &mut writer)
            .map_err(|error| at(&path, error))?;
        if copied != length || source.read(&mut [0])? != 0 {
            return Err(input_error(format!(
                "'{}' changed size while being packed",
                path.display()
            )));
        }
    }
    write_footer(&mut writer, engine_len, &encoded)?;
    writer.sync_all()?;
    drop(writer);
    publish(&stage.0, &output).map_err(|error| at(&output, error))?;
    Ok(output)
}

fn resources(root: &Path, config: &Path) -> io::Result<Resources> {
    let mut entries = Vec::new();
    let mut files = Vec::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        let mut children: Vec<_> = fs::read_dir(&folder)
            .map_err(|error| at(&folder, error))?
            .collect::<Result<_, _>>()?;
        children.sort_by_key(|entry| entry.file_name());
        for child in children {
            let full_path = child.path();
            if full_path == config {
                continue;
            }
            let info = full_path
                .symlink_metadata()
                .map_err(|error| at(&full_path, error))?;
            if info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
                || !(info.is_file() || info.is_dir())
            {
                return Err(input_error(format!(
                    "'{}' is not a regular resource file or directory",
                    full_path.display()
                )));
            }
            let suffix = full_path.strip_prefix(root).map_err(io::Error::other)?;
            let path = relative_path(
                suffix
                    .to_str()
                    .ok_or_else(|| input_error("resource names must be valid Unicode"))?,
            )?;
            let length = if info.is_dir() { 0 } else { info.len() };
            entries.push(Entry::new(path, info.is_dir(), length));
            if info.is_dir() {
                folders.push(full_path);
            } else {
                files.push((full_path, length));
            }
        }
    }
    Ok(Resources { entries, files })
}

fn publish(source: &Path, target: &Path) -> io::Result<()> {
    let source = wide_path(source);
    let target = wide_path(target);
    // SAFETY: Both absolute paths are NUL-terminated. MoveFileW preserves an existing output.
    unsafe { MoveFileW(PCWSTR(source.as_ptr()), PCWSTR(target.as_ptr())) }.map_err(Into::into)
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

struct TemporaryFile(PathBuf);

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn input_error(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn at(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

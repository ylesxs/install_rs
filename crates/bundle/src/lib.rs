use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

mod storage;

const ZLIB_MAGIC: &[u8; 16] = b"InstallRsBundle2";
const ZSTD_MAGIC: &[u8; 16] = b"InstallRsBundle3";
const FOOTER_SIZE: u64 = 32;

/// The footer selects the codec for entries smaller than their source.
/// Entries stored verbatim and installation receipts use the same layout in both versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    Zlib,
    Zstd,
}

impl Compression {
    fn magic(self) -> &'static [u8; 16] {
        match self {
            Self::Zlib => ZLIB_MAGIC,
            Self::Zstd => ZSTD_MAGIC,
        }
    }
}

pub const UNINSTALLER_EXE: &str = "Uinstall.exe";
pub const MARKER: &str = "InstallRs.id";
pub const RECEIPT: &str = "InstallRs.receipt";

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub directory: bool,
    pub length: u64,
    stored_length: u64,
    offset: u64,
}

impl Entry {
    pub fn new(path: String, directory: bool, length: u64) -> Self {
        Self {
            path,
            directory,
            length,
            stored_length: length,
            offset: 0,
        }
    }

    pub fn write_data(
        &mut self,
        source: &mut File,
        output: &mut File,
        compression: Compression,
    ) -> io::Result<()> {
        self.stored_length = storage::write(source, output, self.length, compression)?;
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum IndexLayout {
    Raw,
    Packed,
}

pub struct Index {
    pub config: String,
    pub entries: Vec<Entry>,
}

impl Index {
    pub fn find(&self, path: &str) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| entry.path.eq_ignore_ascii_case(path))
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.encode_with_layout(IndexLayout::Raw)
    }

    fn encode_with_layout(&self, layout: IndexLayout) -> io::Result<Vec<u8>> {
        self.check_paths()?;
        let mut index = Vec::new();
        write_text(&mut index, &self.config)?;
        write_count(&mut index, self.entries.len())?;
        for entry in &self.entries {
            index.push(u8::from(entry.directory));
            write_text(&mut index, &entry.path)?;
            index.extend(entry.length.to_le_bytes());
            if matches!(layout, IndexLayout::Packed) {
                index.extend(entry.stored_length.to_le_bytes());
            }
        }
        Ok(index)
    }

    pub fn decode(input: &[u8], offset: u64, end: u64) -> io::Result<Self> {
        Self::decode_with_layout(input, offset, end, IndexLayout::Raw)
    }

    fn decode_with_layout(
        mut input: &[u8],
        mut offset: u64,
        end: u64,
        layout: IndexLayout,
    ) -> io::Result<Self> {
        let config = read_text(&mut input)?;
        let count = read_count(&mut input)?;
        let minimum_entry_size = match layout {
            IndexLayout::Raw => 13,
            IndexLayout::Packed => 21,
        };
        if count > input.len() / minimum_entry_size {
            return Err(invalid("too many file entries for the bundle index"));
        }
        let mut entries = Vec::new();
        for _ in 0..count {
            let directory = match take(&mut input, 1)?[0] {
                0 => false,
                1 => true,
                _ => return Err(invalid("invalid file entry type")),
            };
            let path = read_text(&mut input)?;
            let length = u64::from_le_bytes(read_array(&mut input)?);
            let stored_length = match layout {
                IndexLayout::Raw => length,
                IndexLayout::Packed => u64::from_le_bytes(read_array(&mut input)?),
            };
            if stored_length > length || (stored_length == 0 && length != 0) {
                return Err(invalid(format!("invalid stored length for '{path}'")));
            }
            entries.push(Entry {
                path,
                directory,
                length,
                stored_length,
                offset,
            });
            offset = offset
                .checked_add(stored_length)
                .filter(|&next| next <= end)
                .ok_or_else(|| invalid("file entry extends beyond the bundle data"))?;
        }
        if !input.is_empty() || offset != end {
            return Err(invalid("bundle index and data lengths do not match"));
        }
        let index = Self { config, entries };
        index.check_paths()?;
        Ok(index)
    }

    fn check_paths(&self) -> io::Result<()> {
        let mut paths = HashMap::new();
        for entry in &self.entries {
            if relative_path(&entry.path)? != entry.path || (entry.directory && entry.length != 0) {
                return Err(invalid(format!("invalid file entry '{}'", entry.path)));
            }
            let key = entry.path.to_uppercase();
            if let Some((parent, _)) = key.rsplit_once('/')
                && paths.get(parent) != Some(&true)
            {
                return Err(invalid(format!("missing directory for '{}'", entry.path)));
            }
            if paths.insert(key, entry.directory).is_some() {
                return Err(invalid(format!("duplicate resource path '{}'", entry.path)));
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct Settings {
    pub compression: Compression,
    pub product_name: String,
    pub app_name: Option<String>,
    pub app_guid: Option<String>,
    pub upgrade_electron: bool,
    pub install_folder: String,
    pub default_install_path: Option<String>,
    pub product_version: Option<String>,
    pub product_publisher: Option<String>,
    pub payload_dir: Option<String>,
    pub app_exe: Option<String>,
    pub launch_on_finish: bool,
    infer_app_exe: bool,
}

impl Settings {
    pub fn parse(config: &str) -> io::Result<Self> {
        let entries: BTreeMap<_, _> = config_entries(config).collect();
        let value = |key: &str| entries.get(key).copied().filter(|value| !value.is_empty());
        let product_name = value("product_name").unwrap_or("InstallRs App").to_owned();
        let compression = match value("compression") {
            None | Some("zlib") => Compression::Zlib,
            Some("zstd") => Compression::Zstd,
            Some(_) => return Err(invalid("compression must be zlib or zstd")),
        };
        let app_guid = value("app_guid");
        if let Some(key) = app_guid
            && (key.contains(|character: char| character.is_control() || "\\/".contains(character))
                || key.encode_utf16().count() > 255)
        {
            return Err(invalid(
                "app_guid must be a single Windows registry key name",
            ));
        }
        let install_folder = value("install_folder")
            .map(str::to_owned)
            .unwrap_or_else(|| {
                if valid_component(&product_name) {
                    product_name.clone()
                } else {
                    "InstallRsApp".to_owned()
                }
            });
        if !valid_component(&install_folder) {
            return Err(invalid(
                "install_folder must be a single valid Windows folder name",
            ));
        }
        let default_install_path = value("default_install_path");
        if let Some(path) = default_install_path
            && !Path::new(path).is_absolute()
            && !starts_with_environment_variable(path)
        {
            return Err(invalid(
                "default_install_path must be an absolute Windows path or start with %VARIABLE%",
            ));
        }
        let payload_dir = value("payload_dir")
            .filter(|path| *path != ".")
            .map(relative_path)
            .transpose()?;
        let executable = entries.get("app_exe").copied();
        let app_exe = executable
            .filter(|path| !path.is_empty())
            .map(relative_path)
            .transpose()?;
        let launch_on_finish = value("launch_on_finish")
            .unwrap_or("false")
            .parse()
            .map_err(|_| invalid("launch_on_finish must be true or false"))?;
        let upgrade_electron = match value("upgrade") {
            None => false,
            Some("electron-nsis") => {
                if !valid_component(&product_name)
                    || app_guid.is_none()
                    || app_exe.as_deref().is_none_or(|name| {
                        name.contains('/') || !name.to_ascii_lowercase().ends_with(".exe")
                    })
                {
                    return Err(invalid(
                        "upgrade=electron-nsis requires a valid product folder name, app_guid and a root app_exe",
                    ));
                }
                true
            }
            Some(_) => return Err(invalid("unsupported upgrade mode")),
        };
        Ok(Self {
            compression,
            product_name,
            upgrade_electron,
            app_name: value("app_name").map(str::to_owned),
            app_guid: app_guid.map(str::to_owned),
            install_folder,
            default_install_path: default_install_path.map(str::to_owned),
            product_version: value("product_version").map(str::to_owned),
            product_publisher: value("product_publisher").map(str::to_owned),
            payload_dir,
            app_exe,
            launch_on_finish,
            infer_app_exe: executable.is_none(),
        })
    }

    pub fn check(&mut self, index: &Index) -> io::Result<()> {
        if let Some(folder) = &mut self.payload_dir {
            let entry = index
                .find(folder)
                .filter(|entry| entry.directory)
                .ok_or_else(|| {
                    invalid(format!(
                        "payload_dir '{}' is not a directory in the resources",
                        folder
                    ))
                })?;
            *folder = entry.path.clone();
        }

        for (_, path) in self.payload(index) {
            if reserved_path(path) {
                return Err(invalid(format!(
                    "payload path '{path}' is reserved by InstallRs"
                )));
            }
        }
        let find_executable = |name: &str| {
            self.payload(index)
                .find(|(entry, path)| !entry.directory && path.eq_ignore_ascii_case(name))
                .map(|(_, path)| path.to_owned())
        };
        if let Some(executable) = &self.app_exe {
            let actual = find_executable(executable)
                .ok_or_else(|| invalid(format!("app_exe '{executable}' is not in the payload")))?;
            self.app_exe = Some(actual);
        } else if self.infer_app_exe {
            self.app_exe = find_executable(&format!("{}.exe", self.product_name));
        }
        if self.launch_on_finish
            && self.app_exe.as_deref().is_none_or(|exe| {
                !Path::new(exe)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            })
        {
            return Err(invalid(
                "launch_on_finish=true requires an .exe entry in the payload (set app_exe)",
            ));
        }
        Ok(())
    }

    pub fn payload<'a>(&'a self, index: &'a Index) -> impl Iterator<Item = (&'a Entry, &'a str)> {
        index.entries.iter().filter_map(move |entry| {
            let relative = match &self.payload_dir {
                Some(folder) => entry.path.strip_prefix(folder)?.strip_prefix('/')?,
                None => &entry.path,
            };
            Some((entry, relative))
        })
    }
}

pub struct Bundle {
    pub index: Index,
    pub settings: Settings,
    pub engine_len: u64,
    location: PathBuf,
}

impl Bundle {
    pub fn open(path: &Path) -> io::Result<Option<Self>> {
        let mut image = File::open(path)?;
        let length = image.metadata()?.len();
        let Some(footer) = length.checked_sub(FOOTER_SIZE) else {
            return Ok(None);
        };
        image.seek(SeekFrom::Start(footer))?;
        let mut bytes = [0; FOOTER_SIZE as usize];
        image.read_exact(&mut bytes)?;
        let mut fields = bytes.as_slice();
        let engine_len = u64::from_le_bytes(read_array(&mut fields)?);
        let index_len = u64::from_le_bytes(read_array(&mut fields)?);
        if fields != ZLIB_MAGIC && fields != ZSTD_MAGIC {
            return Ok(None);
        }
        let offset = footer
            .checked_sub(index_len)
            .filter(|offset| engine_len > 0 && engine_len <= *offset)
            .ok_or_else(|| invalid("invalid bundle footer"))?;
        image.seek(SeekFrom::Start(offset))?;
        let index = Index::decode_with_layout(
            &read_bytes(image, index_len)?,
            engine_len,
            offset,
            IndexLayout::Packed,
        )?;
        let mut settings = Settings::parse(&index.config)?;
        if fields != settings.compression.magic() {
            return Err(invalid(
                "bundle version does not match its compression setting",
            ));
        }
        settings.check(&index)?;
        Ok(Some(Self {
            index,
            settings,
            engine_len,
            location: path.to_owned(),
        }))
    }

    pub fn read_resource(&self, named: &str) -> io::Result<Option<Vec<u8>>> {
        let name = relative_path(named)?;
        let Some(entry) = self.index.find(&name).filter(|entry| !entry.directory) else {
            return Ok(None);
        };
        let mut source = File::open(&self.location)?;
        let mut bytes = Vec::new();
        self.open_entry(&mut source, entry)?
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 != entry.length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(Some(bytes))
    }

    pub fn open_entry<'a>(
        &self,
        source: &'a mut File,
        entry: &Entry,
    ) -> io::Result<impl Read + use<'a>> {
        source.seek(SeekFrom::Start(entry.offset))?;
        storage::Reader::new(
            source,
            entry.stored_length,
            entry.length,
            self.settings.compression,
        )
    }
}

pub fn write_footer(
    mut output: impl Write,
    engine_len: u64,
    index: &Index,
    compression: Compression,
) -> io::Result<()> {
    let index = index.encode_with_layout(IndexLayout::Packed)?;
    output.write_all(&index)?;
    output.write_all(&engine_len.to_le_bytes())?;
    output.write_all(&(index.len() as u64).to_le_bytes())?;
    output.write_all(compression.magic())
}

fn read_bytes(mut source: impl Read, length: u64) -> io::Result<Vec<u8>> {
    let size = usize::try_from(length).map_err(|_| invalid("bundle entry is too large"))?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size).map_err(io::Error::other)?;
    bytes.resize(size, 0);
    source.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub fn parse_config(input: &str) -> BTreeMap<String, String> {
    config_entries(input)
        .filter(|(_, value)| !value.is_empty())
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

fn config_entries(input: &str) -> impl Iterator<Item = (&str, &str)> {
    input
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with(['#', ';', '[']))
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let (key, value) = (key.trim(), value.trim());
            if key.is_empty() || value.contains('\0') {
                return None;
            }
            Some((key, value))
        })
}

fn starts_with_environment_variable(path: &str) -> bool {
    path.strip_prefix('%')
        .and_then(|path| path.split_once('%'))
        .is_some_and(|(variable, suffix)| {
            !variable.is_empty() && (suffix.is_empty() || suffix.starts_with(['\\', '/']))
        })
}

pub fn relative_path(input: &str) -> io::Result<String> {
    let path = input.replace('\\', "/");
    if !path.split('/').all(valid_component) {
        return Err(invalid(format!("invalid relative path '{input}'")));
    }
    Ok(path)
}

pub fn reserved_path(path: &str) -> bool {
    let root = path.split('/').next().unwrap_or_default().to_uppercase();
    [UNINSTALLER_EXE, MARKER, RECEIPT]
        .iter()
        .any(|reserved| root.eq_ignore_ascii_case(reserved))
}

fn valid_component(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(|c| c <= '\u{1f}' || "<>:\"/\\|?*".contains(c))
        || name.encode_utf16().count() > 255
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn take<'a>(input: &mut &'a [u8], size: usize) -> io::Result<&'a [u8]> {
    let (field, rest) = input
        .split_at_checked(size)
        .ok_or_else(|| invalid("truncated bundle index"))?;
    *input = rest;
    Ok(field)
}

fn read_array<const N: usize>(input: &mut &[u8]) -> io::Result<[u8; N]> {
    let mut result = [0; N];
    result.copy_from_slice(take(input, N)?);
    Ok(result)
}

fn read_count(input: &mut &[u8]) -> io::Result<usize> {
    Ok(u32::from_le_bytes(read_array(input)?) as usize)
}

fn read_text(input: &mut &[u8]) -> io::Result<String> {
    let length = read_count(input)?;
    let text = std::str::from_utf8(take(input, length)?).map_err(io::Error::other)?;
    Ok(text.to_owned())
}

fn write_count(output: &mut Vec<u8>, count: usize) -> io::Result<()> {
    let count = u32::try_from(count).map_err(|_| invalid("bundle index field is too large"))?;
    output.extend(count.to_le_bytes());
    Ok(())
}

fn write_text(output: &mut Vec<u8>, text: &str) -> io::Result<()> {
    write_count(output, text.len())?;
    output.extend(text.as_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_compression_instead_of_silently_using_the_default() {
        assert_eq!(Settings::parse("").unwrap().compression, Compression::Zlib);
        assert_eq!(
            Settings::parse("compression=zstd").unwrap().compression,
            Compression::Zstd
        );
        assert_eq!(
            Settings::parse("compression=zlib").unwrap().compression,
            Compression::Zlib
        );
        assert!(Settings::parse("compression=invalid").is_err());
    }

    #[test]
    fn electron_migration_requires_an_explicit_identity_and_entry_point() {
        assert!(Settings::parse("upgrade=electron-nsis\napp_exe=Chat.exe").is_err());
        assert!(Settings::parse("upgrade=electron-nsis\napp_guid=demo").is_err());
        assert!(Settings::parse("upgrade=unknown").is_err());
    }

    #[test]
    fn product_settings_use_documented_keys() {
        let settings = Settings::parse(
            "product_name=Example App\napp_name=Example Installer\n\
             app_guid={F5C52367-6159-49F6-B83F-7D5A70CF6F7F}\n\
             install_folder=Example Tools\ndefault_install_path=%LOCALAPPDATA%\\Programs\n\
             app_exe=bin\\App.exe\nproduct_version=2.5.0.0\nproduct_publisher=Example Co.\n\
             PRODUCT_NAME=Ignored",
        )
        .unwrap();

        assert_eq!(settings.product_name, "Example App");
        assert_eq!(settings.app_name.as_deref(), Some("Example Installer"));
        assert_eq!(
            settings.app_guid.as_deref(),
            Some("{F5C52367-6159-49F6-B83F-7D5A70CF6F7F}")
        );
        assert_eq!(settings.install_folder, "Example Tools");
        assert_eq!(
            settings.default_install_path.as_deref(),
            Some(r"%LOCALAPPDATA%\Programs")
        );
        assert_eq!(settings.app_exe.as_deref(), Some("bin/App.exe"));
        assert_eq!(settings.product_version.as_deref(), Some("2.5.0.0"));
        assert_eq!(settings.product_publisher.as_deref(), Some("Example Co."));
        let defaults = Settings::parse("NAME=Ignored\nEXE_NAME=Ignored.exe\napp_name=   ").unwrap();
        assert_eq!(defaults.product_name, "InstallRs App");
        assert_eq!(defaults.app_name, None);
        assert_eq!(defaults.app_exe, None);
        assert!(Settings::parse(r"app_guid=parent\child").is_err());
        assert!(Settings::parse(r"default_install_path=relative\folder").is_err());
    }

    #[test]
    fn rejects_a_payload_entry_with_the_reserved_uninstaller_name() {
        let mut settings = Settings::parse("product_name=Demo App").unwrap();
        let index = Index {
            config: String::new(),
            entries: vec![Entry::new("UINSTALL.EXE".to_owned(), false, 0)],
        };
        assert!(settings.check(&index).is_err());
    }

    #[test]
    fn launch_on_finish_requires_an_application_and_defaults_to_off() {
        let index = Index {
            config: String::new(),
            entries: vec![
                Entry::new("Example App.EXE".to_owned(), false, 0),
                Entry::new("bin/应用.exe".to_owned(), false, 0),
                Entry::new("notes.txt".to_owned(), false, 0),
            ],
        };
        for config in ["", "launch_on_finish=false"] {
            let mut settings = Settings::parse(config).unwrap();
            settings.check(&index).unwrap();
            assert!(!settings.launch_on_finish);
        }
        for (config, expected) in [
            ("product_name=Example App", "Example App.EXE"),
            (r"app_exe=bin\应用.exe", "bin/应用.exe"),
        ] {
            let mut settings =
                Settings::parse(&format!("{config}\nlaunch_on_finish=true")).unwrap();
            settings.check(&index).unwrap();
            assert!(settings.launch_on_finish);
            assert_eq!(settings.app_exe.as_deref(), Some(expected));
        }
        for config in ["", "app_exe=", "app_exe=notes.txt", "app_exe=missing.exe"] {
            assert!(
                Settings::parse(&format!("{config}\nlaunch_on_finish=true"))
                    .and_then(|mut settings| settings.check(&index))
                    .is_err()
            );
        }
        assert!(Settings::parse("launch_on_finish=maybe").is_err());
    }

    #[test]
    fn application_entry_uses_the_product_filename_only_when_omitted() {
        let index = Index {
            config: String::new(),
            entries: vec![Entry::new("Example App.EXE".to_owned(), false, 0)],
        };
        let mut automatic = Settings::parse("product_name=Example App").unwrap();
        automatic.check(&index).unwrap();
        assert_eq!(automatic.app_exe.as_deref(), Some("Example App.EXE"));

        let mut disabled = Settings::parse("product_name=Example App\napp_exe=").unwrap();
        disabled.check(&index).unwrap();
        assert_eq!(disabled.app_exe, None);

        let mut missing = Settings::parse("app_exe=Absent.exe").unwrap();
        assert!(missing.check(&index).is_err());
    }

    #[test]
    fn complete_index_recreates_the_entry_offsets() {
        let index = Index {
            config: "payload_dir=应用".to_owned(),
            entries: vec![
                Entry::new("应用".to_owned(), true, 0),
                Entry::new("应用/资源.bin".to_owned(), false, 32),
            ],
        };
        let encoded = index.encode().unwrap();
        let decoded = Index::decode(&encoded, 100, 132).unwrap();
        assert_eq!(decoded.entries[1].offset, 100);
        assert!(Index::decode(&encoded, 100, 120).is_err());
        assert!(Index::decode(&encoded[..encoded.len() - 1], 100, 132).is_err());
    }

    #[test]
    fn rejects_unsafe_paths_and_case_insensitive_duplicates() {
        for path in [
            "../escape",
            "C:\\escape",
            "/absolute",
            "name:stream",
            "a/CON.txt",
            "a/..",
            "a/b.",
        ] {
            assert!(relative_path(path).is_err(), "{path}");
        }
        let index = Index {
            config: String::new(),
            entries: vec![
                Entry::new("X".to_owned(), false, 0),
                Entry::new("x".to_owned(), false, 0),
            ],
        };
        assert!(index.encode().is_err());
    }
}

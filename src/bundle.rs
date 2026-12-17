use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Take, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 16] = b"InstallRsBundle!";
const FOOTER_SIZE: u64 = 32;

pub const LAUNCHER: &str = "InstallRsSample.exe";
pub const MARKER: &str = "InstallRs.id";
pub const RECEIPT: &str = "InstallRs.receipt";

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: String,
    pub directory: bool,
    pub length: u64,
    offset: u64,
}

impl Entry {
    pub fn new(path: String, directory: bool, length: u64) -> Self {
        Self {
            path,
            directory,
            length,
            offset: 0,
        }
    }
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
        self.check_paths()?;
        let mut index = Vec::new();
        write_text(&mut index, &self.config)?;
        write_count(&mut index, self.entries.len())?;
        for entry in &self.entries {
            index.push(u8::from(entry.directory));
            write_text(&mut index, &entry.path)?;
            index.extend(entry.length.to_le_bytes());
        }
        Ok(index)
    }

    pub fn decode(mut input: &[u8], mut offset: u64, end: u64) -> io::Result<Self> {
        let config = read_text(&mut input)?;
        let count = read_count(&mut input)?;
        if count > input.len() / 13 {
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
            entries.push(Entry {
                path,
                directory,
                length,
                offset,
            });
            offset = offset
                .checked_add(length)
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

pub struct Settings {
    pub product_name: String,
    pub install_folder: String,
    pub payload_dir: Option<String>,
    pub app_exe: Option<String>,
}

impl Settings {
    pub fn parse(config: &str) -> io::Result<Self> {
        let mut entries = parse_config(config);
        let product_name = entries
            .remove("product_name")
            .unwrap_or_else(|| "InstallRs App".to_owned());
        let install_folder = entries.remove("install_folder").unwrap_or_else(|| {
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
        let payload_dir = entries
            .get("payload_dir")
            .filter(|path| path.as_str() != ".")
            .map(|path| relative_path(path))
            .transpose()?;
        let app_exe = entries
            .get("app_exe")
            .map(|path| relative_path(path))
            .transpose()?;
        Ok(Self {
            product_name,
            install_folder,
            payload_dir,
            app_exe,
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

        if let Some(executable) = &self.app_exe {
            let actual = self
                .payload(index)
                .find(|(entry, path)| !entry.directory && path.eq_ignore_ascii_case(executable))
                .map(|(_, path)| path.to_owned())
                .ok_or_else(|| invalid(format!("app_exe '{executable}' is not in the payload")))?;
            self.app_exe = Some(actual);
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
        if fields != MAGIC {
            return Ok(None);
        }
        let offset = footer
            .checked_sub(index_len)
            .filter(|offset| engine_len > 0 && engine_len <= *offset)
            .ok_or_else(|| invalid("invalid bundle footer"))?;
        image.seek(SeekFrom::Start(offset))?;
        let index = Index::decode(&read_bytes(image, index_len)?, engine_len, offset)?;
        let mut settings = Settings::parse(&index.config)?;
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
        read_bytes(self.open_entry(&mut source, entry)?, entry.length).map(Some)
    }

    pub fn open_entry<'a>(
        &self,
        source: &'a mut File,
        entry: &Entry,
    ) -> io::Result<Take<&'a mut File>> {
        source.seek(SeekFrom::Start(entry.offset))?;
        Ok(source.take(entry.length))
    }
}

pub fn write_footer(mut output: impl Write, engine_len: u64, index: &[u8]) -> io::Result<()> {
    output.write_all(index)?;
    output.write_all(&engine_len.to_le_bytes())?;
    output.write_all(&(index.len() as u64).to_le_bytes())?;
    output.write_all(MAGIC)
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
    input
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with(['#', ';', '[']))
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let (key, value) = (key.trim(), value.trim());
            if key.is_empty() || value.is_empty() || value.contains('\0') {
                return None;
            }
            Some((key.to_owned(), value.to_owned()))
        })
        .collect()
}

pub fn relative_path(input: &str) -> io::Result<String> {
    let path = input.replace('\\', "/");
    if !path.split('/').all(valid_component) {
        return Err(invalid(format!("invalid relative path '{input}'")));
    }
    Ok(path)
}

pub fn reserved_path(path: &str) -> bool {
    let root = path.split('/').next().unwrap_or_default();
    [LAUNCHER, MARKER, RECEIPT, "InstallRs.language.ini"]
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

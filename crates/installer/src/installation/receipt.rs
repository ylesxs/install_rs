use std::fs;
use std::io::{self, ErrorKind};
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use install_rs_bundle::{Bundle, Entry, Index, LAUNCHER, RECEIPT, Settings, parse_config};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

const LEGACY_HEADER: &[u8] = b"InstallRs receipt 1\n";
const HEADER: &[u8] = b"InstallRs receipt 2\n";

pub(crate) struct Receipt {
    pub(crate) index: Index,
    pub(crate) settings: Settings,
    pub(crate) named_uninstaller: bool,
}

impl Receipt {
    pub(crate) fn new(bundle: &Bundle, language: &str) -> Self {
        let mut settings = bundle.settings.clone();
        settings.payload_dir = None;
        settings.default_install_path = None;
        let mut config = format!(
            "product_name={}\ninstall_folder={}\napp_exe={}\n",
            settings.product_name,
            settings.install_folder,
            settings.app_exe.as_deref().unwrap_or_default()
        );
        for (key, value) in [
            ("app_guid", &settings.app_guid),
            ("product_version", &settings.product_version),
            ("product_publisher", &settings.product_publisher),
        ] {
            if let Some(value) = value {
                config.push_str(key);
                config.push('=');
                config.push_str(value);
                config.push('\n');
            }
        }
        for (key, value) in parse_config(&bundle.index.config) {
            if key.starts_with("theme.light.") || key.starts_with("theme.dark.") {
                config.push_str(&key);
                config.push('=');
                config.push_str(&value);
                config.push('\n');
            }
        }
        config.push_str(language);
        let entries = bundle
            .settings
            .payload(&bundle.index)
            .map(|(entry, path)| Entry::new(path.to_owned(), entry.directory, 0))
            .collect();
        Self {
            index: Index { config, entries },
            settings,
            named_uninstaller: true,
        }
    }

    pub(crate) fn executable_name(&self) -> String {
        if self.named_uninstaller {
            self.settings.uninstaller_name()
        } else {
            LAUNCHER.to_owned()
        }
    }

    pub(crate) fn encode(&self) -> io::Result<Vec<u8>> {
        let header = if self.named_uninstaller {
            HEADER
        } else {
            LEGACY_HEADER
        };
        let mut output = header.to_vec();
        output.extend(self.index.encode()?);
        Ok(output)
    }

    pub(crate) fn read(root: &Path) -> io::Result<Option<Self>> {
        let path = root.join(RECEIPT);
        let metadata = match path.symlink_metadata() {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "invalid installation receipt file",
            ));
        }
        let bytes = fs::read(path)?;
        let (input, named_uninstaller) = if let Some(input) = bytes.strip_prefix(HEADER) {
            (input, true)
        } else if let Some(input) = bytes.strip_prefix(LEGACY_HEADER) {
            (input, false)
        } else {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "invalid installation receipt header",
            ));
        };
        let index = Index::decode(input, 0, 0)?;
        let mut settings = Settings::parse(&index.config)?;
        settings.check(&index)?;
        if named_uninstaller {
            settings.check_uninstaller_path(&index)?;
        }
        Ok(Some(Self {
            index,
            settings,
            named_uninstaller,
        }))
    }
}

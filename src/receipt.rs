use std::fs;
use std::io::{self, ErrorKind};
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use install_rs::bundle::{Bundle, Entry, Index, RECEIPT, Settings};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

const HEADER: &[u8] = b"InstallRs receipt 1\n";

pub(crate) struct Receipt {
    pub(crate) index: Index,
    pub(crate) settings: Settings,
}

impl Receipt {
    pub(crate) fn new(bundle: &Bundle, language: &str) -> Self {
        let settings = Settings {
            product_name: bundle.settings.product_name.clone(),
            install_folder: bundle.settings.install_folder.clone(),
            payload_dir: None,
            app_exe: bundle.settings.app_exe.clone(),
        };
        let config = format!(
            "product_name={}\ninstall_folder={}\napp_exe={}\n{language}",
            settings.product_name,
            settings.install_folder,
            settings.app_exe.as_deref().unwrap_or_default()
        );
        let entries = bundle
            .settings
            .payload(&bundle.index)
            .map(|(entry, path)| Entry::new(path.to_owned(), entry.directory, 0))
            .collect();
        Self {
            index: Index { config, entries },
            settings,
        }
    }

    pub(crate) fn encode(&self) -> io::Result<Vec<u8>> {
        let mut output = HEADER.to_vec();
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
        let input = bytes.strip_prefix(HEADER).ok_or_else(|| {
            io::Error::new(
                ErrorKind::InvalidData,
                "invalid installation receipt header",
            )
        })?;
        let index = Index::decode(input, 0, 0)?;
        let mut settings = Settings::parse(&index.config)?;
        settings.check(&index)?;
        Ok(Some(Self { index, settings }))
    }
}

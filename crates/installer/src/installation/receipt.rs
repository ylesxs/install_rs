use std::fs;
use std::io::{self, ErrorKind};
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use install_rs_bundle::{Bundle, Entry, Index, RECEIPT, Settings, parse_config};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

use super::upgrade::Scope;

const HEADER: &[u8] = b"InstallRs receipt 3\n";

pub(crate) struct Receipt {
    pub(super) scope: Scope,
    pub(crate) index: Index,
    pub(crate) settings: Settings,
}

impl Receipt {
    pub(super) fn new(bundle: &Bundle, language: &str, folder: &str, scope: Scope) -> Self {
        let mut settings = bundle.settings.clone();
        folder.clone_into(&mut settings.install_folder);
        settings.payload_dir = None;
        settings.default_install_path = None;
        let mut config = format!(
            "product_name={}\ninstall_folder={}\napp_exe={}\n",
            settings.product_name,
            settings.install_folder,
            settings.app_exe.as_deref().unwrap_or_default()
        );
        if settings.upgrade_electron {
            config.push_str("upgrade=electron-nsis\n");
            config.push_str(scope.record());
        }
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
            scope,
            index: Index { config, entries },
            settings,
        }
    }

    pub(crate) fn encode(&self) -> io::Result<Vec<u8>> {
        let mut output = HEADER.to_vec();
        output.extend(self.index.encode()?);
        Ok(output)
    }

    pub(crate) fn read(root: &Path) -> io::Result<Self> {
        let path = root.join(RECEIPT);
        let metadata = path.symlink_metadata()?;
        if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "invalid installation receipt file",
            ));
        }
        Self::decode(&fs::read(path)?)
    }

    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let input = bytes.strip_prefix(HEADER).ok_or_else(|| {
            io::Error::new(
                ErrorKind::InvalidData,
                "invalid installation receipt header",
            )
        })?;
        let index = Index::decode(input, 0, 0)?;
        let mut settings = Settings::parse(&index.config)?;
        settings.check(&index)?;
        let scope = Scope::read(&index.config)?;
        if scope != Scope::User && !settings.upgrade_electron {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(Self {
            index,
            settings,
            scope,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use install_rs_bundle::UNINSTALLER_EXE;

    #[test]
    fn rejects_a_receipt_that_lists_the_uninstaller_as_payload() {
        let index = Index {
            config: "product_name=Demo App\napp_exe=".to_owned(),
            entries: vec![Entry::new(UNINSTALLER_EXE.to_owned(), false, 0)],
        };
        let mut bytes = HEADER.to_vec();
        bytes.extend(index.encode().unwrap());
        assert!(Receipt::decode(&bytes).is_err());
    }
}

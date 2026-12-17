use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct SetupConfig {
    pub(crate) language: Option<String>,
    pub(crate) slideshow: SlideshowConfig,
}

pub(crate) struct SlideshowConfig {
    pub(crate) images: Vec<PathBuf>,
    pub(crate) interval: Duration,
}

impl Default for SlideshowConfig {
    fn default() -> Self {
        Self {
            images: Vec::new(),
            interval: Duration::from_secs(3),
        }
    }
}

impl SetupConfig {
    pub(crate) fn load(directory: Option<&Path>) -> Self {
        directory
            .and_then(|directory| {
                let input = fs::read_to_string(directory.join("install-rs.ini")).ok()?;
                Some(Self::from_ini(directory, &input))
            })
            .unwrap_or_default()
    }

    fn from_ini(directory: &Path, input: &str) -> Self {
        let mut entries = parse_ini(input);
        let mut slideshow = SlideshowConfig::default();
        if let Some(images) = entries.get("progress_images") {
            slideshow.images = images
                .split('|')
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(|path| directory.join(path))
                .collect();
        }
        if let Some(milliseconds) = entries
            .get("progress_interval_ms")
            .and_then(|value| value.parse::<u64>().ok())
            .filter(|&value| value > 0)
        {
            slideshow.interval = Duration::from_millis(milliseconds);
        }
        Self {
            language: entries.remove("language"),
            slideshow,
        }
    }
}

pub(crate) fn parse_ini(input: &str) -> BTreeMap<String, String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slideshow_preserves_the_configured_order_and_resolves_relative_paths() {
        let base = Path::new(r"D:\发布目录");
        let settings = SetupConfig::from_ini(
            base,
            "\u{feff}language=en-US\nprogress_images= 图片/图一.png | | E:\\Shared Images\\two.jpg\nprogress_interval_ms=725\n",
        );
        assert_eq!(settings.language.as_deref(), Some("en-US"));
        assert_eq!(
            settings.slideshow.images,
            [
                base.join("图片/图一.png"),
                PathBuf::from(r"E:\Shared Images\two.jpg")
            ]
        );
        assert_eq!(settings.slideshow.interval, Duration::from_millis(725));
    }

    #[test]
    fn slideshow_uses_its_normal_interval_when_the_value_is_invalid() {
        for value in ["0", "-1", "fast", ""] {
            let settings =
                SetupConfig::from_ini(Path::new("."), &format!("progress_interval_ms={value}"));
            assert_eq!(settings.slideshow.interval, Duration::from_secs(3));
        }
    }
}

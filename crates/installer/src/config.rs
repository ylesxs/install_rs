use std::time::Duration;

use install_rs_bundle::{Bundle, parse_config};

use crate::ui::theme::ThemeColors;

#[derive(Default)]
pub(crate) struct SetupConfig {
    pub(crate) language: Option<String>,
    pub(crate) welcome_image: Option<String>,
    pub(crate) loading_image: Option<String>,
    pub(crate) slideshow: SlideshowConfig,
    pub(crate) colors: ThemeColors,
}

pub(crate) struct SlideshowConfig {
    pub(crate) images: Vec<String>,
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
    pub(crate) fn load(bundle: Option<&Bundle>) -> Self {
        bundle
            .map(|bundle| Self::parse(&bundle.index.config))
            .unwrap_or_default()
    }

    pub(crate) fn parse(input: &str) -> Self {
        let mut entries = parse_config(input);
        let mut slideshow = SlideshowConfig::default();
        if let Some(images) = entries.get("progress_images") {
            slideshow.images = images
                .split('|')
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .map(str::to_owned)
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
            welcome_image: entries.remove("welcome_image"),
            loading_image: entries.remove("loading_image"),
            slideshow,
            colors: ThemeColors::from_entries(&entries),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_images_keep_their_resource_names() {
        let settings = SetupConfig::parse(
            "welcome_image=图片/Welcome Image.png\nloading_image=图片/Loading Image.jpg\n",
        );
        assert_eq!(
            settings.welcome_image.as_deref(),
            Some("图片/Welcome Image.png")
        );
        assert_eq!(
            settings.loading_image.as_deref(),
            Some("图片/Loading Image.jpg")
        );
    }

    #[test]
    fn slideshow_preserves_the_configured_resource_order() {
        let settings = SetupConfig::parse(
            "\u{feff}language=en-US\nprogress_images= 图片/图一.png | | Shared Images/two.jpg\nprogress_interval_ms=725\n",
        );
        assert_eq!(settings.language.as_deref(), Some("en-US"));
        assert_eq!(
            settings.slideshow.images,
            ["图片/图一.png", "Shared Images/two.jpg"]
        );
        assert_eq!(settings.slideshow.interval, Duration::from_millis(725));
    }

    #[test]
    fn slideshow_uses_its_normal_interval_when_the_value_is_invalid() {
        for value in ["0", "-1", "fast", ""] {
            let settings = SetupConfig::parse(&format!("progress_interval_ms={value}"));
            assert_eq!(settings.slideshow.interval, Duration::from_secs(3));
        }
    }
}

use std::collections::BTreeMap;
use std::time::Duration;

use install_rs_bundle::{Bundle, parse_config};

use crate::i18n;
use crate::ui::theme::ThemeColors;

#[derive(Default)]
pub(crate) struct SetupConfig {
    pub(crate) language: Option<String>,
    pub(crate) welcome_image: Option<String>,
    pub(crate) loading_image: Option<String>,
    pub(crate) slideshow: SlideshowConfig,
    pub(crate) colors: ThemeColors,
}

#[derive(Clone)]
pub(crate) struct SlideshowConfig {
    images: Vec<String>,
    localized: BTreeMap<String, Vec<String>>,
    pub(crate) interval: Duration,
}

impl Default for SlideshowConfig {
    fn default() -> Self {
        Self {
            images: Vec::new(),
            localized: BTreeMap::new(),
            interval: Duration::from_secs(3),
        }
    }
}

impl SlideshowConfig {
    pub(crate) fn image_lists<'tag>(
        &self,
        tags: impl IntoIterator<Item = &'tag str>,
    ) -> impl Iterator<Item = &[String]> {
        tags.into_iter()
            .filter_map(|tag| self.localized.get(tag))
            .chain([&self.images])
            .filter(|list| !list.is_empty())
            .map(Vec::as_slice)
    }
}

fn image_paths(value: &str) -> Vec<String> {
    value
        .split('|')
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
        .collect()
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
        for (key, value) in &entries {
            if key == "progress_images" {
                slideshow.images = image_paths(value);
            } else if let Some(tag) = key
                .strip_prefix("progress_images.")
                .and_then(i18n::normalize)
            {
                slideshow.localized.insert(tag, image_paths(value));
            }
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
    fn slideshow_uses_only_matching_lists_before_the_shared_images() {
        let settings = SetupConfig::parse(
            "progress_images=shared.png\nprogress_images.zh-CN=中文.png\n\
             progress_images.EN_us= Slides/First.png | | Slides/Second.jpg\n\
             progress_images.en=family.png\nprogress_images.fr=||\n\
             progress_images.auto=unused.png\nprogress_images../en=unused.png",
        );
        let slides = &settings.slideshow;
        let mut lists = slides.image_lists(["en-us", "en"]);
        assert_eq!(
            lists.next().unwrap(),
            ["Slides/First.png", "Slides/Second.jpg"]
        );
        assert_eq!(lists.next().unwrap(), ["family.png"]);
        assert_eq!(lists.next().unwrap(), ["shared.png"]);
        assert!(lists.next().is_none());

        for tag in ["fr", "de", "auto", "/en"] {
            let mut lists = slides.image_lists([tag]);
            assert_eq!(lists.next().unwrap(), ["shared.png"]);
            assert!(lists.next().is_none());
        }
    }

    #[test]
    fn slideshow_without_shared_images_never_borrows_another_language() {
        let settings = SetupConfig::parse("progress_images.zh=中文.png");
        let slides = &settings.slideshow;
        assert!(slides.image_lists(["en-us", "en"]).next().is_none());
        assert_eq!(
            slides.image_lists(["zh-cn", "zh"]).next().unwrap(),
            ["中文.png"]
        );
    }

    #[test]
    fn slideshow_uses_its_normal_interval_when_the_value_is_invalid() {
        for value in ["0", "-1", "fast", ""] {
            let settings = SetupConfig::parse(&format!("progress_interval_ms={value}"));
            assert_eq!(settings.slideshow.interval, Duration::from_secs(3));
        }
    }
}

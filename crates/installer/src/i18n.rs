use std::collections::BTreeMap;
use std::fmt::{Display, Write};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use install_rs_bundle::{Bundle, parse_config as parse_ini};
use windows::Win32::Foundation::HWND;
use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
use windows::Win32::UI::Controls as controls;
use windows::Win32::UI::WindowsAndMessaging as win;
use windows::core::{HSTRING, PCWSTR, w};

use crate::installation::receipt::Receipt;

const DEFAULT_LANGUAGE: &str = "zh-cn";
const CHINESE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/locales/zh-CN.ini"
));
const ENGLISH: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/locales/en-US.ini"
));
static CURRENT: OnceLock<Language> = OnceLock::new();

struct Language {
    tag: String,
    // A regional selection can share a built-in catalog, e.g. en-GB uses en-US.
    variant: Option<String>,
    messages: BTreeMap<String, Message>,
}

struct Message {
    text: String,
    wide: HSTRING,
}

impl Language {
    fn from_catalog(tag: &str, overrides: BTreeMap<String, String>, product: Option<&str>) -> Self {
        let mut messages = parse_ini(CHINESE);
        if tag.split('-').next() == Some("en") {
            messages.extend(parse_ini(ENGLISH));
        }
        if product.is_some() {
            for (key, bundled_key) in [
                ("page.installing_detail", "bundle.installing_detail"),
                ("uninstall.confirm", "bundle.uninstall_confirm"),
            ] {
                if let Some(text) = overrides
                    .get(bundled_key)
                    .or_else(|| messages.get(bundled_key))
                    .cloned()
                {
                    messages.insert(key.to_owned(), text);
                }
            }
        }
        for (key, translation) in overrides {
            if let Some(text) = messages.get_mut(&key) {
                *text = translation;
            }
        }
        if let Some(product) = product {
            for key in ["app.title", "app.display_name"] {
                messages.insert(key.to_owned(), product.to_owned());
            }
        }

        Self {
            tag: tag.to_owned(),
            variant: None,
            messages: messages
                .into_iter()
                .map(|(key, text)| {
                    let wide = HSTRING::from(text.as_str());
                    (key, Message { text, wide })
                })
                .collect(),
        }
    }

    fn from_directory(
        directory: Option<&Path>,
        configured: Option<&str>,
        system_language: &str,
        bundle: Option<&Bundle>,
    ) -> Self {
        configured
            .and_then(|tag| Self::choose(directory, tag, bundle))
            .or_else(|| Self::choose(directory, system_language, bundle))
            .unwrap_or_else(|| {
                Self::from_catalog(DEFAULT_LANGUAGE, BTreeMap::new(), product_name(bundle))
            })
    }

    fn choose(directory: Option<&Path>, requested: &str, bundle: Option<&Bundle>) -> Option<Self> {
        let tag = normalize(requested)?;
        let family = tag.split('-').next()?;
        let read = |tag| read_locale(directory, tag, bundle);
        let overrides = read(&tag)
            .or_else(|| read(family))
            .map_or_else(BTreeMap::new, |text| parse_ini(&text));

        let preferred = match (family, overrides.is_empty()) {
            ("en", true) => "en-us",
            ("zh", true) => DEFAULT_LANGUAGE,
            (_, false) => &tag,
            _ => return None,
        };
        let mut language = Self::from_catalog(preferred, overrides, product_name(bundle));
        language.variant = (tag != preferred).then_some(tag);
        Some(language)
    }

    fn resource_tags(&self) -> impl Iterator<Item = &str> {
        let selected = self.variant.as_deref().unwrap_or(&self.tag);
        let tags = std::iter::successors(Some(selected), |tag| {
            tag.rsplit_once('-').map(|(base, _)| base)
        });
        let catalog = (!tags.clone().any(|tag| tag == self.tag)).then_some(self.tag.as_str());
        tags.chain(catalog)
    }

    fn from_snapshot(snapshot: &str) -> Self {
        let mut messages = parse_ini(snapshot);
        let tag = messages
            .remove("language")
            .and_then(|tag| normalize(&tag))
            .unwrap_or_else(|| DEFAULT_LANGUAGE.to_owned());
        Self::from_catalog(&tag, messages, None)
    }

    fn default_language() -> Self {
        Self::from_catalog(DEFAULT_LANGUAGE, BTreeMap::new(), None)
    }

    fn snapshot(&self) -> String {
        let mut result = format!("language={}\n", self.tag);
        for (key, message) in &self.messages {
            let _ = writeln!(result, "{key}={}", message.text);
        }
        result
    }
}

fn product_name(bundle: Option<&Bundle>) -> Option<&str> {
    bundle.map(|bundle| bundle.settings.product_name.as_str())
}

fn read_locale(directory: Option<&Path>, tag: &str, bundle: Option<&Bundle>) -> Option<String> {
    let name = format!("locales/{tag}.ini");
    if let Some(bundle) = bundle {
        return bundle
            .read_resource(&name)
            .ok()
            .flatten()
            .and_then(|bytes| String::from_utf8(bytes).ok());
    }
    fs::read_to_string(directory?.join(name)).ok()
}

pub(crate) fn normalize(tag: &str) -> Option<String> {
    let tag = tag.trim().replace('_', "-").to_ascii_lowercase();
    if tag == "auto"
        || tag.len() > 85
        || !tag.split('-').all(|part| {
            !part.is_empty()
                && part.len() <= 8
                && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    {
        return None;
    }
    Some(tag)
}

fn system_ui_language() -> String {
    let mut name = [0u16; 85];
    // SAFETY: Windows writes the locale name into the supplied UTF-16 buffer.
    let length =
        unsafe { LCIDToLocaleName(u32::from(GetUserDefaultUILanguage()), Some(&mut name), 0) };
    if length > 0 {
        String::from_utf16_lossy(&name[..length as usize - 1])
    } else {
        DEFAULT_LANGUAGE.to_owned()
    }
}

pub(crate) fn init_setup(
    directory: Option<&Path>,
    configured: Option<&str>,
    bundle: Option<&Bundle>,
) {
    CURRENT.get_or_init(|| {
        Language::from_directory(directory, configured, &system_ui_language(), bundle)
    });
}

pub(crate) fn init_installed(root: &Path) {
    CURRENT.get_or_init(|| {
        Receipt::read(root).map_or_else(
            |_| Language::default_language(),
            |receipt| Language::from_snapshot(&receipt.index.config),
        )
    });
}

fn current() -> &'static Language {
    CURRENT.get_or_init(Language::default_language)
}

pub(crate) fn resource_tags() -> impl Iterator<Item = &'static str> {
    current().resource_tags()
}

pub(crate) fn tr(key: &'static str) -> &'static str {
    current()
        .messages
        .get(key)
        .map_or(key, |message| message.text.as_str())
}

pub(crate) fn wide(key: &'static str) -> PCWSTR {
    current()
        .messages
        .get(key)
        .map_or(w!(""), |message| PCWSTR(message.wide.as_ptr()))
}

pub(crate) fn format_text(key: &'static str, values: &[(&str, &dyn Display)]) -> String {
    render(tr(key), values)
}

fn render(mut template: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut result = String::with_capacity(template.len());
    while let Some((before, after)) = template.split_once('{') {
        let Some((name, remaining)) = after.split_once('}') else {
            break;
        };
        result.push_str(before);
        if let Some((_, value)) = values.iter().find(|(key, _)| *key == name) {
            let _ = write!(result, "{value}");
        } else {
            result.push('{');
            result.push_str(name);
            result.push('}');
        }
        template = remaining;
    }
    result.push_str(template);
    result
}

pub(crate) fn error(key: &'static str, cause: impl Display) -> String {
    format_text("error.detail", &[("message", &tr(key)), ("error", &cause)])
}

pub(crate) fn snapshot() -> String {
    current().snapshot()
}

#[derive(Clone, Copy)]
pub(crate) enum DialogKind {
    Warning,
    Error,
    Confirm,
}

pub(crate) fn show_dialog(
    owner: Option<HWND>,
    text: &str,
    title: &str,
    kind: DialogKind,
) -> win::MESSAGEBOX_RESULT {
    let message = HSTRING::from(text);
    let title = HSTRING::from(title);
    let (icon, fallback_style) = match kind {
        DialogKind::Warning => (controls::TD_WARNING_ICON, win::MB_OK | win::MB_ICONWARNING),
        DialogKind::Error => (controls::TD_ERROR_ICON, win::MB_OK | win::MB_ICONERROR),
        DialogKind::Confirm => (
            controls::TD_INFORMATION_ICON,
            win::MB_YESNO | win::MB_ICONQUESTION | win::MB_DEFBUTTON2,
        ),
    };
    let notice = [controls::TASKDIALOG_BUTTON {
        nButtonID: win::IDOK.0,
        pszButtonText: wide("dialog.ok"),
    }];
    let confirm = [
        controls::TASKDIALOG_BUTTON {
            nButtonID: win::IDYES.0,
            pszButtonText: wide("dialog.yes"),
        },
        controls::TASKDIALOG_BUTTON {
            nButtonID: win::IDNO.0,
            pszButtonText: wide("dialog.no"),
        },
    ];
    let (buttons, default) = if matches!(kind, DialogKind::Confirm) {
        (confirm.as_slice(), win::IDNO.0)
    } else {
        (notice.as_slice(), win::IDOK.0)
    };
    let config = controls::TASKDIALOGCONFIG {
        cbSize: size_of::<controls::TASKDIALOGCONFIG>() as u32,
        hwndParent: owner.unwrap_or_default(),
        dwFlags: controls::TDF_ALLOW_DIALOG_CANCELLATION
            | controls::TDF_POSITION_RELATIVE_TO_WINDOW,
        pszWindowTitle: PCWSTR(title.as_ptr()),
        pszContent: PCWSTR(message.as_ptr()),
        Anonymous1: controls::TASKDIALOGCONFIG_0 { pszMainIcon: icon },
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: default,
        ..Default::default()
    };
    let mut result = 0;
    // SAFETY: The dialog is modal and the owner, strings, and button array outlive the calls.
    unsafe {
        if controls::TaskDialogIndirect(&config, Some(&mut result), None, None).is_ok() {
            win::MESSAGEBOX_RESULT(result)
        } else {
            win::MessageBoxW(owner, &message, &title, fallback_style)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &str) -> Vec<&str> {
        let mut names: Vec<_> = text
            .split('{')
            .skip(1)
            .filter_map(|part| part.split_once('}').map(|(name, _)| name))
            .collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn embedded_catalogs_have_the_same_messages_and_placeholders() {
        let chinese = parse_ini(CHINESE);
        let english = parse_ini(ENGLISH);
        assert_eq!(
            chinese.keys().collect::<Vec<_>>(),
            english.keys().collect::<Vec<_>>()
        );
        for (key, message) in chinese {
            assert_eq!(
                placeholders(&message),
                placeholders(&english[&key]),
                "{key}"
            );
        }
    }

    #[test]
    fn uses_system_language_variants_and_falls_back_to_chinese() {
        assert_eq!(
            Language::from_directory(None, None, "en-GB", None).tag,
            "en-us"
        );
        assert_eq!(
            Language::from_directory(None, None, "zh-Hans", None).tag,
            DEFAULT_LANGUAGE
        );
        assert_eq!(
            Language::from_directory(None, None, "de-DE", None).tag,
            DEFAULT_LANGUAGE
        );
        assert!(normalize("../en-US").is_none());
        assert!(normalize("auto").is_none());
    }

    #[test]
    fn resource_languages_follow_the_selected_locale_and_its_catalog() {
        for (setting, system, expected) in [
            ("auto", "en-GB", vec!["en-gb", "en", "en-us"]),
            (
                "zh-Hans-CN",
                "en-US",
                vec!["zh-hans-cn", "zh-hans", "zh", "zh-cn"],
            ),
            ("en-US-test", "en-GB", vec!["en-us-test", "en-us", "en"]),
            ("zh_CN", "en-US", vec!["zh-cn", "zh"]),
            ("en-US", "zh-CN", vec!["en-us", "en"]),
            ("de-DE", "zh-CN", vec!["zh-cn", "zh"]),
            ("auto", "de-DE", vec!["zh-cn", "zh"]),
        ] {
            let language = Language::from_directory(None, Some(setting), system, None);
            assert_eq!(language.resource_tags().collect::<Vec<_>>(), expected);
        }
        let custom = Language::from_snapshot("language=fr-CA\nbutton.finish=Terminer");
        assert_eq!(custom.resource_tags().collect::<Vec<_>>(), ["fr-ca", "fr"]);
    }

    #[test]
    fn application_display_name_uses_the_bundled_product_in_both_languages() {
        for (tag, product) in [("zh-cn", "示例应用 Dev"), ("en-us", "Example Chat")] {
            let overrides =
                BTreeMap::from([("app.display_name".to_owned(), "InstallRs".to_owned())]);
            let language = Language::from_catalog(tag, overrides, Some(product));
            assert_eq!(language.messages["app.display_name"].text, product);
        }
    }

    #[test]
    fn snapshot_keeps_configured_translations_and_fills_missing_messages() {
        let saved = "\u{feff}language=fr-FR\npage.welcome=Bienvenue\nbutton.finish=Terminer\nbutton.install=\n";
        let language = Language::from_snapshot(saved);
        let restored = Language::from_snapshot(&language.snapshot());
        assert_eq!(restored.tag, "fr-fr");
        assert_eq!(restored.messages["button.finish"].text, "Terminer");
        assert!(!restored.messages.contains_key("page.welcome"));
        assert_eq!(restored.messages["button.install"].text, "开始安装");
    }

    #[test]
    fn inserted_values_are_rendered_as_literal_text() {
        assert_eq!(
            render(
                "{message} ({error})",
                &[("message", &"Path {error}"), ("error", &5)]
            ),
            "Path {error} (5)",
        );
    }
}

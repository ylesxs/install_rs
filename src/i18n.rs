use std::collections::BTreeMap;
use std::fmt::{Display, Write};
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use windows::Win32::Foundation::HWND;
use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};
use windows::Win32::UI::Controls as controls;
use windows::Win32::UI::WindowsAndMessaging as win;
use windows::core::{HSTRING, PCWSTR, w};

const DEFAULT_LANGUAGE: &str = "zh-cn";
const CHINESE: &str = include_str!("../assets/locales/zh-CN.ini");
const ENGLISH: &str = include_str!("../assets/locales/en-US.ini");
pub(crate) const INSTALLED_LANGUAGE: &str = "InstallRs.language.ini";

static CURRENT: OnceLock<Language> = OnceLock::new();

struct Language {
    tag: String,
    messages: BTreeMap<String, Message>,
}

struct Message {
    text: String,
    wide: HSTRING,
}

impl Language {
    fn from_catalog(tag: &str, overrides: BTreeMap<String, String>) -> Self {
        let mut messages = parse(CHINESE);
        if tag.split('-').next() == Some("en") {
            messages.extend(parse(ENGLISH));
        }
        for (key, translation) in overrides {
            if let Some(text) = messages.get_mut(&key) {
                *text = translation;
            }
        }

        Self {
            tag: tag.to_owned(),
            messages: messages
                .into_iter()
                .map(|(key, text)| {
                    let wide = HSTRING::from(text.as_str());
                    (key, Message { text, wide })
                })
                .collect(),
        }
    }

    fn from_directory(directory: Option<&Path>, system_language: &str) -> Self {
        let configured = directory
            .and_then(|directory| fs::read_to_string(directory.join("install-rs.ini")).ok())
            .and_then(|text| parse(&text).remove("language"));
        configured
            .as_deref()
            .and_then(|tag| Self::choose(directory, tag))
            .or_else(|| Self::choose(directory, system_language))
            .unwrap_or_else(Self::default_language)
    }

    fn choose(directory: Option<&Path>, requested: &str) -> Option<Self> {
        let tag = normalize(requested)?;
        let family = tag.split('-').next()?;
        let overrides = directory
            .and_then(|directory| {
                let resources = directory.join("locales");
                fs::read_to_string(resources.join(format!("{tag}.ini")))
                    .or_else(|_| fs::read_to_string(resources.join(format!("{family}.ini"))))
                    .ok()
            })
            .map_or_else(BTreeMap::new, |text| parse(&text));

        let preferred = match (family, overrides.is_empty()) {
            ("en", true) => "en-us",
            ("zh", true) => DEFAULT_LANGUAGE,
            (_, false) => &tag,
            _ => return None,
        };
        Some(Self::from_catalog(preferred, overrides))
    }

    fn from_snapshot(snapshot: &str) -> Self {
        let mut messages = parse(snapshot);
        let tag = messages
            .remove("language")
            .and_then(|tag| normalize(&tag))
            .unwrap_or_else(|| DEFAULT_LANGUAGE.to_owned());
        Self::from_catalog(&tag, messages)
    }

    fn default_language() -> Self {
        Self::from_catalog(DEFAULT_LANGUAGE, BTreeMap::new())
    }

    fn snapshot(&self) -> String {
        let mut result = format!("language={}\n", self.tag);
        for (key, message) in &self.messages {
            let _ = writeln!(result, "{key}={}", message.text);
        }
        result
    }
}

fn normalize(tag: &str) -> Option<String> {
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

fn parse(input: &str) -> BTreeMap<String, String> {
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

pub(crate) fn init_setup(directory: Option<&Path>) {
    CURRENT.get_or_init(|| Language::from_directory(directory, &system_ui_language()));
}

pub(crate) fn init_installed(root: &Path) {
    CURRENT.get_or_init(|| {
        fs::read_to_string(root.join(INSTALLED_LANGUAGE)).map_or_else(
            |_| Language::default_language(),
            |text| Language::from_snapshot(&text),
        )
    });
}

fn current() -> &'static Language {
    CURRENT.get_or_init(Language::default_language)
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

pub(crate) fn sample_readme() -> &'static [u8] {
    if current().tag.split('-').next() == Some("en") {
        include_bytes!("../assets/sample/readme.en-US.txt")
    } else {
        include_bytes!("../assets/sample/使用说明.txt")
    }
}

#[derive(Clone, Copy)]
pub(crate) enum DialogKind {
    Information,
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
        DialogKind::Information => (
            controls::TD_INFORMATION_ICON,
            win::MB_OK | win::MB_ICONINFORMATION,
        ),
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
        let chinese = parse(CHINESE);
        let english = parse(ENGLISH);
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
        assert_eq!(Language::from_directory(None, "en-GB").tag, "en-us");
        assert_eq!(
            Language::from_directory(None, "zh-Hans").tag,
            DEFAULT_LANGUAGE
        );
        assert_eq!(
            Language::from_directory(None, "de-DE").tag,
            DEFAULT_LANGUAGE
        );
        assert!(normalize("../en-US").is_none());
        assert!(normalize("auto").is_none());
    }

    #[test]
    fn snapshot_keeps_configured_translations_and_fills_missing_messages() {
        let saved = "\u{feff}language=fr-FR\npage.welcome=Bienvenue\nbutton.next=\n";
        let language = Language::from_snapshot(saved);
        let restored = Language::from_snapshot(&language.snapshot());
        assert_eq!(restored.tag, "fr-fr");
        assert_eq!(restored.messages["page.welcome"].text, "Bienvenue");
        assert_eq!(restored.messages["button.next"].text, "下一步");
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

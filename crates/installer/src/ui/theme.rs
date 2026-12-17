use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::from_mut;

use windows::Win32::Foundation::{COLORREF, CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD, RegCloseKey,
    RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW,
};
use windows::Win32::System::Threading::{
    CloseThreadpoolWait, CreateEventW, CreateThreadpoolWait, PTP_CALLBACK_INSTANCE, PTP_WAIT,
    SetThreadpoolWait, WaitForThreadpoolWaitCallbacks,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{PCWSTR, Result, w};

const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
pub(crate) const WM_APP_THEME_CHANGED: u32 = WM_APP + 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Theme {
    Light,
    Dark,
}

impl Theme {
    pub(crate) fn system() -> Self {
        let mut light = 1u32;
        let mut size = size_of_val(&light) as u32;
        // SAFETY: Windows receives a DWORD-sized writable buffer and its length.
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PERSONALIZE,
                w!("AppsUseLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some(from_mut(&mut light).cast()),
                Some(&mut size),
            )
        };
        if read.is_ok() && light == 0 {
            Self::Dark
        } else {
            Self::Light
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ThemeColors {
    light: Palette,
    dark: Palette,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            light: LIGHT,
            dark: DARK,
        }
    }
}

impl ThemeColors {
    pub(crate) fn from_entries(entries: &BTreeMap<String, String>) -> Self {
        let mut colors = Self::default();
        colors.light.apply_entries("light", entries);
        colors.dark.apply_entries("dark", entries);
        colors
    }

    pub(crate) fn palette(&self, theme: Theme) -> &Palette {
        match theme {
            Theme::Light => &self.light,
            Theme::Dark => &self.dark,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    pub(crate) background: [u32; 2],
    pub(crate) text: u32,
    pub(crate) detail_text: u32,
    pub(crate) control_text: u32,
    pub(crate) error_text: u32,
    pub(crate) field: u32,
    pub(crate) field_border: u32,
    pub(crate) field_focus: u32,
    pub(crate) progress_track: u32,
    pub(crate) progress_fill: u32,
    pub(crate) accent: u32,
    pub(crate) accent_hover: u32,
    pub(crate) accent_pressed: u32,
    pub(crate) accent_text: u32,
    pub(crate) secondary: u32,
    pub(crate) secondary_active: u32,
    pub(crate) checkbox_border: u32,
    pub(crate) checkbox_tick: u32,
    pub(crate) caption_icon: u32,
    pub(crate) minimize_active: u32,
    pub(crate) close_active: u32,
    pub(crate) close_active_icon: u32,
}

impl Palette {
    fn apply_entries(&mut self, theme: &str, entries: &BTreeMap<String, String>) {
        let [background_top, background_bottom] = &mut self.background;
        for (name, target) in [
            ("background_top", background_top),
            ("background_bottom", background_bottom),
            ("text", &mut self.text),
            ("detail_text", &mut self.detail_text),
            ("control_text", &mut self.control_text),
            ("error_text", &mut self.error_text),
            ("field", &mut self.field),
            ("field_border", &mut self.field_border),
            ("field_focus", &mut self.field_focus),
            ("progress_track", &mut self.progress_track),
            ("progress_fill", &mut self.progress_fill),
            ("accent", &mut self.accent),
            ("accent_hover", &mut self.accent_hover),
            ("accent_pressed", &mut self.accent_pressed),
            ("accent_text", &mut self.accent_text),
            ("secondary", &mut self.secondary),
            ("secondary_active", &mut self.secondary_active),
            ("checkbox_border", &mut self.checkbox_border),
            ("checkbox_tick", &mut self.checkbox_tick),
            ("caption_icon", &mut self.caption_icon),
            ("minimize_active", &mut self.minimize_active),
            ("close_active", &mut self.close_active),
            ("close_active_icon", &mut self.close_active_icon),
        ] {
            if let Some(color) = entries
                .get(&format!("theme.{theme}.{name}"))
                .and_then(|value| parse_color(value))
            {
                *target = color;
            }
        }
    }
}

fn parse_color(value: &str) -> Option<u32> {
    let rgb = value.strip_prefix('#')?;
    if rgb.len() != 6 || !rgb.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(rgb, 16)
        .ok()
        .map(|rgb| 0xff000000 | rgb)
}

const LIGHT: Palette = Palette {
    background: [0xffedf2ff, 0xffffffff],
    text: 0xff192337,
    detail_text: 0xff626d83,
    control_text: 0xff455372,
    error_text: 0xffa43950,
    field: 0xffffffff,
    field_border: 0xffd5def0,
    field_focus: 0xff7187e4,
    progress_track: 0xffe3e9f5,
    progress_fill: 0xff465bd7,
    accent: 0xff465bd7,
    accent_hover: 0xff3b50c7,
    accent_pressed: 0xff3044ad,
    accent_text: 0xffffffff,
    secondary: 0xffedf1fa,
    secondary_active: 0xffe2e8f6,
    checkbox_border: 0xff76839c,
    checkbox_tick: 0xffffffff,
    caption_icon: 0xff4a566e,
    minimize_active: 0xffe4eaf6,
    close_active: 0xfffce7ec,
    close_active_icon: 0xffae2e49,
};

const DARK: Palette = Palette {
    background: [0xff222b43, 0xff141925],
    text: 0xffeef2ff,
    detail_text: 0xffaebad3,
    control_text: 0xffd7e0f4,
    error_text: 0xffff98a8,
    field: 0xff20283a,
    field_border: 0xff5b6989,
    field_focus: 0xff96a7ff,
    progress_track: 0xff343f57,
    progress_fill: 0xff9fadff,
    accent: 0xff495dd5,
    accent_hover: 0xff4356c2,
    accent_pressed: 0xff3849ae,
    accent_text: 0xffffffff,
    secondary: 0xff2d3851,
    secondary_active: 0xff3b4866,
    checkbox_border: 0xff8395b7,
    checkbox_tick: 0xffffffff,
    caption_icon: 0xffc6d1e8,
    minimize_active: 0xff39445f,
    close_active: 0xff632e3f,
    close_active_icon: 0xffffbec9,
};

pub(crate) fn color_ref(argb: u32) -> COLORREF {
    let red = (argb >> 16) & 0xff;
    let green = argb & 0xff00;
    let blue = (argb & 0xff) << 16;
    COLORREF(red | green | blue)
}

pub(crate) struct ThemeWatch {
    key: HKEY,
    event: HANDLE,
    wait: PTP_WAIT,
}

impl ThemeWatch {
    pub(crate) fn start(window: HWND) -> Result<Self> {
        let mut watch = Self {
            key: HKEY::default(),
            event: HANDLE::default(),
            wait: PTP_WAIT(0),
        };
        // SAFETY: The watch owns the handles and is stopped before its window is destroyed.
        unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PERSONALIZE,
                None,
                KEY_NOTIFY,
                &mut watch.key,
            )
            .ok()?;
            watch.event = CreateEventW(None, false, false, None)?;
            watch.wait = CreateThreadpoolWait(Some(notify_window), Some(window.0), None)?;
        }
        watch.arm()?;
        Ok(watch)
    }

    pub(crate) fn arm(&self) -> Result<()> {
        // SAFETY: The watch keeps the registry key and event alive until the wait ends.
        unsafe {
            RegNotifyChangeKeyValue(
                self.key,
                false,
                REG_NOTIFY_CHANGE_LAST_SET,
                Some(self.event),
                true,
            )
            .ok()?;
            SetThreadpoolWait(self.wait, Some(self.event), None);
        }
        Ok(())
    }
}

impl Drop for ThemeWatch {
    fn drop(&mut self) {
        // SAFETY: Stop and drain the callback before releasing the window or event handle.
        unsafe {
            if self.wait.0 != 0 {
                SetThreadpoolWait(self.wait, None, None);
                WaitForThreadpoolWaitCallbacks(self.wait, true);
                CloseThreadpoolWait(self.wait);
            }
            if !self.key.is_invalid() {
                let _ = RegCloseKey(self.key);
            }
            if !self.event.is_invalid() {
                let _ = CloseHandle(self.event);
            }
        }
    }
}

unsafe extern "system" fn notify_window(
    _instance: PTP_CALLBACK_INSTANCE,
    context: *mut c_void,
    _wait: PTP_WAIT,
    _result: u32,
) {
    // SAFETY: The context is the live HWND. All theme state is updated on its UI thread.
    let _ = unsafe {
        PostMessageW(
            Some(HWND(context)),
            WM_APP_THEME_CHANGED,
            WPARAM(0),
            LPARAM(0),
        )
    };
}

#[cfg(test)]
mod tests {
    use install_rs_bundle::parse_config;

    use super::*;

    #[test]
    fn theme_colors_apply_valid_overrides_to_each_palette_independently() {
        let entries = parse_config(
            "theme.light.background_top=#aBc012\n\
             theme.light.background_bottom=#12345\n\
             theme.light.accent_text=#+3356A\n\
             theme.dark.progress_fill=#73FE9A\n\
             theme.dark.checkbox_tick=#010203\n\
             theme.dark.accent=#FF112233",
        );
        let colors = ThemeColors::from_entries(&entries);
        let light = colors.palette(Theme::Light);
        let dark = colors.palette(Theme::Dark);

        assert_eq!(light.background, [0xffabc012, LIGHT.background[1]]);
        assert_eq!(light.accent_text, LIGHT.accent_text);
        assert_eq!(light.progress_fill, LIGHT.progress_fill);
        assert_eq!(dark.background, DARK.background);
        assert_eq!(dark.progress_fill, 0xff73fe9a);
        assert_eq!(dark.checkbox_tick, 0xff010203);
        assert_eq!(dark.accent, DARK.accent);
    }
}

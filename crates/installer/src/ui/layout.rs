use windows::Win32::Foundation::RECT;
use windows::core::{HSTRING, PCWSTR};

use crate::i18n::{format_text, tr, wide};
use crate::ui::wizard::{CompletionOption, Flow, Outcome, Page, Wizard};

pub(crate) const WIDTH: i32 = 600;
pub(crate) const TITLE_BAR_HEIGHT: i32 = 44;

pub(crate) fn window_height(flow: Flow) -> i32 {
    match flow {
        Flow::Install => 420,
        Flow::Uninstall => 344,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub(crate) enum Button {
    Minimize = 101,
    CaptionClose = 102,
    Primary = 103,
    Secondary = 104,
    Browse = 107,
    CreateShortcut = 109,
    StartWithWindows = 110,
}

impl Button {
    pub(crate) const SLOT_COUNT: usize =
        Self::StartWithWindows as usize - Self::Minimize as usize + 1;
    pub(crate) const TAB_ORDER: [Self; 7] = [
        Self::Minimize,
        Self::CaptionClose,
        Self::Browse,
        Self::CreateShortcut,
        Self::StartWithWindows,
        Self::Secondary,
        Self::Primary,
    ];

    pub(crate) fn from_id(id: u16) -> Option<Self> {
        Self::TAB_ORDER
            .into_iter()
            .find(|button| *button as u16 == id)
    }

    pub(crate) fn index(self) -> usize {
        self as usize - Self::Minimize as usize
    }

    pub(crate) fn label(self, wizard: Wizard) -> Option<PCWSTR> {
        self.label_key(wizard).map(wide)
    }

    fn label_key(self, wizard: Wizard) -> Option<&'static str> {
        match self {
            Self::Minimize => Some("caption.minimize"),
            Self::CaptionClose
                if wizard.flow == Flow::Uninstall && matches!(wizard.page, Page::Progress(_)) =>
            {
                None
            }
            Self::CaptionClose => Some("caption.close"),
            Self::Primary => wizard.text().primary,
            Self::Secondary => wizard.text().secondary,
            Self::Browse if wizard.shows_directory() => Some(if wizard.upgrading {
                "upgrade.change_folder"
            } else {
                "button.browse"
            }),
            Self::CreateShortcut
                if wizard.flow == Flow::Install
                    && wizard.page == Page::Result(Outcome::Success) =>
            {
                Some("choice.shortcut")
            }
            Self::StartWithWindows
                if wizard.flow == Flow::Install
                    && wizard.page == Page::Result(Outcome::Success) =>
            {
                Some("choice.startup")
            }
            _ => None,
        }
    }

    pub(crate) fn preferred(wizard: Wizard) -> Option<Self> {
        let button = if wizard.flow == Flow::Uninstall && wizard.page == Page::Ready {
            Self::Secondary
        } else {
            Self::Primary
        };
        button.label_key(wizard).map(|_| button)
    }

    pub(crate) fn completion_option(self) -> Option<CompletionOption> {
        match self {
            Self::CreateShortcut => Some(CompletionOption::Shortcut),
            Self::StartWithWindows => Some(CompletionOption::Startup),
            _ => None,
        }
    }

    pub(crate) fn selected(self, wizard: Wizard) -> bool {
        self.completion_option()
            .is_some_and(|option| wizard.completion.selected(option))
    }

    pub(crate) fn control_label(self, wizard: Wizard) -> Option<HSTRING> {
        let label = tr(self.label_key(wizard)?);
        Some(if self.selected(wizard) {
            HSTRING::from(format_text("choice.selected", &[("label", &label)]))
        } else {
            HSTRING::from(label)
        })
    }
}

pub(crate) struct PageText {
    pub(crate) title: PCWSTR,
    pub(crate) detail: Option<PCWSTR>,
    primary: Option<&'static str>,
    secondary: Option<&'static str>,
}

impl Wizard {
    pub(crate) fn text(self) -> PageText {
        let (title, detail, primary, secondary) = match (self.flow, self.page) {
            (_, Page::Loading) => ("page.loading", None, None, None),
            (Flow::Install, Page::Ready) => (
                "app.display_name",
                None,
                Some(if self.upgrading {
                    "upgrade.button"
                } else {
                    "button.install"
                }),
                None,
            ),
            (Flow::Uninstall, Page::Ready) => (
                "uninstall.confirm",
                None,
                Some("button.uninstall"),
                Some("button.cancel"),
            ),
            (Flow::Install, Page::Progress(progress)) if progress.cancelling => (
                "page.cancelling",
                Some("page.cancelling_detail"),
                None,
                None,
            ),
            (Flow::Install, Page::Progress(_)) if self.upgrading => (
                "upgrade.running",
                Some("upgrade.running_detail"),
                None,
                None,
            ),
            (Flow::Install, Page::Progress(_)) => (
                "page.installing",
                Some("page.installing_detail"),
                None,
                None,
            ),
            (Flow::Uninstall, Page::Progress(_)) => ("uninstall.running", None, None, None),
            (Flow::Install, Page::Result(Outcome::Success)) => {
                ("app.display_name", None, Some("button.finish"), None)
            }
            (Flow::Uninstall, Page::Result(Outcome::Success)) => {
                ("uninstall.done", None, Some("button.finish"), None)
            }
            (Flow::Install, Page::Result(Outcome::Failure)) if self.upgrading => (
                "upgrade.failed",
                None,
                Some("upgrade.retry"),
                Some("button.close"),
            ),
            (Flow::Install, Page::Result(Outcome::Failure)) => (
                "page.failed",
                Some("page.failed_detail"),
                Some("button.back"),
                Some("button.close"),
            ),
            (Flow::Uninstall, Page::Result(Outcome::Failure)) => (
                "uninstall.failed",
                None,
                Some("button.back"),
                Some("button.close"),
            ),
            (_, Page::Result(Outcome::Cancelled)) => (
                "page.cancelled",
                Some("page.cancelled_detail"),
                Some(if self.upgrading {
                    "upgrade.retry"
                } else {
                    "button.back"
                }),
                Some("button.close"),
            ),
        };
        PageText {
            title: wide(title),
            detail: detail.map(wide),
            primary,
            secondary,
        }
    }
}

pub(crate) fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub(crate) client: RECT,
    pub(crate) dpi: u32,
    pub(crate) wizard: Wizard,
    pub(crate) directory_focused: bool,
}

pub(crate) struct Content {
    pub(crate) image: RECT,
    pub(crate) title: RECT,
    pub(crate) detail: RECT,
    pub(crate) centered: bool,
}

impl Layout {
    pub(crate) fn px(self, value: i32) -> i32 {
        scale(value, self.dpi)
    }

    fn rect(self, left: i32, top: i32, width: i32, height: i32) -> RECT {
        let left = self.client.left + self.px(left);
        let top = self.client.top + self.px(top);
        RECT {
            left,
            top,
            right: left + self.px(width),
            bottom: top + self.px(height),
        }
    }

    pub(crate) fn centered(self, width: i32, top: i32, height: i32) -> RECT {
        let mut area = self.rect(0, top, width, height);
        let shift = (self.client.right - area.right) / 2;
        area.left += shift;
        area.right += shift;
        area
    }

    pub(crate) fn content(self) -> Content {
        match (self.wizard.flow, self.wizard.page) {
            (_, Page::Loading) => Content {
                image: self.centered(360, 74, 216),
                title: self.centered(516, 302, 40),
                detail: RECT::default(),
                centered: true,
            },
            (Flow::Install, Page::Progress(_)) => Content {
                image: self.rect(380, 99, 174, 174),
                title: self.rect(44, 132, 310, 56),
                detail: self.rect(44, 188, 310, 42),
                centered: false,
            },
            (Flow::Uninstall, page) => {
                // Keep the illustration and heading anchored while removal runs.
                let (title_top, detail) = match page {
                    Page::Ready | Page::Progress(_) => (114, RECT::default()),
                    Page::Result(Outcome::Failure) => (74, self.rect(226, 147, 332, 103)),
                    _ => (114, self.rect(226, 184, 332, 66)),
                };
                Content {
                    image: self.rect(54, 77, 142, 142),
                    title: self.rect(226, title_top, 332, 68),
                    detail,
                    centered: false,
                }
            }
            (Flow::Install, Page::Result(Outcome::Failure | Outcome::Cancelled)) => Content {
                image: self.centered(102, 54, 102),
                title: self.centered(512, 160, 42),
                detail: self.centered(512, 206, 114),
                centered: true,
            },
            _ => Content {
                image: self.centered(108, 47, 108),
                title: self.centered(516, 160, 40),
                detail: RECT::default(),
                centered: true,
            },
        }
    }

    pub(crate) fn slideshow_area(self) -> RECT {
        self.rect(366, 79, 200, 224)
    }

    fn footer_top(self) -> i32 {
        let height = match (self.wizard.flow, self.wizard.page) {
            (_, Page::Progress(_)) => 62,
            (Flow::Install, Page::Ready | Page::Result(Outcome::Success)) => 176,
            _ => 78,
        };
        self.client.bottom - self.px(height)
    }

    pub(crate) fn progress_track(self) -> RECT {
        let inset = self.px(16);
        let bottom = self.client.bottom - self.px(14);
        RECT {
            left: self.client.left + inset,
            top: bottom - self.px(6),
            right: self.client.right - inset,
            bottom,
        }
    }

    pub(crate) fn progress_label(self) -> RECT {
        let track = self.progress_track();
        let bottom = track.top - self.px(8);
        RECT {
            left: track.right - self.px(72),
            top: bottom - self.px(22),
            right: track.right,
            bottom,
        }
    }

    pub(crate) fn directory_label(self) -> RECT {
        let row = self.directory_row();
        RECT {
            top: row.top - self.px(24),
            bottom: row.top - self.px(5),
            ..row
        }
    }

    fn directory_row(self) -> RECT {
        self.centered(512, 260, 36)
    }

    pub(crate) fn directory_frame(self) -> RECT {
        let row = self.directory_row();
        RECT {
            right: row.right - self.px(106),
            ..row
        }
    }

    pub(crate) fn directory_edit(self) -> RECT {
        let frame = self.directory_frame();
        let padding = self.px(10);
        let height = self.px(24);
        let top = (frame.top + frame.bottom - height) / 2;
        RECT {
            left: frame.left + padding,
            top,
            right: frame.right - padding,
            bottom: top + height,
        }
    }

    pub(crate) fn button(self, button: Button) -> RECT {
        match button {
            Button::Minimize => self.rect(WIDTH - 76, 7, 30, 30),
            Button::CaptionClose => self.rect(WIDTH - 42, 7, 30, 30),
            Button::Primary | Button::Secondary => self.action_button(button),
            Button::CreateShortcut | Button::StartWithWindows => {
                let shortcut = checkbox_width(tr("choice.shortcut"));
                let startup = checkbox_width(tr("choice.startup"));
                let row = self.centered(shortcut + startup + 16, 276, 28);
                if button == Button::CreateShortcut {
                    RECT {
                        right: row.left + self.px(shortcut),
                        ..row
                    }
                } else {
                    RECT {
                        left: row.right - self.px(startup),
                        ..row
                    }
                }
            }
            Button::Browse => {
                let row = self.directory_row();
                RECT {
                    left: row.right - self.px(96),
                    ..row
                }
            }
        }
    }

    fn action_button(self, button: Button) -> RECT {
        match (self.wizard.flow, self.wizard.page) {
            (Flow::Install, Page::Ready) => return self.centered(208, 348, 40),
            (Flow::Install, Page::Result(Outcome::Success)) => return self.centered(168, 326, 40),
            (Flow::Uninstall, Page::Result(Outcome::Success)) => {
                return self.centered(144, 285, 40);
            }
            _ => {}
        }

        let cancel_is_default =
            self.wizard.flow == Flow::Uninstall && self.wizard.page == Page::Ready;
        let on_right = if cancel_is_default {
            button == Button::Secondary
        } else {
            button == Button::Primary
        };
        let width = self.px(124);
        let top = self.footer_top() + self.px(19);
        let right =
            self.client.right - self.px(34) - if on_right { 0 } else { width + self.px(12) };
        RECT {
            left: right - width,
            top,
            right,
            bottom: top + self.px(40),
        }
    }
}

fn checkbox_width(label: &str) -> i32 {
    let text_width: i32 = label
        .chars()
        .take(30)
        .map(|character| if character.is_ascii() { 8 } else { 14 })
        .sum();
    (36 + text_width).min(232)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::wizard::Progress;

    fn layout(flow: Flow, dpi: u32) -> Layout {
        Layout {
            client: RECT {
                right: scale(WIDTH, dpi),
                bottom: scale(window_height(flow), dpi),
                ..RECT::default()
            },
            dpi,
            wizard: Wizard::new(flow),
            directory_focused: false,
        }
    }

    #[test]
    fn loading_image_fits_and_install_controls_are_hidden() {
        for dpi in [96, 120, 144, 192] {
            let mut layout = layout(Flow::Install, dpi);
            layout.wizard.page = Page::Loading;

            let content = layout.content();
            assert!(content.image.top > layout.px(TITLE_BAR_HEIGHT));
            assert!(content.image.bottom < content.title.top);
            assert!(content.title.bottom < layout.client.bottom);
            assert!(!layout.wizard.shows_directory());
            assert!(Button::preferred(layout.wizard).is_none());
            assert!(Button::CaptionClose.label(layout.wizard).is_some());
            assert_eq!(layout.wizard.primary(), crate::ui::wizard::Action::None);
        }
    }

    #[test]
    fn install_and_update_show_only_the_product_name_on_ready_and_success() {
        for (upgrading, browse, primary) in [
            (false, "button.browse", "button.install"),
            (true, "upgrade.change_folder", "upgrade.button"),
        ] {
            let mut wizard = Wizard::new(Flow::Install);
            wizard.upgrading = upgrading;
            wizard.page = Page::Loading;
            wizard.loaded();
            assert_eq!(Button::Browse.label_key(wizard), Some(browse));
            assert_eq!(wizard.text().primary, Some(primary));
            assert_eq!(wizard.text().title, wide("app.display_name"));
            assert!(wizard.text().detail.is_none());

            wizard.page = Page::Result(Outcome::Success);
            assert_eq!(wizard.text().title, wide("app.display_name"));
            assert!(wizard.text().detail.is_none());
            assert_eq!(wizard.text().primary, Some("button.finish"));
            assert!(Button::Browse.label(wizard).is_none());
            assert!(Button::CreateShortcut.label(wizard).is_some());
            assert!(Button::StartWithWindows.label(wizard).is_some());
        }
    }

    #[test]
    fn update_hides_directory_during_progress_and_offers_retry_after_failure() {
        let mut wizard = Wizard::new(Flow::Install);
        wizard.upgrading = true;
        wizard.primary();
        assert!(Button::Browse.label(wizard).is_none());
        assert_eq!(wizard.text().primary, None);
        for outcome in [Outcome::Failure, Outcome::Cancelled] {
            wizard.page = Page::Result(outcome);
            assert_eq!(wizard.text().primary, Some("upgrade.retry"));
            assert!(Button::preferred(wizard) == Some(Button::Primary));
        }
    }

    #[test]
    fn install_and_update_controls_fit_at_common_windows_scales() {
        for dpi in [96, 120, 144, 192] {
            for upgrading in [false, true] {
                let mut layout = layout(Flow::Install, dpi);
                layout.wizard.upgrading = upgrading;
                let directory = layout.directory_frame();
                let edit = layout.directory_edit();
                let browse = layout.button(Button::Browse);
                let start = layout.button(Button::Primary);
                assert!(layout.content().image.bottom < layout.content().title.top);
                assert!(layout.content().title.bottom < layout.directory_label().top);
                assert!(layout.directory_label().bottom < directory.top);
                assert!(directory.left < edit.left && edit.right < directory.right);
                assert!(directory.top < edit.top && edit.bottom < directory.bottom);
                assert!(directory.right < browse.left && browse.right < layout.client.right);
                assert_eq!(
                    (browse.top, browse.bottom),
                    (directory.top, directory.bottom)
                );
                assert!(directory.bottom < start.top);
                assert_eq!(layout.client.bottom - start.bottom, layout.px(32));
                assert!((start.left + start.right - layout.client.right).abs() <= 1);

                layout.wizard.page = Page::Progress(Progress {
                    timer: 1,
                    percent: 50,
                    cancelling: false,
                });
                let progress = layout.progress_track();
                assert_eq!(layout.client.bottom - progress.bottom, layout.px(14));
                assert_eq!(progress.left, layout.px(16));
                assert!(layout.progress_label().bottom < progress.top);
                assert!(layout.content().title.right < layout.content().image.left);

                layout.wizard.page = Page::Result(Outcome::Success);
                let finish = layout.button(Button::Primary);
                let desktop = layout.button(Button::CreateShortcut);
                let startup = layout.button(Button::StartWithWindows);
                assert!(layout.content().title.bottom < desktop.top);
                assert!(desktop.left > 0 && desktop.right < startup.left);
                assert!(startup.right < layout.client.right && startup.bottom < finish.top);
                assert!(finish.bottom < layout.client.bottom);
            }
        }
    }

    #[test]
    fn uninstall_keeps_the_image_and_heading_in_place_from_confirmation_to_success() {
        for dpi in [96, 120, 144, 192] {
            let mut layout = layout(Flow::Uninstall, dpi);
            let content = layout.content();
            assert_eq!(layout.wizard.text().title, wide("uninstall.confirm"));
            assert!(layout.wizard.text().detail.is_none());
            assert_eq!(content.detail, RECT::default());
            let remove = layout.button(Button::Primary);
            let cancel = layout.button(Button::Secondary);
            assert!(content.image.right < content.title.left);
            assert!(
                (content.image.top + content.image.bottom
                    - content.title.top
                    - content.title.bottom)
                    .abs()
                    <= 2
            );
            assert!(remove.top > layout.footer_top() && remove.right < cancel.left);
            assert!(cancel.right < layout.client.right && cancel.bottom < layout.client.bottom);
            assert!(matches!(
                Button::preferred(layout.wizard),
                Some(Button::Secondary)
            ));
            layout.wizard.primary();
            let running = layout.content();
            assert_eq!(layout.wizard.text().title, wide("uninstall.running"));
            assert!(layout.wizard.text().detail.is_none());
            assert_eq!(running.detail, RECT::default());
            assert_eq!(running.image, content.image);
            assert_eq!(running.title, content.title);
            assert!(running.title.bottom < layout.progress_label().top);
            layout.wizard.page = Page::Result(Outcome::Success);
            assert_eq!(layout.content().image, content.image);
            assert_eq!(layout.content().title, content.title);
            assert!(layout.content().detail.bottom < layout.button(Button::Primary).top);
        }
    }
}

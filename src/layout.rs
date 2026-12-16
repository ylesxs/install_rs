use windows::Win32::Foundation::RECT;
use windows::core::{PCWSTR, w};

use crate::wizard::{CompletionOption, Outcome, Page, Wizard};

pub(crate) const WIDTH: i32 = 600;
pub(crate) const HEIGHT: i32 = 420;
pub(crate) const TITLE_BAR_HEIGHT: i32 = 44;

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

    pub(crate) fn label(self, page: Page) -> Option<PCWSTR> {
        match self {
            Self::Minimize => Some(w!("最小化")),
            Self::CaptionClose => Some(w!("关闭窗口")),
            Self::Primary => page.text().primary,
            Self::Secondary => page.text().secondary,
            Self::Browse if page == Page::Options => Some(w!("浏览…")),
            Self::CreateShortcut if page == Page::Result(Outcome::Success) => {
                Some(w!("创建快捷方式"))
            }
            Self::StartWithWindows if page == Page::Result(Outcome::Success) => {
                Some(w!("开机自启动"))
            }
            _ => None,
        }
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

    pub(crate) fn control_label(self, wizard: Wizard) -> Option<PCWSTR> {
        let label = self.label(wizard.page)?;
        Some(if self.selected(wizard) {
            match self {
                Self::CreateShortcut => w!("创建快捷方式（已选）"),
                Self::StartWithWindows => w!("开机自启动（已选）"),
                _ => label,
            }
        } else {
            label
        })
    }
}

pub(crate) struct PageText {
    pub(crate) title: PCWSTR,
    pub(crate) detail: Option<PCWSTR>,
    primary: Option<PCWSTR>,
    secondary: Option<PCWSTR>,
}

impl Page {
    pub(crate) fn text(self) -> PageText {
        let (title, detail, primary, secondary) = match self {
            Self::Welcome => (
                w!("欢迎使用安装向导"),
                Some(w!("此版本安装内置示例文件。")),
                Some(w!("下一步")),
                None,
            ),
            Self::Options => (w!("安装选项"), None, Some(w!("开始安装")), Some(w!("返回"))),
            Self::Installing(installation) if installation.cancelling => (
                w!("正在取消安装"),
                Some(w!("正在清理本次产生的文件…")),
                None,
                None,
            ),
            Self::Installing(_) => (w!("正在安装"), Some(w!("正在写入示例文件…")), None, None),
            Self::Result(Outcome::Success) => (
                w!("安装完成"),
                Some(w!("示例包已写入所选安装目录。")),
                Some(w!("完成")),
                None,
            ),
            Self::Result(Outcome::Failure) => (
                w!("安装失败"),
                Some(w!("可以返回选项后重试。")),
                Some(w!("返回选项")),
                Some(w!("关闭")),
            ),
            Self::Result(Outcome::Cancelled) => (
                w!("安装已取消"),
                Some(w!("本次产生的文件已清理。")),
                Some(w!("返回选项")),
                Some(w!("关闭")),
            ),
        };
        PageText {
            title,
            detail,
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

impl Layout {
    pub(crate) fn px(self, value: i32) -> i32 {
        scale(value, self.dpi)
    }

    pub(crate) fn centered(self, width: i32, top: i32, height: i32) -> RECT {
        let left = (self.client.right - self.px(width)) / 2;
        let top = self.px(top);
        RECT {
            left,
            top,
            right: left + self.px(width),
            bottom: top + self.px(height),
        }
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
        let mut label = self.centered(120, 0, 22);
        label.bottom = self.progress_track().top - self.px(8);
        label.top = label.bottom - self.px(22);
        label
    }

    pub(crate) fn directory_row(self) -> RECT {
        self.centered(492, 206, 36)
    }

    pub(crate) fn directory_frame(self) -> RECT {
        let row = self.directory_row();
        RECT {
            right: row.right - self.px(102),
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
        let offset = match button {
            Button::Minimize => 76,
            Button::CaptionClose => 42,
            Button::Primary if self.wizard.page.text().secondary.is_some() => {
                return self.paired(136, 338, 40, true);
            }
            Button::Primary => return self.centered(156, 338, 40),
            Button::Secondary => return self.paired(136, 338, 40, false),
            Button::CreateShortcut | Button::StartWithWindows => {
                let row = self.centered(242, 276, 28);
                return if button == Button::CreateShortcut {
                    RECT {
                        right: row.left + self.px(120),
                        ..row
                    }
                } else {
                    RECT {
                        left: row.right - self.px(106),
                        ..row
                    }
                };
            }
            Button::Browse => {
                let row = self.directory_row();
                return RECT {
                    left: row.right - self.px(92),
                    ..row
                };
            }
        };
        let left = self.client.right - self.px(offset);
        let top = self.px(7);
        RECT {
            left,
            top,
            right: left + self.px(30),
            bottom: top + self.px(30),
        }
    }

    fn paired(self, width: i32, top: i32, height: i32, right: bool) -> RECT {
        let mut area = self.centered(width, top, height);
        let offset = self.px(width / 2 + 6) * if right { 1 } else { -1 };
        area.left += offset;
        area.right += offset;
        area
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installation_controls_fit_at_common_windows_scales() {
        for dpi in [96, 120, 144, 192] {
            let mut wizard = Wizard::default();
            wizard.primary();
            let mut layout = Layout {
                client: RECT {
                    right: scale(WIDTH, dpi),
                    bottom: scale(HEIGHT, dpi),
                    ..RECT::default()
                },
                dpi,
                wizard,
                directory_focused: false,
            };

            let directory = layout.directory_frame();
            let edit = layout.directory_edit();
            let browse = layout.button(Button::Browse);
            assert!(directory.left < edit.left && edit.right < directory.right);
            assert!(directory.top < edit.top && edit.bottom < directory.bottom);
            assert!(directory.right < browse.left && browse.right < layout.client.right);
            assert!(layout.button(Button::Secondary).right < layout.button(Button::Primary).left);

            let progress = layout.progress_track();
            assert_eq!(layout.client.bottom - progress.bottom, layout.px(14));
            assert_eq!(progress.left, layout.px(16));
            assert!(layout.progress_label().bottom < progress.top);

            layout.wizard.page = Page::Result(Outcome::Success);
            let finish = layout.button(Button::Primary);
            let desktop = layout.button(Button::CreateShortcut);
            let startup = layout.button(Button::StartWithWindows);
            assert!(desktop.left > 0 && desktop.right < startup.left);
            assert!(startup.right < layout.client.right && startup.bottom < finish.top);
            assert!(finish.bottom < layout.client.bottom);
        }
    }
}

use std::ptr::{NonNull, null_mut};

use windows::Win32::Foundation::{E_FAIL, RECT};
use windows::Win32::Graphics::Gdi::{DrawFocusRect, HDC};
use windows::Win32::Graphics::GdiPlus as gdi;
use windows::Win32::System::Com::IStream;
use windows::Win32::UI::Controls::{
    BPBF_COMPATIBLEBITMAP, BeginBufferedPaint, BufferedPaintInit, BufferedPaintUnInit,
    DRAWITEMSTRUCT, EndBufferedPaint, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{Error, HSTRING, PCWSTR, Result, w};

use crate::WELCOME_IMAGE;
use crate::i18n::{format_text, tr, wide};
use crate::layout::{Button, Layout};
use crate::theme::Palette;
use crate::wizard::{Outcome, Page};

const ACCENT_TEXT: u32 = 0xffffffff;

pub(crate) struct Painter {
    // GDI+ requires the stream and session to outlive the decoded image.
    image: Resource<gdi::GpImage>,
    family: Resource<gdi::GpFontFamily>,
    format: Resource<gdi::GpStringFormat>,
    left_format: Resource<gdi::GpStringFormat>,
    right_format: Resource<gdi::GpStringFormat>,
    _stream: IStream,
    _session: PaintSession,
}

impl Painter {
    pub(crate) fn new() -> Result<Self> {
        let session = PaintSession::new()?;
        // SAFETY: The embedded bytes are valid for the call and are held by the stream.
        let stream = unsafe { SHCreateMemStream(Some(&WELCOME_IMAGE)) }
            .ok_or_else(|| Error::new(E_FAIL, tr("paint.load_art")))?;

        // SAFETY: Each constructor writes an owned object and the matching disposer is used.
        unsafe {
            let image = Resource::new(gdi::GdipDisposeImage, |out| {
                gdi::GdipLoadImageFromStream(&stream, out)
            })?;
            let family = Resource::new(gdi::GdipDeleteFontFamily, |out| {
                gdi::GdipCreateFontFamilyFromName(w!("Microsoft YaHei UI"), null_mut(), out)
            })
            .or_else(|_| {
                Resource::new(gdi::GdipDeleteFontFamily, |out| {
                    gdi::GdipGetGenericFontFamilySansSerif(out)
                })
            })?;
            Ok(Self {
                image,
                family,
                format: text_format(gdi::StringAlignmentCenter)?,
                left_format: text_format(gdi::StringAlignmentNear)?,
                right_format: text_format(gdi::StringAlignmentFar)?,
                _stream: stream,
                _session: session,
            })
        }
    }

    pub(crate) fn page(
        &self,
        dc: HDC,
        layout: Layout,
        detail_override: Option<&HSTRING>,
        location: Option<&HSTRING>,
        palette: &Palette,
    ) -> Result<()> {
        let page = layout.wizard.page;
        let copy = layout.wizard.text();
        let failed = page == Page::Result(Outcome::Failure);
        let content = layout.content();
        let format = if content.centered {
            &self.format
        } else {
            &self.left_format
        };
        with_canvas(dc, layout.client, |canvas| {
            canvas.window_surface(layout.client, 0, layout, palette)?;
            let image = content.image;
            // SAFETY: The canvas and embedded image both have live GDI+ handles.
            unsafe {
                check(gdi::GdipDrawImageRectI(
                    canvas.0.ptr(),
                    self.image.ptr(),
                    image.left,
                    image.top,
                    image.right - image.left,
                    image.bottom - image.top,
                ))?;
            }
            self.draw_text(
                canvas,
                copy.title,
                content.title,
                (
                    layout.px(if content.centered { 29 } else { 26 }),
                    gdi::FontStyleBold,
                ),
                if failed {
                    palette.error_text
                } else {
                    palette.text
                },
                format,
            )?;
            if let Some(detail) = detail_override
                .map(|text| PCWSTR(text.as_ptr()))
                .or(copy.detail)
            {
                self.draw_text(
                    canvas,
                    detail,
                    content.detail,
                    (layout.px(14), gdi::FontStyleRegular),
                    palette.detail_text,
                    format,
                )?;
            }
            if let (Some(location), Some(area)) = (location, content.location) {
                self.draw_text(
                    canvas,
                    PCWSTR(location.as_ptr()),
                    area,
                    (layout.px(13), gdi::FontStyleRegular),
                    palette.detail_text,
                    &self.left_format,
                )?;
            }
            if layout.wizard.shows_directory() {
                self.directory_field(canvas, layout, palette)?;
            }
            match page {
                Page::Progress(progress) => {
                    self.progress(canvas, layout, progress.percent, palette)
                }
                _ => Ok(()),
            }
        })
    }

    fn directory_field(&self, canvas: &Canvas, layout: Layout, palette: &Palette) -> Result<()> {
        let frame = layout.directory_frame();
        let outline = if layout.directory_focused {
            palette.field_focus
        } else {
            palette.field_border
        };
        let inset = layout.px(1);

        canvas.rounded_rect(frame, layout.px(8), outline)?;
        canvas.rounded_rect(
            RECT {
                left: frame.left + inset,
                top: frame.top + inset,
                right: frame.right - inset,
                bottom: frame.bottom - inset,
            },
            layout.px(7),
            palette.field,
        )?;
        self.draw_text(
            canvas,
            wide("directory.label"),
            layout.directory_label(),
            (layout.px(14), gdi::FontStyleBold),
            palette.text,
            &self.left_format,
        )?;
        Ok(())
    }

    fn progress(
        &self,
        canvas: &Canvas,
        layout: Layout,
        percent: u8,
        palette: &Palette,
    ) -> Result<()> {
        let track = layout.progress_track();
        let radius = (track.bottom - track.top) / 2;
        canvas.rounded_rect(track, radius, palette.progress_track)?;
        if percent != 0 {
            let width = (track.right - track.left) * i32::from(percent) / 100;
            let fill = RECT {
                right: track.left + width,
                ..track
            };
            canvas.rounded_rect(fill, radius.min(width / 2), palette.progress_fill)?;
        }
        let percent_text = HSTRING::from(format!("{percent}%"));
        self.draw_text(
            canvas,
            PCWSTR(percent_text.as_ptr()),
            layout.progress_label(),
            (layout.px(14), gdi::FontStyleBold),
            palette.progress_fill,
            &self.right_format,
        )
    }

    pub(crate) fn button(
        &self,
        item: &DRAWITEMSTRUCT,
        layout: Layout,
        button: Button,
        hovered: bool,
        palette: &Palette,
    ) -> Result<()> {
        let Some(label) = button.label(layout.wizard) else {
            return Ok(());
        };
        let area = item.rcItem;
        let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
        with_canvas(item.hDC, area, |canvas| {
            canvas.window_surface(area, layout.button(button).top, layout, palette)?;
            match button {
                Button::Primary | Button::Secondary | Button::Browse => {
                    let (fill, text) = if Button::preferred(layout.wizard) == Some(button) {
                        let accent = match (pressed, hovered) {
                            (true, _) => palette.accent_pressed,
                            (false, true) => palette.accent_hover,
                            _ => palette.accent,
                        };
                        (accent, ACCENT_TEXT)
                    } else if pressed || hovered {
                        (palette.secondary_active, palette.control_text)
                    } else {
                        (palette.secondary, palette.control_text)
                    };
                    canvas.rounded_rect(area, layout.px(9), fill)?;
                    self.text(canvas, label, area, layout.px(14), gdi::FontStyleBold, text)
                }
                Button::CreateShortcut | Button::StartWithWindows => self.checkbox(
                    canvas,
                    layout,
                    area,
                    label,
                    button.selected(layout.wizard),
                    palette,
                ),
                Button::Minimize | Button::CaptionClose => {
                    let active = hovered || pressed;
                    if active {
                        let color = match button {
                            Button::Minimize => palette.minimize_active,
                            _ => palette.close_active,
                        };
                        canvas.rounded_rect(area, layout.px(7), color)?;
                    }
                    let x = (area.left + area.right) / 2;
                    let y = (area.top + area.bottom) / 2;
                    let radius = layout.px(5);
                    if button == Button::Minimize {
                        canvas.lines(&[(x - radius, y, x + radius, y)], palette.caption_icon)
                    } else {
                        let color = if active {
                            palette.close_active_icon
                        } else {
                            palette.caption_icon
                        };
                        canvas.lines(
                            &[
                                (x - radius, y - radius, x + radius, y + radius),
                                (x + radius, y - radius, x - radius, y + radius),
                            ],
                            color,
                        )
                    }
                }
            }
        })?;

        if item.itemState.0 & ODS_FOCUS.0 != 0 && item.itemState.0 & ODS_NOFOCUSRECT.0 == 0 {
            let margin = layout.px(4);
            let rect = RECT {
                left: area.left
                    + if button.completion_option().is_some() {
                        layout.px(22)
                    } else {
                        margin
                    },
                top: area.top + margin,
                right: area.right - margin,
                bottom: area.bottom - margin,
            };
            // SAFETY: The owner-draw message supplies a valid device context until it returns.
            unsafe { DrawFocusRect(item.hDC, &rect) }.ok()?;
        }
        Ok(())
    }

    fn checkbox(
        &self,
        canvas: &Canvas,
        layout: Layout,
        area: RECT,
        label: PCWSTR,
        selected: bool,
        palette: &Palette,
    ) -> Result<()> {
        let x = area.left + layout.px(11);
        let y = (area.top + area.bottom) / 2;
        let bounds = |radius| {
            let radius = layout.px(radius);
            RECT {
                left: x - radius,
                top: y - radius,
                right: x + radius,
                bottom: y + radius,
            }
        };
        let border = if selected {
            palette.accent
        } else {
            palette.checkbox_border
        };
        canvas.rounded_rect(bounds(8), layout.px(3), border)?;
        if selected {
            let offset = layout.px(4);
            let bend = (x - layout.px(1), y + layout.px(3));
            canvas.lines(
                &[
                    (x - offset, y, bend.0, bend.1),
                    (bend.0, bend.1, x + offset, y - layout.px(3)),
                ],
                ACCENT_TEXT,
            )?;
        } else {
            canvas.rounded_rect(bounds(7), layout.px(2), palette.field)?;
        }

        self.draw_text(
            canvas,
            label,
            RECT {
                left: area.left + layout.px(24),
                ..area
            },
            (layout.px(14), gdi::FontStyleRegular),
            palette.control_text,
            &self.left_format,
        )
    }

    fn text(
        &self,
        canvas: &Canvas,
        text: PCWSTR,
        area: RECT,
        size: i32,
        style: gdi::FontStyle,
        color: u32,
    ) -> Result<()> {
        self.draw_text(canvas, text, area, (size, style), color, &self.format)
    }

    fn draw_text(
        &self,
        canvas: &Canvas,
        text: PCWSTR,
        area: RECT,
        (size, style): (i32, gdi::FontStyle),
        color: u32,
        format: &Resource<gdi::GpStringFormat>,
    ) -> Result<()> {
        let bounds = gdi::RectF {
            X: area.left as f32,
            Y: area.top as f32,
            Width: (area.right - area.left) as f32,
            Height: (area.bottom - area.top) as f32,
        };
        let brush = solid_brush(color)?;
        // SAFETY: The font family, brush, string format, and canvas are live during the draw.
        unsafe {
            let font = Resource::new(gdi::GdipDeleteFont, |out| {
                gdi::GdipCreateFont(self.family.ptr(), size as f32, style.0, gdi::UnitPixel, out)
            })?;
            check(gdi::GdipDrawString(
                canvas.0.ptr(),
                text,
                -1,
                font.ptr(),
                &bounds,
                format.ptr(),
                brush.ptr(),
            ))
        }
    }
}

fn text_format(alignment: gdi::StringAlignment) -> Result<Resource<gdi::GpStringFormat>> {
    // SAFETY: The allocated format uses the matching GDI+ disposer.
    unsafe {
        let format = Resource::new(gdi::GdipDeleteStringFormat, |out| {
            gdi::GdipCreateStringFormat(0, 0, out)
        })?;
        check(gdi::GdipSetStringFormatAlign(format.ptr(), alignment))?;
        check(gdi::GdipSetStringFormatLineAlign(
            format.ptr(),
            gdi::StringAlignmentCenter,
        ))?;
        check(gdi::GdipSetStringFormatTrimming(
            format.ptr(),
            gdi::StringTrimmingEllipsisCharacter,
        ))?;
        Ok(format)
    }
}

struct PaintSession {
    token: usize,
    buffered: bool,
}

impl PaintSession {
    fn new() -> Result<Self> {
        let mut token = 0;
        let input = gdi::GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        // SAFETY: Called and shut down on the application's UI thread.
        unsafe {
            check(gdi::GdiplusStartup(&mut token, &input, null_mut()))?;
            Ok(Self {
                token,
                buffered: BufferedPaintInit().is_ok(),
            })
        }
    }
}

impl Drop for PaintSession {
    fn drop(&mut self) {
        // SAFETY: The token is from startup and the painter has dropped all GDI+ objects.
        unsafe {
            if self.buffered {
                let _ = BufferedPaintUnInit();
            }
            gdi::GdiplusShutdown(self.token);
        }
    }
}

struct Canvas(Resource<gdi::GpGraphics>);

fn with_canvas(dc: HDC, area: RECT, draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
    let mut buffer_dc = HDC::default();
    // SAFETY: The supplied DC and paint area are valid for the current paint callback.
    unsafe {
        let buffer = BeginBufferedPaint(dc, &area, BPBF_COMPATIBLEBITMAP, None, &mut buffer_dc);
        let surface = if buffer == 0 { dc } else { buffer_dc };
        let result = Resource::new(gdi::GdipDeleteGraphics, |out| {
            gdi::GdipCreateFromHDC(surface, out)
        })
        .and_then(|graphics| {
            let canvas = Canvas(graphics);
            check(gdi::GdipSetSmoothingMode(
                canvas.0.ptr(),
                gdi::SmoothingModeAntiAlias,
            ))?;
            check(gdi::GdipSetInterpolationMode(
                canvas.0.ptr(),
                gdi::InterpolationModeHighQualityBicubic,
            ))?;
            check(gdi::GdipSetTextRenderingHint(
                canvas.0.ptr(),
                gdi::TextRenderingHintClearTypeGridFit,
            ))?;
            draw(&canvas)
        });
        if buffer != 0 {
            EndBufferedPaint(buffer, result.is_ok())?;
        }
        result
    }
}

impl Canvas {
    fn window_surface(
        &self,
        area: RECT,
        window_y: i32,
        layout: Layout,
        palette: &Palette,
    ) -> Result<()> {
        let split = area.top + layout.footer_top() - window_y;
        let upper = RECT {
            bottom: area.bottom.min(split),
            ..area
        };
        if upper.top < upper.bottom {
            self.background(upper, window_y, layout.client.bottom, palette.background)?;
        }
        let lower = RECT {
            top: area.top.max(split),
            ..area
        };
        if lower.top < lower.bottom {
            self.solid_rect(lower, palette.panel)?;
        }
        if (area.top..area.bottom).contains(&split) {
            self.solid_rect(
                RECT {
                    top: split,
                    bottom: split + 1,
                    ..area
                },
                palette.panel_border,
            )?;
        }
        Ok(())
    }

    fn solid_rect(&self, area: RECT, color: u32) -> Result<()> {
        let brush = solid_brush(color)?;
        // SAFETY: The canvas and brush are both live during the fill.
        unsafe {
            check(gdi::GdipSetSmoothingMode(
                self.0.ptr(),
                gdi::SmoothingModeNone,
            ))?;
            check(gdi::GdipFillRectangleI(
                self.0.ptr(),
                brush.ptr(),
                area.left,
                area.top,
                area.right - area.left,
                area.bottom - area.top,
            ))?;
            check(gdi::GdipSetSmoothingMode(
                self.0.ptr(),
                gdi::SmoothingModeAntiAlias,
            ))
        }
    }

    fn background(
        &self,
        area: RECT,
        window_y: i32,
        window_height: i32,
        colors: [u32; 2],
    ) -> Result<()> {
        let width = area.right - area.left;
        let bounds = gdi::Rect {
            X: area.left,
            Y: area.top - window_y,
            Width: width,
            Height: window_height,
        };
        // SAFETY: A line gradient is a brush and uses GdipDeleteBrush for disposal.
        unsafe {
            check(gdi::GdipSetSmoothingMode(
                self.0.ptr(),
                gdi::SmoothingModeNone,
            ))?;
            let brush = Resource::new(gdi::GdipDeleteBrush, |out| {
                gdi::GdipCreateLineBrushFromRectI(
                    &bounds,
                    colors[0],
                    colors[1],
                    gdi::LinearGradientModeVertical,
                    gdi::WrapModeTile,
                    out.cast(),
                )
            })?;
            check(gdi::GdipFillRectangleI(
                self.0.ptr(),
                brush.ptr(),
                area.left,
                area.top,
                width,
                area.bottom - area.top,
            ))?;
            check(gdi::GdipSetSmoothingMode(
                self.0.ptr(),
                gdi::SmoothingModeAntiAlias,
            ))
        }
    }

    fn rounded_rect(&self, area: RECT, radius: i32, color: u32) -> Result<()> {
        let brush = solid_brush(color)?;
        let diameter = radius * 2;
        let right = area.right - diameter;
        let bottom = area.bottom - diameter;
        let corners = [
            (area.left, area.top, 180.0),
            (right, area.top, 270.0),
            (right, bottom, 0.0),
            (area.left, bottom, 90.0),
        ];
        // SAFETY: The path and brush are owned for the duration of the draw.
        unsafe {
            let path = Resource::new(gdi::GdipDeletePath, |out| {
                gdi::GdipCreatePath(gdi::FillModeAlternate, out)
            })?;
            for (x, y, angle) in corners {
                check(gdi::GdipAddPathArcI(
                    path.ptr(),
                    x,
                    y,
                    diameter,
                    diameter,
                    angle,
                    90.0,
                ))?;
            }
            check(gdi::GdipClosePathFigure(path.ptr()))?;
            check(gdi::GdipFillPath(self.0.ptr(), brush.ptr(), path.ptr()))
        }
    }

    fn lines(&self, segments: &[(i32, i32, i32, i32)], color: u32) -> Result<()> {
        // SAFETY: The pen is created and disposed within the live graphics context.
        unsafe {
            let pen = Resource::new(gdi::GdipDeletePen, |out| {
                gdi::GdipCreatePen1(color, 1.5, gdi::UnitPixel, out)
            })?;
            for &(x1, y1, x2, y2) in segments {
                check(gdi::GdipDrawLineI(self.0.ptr(), pen.ptr(), x1, y1, x2, y2))?;
            }
        }
        Ok(())
    }
}

fn solid_brush(color: u32) -> Result<Resource<gdi::GpBrush>> {
    // SAFETY: A solid fill is a brush and uses GdipDeleteBrush for disposal.
    unsafe {
        Resource::new(gdi::GdipDeleteBrush, |out| {
            gdi::GdipCreateSolidFill(color, out.cast())
        })
    }
}

struct Resource<T> {
    raw: NonNull<T>,
    dispose: unsafe fn(*mut T) -> gdi::Status,
}

impl<T> Resource<T> {
    // The constructor must produce an owned handle accepted by `dispose`.
    unsafe fn new(
        dispose: unsafe fn(*mut T) -> gdi::Status,
        create: impl FnOnce(*mut *mut T) -> gdi::Status,
    ) -> Result<Self> {
        let mut ptr = null_mut();
        check(create(&mut ptr))?;
        let raw = NonNull::new(ptr).ok_or_else(|| Error::new(E_FAIL, tr("paint.create_object")))?;
        Ok(Self { raw, dispose })
    }

    fn ptr(&self) -> *mut T {
        self.raw.as_ptr()
    }
}

impl<T> Drop for Resource<T> {
    fn drop(&mut self) {
        // SAFETY: `new` pairs each owned handle with its disposer.
        unsafe { (self.dispose)(self.ptr()) };
    }
}

fn check(status: gdi::Status) -> Result<()> {
    if status == gdi::Ok {
        Ok(())
    } else {
        Err(Error::new(
            E_FAIL,
            format_text("paint.status", &[("code", &status.0)]),
        ))
    }
}

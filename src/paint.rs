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
use crate::wizard::{Outcome, Page};

pub(crate) struct Painter {
    // GDI+ requires the stream and session to outlive the decoded image.
    image: Resource<gdi::GpImage>,
    family: Resource<gdi::GpFontFamily>,
    format: Resource<gdi::GpStringFormat>,
    left_format: Resource<gdi::GpStringFormat>,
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
                _stream: stream,
                _session: session,
            })
        }
    }

    pub(crate) fn page(
        &self,
        dc: HDC,
        layout: Layout,
        install_error: Option<&HSTRING>,
    ) -> Result<()> {
        let page = layout.wizard.page;
        let copy = page.text();
        let failed = page == Page::Result(Outcome::Failure);
        let (image_size, image_top, title_top, detail_top) = match page {
            Page::Welcome => (176, 69, 245, 293),
            Page::Options => (72, 53, 126, 0),
            Page::Installing(_) => (128, 81, 212, 257),
            Page::Result(Outcome::Success) => (126, 54, 184, 229),
            Page::Result(Outcome::Failure) => (150, 64, 226, 267),
            Page::Result(_) => (150, 64, 226, 275),
        };
        with_canvas(dc, layout.client, |canvas| {
            canvas.background(layout.client, 0, layout.client.bottom)?;
            let image = layout.centered(image_size, image_top, image_size);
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
            self.text(
                canvas,
                copy.title,
                layout.centered(500, title_top, 40),
                layout.px(29),
                gdi::FontStyleBold,
                if failed { 0xffa43950 } else { 0xff192337 },
            )?;
            let detail = if failed {
                install_error
                    .map(|text| PCWSTR(text.as_ptr()))
                    .or(copy.detail)
            } else {
                copy.detail
            };
            if let Some(detail) = detail {
                self.text(
                    canvas,
                    detail,
                    layout.centered(500, detail_top, if failed { 58 } else { 22 }),
                    layout.px(14),
                    gdi::FontStyleRegular,
                    0xff626d83,
                )?;
            }
            match page {
                Page::Options => self.directory_field(canvas, layout),
                Page::Installing(installation) => {
                    self.progress(canvas, layout, installation.percent)
                }
                _ => Ok(()),
            }
        })
    }

    fn directory_field(&self, canvas: &Canvas, layout: Layout) -> Result<()> {
        let row = layout.directory_row();
        let frame = layout.directory_frame();
        let outline = if layout.directory_focused {
            0xff7187e4
        } else {
            0xffd5def0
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
            0xffffffff,
        )?;
        self.draw_text(
            canvas,
            wide("directory.label"),
            RECT {
                top: layout.px(179),
                bottom: layout.px(201),
                ..row
            },
            (layout.px(14), gdi::FontStyleBold),
            0xff192337,
            &self.left_format,
        )?;
        Ok(())
    }

    fn progress(&self, canvas: &Canvas, layout: Layout, percent: u8) -> Result<()> {
        let track = layout.progress_track();
        let radius = (track.bottom - track.top) / 2;
        canvas.rounded_rect(track, radius, 0xffe3e9f5)?;
        if percent != 0 {
            let width = (track.right - track.left) * i32::from(percent) / 100;
            let fill = RECT {
                right: track.left + width,
                ..track
            };
            canvas.rounded_rect(fill, radius.min(width / 2), 0xff465bd7)?;
        }
        let percent_text = HSTRING::from(format!("{percent}%"));
        self.text(
            canvas,
            PCWSTR(percent_text.as_ptr()),
            layout.progress_label(),
            layout.px(14),
            gdi::FontStyleBold,
            0xff465bd7,
        )
    }

    pub(crate) fn button(
        &self,
        item: &DRAWITEMSTRUCT,
        layout: Layout,
        button: Button,
        hovered: bool,
    ) -> Result<()> {
        let Some(label) = button.label(layout.wizard.page) else {
            return Ok(());
        };
        let area = item.rcItem;
        let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
        with_canvas(item.hDC, area, |canvas| {
            canvas.background(area, layout.button(button).top, layout.client.bottom)?;
            match button {
                Button::Primary => {
                    let color = match (pressed, hovered) {
                        (true, _) => 0xff3044ad,
                        (false, true) => 0xff3b50c7,
                        _ => 0xff465bd7,
                    };
                    canvas.rounded_rect(area, layout.px(9), color)?;
                    self.text(
                        canvas,
                        label,
                        area,
                        layout.px(14),
                        gdi::FontStyleBold,
                        0xffffffff,
                    )
                }
                Button::Secondary | Button::Browse => {
                    let color = if pressed || hovered {
                        0xffe2e8f6
                    } else {
                        0xffedf1fa
                    };
                    canvas.rounded_rect(area, layout.px(9), color)?;
                    self.text(
                        canvas,
                        label,
                        area,
                        layout.px(14),
                        gdi::FontStyleBold,
                        0xff455372,
                    )
                }
                Button::CreateShortcut | Button::StartWithWindows => {
                    self.checkbox(canvas, layout, area, label, button.selected(layout.wizard))
                }
                Button::Minimize | Button::CaptionClose => {
                    let active = hovered || pressed;
                    if active {
                        let color = match button {
                            Button::Minimize => 0xffe4eaf6,
                            _ => 0xfffce7ec,
                        };
                        canvas.rounded_rect(area, layout.px(7), color)?;
                    }
                    let x = (area.left + area.right) / 2;
                    let y = (area.top + area.bottom) / 2;
                    let radius = layout.px(5);
                    if button == Button::Minimize {
                        canvas.lines(&[(x - radius, y, x + radius, y)], 0xff4a566e)
                    } else {
                        let color = if active { 0xffae2e49 } else { 0xff4a566e };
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
        let border = if selected { 0xff465bd7 } else { 0xff76839c };
        canvas.rounded_rect(bounds(8), layout.px(3), border)?;
        if selected {
            let offset = layout.px(4);
            let bend = (x - layout.px(1), y + layout.px(3));
            canvas.lines(
                &[
                    (x - offset, y, bend.0, bend.1),
                    (bend.0, bend.1, x + offset, y - layout.px(3)),
                ],
                0xffffffff,
            )?;
        } else {
            canvas.rounded_rect(bounds(7), layout.px(2), 0xffffffff)?;
        }

        self.draw_text(
            canvas,
            label,
            RECT {
                left: area.left + layout.px(24),
                ..area
            },
            (layout.px(14), gdi::FontStyleRegular),
            0xff455372,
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
    fn background(&self, area: RECT, window_y: i32, window_height: i32) -> Result<()> {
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
                    0xffedf2ff,
                    0xffffffff,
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

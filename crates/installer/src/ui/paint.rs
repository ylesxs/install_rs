use std::cell::RefCell;
use std::collections::VecDeque;
use std::ptr::{NonNull, null, null_mut};
use std::time::Duration;

use install_rs_bundle::Bundle;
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
use crate::config::{SetupConfig, SlideshowConfig};
use crate::i18n::{format_text, resource_tags, tr, wide};
use crate::ui::layout::{Button, Layout};
use crate::ui::slideshow::{SlideFrame, cover_crop, frame_at};
use crate::ui::theme::Palette;
use crate::ui::transition::{Frame, Transition};
use crate::ui::wizard::{Outcome, Page};

const LOADING_IMAGE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/loading.png"
));

type ImageBytes = Vec<u8>;

#[derive(Default)]
pub(crate) struct ArtworkBytes {
    welcome: Option<ImageBytes>,
    slide_lists: Vec<Vec<ImageBytes>>,
}

impl ArtworkBytes {
    pub(crate) fn read(
        bundle: Option<&Bundle>,
        welcome: Option<&str>,
        slides: &SlideshowConfig,
    ) -> Self {
        Self {
            welcome: welcome.and_then(|name| read_picture(bundle, name)),
            slide_lists: slides
                .image_lists(resource_tags())
                .map(|list| {
                    list.iter()
                        .filter_map(|name| read_picture(bundle, name))
                        .collect()
                })
                .collect(),
        }
    }
}

fn read_picture(bundle: Option<&Bundle>, name: &str) -> Option<Vec<u8>> {
    bundle?.read_resource(name).ok().flatten()
}

#[derive(Default)]
struct Artwork {
    image: Option<Picture>,
    slides: Vec<Picture>,
    cache: VecDeque<CachedSlide>,
}

struct CachedSlide {
    index: usize,
    bounds: RECT,
    background: [u32; 2],
    frame: Frame,
}

impl Artwork {
    fn slide(
        &mut self,
        dc: HDC,
        layout: Layout,
        background: [u32; 2],
        index: usize,
    ) -> Result<&Frame> {
        let bounds = layout.client;
        // Keep only the outgoing and incoming slides. Rescale when the window
        // changes size, and recompose transparent pixels after a theme change.
        if let Some(pos) = self.cache.iter().position(|slide| {
            slide.index == index && slide.bounds == bounds && slide.background == background
        }) {
            self.cache.swap(0, pos);
        } else {
            self.cache.truncate(1);
            let frame = Frame::compatible(dc, bounds)?;
            on_canvas(frame.dc(), |canvas| {
                canvas.background(bounds, 0, bounds.bottom, background)?;
                self.slides[index].cover(canvas, bounds)?;
                let height = layout.px(84);
                let bottom = RECT {
                    top: bounds.bottom - height,
                    ..bounds
                };
                canvas.background(bottom, 0, height, [0, 0xc0000000])
            })?;
            self.cache.push_front(CachedSlide {
                index,
                bounds,
                background,
                frame,
            });
        }
        Ok(&self.cache[0].frame)
    }

    fn draw_slides(
        &mut self,
        dc: HDC,
        layout: Layout,
        background: [u32; 2],
        frame: SlideFrame,
        source: RECT,
    ) -> Result<()> {
        match frame {
            SlideFrame::Still(index) => self
                .slide(dc, layout, background, index)?
                .draw(dc, source, 255),
            SlideFrame::Fade { from, to, blend } => {
                // Both frames are opaque, including any transparent parts of a PNG.
                self.slide(dc, layout, background, from)?
                    .draw(dc, source, 255)?;
                self.slide(dc, layout, background, to)?.draw(
                    dc,
                    source,
                    (blend * 255.0).round() as u8,
                )
            }
        }
    }
}

pub(super) enum CaptionBackdrop<'a> {
    Theme,
    Slide(SlideFrame),
    Transition(&'a Transition),
}

pub(crate) struct Painter {
    default_image: Picture,
    artwork: RefCell<Artwork>,
    slide_interval: Duration,
    family: Resource<gdi::GpFontFamily>,
    format: Resource<gdi::GpStringFormat>,
    left_format: Resource<gdi::GpStringFormat>,
    right_format: Resource<gdi::GpStringFormat>,
    _session: PaintSession,
}

impl Painter {
    pub(crate) fn new(config: &SetupConfig, bundle: Option<&Bundle>, page: Page) -> Result<Self> {
        let session = PaintSession::new()?;
        let image = if page == Page::Loading {
            let custom = config
                .loading_image
                .as_deref()
                .and_then(|name| read_picture(bundle, name))
                .and_then(|bytes| Picture::load(&bytes).ok());
            Some(custom.map_or_else(|| Picture::load(LOADING_IMAGE), Ok)?)
        } else {
            None
        };
        let default_image = Picture::load(&WELCOME_IMAGE)?;

        // SAFETY: Each constructor writes an owned object and the matching disposer is used.
        unsafe {
            let family = Resource::new(gdi::GdipDeleteFontFamily, |out| {
                gdi::GdipCreateFontFamilyFromName(w!("Microsoft YaHei UI"), null_mut(), out)
            })
            .or_else(|_| {
                Resource::new(gdi::GdipDeleteFontFamily, |out| {
                    gdi::GdipGetGenericFontFamilySansSerif(out)
                })
            })?;
            Ok(Self {
                default_image,
                artwork: RefCell::new(Artwork {
                    image,
                    ..Artwork::default()
                }),
                slide_interval: config.slideshow.interval,
                family,
                format: text_format(gdi::StringAlignmentCenter)?,
                left_format: text_format(gdi::StringAlignmentNear)?,
                right_format: text_format(gdi::StringAlignmentFar)?,
                _session: session,
            })
        }
    }

    pub(crate) fn set_artwork(&self, bytes: ArtworkBytes) {
        let image = bytes.welcome.and_then(|bytes| Picture::load(&bytes).ok());
        // Keep one language per slideshow. An entire list may fail to decode.
        let slides = bytes
            .slide_lists
            .into_iter()
            .map(|list| {
                list.into_iter()
                    .filter_map(|bytes| Picture::load(&bytes).ok())
                    .collect::<Vec<_>>()
            })
            .find(|list| !list.is_empty())
            .unwrap_or_default();
        self.artwork.replace(Artwork {
            image,
            slides,
            cache: VecDeque::new(),
        });
    }

    pub(crate) fn has_animation(&self) -> bool {
        self.artwork.borrow().slides.len() > 1
    }

    pub(crate) fn slide_frame(&self, elapsed: Duration) -> Option<SlideFrame> {
        frame_at(
            self.artwork.borrow().slides.len(),
            self.slide_interval,
            elapsed,
        )
    }

    pub(super) fn backdrop(
        &self,
        dc: HDC,
        layout: Layout,
        frame: Option<SlideFrame>,
        palette: &Palette,
    ) -> Result<()> {
        self.with_backdrop(dc, layout, frame, palette, |_, _| Ok(()))
    }

    fn with_backdrop(
        &self,
        dc: HDC,
        layout: Layout,
        frame: Option<SlideFrame>,
        palette: &Palette,
        draw: impl FnOnce(&Canvas, bool) -> Result<()>,
    ) -> Result<()> {
        with_buffer(dc, layout.client, |surface| {
            let mut artwork = self.artwork.borrow_mut();
            let showing_slide =
                if let (Page::Progress(_), Some(frame)) = (layout.wizard.page, frame) {
                    artwork
                        .draw_slides(surface, layout, palette.background, frame, layout.client)
                        .is_ok()
                } else {
                    artwork.cache.clear();
                    false
                };
            on_canvas(surface, |canvas| {
                if !showing_slide {
                    canvas.background(
                        layout.client,
                        0,
                        layout.client.bottom,
                        palette.background,
                    )?;
                    let image = artwork.image.as_ref().unwrap_or(&self.default_image);
                    image.draw(canvas, layout.content().image)?;
                }
                draw(canvas, showing_slide)
            })
        })
    }

    pub(crate) fn page(
        &self,
        dc: HDC,
        layout: Layout,
        detail_override: Option<&HSTRING>,
        frame: Option<SlideFrame>,
        palette: &Palette,
    ) -> Result<()> {
        let page = layout.wizard.page;
        self.with_backdrop(dc, layout, frame, palette, |canvas, showing_slide| {
            if showing_slide && let Page::Progress(progress) = page {
                return self.progress(canvas, layout, progress.percent, palette, 0xffffffff);
            }
            let copy = layout.wizard.text();
            let failed = page == Page::Result(Outcome::Failure);
            let content = layout.content();
            let format = if content.centered {
                &self.format
            } else {
                &self.left_format
            };
            let (title_style, title_color) = if page == Page::Loading {
                ((layout.px(16), gdi::FontStyleRegular), palette.detail_text)
            } else {
                (
                    (
                        layout.px(if content.centered { 29 } else { 26 }),
                        gdi::FontStyleBold,
                    ),
                    if failed {
                        palette.error_text
                    } else {
                        palette.text
                    },
                )
            };
            self.draw_text(
                canvas,
                copy.title,
                content.title,
                title_style,
                title_color,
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
            if layout.wizard.shows_directory() {
                self.directory_field(canvas, layout, palette)?;
            }
            match page {
                Page::Progress(progress) => self.progress(
                    canvas,
                    layout,
                    progress.percent,
                    palette,
                    palette.progress_fill,
                ),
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
        label_color: u32,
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
            label_color,
            &self.right_format,
        )
    }

    pub(super) fn button(
        &self,
        item: &DRAWITEMSTRUCT,
        layout: Layout,
        button: Button,
        hovered: bool,
        palette: &Palette,
        backdrop: CaptionBackdrop<'_>,
    ) -> Result<()> {
        let Some(label) = button.label(layout.wizard) else {
            return Ok(());
        };
        let area = item.rcItem;
        let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
        let source = layout.button(button);
        let draw = |canvas: &Canvas, painted: bool| {
            if !painted {
                canvas.background(area, source.top, layout.client.bottom, palette.background)?;
            }
            match button {
                Button::Primary | Button::Secondary | Button::Browse => {
                    let (fill, text) = if Button::preferred(layout.wizard) == Some(button) {
                        let accent = match (pressed, hovered) {
                            (true, _) => palette.accent_pressed,
                            (false, true) => palette.accent_hover,
                            _ => palette.accent,
                        };
                        (accent, palette.accent_text)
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
                    let on_slide = painted && matches!(backdrop, CaptionBackdrop::Slide(_));
                    if active {
                        let color = match button {
                            Button::Minimize => palette.minimize_active,
                            _ => palette.close_active,
                        };
                        canvas.rounded_rect(area, layout.px(7), color)?;
                    }
                    let icon = if active && button == Button::CaptionClose {
                        palette.close_active_icon
                    } else if on_slide && !active {
                        0xffffffff
                    } else {
                        palette.caption_icon
                    };
                    let x = (area.left + area.right) / 2;
                    let y = (area.top + area.bottom) / 2;
                    let radius = layout.px(5);
                    if button == Button::Minimize {
                        canvas.lines(&[(x - radius, y, x + radius, y)], icon)
                    } else {
                        canvas.lines(
                            &[
                                (x - radius, y - radius, x + radius, y + radius),
                                (x + radius, y - radius, x - radius, y + radius),
                            ],
                            icon,
                        )
                    }
                }
            }
        };
        with_buffer(item.hDC, area, |surface| {
            // Caption HWNDs clip the parent. Sample the exact same animation frame
            // in their own coordinates before painting the glyphs and hover state.
            let painted = match backdrop {
                CaptionBackdrop::Theme => false,
                CaptionBackdrop::Slide(frame) => self
                    .artwork
                    .borrow_mut()
                    .draw_slides(surface, layout, palette.background, frame, source)
                    .is_ok(),
                CaptionBackdrop::Transition(fade) => fade.draw_region(surface, source).is_ok(),
            };
            on_canvas(surface, |canvas| draw(canvas, painted))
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
                palette.checkbox_tick,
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

fn with_buffer(dc: HDC, area: RECT, draw: impl FnOnce(HDC) -> Result<()>) -> Result<()> {
    let mut buffer_dc = HDC::default();
    // SAFETY: The supplied DC and paint area are valid for the current paint callback.
    unsafe {
        let buffer = BeginBufferedPaint(dc, &area, BPBF_COMPATIBLEBITMAP, None, &mut buffer_dc);
        let surface = if buffer == 0 { dc } else { buffer_dc };
        let result = draw(surface);
        if buffer != 0 {
            EndBufferedPaint(buffer, result.is_ok())?;
        }
        result
    }
}

fn on_canvas(surface: HDC, draw: impl FnOnce(&Canvas) -> Result<()>) -> Result<()> {
    // SAFETY: The surface remains live until the GDI+ context is dropped.
    unsafe {
        Resource::new(gdi::GdipDeleteGraphics, |out| {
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
        })
    }
}

impl Canvas {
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

struct Picture {
    image: Resource<gdi::GpImage>,
    width: i32,
    height: i32,
    // GDI+ can continue reading the stream after decoding the image headers.
    _stream: IStream,
}

impl Picture {
    fn load(bytes: &[u8]) -> Result<Self> {
        let invalid_image = || Error::new(E_FAIL, tr("paint.load_art"));
        if u32::try_from(bytes.len()).is_err() {
            return Err(invalid_image());
        }
        // SAFETY: The stream copies the provided bytes and stays live with the image.
        let stream = unsafe { SHCreateMemStream(Some(bytes)) }.ok_or_else(invalid_image)?;
        let mut width = 0;
        let mut height = 0;
        // SAFETY: The decoder has a live stream and the dimension outputs are writable.
        let image = unsafe {
            let image = Resource::new(gdi::GdipDisposeImage, |out| {
                gdi::GdipLoadImageFromStream(&stream, out)
            })?;
            check(gdi::GdipGetImageWidth(image.ptr(), &mut width))?;
            check(gdi::GdipGetImageHeight(image.ptr(), &mut height))?;
            image
        };
        let (Ok(width), Ok(height)) = (i32::try_from(width), i32::try_from(height)) else {
            return Err(invalid_image());
        };
        if width == 0 || height == 0 {
            return Err(invalid_image());
        }
        Ok(Self {
            image,
            width,
            height,
            _stream: stream,
        })
    }

    fn draw(&self, canvas: &Canvas, area: RECT) -> Result<()> {
        let area_width = area.right - area.left;
        let area_height = area.bottom - area.top;
        let scale = (f64::from(area_width) / f64::from(self.width))
            .min(f64::from(area_height) / f64::from(self.height));
        let width = (f64::from(self.width) * scale).round().max(1.0) as i32;
        let height = (f64::from(self.height) * scale).round().max(1.0) as i32;
        let left = area.left + (area_width - width) / 2;
        let top = area.top + (area_height - height) / 2;
        // SAFETY: The canvas and image are live during the draw.
        unsafe {
            check(gdi::GdipDrawImageRectRectI(
                canvas.0.ptr(),
                self.image.ptr(),
                left,
                top,
                width,
                height,
                0,
                0,
                self.width,
                self.height,
                gdi::UnitPixel,
                null(),
                0,
                null_mut(),
            ))
        }
    }

    fn cover(&self, canvas: &Canvas, area: RECT) -> Result<()> {
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let [x, y, w, h] = cover_crop((self.width, self.height), (width, height));
        // SAFETY: All handles are live for the draw. Mirror the edge pixels
        // so bicubic interpolation never samples a transparent border.
        unsafe {
            let attributes = Resource::new(gdi::GdipDisposeImageAttributes, |out| {
                gdi::GdipCreateImageAttributes(out)
            })?;
            check(gdi::GdipSetImageAttributesWrapMode(
                attributes.ptr(),
                gdi::WrapModeTileFlipXY,
                0,
                false,
            ))?;
            check(gdi::GdipDrawImageRectRect(
                canvas.0.ptr(),
                self.image.ptr(),
                area.left as f32,
                area.top as f32,
                width as f32,
                height as f32,
                x,
                y,
                w,
                h,
                gdi::UnitPixel,
                attributes.ptr(),
                0,
                null_mut(),
            ))
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::{Theme, color_ref};
    use crate::ui::wizard::{Flow, Wizard};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::GetPixel;

    #[test]
    fn slides_keep_the_body_clear_and_progress_visible_during_crossfades() {
        let config = SetupConfig::default();
        let painter = Painter::new(&config, None, Page::Ready).unwrap();
        painter.set_artwork(ArtworkBytes {
            welcome: None,
            slide_lists: vec![vec![LOADING_IMAGE.to_vec(), WELCOME_IMAGE.to_vec()]],
        });
        let client = RECT {
            right: 600,
            bottom: 420,
            ..RECT::default()
        };
        let mut wizard = Wizard::new(Flow::Install);
        wizard.primary();
        wizard.update_progress(1, 50);
        let detail = HSTRING::from("This text must stay hidden");
        for (upgrading, theme, slide) in [
            (false, Theme::Light, SlideFrame::Still(0)),
            (
                true,
                Theme::Dark,
                SlideFrame::Fade {
                    from: 0,
                    to: 1,
                    blend: 0.5,
                },
            ),
        ] {
            wizard.upgrading = upgrading;
            let layout = Layout {
                client,
                dpi: 96,
                wizard,
                directory_focused: false,
            };
            let palette = config.colors.palette(theme);
            let background = Frame::render(HWND::default(), client, |dc| {
                painter.backdrop(dc, layout, Some(slide), palette)
            })
            .unwrap();
            let page = Frame::render(HWND::default(), client, |dc| {
                painter.page(dc, layout, Some(&detail), Some(slide), palette)
            })
            .unwrap();
            for button in [Button::Minimize, Button::CaptionClose] {
                let source = layout.button(button);
                let area = RECT {
                    right: source.right - source.left,
                    bottom: source.bottom - source.top,
                    ..RECT::default()
                };
                let render_caption = |hovered| {
                    Frame::render(HWND::default(), area, |dc| {
                        let item = DRAWITEMSTRUCT {
                            hDC: dc,
                            rcItem: area,
                            ..Default::default()
                        };
                        painter.button(
                            &item,
                            layout,
                            button,
                            hovered,
                            palette,
                            CaptionBackdrop::Slide(slide),
                        )
                    })
                    .unwrap()
                };
                let caption = render_caption(false);
                let hovered = render_caption(true);
                let hover_color = if button == Button::Minimize {
                    palette.minimize_active
                } else {
                    palette.close_active
                };
                // SAFETY: Sample inside the button, above the glyph, and on the glyph.
                unsafe {
                    let (x, y) = (area.right / 2, area.bottom / 2);
                    assert_eq!(
                        GetPixel(caption.dc(), x, 4),
                        GetPixel(page.dc(), source.left + x, source.top + 4)
                    );
                    assert_eq!(GetPixel(hovered.dc(), x, 4), color_ref(hover_color));
                    assert_ne!(
                        GetPixel(caption.dc(), x, y),
                        GetPixel(caption.dc(), x, y - 4)
                    );
                }
            }
            // SAFETY: Only sample the two in-memory bitmaps within their client bounds.
            unsafe {
                for y in (0..layout.progress_label().top).step_by(7) {
                    for x in (0..client.right).step_by(7) {
                        assert_eq!(GetPixel(page.dc(), x, y), GetPixel(background.dc(), x, y));
                    }
                }
                let label = layout.progress_label();
                assert!((label.top..label.bottom).any(|y| {
                    (label.left..label.right)
                        .any(|x| GetPixel(page.dc(), x, y) != GetPixel(background.dc(), x, y))
                }));
                let track = layout.progress_track();
                let y = (track.top + track.bottom) / 2;
                assert_eq!(
                    GetPixel(page.dc(), 150, y),
                    color_ref(palette.progress_fill)
                );
                assert_eq!(
                    GetPixel(page.dc(), 450, y),
                    color_ref(palette.progress_track)
                );
            }
        }
    }

    #[test]
    fn slideshow_skips_broken_lists_without_mixing_valid_languages() {
        let painter = Painter::new(&SetupConfig::default(), None, Page::Loading).unwrap();
        let broken = b"invalid image".to_vec();
        let image = LOADING_IMAGE.to_vec();
        painter.set_artwork(ArtworkBytes {
            welcome: None,
            slide_lists: vec![
                vec![],
                vec![broken.clone()],
                vec![broken.clone(), image.clone()],
                vec![image.clone(), image.clone()],
            ],
        });
        assert_eq!(
            painter.slide_frame(Duration::ZERO),
            Some(SlideFrame::Still(0))
        );
        assert!(!painter.has_animation());

        painter.set_artwork(ArtworkBytes {
            welcome: None,
            slide_lists: vec![vec![broken]],
        });
        assert_eq!(painter.slide_frame(Duration::ZERO), None);
    }
}

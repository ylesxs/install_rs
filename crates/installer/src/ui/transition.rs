use std::ptr::from_mut;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_OVER, BLENDFUNCTION, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC,
    DeleteObject, GdiAlphaBlend, GetDC, HBITMAP, HDC, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::UI::Controls::{BPBF_COMPATIBLEBITMAP, BeginBufferedPaint, EndBufferedPaint};
use windows::Win32::UI::WindowsAndMessaging as win;
use windows::core::{BOOL, Error, Result};

const DURATION: Duration = Duration::from_millis(160);

pub(super) fn enabled(hwnd: HWND) -> bool {
    let mut animate = BOOL::default();
    // SAFETY: SPI_GETCLIENTAREAANIMATION fills one BOOL. The window belongs to this thread.
    unsafe {
        win::IsWindowVisible(hwnd).as_bool()
            && !win::IsIconic(hwnd).as_bool()
            && win::SystemParametersInfoW(
                win::SPI_GETCLIENTAREAANIMATION,
                0,
                Some(from_mut(&mut animate).cast()),
                win::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
            )
            .is_ok()
            && animate.as_bool()
    }
}

// Render only our own page, even if the wizard is obscured by another window.
pub(super) struct Frame {
    dc: HDC,
    bitmap: HBITMAP,
    bounds: RECT,
}

impl Frame {
    pub(super) fn render(
        hwnd: HWND,
        bounds: RECT,
        draw: impl FnOnce(HDC) -> Result<()>,
    ) -> Option<Self> {
        // SAFETY: Release the borrowed window DC before calling the draw closure.
        let frame = unsafe {
            let window = GetDC(Some(hwnd));
            if window.is_invalid() {
                return None;
            }
            let frame = Self::compatible(window, bounds);
            ReleaseDC(Some(hwnd), window);
            frame.ok()?
        };
        draw(frame.dc).ok()?;
        Some(frame)
    }

    pub(super) fn compatible(surface: HDC, bounds: RECT) -> Result<Self> {
        // SAFETY: Client bounds start at (0, 0). Keep the bitmap selected only
        // into the private memory DC for the lifetime of this frame.
        unsafe {
            let dc = CreateCompatibleDC(Some(surface));
            let bitmap = CreateCompatibleBitmap(surface, bounds.right, bounds.bottom);
            let frame = Self { dc, bitmap, bounds };
            if dc.is_invalid()
                || bitmap.is_invalid()
                || SelectObject(dc, bitmap.into()).is_invalid()
            {
                return Err(Error::from_thread());
            }
            Ok(frame)
        }
    }

    pub(super) fn dc(&self) -> HDC {
        self.dc
    }

    pub(super) fn draw(&self, dc: HDC, source: RECT, opacity: u8) -> Result<()> {
        let (x, y) = (source.left, source.top);
        let (w, h) = (source.right - x, source.bottom - y);
        // SAFETY: Copy the client or a caption button's portion of this private bitmap.
        unsafe {
            if opacity == 255 {
                return BitBlt(dc, 0, 0, w, h, Some(self.dc), x, y, SRCCOPY);
            }
            GdiAlphaBlend(
                dc,
                0,
                0,
                w,
                h,
                self.dc,
                x,
                y,
                w,
                h,
                BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    SourceConstantAlpha: opacity,
                    ..Default::default()
                },
            )
            .ok()
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        // SAFETY: Deleting the private DC first deselects the bitmap before it is freed.
        unsafe {
            if !self.dc.is_invalid() {
                let _ = DeleteDC(self.dc);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap.into());
            }
        }
    }
}

pub(super) struct Transition {
    from: Frame,
    backdrop: Frame,
    to: Frame,
    start: Instant,
    phase: Phase,
}

impl Transition {
    pub(super) fn new(from: Frame, backdrop: Frame, to: Frame) -> Option<Self> {
        (from.bounds == to.bounds && backdrop.bounds == to.bounds).then(|| Self {
            from,
            backdrop,
            to,
            start: Instant::now(),
            phase: Phase::Leaving(255),
        })
    }

    pub(super) fn advance(&mut self) -> bool {
        self.phase = phase_at(self.start.elapsed());
        self.phase != Phase::Entering(255)
    }

    // If the task finishes mid-transition, the last visible blend becomes the next source.
    pub(super) fn draw(&self, dc: HDC) -> Result<()> {
        self.draw_region(dc, self.to.bounds)
    }

    pub(super) fn draw_region(&self, dc: HDC, source: RECT) -> Result<()> {
        // Only one set of labels is visible at a time. The artwork stays in place
        // between the outgoing and incoming controls, including on fast removals.
        let (page, opacity) = match self.phase {
            Phase::Leaving(alpha) => (&self.from, alpha),
            Phase::Entering(alpha) => (&self.to, alpha),
        };
        self.backdrop.draw(dc, source, 255)?;
        page.draw(dc, source, opacity)
    }

    pub(super) fn present(&self, dc: HDC) -> bool {
        let mut surface = HDC::default();
        // SAFETY: The blend is presented in one copy, never as two on-screen draws.
        unsafe {
            let buffer = BeginBufferedPaint(
                dc,
                &self.to.bounds,
                BPBF_COMPATIBLEBITMAP,
                None,
                &mut surface,
            );
            if buffer == 0 {
                return false;
            }
            let ready = self.draw(surface).is_ok();
            EndBufferedPaint(buffer, ready).is_ok() && ready
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Leaving(u8),
    Entering(u8),
}

fn phase_at(elapsed: Duration) -> Phase {
    let progress = (elapsed.as_secs_f32() / DURATION.as_secs_f32()).min(1.0);
    let t = (2.0 * progress - 1.0).abs();
    let opacity = (t * t * (3.0 - 2.0 * t) * 255.0).round() as u8;
    if progress < 0.5 {
        Phase::Leaving(opacity)
    } else {
        Phase::Entering(opacity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_fade_out_before_the_next_page_appears_even_when_a_frame_is_late() {
        assert_eq!(phase_at(Duration::ZERO), Phase::Leaving(255));
        assert_eq!(phase_at(DURATION / 4), Phase::Leaving(128));
        assert_eq!(phase_at(DURATION / 2), Phase::Entering(0));
        assert_eq!(phase_at(DURATION * 3 / 4), Phase::Entering(128));
        assert_eq!(phase_at(DURATION), Phase::Entering(255));
        assert_eq!(phase_at(Duration::MAX), Phase::Entering(255));
    }
}

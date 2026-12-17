use std::time::Duration;

const FADE_DURATION: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum SlideFrame {
    Still(usize),
    Fade { from: usize, to: usize, blend: f32 },
}

pub(crate) fn frame_at(count: usize, interval: Duration, elapsed: Duration) -> Option<SlideFrame> {
    match count {
        0 => return None,
        1 => return Some(SlideFrame::Still(0)),
        _ => {}
    }

    let interval = interval.as_nanos().max(1);
    let elapsed = elapsed.as_nanos();
    let current = (elapsed / interval % count as u128) as usize;
    let position = elapsed % interval;
    let fade = FADE_DURATION.as_nanos().min(interval / 2);
    let fade_start = interval - fade;
    if position > fade_start {
        Some(SlideFrame::Fade {
            from: current,
            to: (current + 1) % count,
            blend: (position - fade_start) as f32 / fade as f32,
        })
    } else {
        Some(SlideFrame::Still(current))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fade_happens_before_the_configured_change_time_and_also_wraps() {
        let interval = Duration::from_secs(2);
        let frame = |ms| frame_at(2, interval, Duration::from_millis(ms));
        assert_eq!(frame(1600), Some(SlideFrame::Still(0)));
        assert_eq!(
            frame(1800),
            Some(SlideFrame::Fade {
                from: 0,
                to: 1,
                blend: 0.5
            })
        );
        assert_eq!(frame(2000), Some(SlideFrame::Still(1)));
        assert_eq!(
            frame(3800),
            Some(SlideFrame::Fade {
                from: 1,
                to: 0,
                blend: 0.5
            })
        );
        assert_eq!(frame(4000), Some(SlideFrame::Still(0)));
    }

    #[test]
    fn a_short_interval_has_a_shorter_fade_and_a_single_picture_stays_visible() {
        let interval = Duration::from_millis(200);
        let elapsed = Duration::from_millis(150);
        assert_eq!(
            frame_at(3, interval, elapsed),
            Some(SlideFrame::Fade {
                from: 0,
                to: 1,
                blend: 0.5
            })
        );
        assert_eq!(frame_at(1, interval, elapsed), Some(SlideFrame::Still(0)));
        assert_eq!(frame_at(0, interval, elapsed), None);
    }
}

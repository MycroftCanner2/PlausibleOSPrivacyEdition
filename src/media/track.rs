//! SONIC/MPLAYER/TRACKMAP.C, aScale and fnMPlayerTrackMap WM_PAINT.
//! Preserve the six-interval rule, half-thumb offset, rightmost endpoint
//! and label collision avoidance. Only the local waveform device is exposed.
use super::{sys, wave::scale};
use crate::gdi::*;

const INTERVALS: &[usize] = &[
    1, 2, 5, 10, 25, 50, 100, 250, 500, 1000, 2000, 5000, 10000, 15000, 30000, 60000, 120000,
    300000, 600000, 1800000, 3600000, 7200000, 18000000, 36000000, 72000000,
];

fn interval(total: usize) -> usize {
    INTERVALS
        .iter()
        .copied()
        .rev()
        .find(|v| *v * 6 <= total)
        .unwrap_or(1)
}

fn format_tick(ms: usize, interval: usize) -> (String, &'static str) {
    match interval {
        0..=100 => (ms.to_string(), "Scale: Time (msec)"),
        101..=10000 => (
            format!("{}.{:02}", (ms + 5) / 1000, ((ms + 5) % 1000) / 10),
            "Scale: Time (sec)",
        ),
        10001..=300000 => (
            format!("{}:{:02}", ms / 60000, (ms % 60000) / 1000),
            "Scale: Time (mm:ss)",
        ),
        _ => (
            format!("{}:{:02}", ms / 3600000, (ms % 3600000) / 60000),
            "Scale: Time (hh:mm)",
        ),
    }
}

pub(super) fn draw(c: &mut Canvas, r: Rect, duration: usize, tracks: bool) {
    if duration == 0 {
        return;
    }
    let tick = interval(duration);
    let font = Font::Normal;
    let advance = font.advance('0');
    let digits = duration.to_string().len().min(5) as i32;
    let start = r.x + 8 + 17;
    let travel = 380 - 3 * 17;
    let mut prior = -1000;
    let mut t = 0;
    loop {
        let final_mark = t == duration;
        let x = scale(t, travel as usize, duration) as i32 + 8;
        c.fill(
            Rect::new(
                start + x - 1,
                r.y + 2 + font.height(),
                1,
                24 - font.height(),
            ),
            sys(16),
        );
        c.fill(
            Rect::new(start + x, r.y + 2 + font.height(), 1, 24 - font.height()),
            sys(20),
        );
        if tracks && !final_mark {
            // MCIWAVE/MCIWAVE.C MCI_STATUS_NUMBER_OF_TRACKS returns
            // one. Track zero fails the position query, so label it 1.
            c.text(start + x - advance / 2, r.y + 2, "1", font, sys(18));
        } else if !tracks {
            let label = format_tick(t, tick).0;
            let width = advance * label.len() as i32;
            let mut position = x - width / 2;
            if final_mark {
                position = position.max(prior);
            }
            if position >= prior && (final_mark || position < travel - advance * (digits + 3)) {
                c.text(start + position, r.y + 2, &label, font, sys(18));
                prior = position + width + advance;
            }
        }
        if final_mark {
            break;
        }
        t = if tracks {
            duration
        } else {
            (t + tick).min(duration)
        };
    }
    let label = if tracks {
        "Scale: Tracks"
    } else {
        format_tick(0, tick).1
    };
    c.text(r.x + 250, r.y + 58, label, Font::System, sys(18));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scale_uses_six_intervals_and_rounds_to_centiseconds() {
        assert_eq!(interval(1), 1);
        assert_eq!(interval(1499), 100);
        assert_eq!(interval(1500), 250);
        assert_eq!(interval(90000), 15000);
        assert_eq!(format_tick(1995, 250).0, "2.00");
        assert_eq!(format_tick(71000, 30000).0, "1:11");
        assert_eq!(format_tick(3660000, 600000).0, "1:01");
    }
}

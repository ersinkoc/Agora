//! The window's size and place, kept across starts (t-395): what is saved, and where a saved frame goes on the displays there are now.
//! Pure, so it is tested on every system; `main.rs` reads the window and the displays and saves the file (`window.json` beside
//! `hub.json`). The numbers are the system's physical pixels, as Tauri gives them: the window's outer position and inner size, and each
//! display's work area (without the menu bar, the Dock or the taskbar).

use serde::{Deserialize, Serialize};

/// The window as saved: its place, its size, and whether it was maximized. Full screen is never saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

/// A display's work area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Smaller than this, in either direction, a saved frame is not taken (a file someone edited, or a window that was never drawn).
const SMALLEST: u32 = 100;
/// Larger than this, likewise: no display is that large.
const LARGEST: u32 = 100_000;

/// The pixels the frame and the area have in common.
fn overlap(f: &Frame, a: &Area) -> u64 {
    let left = i64::from(f.x).max(i64::from(a.x));
    let top = i64::from(f.y).max(i64::from(a.y));
    let right = (i64::from(f.x) + i64::from(f.width)).min(i64::from(a.x) + i64::from(a.width));
    let bottom = (i64::from(f.y) + i64::from(f.height)).min(i64::from(a.y) + i64::from(a.height));
    if right <= left || bottom <= top {
        return 0;
    }
    // Both factors are below 2^33, so the product fits.
    ((right - left) as u64) * ((bottom - top) as u64)
}

/// Where a saved frame goes now: on the display it shares the most with, made no larger than that display's work area and moved
/// inside it. `None` when it shares nothing with any display (the display it was on is gone) or its size is not believable; the window
/// then opens as it does without a saved frame. The maximized flag is kept.
pub fn fit(saved: Frame, displays: &[Area]) -> Option<Frame> {
    let believable = |n: u32| (SMALLEST..=LARGEST).contains(&n);
    if !believable(saved.width) || !believable(saved.height) {
        return None;
    }
    let area = displays
        .iter()
        .filter(|a| a.width > 0 && a.height > 0)
        .map(|a| (overlap(&saved, a), a))
        .filter(|(shared, _)| *shared > 0)
        .max_by_key(|(shared, _)| *shared)?
        .1;
    let width = saved.width.min(area.width);
    let height = saved.height.min(area.height);
    // Inside the area: the window's far edge no further than the area's, and its near edge no nearer than the area's.
    let within = |at: i32, size: u32, start: i32, room: u32| {
        let last = i64::from(start) + i64::from(room) - i64::from(size);
        i64::from(at).clamp(i64::from(start), last) as i32
    };
    Some(Frame {
        x: within(saved.x, width, area.x, area.width),
        y: within(saved.y, height, area.y, area.height),
        width,
        height,
        maximized: saved.maximized,
    })
}

/// The saved file's text, when it holds a frame; anything else (missing, cut short, another shape) is no frame.
pub fn read(text: &str) -> Option<Frame> {
    serde_json::from_str(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Area = Area {
        x: 0,
        y: 50,
        width: 3420,
        height: 2100,
    };
    const RIGHT: Area = Area {
        x: 3420,
        y: 0,
        width: 1920,
        height: 1080,
    };

    fn frame(x: i32, y: i32, width: u32, height: u32) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    #[test]
    fn a_frame_on_a_display_comes_back_as_it_was() {
        let f = frame(200, 300, 2400, 1600);
        assert_eq!(fit(f, &[MAIN, RIGHT]), Some(f));
        let on_right = frame(3500, 100, 1200, 800);
        assert_eq!(fit(on_right, &[MAIN, RIGHT]), Some(on_right));
    }

    #[test]
    fn a_frame_from_a_display_that_is_gone_is_not_taken() {
        assert_eq!(fit(frame(3500, 100, 1200, 800), &[MAIN]), None);
        assert_eq!(fit(frame(-5000, -5000, 1200, 800), &[MAIN, RIGHT]), None);
        assert_eq!(fit(frame(200, 300, 1200, 800), &[]), None);
    }

    #[test]
    fn a_frame_partly_off_its_display_is_moved_inside_it() {
        // Past the right edge of the second display, and above the top of the first.
        assert_eq!(
            fit(frame(4800, 500, 1200, 800), &[MAIN, RIGHT]),
            Some(frame(4140, 280, 1200, 800))
        );
        assert_eq!(
            fit(frame(100, 0, 1200, 800), &[MAIN]),
            Some(frame(100, 50, 1200, 800))
        );
    }

    #[test]
    fn a_frame_larger_than_its_display_is_made_to_fit() {
        // Saved on the large display, now only a smaller one is there.
        let small = Area {
            x: 0,
            y: 25,
            width: 1440,
            height: 875,
        };
        assert_eq!(
            fit(frame(200, 300, 2400, 1600), &[small]),
            Some(frame(0, 25, 1440, 875))
        );
    }

    #[test]
    fn it_goes_to_the_display_it_shares_most_with() {
        // Mostly on the second display: it lands there, whole.
        let f = frame(3300, 100, 1000, 700);
        assert_eq!(fit(f, &[MAIN, RIGHT]), Some(frame(3420, 100, 1000, 700)));
    }

    #[test]
    fn maximized_is_kept_and_unbelievable_sizes_are_not_taken() {
        let max = Frame {
            maximized: true,
            ..frame(10, 60, 1200, 800)
        };
        assert_eq!(fit(max, &[MAIN]), Some(max));
        assert_eq!(fit(frame(10, 60, 0, 800), &[MAIN]), None);
        assert_eq!(fit(frame(10, 60, 99, 800), &[MAIN]), None);
        assert_eq!(fit(frame(10, 60, 1200, 200_000), &[MAIN]), None);
        assert_eq!(
            fit(frame(i32::MAX - 10, i32::MAX - 10, 1200, 800), &[MAIN]),
            None
        );
    }

    #[test]
    fn only_a_frame_is_read_from_the_file() {
        assert_eq!(
            read(r#"{"x":1,"y":2,"width":1200,"height":800}"#),
            Some(frame(1, 2, 1200, 800))
        );
        assert_eq!(
            read(r#"{"x":1,"y":2,"width":1200,"height":800,"maximized":true}"#)
                .map(|f| f.maximized),
            Some(true)
        );
        for bad in [
            "",
            "{",
            "null",
            "[]",
            r#"{"x":1}"#,
            r#"{"x":-1,"y":2,"width":-5,"height":800}"#,
            "\u{0}\u{1}",
        ] {
            assert_eq!(read(bad), None, "{bad:?}");
        }
    }
}

//! The window's size and place, kept across starts (t-395): what is saved, and where a saved frame goes on the displays there are now.
//! Pure, so it is tested on every system; `main.rs` reads the window and the displays and saves the file (`window.json` beside
//! `hub.json`). The numbers are the system's physical pixels, as Tauri gives them: the window's outer position, its inner and outer
//! sizes, and each display's work area (without the menu bar, the Dock or the taskbar). The fit is done on the outer frame, title bar and
//! borders included, and the inner size follows it.

use serde::{Deserialize, Serialize};

/// The window as saved: its place, its size, and whether it was maximized. Full screen is never saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    /// The outer frame's corner.
    pub x: i32,
    pub y: i32,
    /// The inner size, which the window is given back.
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
    /// The outer size, title bar and borders included; 0 in a file from before it was saved (then the inner size stands for it).
    #[serde(default)]
    pub outer_width: u32,
    #[serde(default)]
    pub outer_height: u32,
}

/// A display's work area, and its scale (physical pixels per logical one).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}

/// Where the window goes: its frame, and the scale of the display it goes on (the size is given in that display's logical units, so a
/// move between displays of different scales cannot change it, `main.rs`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub frame: Frame,
    pub scale: f64,
}

/// Smaller than this, in either direction, a saved frame is not taken (a file someone edited, or a window that was never drawn).
const SMALLEST: u32 = 100;
/// Larger than this, likewise: no display is that large.
const LARGEST: u32 = 100_000;
/// How far past its display's edge a frame may lie and stay where it was. Windows counts an invisible resize border of about 7 px
/// (more on a scaled display) in the outer frame, so a window flush with an edge is saved a few pixels past it; without this it would
/// step inward at every start.
const SLACK: u32 = 16;

/// The pixels the outer frame and the area have in common.
fn overlap(x: i32, y: i32, w: u32, h: u32, a: &Area) -> u64 {
    let left = i64::from(x).max(i64::from(a.x));
    let top = i64::from(y).max(i64::from(a.y));
    let right = (i64::from(x) + i64::from(w)).min(i64::from(a.x) + i64::from(a.width));
    let bottom = (i64::from(y) + i64::from(h)).min(i64::from(a.y) + i64::from(a.height));
    if right <= left || bottom <= top {
        return 0;
    }
    // Both factors are below 2^33, so the product fits.
    ((right - left) as u64) * ((bottom - top) as u64)
}

/// One direction of the fit: the outer size made no larger than the room (unless it is over by no more than the slack on both sides),
/// and its start kept where it is when it is within the slack of the room, otherwise moved inside it.
fn span(at: i32, size: u32, start: i32, room: u32) -> (i32, u32) {
    let size = if size > room + 2 * SLACK { room } else { size };
    let lo = i64::from(start);
    let hi = lo + i64::from(room) - i64::from(size);
    let slack = i64::from(SLACK);
    let at = i64::from(at);
    let at = if at >= lo.min(hi) - slack && at <= lo.max(hi) + slack {
        at
    } else {
        at.clamp(lo.min(hi), lo.max(hi))
    };
    // Within the area's own coordinates, which are i32.
    (at as i32, size)
}

/// Where a saved frame goes now: on the display its outer frame shares the most with, made no larger than that display's work area and
/// moved inside it. `None` when it shares nothing with any display (the display it was on is gone) or its size is not believable; the
/// window then opens as it does without a saved frame. The maximized flag is kept.
pub fn fit(saved: Frame, displays: &[Area]) -> Option<Place> {
    let believable = |n: u32| (SMALLEST..=LARGEST).contains(&n);
    if !believable(saved.width) || !believable(saved.height) {
        return None;
    }
    let outer_w = saved.outer_width.clamp(saved.width, LARGEST);
    let outer_h = saved.outer_height.clamp(saved.height, LARGEST);
    let area = displays
        .iter()
        .filter(|a| a.width > 0 && a.height > 0)
        .map(|a| (overlap(saved.x, saved.y, outer_w, outer_h, a), a))
        .filter(|(shared, _)| *shared > 0)
        .max_by_key(|(shared, _)| *shared)?
        .1;
    let (x, w) = span(saved.x, outer_w, area.x, area.width);
    let (y, h) = span(saved.y, outer_h, area.y, area.height);
    // The title bar and borders stay as they were; the inner size is what is left of the outer one.
    let width = w.saturating_sub(outer_w - saved.width).max(SMALLEST);
    let height = h.saturating_sub(outer_h - saved.height).max(SMALLEST);
    let scale = if area.scale.is_finite() && area.scale > 0.0 {
        area.scale
    } else {
        1.0
    };
    Some(Place {
        frame: Frame {
            x,
            y,
            width,
            height,
            maximized: saved.maximized,
            outer_width: w,
            outer_height: h,
        },
        scale,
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
        scale: 2.0,
    };
    const RIGHT: Area = Area {
        x: 3420,
        y: 0,
        width: 1920,
        height: 1080,
        scale: 1.0,
    };

    /// A frame as a file from before the outer size was saved has it (outer = inner).
    fn frame(x: i32, y: i32, width: u32, height: u32) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
            maximized: false,
            outer_width: 0,
            outer_height: 0,
        }
    }

    /// The frame `fit` gives for that (its outer size filled in).
    fn placed(x: i32, y: i32, width: u32, height: u32) -> Frame {
        Frame {
            outer_width: width,
            outer_height: height,
            ..frame(x, y, width, height)
        }
    }

    fn at(f: Frame, displays: &[Area]) -> Option<Frame> {
        fit(f, displays).map(|p| p.frame)
    }

    #[test]
    fn a_frame_on_a_display_comes_back_as_it_was_with_that_displays_scale() {
        assert_eq!(
            fit(frame(200, 300, 2400, 1600), &[MAIN, RIGHT]),
            Some(Place {
                frame: placed(200, 300, 2400, 1600),
                scale: 2.0
            })
        );
        assert_eq!(
            fit(frame(3500, 100, 1200, 800), &[MAIN, RIGHT]),
            Some(Place {
                frame: placed(3500, 100, 1200, 800),
                scale: 1.0
            })
        );
    }

    #[test]
    fn a_frame_from_a_display_that_is_gone_is_not_taken() {
        assert_eq!(at(frame(3500, 100, 1200, 800), &[MAIN]), None);
        assert_eq!(at(frame(-5000, -5000, 1200, 800), &[MAIN, RIGHT]), None);
        assert_eq!(at(frame(200, 300, 1200, 800), &[]), None);
    }

    #[test]
    fn a_frame_partly_off_its_display_is_moved_inside_it() {
        // Past the right edge of the second display, and above the top of the first.
        assert_eq!(
            at(frame(4800, 500, 1200, 800), &[MAIN, RIGHT]),
            Some(placed(4140, 280, 1200, 800))
        );
        assert_eq!(
            at(frame(100, 0, 1200, 800), &[MAIN]),
            Some(placed(100, 50, 1200, 800))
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
            scale: 1.0,
        };
        assert_eq!(
            at(frame(200, 300, 2400, 1600), &[small]),
            Some(placed(0, 25, 1440, 875))
        );
    }

    #[test]
    fn it_goes_to_the_display_it_shares_most_with() {
        // Mostly on the second display: it lands there, whole.
        assert_eq!(
            at(frame(3300, 100, 1000, 700), &[MAIN, RIGHT]),
            Some(placed(3420, 100, 1000, 700))
        );
    }

    /// Windows: a 1200 x 800 window with an invisible 7 px border on three sides and a 31 px title bar.
    fn bordered(x: i32, y: i32) -> Frame {
        Frame {
            outer_width: 1214,
            outer_height: 838,
            ..frame(x, y, 1200, 800)
        }
    }
    const TASKBAR_ABOVE: Area = Area {
        x: 0,
        y: 0,
        width: 1920,
        height: 1032,
        scale: 1.0,
    };

    #[test]
    fn a_window_flush_with_an_edge_stays_where_it_was() {
        // Saved flush with the left edge, its invisible border 7 px past it: it does not step right at the next start.
        assert_eq!(at(bordered(-7, 0), &[TASKBAR_ABOVE]), Some(bordered(-7, 0)));
        // Flush with the right edge and the taskbar.
        let right = 1920 - 1214 + 7;
        let bottom = 1032 - 838 + 7;
        assert_eq!(
            at(bordered(right, bottom), &[TASKBAR_ABOVE]),
            Some(bordered(right, bottom))
        );
        // Further out than a border is moved in.
        assert_eq!(at(bordered(-40, 0), &[TASKBAR_ABOVE]), Some(bordered(0, 0)));
    }

    #[test]
    fn the_title_bar_and_borders_count_so_it_never_comes_back_under_the_taskbar() {
        // The inner 800 px would end at 1000, above the taskbar at 1032; the outer frame ends at 1038 plus, so it moves up.
        assert_eq!(
            at(bordered(300, 240), &[TASKBAR_ABOVE]),
            Some(bordered(300, 1032 - 838))
        );
        // Larger than the display: the outer frame takes the work area, and the inner size is what the borders leave.
        let big = Frame {
            outer_width: 2014,
            outer_height: 1538,
            ..frame(0, 0, 2000, 1500)
        };
        assert_eq!(
            at(big, &[TASKBAR_ABOVE]),
            Some(Frame {
                outer_width: 1920,
                outer_height: 1032,
                ..frame(0, 0, 1906, 994)
            })
        );
    }

    #[test]
    fn maximized_is_kept_and_unbelievable_sizes_are_not_taken() {
        let max = Frame {
            maximized: true,
            ..frame(10, 60, 1200, 800)
        };
        assert_eq!(
            at(max, &[MAIN]),
            Some(Frame {
                maximized: true,
                ..placed(10, 60, 1200, 800)
            })
        );
        assert_eq!(at(frame(10, 60, 0, 800), &[MAIN]), None);
        assert_eq!(at(frame(10, 60, 99, 800), &[MAIN]), None);
        assert_eq!(at(frame(10, 60, 1200, 200_000), &[MAIN]), None);
        assert_eq!(
            at(frame(i32::MAX - 10, i32::MAX - 10, 1200, 800), &[MAIN]),
            None
        );
        // A display with no believable scale counts as 1.
        let odd = Area {
            scale: f64::NAN,
            ..RIGHT
        };
        assert_eq!(
            fit(frame(3500, 100, 1200, 800), &[odd]).map(|p| p.scale),
            Some(1.0)
        );
    }

    #[test]
    fn only_a_frame_is_read_from_the_file() {
        assert_eq!(
            read(r#"{"x":1,"y":2,"width":1200,"height":800}"#),
            Some(frame(1, 2, 1200, 800))
        );
        assert_eq!(
            read(
                r#"{"x":1,"y":2,"width":1200,"height":800,"maximized":true,"outer_width":1214,"outer_height":838}"#
            ),
            Some(Frame {
                maximized: true,
                outer_width: 1214,
                outer_height: 838,
                ..frame(1, 2, 1200, 800)
            })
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

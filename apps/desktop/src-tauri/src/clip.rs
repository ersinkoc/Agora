//! An image from the clipboard, on Linux (ADR-0204): which press of the image key lets the hub's page have one, and for how long.
//!
//! WebKitGTK gives a page no clipboard. The page may ask the app for one image after the person pressed Alt+V in the window: the app sees
//! that key itself (`agora_platform::watch_image_key`), so the page's word does not count, and one press gives one answer.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The limit a dropped image has (ADR-0199).
pub const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
/// How long after the press the page may ask.
const OPEN_FOR: Duration = Duration::from_secs(1);
/// A key held down repeats much sooner than this; a longer pause means that its release was not seen (the window lost the keyboard).
const REPEATS_WITHIN: Duration = Duration::from_secs(1);
/// WebKitGTK hands a key the page made nothing of back to the window, maybe after its release: an event no newer than the last press
/// heard, by its own clock and within this, is that one again. An event further back is of another keyboard's clock.
const SAME_CLOCK_MS: u32 = 10 * 60 * 1000;
/// How long the program that holds the clipboard may take to hand the image over.
pub const ANSWER_WAIT: Duration = Duration::from_secs(2);

pub const NOT_PRESSED: &str = "clipboard.not_pressed";
pub const NO_IMAGE: &str = "clipboard.no_image";
pub const TOO_LARGE: &str = "clipboard.too_large";

#[derive(Default)]
pub struct ImageKey(Mutex<State>);

#[derive(Default)]
struct State {
    /// The press the page may still use: the tunnel whose page was shown then, and when.
    open: Option<(u16, Instant)>,
    /// The key is down since a press already counted, last heard of then.
    held: Option<Instant>,
    /// The time the last press or repeat said of itself.
    last: Option<u32>,
    /// When the last press or repeat came that said no time (0).
    timeless: Option<Instant>,
    /// How many pages began since the app started: an image asked for by one is not for the next.
    page: u64,
}

impl State {
    /// How long before the last press this event was made, if it was: 0 for that press itself.
    fn before_last(&self, time: u32) -> Option<u32> {
        self.last
            .map(|last| last.wrapping_sub(time))
            .filter(|ago| *ago < SAME_CLOCK_MS)
    }
}

impl ImageKey {
    /// The key went down, or repeats, while the page of the tunnel on `port` was there (`None`: no hub's page). `time` is the event's own.
    pub fn down(&self, port: Option<u16>, time: u32, now: Instant) {
        let Ok(mut s) = self.0.lock() else { return };
        // Without a time, one soon after another is that one again, or a repeat.
        let again = if time == 0 {
            s.timeless
                .replace(now)
                .is_some_and(|last| now.saturating_duration_since(last) <= REPEATS_WITHIN)
        } else {
            s.before_last(time).is_some()
        };
        if again {
            return;
        }
        if time != 0 {
            s.last = Some(time);
        }
        let repeats = s
            .held
            .is_some_and(|last| now.saturating_duration_since(last) <= REPEATS_WITHIN);
        s.held = Some(now);
        if !repeats {
            s.open = port.map(|p| (p, now));
        }
    }

    pub fn up(&self, time: u32) {
        if let Ok(mut s) = self.0.lock() {
            // A release handed back late, after another press, is not that press's.
            if time == 0 || s.before_last(time).is_none_or(|ago| ago == 0) {
                s.held = None;
            }
        }
    }

    /// Whether the page of the tunnel on `port` may read now, and which page that is ([`Self::still`]). The press is used up whatever
    /// the answer.
    pub fn take(&self, port: u16, now: Instant) -> Option<u64> {
        let mut s = self.0.lock().ok()?;
        let (p, at) = s.open.take()?;
        (p == port && now.saturating_duration_since(at) <= OPEN_FOR).then_some(s.page)
    }

    /// Whether no other page began since `page` was let read.
    pub fn still(&self, page: u64) -> bool {
        self.0.lock().is_ok_and(|s| s.page == page)
    }

    /// A new page: a press made before it is not for it.
    pub fn clear(&self) {
        if let Ok(mut s) = self.0.lock() {
            s.open = None;
            s.page += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn took(k: &ImageKey, port: u16, now: Instant) -> bool {
        k.take(port, now).is_some()
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn one_press_gives_one_reading_within_a_second() {
        let (k, t) = (ImageKey::default(), Instant::now());
        assert!(!took(&k, 1, t), "no press");
        k.down(Some(1), 100, t);
        assert!(took(&k, 1, t + ms(1000)));
        assert!(!took(&k, 1, t + ms(1000)), "used up");
        k.up(150);
        k.down(Some(1), 2100, t + ms(2000));
        assert!(!took(&k, 1, t + ms(3001)), "too late");
        assert!(!took(&k, 1, t + ms(2001)), "and used up by asking");
    }

    #[test]
    fn a_held_key_counts_once() {
        let (k, t) = (ImageKey::default(), Instant::now());
        k.down(Some(1), 0, t);
        assert!(took(&k, 1, t));
        for n in 1..60 {
            let at = 500 + 30 * n;
            k.down(Some(1), at, t + ms(at.into()));
            assert!(!took(&k, 1, t + ms(at.into())), "repeat {n}");
        }
        k.up(2350);
        k.down(Some(1), 2400, t + ms(2400));
        assert!(took(&k, 1, t + ms(2400)));
        // Its release went to another window: the next press counts all the same.
        k.down(Some(1), 3500, t + ms(3500));
        assert!(took(&k, 1, t + ms(3500)));
    }

    /// WebKitGTK hands the page's unused keys back: seen on Wayland, where one press gave the page two images.
    #[test]
    fn a_key_handed_back_after_its_release_is_no_new_press() {
        let (k, t) = (ImageKey::default(), Instant::now());
        k.down(Some(1), 100, t);
        assert!(took(&k, 1, t));
        k.up(110);
        k.down(Some(1), 100, t + ms(12));
        assert!(!took(&k, 1, t + ms(12)), "the press again");
        k.up(110);
        // The last of a held key's repeats, and an older one, handed back after the release.
        k.down(Some(1), 1000, t + ms(900));
        k.down(Some(1), 1500, t + ms(1400));
        assert!(took(&k, 1, t + ms(1400)));
        k.up(1510);
        for time in [1000, 1500] {
            k.down(Some(1), time, t + ms(1450));
            assert!(!took(&k, 1, t + ms(1450)), "{time} again");
        }
        // An old release does not end a new press, whose repeats would count then.
        k.down(Some(1), 3000, t + ms(3000));
        assert!(took(&k, 1, t + ms(3000)));
        k.up(1510);
        k.down(Some(1), 3500, t + ms(3500));
        assert!(!took(&k, 1, t + ms(3500)));
    }

    /// An event may say nothing of its time (0): GDK allows it, and an input method that sends a key on may do so.
    #[test]
    fn a_key_without_a_time_counts_again_once_a_second_has_passed() {
        let (k, t) = (ImageKey::default(), Instant::now());
        for n in [0, 2000, 4000] {
            k.down(Some(1), 0, t + ms(n));
            assert!(took(&k, 1, t + ms(n)), "press at {n} ms");
            k.up(0);
            k.down(Some(1), 0, t + ms(n + 12));
            assert!(!took(&k, 1, t + ms(n + 12)), "handed back");
        }
        // Held down for three seconds.
        for n in (4500..7500).step_by(30) {
            k.down(Some(1), 0, t + ms(n));
            assert!(!took(&k, 1, t + ms(n)), "repeat at {n} ms");
        }
        // It leaves the keys that say their time alone.
        k.down(Some(1), 9000, t + ms(9000));
        assert!(took(&k, 1, t + ms(9000)));
        k.up(9010);
        k.down(Some(1), 0, t + ms(9500));
        k.down(Some(1), 9000, t + ms(11000));
        assert!(!took(&k, 1, t + ms(11000)), "9000 again");
    }

    #[test]
    fn the_events_clock_may_start_over_or_be_another_keyboards() {
        let (k, t) = (ImageKey::default(), Instant::now());
        for (n, time) in [(0, u32::MAX - 5), (2, 20), (4, 3_000_000_000), (6, 700)] {
            let now = t + Duration::from_secs(n);
            k.down(Some(1), time, now);
            assert!(took(&k, 1, now), "{time}");
            k.up(time.wrapping_add(5));
            k.down(Some(1), time, now + ms(5));
            assert!(!took(&k, 1, now + ms(5)), "{time} again");
        }
    }

    #[test]
    fn a_press_is_for_the_page_it_was_made_on() {
        let (k, t) = (ImageKey::default(), Instant::now());
        k.down(Some(1), 1, t);
        assert!(!took(&k, 2, t), "another tunnel");
        k.up(2);
        k.down(None, 3, t);
        assert!(!took(&k, 1, t), "the app's own screen");
        k.up(4);
        k.down(Some(1), 5, t);
        k.clear();
        assert!(!took(&k, 1, t), "a new page");
        // A reading under way when the page changes is not the new page's.
        k.up(6);
        k.down(Some(1), 7, t);
        let page = k.take(1, t).unwrap();
        assert!(k.still(page));
        k.clear();
        assert!(!k.still(page));
    }
}

//! A private hint for dial order, never a source of addresses or trust.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::{ConnectedDial, LastDial, REDIAL_STEADY};

pub(crate) const FILE: &str = "hub-last-dial";
const MAX_FILE: u64 = 4096;

fn usable(dial: &LastDial) -> bool {
    dial.record
        .as_ref()
        .is_some_and(|r| r.len() == 64 && r.bytes().all(|b| b.is_ascii_hexdigit()))
        && dial.url.starts_with("wss://")
        && dial.url.len() <= 2048
        && !dial.url.chars().any(char::is_control)
}

/// Read once in the first dial's existing blocking offers read. Every failure is
/// an absent hint; the authoritative hub record keeps its own fail-closed rules.
pub(super) fn read(dir: &Path) -> LastDial {
    let read = || {
        let bytes =
            agora_platform::read_small_regular_file_no_follow(&dir.join(FILE), MAX_FILE).ok()?;
        let text = std::str::from_utf8(&bytes).ok()?;
        let mut lines = text.split('\n');
        if lines.next()? != "1" {
            return None;
        }
        let dial = LastDial {
            record: Some(lines.next()?.to_string()),
            url: lines.next()?.to_string(),
        };
        if !lines.next()?.is_empty() || lines.next().is_some() {
            return None;
        }
        usable(&dial).then_some(dial)
    };
    read().unwrap_or_default()
}

fn write(dir: &Path, dial: &LastDial) -> bool {
    if !usable(dial) {
        return false;
    }
    let Some(record) = dial.record.as_deref() else {
        return false;
    };
    let text = format!("1\n{record}\n{}\n", dial.url);
    agora_platform::write_private(&dir.join(FILE), text.as_bytes()).is_ok()
}

#[derive(Default)]
struct Saved {
    written: LastDial,
    writing: bool,
}

/// Only one blocking write at a time. A pair skipped while it runs is not marked
/// saved: a later settled connection can try it again. Disk errors affect no link.
#[derive(Default)]
pub(super) struct Saver(Arc<Mutex<Saved>>);

impl Saver {
    pub(super) fn new(written: LastDial) -> Self {
        Self(Arc::new(Mutex::new(Saved {
            written,
            writing: false,
        })))
    }

    pub(super) fn note(&self, dir: &Path, dial: LastDial) {
        self.note_with(dir.to_path_buf(), dial, write);
    }

    /// Dropped with the connection's `up` observer if it ends before settling.
    /// A short acceptance never replaces a preference on disk.
    pub(super) async fn after_settled(&self, dir: Option<&Path>, connected: &ConnectedDial) {
        tokio::time::sleep(REDIAL_STEADY).await;
        if let Some(dir) = dir {
            let hint = connected.lock().ok().and_then(|c| {
                c.as_ref().map(|(url, record)| LastDial {
                    record: record.clone(),
                    url: url.clone(),
                })
            });
            if let Some(hint) = hint {
                self.note(dir, hint);
            }
        }
    }

    fn note_with(
        &self,
        dir: PathBuf,
        dial: LastDial,
        write: impl FnOnce(&Path, &LastDial) -> bool + Send + 'static,
    ) -> bool {
        if !usable(&dial) {
            return false;
        }
        let mut saved = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if saved.writing || saved.written == dial {
            return false;
        }
        saved.writing = true;
        drop(saved);
        let state = Arc::clone(&self.0);
        tokio::task::spawn_blocking(move || {
            let kept = write(&dir, &dial);
            let mut saved = state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if kept {
                saved.written = dial;
            }
            saved.writing = false;
        });
        true
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::uplink_client::Pace;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("a71-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            agora_platform::ensure_private_dir(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn hint() -> LastDial {
        LastDial {
            record: Some("a".repeat(64)),
            url: "wss://second:9".into(),
        }
    }
    async fn written(saver: &Saver) {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            let writing = saver.0.lock().unwrap().writing;
            if !writing {
                return;
            }
            assert!(Instant::now() < until, "hint writer did not finish");
            tokio::task::yield_now().await;
        }
    }

    #[test]
    fn a_fresh_dial_uses_only_an_existing_address_of_the_same_record() {
        let dir = Scratch::new("load");
        let original = hint();
        assert!(write(&dir.0, &original));
        let mut fresh = read(&dir.0);
        let mut urls = vec![
            "wss://first:9".into(),
            original.url.clone(),
            "wss://third:9".into(),
        ];
        fresh.prefer(Pace::SIDE_BY_SIDE, original.record.as_deref(), &mut urls);
        assert_eq!(urls, ["wss://second:9", "wss://first:9", "wss://third:9"]);
        let mut fresh = read(&dir.0);
        let mut urls = vec!["wss://first:9".into(), original.url.clone()];
        fresh.prefer(Pace::ONE_BY_ONE, original.record.as_deref(), &mut urls);
        assert_eq!(urls, ["wss://first:9", "wss://second:9"]);
        for record in [Some("b".repeat(64)), None] {
            let mut fresh = read(&dir.0);
            let mut urls = vec!["wss://first:9".into(), original.url.clone()];
            fresh.prefer(Pace::SIDE_BY_SIDE, record.as_deref(), &mut urls);
            assert_eq!(urls, ["wss://first:9", "wss://second:9"]);
            assert_eq!(fresh, LastDial::default());
        }
        let mut fresh = read(&dir.0);
        let mut urls = vec!["wss://elsewhere:9".into()];
        fresh.prefer(Pace::SIDE_BY_SIDE, original.record.as_deref(), &mut urls);
        assert_eq!(urls, ["wss://elsewhere:9"]);
        assert_eq!(
            fresh,
            LastDial::default(),
            "an absent address is never added"
        );
    }

    #[test]
    fn malformed_missing_oversized_and_unreadable_hints_are_absent() {
        let dir = Scratch::new("bad");
        assert_eq!(read(&dir.0), LastDial::default());
        let hash = "a".repeat(64);
        for bytes in [
            Vec::new(),
            b"\xff".to_vec(),
            format!("2\n{hash}\nwss://second:9\n").into_bytes(),
            b"1\nwrong\nwss://second:9\n".to_vec(),
            format!("1\n{hash}\nws://second:9\n").into_bytes(),
            format!("1\n{hash}\nwss://second:9\nextra\n").into_bytes(),
            format!("1\n{hash}\nwss://second:9\r\n").into_bytes(),
            vec![b'x'; MAX_FILE as usize + 1],
        ] {
            agora_platform::write_private(&dir.0.join(FILE), &bytes).unwrap();
            assert_eq!(read(&dir.0), LastDial::default());
        }
        std::fs::remove_file(dir.0.join(FILE)).unwrap();
        std::fs::create_dir(dir.0.join(FILE)).unwrap();
        assert_eq!(read(&dir.0), LastDial::default());
    }

    #[test]
    fn no_record_or_plain_websocket_connection_is_saved() {
        let dir = Scratch::new("no-record");
        let saver = Saver::default();
        let mut no_record = hint();
        no_record.record = None;
        let mut plain = hint();
        plain.url = "ws://second:9".into();
        for dial in [no_record, plain] {
            assert!(!saver.note_with(dir.0.clone(), dial, |_, _| false));
        }
        assert!(!dir.0.join(FILE).exists());
    }

    #[test]
    fn a_hint_link_is_not_followed() {
        let dir = Scratch::new("link");
        let other = dir.0.join("other");
        let original = hint();
        assert!(write(&dir.0, &original));
        std::fs::rename(dir.0.join(FILE), &other).unwrap();
        if agora_platform::symlink_file(&other, &dir.0.join(FILE)).is_err() {
            return;
        }
        assert_eq!(read(&dir.0), LastDial::default());
    }

    #[test]
    fn an_unaccepted_answer_clears_memory_but_not_the_advisory_file() {
        let dir = Scratch::new("refused");
        let original = hint();
        assert!(write(&dir.0, &original));
        let mut fresh = read(&dir.0);
        fresh.finish(false, Some((original.url.clone(), original.record.clone())));
        let mut urls = vec!["wss://first:9".into(), original.url.clone()];
        fresh.prefer(Pace::SIDE_BY_SIDE, original.record.as_deref(), &mut urls);
        assert_eq!(urls, ["wss://first:9", "wss://second:9"]);
        assert_eq!(read(&dir.0), original);
        let mut fresh = read(&dir.0);
        fresh.finish(false, None);
        fresh.prefer(Pace::SIDE_BY_SIDE, original.record.as_deref(), &mut urls);
        assert_eq!(urls, ["wss://second:9", "wss://first:9"]);
    }

    #[tokio::test]
    async fn a_successful_pair_is_not_written_twice() {
        let dir = Scratch::new("once");
        let saver = Saver::default();
        let count = Arc::new(AtomicUsize::new(0));
        for _ in 0..2 {
            let calls = count.clone();
            saver.note_with(dir.0.clone(), hint(), move |dir, dial| {
                calls.fetch_add(1, Ordering::SeqCst);
                write(dir, dial)
            });
            written(&saver).await;
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(read(&dir.0), hint());
        let loaded = Saver::new(read(&dir.0));
        assert!(!loaded.note_with(dir.0.clone(), hint(), |_, _| false));
        written(&loaded).await;
    }

    #[tokio::test]
    async fn a_failed_write_is_not_marked_saved_and_can_be_retried() {
        let dir = Scratch::new("retry");
        let saver = Saver::default();
        std::fs::create_dir(dir.0.join(FILE)).unwrap();
        saver.note(&dir.0, hint());
        written(&saver).await;
        assert_eq!(saver.0.lock().unwrap().written, LastDial::default());
        std::fs::remove_dir(dir.0.join(FILE)).unwrap();
        saver.note(&dir.0, hint());
        written(&saver).await;
        assert_eq!(read(&dir.0), hint());
    }

    #[tokio::test]
    async fn an_in_flight_write_skips_a_new_pair_without_marking_it_saved() {
        let dir = Scratch::new("flight");
        let saver = Saver::default();
        let (release, wait) = std::sync::mpsc::channel();
        saver.note_with(dir.0.clone(), hint(), move |dir, dial| {
            wait.recv().unwrap();
            write(dir, dial)
        });
        let mut next = hint();
        next.url = "wss://third:9".into();
        assert!(!saver.note_with(dir.0.clone(), next.clone(), |_, _| false));
        release.send(()).unwrap();
        written(&saver).await;
        assert_eq!(read(&dir.0), hint());
        saver.note(&dir.0, next.clone());
        written(&saver).await;
        assert_eq!(read(&dir.0), next);
    }

    #[tokio::test]
    async fn a_short_accepted_connection_leaves_no_disk_hint() {
        let dir = Scratch::new("short");
        let saver = Saver::default();
        let h = hint();
        let connected = Mutex::new(Some((h.url.clone(), h.record.clone())));
        let result = tokio::time::timeout(
            REDIAL_STEADY / 2,
            saver.after_settled(Some(&dir.0), &connected),
        )
        .await;
        assert!(
            result.is_err(),
            "connection ends before the settled observer"
        );
        assert!(!dir.0.join(FILE).exists());
        assert!(!saver.0.lock().unwrap().writing);
    }

    #[tokio::test]
    async fn a_settled_connection_saves_the_matched_url_and_record() {
        let dir = Scratch::new("steady");
        let saver = Saver::default();
        let h = hint();
        let connected = Mutex::new(Some((h.url.clone(), h.record.clone())));
        saver.after_settled(Some(&dir.0), &connected).await;
        written(&saver).await;
        assert_eq!(read(&dir.0), h);
    }
}

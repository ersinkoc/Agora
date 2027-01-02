//! `agora node reset-buffer` (t-10727): a machine whose update the hub refused as divergent sets its event buffer aside (kept, never
//! deleted) and starts over. Driven on a refused buffer: refused while the local service holds the data folder, refused when nothing
//! was refused, and otherwise the buffer and its ack go aside byte for byte, the refused state is cleared, `agora doctor` names the
//! set-aside, and a fresh buffer starts. The node's side of starting over (it numbers on from the hub's next number and announces what
//! it runs) is `uplink`'s test `a_buffer_set_aside_after_a_refusal_starts_over_from_the_hubs_next_number`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use agora_node::link_state::{LinkState, EVENT_REFUSED};

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!("agora-reset-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("data")).unwrap();
        fake_agent_bin::hide_installed_host(&home, &home.join("manifests"));
        Self(home)
    }

    fn data(&self) -> PathBuf {
        self.0.join("data")
    }

    fn agora(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_agora"))
            .args(args)
            .env("AGORA_HOME", &self.0)
            .env("AGORA_LANG", "en")
            .output()
            .unwrap()
    }

    /// A buffer with events and an ack, as a node that ran writes it.
    fn buffer(&self) -> Vec<u8> {
        let events = self.data().join("events");
        let mut log = agora_node::event_buffer::DiskEventLog::open(&events, 1 << 20).unwrap();
        for i in 0..6u8 {
            log.append(&[i; 16]).unwrap();
        }
        log.ack(4).unwrap();
        drop(log);
        fs::read(events.join("events.log")).unwrap()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn a_refused_buffer_is_set_aside_kept_and_named_and_nothing_else_is_touched() {
    let home = Home::new("refused");
    let before = home.buffer();
    let events = home.data().join("events");

    // Nothing was refused: the buffer stays as it is.
    let o = home.agora(&["node", "reset-buffer"]);
    assert!(!o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("Nothing to reset"), "{}", text(&o));
    assert_eq!(fs::read(events.join("events.log")).unwrap(), before);

    // Refused, but the local service holds the data folder: the buffer is its open file and stays as it is.
    LinkState::down(EVENT_REFUSED, "5").write(&home.data());
    let lock =
        agora_platform::open_lock_private(&home.data().join(agora_node::daemon::HOME_LOCK_FILE))
            .unwrap();
    lock.lock().unwrap();
    let o = home.agora(&["node", "reset-buffer"]);
    assert!(!o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("agora down"), "{}", text(&o));
    assert_eq!(fs::read(events.join("events.log")).unwrap(), before);
    drop(lock);

    // Stopped and refused: set aside whole, with its ack, the refused state cleared, and a fresh buffer starts.
    let o = home.agora(&["node", "reset-buffer"]);
    assert!(o.status.success(), "{}", text(&o));
    let aside = agora_node::event_buffer::refused_set_asides(&events);
    assert_eq!(aside.len(), 1, "{aside:?}");
    assert_eq!(fs::read(&aside[0]).unwrap(), before, "kept byte for byte");
    assert!(aside[0].with_extension("ack").is_file(), "with its ack");
    assert!(
        text(&o).contains(&aside[0].display().to_string()),
        "{}",
        text(&o)
    );
    assert!(text(&o).contains("update 5"), "{}", text(&o));
    assert_eq!(
        LinkState::read(&home.data()),
        None,
        "the refused state is cleared"
    );
    let fresh = agora_node::event_buffer::DiskEventLog::open(&events, 1 << 20).unwrap();
    assert_eq!((fresh.oldest_retained(), fresh.next_seq()), (1, 1));
    drop(fresh);

    // `agora doctor` names the set-aside.
    let o = home.agora(&["doctor"]);
    assert!(
        text(&o).contains("set aside with \"agora wing reset-buffer\"")
            && text(&o).contains(&aside[0].display().to_string()),
        "{}",
        text(&o)
    );

    // Run again: nothing is refused any more, and the set-aside stays.
    let o = home.agora(&["node", "reset-buffer"]);
    assert!(!o.status.success());
    assert_eq!(
        agora_node::event_buffer::refused_set_asides(&events).len(),
        1
    );
}

/// agent-249's read of t-10727: `agora up` is no command (the local service starts with plain `agora`), so no shipped text or manual page
/// may tell a person to run it.
#[test]
fn no_text_tells_a_person_to_run_agora_up() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    for folder in ["locales/en", "locales/tr", "docs/manual", "docs/manual/tr"] {
        for entry in fs::read_dir(root.join(folder)).unwrap().flatten() {
            let text = fs::read_to_string(entry.path()).unwrap_or_default();
            for (n, line) in text.lines().enumerate() {
                let mut rest = line;
                while let Some(at) = rest.find("agora up") {
                    if !rest[at + "agora up".len()..].starts_with("date") {
                        found.push(format!("{}:{}", entry.path().display(), n + 1));
                    }
                    rest = &rest[at + "agora up".len()..];
                }
            }
        }
    }
    assert!(found.is_empty(), "{found:?}");
}

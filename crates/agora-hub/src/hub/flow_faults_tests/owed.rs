//! t-17238: the kept notices (`flow.owed_notices`) against a store that cannot be read, boards that load late, and the hub's log.

use super::super::flow_owed::{self, Envelope, LoadOutcome, OwedMirror};
use super::*;

/// A kept value with one notice for each flow of `flows`, the first with the id `first`.
fn kept(first: u64, flows: &[([u8; 32], &str)], now_ms: u64) -> Vec<u8> {
    let mut mirror = OwedMirror {
        loaded: true,
        next_id: first,
        ..Default::default()
    };
    let mut bytes = Vec::new();
    for (sha256, text) in flows {
        let one = mirror
            .prepare_commit("p", *sha256, &[notice(text)], |_| true, now_ms)
            .unwrap();
        bytes = one.setting.1.clone();
        mirror.apply_commit(one);
    }
    bytes
}

fn keep(s: &Stand, value: impl rusqlite::ToSql) {
    rusqlite::Connection::open(s.dir.join("hub.db"))
        .unwrap()
        .execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            rusqlite::params![flow_owed::KEY, value],
        )
        .unwrap();
}

fn envelope(s: &Stand) -> Envelope {
    let bytes = s.hub.store().setting(flow_owed::KEY).unwrap().unwrap();
    match flow_owed::parse_setting(&bytes) {
        LoadOutcome::Loaded(envelope) => envelope,
        _ => panic!("the kept notices are readable"),
    }
}

/// The hub on the same store, before it loads any board.
fn reopen(s: &mut Stand) {
    s.links.clear();
    s.hub = Hub::open(SqliteStore::open(&s.dir.join("none.db")).unwrap()).unwrap();
    s.hub = Hub::open(SqliteStore::open(&s.dir.join("hub.db")).unwrap()).unwrap();
    assert!(!s.hub.boards.has("p"));
}

fn times(sent: &[(&'static str, String, String)], text: &str) -> usize {
    sent.iter()
        .map(|(_, _, body)| body.matches(text).count())
        .sum()
}

/// While the kept notices cannot be read, a step with a notice waits and overwrites nothing; read again, the step goes on under the next
/// number, and the notice from before the restart and the new one are each sent once. The board itself stays readable throughout.
#[test]
fn a_step_waits_while_the_kept_notices_cannot_be_read() {
    let mut s = Stand::new("owed-unreadable", TELL_LEAD, D2, false);
    s.add("First", v::TaskStage::Todo);
    s.enable().unwrap();
    let sha = s.hub.boards.flows("p")[0].0.sha256;
    keep(&s, 5);
    reopen(&mut s);
    assert_eq!(s.hub.load_enabled_flow_boards(s.now), 1);
    s.connect();
    s.drive(0);
    let task = s.claimed();
    report(&s, &task);
    let mut sent = Vec::new();
    for at in 1..5 {
        s.drive(at * 1_000);
        sent.extend(posts(&mut s));
    }
    assert_eq!(times(&sent, "real-step-notice"), 0, "{sent:?}");
    assert!(
        s.hub.store().setting(flow_owed::KEY).is_err(),
        "what could not be read is not overwritten"
    );
    keep(&s, kept(7, &[(sha, "from before")], s.now));
    for at in 5..20 {
        s.drive(at * 1_000);
        sent.extend(posts(&mut s));
    }
    assert_eq!(times(&sent, "from before"), 1, "{sent:?}");
    assert_eq!(times(&sent, "real-step-notice"), 1, "{sent:?}");
    let now = envelope(&s);
    assert_eq!(now.rows.iter().map(|r| r.id).collect::<Vec<_>>(), [7, 8]);
    assert_eq!(now.next_id, 9);
    s.end();
}

/// A board without a flow in force is loaded for its kept notices alone. A flow that is stopped, expired or out of its budget is still on
/// the board, so its notice goes, once; the notice of a flow that is no longer there is not sent and leaves the store.
#[test]
fn a_board_without_a_flow_in_force_is_loaded_for_its_kept_notices() {
    for state in [
        FlowState::Stopped,
        FlowState::Expired,
        FlowState::BudgetSpent,
    ] {
        // The tag names a folder: "owed-Expired" would be the "owed-expired" of another test where case does not count.
        let mut s = Stand::new(&format!("owed-ended-{state:?}"), CHECK, D2, false);
        s.enable().unwrap();
        let (flow, mut run) = s.hub.boards.flow("p").unwrap();
        if state == FlowState::Stopped {
            stop(&s, &flow.sha256);
        } else {
            run.run.state = state;
            s.hub.boards.set_flow("p", Some(run));
            // An edit stores the board, with its flow as it stands.
            s.add("Later", v::TaskStage::Unspecified);
        }
        keep(
            &s,
            kept(1, &[(flow.sha256, "stays"), ([0xAA; 32], "gone")], s.now),
        );
        reopen(&mut s);
        assert_eq!(s.hub.load_enabled_flow_boards(s.now), 1, "{state:?}");
        assert_eq!(s.run().state, state);
        s.connect();
        let texts =
            |s: &Stand| -> Vec<String> { envelope(s).rows.into_iter().map(|r| r.text).collect() };
        assert_eq!(texts(&s), ["stays"], "{state:?}");
        let mut sent = Vec::new();
        for at in 1..10 {
            s.drive(at * 1_000);
            sent.extend(posts(&mut s));
        }
        assert_eq!(times(&sent, "stays"), 1, "{state:?}: {sent:?}");
        assert_eq!(times(&sent, "gone"), 0, "{state:?}: {sent:?}");
        for send in s.hub.take_notice_sends() {
            s.hub
                .flow_notice_answered(send.owed, Some(&said(Ok(()))), s.now + 10_000);
        }
        assert!(texts(&s).is_empty(), "{state:?}: taken");
        s.end();
    }
}

/// The notice of a flow that another took the place of leaves the store when its board loads.
#[test]
fn a_replaced_flows_kept_notice_leaves_the_store() {
    let mut s = Stand::new("owed-replaced", CHECK, D2, false);
    s.enable().unwrap();
    let old = s.hub.boards.flow("p").unwrap().0.sha256;
    stop(&s, &old);
    let text = String::from_utf8(s.flow.clone()).unwrap();
    s.flow = text
        .replacen("timeout_s = 30", "timeout_s = 31", 1)
        .into_bytes();
    s.enable().unwrap();
    let new = s.hub.boards.flow("p").unwrap().0.sha256;
    assert_ne!(old, new);
    keep(
        &s,
        kept(1, &[(old, "of the old"), (new, "of the new")], s.now),
    );
    reopen(&mut s);
    assert_eq!(s.hub.load_enabled_flow_boards(s.now), 1);
    s.connect();
    let rows = envelope(&s).rows;
    assert_eq!(
        rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
        ["of the new"]
    );
    let mut sent = Vec::new();
    for at in 1..10 {
        s.drive(at * 1_000);
        sent.extend(posts(&mut s));
    }
    assert_eq!(times(&sent, "of the new"), 1, "{sent:?}");
    assert_eq!(times(&sent, "of the old"), 0, "{sent:?}");
    s.end();
}

/// No line of the hub's log holds a notice's text: not when the kept notices cannot be read, not when they are broken, and not when a
/// notice is sent from memory. The hub logs to its error output, so a child of this program goes through all of them and its output is read.
#[test]
fn the_log_never_holds_a_notices_text() {
    const CHILD: &str = "AGORA_TEST_OWED_LOG";
    const SECRET: &str = "SENTINEL-998877";
    if std::env::var_os(CHILD).is_none() {
        let name = concat!(module_path!(), "::the_log_never_holds_a_notices_text");
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name.split_once("::").unwrap().1, "--exact", "--nocapture"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!said.contains(SECRET), "{said}");
        assert!(out.status.success(), "{said}");
        for line in [
            "owed notices setting could not be read",
            "owed notices could not be loaded; retrying step",
            "owed notices setting is corrupt",
            "owed notices setting has invalid shape",
            "owed notices could not be persisted; sending from memory",
        ] {
            assert!(said.contains(line), "no line {line:?} in {said}");
        }
        return;
    }
    let steps = TELL_LEAD.replace("real-step-notice", SECRET);
    let whole = String::from_utf8(kept(1, &[([1; 32], SECRET)], 1)).unwrap();
    let full = format!(r#"{{"next_id":{},"rows":[]}}"#, u64::MAX);
    let wrong = whole.replace("\"next_id\":2", "\"next_id\":\"2\"");
    assert_ne!(wrong, whole);
    let broken = whole[..whole.len() - 1].to_string();
    // Text where bytes belong cannot be read; the others are bytes, as the hub stores them.
    for (tag, value, sends) in [
        ("text", rusqlite::types::Value::Text(whole.clone()), false),
        ("broken", broken.into_bytes().into(), true),
        ("wrong", wrong.into_bytes().into(), true),
        ("full", full.into_bytes().into(), true),
    ] {
        let mut s = Stand::new(&format!("owed-log-{tag}"), &steps, D2, false);
        s.add("First", v::TaskStage::Todo);
        s.enable().unwrap();
        keep(&s, value);
        reopen(&mut s);
        let _ = s.hub.load_enabled_flow_boards(s.now);
        s.connect();
        s.drive(0);
        let task = s.claimed();
        report(&s, &task);
        s.drive(1_000);
        let sent = times(&posts(&mut s), SECRET);
        assert_eq!(sent, usize::from(sends), "{tag}");
        s.end();
    }
}

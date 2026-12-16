//! Synthetic version-1 ledgers shaped like the corresponding release's Entry::to_json.
#![allow(clippy::unwrap_used)]

use agora_node::ledger::{read_entries, Ledger, LEDGER_DIR, LEDGER_FILE};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new(input: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "ledger-compat-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let fixture = Self(path);
        fs::create_dir(fixture.0.join(LEDGER_DIR)).unwrap();
        fs::write(fixture.file(), input).unwrap();
        fixture
    }

    fn file(&self) -> PathBuf {
        self.0.join(LEDGER_DIR).join(LEDGER_FILE)
    }

    fn rewritten_entry(&self) -> Value {
        let doc: Value = serde_json::from_slice(&fs::read(self.file()).unwrap()).unwrap();
        assert_eq!(doc["entries"].as_array().unwrap().len(), 1);
        doc["entries"][0].clone()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn old_ledgers_keep_the_option_but_only_an_explicit_bit_records_the_choice() {
    for (input, skipped) in [
        (include_str!("fixtures/ledger/v0.3.30.json"), false),
        (include_str!("fixtures/ledger/v0.3.40.json"), true),
    ] {
        let fixture = Fixture::new(input);
        for interrupted in [0, 30] {
            let entries = read_entries(&fixture.0).unwrap();
            assert_eq!(entries.len(), 1);
            let e = &entries[0];
            assert_eq!(e.agent_id, "agent-7");
            assert_eq!(e.kind, "fake");
            assert_eq!(e.session_id, "session-7");
            assert_eq!(e.launch_options, ["skip-permissions"]);
            assert_eq!(e.skips_permissions, skipped);
            assert!(e.launch_settings.is_empty());
            assert_eq!(e.resume_permission_reason, None);
            assert_eq!(e.interrupted_at_ms, interrupted);
            let ledger = Ledger::open(&fixture.0, 30 + interrupted).unwrap();
            assert_eq!(ledger.next_id(), 8);
            assert_eq!(ledger.get("agent-7").unwrap().interrupted_at_ms, 30);
        }
        let saved = fixture.rewritten_entry();
        assert_eq!(saved["skips_permissions"], skipped);
        assert!(saved.get("resume_permission_reason").is_none());
    }
}

#[test]
fn rows_without_an_id_or_kind_do_not_hide_a_valid_neighbor() {
    let fixture = Fixture::new(
        r#"{"version":1,"entries":[{"kind":"fake"},{"agent_id":"ok","kind":"fake"},{"agent_id":"missing-kind"}]}"#,
    );
    let entries = read_entries(&fixture.0).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].agent_id, "ok");
}

#[test]
fn launch_limits_count_bytes_and_only_valid_items_take_slots() {
    let mut options = vec![json!(null), json!("x".repeat(201)), json!("é".repeat(100))];
    options.extend((1..=32).map(|i| json!(format!("option-{i}"))));
    let mut settings = vec![
        json!(["missing"]),
        json!(["x", 2]),
        json!(["x", "y", "z"]),
        json!(["x".repeat(33), "v"]),
        json!(["id", "x".repeat(65)]),
        json!(["é".repeat(16), "é".repeat(32)]),
    ];
    settings.extend((1..=8).map(|i| json!([format!("id-{i}"), "v"])));
    let input = json!({"version":1,"entries":[{"agent_id":"ok","kind":"fake","launch_options":options,"launch_settings":settings}]});
    let fixture = Fixture::new(&input.to_string());
    let mut expected_options = vec!["é".repeat(100)];
    expected_options.extend((1..32).map(|i| format!("option-{i}")));
    let mut expected_settings = vec![("é".repeat(16), "é".repeat(32))];
    expected_settings.extend((1..8).map(|i| (format!("id-{i}"), "v".to_string())));
    let ledger = Ledger::open(&fixture.0, 30).unwrap();
    let entry = ledger.get("ok").unwrap();
    assert_eq!(entry.launch_options, expected_options);
    assert_eq!(entry.launch_settings, expected_settings);
    let saved = fixture.rewritten_entry();
    assert_eq!(saved["launch_options"], json!(expected_options));
    assert_eq!(saved["launch_settings"], json!(expected_settings));
}

#[test]
fn only_known_resume_reasons_survive_a_rewrite() {
    for reason in [
        "restore_disabled",
        "policy_forbids",
        "option_unavailable",
        "unknown",
    ] {
        let input = json!({"version":1,"entries":[{"agent_id":"ok","kind":"fake","resume_permission_reason":reason}]});
        let fixture = Fixture::new(&input.to_string());
        let expected = (reason != "unknown").then_some(reason);
        let ledger = Ledger::open(&fixture.0, 30).unwrap();
        assert_eq!(ledger.get("ok").unwrap().resume_permission_reason, expected);
        assert_eq!(
            fixture.rewritten_entry().get("resume_permission_reason"),
            expected.map(Value::from).as_ref()
        );
    }
}

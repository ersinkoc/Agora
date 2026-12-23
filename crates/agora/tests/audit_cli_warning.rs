#![allow(clippy::unwrap_used)]

use std::process::Command;

use agora_hub::store::SqliteStore;
use agora_hub::users::{Role, Users};

#[test]
fn a_role_change_succeeds_and_warns_when_its_audit_stays_unwritten() {
    let dir = std::env::temp_dir().join(format!(
        "agora-audit-cli-{}-{}",
        std::process::id(),
        agora_hub::server::now_ms()
    ));
    agora_platform::ensure_private_dir(&dir).unwrap();
    let db = dir.join("hub.db");
    let store = SqliteStore::open(&db).unwrap();
    Users::new(&store).add("Eda", Role::Viewer, 1).unwrap();
    drop(store);
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER reject_role_audit BEFORE INSERT ON audit
         WHEN NEW.action = 'user.role'
         BEGIN SELECT RAISE(FAIL, 'audit unavailable'); END;",
    )
    .unwrap();
    drop(conn);

    let output = Command::new(env!("CARGO_BIN_EXE_agora"))
        .args(["hub", "user", "role", "eda", "member", "--hub-dir"])
        .arg(&dir)
        .env("AGORA_LANG", "en")
        .env("AGORA_HOME", &dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stderr)
        .contains("The change was made, but its activity log entry could not be saved. Write it down if you need it: Agora will not add it later."));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("audit.row_missing"));
    let store = SqliteStore::open(&db).unwrap();
    assert_eq!(Users::new(&store).list().unwrap()[0].role, Role::Member);
    drop(store);
    std::fs::remove_dir_all(dir).unwrap();
}

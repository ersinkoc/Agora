#![allow(clippy::unwrap_used)]

use std::process::Command;

use agora_hub::store::SqliteStore;
use agora_hub::users::{Role, Users};

/// t-13611: a role is raised only with its activity log entry: without one the command fails and nothing has changed. A lower role stands
/// without it, and the command says so.
#[test]
fn a_role_is_raised_only_with_its_audit_and_lowered_with_a_warning_without_it() {
    let dir = std::env::temp_dir().join(format!(
        "agora-audit-cli-{}-{}",
        std::process::id(),
        agora_hub::server::now_ms()
    ));
    agora_platform::ensure_private_dir(&dir).unwrap();
    let db = dir.join("hub.db");
    let store = SqliteStore::open(&db).unwrap();
    Users::new(&store).add("Eda", Role::Member, 1).unwrap();
    drop(store);
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER reject_role_audit BEFORE INSERT ON audit
         WHEN NEW.action = 'user.role'
         BEGIN SELECT RAISE(FAIL, 'audit unavailable'); END;",
    )
    .unwrap();
    drop(conn);

    let role = |to: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_agora"))
            .args(["hub", "user", "role", "eda", to, "--hub-dir"])
            .arg(&dir)
            .env("AGORA_LANG", "en")
            .env("AGORA_HOME", &dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.success(), said)
    };
    let now = || {
        let store = SqliteStore::open(&db).unwrap();
        let role = Users::new(&store).list().unwrap()[0].role;
        role
    };
    const MISSING: &str = "The change was made, but its activity log entry could not be saved. Write it down if you need it: Agora will not add it later.";

    let (done, said) = role("owner");
    assert!(!done, "{said}");
    assert!(!said.contains(MISSING), "{said}");
    assert_eq!(now(), Role::Member);

    let (done, said) = role("viewer");
    assert!(done, "{said}");
    assert!(said.contains(MISSING), "{said}");
    assert!(!said.contains("audit.row_missing"), "{said}");
    assert_eq!(now(), Role::Viewer);
    std::fs::remove_dir_all(dir).unwrap();
}

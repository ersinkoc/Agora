use super::*;

const SECRET: &str = "acct-7f3a-very-secret";

struct Dirs {
    data: PathBuf,
    home: PathBuf,
}

impl Drop for Dirs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.data.parent().unwrap());
    }
}

fn dirs(name: &str) -> Dirs {
    let root = std::env::temp_dir().join(format!(
        "agora-login-identity-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let (data, home) = (root.join("data"), root.join("home"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    Dirs { data, home }
}

fn spec() -> LoginIdentity {
    LoginIdentity {
        file: "{home}/auth.json".into(),
        key: "tokens.account_id".into(),
    }
}

fn write(d: &Dirs, body: &str) {
    std::fs::write(d.home.join("auth.json"), body).unwrap();
}

fn login(id: &str) -> String {
    format!("{{\"tokens\":{{\"account_id\":\"{id}\",\"refresh_token\":\"r\"}}}}")
}

fn see(ids: &LoginIdentities, at: u64) {
    ids.observe(&[("codex".to_string(), spec())], at);
}

/// The first identity this node sees counts from the start; the same one again keeps that; a different one counts from its sight; the
/// first one seen again after it is a change too.
#[test]
fn a_changed_login_starts_at_the_time_it_is_seen() {
    let d = dirs("change");
    let ids = LoginIdentities::new(&d.data, Some(d.home.clone()));
    assert_eq!(ids.since("codex"), None, "nothing read yet");
    write(&d, &login("one"));
    see(&ids, 1_000);
    assert_eq!(ids.since("codex"), Some(0));
    see(&ids, 2_000);
    assert_eq!(ids.since("codex"), Some(0), "the same login again");
    write(&d, &login("two"));
    see(&ids, 3_000);
    assert_eq!(ids.since("codex"), Some(3_000), "a different login");
    see(&ids, 4_000);
    assert_eq!(ids.since("codex"), Some(3_000));
    write(&d, &login("one"));
    see(&ids, 5_000);
    assert_eq!(
        ids.since("codex"),
        Some(5_000),
        "going back is a change as well"
    );
}

/// A file, key or value the node cannot use gives no identity (the readings stay `mixed`), and the same login seen again afterwards
/// keeps its time.
#[test]
fn an_unreadable_identity_is_not_known_and_the_same_login_keeps_its_time() {
    let d = dirs("unknown");
    let ids = LoginIdentities::new(&d.data, Some(d.home.clone()));
    see(&ids, 1_000);
    assert_eq!(ids.since("codex"), None, "no file");
    write(&d, &login("one"));
    see(&ids, 2_000);
    assert_eq!(ids.since("codex"), Some(0));
    for bad in [
        "not json",
        "{}",
        "{\"tokens\":{\"account_id\":null}}",
        "{\"tokens\":{\"account_id\":\"\"}}",
        "{\"tokens\":{\"account_id\":[\"a\"]}}",
        "{\"tokens\":{\"account_id\":1.5}}",
        &format!(
            "{{\"tokens\":{{\"account_id\":\"{}\"}}}}",
            "x".repeat(MAX_VALUE + 1)
        ),
    ] {
        write(&d, bad);
        see(&ids, 3_000);
        assert_eq!(ids.since("codex"), None, "{bad}");
    }
    write(&d, &login("one"));
    see(&ids, 4_000);
    assert_eq!(ids.since("codex"), Some(0), "the same login after a gap");
    write(&d, "{\"tokens\":{\"account_id\":42}}");
    see(&ids, 5_000);
    assert_eq!(
        ids.since("codex"),
        Some(5_000),
        "a whole number names an account too"
    );
}

/// A node without a home, a file that is too large and a folder instead of a file have none.
#[test]
fn a_missing_home_a_huge_file_or_a_folder_gives_no_identity() {
    let d = dirs("bounds");
    let none = LoginIdentities::new(&d.data, None);
    write(&d, &login("one"));
    see(&none, 1_000);
    assert_eq!(none.since("codex"), None);
    let ids = LoginIdentities::new(&d.data, Some(d.home.clone()));
    let big = format!(
        "{{\"pad\":\"{}\",\"tokens\":{{\"account_id\":\"one\"}}}}",
        "x".repeat(MAX_FILE as usize)
    );
    write(&d, &big);
    see(&ids, 1_000);
    assert_eq!(ids.since("codex"), None);
    std::fs::remove_file(d.home.join("auth.json")).unwrap();
    std::fs::create_dir(d.home.join("auth.json")).unwrap();
    see(&ids, 2_000);
    assert_eq!(ids.since("codex"), None);
}

/// What a restart knows: the same login keeps its time and a login that changed while the node was down counts from the first sight.
/// Neither file holds the account itself.
#[test]
fn what_is_kept_survives_a_restart_and_never_holds_the_account() {
    let d = dirs("restart");
    write(&d, &login(SECRET));
    {
        let first = LoginIdentities::new(&d.data, Some(d.home.clone()));
        see(&first, 1_000);
        write(&d, &login("other"));
        see(&first, 2_000);
        write(&d, &login(SECRET));
        see(&first, 3_000);
        assert_eq!(first.since("codex"), Some(3_000));
    }
    for name in [STATE_FILE, KEY_FILE] {
        let bytes = std::fs::read(d.data.join(name)).unwrap();
        assert!(
            !bytes.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()),
            "{name} holds the account"
        );
    }
    let state = std::fs::read_to_string(d.data.join(STATE_FILE)).unwrap();
    assert_eq!(state.lines().count(), 1);
    assert!(
        state.starts_with("codex ") && state.trim_end().ends_with(" 3000"),
        "{state}"
    );
    assert_eq!(std::fs::read(d.data.join(KEY_FILE)).unwrap().len(), KEY_LEN);

    let second = LoginIdentities::new(&d.data, Some(d.home.clone()));
    see(&second, 9_000);
    assert_eq!(
        second.since("codex"),
        Some(3_000),
        "the same login after a restart"
    );
    write(&d, &login("changed while down"));
    let third = LoginIdentities::new(&d.data, Some(d.home.clone()));
    see(&third, 10_000);
    assert_eq!(third.since("codex"), Some(10_000));
}

/// The same account in two kinds hashes differently, and a lost key makes the identity a changed one (fail closed).
#[test]
fn the_hash_is_per_kind_and_a_lost_key_counts_as_a_change() {
    let d = dirs("key");
    write(&d, &login("one"));
    let ids = LoginIdentities::new(&d.data, Some(d.home.clone()));
    ids.observe(&[("codex".into(), spec()), ("other".into(), spec())], 1_000);
    let state = std::fs::read_to_string(d.data.join(STATE_FILE)).unwrap();
    let hashes: Vec<&str> = state
        .lines()
        .map(|l| l.split(' ').nth(1).unwrap())
        .collect();
    assert_eq!(hashes.len(), 2);
    assert_ne!(hashes[0], hashes[1]);
    std::fs::remove_file(d.data.join(KEY_FILE)).unwrap();
    let fresh = LoginIdentities::new(&d.data, Some(d.home.clone()));
    see(&fresh, 5_000);
    assert_eq!(fresh.since("codex"), Some(5_000));
    // A key the node cannot keep (its name is taken by a folder) leaves the identity unknown.
    let e = dirs("nokey");
    write(&e, &login("one"));
    std::fs::create_dir(e.data.join(KEY_FILE)).unwrap();
    let none = LoginIdentities::new(&e.data, Some(e.home.clone()));
    see(&none, 1_000);
    assert_eq!(none.since("codex"), None);
}

/// A look reads a kind once a minute, and not while a look is running.
#[test]
fn a_kind_is_looked_at_once_a_minute() {
    let d = dirs("pace");
    let ids = LoginIdentities::new(&d.data, Some(d.home.clone()));
    let kinds = [("codex".to_string(), spec())];
    let t0 = Instant::now();
    assert_eq!(ids.take_due(t0, &kinds).len(), 1);
    assert!(ids
        .take_due(t0 + Duration::from_secs(59), &kinds)
        .is_empty());
    assert_eq!(ids.take_due(t0 + EVERY, &kinds).len(), 1);
}

/// A FIFO in the file's place gives no identity at once and never holds the look (an open that waits for a writer would end every
/// later look of every kind).
#[cfg(unix)]
#[test]
fn a_fifo_in_the_files_place_gives_no_identity_and_does_not_block() {
    let d = dirs("fifo");
    let fifo = d.home.join("auth.json");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    assert!(made.success());
    let ids = LoginIdentities::new(&d.data, Some(d.home.clone()));
    let (done, wait) = std::sync::mpsc::channel();
    let this = ids.clone();
    std::thread::spawn(move || {
        see(&this, 1_000);
        let _ = done.send(());
    });
    assert!(
        wait.recv_timeout(Duration::from_secs(10)).is_ok(),
        "the look waited on the FIFO"
    );
    assert_eq!(ids.since("codex"), None);
    // Once the real file is back the same instance reads it.
    std::fs::remove_file(&fifo).unwrap();
    write(&d, &login("one"));
    see(&ids, 2_000);
    assert_eq!(ids.since("codex"), Some(0));
}

/// F517895: what an earlier run kept, or its key, that cannot be read now is neither forgotten nor written over: the login is not known
/// meanwhile, and keeps its time once it can be read.
#[cfg(unix)]
#[test]
fn a_kept_login_that_cannot_be_read_keeps_its_time() {
    use std::os::unix::fs::PermissionsExt;
    for name in [STATE_FILE, KEY_FILE] {
        let d = dirs(&format!("unreadable-{name}"));
        write(&d, &login("one"));
        {
            let ids = LoginIdentities::new(&d.data, Some(d.home.clone()));
            see(&ids, 1_000);
            write(&d, &login("two"));
            see(&ids, 3_000);
            assert_eq!(ids.since("codex"), Some(3_000));
        }
        let mode = |m| {
            std::fs::set_permissions(d.data.join(name), std::fs::Permissions::from_mode(m)).unwrap()
        };
        mode(0o000);
        let ids = LoginIdentities::new(&d.data, Some(d.home.clone()));
        see(&ids, 9_000);
        let meanwhile = ids.since("codex");
        mode(0o600);
        assert_eq!(meanwhile, None, "{name}");
        see(&ids, 10_000);
        assert_eq!(ids.since("codex"), Some(3_000), "{name}");
    }
}

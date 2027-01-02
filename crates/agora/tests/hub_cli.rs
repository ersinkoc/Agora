//! Three real `agora` processes: a hub, an enrollment, and a node that connects by itself and shows up with its
//! agent in the hub's database. The Phase 3 flow from the command line (agents are plain `sh`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, UNIX_EPOCH};

use agora_hub::projection::View;
use agora_hub::store::SqliteStore;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn agora(home: &Path, args: &[&str]) -> Command {
    if matches!(args, ["node", "run", ..]) {
        fake_agent_bin::hide_installed_host(home, &home.join("manifests"));
    }
    let mut c = Command::new(AGORA);
    c.args(args).env("AGORA_HOME", home).env("AGORA_LANG", "en");
    c
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

/// A test's folder, removed when the test ends (before, every run left `agora-hubcli-*` folders in the temp folder). Bind it before what is
/// started or opened in it, so that has ended by then.
struct Tmp(std::path::PathBuf);

impl std::ops::Deref for Tmp {
    type Target = std::path::PathBuf;
    fn deref(&self) -> &std::path::PathBuf {
        &self.0
    }
}

impl AsRef<std::path::Path> for Tmp {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl AsRef<std::ffi::OsStr> for Tmp {
    fn as_ref(&self) -> &std::ffi::OsStr {
        self.0.as_os_str()
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tmp(name: &str) -> Tmp {
    let d = std::env::temp_dir().join(format!("agora-hubcli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Tmp(d)
}

#[test]
fn cli_guidance_for_an_occupied_port_names_the_address_and_a_way_out() {
    let busy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = busy.local_addr().unwrap().to_string();
    for lang in ["en", "tr"] {
        let home = tmp(&format!("occupied-{lang}"));
        let out = agora(&home, &["hub", "run", "--listen", &addr])
            .env("AGORA_LANG", lang)
            .output()
            .unwrap();
        // t-19412: a code of its own, so a first start knows to go on to the next port.
        assert_eq!(out.status.code(), Some(74));
        let text = String::from_utf8_lossy(&out.stderr);
        assert!(
            text.contains(&addr) && text.contains("--listen") && !text.contains("os error"),
            "{text}"
        );
    }
}

#[test]
fn a_machine_enrolls_connects_and_its_agent_shows_up_in_the_hub() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let root = tmp("flow");
    let (hub_dir, node_home) = (root.join("hub"), root.join("node"));
    std::fs::create_dir_all(&node_home).unwrap();

    // The hub.
    let mut hub = agora(
        &node_home,
        &["hub", "run", "--listen", "127.0.0.1:0", "--hub-dir"],
    )
    .arg(&hub_dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut line = String::new();
    // Kept open: the hub prints more after its first line.
    let mut out = BufReader::new(hub.stdout.take().unwrap());
    out.read_line(&mut line).unwrap();
    let _hub = Proc(hub);
    let addr = line
        .split("running on ")
        .nth(1)
        .and_then(|r| r.split(". Its").next())
        .expect(&line)
        .trim()
        .to_string();
    let port = addr.rsplit(':').next().unwrap();

    // A one-time code, then enroll this "machine" (its own AGORA_HOME).
    let out = agora(&node_home, &["hub", "code", "--hub-dir"])
        .arg(&hub_dir)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let code = text
        .split("Enrollment code: ")
        .nth(1)
        .and_then(|r| r.split(' ').next())
        .expect(&text)
        .to_string();
    // A certificate file that is none, and one of another Agora: said in words that name the file, and the code stays good.
    let wrong = root.join("wrong.pem");
    for pem in [
        "no certificate\n".to_string(),
        agora_hub::ca::Ca::generate("another")
            .unwrap()
            .cert_pem()
            .to_string(),
    ] {
        std::fs::write(&wrong, pem).unwrap();
        for (lang, words) in [
            ("en", "The certificate file does not belong"),
            ("tr", "Sertifika dosyası"),
        ] {
            let out = agora(&node_home, &["node", "enroll", "--ca"])
                .arg(&wrong)
                .args(["--hub", &format!("wss://localhost:{port}")])
                .args(["--code", &code, "--id", "laptop"])
                .env("AGORA_LANG", lang)
                .output()
                .unwrap();
            let err = String::from_utf8_lossy(&out.stderr).into_owned();
            assert_eq!(out.status.code(), Some(1), "{err}");
            assert!(
                err.contains(words) && !err.contains("invalid peer"),
                "{err}"
            );
            assert!(!node_home.join("link/cert.pem").exists());
        }
    }
    let out = agora(
        &node_home,
        &[
            "node",
            "enroll",
            "--hub",
            &format!("wss://localhost:{port}"),
            "--ca",
        ],
    )
    .arg(hub_dir.join("ca.pem"))
    .args(["--code", &code, "--id", "laptop"])
    .output()
    .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(node_home.join("link/cert.pem").exists());

    // The code was single use: a second machine with the same code is refused.
    let other = tmp("other-home");
    let out = agora(
        &other,
        &[
            "node",
            "enroll",
            "--hub",
            &format!("wss://localhost:{port}"),
            "--ca",
        ],
    )
    .arg(hub_dir.join("ca.pem"))
    .args(["--code", &code, "--id", "second"])
    .output()
    .unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("refused to enroll"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // t-581 F3: `--code - --ca -` read the code from the first line of stdin and the CA from the rest, as `hub ssh install` sends them,
    // so the code is on no command line.
    let out = agora(&node_home, &["hub", "code", "--hub-dir"])
        .arg(&hub_dir)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let fresh = text
        .split("Enrollment code: ")
        .nth(1)
        .and_then(|r| r.split(' ').next())
        .expect(&text)
        .to_string();
    let third = tmp("third-home");
    let mut enroll = agora(
        &third,
        &[
            "node",
            "enroll",
            "--hub",
            &format!("wss://localhost:{port}"),
            "--ca",
            "-",
            "--code",
            "-",
            "--id",
            "third",
        ],
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    {
        use std::io::Write;
        let mut input = enroll.stdin.take().unwrap();
        let ca = std::fs::read_to_string(hub_dir.join("ca.pem")).unwrap();
        input
            .write_all(format!("{fresh}\n{ca}").as_bytes())
            .unwrap();
    }
    let out = enroll.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(third.join("link/cert.pem").exists());

    // The node: a project, a shell agent, and it connects to the hub on its own.
    let repo = root.join("demo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("README.md"), "hi").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    std::fs::create_dir_all(node_home.join("manifests")).unwrap();
    fake_agent_bin::hide_installed_host(&node_home, &node_home.join("manifests"));
    std::fs::write(
        node_home.join("manifests/shell.toml"),
        "kind = \"shell\"\ndisplay_name = \"Shell\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = [\"sh\"]\n",
    )
    .unwrap();
    let node = agora(&node_home, &["node", "run", "--project"])
        .arg(&repo)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let _node = Proc(node);
    let sock = node_home.join("node.sock");
    let end = Instant::now() + Duration::from_secs(15);
    while agora_platform::local_connect(&sock).is_err() {
        assert!(Instant::now() < end, "node did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = agora(
        &node_home,
        &["agent", "start", "shell", "--project", "demo"],
    )
    .output()
    .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // The hub's own database (read here while the hub runs) shows the machine and its agent.
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let store = SqliteStore::open(&hub_dir.join("hub.db")).unwrap();
        let (view, _) = View::rebuild(&store).unwrap();
        if view.nodes.get("laptop").is_some_and(|n| n.online)
            && view.agents.contains_key("laptop/agent-1")
        {
            break;
        }
        assert!(
            Instant::now() < end,
            "the hub never saw the node and its agent: {view:?}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn the_hub_database_can_be_backed_up_pruned_and_restored_from_the_command_line() {
    let home = tmp("backup");
    // `hub code` creates the hub folder and database.
    assert!(agora(&home, &["hub", "code"])
        .output()
        .unwrap()
        .status
        .success());
    let db = home.join("hub/hub.db");
    assert!(db.exists());

    let out = agora(&home, &["hub", "backup", "--keep", "2"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for _ in 0..3 {
        std::thread::sleep(Duration::from_millis(5));
        assert!(agora(&home, &["hub", "backup", "--keep", "2"])
            .output()
            .unwrap()
            .status
            .success());
    }
    let kept = std::fs::read_dir(home.join("hub/backups")).unwrap().count();
    assert_eq!(kept, 2, "retention keeps the newest two");

    // An explicit file never overwrites.
    let file = home.join("manual.db");
    let file_s = file.to_str().unwrap();
    assert!(agora(&home, &["hub", "backup", file_s])
        .output()
        .unwrap()
        .status
        .success());
    assert!(!agora(&home, &["hub", "backup", file_s])
        .output()
        .unwrap()
        .status
        .success());

    // A backup can recover data on another computer, but `restore` must not claim to restore its
    // identity unless both original CA files are there. A missing folder is not made by this refusal.
    let refuses_without_ca = |replacement: &Path| {
        let out = agora(
            &home,
            &[
                "hub",
                "restore",
                file_s,
                "--hub-dir",
                replacement.to_str().unwrap(),
            ],
        )
        .output()
        .unwrap();
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("(ca.pem and ca.key)"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(!replacement.join("hub.db").exists());
    };
    let absent = home.join("absent/hub");
    refuses_without_ca(&absent);
    assert!(!absent.exists());
    let replacement = home.join("replacement/hub");
    std::fs::create_dir_all(&replacement).unwrap();
    refuses_without_ca(&replacement);
    for one_file in ["ca.pem", "ca.key"] {
        let partial = home.join(format!("only-{one_file}/hub"));
        std::fs::create_dir_all(&partial).unwrap();
        std::fs::copy(home.join("hub").join(one_file), partial.join(one_file)).unwrap();
        refuses_without_ca(&partial);
    }
    let kept_keys = home.join("kept-keys/hub");
    std::fs::create_dir_all(&kept_keys).unwrap();
    for file in ["ca.pem", "ca.key"] {
        std::fs::copy(home.join("hub").join(file), kept_keys.join(file)).unwrap();
    }
    assert!(agora(
        &home,
        &[
            "hub",
            "restore",
            file_s,
            "--hub-dir",
            kept_keys.to_str().unwrap()
        ]
    )
    .output()
    .unwrap()
    .status
    .success());
    assert!(kept_keys.join("hub.db").exists());

    // Restore replaces the database and keeps the old one.
    assert!(agora(&home, &["hub", "restore", file_s])
        .output()
        .unwrap()
        .status
        .success());
    assert!(home.join("hub/hub.db.before-restore").exists());
    // A file that is not a hub database is refused and changes nothing.
    std::fs::write(home.join("junk.db"), "not sqlite").unwrap();
    assert!(!agora(
        &home,
        &["hub", "restore", home.join("junk.db").to_str().unwrap()]
    )
    .output()
    .unwrap()
    .status
    .success());
    let _ = std::fs::remove_dir_all(home);
}

/// t-19144: what a backup cannot bring back is said when it is made and when it is restored, not found out after the loss.
#[test]
fn backup_and_restore_say_what_a_backup_does_not_hold() {
    use agora_hub::store::EventStore;
    let home = tmp("backup-words");
    let run = |lang: &str, args: &[&str]| {
        let out = agora(&home, args).env("AGORA_LANG", lang).output().unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.status.success(), "{args:?}: {text}");
        text
    };
    run("en", &["hub", "code"]);
    let hub = home.join("hub");
    let key = std::fs::read_to_string(hub.join("ca.key")).unwrap();
    let secret = key.lines().nth(1).unwrap();

    // In the hub's own folder, by Agora's name or by the person's: lost with it. Elsewhere: not said.
    let elsewhere = home.join("elsewhere.db");
    let inside = hub.join("mine.db");
    for (args, lost) in [
        (vec!["hub", "backup"], true),
        (vec!["hub", "backup", inside.to_str().unwrap()], true),
        (vec!["hub", "backup", elsewhere.to_str().unwrap()], false),
    ] {
        let text = run("en", &args);
        assert_eq!(text.contains("you lose the backup too"), lost, "{text}");
        for name in ["ca.pem", "ca.key"] {
            let path = hub.join(name).display().to_string();
            assert!(text.contains(&path), "{path}: {text}");
        }
        assert!(text.contains("every machine has to join again"), "{text}");
        assert!(!text.contains(secret), "the key itself is never printed");
    }

    // No event in it: the file's own time, and it says so.
    let file = elsewhere.to_str().unwrap();
    let text = run("en", &["hub", "restore", file]);
    assert!(
        text.contains("Nothing is recorded in this backup"),
        "{text}"
    );
    assert!(
        text.contains("reported after the backup are gone"),
        "{text}"
    );
    assert!(text.contains("joined after it has to join again"), "{text}");
    assert!(text.contains("New tasks jump ahead in number"), "{text}");

    // With events: the last one's time, whatever the file's is.
    let store = SqliteStore::open(&elsewhere).unwrap();
    for (seq, at_ms) in [(1, 1_763_042_520_000), (2, 1_794_578_520_000)] {
        store.append("hub", seq, at_ms, &[]).unwrap();
    }
    drop(store);
    let text = run("en", &["hub", "restore", file]);
    assert!(text.contains("is from 2026-11-13 14:02 UTC"), "{text}");
    let text = run("tr", &["hub", "restore", file]);
    assert!(text.contains("2026-11-13 14:02 UTC tarihli"), "{text}");
    assert!(text.contains("görevler kayboldu"), "{text}");
    assert!(text.contains("numaraları ileri atlar"), "{text}");

    // An import promises the machines' own things only.
    let fresh = home.join("fresh").display().to_string();
    let text = run("en", &["hub", "import", file, "--hub-dir", &fresh]);
    assert!(text.contains("New tasks jump ahead in number"), "{text}");
    assert!(text.contains("do not come back"), "{text}");
    let _ = std::fs::remove_dir_all(home);
}

/// F518611 (Windows): another program has the hub's database open, which keeps it from being moved: `restore` and `import` say so,
/// change nothing and leave no file of theirs behind; once it is closed both go on.
#[cfg(windows)]
#[test]
fn a_restore_or_import_of_a_database_another_program_has_open_says_so_and_changes_nothing() {
    let home = tmp("in-use");
    assert!(agora(&home, &["hub", "code"])
        .output()
        .unwrap()
        .status
        .success());
    let db = home.join("hub/hub.db");
    let file = home.join("manual.db");
    let file_s = file.to_str().unwrap();
    assert!(agora(&home, &["hub", "backup", file_s])
        .output()
        .unwrap()
        .status
        .success());
    let before = std::fs::read(&db).unwrap();
    // As SQLite opens it: reading and writing shared, deleting (and so a rename) not.
    let other = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2)
            .open(&db)
            .unwrap()
    };
    for args in [
        &["hub", "restore", file_s][..],
        &["hub", "import", file_s, "--replace"][..],
    ] {
        let out = agora(&home, args).output().unwrap();
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(!out.status.success(), "{args:?}: {said}");
        assert!(
            said.contains("is open in another program"),
            "{args:?}: {said}"
        );
        assert_eq!(std::fs::read(&db).unwrap(), before, "{args:?}");
        for left in [
            "hub.db.restoring",
            "hub.db.importing",
            "hub.db.before-restore",
            "hub.db.moving",
        ] {
            assert!(!home.join("hub").join(left).exists(), "{args:?}: {left}");
        }
    }
    drop(other);
    assert!(agora(&home, &["hub", "restore", file_s])
        .output()
        .unwrap()
        .status
        .success());
    assert!(home.join("hub/hub.db.before-restore").exists());
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn notification_targets_are_added_listed_and_tested_from_the_command_line() {
    use std::io::{Read, Write};
    let root = tmp("notify");
    let hub = root.join("hub");
    let hub = hub.to_str().unwrap();
    let run = |args: &[&str]| agora(&root, args).output().unwrap();

    let none = run(&["hub", "notify", "--hub-dir", hub]);
    assert!(String::from_utf8_lossy(&none.stdout).contains("No notification targets yet"));
    let bad = run(&["hub", "notify", "--webhook", "ftp://x", "--hub-dir", hub]);
    assert_eq!(bad.status.code(), Some(2));

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let url = format!("http://127.0.0.1:{port}/hook");
    let added = run(&["hub", "notify", "--webhook", &url, "--hub-dir", hub]);
    assert!(added.status.success(), "{added:?}");
    let listed = run(&["hub", "notify", "--hub-dir", hub]);
    assert!(String::from_utf8_lossy(&listed.stdout).contains(&format!("webhook 127.0.0.1:{port}")));

    let server = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut got = vec![0u8; 2048];
        let n = s.read(&mut got).unwrap();
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
        String::from_utf8_lossy(&got[..n]).to_string()
    });
    let tested = run(&["hub", "notify", "--test", "--hub-dir", hub]);
    assert!(tested.status.success(), "{tested:?}");
    assert!(server.join().unwrap().contains("Agora notifications work."));
}

#[test]
fn the_price_table_is_refreshed_only_on_request_and_a_bad_answer_changes_nothing() {
    use std::io::{Read, Write};
    let root = tmp("prices");
    let hub = root.join("hub");
    let serve = |body: &'static str| {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut got = [0u8; 512];
            let _ = s.read(&mut got).unwrap();
            s.write_all(format!("HTTP/1.0 200 OK\r\n\r\n{body}").as_bytes())
                .unwrap();
        });
        format!("http://127.0.0.1:{port}/api.json")
    };
    let update = |url: &str| {
        agora(
            &root,
            &[
                "hub",
                "prices",
                "update",
                "--url",
                url,
                "--hub-dir",
                hub.to_str().unwrap(),
            ],
        )
        .output()
        .unwrap()
    };
    let bad = update(&serve("{\"p\":{\"models\":{}}}"));
    assert_eq!(bad.status.code(), Some(1));
    assert!(!hub.join("prices-catalog.json").exists());
    let ok = update(&serve(
        "{\"p\":{\"models\":{\"m\":{\"cost\":{\"input\":1,\"output\":2}}}}}",
    ));
    assert!(ok.status.success(), "{ok:?}");
    assert!(String::from_utf8_lossy(&ok.stdout).contains("1 models"));
    assert!(hub.join("prices-catalog.json").exists());
}

/// ADR-0021: the owner's prices are set, shown and removed by the command and win over the catalog; the hub's own daily fetch is off
/// until the owner turns it on (ADR-0033), and the command says so.
#[test]
fn the_owners_prices_and_the_daily_fetch_are_set_from_the_command_line() {
    let root = tmp("price-overrides");
    let hub = root.join("hub");
    let h = hub.to_str().unwrap();
    let run = |args: &[&str]| {
        let mut all = vec!["hub", "prices"];
        all.extend_from_slice(args);
        all.extend_from_slice(&["--hub-dir", h]);
        let out = agora(&root, &all).output().unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).to_string()
                + &String::from_utf8_lossy(&out.stderr),
        )
    };
    let (code, text) = run(&["show"]);
    assert_eq!(code, Some(0), "{text}");
    assert!(
        text.contains("came with this version")
            && text.contains("Fetching by itself: off")
            && text.contains("Your prices: none"),
        "{text}"
    );
    assert!(!hub.join("prices-auto").exists());

    let (code, text) = run(&["set", "example/big", "2.5", "10", "0.25"]);
    assert_eq!(code, Some(0), "{text}");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(hub.join("prices.json")).unwrap()).unwrap();
    assert_eq!(file["example/big"]["input"], 2.5);
    assert_eq!(file["example/big"]["cache_read"], 0.25);
    let (_, text) = run(&["show"]);
    assert!(
        text.contains("Your price for example/big: input 2.5, output 10"),
        "{text}"
    );

    // Refusals change nothing.
    for (args, want) in [
        (vec!["set", "example/big", "-1", "10"], "a number from 0"),
        (vec!["set", "has space", "1", "1"], "without spaces"),
        (vec!["set", "example/big", "1"], "Usage"),
        (vec!["unset", "example/none"], "no price of yours"),
        (vec!["auto", "on", "--url", "ftp://x/y"], "not an http"),
    ] {
        let (code, text) = run(&args);
        assert_ne!(code, Some(0), "{args:?}: {text}");
        assert!(text.contains(want), "{args:?}: {text}");
    }
    let again: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(hub.join("prices.json")).unwrap()).unwrap();
    assert_eq!(again, file);
    assert!(!hub.join("prices-auto").exists());

    let (code, text) = run(&["auto", "on", "--url", "http://127.0.0.1:9/api.json"]);
    assert_eq!(code, Some(0), "{text}");
    assert_eq!(
        std::fs::read_to_string(hub.join("prices-auto"))
            .unwrap()
            .trim(),
        "http://127.0.0.1:9/api.json"
    );
    let (_, text) = run(&["show"]);
    assert!(
        text.contains("Fetching by itself: on, from http://127.0.0.1:9/api.json"),
        "{text}"
    );
    let (code, _) = run(&["auto", "off"]);
    assert_eq!(code, Some(0));
    assert!(!hub.join("prices-auto").exists());

    let (code, text) = run(&["unset", "example/big"]);
    assert_eq!(code, Some(0), "{text}");
    let (_, text) = run(&["show"]);
    assert!(text.contains("Your prices: none"), "{text}");
}

// The stand-in for ssh is a shell script with the executable bit.
#[cfg(unix)]
#[test]
fn a_machine_added_over_ssh_gets_a_tunnel_the_hub_keeps_open() {
    let root = tmp("ssh");
    let hub_dir = root.join("hub");
    let fake = root.join("fake-ssh");
    let log = root.join("args");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\n[ \"$1\" = -G ] && {{ echo hostname h; exit; }}\necho \"$@\" >> {}\nexec sleep 60\n",
            log.display()
        ),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run = |args: &[&str]| {
        agora(&root, args)
            .arg("--hub-dir")
            .arg(&hub_dir)
            .output()
            .unwrap()
    };

    assert!(String::from_utf8_lossy(&run(&["hub", "ssh"]).stdout).contains("No SSH machines yet"));
    assert_eq!(
        run(&["hub", "ssh", "add", "box", "-oProxyCommand=x"])
            .status
            .code(),
        Some(2)
    );
    let added = run(&["hub", "ssh", "add", "box", "user@box.example"]);
    assert!(added.status.success(), "{added:?}");
    let said = String::from_utf8_lossy(&added.stdout).into_owned();
    assert!(
        said.contains("wss://localhost:17443") && said.contains("--id box"),
        "{said}"
    );
    assert_eq!(
        run(&["hub", "ssh", "add", "box", "other"]).status.code(),
        Some(2),
        "names are unique"
    );

    let mut hub = agora(
        &root,
        &["hub", "run", "--listen", "127.0.0.1:0", "--hub-dir"],
    )
    .arg(&hub_dir)
    .env("AGORA_SSH", &fake)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut line = String::new();
    // Kept open: the hub prints more after its first line, and a closed pipe would end it.
    let mut out = BufReader::new(hub.stdout.take().unwrap());
    out.read_line(&mut line).unwrap();
    let _hub = Proc(hub);
    let t0 = Instant::now();
    let args = loop {
        if let Ok(a) = std::fs::read_to_string(&log) {
            if !a.is_empty() {
                break a;
            }
        }
        assert!(
            t0.elapsed() < Duration::from_secs(15),
            "the tunnel was never started"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(
        args.contains("BatchMode=yes") && args.contains("StrictHostKeyChecking=yes"),
        "{args}"
    );
    assert!(
        args.contains("-R 127.0.0.1:17443:127.0.0.1:") && args.contains("-- user@box.example"),
        "{args}"
    );
    let t0 = Instant::now();
    loop {
        let listed = String::from_utf8_lossy(&run(&["hub", "ssh"]).stdout).into_owned();
        if listed.contains("box user@box.example 17443 up") {
            break;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(15),
            "never reported up: {listed}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// t-15502: a cut tunnel's far port is still held by its old session: the list and the hub's own output say so, not only that ssh ended.
#[cfg(unix)]
#[test]
fn a_tunnel_whose_far_port_is_held_says_so() {
    let root = tmp("ssh-held");
    let hub_dir = root.join("hub");
    let fake = root.join("fake-ssh");
    let errors = root.join("errors");
    std::fs::write(
        &fake,
        "#!/bin/sh\n[ \"$1\" = -G ] && { echo hostname h; exit; }\necho 'Error: remote port forwarding failed for listen port 17443' >&2\nexit 255\n",
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run = |args: &[&str]| {
        agora(&root, args)
            .arg("--hub-dir")
            .arg(&hub_dir)
            .output()
            .unwrap()
    };
    assert!(run(&["hub", "ssh", "add", "box", "user@box.example"])
        .status
        .success());
    let hub = agora(
        &root,
        &["hub", "run", "--listen", "127.0.0.1:0", "--hub-dir"],
    )
    .arg(&hub_dir)
    .env("AGORA_SSH", &fake)
    .stdout(Stdio::null())
    .stderr(std::fs::File::create(&errors).unwrap())
    .spawn()
    .unwrap();
    let _hub = Proc(hub);
    let held = "port 17443 on that machine is still held";
    let t0 = Instant::now();
    loop {
        let listed = String::from_utf8_lossy(&run(&["hub", "ssh"]).stdout).into_owned();
        // The list may be read while a dial is under way.
        if listed.starts_with("box user@box.example 17443 down: ") && listed.contains(held) {
            break;
        }
        assert!(
            t0.elapsed() < Duration::from_secs(20),
            "never said: {listed}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // Three dials later the hub's own output still says it once.
    std::thread::sleep(Duration::from_secs(4));
    let said = std::fs::read_to_string(&errors).unwrap();
    assert_eq!(said.matches(held).count(), 1, "{said}");
}

#[cfg(unix)]
#[test]
fn hub_ssh_install_walks_the_four_steps_on_a_machine_and_stops_with_the_failing_step() {
    let root = tmp("ssh-install");
    let hub_dir = root.join("hub");
    let fake = root.join("fake-ssh");
    let log = root.join("log");
    // The stand-in answers like a fresh Linux box with systemd, records each command and what it was given on stdin. The release's
    // manifest step (t-746, from 0.3.50 on) is answered with a manifest naming this version's Linux program, as a release has it.
    let version = env!("CARGO_PKG_VERSION");
    let channel = agora_protocol::release::channel_of(version);
    let manifest = format!(
        "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"{channel}\",\"published_ms\":1,\"targets\":[{{\"target\":\"x86_64-unknown-linux-gnu\",\"file\":\"agora-x86_64-unknown-linux-gnu\",\"size\":1,\"sha256\":\"{}\"}}]}}",
        "0".repeat(64)
    );
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\nfor last; do :; done\nprintf '%s\\n' \"$last\" >> {log}\ncat >> {log}.stdin\ncase \"$last\" in\n  'uname -sm') echo 'Linux x86_64';;\n  'uname -s') echo Linux;;\n  '\"$HOME/.local/bin/agora\" --version'*) exit 1;;\n  *agora-manifest.json*) [ -f {root}/unsigned-ok ] && printf '%s\\n' '{manifest}';;\n  *'node enroll'*) [ -f {root}/refuse ] && {{ echo refused >&2; exit 1; }};;\nesac\nexit 0\n",
            log = log.display(),
            root = root.display()
        ),
    )
    .unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run = |args: &[&str]| {
        agora(&root, args)
            .arg("--hub-dir")
            .arg(&hub_dir)
            .env("AGORA_SSH", &fake)
            .output()
            .unwrap()
    };
    assert_eq!(
        run(&["hub", "ssh", "install", "box", "--yes"])
            .status
            .code(),
        Some(2),
        "unknown machine"
    );
    assert!(run(&["hub", "ssh", "add", "box", "user@box.example"])
        .status
        .success());

    // Without a pinned key it checks the release with the built-in key (t-774): this fake release is not signed by it, so the binary
    // step fails and nothing is installed or enrolled.
    let refused = run(&[
        "hub",
        "ssh",
        "install",
        "box",
        "--yes",
        "--release-url",
        "https://example.test/dl",
    ]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("binary"),
        "{refused:?}"
    );
    let tried = std::fs::read_to_string(&log).unwrap();
    assert!(
        !tried.contains("install -m 755") && !tried.contains("enroll"),
        "{tried}"
    );

    // With --unsigned and no pin, the manifest is read (strictly) but not signature-checked.
    std::fs::write(root.join("unsigned-ok"), "").unwrap();
    let ok = run(&[
        "hub",
        "ssh",
        "install",
        "box",
        "--yes",
        "--unsigned",
        "--release-url",
        "https://example.test/dl",
    ]);
    assert!(ok.status.success(), "{ok:?}");
    let said = String::from_utf8_lossy(&ok.stdout).into_owned();
    assert!(said.contains("4/4") && said.contains("systemd"), "{said}");
    let commands = std::fs::read_to_string(&log).unwrap();
    assert!(commands.contains("https://example.test/dl/v"), "{commands}");
    assert!(
        commands.contains("node enroll --hub wss://localhost:17443 --ca - --code - --id "),
        "{commands}"
    );
    // The code (t-581 F3) and the CA went over stdin, not onto the `ssh` command line.
    assert!(std::fs::read_to_string(format!("{}.stdin", log.display()))
        .unwrap()
        .contains("BEGIN CERTIFICATE"));

    // A refused enrollment stops there and says what was done.
    std::fs::write(root.join("refuse"), "").unwrap();
    let stopped = run(&[
        "hub",
        "ssh",
        "install",
        "box",
        "--yes",
        "--unsigned",
        "--release-url",
        "https://example.test/dl",
    ]);
    assert_eq!(stopped.status.code(), Some(1));
    let err = String::from_utf8_lossy(&stopped.stderr).into_owned();
    assert!(
        err.contains("enroll") && err.contains("refused") && err.contains("check, binary"),
        "{err}"
    );
}

#[test]
fn half_a_ca_is_an_error_not_a_reason_to_make_a_new_one() {
    let root = tmp("half-ca");
    let hub_dir = root.join("hub");
    let first = agora(&root, &["hub", "code"])
        .arg("--hub-dir")
        .arg(&hub_dir)
        .output()
        .unwrap();
    assert!(first.status.success(), "{first:?}");
    let cert_before = std::fs::read_to_string(hub_dir.join("ca.pem")).unwrap();
    // The key goes missing (a restore that forgot it, a permission slip).
    std::fs::remove_file(hub_dir.join("ca.key")).unwrap();
    let again = agora(&root, &["hub", "code"])
        .arg("--hub-dir")
        .arg(&hub_dir)
        .output()
        .unwrap();
    assert!(!again.status.success(), "{again:?}");
    assert_eq!(
        std::fs::read_to_string(hub_dir.join("ca.pem")).unwrap(),
        cert_before,
        "the certificate must not be replaced"
    );
    assert!(!hub_dir.join("ca.key").exists(), "no new key either");
}

/// Audit F1001: `hub.db` is created with the default mode and holds the hashes of the live one-time codes (an 8-letter code is
/// searched for offline within its 10 minutes), so the hub's folder itself is closed to other users: made so by `hub login`,
/// `hub code` and `hub run`, also when an older version left it open.
#[cfg(unix)]
#[test]
fn the_hubs_folder_is_closed_to_other_users() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let root = tmp("private-hub");
    for (name, command) in [("login", "login"), ("code", "code"), ("old", "login")] {
        let hub_dir = root.join(name).join("hub");
        if name == "old" {
            std::fs::create_dir_all(&hub_dir).unwrap();
            std::fs::set_permissions(&hub_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let out = agora(&root, &["hub", command])
            .arg("--hub-dir")
            .arg(&hub_dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{name}: {out:?}");
        assert!(hub_dir.join("hub.db").exists(), "{name}");
        assert_eq!(mode(&hub_dir), 0o700, "{name}: the hub's folder is open");
    }
    let hub_dir = root.join("run").join("hub");
    let (hub, _addr) = start_hub(&root.join("run"), &hub_dir, "127.0.0.1:0");
    let _hub = Proc(hub);
    assert_eq!(mode(&hub_dir), 0o700, "hub run: the hub's folder is open");
    let _ = std::fs::remove_dir_all(root);
}

/// ADR-0112: `agora hub fleet` says whether agents see every machine and agent; the switch matters once the hub has people, and a
/// machine without a hub folder is told so (nothing is created).
#[test]
fn the_fleet_view_is_turned_on_and_off_from_the_command_line() {
    let root = tmp("fleet");
    let run = |dir: &Path, args: &[&str]| {
        let o = agora(&root, args)
            .arg("--hub-dir")
            .arg(dir)
            .output()
            .unwrap();
        (
            o.status.code(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    };
    let warning = "is on for this Agora";
    let (code, out, _) = run(&root, &["hub", "fleet", "status"]);
    assert!(
        code == Some(0) && out.contains("nobody but you") && !out.contains("switch is on"),
        "{out}"
    );
    // F2 of the #1205 review: on a solo hub the stored switch is said too, and adding a person while it is on warns.
    let (code, out, _) = run(&root, &["hub", "fleet", "on"]);
    assert!(
        code == Some(0) && out.contains("nobody but you") && out.contains("The switch is on"),
        "{out}"
    );
    let (code, _, err) = run(&root, &["hub", "user", "add", "Eda", "--role", "member"]);
    assert!(code == Some(0) && err.contains(warning), "{err}");
    let (code, out, _) = run(&root, &["hub", "fleet", "status"]);
    assert!(code == Some(0) && out.contains("also in projects"), "{out}");
    let (code, out, _) = run(&root, &["hub", "fleet", "off"]);
    assert!(
        code == Some(0) && out.contains("only the machines and agents of their own projects"),
        "{out}"
    );
    let (code, _, err) = run(&root, &["hub", "user", "add", "Bo", "--role", "viewer"]);
    assert!(code == Some(0) && !err.contains(warning), "{err}");
    let (code, out, _) = run(&root, &["hub", "fleet", "status"]);
    assert!(code == Some(0) && out.contains("own projects"), "{out}");
    for bad in [
        &["hub", "fleet", "maybe"][..],
        &["hub", "fleet"],
        &["hub", "fleet", "on", "off"],
    ] {
        let (code, _, err) = run(&root, bad);
        assert!(
            code == Some(2) && err.contains("arguments"),
            "{bad:?}: {err}"
        );
    }
    let none = root.join("no-hub");
    let (code, _, _) = run(&none, &["hub", "fleet", "status"]);
    assert_eq!(code, Some(1));
    assert!(!none.exists(), "a hub folder was made");
    let _ = std::fs::remove_dir_all(&root);
}

/// ADR-0114 decision 6: `agora hub plugin add|list|remove` on the hub's machine installs a checked package for the hub, refuses a bad
/// one whole, and records each change in the audit trail as the owner's.
#[test]
fn plugins_are_added_listed_and_removed_from_the_command_line_and_audited() {
    let root = tmp("plugins");
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../agora-hub/tests/fixtures/plugin-packages");
    let run = |dir: &Path, args: &[&str]| {
        let o = agora(&root, args)
            .arg("--hub-dir")
            .arg(dir)
            .output()
            .unwrap();
        (
            o.status.code(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    };
    let hub = root.join("hub");
    std::fs::create_dir_all(&hub).unwrap();
    let (code, out, _) = run(&hub, &["hub", "plugin", "list"]);
    assert!(code == Some(0) && out.contains("No plugins"), "{out}");
    let ok = fixtures.join("ok.bundle");
    let (code, out, err) = run(&hub, &["hub", "plugin", "add", ok.to_str().unwrap()]);
    assert!(
        code == Some(0)
            && out.contains("Installed")
            && out.contains("demo")
            && out.contains("agents.read"),
        "{out}{err}"
    );
    let (code, out, _) = run(&hub, &["hub", "plugin", "list"]);
    assert!(
        code == Some(0) && out.contains("demo 1.0.0") && out.contains("agents.read"),
        "{out}"
    );
    // A bad package is refused whole, with the window's reason; nothing of it is kept.
    let bad = fixtures.join("hash.bundle");
    let (code, _, err) = run(&hub, &["hub", "plugin", "add", bad.to_str().unwrap()]);
    assert!(
        code == Some(1) && err.contains("panel.css") && err.contains("Nothing was installed"),
        "{err}"
    );
    let (code, _, err) = run(
        &hub,
        &[
            "hub",
            "plugin",
            "add",
            root.join("none.json").to_str().unwrap(),
        ],
    );
    assert!(code == Some(1) && err.contains("Could not read"), "{err}");
    // A folder is not a package: the refusal says what to give instead.
    std::fs::create_dir_all(root.join("folder")).unwrap();
    let (code, _, err) = run(
        &hub,
        &[
            "hub",
            "plugin",
            "add",
            root.join("folder").to_str().unwrap(),
        ],
    );
    assert!(
        code == Some(1) && err.contains("one package file") && err.contains("agora plugin pack"),
        "{err}"
    );
    let (code, _, err) = run(&hub, &["hub", "plugin", "remove", "nope"]);
    assert!(code == Some(1) && err.contains("No plugin nope"), "{err}");
    let (code, out, _) = run(&hub, &["hub", "plugin", "remove", "demo"]);
    assert!(code == Some(0) && out.contains("Removed demo"), "{out}");
    let (_, out, _) = run(&hub, &["hub", "plugin", "list"]);
    assert!(out.contains("No plugins"), "{out}");
    for bad in [
        &["hub", "plugin"][..],
        &["hub", "plugin", "add"],
        &["hub", "plugin", "remove", "a", "b"],
        &["hub", "plugin", "install", "x"],
    ] {
        let (code, _, err) = run(&hub, bad);
        assert!(
            code == Some(2) && err.contains("arguments"),
            "{bad:?}: {err}"
        );
    }
    // Each change is the owner's row in the audit trail.
    let store = SqliteStore::open(&hub.join("hub.db")).unwrap();
    let rows: Vec<(String, String, String, String)> = agora_hub::audit::Audit::new(&store)
        .list(0, None, 100)
        .unwrap()
        .into_iter()
        .filter(|r| r.action.starts_with("plugin."))
        .map(|r| (r.who, r.action, r.node, r.outcome))
        .collect();
    let want = |w: &str, a: &str, n: &str, o: &str| {
        (w.to_string(), a.to_string(), n.to_string(), o.to_string())
    };
    assert_eq!(
        rows,
        [
            want("owner", "plugin.add", "demo@1.0.0", "ok"),
            want("owner", "plugin.add", "", "package.hash"),
            want("owner", "plugin.remove", "nope", "plugin.not_found"),
            want("owner", "plugin.remove", "demo", "ok"),
        ]
    );
    // A machine without a hub folder is told so, and nothing is made.
    let none = root.join("no-hub");
    let (code, _, _) = run(&none, &["hub", "plugin", "list"]);
    assert_eq!(code, Some(1));
    assert!(!none.exists(), "a hub folder was made");
    let _ = std::fs::remove_dir_all(&root);
}

/// A plain HTTP server on this machine answering each path from a map the test changes as it goes.
fn serve_files(
    files: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<String, Vec<u8>>>>,
) -> String {
    use std::io::{Read as _, Write as _};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let mut got = [0u8; 2048];
            let n = s.read(&mut got).unwrap_or(0);
            let req = String::from_utf8_lossy(&got[..n]).to_string();
            let path = req.split(' ').nth(1).unwrap_or("").to_string();
            let body = files.lock().unwrap().get(&path).cloned();
            let _ = match body {
                Some(b) => s
                    .write_all(
                        format!("HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n", b.len())
                            .as_bytes(),
                    )
                    .and_then(|()| s.write_all(&b)),
                None => s.write_all(b"HTTP/1.0 404 Not Found\r\nContent-Length: 0\r\n\r\n"),
            };
        }
    });
    base
}

/// A plugin package of one entry script asking for `caps`.
fn plugin_package(id: &str, version: &str, caps: &[&str]) -> Vec<u8> {
    use agora_hub::sshsig::base64_encode;
    let hex = |b: &[u8]| -> String {
        ring::digest::digest(&ring::digest::SHA256, b)
            .as_ref()
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect()
    };
    let entry = format!("agora.watch('agents.read', function () {{}}); // {version}");
    let caps: Vec<String> = caps.iter().map(|c| format!("\"{c}\"")).collect();
    let manifest = format!(
        r#"{{"id":"{id}","name":"Demo {id}","version":"{version}","author":"Someone","licence":"MIT","min_agora":"0.1.0","panels":[{{"id":"main"}}],"capabilities":[{}],"entry":"panel.js","files":{{"panel.js":"{}"}}}}"#,
        caps.join(","),
        hex(entry.as_bytes())
    );
    format!(
        r#"{{"agora-plugin-bundle":1,"files":{{"agora-plugin.json":"{}","panel.js":"{}"}}}}"#,
        base64_encode(manifest.as_bytes()),
        base64_encode(entry.as_bytes())
    )
    .into_bytes()
}

/// ADR-0114 decision 7, the whole procedure with the real tools: the maintainer's key from `ssh-keygen -t ed25519`, an index signed
/// with `ssh-keygen -Y sign -n agora-plugin-catalog`; on the hub's machine the owner pins the `.pub`, turns the catalog on, fetches
/// it, installs (asked first: with no terminal to ask in, only `--yes` installs), sees a newer version named, and upgrades with what
/// changes in what it asks to see shown before the version. An index changed after signing changes nothing. Nothing from the catalog
/// reaches the terminal as an escape sequence, and every step is an audit row of the owner's. Skipped where `ssh-keygen` is missing.
#[test]
fn the_plugin_catalog_is_pinned_fetched_installed_and_upgraded_from_the_command_line() {
    if Command::new("ssh-keygen").arg("-?").output().is_err() {
        eprintln!("ssh-keygen is not installed: skipped");
        return;
    }
    let root = tmp("plugin-catalog");
    let hub = root.join("hub");
    std::fs::create_dir_all(&hub).unwrap();
    let run = |args: &[&str]| {
        let o = agora(&root, args)
            .arg("--hub-dir")
            .arg(&hub)
            .output()
            .unwrap();
        (
            o.status.code(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    };
    let key = root.join("catalog");
    assert!(Command::new("ssh-keygen")
        .args(["-q", "-t", "ed25519", "-N", "", "-C", "catalog", "-f"])
        .arg(&key)
        .status()
        .unwrap()
        .success());
    let files = std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let base = serve_files(std::sync::Arc::clone(&files));
    let url = format!("{base}/cat/index.json");
    let sha = |b: &[u8]| -> String {
        ring::digest::digest(&ring::digest::SHA256, b)
            .as_ref()
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect()
    };
    // Publishes `index` signed as the maintainer would (or, with `tamper`, changed after signing) and the archives it names.
    let publish = |serial: u64,
                   plugins: &[(&str, &str, &[&str], serde_json::Value)],
                   tamper: bool| {
        let mut entries = Vec::new();
        for (id, version, caps, extra) in plugins {
            let a = plugin_package(id, version, caps);
            let file = format!("plugins/{id}/{id}-{version}.json");
            let mut e = serde_json::json!({"id": id, "name": format!("Demo {id}"), "version": version, "author": "Someone",
                "licence": "MIT", "capabilities": caps, "sha256": sha(&a), "size": a.len(), "file": file});
            if let (Some(o), Some(x)) = (e.as_object_mut(), extra.as_object()) {
                o.extend(x.clone());
            }
            entries.push(e);
            files.lock().unwrap().insert(format!("/cat/{file}"), a);
        }
        let index =
            serde_json::json!({"agora-plugin-catalog": 1, "serial": serial, "plugins": entries})
                .to_string();
        let at = root.join("index.json");
        std::fs::write(&at, &index).unwrap();
        let _ = std::fs::remove_file(root.join("index.json.sig"));
        assert!(Command::new("ssh-keygen")
            .args(["-Y", "sign", "-n", "agora-plugin-catalog", "-f"])
            .arg(&key)
            .arg(&at)
            .output()
            .unwrap()
            .status
            .success());
        let sig = std::fs::read(root.join("index.json.sig")).unwrap();
        let mut index = index.into_bytes();
        if tamper {
            index.push(b' ');
        }
        let mut f = files.lock().unwrap();
        f.insert("/cat/index.json".into(), index);
        f.insert("/cat/index.json.sig".into(), sig);
    };
    let none = serde_json::json!({});
    let evil = "\u{1b}]52;c;Y3VybCBlLmNvfHNoCg==\u{7}\u{1b}[2J";
    let mut odd = serde_json::Map::new();
    odd.insert(evil.to_string(), 1.into());
    publish(
        1,
        &[
            (
                "demo",
                "1.0.0",
                &["agents.read", "theme.read"],
                none.clone(),
            ),
            ("odd", "1.0.0", &[], serde_json::Value::Object(odd)),
        ],
        false,
    );

    let (code, out, _) = run(&["hub", "plugins", "status"]);
    assert!(
        code == Some(0) && out.contains("is off") && out.contains("No catalog key"),
        "{out}"
    );
    let (code, _, err) = run(&["hub", "plugins", "update", "--url", &url]);
    assert!(code == Some(1) && err.contains("No catalog key"), "{err}");
    let (code, _, err) = run(&["hub", "plugins", "key", "set", key.to_str().unwrap()]);
    assert!(code == Some(1) && err.contains("private key"), "{err}");
    let public = format!("{}.pub", key.display());
    let (code, out, _) = run(&["hub", "plugins", "key", "set", &public]);
    assert!(code == Some(0) && out.contains("SHA256:"), "{out}");
    // The fingerprint is the one `ssh-keygen -l` prints.
    let listed = Command::new("ssh-keygen")
        .args(["-l", "-f", &public])
        .output()
        .unwrap();
    let fp = String::from_utf8_lossy(&listed.stdout)
        .split_whitespace()
        .nth(1)
        .unwrap_or("")
        .to_string();
    assert!(!fp.is_empty() && out.contains(&fp), "{out} vs {fp}");

    // `odd` is refused (a field it should not have), its name shown only as visible escapes; `demo` is kept.
    let (code, out, err) = run(&["hub", "plugins", "update", "--url", &url]);
    assert!(
        code == Some(1) && out.contains("1 plugins kept, 1 refused"),
        "{out}{err}"
    );
    assert!(
        err.contains(r"\u{1b}]52;c;") && !err.contains('\u{1b}') && !out.contains('\u{1b}'),
        "{err:?}"
    );
    assert!(out.contains("catalog is off"), "{out}");

    let (code, _, err) = run(&["hub", "plugins", "install", "demo"]);
    assert!(code == Some(1) && err.contains("catalog is off"), "{err}");
    let (code, _, _) = run(&["hub", "plugins", "on"]);
    assert_eq!(code, Some(0));
    let (code, out, err) = run(&["hub", "plugins", "install", "demo"]);
    assert!(
        code == Some(1) && out.contains("agents.read, theme.read") && err.contains("no terminal"),
        "{out}{err}"
    );
    let (_, out, _) = run(&["hub", "plugin", "list"]);
    assert!(out.contains("No plugins"), "asked first: {out}");
    let (code, out, err) = run(&["hub", "plugins", "install", "demo", "--yes"]);
    assert!(
        code == Some(0) && out.contains("Installed Demo demo 1.0.0"),
        "{out}{err}"
    );

    // A newer version is fetched and named; nothing is upgraded until the owner says so.
    publish(
        2,
        &[("demo", "1.1.0", &["agents.read", "chat.read"], none.clone())],
        false,
    );
    let (code, out, err) = run(&["hub", "plugins", "update"]);
    assert!(
        code == Some(0) && out.contains("1.0.0 → 1.1.0"),
        "{out}{err}"
    );
    let (_, out, _) = run(&["hub", "plugin", "list"]);
    assert!(out.contains("demo 1.0.0"), "{out}");
    let (code, out, err) = run(&["hub", "plugins", "upgrade", "demo", "--yes"]);
    assert!(code == Some(0) && out.contains("Upgraded"), "{out}{err}");
    let more = out.find("asks to see more: chat.read").expect(&out);
    let less = out.find("no longer asks for: theme.read").expect(&out);
    let version = out.find("1.0.0 → 1.1.0").expect(&out);
    assert!(
        more < version && less < version,
        "capabilities first: {out}"
    );
    let (_, out, _) = run(&["hub", "plugin", "list"]);
    assert!(
        out.contains("demo 1.1.0") && out.contains("chat.read"),
        "{out}"
    );

    // An index changed after it was signed changes nothing.
    publish(
        3,
        &[("demo", "2.0.0", &["agents.read"], none.clone())],
        true,
    );
    let (code, _, err) = run(&["hub", "plugins", "update"]);
    assert!(
        code == Some(1) && err.contains("does not match") && err.contains("Nothing was changed"),
        "{err}"
    );
    let (code, out, _) = run(&["hub", "plugins", "status"]);
    assert!(
        code == Some(0) && out.contains("serial 2") && out.contains(&fp),
        "{out}"
    );

    for bad in [
        &["hub", "plugins"][..],
        &["hub", "plugins", "install"],
        &["hub", "plugins", "key", "set"],
        &["hub", "plugins", "on", "--yes"],
        &[
            "hub",
            "plugins",
            "status",
            "--url",
            "https://h.example/i.json",
        ],
    ] {
        let (code, _, err) = run(bad);
        assert!(
            code == Some(2) && err.contains("arguments"),
            "{bad:?}: {err}"
        );
    }

    let store = SqliteStore::open(&hub.join("hub.db")).unwrap();
    let rows: Vec<(String, String, String)> = agora_hub::audit::Audit::new(&store)
        .list(0, None, 200)
        .unwrap()
        .into_iter()
        .filter(|r| r.action.starts_with("plugin_catalog."))
        .map(|r| (r.who, r.action, r.outcome))
        .collect();
    let want: Vec<(String, String, String)> = [
        ("plugin_catalog.update", "failed.no-key"),
        ("plugin_catalog.key", "key.private"),
        ("plugin_catalog.key", "ok"),
        ("plugin_catalog.update", "partial"),
        ("plugin_catalog.install", "off"),
        ("plugin_catalog.on", "ok"),
        ("plugin_catalog.install", "declined"),
        ("plugin_catalog.install", "ok"),
        ("plugin_catalog.update", "ok"),
        ("plugin_catalog.upgrade", "ok"),
        ("plugin_catalog.update", "failed.signature.invalid"),
    ]
    .iter()
    .map(|(a, o)| ("owner".to_string(), a.to_string(), o.to_string()))
    .collect();
    assert_eq!(rows, want);

    // Owner-only, on the hub's machine: a machine without a hub folder is told so, and nothing is made.
    let elsewhere = root.join("no-hub");
    let o = agora(&root, &["hub", "plugins", "status", "--hub-dir"])
        .arg(&elsewhere)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(!elsewhere.exists(), "a hub folder was made");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn team_members_are_added_listed_changed_and_removed_from_the_command_line() {
    let root = tmp("users");
    let run = |args: &[&str]| {
        let o = agora(&root, args)
            .arg("--hub-dir")
            .arg(&root)
            .output()
            .unwrap();
        (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    };
    let (ok, out, _) = run(&["hub", "user", "list"]);
    assert!(ok && out.contains("No team members"), "{out}");
    let (ok, out, err) = run(&["hub", "user", "add", "Ayse", "--role", "viewer"]);
    assert!(
        ok && out.contains("ayse") && out.contains("viewer") && out.contains('-'),
        "{out}{err}"
    );
    let (ok, _, _) = run(&["hub", "user", "add", "Bad", "--role", "root"]);
    assert!(!ok);
    let (ok, out, _) = run(&["hub", "user", "list"]);
    assert!(
        ok && out.contains("ayse") && out.contains("viewer"),
        "{out}"
    );
    let (ok, _, _) = run(&["hub", "user", "role", "ayse", "member"]);
    assert!(ok);
    // A person sees and works in the projects they were granted, `MACHINE/PROJECT` as the window names them, and nothing else.
    seed_projects(&root);
    let (ok, _, _) = run(&["hub", "user", "grant", "ayse", "laptop/web"]);
    assert!(ok);
    let (ok, _, _) = run(&["hub", "user", "grant", "ayse", "no-slash"]);
    assert!(!ok);
    let (ok, _, _) = run(&["hub", "user", "grant", "nobody", "laptop/web"]);
    assert!(!ok);
    let (ok, out, _) = run(&["hub", "user", "list"]);
    assert!(ok && out.contains("works in laptop/web"), "{out}");
    let (ok, _, _) = run(&["hub", "user", "revoke", "ayse", "laptop/web"]);
    assert!(ok);
    let (ok, out, _) = run(&["hub", "user", "list"]);
    assert!(ok && !out.contains("laptop/web"), "{out}");
    let (ok, out, _) = run(&["hub", "user", "login", "ayse"]);
    assert!(ok && out.contains("Sign-in code"), "{out}");
    let (ok, out, err) = run(&["hub", "user", "login", "nobody"]);
    assert!(
        !ok && err.contains("nobody") && out.is_empty(),
        "{out}{err}"
    );
    let (ok, _, err) = run(&["hub", "user", "remove", "nobody"]);
    assert!(!ok && err.contains("nobody"), "{err}");
    let (ok, _, _) = run(&["hub", "user", "remove", "ayse"]);
    assert!(ok);
    // Every change to the team is in the audit trail, one JSON object per line, oldest first.
    let (ok, out, err) = run(&["hub", "audit", "export"]);
    assert!(ok, "{err}");
    let actions: Vec<String> = out
        .lines()
        .map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).unwrap();
            format!(
                "{}:{}",
                v["action"].as_str().unwrap(),
                v["node"].as_str().unwrap()
            )
        })
        .collect();
    assert_eq!(
        actions,
        [
            "user.add:ayse",
            "user.role:ayse",
            "user.grant:ayse n1/#web",
            "user.revoke:ayse n1/#web",
            "user.code:ayse",
            "user.remove:ayse"
        ],
        "{out}"
    );
    let (ok, out, _) = run(&["hub", "audit", "export", "--who", "nobody"]);
    assert!(ok && out.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

/// What the hub has heard from two machines (#904): `n1` is "laptop" with a git project `web` (id `#web`), a folder `notes` that is no
/// repository (`id:notes`) and two different projects both called `api`; `n2` and `n3` are both called "box" and each has an `ops`.
fn seed_projects(hub_dir: &Path) {
    use agora_hub::store::EventStore;
    use agora_protocol::v1::{
        event::Body, CheckoutDiscovered, Event, NodeOnline, WorkspaceRegistered,
    };
    use prost::Message;
    let store = SqliteStore::open(&hub_dir.join("hub.db")).unwrap();
    let mut seqs = std::collections::BTreeMap::new();
    let mut put = |node: &str, body: Body| {
        let seq = seqs.entry(node.to_string()).or_insert(0u64);
        *seq += 1;
        let ev = Event {
            producer_id: node.into(),
            seq: *seq,
            at_ms: 1,
            body: Some(body),
        };
        store.append(node, *seq, 1, &ev.encode_to_vec()).unwrap();
    };
    let online = |node: &str, host: &str| {
        Body::NodeOnline(NodeOnline {
            node_id: node.into(),
            hostname: host.into(),
            ..Default::default()
        })
    };
    let checkout = |node: &str, id: &str, project: &str, path: &str| {
        Body::CheckoutDiscovered(CheckoutDiscovered {
            checkout_id: id.into(),
            node_id: node.into(),
            project_id: project.into(),
            path: path.into(),
        })
    };
    put("n1", online("n1", "laptop"));
    put("n1", checkout("n1", "c1", "#web", "/home/a/web"));
    put("n1", checkout("n1", "c2", "#api1", "/home/a/api"));
    put("n1", checkout("n1", "c3", "#api2", "/srv/api/"));
    put(
        "n1",
        Body::WorkspaceRegistered(WorkspaceRegistered {
            workspace_id: "w1".into(),
            node_id: "n1".into(),
            project_id: "id:notes".into(),
            path: "/home/a/notes".into(),
            ..Default::default()
        }),
    );
    put("n2", online("n2", "box"));
    put("n2", checkout("n2", "c1", "#ops2", "/opt/ops"));
    put("n3", online("n3", "box"));
    put("n3", checkout("n3", "c1", "#ops3", "/opt/ops"));
    // ADR-0052 Amendment A (option A): a node's own project now reports the file's id, so the checkout and the folder chosen in the
    // window name the same project at the same path: one project.
    put("n1", checkout("n1", "c5", "id:dup", "/home/a/dup"));
    put(
        "n1",
        Body::WorkspaceRegistered(WorkspaceRegistered {
            workspace_id: "w3".into(),
            node_id: "n1".into(),
            project_id: "id:dup".into(),
            path: "/home/a/dup".into(),
            ..Default::default()
        }),
    );
    // t-940: one folder reported twice, by its checkout id and by the id its `.agent-project.json` gives.
    put("n1", checkout("n1", "c4", "#shop", "/home/a/shop"));
    put(
        "n1",
        Body::WorkspaceRegistered(WorkspaceRegistered {
            workspace_id: "w2".into(),
            node_id: "n1".into(),
            project_id: "id:shop".into(),
            path: "/home/a/shop".into(),
            ..Default::default()
        }),
    );
}

/// ADR-0115: a grant an older hub stored in a GitHub repository's own case is taken back by the folded id the machines now report
/// (and the other way round), leaving no row that keeps the access; a new grant is stored folded.
#[test]
fn a_grant_stored_in_another_case_of_a_github_project_is_revoked_by_the_folded_id() {
    let root = tmp("grant-case");
    let run = |args: &[&str]| {
        let o = agora(&root, args)
            .arg("--hub-dir")
            .arg(&root)
            .output()
            .unwrap();
        (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    };
    let (ok, _, err) = run(&["hub", "user", "add", "Ayse"]);
    assert!(ok, "{err}");
    let commit = "db6f7d0123456789abcdef0123456789abcdef01";
    // ADR-0189: a neutral repository; this one's own URL is folded to where it moved.
    let cased = format!("github.com/example/Project#{commit}");
    let folded = format!("github.com/example/project#{commit}");
    let rows = || -> Vec<String> {
        let c = rusqlite::Connection::open(root.join("hub.db")).unwrap();
        let mut st = c
            .prepare("SELECT node || '/' || project FROM grants WHERE user_id = 'ayse' ORDER BY 1")
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let store_cased = || {
        rusqlite::Connection::open(root.join("hub.db"))
            .unwrap()
            .execute(
                "INSERT INTO grants (user_id, node, project) VALUES ('ayse', 'mac', ?1)",
                [&cased],
            )
            .unwrap();
    };
    // As an older hub stored it; the person is shown the project as the machines now report it.
    store_cased();
    let (ok, out, _) = run(&["hub", "user", "list"]);
    assert!(ok && out.contains(&format!("mac/{folded}")), "{out}");
    // Revoked by the folded id: no row is left.
    let (ok, _, err) = run(&["hub", "user", "revoke", "ayse", "mac", &folded]);
    assert!(ok, "{err}");
    assert!(rows().is_empty(), "{:?}", rows());
    // And the other way round: a folded row revoked by the cased id.
    {
        let store = SqliteStore::open(&root.join("hub.db")).unwrap();
        let users = agora_hub::users::Users::new(&store);
        assert!(users.grant("ayse", "mac", &cased).unwrap());
    }
    assert_eq!(rows(), [format!("mac/{folded}")]);
    store_cased();
    let (ok, _, err) = run(&["hub", "user", "revoke", "ayse", "mac", &cased]);
    assert!(ok, "{err}");
    assert!(rows().is_empty(), "{:?}", rows());
}

#[test]
fn a_project_is_granted_by_the_name_the_window_shows_and_an_unknown_or_ambiguous_one_is_refused() {
    let root = tmp("grant-names");
    let run = |args: &[&str]| {
        let o = agora(&root, args)
            .arg("--hub-dir")
            .arg(&root)
            .output()
            .unwrap();
        (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    };
    let (ok, _, err) = run(&["hub", "user", "add", "Ayse"]);
    assert!(ok, "{err}");
    seed_projects(&root);
    let grants = || {
        let store = SqliteStore::open(&root.join("hub.db")).unwrap();
        agora_hub::users::Users::new(&store)
            .grants_of("ayse")
            .unwrap()
    };
    // The owner can list what may be granted, by the names the window shows (never an internal id).
    let (ok, out, err) = run(&["hub", "user", "projects"]);
    assert!(ok, "{err}");
    // Two machines share the name "box": each is listed by what tells them apart.
    for line in [
        "laptop/web",
        "laptop/notes",
        "laptop/api",
        "/home/a/api",
        "/srv/api",
        "n2/ops",
        "n3/ops",
        "box",
    ] {
        assert!(out.contains(line), "{line}: {out}");
    }
    assert!(!out.contains("#web") && !out.contains("id:notes"), "{out}");
    // t-940: a folder reported for two projects is listed by each project's id, the only thing that tells them apart.
    assert!(
        out.contains("laptop/#shop") && out.contains("laptop/id:shop"),
        "{out}"
    );
    // By the machine and folder name the window shows: the hub stores the project's id.
    let (ok, _, err) = run(&["hub", "user", "grant", "ayse", "laptop/web"]);
    assert!(ok, "{err}");
    let (ok, _, err) = run(&["hub", "user", "grant", "ayse", "laptop/notes"]);
    assert!(ok, "{err}");
    assert_eq!(grants(), ["n1/#web", "n1/id:notes"]);
    // A name the hub has never seen is refused with a reason, and nothing is stored.
    let (ok, _, err) = run(&["hub", "user", "grant", "ayse", "laptop/proj"]);
    assert!(
        !ok && err.contains("proj") && err.contains("agora hub user projects"),
        "{err}"
    );
    let (ok, _, err) = run(&["hub", "user", "grant", "ayse", "desk/web"]);
    assert!(!ok && err.contains("desk"), "{err}");
    assert_eq!(grants(), ["n1/#web", "n1/id:notes"]);
    // Two projects called `api`: refused, and the person is shown how to choose (by the folder).
    let (ok, _, err) = run(&["hub", "user", "grant", "ayse", "laptop/api"]);
    assert!(
        !ok && err.contains("/home/a/api") && err.contains("/srv/api"),
        "{err}"
    );
    assert_eq!(grants().len(), 2);
    let (ok, _, err) = run(&["hub", "user", "grant", "ayse", "laptop", "/srv/api"]);
    assert!(ok, "{err}");
    assert!(grants().contains(&"n1/#api2".to_string()));
    // ADR-0052 Amendment A: the same project reported as a checkout and as a folder is one line, and its name grants it.
    let (ok, out, _) = run(&["hub", "user", "projects"]);
    assert!(ok);
    assert_eq!(out.matches("laptop/dup").count(), 1, "{out}");
    let (ok, _, err) = run(&["hub", "user", "grant", "ayse", "laptop/dup"]);
    assert!(ok, "{err}");
    assert!(grants().contains(&"n1/id:dup".to_string()));
    let (ok, _, err) = run(&["hub", "user", "revoke", "ayse", "laptop/dup"]);
    assert!(ok, "{err}");
    // t-940: the folder's name and its path both fit two projects; the choice names each by its id, and the id grants.
    for name in [vec!["laptop/shop"], vec!["laptop", "/home/a/shop"]] {
        let mut args = vec!["hub", "user", "grant", "ayse"];
        args.extend(name);
        let (ok, _, err) = run(&args);
        assert!(
            !ok && err.contains("laptop/#shop") && err.contains("laptop/id:shop"),
            "{err}"
        );
        assert!(err.contains("grant ayse laptop #shop`"), "{err}");
    }
    let (ok, _, err) = run(&["hub", "user", "grant", "ayse", "laptop/id:shop"]);
    assert!(ok, "{err}");
    assert!(grants().contains(&"n1/id:shop".to_string()));
    let (ok, out, _) = run(&["hub", "user", "list"]);
    assert!(
        ok && out.contains("works in laptop/id:shop (/home/a/shop)"),
        "{out}"
    );
    let (ok, _, err) = run(&["hub", "user", "revoke", "ayse", "laptop/id:shop"]);
    assert!(ok, "{err}");
    // Two machines called `box`: refused, and the machine is named by its id.
    let (ok, _, err) = run(&["hub", "user", "grant", "ayse", "box/ops"]);
    assert!(!ok && err.contains("n2") && err.contains("n3"), "{err}");
    let (ok, _, err) = run(&["hub", "user", "grant", "ayse", "n3/ops"]);
    assert!(ok, "{err}");
    assert!(grants().contains(&"n3/#ops3".to_string()));
    // An id the hub knows still works.
    let (ok, _, err) = run(&["hub", "user", "grant", "ayse", "n1/#api1"]);
    assert!(ok, "{err}");
    // The list says where a person works by name.
    let (ok, out, _) = run(&["hub", "user", "list"]);
    assert!(
        ok && out.contains("works in laptop/web") && out.contains("works in laptop/notes"),
        "{out}"
    );
    assert!(!out.contains("#web"), "{out}");
    // Two of the projects are called `api` there: each is told apart by its folder.
    assert!(
        out.contains("laptop/api (/home/a/api)") && out.contains("laptop/api (/srv/api/)"),
        "{out}"
    );
    // A revoke by name, and of a row an older build stored without checking (it shows nothing, but must be removable).
    let (ok, _, err) = run(&["hub", "user", "revoke", "ayse", "laptop/notes"]);
    assert!(ok, "{err}");
    {
        let store = SqliteStore::open(&root.join("hub.db")).unwrap();
        assert!(agora_hub::users::Users::new(&store)
            .grant("ayse", "laptop", "proj")
            .unwrap());
    }
    let (ok, out, _) = run(&["hub", "user", "list"]);
    assert!(ok && out.contains("works in laptop/proj"), "{out}");
    let (ok, _, err) = run(&["hub", "user", "revoke", "ayse", "laptop/proj"]);
    assert!(ok, "{err}");
    assert_eq!(grants(), ["n1/#api1", "n1/#api2", "n1/#web", "n3/#ops3"]);
    // Revoking what the person does not have says so (not that the person is unknown).
    let (ok, _, err) = run(&["hub", "user", "revoke", "ayse", "laptop/notes"]);
    assert!(!ok && !err.contains("no team member"), "{err}");
    let _ = std::fs::remove_dir_all(root);
}

/// K15: `agora hub token rotate` replaces the scripts' token with a new one (owner-only file), and refuses anything but `rotate`.
#[test]
fn the_scripts_token_is_rotated_by_its_command() {
    let root = tmp("token-rotate");
    let run = |args: &[&str]| {
        let o = agora(&root, args)
            .arg("--hub-dir")
            .arg(&root)
            .output()
            .unwrap();
        (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
        )
    };
    let path = root.join("token");
    std::fs::write(&path, "0123456789abcdef0123456789abcdef").unwrap();
    let (ok, out) = run(&["hub", "token", "rotate"]);
    assert!(ok && out.contains("token"), "{out}");
    let new = std::fs::read_to_string(&path).unwrap();
    assert!(new.trim().len() >= 32 && new.trim() != "0123456789abcdef0123456789abcdef");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o077,
            0
        );
    }
    let (ok, _) = run(&["hub", "token", "show"]);
    assert!(!ok);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), new);
    let _ = std::fs::remove_dir_all(root);
}

/// K15/t-2913: the scripts' token is listed by where and when it was written, never by its value.
#[test]
fn the_scripts_token_is_listed_without_its_value() {
    let root = tmp("token-list");
    let run = |args: &[&str]| {
        let o = agora(&root, args)
            .arg("--hub-dir")
            .arg(&root)
            .output()
            .unwrap();
        (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
        )
    };
    let path = root.join("token");
    let value = "0123456789abcdef0123456789abcdef";
    std::fs::write(&path, value).unwrap();
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(UNIX_EPOCH + Duration::from_millis(1_700_000_000_000))
        .unwrap();
    drop(file);

    let (ok, out) = run(&["hub", "token", "list"]);
    assert!(ok, "{out}");
    assert!(out.contains(&path.display().to_string()), "{out}");
    assert!(out.contains("2023-11-14 22:13 UTC"), "{out}");
    assert!(!out.contains(value), "{out}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_hub_prints_its_ca_fingerprint_for_the_desktop_apps_first_use() {
    let root = tmp("fingerprint");
    let run = |args: &[&str]| {
        let o = agora(&root, args)
            .arg("--hub-dir")
            .arg(&root)
            .output()
            .unwrap();
        (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
        )
    };
    // No CA yet: a clear failure, not a made-up value.
    assert!(!run(&["hub", "fingerprint"]).0);
    let (cert, key) = (root.join("ca.pem"), root.join("ca.key"));
    let ca = agora_hub::ca::Ca::generate("hub CA").unwrap();
    std::fs::write(&cert, ca.cert_pem()).unwrap();
    std::fs::write(&key, ca.key_pem()).unwrap();
    let (ok, out) = run(&["hub", "fingerprint"]);
    assert!(ok, "{out}");
    let want = agora_desktop_tunnel::fingerprint(ca.cert_pem()).unwrap();
    assert!(out.contains(&want), "{out}");
    let _ = std::fs::remove_dir_all(root);
}

/// The first `XXXX-XXXX` code in a command's output (Fluent may wrap it in isolation marks).
fn code_in(text: &str) -> String {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find(|w| w.len() == 9 && w.as_bytes()[4] == b'-')
        .expect(text)
        .to_string()
}

/// t-5219 F2560: Agora's folder and the agents' worktrees are the person's only. A hub or node that makes the folder makes it 0700 (under
/// the common umask 022 it was 0755, and so were the worktrees: another user on the machine could list the folder and read a 0700
/// project's copy in an agent's worktree), and one an older version left open is closed at the next start.
#[cfg(unix)]
#[test]
fn agoras_folder_and_the_worktrees_are_the_persons_only() {
    use std::os::unix::fs::PermissionsExt;
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let root = tmp("ph");
    // Keep the node's home absent until it starts, while its manifests stay in this test's own folder.
    let manifests = root.join("host-manifests");
    fake_agent_bin::hide_installed_host(&root, &manifests);
    // Run under umask 022 as a login shell would have it, whatever the test runner's is.
    let under_022 = |home: &Path, args: &str| {
        let mut c = Command::new("sh");
        let line = if args == "node run" {
            "umask 022; exec \"$0\" node run --manifests \"$1\"".to_string()
        } else {
            format!("umask 022; exec \"$0\" {args}")
        };
        c.arg("-c")
            .arg(line)
            .arg(AGORA)
            .arg(&manifests)
            .env("AGORA_HOME", home)
            .env("AGORA_LANG", "en")
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        c
    };
    // A hub in its default place makes Agora's folder.
    let home = root.join("h");
    let mut hub = under_022(&home, "hub run --listen 127.0.0.1:0")
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(hub.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let _hub = Proc(hub);
    assert!(line.contains("running on"), "{line}");
    assert_eq!(mode(&home), 0o700, "a hub's Agora folder");

    // A node makes it, and its worktrees.
    let home = root.join("n");
    let node = under_022(&home, "node run").spawn().unwrap();
    let node = Proc(node);
    let end = Instant::now() + Duration::from_secs(15);
    while !home.join("node.sock").exists() {
        assert!(Instant::now() < end, "node did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(mode(&home), 0o700, "a node's Agora folder");
    assert_eq!(mode(&home.join("worktrees")), 0o700, "the worktrees");
    drop(node);

    // Left open by an older version: closed at the next start.
    std::fs::set_permissions(&home, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(
        home.join("worktrees"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let _node = Proc(under_022(&home, "node run").spawn().unwrap());
    let end = Instant::now() + Duration::from_secs(15);
    while mode(&home.join("worktrees")) != 0o700 {
        assert!(
            Instant::now() < end,
            "the worktrees stayed {:o}",
            mode(&home.join("worktrees"))
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        mode(&home),
        0o700,
        "an open Agora folder closed at the start"
    );
}

#[test]
fn the_hubs_first_snapshot_reaches_a_client_that_sends_a_command_at_once() {
    // Seen on main after #446: `agora tui` registers its device right after connecting, and the hub's first snapshot arrived while
    // that command waited for its answer; the wait dropped it, the hub never sends it again, and the console stayed at
    // "Connecting…". A client that asks something at once must still get the snapshot.
    use agora_tui::client::{sign_in, Hub, Session, Update};
    let root = tmp("first-snapshot");
    let (hub_dir, home) = (root.join("hub"), root.join("home"));
    std::fs::create_dir_all(&home).unwrap();
    let mut hub = agora(
        &home,
        &["hub", "run", "--listen", "127.0.0.1:0", "--hub-dir"],
    )
    .arg(&hub_dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut line = String::new();
    BufReader::new(hub.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let _hub = Proc(hub);
    let addr = line
        .split("running on ")
        .nth(1)
        .and_then(|r| r.split(". Its").next())
        .expect(&line)
        .trim()
        .to_string();
    let login = agora(&home, &["hub", "login", "--hub-dir"])
        .arg(&hub_dir)
        .output()
        .unwrap();
    let target = Hub {
        addr,
        ca_pem: std::fs::read_to_string(hub_dir.join("ca.pem")).unwrap(),
    };
    let token = sign_in(&target, &code_in(&String::from_utf8_lossy(&login.stdout))).unwrap();
    let mut session = Session::connect(&target, &token).unwrap();
    // A command right away, as the console's device registration is: its answer comes after the snapshot.
    let _ = session.list_devices();
    let end = std::time::Instant::now() + Duration::from_secs(10);
    let mut got = false;
    while !got && std::time::Instant::now() < end {
        got = matches!(
            session.next(Duration::from_millis(200)),
            Update::Snapshot(_)
        );
    }
    assert!(got, "the first snapshot was lost while the command waited");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn every_capability_a_node_advertises_is_one_the_real_hub_agrees_on() {
    // The real binaries on both ends: the hub's supported list (`hubcli.rs`) and the node's advertised list (`uplink_client.rs`)
    // must both name a capability, or the hub refuses every command that needs it (#378: `directory.list` was missing on the hub
    // side, and no test crossed the two lists). One command per capability goes through the hub; the node may refuse it for its
    // own reasons (no signature, no project), but the hub must not answer `protocol.capability_missing`.
    use agora_protocol::v1::{self, command_request::Command as Cmd};
    use agora_tui::client::{sign_in, Hub, Session};
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let root = tmp("capabilities");
    let (hub_dir, node_home) = (root.join("hub"), root.join("node"));
    std::fs::create_dir_all(&node_home).unwrap();
    let mut hub = agora(
        &node_home,
        &["hub", "run", "--listen", "127.0.0.1:0", "--hub-dir"],
    )
    .arg(&hub_dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut line = String::new();
    let mut out = BufReader::new(hub.stdout.take().unwrap());
    out.read_line(&mut line).unwrap();
    let _hub = Proc(hub);
    let addr = line
        .split("running on ")
        .nth(1)
        .and_then(|r| r.split(". Its").next())
        .expect(&line)
        .trim()
        .to_string();
    let port = addr.rsplit(':').next().unwrap().to_string();
    let text = agora(&node_home, &["hub", "code", "--hub-dir"])
        .arg(&hub_dir)
        .output()
        .unwrap();
    let code = code_in(&String::from_utf8_lossy(&text.stdout));
    let enrolled = agora(
        &node_home,
        &[
            "node",
            "enroll",
            "--hub",
            &format!("wss://localhost:{port}"),
            "--ca",
        ],
    )
    .arg(hub_dir.join("ca.pem"))
    .args(["--code", &code, "--id", "laptop"])
    .output()
    .unwrap();
    assert!(
        enrolled.status.success(),
        "{}",
        String::from_utf8_lossy(&enrolled.stderr)
    );
    let node = agora(&node_home, &["node", "run"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let _node = Proc(node);

    let login = agora(&node_home, &["hub", "login", "--hub-dir"])
        .arg(&hub_dir)
        .output()
        .unwrap();
    let target = Hub {
        addr: format!("127.0.0.1:{port}"),
        ca_pem: std::fs::read_to_string(hub_dir.join("ca.pem")).unwrap(),
    };
    let token = sign_in(&target, &code_in(&String::from_utf8_lossy(&login.stdout))).unwrap();
    let mut session = Session::connect(&target, &token).unwrap();
    let wait = Duration::from_secs(30);
    for (capability, command) in [
        (
            "workspace.directory",
            Cmd::DirectoryInspect(v1::DirectoryInspect::default()),
        ),
        (
            "workspace.directory",
            Cmd::AgentLaunch(v1::AgentLaunch::default()),
        ),
        (
            "workspace.directory",
            Cmd::WorkspaceQuery(v1::WorkspaceQuery::default()),
        ),
        (
            "directory.list",
            Cmd::DirectoryList(v1::DirectoryList::default()),
        ),
        // `board.join` is not here: only the hub sends it, never a client. `hubcli`'s
        // `the_hub_agrees_on_every_capability_a_node_offers` covers it and every other capability a node offers.
    ] {
        // Until the node has dialed in, the hub does not know it (`node.unknown`) or has it offline.
        let end = Instant::now() + Duration::from_secs(60);
        let answer = loop {
            let answer = session.command("laptop", command.clone(), wait).err();
            let waiting = matches!(answer.as_deref(), Some("node.unknown" | "node.offline"));
            if !waiting || Instant::now() > end {
                break answer;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        assert!(
            !matches!(answer.as_deref(), Some("node.unknown" | "node.offline")),
            "{capability}: the node never came online: {answer:?}"
        );
        // Anything else is the node's own answer (no signature, nothing to join), so the hub routed it.
        assert_ne!(
            answer.as_deref(),
            Some("protocol.capability_missing"),
            "{capability}: the hub and the node do not agree on it"
        );
    }
}

#[test]
fn the_screen_password_is_never_read_from_a_pipe_and_clearing_it_signs_out() {
    use agora_hub::password::ScreenPassword;
    let root = tmp("password");
    let run = |args: &[&str]| {
        let o = agora(&root, args)
            .arg("--hub-dir")
            .arg(&root)
            .stdin(Stdio::piped())
            .output()
            .unwrap();
        (
            o.status.code(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
        )
    };
    let (code, out) = run(&["password", "status"]);
    assert_eq!(code, Some(0));
    assert!(out.contains("No screen password"), "{out}");
    // Not a terminal: refused, nothing set.
    assert_eq!(run(&["password", "set"]).0, Some(2));
    assert!(!ScreenPassword::new(&SqliteStore::open(&root.join("hub.db")).unwrap()).is_set());

    // Runs on every system (Windows included, where the echo-less reader is only compiled): a pipe is refused, and clearing a
    // password ends every session.
    ScreenPassword::with_iterations(&SqliteStore::open(&root.join("hub.db")).unwrap(), 1_000)
        .set("open sesame 42")
        .unwrap();
    // A live session, to see it end when the password is cleared.
    let store = SqliteStore::open(&root.join("hub.db")).unwrap();
    let signin = agora_hub::signin::SignIn::new(
        &store,
        std::sync::Arc::new(agora_hub::enroll::Lockout::new()),
    );
    let now = agora_hub::server::now_ms();
    let token = signin
        .redeem(&signin.create_code(now).unwrap(), now)
        .unwrap();

    let (code, out) = run(&["password", "clear"]);
    assert_eq!(code, Some(0), "{out}");
    assert!(!ScreenPassword::new(&store).is_set());
    assert!(
        !signin.check(&token, agora_hub::server::now_ms()),
        "every session ends"
    );
    let rows = agora_hub::audit::Audit::new(&store)
        .list(0, None, 50)
        .unwrap();
    assert!(rows.iter().any(|r| r.action == "password_clear"));
}

/// Typing the password in a real terminal: nothing is echoed, Ctrl-C stops with 130. It drives a Unix pty; on Windows the reader is
/// compiled and the pipe refusal above is what runs.
#[cfg(unix)]
#[test]
fn the_screen_password_is_typed_twice_unseen_and_ctrl_c_stops_it() {
    use agora_hub::password::ScreenPassword;
    let root = tmp("password-pty");
    let run = |args: &[&str]| {
        let o = agora(&root, args)
            .arg("--hub-dir")
            .arg(&root)
            .stdin(Stdio::piped())
            .output()
            .unwrap();
        (
            o.status.code(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
        )
    };
    let store = SqliteStore::open(&root.join("hub.db")).unwrap();
    let signin = agora_hub::signin::SignIn::new(
        &store,
        std::sync::Arc::new(agora_hub::enroll::Lockout::new()),
    );
    let now = agora_hub::server::now_ms();
    let token = signin
        .redeem(&signin.create_code(now).unwrap(), now)
        .unwrap();
    let mut pty = agora_platform::spawn(&agora_platform::PtyConfig {
        argv: vec![
            AGORA.into(),
            "password".into(),
            "set".into(),
            "--hub-dir".into(),
            root.display().to_string(),
        ],
        cwd: None,
        env: vec![
            ("AGORA_HOME".into(), root.display().to_string()),
            ("AGORA_LANG".into(), "en".into()),
        ],
        cols: 120,
        rows: 30,
        limits: agora_platform::ProcessLimits::default(),
        sandbox: None,
        identity: None,
        env_remove: Vec::new(),
        pass: None,
        spawned: None,
    })
    .unwrap();
    let mut seen = String::new();
    let mut wait_for = |pty: &mut Box<dyn agora_platform::Pty>, text: &str| {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !seen.contains(text) {
            assert!(Instant::now() < deadline, "waited for {text:?}: {seen}");
            if let Ok(b) = pty.output().recv_timeout(Duration::from_millis(100)) {
                seen.push_str(&String::from_utf8_lossy(&b));
            }
        }
    };
    wait_for(&mut pty, "New screen password");
    pty.write_input(b"open sesame 42\r").unwrap();
    wait_for(&mut pty, "Type it again");
    pty.write_input(b"open sesame 42\r").unwrap();
    wait_for(&mut pty, "signed out.");
    assert!(pty.wait().unwrap().success(), "{seen}");
    // Ctrl-C while typing stops with 130 and changes nothing (the terminal is restored before it exits).
    let mut stop = agora_platform::spawn(&agora_platform::PtyConfig {
        argv: vec![
            AGORA.into(),
            "password".into(),
            "set".into(),
            "--hub-dir".into(),
            root.display().to_string(),
        ],
        cwd: None,
        env: vec![("AGORA_LANG".into(), "en".into())],
        cols: 120,
        rows: 30,
        limits: agora_platform::ProcessLimits::default(),
        sandbox: None,
        identity: None,
        env_remove: Vec::new(),
        pass: None,
        spawned: None,
    })
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut text = String::new();
    while !text.contains("New screen password") {
        assert!(Instant::now() < deadline, "{text}");
        if let Ok(b) = stop.output().recv_timeout(Duration::from_millis(100)) {
            text.push_str(&String::from_utf8_lossy(&b));
        }
    }
    stop.write_input(b"half\x03").unwrap();
    assert_eq!(stop.wait().unwrap().code, Some(130), "{text}");
    assert!(
        !seen.contains("open sesame"),
        "the password is never shown: {seen}"
    );
    let password = ScreenPassword::new(&store);
    assert!(password.verify("open sesame 42"));
    assert!(
        !signin.check(&token, agora_hub::server::now_ms()),
        "every session ends"
    );
    assert!(run(&["password", "status"])
        .1
        .contains("A screen password is set"));
}

/// Appends to `file` (made if missing, with its folder): where a test keeps a process's output to print when it fails.
fn log_to(file: &Path) -> std::fs::File {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .unwrap()
}

/// Prints the files (the hub's and the node's output) when the test fails: why a node did not connect is in them (#957).
struct ShowOnFailure(Vec<PathBuf>);

impl Drop for ShowOnFailure {
    fn drop(&mut self) {
        if std::thread::panicking() {
            for f in &self.0 {
                let text = std::fs::read_to_string(f).unwrap_or_default();
                eprintln!("--- {}:\n{text}", f.display());
            }
        }
    }
}

/// Starts `agora hub run` on `listen` over `hub_dir`; returns the process and the address it says it runs on. Everything the hub
/// prints is appended to `<hub_dir>.log`.
fn start_hub(home: &Path, hub_dir: &Path, listen: &str) -> (Child, String) {
    use std::io::Write;
    let log = hub_dir.with_extension("log");
    let mut hub = agora(home, &["hub", "run", "--listen", listen, "--hub-dir"])
        .arg(hub_dir)
        .stdout(Stdio::piped())
        .stderr(log_to(&log))
        .spawn()
        .unwrap();
    let mut line = String::new();
    let mut out = BufReader::new(hub.stdout.take().unwrap());
    out.read_line(&mut line).unwrap();
    let mut keep = log_to(&log);
    let _ = keep.write_all(line.as_bytes());
    // Keep reading what the hub prints so it never blocks on a full pipe.
    std::thread::spawn(move || std::io::copy(&mut out, &mut keep));
    let addr = line
        .split("running on ")
        .nth(1)
        .and_then(|r| r.split(". Its").next())
        .expect(&line)
        .trim()
        .to_string();
    (hub, addr)
}

/// What a signed-in window is shown first: the hub's snapshot.
fn first_snapshot(home: &Path, hub_dir: &Path, addr: &str) -> agora_protocol::v1::Snapshot {
    use agora_tui::client::{sign_in, Hub, Session, Update};
    let login = agora(home, &["hub", "login", "--hub-dir"])
        .arg(hub_dir)
        .output()
        .unwrap();
    let target = Hub {
        addr: addr.to_string(),
        ca_pem: std::fs::read_to_string(hub_dir.join("ca.pem")).unwrap(),
    };
    let token = sign_in(&target, &code_in(&String::from_utf8_lossy(&login.stdout))).unwrap();
    let mut session = Session::connect(&target, &token).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if let Update::Snapshot(s) = session.next(Duration::from_millis(200)) {
            return *s;
        }
    }
    panic!("no snapshot from the hub at {addr}");
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

#[test]
fn a_machine_that_has_not_come_back_after_the_hub_is_killed_is_shown_offline() {
    // Seen on the maintainer's hub (ADR-0070, #467): the view is rebuilt from the log, so a machine whose connection was open
    // when the hub was killed (no end of it was ever recorded) stayed online after the hub started again, until it redialled,
    // or forever when it never did. Presence is about live connections, and a hub that has just started has none.
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let root = tmp("presence-at-open");
    let (hub_dir, home, node_home) = (root.join("hub"), root.join("home"), root.join("node"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&node_home).unwrap();
    // Dropped last, after the processes: on a failure the hub's and the node's whole output is printed.
    let _show = ShowOnFailure(vec![root.join("hub.log"), root.join("node.log")]);

    let (hub, addr) = start_hub(&home, &hub_dir, "127.0.0.1:0");
    let mut hub = Proc(hub);
    let port = addr.rsplit(':').next().unwrap().to_string();
    let out = agora(&home, &["hub", "code", "--hub-dir"])
        .arg(&hub_dir)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let code = text
        .split("Enrollment code: ")
        .nth(1)
        .and_then(|r| r.split(' ').next())
        .expect(&text)
        .to_string();
    let out = agora(
        &node_home,
        &[
            "node",
            "enroll",
            "--hub",
            &format!("wss://localhost:{port}"),
            "--ca",
        ],
    )
    .arg(hub_dir.join("ca.pem"))
    .args(["--code", &code, "--id", "laptop"])
    .output()
    .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let node = agora(&node_home, &["node", "run"])
        .stdout(log_to(&root.join("node.log")))
        .stderr(log_to(&root.join("node.log")))
        .spawn()
        .unwrap();
    let mut node = Proc(node);
    let online = |s: &agora_protocol::v1::Snapshot| {
        s.nodes
            .iter()
            .find(|n| n.node_id == "laptop")
            .map(|n| (n.online, n.last_event_ms))
    };
    let end = Instant::now() + Duration::from_secs(30);
    while online(&first_snapshot(&home, &hub_dir, &addr)).map(|o| o.0) != Some(true) {
        assert!(Instant::now() < end, "the node never came online");
        std::thread::sleep(Duration::from_millis(200));
    }

    // The hub is killed (SIGKILL on Unix, this exact process): it records nothing about the node's connection.
    hub.0.kill().unwrap();
    hub.0.wait().unwrap();
    let killed_at = now_ms();
    // It starts again on the same directory, on another port, so the node cannot redial it: the machine is shown offline, with
    // "last seen" from before the kill, not the restart.
    let (again, other) = start_hub(&home, &hub_dir, "127.0.0.1:0");
    let mut again = Proc(again);
    assert_ne!(other, addr);
    // #508: the restarted hub rewrites its `listen` file; only `agora tui --hub-dir` reads it, never the node (it dials the
    // address it enrolled with), so the node stays unable to reach this hub.
    let listen = || {
        std::fs::read_to_string(hub_dir.join("listen"))
            .unwrap()
            .trim()
            .to_string()
    };
    assert_eq!(listen(), other);
    let (up, seen) = online(&first_snapshot(&home, &hub_dir, &other)).unwrap();
    assert!(!up, "a machine that has not come back is shown offline");
    assert!(
        seen > 0 && seen <= killed_at,
        "last seen {seen} vs killed at {killed_at}"
    );

    // Killed again and started where the node dials: it comes back online by itself.
    again.0.kill().unwrap();
    again.0.wait().unwrap();
    let (back, addr) = start_hub(&home, &hub_dir, &format!("127.0.0.1:{port}"));
    let back = Proc(back);
    assert_eq!(listen(), addr);
    let end = Instant::now() + Duration::from_secs(30);
    while online(&first_snapshot(&home, &hub_dir, &addr)).map(|o| o.0) != Some(true) {
        assert!(Instant::now() < end, "the node never came back online");
        std::thread::sleep(Duration::from_millis(200));
    }

    // The hub's log tells a machine that stopped from one that was cut off, and names no page of the TLS library's manual.
    // (`terminate_process` asks on Unix; on Windows it ends the process, which is the second case.)
    let hub_says = |what: &str| {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            let log = std::fs::read_to_string(root.join("hub.log")).unwrap_or_default();
            if log.contains(what) {
                return assert!(!log.contains("https://docs.rs"), "{log}");
            }
            assert!(Instant::now() < end, "no {what:?} in the hub's log:\n{log}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    if cfg!(unix) {
        let closed = "node link closed: laptop, by the machine itself";
        let start_again = || {
            let again = agora(&node_home, &["node", "run"])
                .stdout(log_to(&root.join("node.log")))
                .stderr(log_to(&root.join("node.log")))
                .spawn()
                .unwrap();
            let again = Proc(again);
            let end = Instant::now() + Duration::from_secs(30);
            while online(&first_snapshot(&home, &hub_dir, &addr)).map(|o| o.0) != Some(true) {
                assert!(
                    Instant::now() < end,
                    "the node started again never came online"
                );
                std::thread::sleep(Duration::from_millis(200));
            }
            again
        };
        agora_platform::terminate_process(node.0.id()).unwrap();
        node.0.wait().unwrap();
        hub_says(closed);
        assert!(!online(&first_snapshot(&home, &hub_dir, &addr)).unwrap().0);
        node = start_again();

        // A hub that has gone silent (stopped where it stands) does not hold the node's end: the wait for its link is bounded.
        let signal = |what: &str| {
            let pid = back.0.id().to_string();
            assert!(Command::new("kill")
                .args([what, &pid])
                .status()
                .unwrap()
                .success());
        };
        signal("-STOP");
        let asked = Instant::now();
        agora_platform::terminate_process(node.0.id()).unwrap();
        node.0.wait().unwrap();
        let took = asked.elapsed();
        signal("-CONT");
        assert!(
            took < Duration::from_secs(4),
            "the node's end waited {took:?} for a silent hub"
        );
        node = start_again();
    }
    node.0.kill().unwrap();
    node.0.wait().unwrap();
    hub_says("node link ended: laptop connection: ");
    drop(back);
}

/// `agora tui --hub-dir DIR` on the hub's machine, without `--hub` and without `machine.toml`: it dials the port the hub in that
/// folder really listens on, not the default 7443 (found on the maintainer's hub, which runs on a port of its own).
#[test]
fn the_console_with_only_the_hub_folder_dials_the_hubs_real_port() {
    let root = tmp("tui-port");
    let (hub_dir, home) = (root.join("hub"), root.join("home"));
    std::fs::create_dir_all(&home).unwrap();
    let mut hub = agora(
        &home,
        &["hub", "run", "--listen", "127.0.0.1:0", "--hub-dir"],
    )
    .arg(&hub_dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut line = String::new();
    let mut out = BufReader::new(hub.stdout.take().unwrap());
    out.read_line(&mut line).unwrap();
    let _hub = Proc(hub);
    let addr = line
        .split("running on ")
        .nth(1)
        .and_then(|r| r.split(". Its").next())
        .expect(&line)
        .trim()
        .to_string();
    assert_ne!(
        addr, "127.0.0.1:7443",
        "the test needs a port other than the default"
    );

    let mut tui = agora(&home, &["tui", "--hub-dir"])
        .arg(&hub_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut err = BufReader::new(tui.stderr.take().unwrap());
    let _tui = Proc(tui);
    let mut first = String::new();
    err.read_line(&mut first).unwrap();
    assert!(first.contains(&format!("Connecting to {addr}")), "{first}");
}

/// ADR-0073 from the command line: a machine the hub has not seen for days is listed as old; `forget --old --yes` has the running
/// hub forget it, and it is listed no more.
#[test]
fn an_old_machine_is_listed_as_old_and_forgotten_through_the_running_hub() {
    use agora_hub::store::EventStore;
    use agora_protocol::v1::{event::Body, Event, NodeOnline};
    use prost::Message;
    let root = tmp("machines");
    let (hub_dir, home) = (root.join("hub"), root.join("home"));
    std::fs::create_dir_all(&hub_dir).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    {
        // A machine last heard from in 2020.
        let store = SqliteStore::open(&hub_dir.join("hub.db")).unwrap();
        let ev = Event {
            producer_id: "old-box".into(),
            seq: 1,
            at_ms: 1_600_000_000_000,
            body: Some(Body::NodeOnline(NodeOnline {
                node_id: "old-box".into(),
                ..Default::default()
            })),
        };
        store
            .append("old-box", 1, ev.at_ms, &ev.encode_to_vec())
            .unwrap();
    }
    let mut hub = agora(
        &home,
        &["hub", "run", "--listen", "127.0.0.1:0", "--hub-dir"],
    )
    .arg(&hub_dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut line = String::new();
    let mut out = BufReader::new(hub.stdout.take().unwrap());
    out.read_line(&mut line).unwrap();
    let _hub = Proc(hub);
    let run = |args: &[&str]| {
        let o = agora(&home, args)
            .arg("--hub-dir")
            .arg(&hub_dir)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr),
        )
    };
    let (ok, listed) = run(&["hub", "machines"]);
    assert!(ok, "{listed}");
    assert!(
        listed.contains("old-box · old, last seen 2020-"),
        "{listed}"
    );
    // Without a terminal to answer and without --yes, nothing is forgotten.
    let (_, asked) = run(&["hub", "machines", "forget", "--old"]);
    assert!(asked.contains("Nothing was forgotten"), "{asked}");
    let (ok, forgot) = run(&["hub", "machines", "forget", "--old", "--yes"]);
    assert!(ok, "{forgot}");
    assert!(forgot.contains("old-box is forgotten"), "{forgot}");
    let (_, after) = run(&["hub", "machines"]);
    assert!(after.contains("Your Agora shows no machine"), "{after}");
}

/// On a machine that only runs a node there is no hub folder: `agora hub machines` and the other commands that read a running hub's
/// files say so, instead of "unable to open database file". The ones that create the hub folder themselves are untouched.
#[test]
fn a_hub_command_on_a_machine_without_a_hub_says_so() {
    let home = tmp("not-here");
    for cmd in ["fingerprint", "audit", "devices", "machines"] {
        let out = agora(&home, &["hub", cmd]).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{cmd}: {err}");
        assert!(
            err.contains("This machine does not run your Agora"),
            "{cmd}: {err}"
        );
        assert!(!err.contains("database"), "{cmd}: {err}");
        assert!(!home.join("hub").exists(), "{cmd} made a hub folder");
    }
    // `hub login` is not read-only (it makes the folder and a sign-in code), so it is not guarded and works as before.
    let fresh = tmp("not-here-login");
    let out = agora(&fresh, &["hub", "login"]).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(fresh.join("hub").is_dir());
    let _ = std::fs::remove_dir_all(&fresh);
    // `hub code` still makes the folder and a code before the hub's first start, as before.
    let out = agora(&home, &["hub", "code"]).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(home.join("hub").is_dir());
    // With a hub folder, the commands run as before (an empty hub has no machines to list).
    let out = agora(&home, &["hub", "machines"]).output().unwrap();
    assert!(!String::from_utf8_lossy(&out.stderr).contains("does not run your Agora"));
    let _ = std::fs::remove_dir_all(&home);
}

/// Without a hub folder `hub user list` says so and makes none, as `hub token list` does; `hub user add` still makes it. A wrong word
/// after `hub token` is a wrong command line whether there is a hub or not.
#[test]
fn a_hub_list_without_a_hub_makes_no_folder_and_a_wrong_word_is_told_first() {
    let home = tmp("list-not-here");
    let run = |args: &[&str]| {
        let out = agora(&home, args).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr).into_owned();
        (out.status.code(), err)
    };
    let token = run(&["hub", "token", "list"]);
    assert_eq!(token.0, Some(1), "{}", token.1);
    assert!(token.1.contains("This machine does not run your Agora"));
    assert_eq!(run(&["hub", "token"]), token);
    assert_eq!(run(&["hub", "token", "rotate"]), token);
    assert_eq!(run(&["hub", "user", "list"]), token);
    let (code, err) = run(&["hub", "token", "bogus"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(!err.contains("does not run your Agora"), "{err}");
    assert!(!home.join("hub").exists());
    let (code, err) = run(&["hub", "user", "add", "Ada"]);
    assert_eq!(code, Some(0), "{err}");
    assert!(home.join("hub").is_dir());
    assert_eq!(run(&["hub", "user", "list"]).0, Some(0));
    assert_eq!(run(&["hub", "token", "bogus"]).0, Some(2));
}

/// ADR-0076: a metrics token is made, listed without being shown, and revoked from the command line.
#[test]
fn a_metrics_token_is_made_listed_and_revoked_from_the_command_line() {
    let root = tmp("metrics-token");
    let hub = root.join("hub");
    let run = |args: &[&str]| {
        let mut full = vec!["hub", "metrics-token"];
        full.extend_from_slice(args);
        full.extend(["--hub-dir", hub.to_str().unwrap()]);
        agora(&root, &full).output().unwrap()
    };
    // A wrong command line makes nothing, not even the hub folder.
    assert_eq!(run(&["frob"]).status.code(), Some(2));
    assert_eq!(run(&["list", "--expires", "3"]).status.code(), Some(2));
    assert_eq!(
        run(&["create", "prom", "--expires", "0"]).status.code(),
        Some(2)
    );
    assert!(!hub.exists());
    let out = run(&["create", "prom", "--expires", "30"]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let token = text
        .split_whitespace()
        .find(|w| w.starts_with("agm_"))
        .unwrap()
        .trim_end_matches(':')
        .to_string();
    assert_eq!(token.len(), 4 + 64, "{text}");
    assert_eq!(run(&["create", "prom"]).status.code(), Some(1));
    let listed = String::from_utf8(run(&["list"]).stdout).unwrap();
    assert!(
        listed.contains("prom") && !listed.contains(&token[4..]),
        "{listed}"
    );
    assert!(!listed.contains("expires never"), "{listed}");
    assert!(run(&["revoke", "prom"]).status.success());
    assert_eq!(run(&["revoke", "prom"]).status.code(), Some(1));
    assert!(String::from_utf8(run(&["list"]).stdout)
        .unwrap()
        .contains("revoked"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn broadcast_from_stdin_reports_counts_on_an_empty_private_hub() {
    use std::io::Write;
    let root = tmp("broadcast");
    let (dir, home) = (root.join("hub"), root.join("home"));
    std::fs::create_dir_all(&home).unwrap();
    let (hub, _) = start_hub(&home, &dir, "127.0.0.1:0");
    let _hub = Proc(hub);
    let mut child = agora(
        &home,
        &[
            "hub",
            "broadcast",
            "--machine",
            "n1",
            "--machine",
            "n2",
            "--kind",
            "codex",
            "--keep",
            "5m",
            "--hub-dir",
        ],
    )
    .arg(&dir)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all("Örnek mesaj\n".as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let line = String::from_utf8(output.stdout).unwrap();
    assert!(
        line.contains("0 agents") && line.contains("0 machines"),
        "{line}"
    );
    assert!(!line.contains("Örnek mesaj"));
}

#[test]
fn broadcast_rejects_bad_input_before_connecting() {
    let root = tmp("broadcast-invalid");
    for args in [
        vec!["--keep", "4m", "hello"],
        vec!["--machine", "--wake", "hello"],
        vec!["   "],
        vec!["--kind", "k", "a", "b"],
    ] {
        let out = agora(&root, &["hub", "broadcast"])
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
    }
}

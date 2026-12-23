//! t-6158: a terminal on another machine signs in with a code to a hub that has a screen password (ADR-0067). The hub asks such a
//! client for the password (`passwordRequired`), the right one with a code gives a session, a wrong one is refused in the same words
//! as a wrong code, and once the address is locked out the hub says how long for (`Retry-After`). `agora tui --code` with no terminal
//! to read the password from sends nothing, so no try is spent. The client dials the machine's own LAN address: from loopback the hub
//! counts it as its own machine, where no password is asked.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

use agora_tui::client::{password_required, sign_in_with, Hub, SignInError};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");
const PASSWORD: &str = "a long enough screen password";

fn agora(home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(AGORA);
    c.args(args)
        .env("AGORA_HOME", home)
        .env("AGORA_LANG", "en")
        .stdin(Stdio::null());
    c
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// The machine's real, non-loopback, usable IPv4 address, when it has one (as `pair_node.rs`).
fn lan_address() -> Option<std::net::Ipv4Addr> {
    agora_platform::interface_addresses()
        .ok()?
        .into_iter()
        .filter(|a| a.up && !a.loopback)
        .find_map(|a| match a.ip {
            std::net::IpAddr::V4(v) if !v.is_link_local() && !v.is_unspecified() => Some(v),
            _ => None,
        })
}

fn code_in(text: &str) -> String {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find(|w| w.len() == 9 && w.as_bytes()[4] == b'-')
        .expect(text)
        .to_string()
}

fn new_code(home: &Path, hub_dir: &Path) -> String {
    let out = agora(home, &["hub", "login", "--hub-dir"])
        .arg(hub_dir)
        .output()
        .unwrap();
    code_in(&String::from_utf8_lossy(&out.stdout))
}

/// The outcomes of the hub's `sign_in` audit rows, oldest first.
fn sign_ins(hub_dir: &Path) -> Vec<String> {
    let conn = rusqlite::Connection::open(hub_dir.join("hub.db")).unwrap();
    let mut q = conn
        .prepare("SELECT outcome FROM audit WHERE action = 'sign_in' ORDER BY id")
        .unwrap();
    q.query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

struct Running(std::process::Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_terminal_elsewhere_signs_in_with_a_code_and_the_screen_password() {
    let Some(lan) = lan_address() else {
        println!(
            "skipped: this machine has no up, non-loopback, non-link-local IPv4 address to dial"
        );
        return;
    };
    let root = std::env::temp_dir().join(format!("agora-tui-pw-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, hub_dir, away) = (root.join("home"), root.join("hub"), root.join("away"));
    for d in [&home, &hub_dir, &away] {
        std::fs::create_dir_all(d).unwrap();
    }
    {
        let hub = agora_hub::hub::Hub::open(
            agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap(),
        )
        .unwrap();
        agora_hub::password::ScreenPassword::with_iterations(hub.store(), 1)
            .set(PASSWORD)
            .unwrap();
    }
    let port = free_port();
    let lan_name = lan.to_string();
    let mut child = agora(
        &home,
        &[
            "hub",
            "run",
            "--listen",
            &format!("0.0.0.0:{port}"),
            "--name",
            &lan_name,
            "--hub-dir",
        ],
    )
    .arg(&hub_dir)
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let _hub_process = Running(child);
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.contains("running on"), "{line}");
    std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
    let ca = hub_dir.join("ca.pem");
    let hub = Hub {
        addr: format!("{lan}:{port}"),
        ca_pem: std::fs::read_to_string(&ca).unwrap(),
    };

    // From another machine the hub asks for its screen password.
    assert_eq!(password_required(&hub), Ok(true));

    // `agora tui --code` with no terminal to type the password in: refused before anything is sent, so no try is spent.
    let code = new_code(&home, &hub_dir);
    let tui = agora(&away, &["tui", "--hub", &hub.addr, "--code", &code, "--ca"])
        .arg(&ca)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&tui.stderr);
    assert_eq!(tui.status.code(), Some(2), "{said}");
    assert!(said.contains("screen password"), "{said}");
    assert!(said.contains("nothing was sent"), "{said}");
    assert!(sign_ins(&hub_dir).is_empty(), "no try was spent");

    // The code alone, as the terminal sent it before (t-6158): refused, as a wrong password.
    assert_eq!(sign_in_with(&hub, &code, None), Err(SignInError::Refused));
    assert_eq!(sign_ins(&hub_dir), ["signin.wrong_password"]);
    // The right password with that same code: it was never spent, and the sign-in gives a session.
    let token = sign_in_with(&hub, &code, Some(PASSWORD)).expect("a session");
    assert!(!token.is_empty());
    assert_eq!(sign_ins(&hub_dir).last().map(String::as_str), Some("ok"));

    // A wrong password with a good code: refused in the same words as a wrong code, and the code is not spent.
    let code = new_code(&home, &hub_dir);
    assert_eq!(
        sign_in_with(&hub, &code, Some("not the screen password")),
        Err(SignInError::Refused)
    );
    assert_eq!(
        sign_ins(&hub_dir).last().map(String::as_str),
        Some("signin.wrong_password")
    );
    // Wrong tries until the address is locked out; the hub then says how long the lockout lasts (the first is a minute), and even
    // the right password is refused until it ends.
    let mut locked = None;
    for _ in 0..agora_hub::password::ADDRESS_FREE_FAILURES {
        match sign_in_with(&hub, &code, Some("not the screen password")) {
            Err(SignInError::Refused) => {}
            Err(SignInError::TooMany { wait_s }) => {
                locked = Some(wait_s);
                break;
            }
            other => panic!("{other:?}"),
        }
    }
    let locked = locked.unwrap_or_else(|| match sign_in_with(&hub, &code, Some(PASSWORD)) {
        Err(SignInError::TooMany { wait_s }) => wait_s,
        other => panic!("{other:?}"),
    });
    let first = agora_hub::password::FIRST_LOCKOUT_MS / 1000;
    assert!(
        locked.is_some_and(|s| (1..=first).contains(&s)),
        "{locked:?}"
    );
    assert_eq!(
        sign_ins(&hub_dir).last().map(String::as_str),
        Some("signin.locked_out")
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn signing_out_elsewhere_ends_a_terminal_session_but_an_outage_does_not_refuse_it() {
    use agora_tui::client::{ClientError, Session};
    let root = std::env::temp_dir().join(format!("agora-tui-signout-{}", std::process::id()));
    let (home, dir) = (root.join("home"), root.join("hub"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let addr = format!("127.0.0.1:{}", free_port());
    let mut child = agora(&home, &["hub", "run", "--listen", &addr, "--hub-dir"])
        .arg(&dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let running = Running(child);
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.contains("running on"));
    std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
    let hub = Hub {
        addr,
        ca_pem: std::fs::read_to_string(dir.join("ca.pem")).unwrap(),
    };
    let token = sign_in_with(&hub, &new_code(&home, &dir), None).unwrap();
    assert!(Session::connect_terminal(&hub, &token).is_ok());
    {
        let store = agora_hub::store::SqliteStore::open(&dir.join("hub.db")).unwrap();
        let signin = agora_hub::signin::SignIn::new(
            &store,
            std::sync::Arc::new(agora_hub::enroll::Lockout::new()),
        );
        assert_eq!(signin.revoke_all().unwrap(), 1);
    }
    assert!(matches!(
        Session::connect_terminal(&hub, &token),
        Err(ClientError::Refused)
    ));
    if agora_platform::PTY_SUPPORTED {
        let mut client = agora_platform::spawn(&agora_platform::PtyConfig {
            argv: [AGORA, "tui", "--hub", &hub.addr, "--hub-dir"]
                .iter()
                .map(ToString::to_string)
                .chain([dir.display().to_string()])
                .collect(),
            cwd: None,
            env: vec![
                ("AGORA_HOME".into(), home.display().to_string()),
                ("AGORA_LANG".into(), "en".into()),
            ],
            cols: 120,
            rows: 30,
            limits: agora_platform::ProcessLimits::default(),
            sandbox: None,
            identity: None,
            env_remove: vec![],
            pass: None,
            spawned: None,
        })
        .unwrap();
        let mut bytes = Vec::new();
        let start = std::time::Instant::now();
        let mut ended = false;
        loop {
            bytes.extend(client.output().try_iter().flatten());
            if !ended
                && home.join("tui-device.p8").exists()
                && String::from_utf8_lossy(&bytes).contains("Ctrl")
            {
                let store = agora_hub::store::SqliteStore::open(&dir.join("hub.db")).unwrap();
                let signin = agora_hub::signin::SignIn::new(
                    &store,
                    std::sync::Arc::new(agora_hub::enroll::Lockout::new()),
                );
                assert_eq!(signin.revoke_all().unwrap(), 1);
                ended = true;
            }
            if let Some(status) = client.try_wait().unwrap() {
                assert_eq!(status.code, Some(1));
                break;
            }
            assert!(
                start.elapsed().as_secs() < 30,
                "the local client should leave after sign-out"
            );
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        bytes.extend(client.output().try_iter().flatten());
        let shown = String::from_utf8_lossy(&bytes);
        let (before, after) = shown
            .rsplit_once("\x1b[?1049l")
            .expect("left the alternate screen");
        assert!(ended && before.contains("\x1b[?25h") && before.contains("\x1b[?2004l"));
        assert!(after.contains("You were signed out") && after.contains("agora tui"));
    }
    drop(running);
    assert!(matches!(
        Session::connect_terminal(&hub, &token),
        Err(ClientError::Unreachable | ClientError::NoRoute)
    ));
    let _ = std::fs::remove_dir_all(root);
}

/// t-13879: what the start says of the person's own files (a keybindings file that cannot be used) is read once the hub has answered:
/// "Connecting" was written over it, and the default keys were in force without a word.
#[test]
fn a_keybindings_file_that_cannot_be_used_is_said_after_the_connection() {
    if !agora_platform::PTY_SUPPORTED {
        return;
    }
    let root = std::env::temp_dir().join(format!("agora-tui-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (home, dir) = (root.join("home"), root.join("hub"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join("keybindings.json"),
        r#"{ "version": 1, "bindings": [{ "command": "layout.maximise", "keys": ["ctrl+g z"] }] }"#,
    )
    .unwrap();
    let addr = format!("127.0.0.1:{}", free_port());
    let mut child = agora(&home, &["hub", "run", "--listen", &addr, "--hub-dir"])
        .arg(&dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let running = Running(child);
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.contains("running on"));
    std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));
    let mut client = agora_platform::spawn(&agora_platform::PtyConfig {
        argv: [AGORA, "tui", "--hub", &addr, "--hub-dir"]
            .iter()
            .map(ToString::to_string)
            .chain([dir.display().to_string()])
            .collect(),
        cwd: None,
        env: vec![
            ("AGORA_HOME".into(), home.display().to_string()),
            ("AGORA_LANG".into(), "en".into()),
        ],
        cols: 200,
        rows: 40,
        limits: agora_platform::ProcessLimits::default(),
        sandbox: None,
        identity: None,
        env_remove: vec![],
        pass: None,
        spawned: None,
    })
    .unwrap();
    let mut shown = String::new();
    let start = std::time::Instant::now();
    while !shown.contains("layout.maximise") && start.elapsed().as_secs() < 30 {
        if let Ok(b) = client
            .output()
            .recv_timeout(std::time::Duration::from_millis(100))
        {
            shown.push_str(&String::from_utf8_lossy(&b));
        }
    }
    let _ = client.write_input(b"\x03");
    drop(client);
    drop(running);
    let _ = std::fs::remove_dir_all(root);
    assert!(
        shown.contains("layout.maximise"),
        "the notice was never drawn: {shown}"
    );
}

//! F518222, the terminal client over a lost link, with real processes: a hub, a machine with an agent that writes down every byte it is
//! typed, and `agora tui` in a terminal of its own, its link through a relay the test cuts. What is typed while the link is away never
//! reaches the agent, a paste over the edge included; the client says so; and it can be left meanwhile.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agora_vt::Terminal;

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

struct Proc(Child);

impl Drop for Proc {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A TCP relay that, while down, ends the old connection and holds the next one before forwarding it.
struct Link {
    addr: SocketAddr,
    down: Arc<AtomicBool>,
    waiting: Arc<AtomicBool>,
    /// Bytes to the client since the start: whether a link carries something.
    carried: Arc<AtomicU64>,
}

fn link(to: SocketAddr) -> Link {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let down = Arc::new(AtomicBool::new(false));
    let waiting = Arc::new(AtomicBool::new(false));
    let pending = Arc::clone(&waiting);
    let carried = Arc::new(AtomicU64::new(0));
    let (d, n) = (Arc::clone(&down), Arc::clone(&carried));
    std::thread::spawn(move || {
        for inbound in l.incoming().flatten() {
            if d.load(SeqCst) {
                pending.store(true, SeqCst);
                wait("permission to forward the reconnect", || !d.load(SeqCst));
                pending.store(false, SeqCst);
            }
            let Ok(outbound) = TcpStream::connect(to) else {
                continue;
            };
            let back = (outbound.try_clone().unwrap(), inbound.try_clone().unwrap());
            for (from, into, count) in [(inbound, outbound, false), (back.0, back.1, true)] {
                let (d, n) = (Arc::clone(&d), Arc::clone(&n));
                std::thread::spawn(move || pump(from, into, &d, count.then_some(&*n)));
            }
        }
    });
    Link {
        addr,
        down,
        waiting,
        carried,
    }
}

fn pump(mut from: TcpStream, mut into: TcpStream, down: &AtomicBool, count: Option<&AtomicU64>) {
    from.set_read_timeout(Some(Duration::from_millis(10)))
        .unwrap();
    let mut buf = [0u8; 16 * 1024];
    while !down.load(SeqCst) {
        match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) if into.write_all(&buf[..n]).is_ok() => {
                if let Some(c) = count {
                    c.fetch_add(n as u64, SeqCst);
                }
            }
            Ok(_) => break,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => break,
        }
    }
    let _ = from.shutdown(std::net::Shutdown::Both);
    let _ = into.shutdown(std::net::Shutdown::Both);
}

fn agora(home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(AGORA);
    c.args(args)
        .env("AGORA_HOME", home)
        .env("AGORA_LANG", "en")
        .stdin(Stdio::null());
    c
}

fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(40);
    while !ok() {
        assert!(Instant::now() < end, "{what} did not happen");
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// `agora tui` in a terminal, and what its screen shows.
struct Client {
    pty: Box<dyn agora_platform::Pty>,
    screen: agora_vt::AlacrittyTerminal,
}

impl Client {
    fn shows(&mut self, text: &str) -> bool {
        while let Ok(b) = self.pty.output().try_recv() {
            self.screen.feed(&b);
        }
        self.text().contains(text)
    }

    /// The screen's rows, one after the other with single spaces, so words wrapped over two rows are found.
    fn text(&self) -> String {
        let size = self.screen.size();
        let mut all = String::new();
        for r in 0..size.rows {
            all.extend((0..size.cols).filter_map(|c| Some(self.screen.cell(r, c)?.ch)));
            all.push(' ');
        }
        let bare: String = all
            .chars()
            .map(|c| {
                if ('\u{2500}'..='\u{259f}').contains(&c) {
                    ' '
                } else {
                    c
                }
            })
            .collect();
        bare.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn until_shows(&mut self, text: &str) {
        let end = Instant::now() + Duration::from_secs(40);
        while !self.shows(text) {
            assert!(
                Instant::now() < end,
                "never showed {text:?}: {}",
                self.text()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn types(&mut self, bytes: &[u8]) {
        self.pty.write_input(bytes).unwrap();
    }
}

#[test]
fn what_is_typed_while_the_link_is_away_never_reaches_the_agent_and_the_client_says_so() {
    if !agora_platform::LOCAL_SOCKETS_SUPPORTED || !agora_platform::PTY_SUPPORTED {
        return;
    }
    assert!(
        paste_across_reconnect(1) || paste_across_reconnect(2),
        "test missed the paste window twice"
    );
}

// Only a missed deadline gets a fresh client and paste. A failed assertion is never retried.
fn paste_across_reconnect(attempt: u8) -> bool {
    let root =
        Dir(std::env::temp_dir().join(format!("agora-lost-{}-{attempt}", std::process::id())));
    let _ = std::fs::remove_dir_all(&root.0);
    let (home, hub_dir, repo) = (root.0.join("h"), root.0.join("hub"), root.0.join("demo"));
    let got = root.0.join("got");
    for d in [&home.join("manifests"), &hub_dir, &repo] {
        std::fs::create_dir_all(d).unwrap();
    }
    fake_agent_bin::hide_installed_host(&root.0, &home.join("manifests"));
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["commit", "-q", "--allow-empty", "-m", "init"],
    ] {
        let who = ["user.name=t", "user.email=t@example.com"];
        assert!(Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(who.iter().flat_map(|c| ["-c", c]))
            .args(args)
            .status()
            .unwrap()
            .success());
    }
    std::fs::write(
        home.join("manifests/recorder.toml"),
        format!(
            "kind = \"recorder\"\ndisplay_name = \"Recorder\"\nversion = \"1\"\nmin_engine = 1\n[process]\n\
             launch = [\"sh\", \"-c\", \"stty raw -echo; printf RECORDING; exec cat > '{}'\"]\n",
            got.display()
        ),
    )
    .unwrap();

    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut hub = Proc(
        agora(
            &home,
            &["hub", "run", "--listen", &port.to_string(), "--hub-dir"],
        )
        .arg(&hub_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap(),
    );
    let mut out = BufReader::new(hub.0.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.contains("running on"), "{line}");
    std::thread::spawn(move || std::io::copy(&mut out, &mut std::io::sink()));

    let store = agora_hub::store::SqliteStore::open(&hub_dir.join("hub.db")).unwrap();
    let code = agora_hub::enroll::Enrollment::new(&store)
        .create_code(agora_hub::server::now_ms())
        .unwrap();
    drop(store);
    let enrolled = agora(&home, &["node", "enroll", "--code", &code, "--id", "m"])
        .args(["--hub", &format!("wss://localhost:{}", port.port()), "--ca"])
        .arg(hub_dir.join("ca.pem"))
        .output()
        .unwrap();
    assert!(enrolled.status.success(), "{enrolled:?}");
    let _node = Proc(
        agora(&home, &["node", "run", "--project"])
            .arg(&repo)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait("the node's socket", || {
        agora_platform::local_connect(&home.join("node.sock")).is_ok()
    });
    let started = agora(&home, &["agent", "start", "recorder", "--project", "demo"])
        .output()
        .unwrap();
    assert!(started.status.success(), "{started:?}");

    let link = link(port);
    let mut c = Client {
        pty: agora_platform::spawn(&agora_platform::PtyConfig {
            argv: [AGORA, "tui", "--hub", &link.addr.to_string(), "--hub-dir"]
                .iter()
                .map(ToString::to_string)
                .chain([hub_dir.display().to_string()])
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
        .unwrap(),
        screen: agora_vt::AlacrittyTerminal::new(agora_vt::Size {
            cols: 120,
            rows: 30,
        }),
    };
    let received =
        || String::from_utf8_lossy(&std::fs::read(&got).unwrap_or_default()).into_owned();
    c.until_shows("recorder");
    c.types(b"\r");
    c.until_shows("RECORDING");
    c.types(b"one");
    wait("the first typing", || received().ends_with("one"));

    // The link goes. An answer typed blind, and a paste whose end comes only once the link is back.
    link.down.store(true, SeqCst);
    c.until_shows("Trying again");
    c.types(b"y\r");
    // The retry delay alone can exhaust the two seconds allowed for a quiet paste.
    // Hold the reconnect at the relay until the first half has been sent.
    wait("the retry", || link.waiting.load(SeqCst));
    let started_paste = Instant::now();
    c.types(b"\x1b[200~pasted\r");
    let before = link.carried.load(SeqCst);
    link.down.store(false, SeqCst);
    wait("the link back", || link.carried.load(SeqCst) > before);
    c.types(b"tail\r\x1b[201~");
    if started_paste.elapsed() >= Duration::from_secs(2) {
        return false;
    }
    // 120 columns leave no room for the long sentence: the short one, whole.
    c.until_shows("Typing may be lost. Look before you type it again.");
    // The line stays in the footer: a box would cover the screen it asks to look at, and take the next key.
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        c.shows("RECORDING") && !c.shows("Any key closes this"),
        "{}",
        c.text()
    );
    c.types(b"two");
    wait("the typing after", || received().contains("two"));
    assert!(
        received().ends_with("onetwo"),
        "typed blind, it reached the agent: {:?}",
        received()
    );

    // With the link away the client can still be left: out of the agent's tab, then q.
    link.down.store(true, SeqCst);
    c.until_shows("Trying again");
    c.types(b"\x1dq");
    wait("the client's end", || {
        c.shows("");
        c.pty.try_wait().unwrap().is_some()
    });
    true
}

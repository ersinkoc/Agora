//! ADR-0083 Amendment A: on Windows the confinement (ADR-0050, a restricted token at Low integrity) is the socket rule. A confined
//! agent reaches its own mesh pipe, an AF_UNIX socket in its worktree and one the owner listed in `sandbox.sockets` (granted to it for
//! the run and taken back after), and is refused the user's own pipe and an AF_UNIX socket outside its folders. The same probes from an
//! agent that is not confined connect to all of them. Its own test binary: it switches the confinement on for its process.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "private_home/mod.rs"]
mod private_home;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agora_adapters::Manifest;
use agora_core::NodeId;
use agora_node::sandbox::{Level, SandboxPolicy};
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, StartRequest, Supervisor, SupervisorConfig,
};
use agora_node::terminal::TerminalOptions;

const AF_UNIX_PATH_BYTES: usize = 108;

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
}

/// How many entries `p`'s own ACL has for SIDs the system cannot resolve to an account (an agent's SID; inherited ones, `(I)`, are
/// not counted).
fn agent_entries(p: &Path) -> usize {
    let out = Command::new("icacls").arg(p).output().unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.contains("S-1-5-21-") && !l.contains("(I)"))
        .count()
}

/// Whether `p` is still an AF_UNIX socket file (its reparse tag, as `fsutil` reports it).
fn is_socket(p: &Path) -> bool {
    let out = Command::new("fsutil")
        .args(["reparsepoint", "query"])
        .arg(p)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).contains("0x80000023")
}

/// The rights `icacls` names on `p`'s own entry for an agent's SID (`R`, `W`, `D`, ...).
fn agent_rights(p: &Path) -> Vec<String> {
    let out = Command::new("icacls").arg(p).output().unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.contains("S-1-5-21-") && !l.contains("(I)"))
        .flat_map(|l| {
            l.split(['(', ')', ','])
                .skip(1)
                .map(|r| r.trim().to_string())
                .filter(|r| !r.is_empty())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Whether `p` carries a mandatory label of its own (the Low label a confined agent's grant puts there).
fn labelled(p: &Path) -> bool {
    let out = Command::new("icacls").arg(p).output().unwrap();
    String::from_utf8_lossy(&out.stdout).contains("Mandatory Label")
}

/// An AF_UNIX socket served by this process: every connection is answered with an HTTP reply whose body is `body`, so `curl
/// --unix-socket` prints it when it connected.
struct UnixServer(windows_sys::Win32::Networking::WinSock::SOCKET);

impl UnixServer {
    fn serve(path: &Path, body: &'static str) -> Self {
        use windows_sys::Win32::Networking::WinSock::{
            accept, bind, closesocket, listen, recv, send, socket, WSAStartup, AF_UNIX,
            INVALID_SOCKET, SOCKADDR, SOCKADDR_UN, SOCK_STREAM, WSADATA,
        };
        // SAFETY: an all-zero WSADATA is a valid out-buffer.
        let mut data: WSADATA = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out-pointer; a second start in one process is counted, not an error.
        assert_eq!(unsafe { WSAStartup(0x0202, &mut data) }, 0);
        // SAFETY: plain arguments.
        let s = unsafe { socket(i32::from(AF_UNIX), SOCK_STREAM, 0) };
        assert_ne!(s, INVALID_SOCKET);
        let mut addr = SOCKADDR_UN {
            sun_family: AF_UNIX,
            sun_path: [0; AF_UNIX_PATH_BYTES],
        };
        let name = path.to_str().unwrap().as_bytes();
        assert!(name.len() < addr.sun_path.len(), "{}", path.display());
        for (d, b) in addr.sun_path.iter_mut().zip(name) {
            *d = *b as i8;
        }
        let len = std::mem::size_of::<SOCKADDR_UN>() as i32;
        // SAFETY: `addr` is a SOCKADDR_UN of `len` bytes.
        let bound = unsafe { bind(s, (&raw const addr).cast::<SOCKADDR>(), len) };
        assert_eq!(bound, 0, "bind {}", path.display());
        // SAFETY: a bound socket.
        assert_eq!(unsafe { listen(s, 8) }, 0);
        std::thread::spawn(move || loop {
            // SAFETY: a listening socket; the peer's address is not asked for.
            let c = unsafe { accept(s, std::ptr::null_mut(), std::ptr::null_mut()) };
            if c == INVALID_SOCKET {
                break;
            }
            let mut buf = [0u8; 4096];
            // SAFETY: a connected socket and a buffer of the length given.
            unsafe { recv(c, buf.as_mut_ptr(), buf.len() as i32, 0) };
            let reply = format!(
                "HTTP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            // SAFETY: a connected socket and a buffer of the length given; closed once.
            unsafe {
                send(c, reply.as_ptr(), reply.len() as i32, 0);
                closesocket(c);
            }
        });
        Self(s)
    }
}

impl Drop for UnixServer {
    fn drop(&mut self) {
        // SAFETY: the listening socket, closed once; the accepting thread then ends.
        unsafe { windows_sys::Win32::Networking::WinSock::closesocket(self.0) };
    }
}

/// A repository and a node home under a folder only the user and SYSTEM may write in, with the confinement switched on; `None` where
/// agents cannot be confined this way.
struct Home {
    base: PathBuf,
    repo: PathBuf,
    home: PathBuf,
    data: PathBuf,
    worktrees: PathBuf,
    mesh: PathBuf,
}

impl Home {
    fn new(name: &str) -> Option<Self> {
        private_home::init();
        // The confinement is off by default until the maintainer switches it on; this test switches it on for its own process.
        std::env::set_var("AGORA_WINDOWS_CONFINEMENT", "1");
        if !agora_platform::sandbox_supported() {
            eprintln!("skipped: agents cannot be confined on this machine");
            return None;
        }
        let name = format!("agora-csock-{name}-{}", std::process::id());
        let base = [
            PathBuf::from(env!("CARGO_TARGET_TMPDIR")),
            std::env::temp_dir(),
        ]
        .into_iter()
        .chain(std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .map(|parent| parent.join(&name))
        .find(|base| {
            // This is the longest AF_UNIX path in the fixture. The cmd.exe scripts also need unquoted paths.
            let socket = base.join(r"home\worktrees\a\wt.sock");
            let fits = socket
                .to_str()
                .is_some_and(|path| path.len() < AF_UNIX_PATH_BYTES && !path.contains(' '));
            base.is_absolute() && fits && std::fs::create_dir(base).is_ok()
        })
        .expect("a short, writable folder for the Windows AF_UNIX test");

        // Only the user and SYSTEM, as a node's home under the user's profile is (a folder every user may write in refuses a start).
        let who = Command::new("whoami").output().unwrap();
        let who = String::from_utf8_lossy(&who.stdout).trim().to_string();
        let out = Command::new("icacls")
            .arg(&base)
            .args(["/inheritance:r", "/grant:r"])
            .arg(format!("{who}:(OI)(CI)F"))
            .args(["/grant:r", "*S-1-5-18:(OI)(CI)F", "/Q"])
            .output()
            .unwrap();
        assert!(out.status.success(), "icacls: {out:?}");
        // `/inheritance:r` keeps explicit entries: under a parent whose DACL is not marked auto-inherited (a CI runner's target folder),
        // a new folder gets the parent's entries, `Users` writes included, as explicit copies (CI run 46961839303, t-783). Drop those too.
        for sid in ["*S-1-5-32-545", "*S-1-1-0", "*S-1-5-11"] {
            let out = Command::new("icacls")
                .arg(&base)
                .args(["/remove:g", sid, "/Q"])
                .output()
                .unwrap();
            assert!(out.status.success(), "icacls /remove:g {sid}: {out:?}");
        }
        std::env::set_var("GIT_CEILING_DIRECTORIES", env!("CARGO_TARGET_TMPDIR"));
        let repo = base.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.txt"), "x").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let home = base.join("home");
        let data = home.join("data");
        std::fs::create_dir_all(&data).unwrap();
        let mesh = base.join("mesh");
        std::fs::create_dir_all(&mesh).unwrap();
        std::fs::create_dir_all(base.join("outside")).unwrap();
        Some(Self {
            worktrees: home.join("worktrees"),
            base,
            repo,
            home,
            data,
            mesh,
        })
    }

    /// The mesh socket path the node would give the agent of worktree `name` (a named pipe on Windows).
    fn own_socket(&self, name: &str) -> PathBuf {
        self.mesh.join(format!("{name}.sock"))
    }

    /// A supervisor with kind `probe` running `script` in `cmd.exe` at `level` (`Level::Off`: not confined), the owner's
    /// `sandbox.sockets` being `sockets`, and a mesh hook that serves each agent's own pipe as the node's mesh server does (admitting
    /// only the agent's identity when it is confined). The pipes' listeners are kept in `pipes`.
    fn supervisor(
        &self,
        script: &str,
        level: Level,
        sockets: Vec<PathBuf>,
        pipes: &Arc<Mutex<Vec<agora_platform::LocalListener>>>,
    ) -> Supervisor {
        let cfg = agora_node::daemon::NodeConfig {
            node_id: "node-1".into(),
            socket: self.home.join("node.sock"),
            data_dir: self.data.clone(),
            worktree_root: self.worktrees.clone(),
            manifests_dir: self.home.join("manifests"),
            projects: Vec::new(),
            limits: NodeLimits::default(),
            resume_all: false,
        };
        let policy = if level == Level::Off {
            SandboxPolicy::default()
        } else {
            SandboxPolicy {
                level,
                protect: agora_node::daemon::node_private_paths(&cfg),
                data_dir: Some(self.data.clone()),
                sockets,
                ..Default::default()
            }
        };
        let mut sup = Supervisor::new(SupervisorConfig {
            node: NodeId::new("node-1"),
            restart: RestartPolicy::default(),
            terminal: TerminalOptions::default(),
            limits: NodeLimits::default(),
        });
        sup.register(
            Manifest::parse(&format!(
                "kind = \"probe\"\ndisplay_name = \"Probe\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = [\"cmd.exe\", \"/c\", {script:?}]\n"
            ))
            .unwrap(),
        );
        let (mesh, pipes) = (self.mesh.clone(), Arc::clone(pipes));
        sup.set_launch_hook(Box::new(move |launch| {
            let name = launch.worktree.file_name()?.to_string_lossy().into_owned();
            let socket = mesh.join(format!("{name}.sock"));
            let listener =
                agora_platform::local_listen_agent(&socket, launch.identity.as_deref()).ok()?;
            pipes.lock().unwrap().push(listener);
            Some(agora_adapters::inject::Endpoint {
                command: PathBuf::from("agora"),
                socket,
            })
        }));
        sup.set_sandbox(policy);
        sup
    }

    fn request(&self, name: &str) -> StartRequest {
        StartRequest {
            kind: "probe".into(),
            checkout: self.repo.clone(),
            worktree_root: self.worktrees.clone(),
            name: name.into(),
            base: None,
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// Ticks `sup` until `done` holds, for up to 60 s.
fn until(sup: &mut Supervisor, done: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(60);
    while !done() && Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(100));
    }
    done()
}

/// The probe an agent of worktree `name` runs: it says it is up, waits (up to about 2 minutes) for `go` in its worktree, then tries
/// each endpoint and writes what happened into a file of its worktree.
fn probe(h: &Home, name: &str, user_pipe: &str) -> String {
    let curl = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32")
        .join("curl.exe");
    let own_pipe = agora_platform::local_endpoint_name(&h.own_socket(name)).unwrap();
    let wt_sock = h.worktrees.join(name).join("wt.sock");
    let ask = |sock: &Path, file: &str| {
        format!(
            "{} -s -m 10 --unix-socket {} http://x/ > {file} 2>&1& ",
            curl.display(),
            sock.display()
        )
    };
    format!(
        "echo up> ready& (for /l %i in (1,1,120) do @if not exist go ping -n 2 127.0.0.1 > nul)& \
         (echo x> {own_pipe}) 2>nul && echo yes> own-pipe& (echo x> {user_pipe}) 2>nul && echo yes> user-pipe& \
         {}{}{}{}fsutil reparsepoint delete {} > strip 2>&1& echo done> finished& ping -n 30 127.0.0.1 > nul",
        ask(&wt_sock, "wt-sock"),
        ask(&h.base.join("outside").join("listed.sock"), "listed-sock"),
        ask(&h.base.join("outside").join("other.sock"), "other-sock"),
        ask(&h.base.join("outside").join("broad.sock"), "broad-sock"),
        h.base.join("outside").join("listed.sock").display(),
    )
}

#[test]
fn a_confined_agent_reaches_only_its_own_pipe_and_the_sockets_it_was_given() {
    let Some(h) = Home::new("one") else {
        return;
    };
    assert_eq!(
        agora_platform::socket_confinement(),
        agora_platform::SocketConfinement::Full
    );
    // The test's own user pipe (the platform's `local_listen`: the user's alone), and two AF_UNIX sockets outside every folder of
    // the agent's, one of which the owner lists.
    let user = agora_platform::local_listen(&h.base.join("user.sock")).unwrap();
    let user_pipe = agora_platform::local_endpoint_name(&h.base.join("user.sock")).unwrap();
    let listed = h.base.join("outside").join("listed.sock");
    let _listed = UnixServer::serve(&listed, "SOCK-LISTED");
    let _other = UnixServer::serve(&h.base.join("outside").join("other.sock"), "SOCK-OTHER");
    // A listed socket every user may write: labelled Low it would be open to every Low process, so it is not granted.
    let broad = h.base.join("outside").join("broad.sock");
    let _broad = UnixServer::serve(&broad, "SOCK-BROAD");
    let out = Command::new("icacls")
        .arg(&broad)
        .args(["/grant", "*S-1-1-0:(W)", "/Q"])
        .output()
        .unwrap();
    assert!(out.status.success(), "icacls: {out:?}");
    // A regular file listed by mistake: never made writable to the agent.
    let plain = h.base.join("outside").join("plain.txt");
    std::fs::write(&plain, "x").unwrap();
    let pipes = Arc::new(Mutex::new(Vec::new()));

    // Confined, with the listed socket, the broad one, the plain file and a named pipe (none of these three granted, and none
    // stops the start) in `sandbox.sockets`.
    let mut sup = h.supervisor(
        &probe(&h, "a", &user_pipe),
        Level::Worktree,
        vec![
            listed.clone(),
            broad.clone(),
            plain.clone(),
            PathBuf::from(r"\\.\pipe\agora-test-not-granted"),
        ],
        &pipes,
    );
    sup.start(&h.request("a"), Instant::now()).unwrap();
    let wt = h.worktrees.join("a");
    assert!(
        until(&mut sup, || wt.join("ready").exists()),
        "the confined agent did not start"
    );
    // The socket in the worktree is made after the start, as an agent's own tool would make it.
    let _wt = UnixServer::serve(&wt.join("wt.sock"), "SOCK-WT");
    assert_eq!(
        agent_entries(&listed),
        1,
        "the listed socket was not granted"
    );
    assert!(labelled(&listed), "the listed socket was not labelled");
    // What a connection asks for and no `DELETE` (`D`), nor anything else that would let the agent remove or replace the socket.
    let mut rights = agent_rights(&listed);
    rights.sort();
    assert_eq!(
        rights,
        ["S", "WD"],
        "the listed socket's entry is more than a connection needs"
    );
    assert_eq!(
        agent_entries(&plain),
        0,
        "a listed regular file was granted"
    );
    assert!(!labelled(&plain), "a listed regular file was labelled");
    assert!(
        agent_entries(&broad) == 0 && !labelled(&broad),
        "a listed socket every user may write was granted"
    );
    std::fs::write(wt.join("go"), "").unwrap();
    assert!(
        until(&mut sup, || wt.join("finished").exists()),
        "the confined agent did not finish"
    );
    let read = |f: &str| std::fs::read_to_string(wt.join(f)).unwrap_or_default();
    assert!(wt.join("own-pipe").exists(), "its own pipe was refused");
    assert!(
        read("wt-sock").contains("SOCK-WT"),
        "wt: {}",
        read("wt-sock")
    );
    assert!(
        read("listed-sock").contains("SOCK-LISTED"),
        "listed: {}",
        read("listed-sock")
    );
    assert!(
        !wt.join("user-pipe").exists(),
        "the user's pipe was reached"
    );
    assert!(
        !read("other-sock").contains("SOCK-OTHER"),
        "a socket outside was reached: {}",
        read("other-sock")
    );
    assert!(
        !read("broad-sock").contains("SOCK-BROAD"),
        "the listed socket every user may write was reached: {}",
        read("broad-sock")
    );
    // It tried to strip the listed socket's reparse tag (a user's own process can); with what it was given, it cannot.
    assert!(
        is_socket(&listed),
        "the confined agent stripped the listed socket: {}",
        read("strip")
    );
    // The agent ends: the listed socket's entry and label are taken back with the rest.
    sup.end_confined();
    drop(sup);
    assert_eq!(
        agent_entries(&listed),
        0,
        "the listed socket kept the agent's entry"
    );
    assert!(!labelled(&listed), "the listed socket kept its label");

    // The negative control: the same probes from an agent that is not confined reach every one of them.
    let mut sup = h.supervisor(&probe(&h, "b", &user_pipe), Level::Off, Vec::new(), &pipes);
    sup.start(&h.request("b"), Instant::now()).unwrap();
    let wt = h.worktrees.join("b");
    assert!(
        until(&mut sup, || wt.join("ready").exists()),
        "the unconfined agent did not start"
    );
    let _wt = UnixServer::serve(&wt.join("wt.sock"), "SOCK-WT");
    std::fs::write(wt.join("go"), "").unwrap();
    assert!(
        until(&mut sup, || wt.join("finished").exists()),
        "the unconfined agent did not finish"
    );
    let read = |f: &str| std::fs::read_to_string(wt.join(f)).unwrap_or_default();
    assert!(wt.join("own-pipe").exists());
    assert!(
        wt.join("user-pipe").exists(),
        "the control did not reach the user's pipe"
    );
    assert!(read("wt-sock").contains("SOCK-WT"));
    assert!(read("listed-sock").contains("SOCK-LISTED"));
    assert!(
        read("other-sock").contains("SOCK-OTHER"),
        "the control did not reach the socket outside: {}",
        read("other-sock")
    );
    assert!(read("broad-sock").contains("SOCK-BROAD"));
    drop(sup);
    drop(user);
}

/// Every confined agent gets every listed socket: two run at once, the first ends and takes back only its own entry, the label stays
/// and the second still connects; when the second ends, nothing of either is left on the socket.
#[test]
fn two_confined_agents_share_a_listed_socket_until_the_last_one_ends() {
    let Some(h) = Home::new("shared") else {
        return;
    };
    let listed = h.base.join("outside").join("listed.sock");
    let _listed = UnixServer::serve(&listed, "SOCK-LISTED");
    let curl = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32")
        .join("curl.exe");
    let script = format!(
        "echo up> ready& (for /l %i in (1,1,120) do @if not exist go ping -n 2 127.0.0.1 > nul)& \
         {} -s -m 10 --unix-socket {} http://x/ > listed-sock 2>&1& echo done> finished& ping -n 30 127.0.0.1 > nul",
        curl.display(),
        listed.display()
    );
    let pipes = Arc::new(Mutex::new(Vec::new()));
    let mut sup = h.supervisor(&script, Level::Worktree, vec![listed.clone()], &pipes);
    let first = sup.start(&h.request("x"), Instant::now()).unwrap();
    sup.start(&h.request("y"), Instant::now()).unwrap();
    let (x, y) = (h.worktrees.join("x"), h.worktrees.join("y"));
    assert!(
        until(&mut sup, || x.join("ready").exists()
            && y.join("ready").exists()),
        "the agents did not start"
    );
    assert_eq!(agent_entries(&listed), 2, "one entry per agent");
    assert!(labelled(&listed));

    // The first ends: its entry goes; the label and the second's entry stay, and the second still connects.
    sup.stop(&first).unwrap();
    assert!(
        until(&mut sup, || agent_entries(&listed) == 1),
        "the first agent's entry was not taken back"
    );
    assert!(
        labelled(&listed),
        "the label went with the first agent while the second still runs"
    );
    std::fs::write(y.join("go"), "").unwrap();
    assert!(
        until(&mut sup, || y.join("finished").exists()),
        "the second agent did not finish"
    );
    let got = std::fs::read_to_string(y.join("listed-sock")).unwrap_or_default();
    assert!(
        got.contains("SOCK-LISTED"),
        "the second agent lost the socket: {got}"
    );

    // The last one ends: nothing of either is left on the socket.
    sup.end_confined();
    drop(sup);
    assert_eq!(agent_entries(&listed), 0);
    assert!(!labelled(&listed), "the socket kept its label");
}

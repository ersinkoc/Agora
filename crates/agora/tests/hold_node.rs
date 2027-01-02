//! ADR-0079 W2 step 2 (Unix) and M2.6 (Windows): the node starts its agents through the terminal holder, so they outlive it, and runs
//! them itself when there is no holder. A real node, a real `agora hold` and `/bin/sh` (Windows: `cmd.exe`, or PowerShell where `cmd`
//! has nothing for it) one-liners; never a real agent. Only where this build has the holder ([`agora_platform::HOLDER_BUILT`]).
//!
//! The "node" is this test process (the role lock, `run/node.lock`, names it, as the front door's lock names the node's supervisor). A
//! node that stops is [`Node`] dropped, which lets its held agents go and leaves them running.
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../../agora-fake-agent/support/mod.rs"]
mod fake_agent_bin;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use agora_core::AgentId;
use agora_node::control::Client;
use agora_node::daemon::{Node, NodeConfig};
use agora_node::holder::HolderSetup;
use agora_node::holder_link::LINK_VERSION_NEWEST;
use agora_node::holder_note::{read_identity, Place};
use agora_node::supervisor::NodeLimits;
use agora_protocol::v1::{self, command_ok::Result as Ok_, command_request::Command as Cmd};

const AGORA: &str = env!("CARGO_BIN_EXE_agora");

/// The tests share this process (its environment, the role lock it stands for): one at a time.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn alive(pid: u32) -> bool {
    agora_platform::process_start_time(pid).is_some()
}

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f() {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// A home with one agent kind, `k`, whose launch command is `launch`.
struct Rig {
    root: PathBuf,
    folder: PathBuf,
}

impl Rig {
    fn new(tag: &str, launch: &[String]) -> Rig {
        static N: AtomicU32 = AtomicU32::new(0);
        let root = std::env::temp_dir().join(format!(
            "agora-hn-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("manifests")).expect("manifests");
        fake_agent_bin::hide_installed_host(&root, &root.join("manifests"));
        std::fs::create_dir_all(root.join("data")).expect("data");
        let folder = root.join("work");
        std::fs::create_dir_all(&folder).expect("work");
        let launch = serde_json::to_string(launch).expect("launch");
        std::fs::write(
            root.join("manifests/k.toml"),
            format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"),
        )
        .expect("manifest");
        agora_platform::ensure_private_dir(&root.join("run")).expect("run folder");
        let me = std::process::id();
        let start = agora_platform::process_start_time(me).expect("own start time");
        std::fs::write(root.join("run/node.lock"), format!("{me} {start} test\n")).expect("lock");
        Rig { root, folder }
    }

    fn cfg(&self) -> NodeConfig {
        NodeConfig {
            resume_all: false,
            node_id: "hold-node".into(),
            socket: self.root.join("n.sock"),
            data_dir: self.root.join("data"),
            worktree_root: self.root.join("worktrees"),
            manifests_dir: self.root.join("manifests"),
            projects: vec![],
            limits: NodeLimits::default(),
        }
    }

    fn setup(&self) -> HolderSetup {
        HolderSetup {
            home: self.root.clone(),
            exe: AGORA.into(),
        }
    }

    /// A node that starts agents through the holder.
    fn node(&self) -> Node {
        Node::start_with_holder(&self.cfg(), Some(self.setup())).expect("node")
    }

    /// A user-started agent of kind `k` in the work folder; returns its id.
    fn launch(&self, node: &Node) -> String {
        self.launch_with(node, &[])
    }

    /// [`Self::launch`] with these launch options, each confirmed (as the window does for one that skips permissions).
    fn launch_with(&self, node: &Node, options: &[&str]) -> String {
        self.try_launch(node, options)
            .unwrap_or_else(|e| panic!("{e:?}"))
    }

    /// [`Self::launch_with`], a refused start as its error.
    fn try_launch(&self, node: &Node, options: &[&str]) -> Result<String, v1::ErrorInfo> {
        let mut c = Client::connect(node.socket().unwrap()).expect("control");
        let info = match c
            .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
                path: self.folder.to_string_lossy().into_owned(),
                create_project_id: false,
                authorization: None,
            }))
            .unwrap()
            .unwrap()
            .result
        {
            Some(Ok_::DirectoryInfo(i)) => i,
            other => panic!("{other:?}"),
        };
        match c
            .call(Cmd::AgentLaunch(v1::AgentLaunch {
                path: info.path.clone(),
                project_id: info.project_id.clone(),
                kind: "k".into(),
                launch_options: options.iter().map(|o| (*o).to_string()).collect(),
                confirmed_launch_options: options.iter().map(|o| (*o).to_string()).collect(),
                ..Default::default()
            }))
            .unwrap()?
            .result
        {
            Some(Ok_::AgentLaunch(r)) => Ok(r.agent_id),
            other => panic!("{other:?}"),
        }
    }

    fn hold_pid_file(&self) -> PathBuf {
        self.root.join("run/hold.pid")
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        // What a test left running: the holders named in their files, ended with their agents (never by name or pattern).
        for place in Place::ALL {
            if let Some((pid, _, _)) = read_identity(&self.root, place) {
                let _ = agora_platform::terminate_process(pid);
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
        let _ = std::fs::remove_dir_all(self.root.with_extension("work"));
    }
}

fn screen(node: &Node, id: &str) -> String {
    node.supervisor
        .lock()
        .unwrap()
        .terminal(&AgentId::new(id))
        .map(|t| t.snapshot().lines.join("\n"))
        .unwrap_or_default()
}

fn type_into(node: &Node, id: &str, text: &str) {
    node.supervisor
        .lock()
        .unwrap()
        .terminal(&AgentId::new(id))
        .expect("a terminal")
        .send_input(text.as_bytes().to_vec())
        .expect("input");
}

fn pid_of(node: &Node, id: &str) -> u32 {
    node.supervisor
        .lock()
        .unwrap()
        .agent_pids()
        .into_iter()
        .find(|(a, _)| a.as_str() == id)
        .map(|(_, p)| p)
        .expect("a running agent")
}

fn held(node: &Node, id: &str) -> bool {
    node.supervisor
        .lock()
        .unwrap()
        .held_agents()
        .0
        .iter()
        .any(|a| a.as_str() == id)
}

/// The agent's launch: `unix` for `/bin/sh -c`, `windows` for `cmd.exe /d /v:on /c` (`!name!` reads a variable as it is when the line
/// runs; an unset one is left as written).
fn agent(unix: &str, windows: &str) -> Vec<String> {
    if cfg!(windows) {
        ["cmd.exe", "/d", "/v:on", "/c", windows]
            .iter()
            .map(|a| (*a).to_string())
            .collect()
    } else {
        vec!["/bin/sh".into(), "-c".into(), unix.into()]
    }
}

/// An agent that says `up` and then waits ten minutes. Arguments a launch option adds after the script are ignored: `sh -c` takes them
/// as `$0`, and `cmd` reads them as part of its line, so it ends with `rem`.
fn up_and_wait() -> Vec<String> {
    agent(
        "echo up; sleep 600",
        "echo up& ping -n 600 127.0.0.1 >nul& rem",
    )
}

/// A PowerShell one-liner on Windows (no double quotes in it: they would need quoting for its command line), `/bin/sh` elsewhere.
fn agent_ps(unix: &str, windows: &str) -> Vec<String> {
    if cfg!(windows) {
        [
            "powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            windows,
        ]
        .iter()
        .map(|a| (*a).to_string())
        .collect()
    } else {
        vec!["/bin/sh".into(), "-c".into(), unix.into()]
    }
}

/// The key that ends a typed line: a terminal's line discipline takes a newline, a Windows console a carriage return.
const ENTER: &str = if cfg!(windows) { "\r" } else { "\n" };

/// Whether these tests run here: only where the build has the holder. A test returns at once where it has not.
///
/// On Windows this process then stands where a node stands under `agora supervise node`: in the supervisor's kill-on-close job that
/// lets a process leave it (`spawn_bound` puts its caller there first), so the holder it starts leaves that job as it does in use.
/// Without it the holder could not start under `cargo test`, whose own job lets nothing leave it.
fn holder_here() -> bool {
    static JOINED: std::sync::Once = std::sync::Once::new();
    JOINED.call_once(|| {
        if cfg!(windows) && agora_platform::HOLDER_BUILT {
            let mut c = Command::new(AGORA);
            c.arg("--version")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let mut b = agora_platform::spawn_bound(&mut c).expect("start bound");
            let _ = b.child.wait();
        }
    });
    agora_platform::HOLDER_BUILT
}

/// ADR-0183: run by itself under a peak-memory meter.
#[test]
#[ignore = "50 held panes, requires an exclusive measurement window"]
fn measure_clean_handoff_50_panes() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("bench-vt", &agent_ps(
        "i=0; while [ $i -lt 256 ]; do echo abcdefghijklmnopqrstuvwxyz; i=$((i+1)); done; echo quiet-screen; sleep 600",
        "1..256 | ForEach-Object { Write-Output abcdefghijklmnopqrstuvwxyz }; Write-Output quiet-screen; Start-Sleep 600",
    ));
    let node = rig.node();
    let ids: Vec<_> = (0..50).map(|_| rig.launch(&node)).collect();
    for id in &ids {
        assert!(held(&node, id));
        wait_for("the quiet screen", || {
            screen(&node, id).contains("quiet-screen")
        });
    }
    let start = Instant::now();
    drop(node);
    let stopped = start.elapsed();
    let start = Instant::now();
    let node = rig.node();
    for id in &ids {
        assert!(screen(&node, id).contains("quiet-screen"));
    }
    eprintln!(
        "50 panes: shutdown {stopped:?}, restore and verify {:?}",
        start.elapsed()
    );
}

#[test]
fn mouse_tracking_survives_clean_restarts_after_replay_overflow() {
    if !holder_here() || agora_platform::TERMINAL_IN_BAND {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "long-mouse",
        &agent(
            r"printf '\033[?1049h\033[?1000h\033[?1002h\033[?1006h%1100000s\033[Hready' ''; sleep 600",
            "",
        ),
    );
    let mut node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id));
    wait_for("output beyond the recording limit", || {
        screen(&node, &id).contains("ready")
    });
    let pid = pid_of(&node, &id);
    for restart in 0..=2 {
        if restart > 0 {
            drop(node);
            node = rig.node();
        }
        assert_eq!(pid_of(&node, &id), pid);
        let modes = node
            .supervisor
            .lock()
            .unwrap()
            .terminal(&AgentId::new(&id))
            .unwrap()
            .snapshot()
            .modes;
        assert_eq!(
            modes.mouse_tracking,
            agora_vt::MouseTracking::Drag,
            "restart {restart}"
        );
        assert_eq!(modes.mouse_encoding, agora_vt::MouseEncoding::Sgr);
        assert!(modes.alt_screen);
        // t-13437: and what it last showed, though it never writes again.
        assert!(
            screen(&node, &id).contains("ready"),
            "restart {restart}: {:?}",
            screen(&node, &id).trim_end()
        );
    }
}

/// t-13437: a program whose screen the node lost draws it again after a take-up, though it only draws when its size is not the one it
/// last saw (as Codex does): the node gives it a row less and then its own size, with time between them. At the end it has its own size.
#[test]
fn a_blank_screen_is_drawn_again_after_a_node_restart() {
    if !holder_here() || cfg!(windows) {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "blank",
        &agent(
            r#"l=$(stty size); printf '\033[?1049h\033[2J\033[Hup'; read a; printf '\033[2J\033[H'; echo gone > gone
               while :; do n=$(stty size); [ "$n" = "$l" ] || { l=$n; printf '\033[2J\033[Hdrawn at %s.' "$n"; }; sleep 0.03; done"#,
            "",
        ),
    );
    let node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id));
    wait_for("the first screen", || screen(&node, &id).contains("up"));
    let size = {
        let s = node.supervisor.lock().unwrap();
        let size = s.terminal(&AgentId::new(&id)).unwrap().snapshot().size;
        format!("drawn at {} {}.", size.rows, size.cols)
    };
    type_into(&node, &id, "x\n");
    wait_for("the blank screen", || {
        rig.folder.join("gone").exists() && screen(&node, &id).trim().is_empty()
    });
    drop(node);
    let node = rig.node();
    wait_for("the screen drawn again at its own size", || {
        screen(&node, &id).contains(&size)
    });
}

/// t-13437: a node that stops in the middle of a take-up's nudge gives the program its own size back first.
#[test]
fn a_node_stopped_in_the_middle_of_a_nudge_leaves_the_program_its_size() {
    if !holder_here() || cfg!(windows) {
        return;
    }
    let _serial = serial();
    // It shows nothing and writes the size it has into a file.
    let rig = Rig::new(
        "nudge-cut",
        &agent(
            "while :; do stty size > size.new && mv size.new size; sleep 0.03; done",
            "",
        ),
    );
    let size = || std::fs::read_to_string(rig.folder.join("size")).unwrap_or_default();
    let node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id));
    wait_for("its size", || !size().is_empty());
    let own = size();
    drop(node);
    let node = rig.node();
    wait_for("one row less", || size() != own);
    drop(node);
    wait_for("its own size again", || size() == own);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(size(), own);
}

/// t-13437: a screen that came over whole is not drawn again: its program sees no other size (Claude Code, told of one, prints its
/// conversation a second time).
#[test]
fn a_screen_handed_over_whole_is_not_drawn_again() {
    if !holder_here() || cfg!(windows) {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "whole",
        &agent(
            r#"l=$(stty size); echo "drawn at $l"
               while :; do n=$(stty size); [ "$n" = "$l" ] || { l=$n; echo "drawn at $l"; }; sleep 0.03; done"#,
            "",
        ),
    );
    let node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id));
    let drawn = |node: &Node| screen(node, &id).matches("drawn at").count();
    wait_for("the first screen", || drawn(&node) == 1);
    drop(node);
    let node = rig.node();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(drawn(&node), 1, "{}", screen(&node, &id));
}

/// CI run 51854103315: such a program is told of no window change at all. One that looked at its size between the two resizes drew
/// itself again. One left a row short by a node killed in mid-nudge still gets its own size back.
#[test]
fn a_program_whose_screen_was_handed_over_whole_hears_of_no_size() {
    if !holder_here() || cfg!(windows) {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "no-size",
        &agent(
            r#"trap 'echo "told of a size"' WINCH; echo up; while :; do sleep 0.05; done"#,
            "",
        ),
    );
    let node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id));
    wait_for("the first screen", || screen(&node, &id).contains("up"));
    let told = |node: &Node| screen(node, &id).matches("told of a size").count();
    let resize = |node: &Node, short: u16| {
        let s = node.supervisor.lock().unwrap();
        let terminal = s.terminal(&AgentId::new(&id)).unwrap();
        let size = terminal.snapshot().size;
        let _ = terminal
            .input_handle()
            .unwrap()
            .resize(size.cols, size.rows - short);
    };
    let before = told(&node);
    drop(node);
    let node = rig.node();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(told(&node), before, "{}", screen(&node, &id));
    // The control: a row less is heard, and the next take-up gives the row back, once.
    resize(&node, 1);
    wait_for("a row less", || told(&node) == before + 1);
    drop(node);
    let node = rig.node();
    wait_for("its own size again", || told(&node) == before + 2);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(told(&node), before + 2, "{}", screen(&node, &id));
}

#[test]
fn a_quiet_screen_and_mouse_tracking_survive_two_clean_node_restarts() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    // On Windows the console host keeps a program's mouse modes to itself unless the program reads virtual-terminal input, as a
    // terminal program does (t-10544): the agent turns that on first, so its mouse mode reaches the node as a real program's would.
    let rig = Rig::new(
        "quiet-vt",
        &agent_ps(
            r"printf '\033[?1002h\033[?1006hquiet-screen'; sleep 600",
            concat!(
                r#"$k=Add-Type -PassThru -Name K -Namespace W -MemberDefinition '"#,
                r#"[DllImport("kernel32.dll")]public static extern IntPtr GetStdHandle(int h);"#,
                r#"[DllImport("kernel32.dll")]public static extern bool GetConsoleMode(IntPtr h,out uint m);"#,
                r#"[DllImport("kernel32.dll")]public static extern bool SetConsoleMode(IntPtr h,uint m);'; "#,
                r#"$h=$k::GetStdHandle(-10); $m=0; [void]$k::GetConsoleMode($h,[ref]$m); [void]$k::SetConsoleMode($h,($m -bor 0x200)); "#,
                r#"$esc=[char]27; [Console]::Write(($esc+'[?1002h'+$esc+'[?1006hquiet-screen')); Start-Sleep 600"#,
            ),
        ),
    );
    let mut node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id));
    wait_for("the quiet screen", || {
        screen(&node, &id).contains("quiet-screen")
    });
    let snap = |node: &Node| {
        node.supervisor
            .lock()
            .unwrap()
            .terminal(&AgentId::new(&id))
            .unwrap()
            .snapshot()
    };
    let original = snap(&node);
    let pid = pid_of(&node, &id);
    assert_eq!(original.modes.mouse_tracking, agora_vt::MouseTracking::Drag);
    assert_eq!(original.modes.mouse_encoding, agora_vt::MouseEncoding::Sgr);
    for _ in 0..2 {
        drop(node);
        node = rig.node();
        assert_eq!(pid_of(&node, &id), pid);
        let after = snap(&node);
        assert_eq!(after.lines, original.lines);
        assert_eq!(after.modes.mouse_tracking, original.modes.mouse_tracking);
        assert_eq!(after.modes.mouse_encoding, original.modes.mouse_encoding);
    }
}

/// t-13437: as above, for a program that wrote more than the recording holds (about 1.2 MiB of lines) before its last screen, and then
/// stays quiet, as a long-running agent does: its last line and its mouse modes are there after each of two node restarts. On
/// Windows this is the screen the console host hands over (ConPTY), not the bytes the program wrote.
#[test]
fn a_quiet_screen_after_more_than_the_recording_holds_survives_two_clean_node_restarts() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "quiet-big",
        &agent_ps(
            concat!(
                r#"awk 'BEGIN{for(i=0;i<15000;i++)printf "filler %05d %s\n", i, "................................................................"}'; "#,
                r"printf '\033[?1002h\033[?1006hlast-screen-line'; sleep 600"
            ),
            concat!(
                r#"$k=Add-Type -PassThru -Name K -Namespace W -MemberDefinition '"#,
                r#"[DllImport("kernel32.dll")]public static extern IntPtr GetStdHandle(int h);"#,
                r#"[DllImport("kernel32.dll")]public static extern bool GetConsoleMode(IntPtr h,out uint m);"#,
                r#"[DllImport("kernel32.dll")]public static extern bool SetConsoleMode(IntPtr h,uint m);'; "#,
                r#"$h=$k::GetStdHandle(-10); $m=0; [void]$k::GetConsoleMode($h,[ref]$m); [void]$k::SetConsoleMode($h,($m -bor 0x200)); "#,
                r#"$d='.'*64; $f=(0..14999 | ForEach-Object { 'filler {0:d5} {1}' -f $_,$d }) -join [char]10; [Console]::Write($f+[char]10); "#,
                r#"$esc=[char]27; [Console]::Write(($esc+'[?1002h'+$esc+'[?1006hlast-screen-line')); Start-Sleep 600"#,
            ),
        ),
    );
    let mut node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id));
    wait_for("the last screen", || {
        screen(&node, &id).contains("last-screen-line")
    });
    let snap = |node: &Node| {
        node.supervisor
            .lock()
            .unwrap()
            .terminal(&AgentId::new(&id))
            .unwrap()
            .snapshot()
    };
    let original = snap(&node);
    let pid = pid_of(&node, &id);
    assert_eq!(original.modes.mouse_tracking, agora_vt::MouseTracking::Drag);
    assert_eq!(original.modes.mouse_encoding, agora_vt::MouseEncoding::Sgr);
    for restart in 1..=2 {
        drop(node);
        node = rig.node();
        assert_eq!(pid_of(&node, &id), pid);
        wait_for("the last screen again", || {
            screen(&node, &id).contains("last-screen-line")
        });
        let after = snap(&node);
        assert!(
            after.lines.iter().any(|l| l.contains("last-screen-line")),
            "restart {restart}: {:?}",
            after.lines
        );
        assert_eq!(
            after.modes.mouse_tracking, original.modes.mouse_tracking,
            "restart {restart}"
        );
        assert_eq!(
            after.modes.mouse_encoding, original.modes.mouse_encoding,
            "restart {restart}"
        );
    }
}

#[test]
fn an_agent_outlives_its_node_and_the_next_node_takes_it_up_with_the_output_written_meanwhile() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "outlive",
        &agent(
            "echo ready; read a; echo got-$a; sleep 2; echo written-meanwhile; read b; echo got-$b; sleep 600",
            "echo ready& set /p a=& echo got-!a!& ping -n 3 127.0.0.1 >nul& echo written-meanwhile& set /p b=& echo got-!b!& ping -n 600 127.0.0.1 >nul",
        ),
    );
    let node = rig.node();
    let id = rig.launch(&node);
    assert!(
        held(&node, &id),
        "the agent was not started through the holder"
    );
    wait_for("the first line", || screen(&node, &id).contains("ready"));
    type_into(&node, &id, &format!("one{ENTER}"));
    wait_for("the answer", || screen(&node, &id).contains("got-one"));
    let pid = pid_of(&node, &id);
    // The ledger records the holder (pid and start time) before the node goes away.
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    drop(node);
    // The node is gone; the agent is not.
    std::thread::sleep(Duration::from_millis(500));
    assert!(alive(pid), "the agent ended with its node");
    std::thread::sleep(Duration::from_millis(2200));

    let node = rig.node();
    let views = node.supervisor.lock().unwrap().list();
    let view = views
        .iter()
        .find(|v| v.id.as_str() == id)
        .expect("the agent");
    assert!(
        view.running,
        "the agent is not running after the node came back"
    );
    assert!(held(&node, &id));
    assert_eq!(
        pid_of(&node, &id),
        pid,
        "a new process stands for the agent"
    );
    assert!(
        !node.ledger.get(&id).unwrap().interrupted(),
        "an agent the holder kept is not interrupted"
    );
    // What it wrote while no node was there arrives, and the terminal answers.
    wait_for("the output written meanwhile", || {
        screen(&node, &id).contains("written-meanwhile")
    });
    let after = screen(&node, &id);
    assert!(
        after.contains("got-one"),
        "the screen before detach: {after}"
    );
    assert_eq!(after.matches("written-meanwhile").count(), 1);
    type_into(&node, &id, &format!("two{ENTER}"));
    wait_for("the answer after the reattach", || {
        screen(&node, &id).contains("got-two")
    });
    // The holder is the same process.
    let (_, holders) = node.supervisor.lock().unwrap().held_agents();
    assert_eq!(holders.len(), 1);
}

/// t-577: a run the holder kept through a node restart whose policy now confines its agents more runs as it was launched; the ledger
/// says so: the level it was launched with, and the stricter one a new launch would get, for `agora agent list` to name.
#[test]
fn a_kept_run_names_the_stricter_confinement_a_restart_would_apply() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("raised", &up_and_wait());
    let node = rig.node();
    let id = rig.launch(&node);
    assert!(
        held(&node, &id),
        "the agent was not started through the holder"
    );
    wait_for("the launch's level in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.confinement.as_deref() == Some("off"))
    });
    let pid = pid_of(&node, &id);
    drop(node);
    assert!(alive(pid), "the agent ended with its node");

    // The next node confines every agent in its folder; the kept run is taken up as it was launched.
    std::fs::write(rig.root.join("data/policy"), "sandbox = worktree\n").expect("policy");
    let node = rig.node();
    assert_eq!(pid_of(&node, &id), pid, "the agent was not taken up");
    wait_for("what a restart would apply in the ledger", || {
        node.ledger.get(&id).is_some_and(|e| {
            e.confinement.as_deref() == Some("off")
                && e.confinement_next.as_deref() == Some("worktree")
        })
    });
    // t-577 steps 2-3: the take-up's announcement says both, and the hub's view (what a window's snapshot carries) has them.
    let key = agora_hub::projection::qualified("hold-node", &id);
    wait_for("the hub to hear both levels", || {
        hub_view(&node)
            .agents
            .get(&key)
            .is_some_and(|a| a.confinement == "off" && a.confinement_on_restart == "worktree")
    });
}

/// A held agent that stays idle and silent while no node is there: its screen no longer shows what a rule reads (it cleared it), so
/// detection has nothing to speak from. The new node reports what the ledger knew (idle), not `unknown`.
#[test]
fn a_reattached_idle_agent_is_idle_not_unknown_even_when_its_screen_says_nothing() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    // Two markers in the agent's working folder let the test order the clear between the two nodes.
    let rig = Rig::new(
        "idle",
        &agent_ps(
            "echo ready-prompt; while [ ! -e clear-screen ]; do sleep 0.1; done; printf '\\033[2J\\033[H' && : > screen-cleared; sleep 600",
            "Write-Output ready-prompt; while (-not (Test-Path clear-screen)) { Start-Sleep -Milliseconds 100 }; Clear-Host; New-Item screen-cleared | Out-Null; Start-Sleep 600",
        ),
    );
    let manifest = rig.root.join("manifests/k.toml");
    let mut text = std::fs::read_to_string(&manifest).expect("manifest");
    text.push_str("[[rules]]\nid = \"prompt\"\nstate = \"idle\"\npriority = 100\nregion = \"bottom_non_empty_lines(12)\"\ncontains = \"ready-prompt\"\n");
    std::fs::write(&manifest, text).expect("manifest");
    let state_of = |node: &Node, id: &str| {
        node.supervisor
            .lock()
            .unwrap()
            .list()
            .into_iter()
            .find(|v| v.id.as_str() == id)
            .map(|v| v.state)
    };
    let node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id), "the test agent must start in the holder");
    let holder = node
        .supervisor
        .lock()
        .unwrap()
        .held_agents()
        .1
        .into_values()
        .next()
        .expect("the holder's identity");
    // Once on Windows CI (run 46295241674, 1aa60f2e) Idle did not come within 20 s, never here: the failure says what was there.
    let end = Instant::now() + Duration::from_secs(20);
    while state_of(&node, &id) != Some(agora_core::AgentState::Idle) {
        assert!(
            Instant::now() < end,
            "timed out waiting for the idle state; state: {:?}, screen: {:?}",
            state_of(&node, &id),
            screen(&node, &id).trim_end()
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    // The ledger can learn Idle before it records the holder. The next node needs both to restore the agent.
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let entry = node.ledger.get(&id);
        if entry
            .as_ref()
            .is_some_and(|e| e.last_state == "idle" && (e.holder_pid, e.holder_started) == holder)
        {
            break;
        }
        assert!(
            Instant::now() < end,
            "timed out waiting for idle and holder {holder:?} in the ledger; it recorded {:?}, supervisor state: {:?}",
            entry.map(|e| (e.last_state, e.holder_pid, e.holder_started)),
            state_of(&node, &id)
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    drop(node);
    std::fs::write(rig.folder.join("clear-screen"), b"").expect("request screen clear");
    let cleared = rig.folder.join("screen-cleared");
    wait_for(
        "the agent to clear its screen while the node is down",
        || cleared.is_file(),
    );

    let node = rig.node();
    assert!(
        held(&node, &id),
        "agent {id} did not reattach to holder {holder:?}; ledger: {:?}, supervisor state: {:?}",
        node.ledger.get(&id),
        state_of(&node, &id),
    );
    assert_eq!(
        state_of(&node, &id),
        Some(agora_core::AgentState::Idle),
        "a reattached idle agent lost its state"
    );
    // It stays so while the screen is blank (nothing replaces it without evidence).
    std::thread::sleep(Duration::from_millis(1500));
    assert!(!screen(&node, &id).contains("ready-prompt"));
    assert_eq!(
        state_of(&node, &id),
        Some(agora_core::AgentState::Idle),
        "the state was dropped while the agent stayed idle"
    );
}

#[test]
fn an_agent_started_by_a_node_without_a_holder_is_the_nodes_own_and_ends_with_it() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("fallback", &up_and_wait());
    // A holder that cannot start: the node runs its agents itself, exactly as it did before. Neither the node's start nor its first
    // launch may wait for a holder that is not there (a bound far above what they take, far below a hang).
    let began = Instant::now();
    let node = Node::start_with_holder(
        &rig.cfg(),
        Some(HolderSetup {
            home: rig.root.clone(),
            exe: rig.root.join("no-such-agora"),
        }),
    )
    .expect("node");
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "the node's start waited for a holder: {:?}",
        began.elapsed()
    );
    let id = rig.launch(&node);
    assert!(
        began.elapsed() < Duration::from_secs(8),
        "the first launch waited for a holder: {:?}",
        began.elapsed()
    );
    assert!(
        !held(&node, &id),
        "started through a holder that was not there"
    );
    wait_for("the agent", || screen(&node, &id).contains("up"));
    let pid = pid_of(&node, &id);
    assert!(!rig.hold_pid_file().exists(), "a holder was left behind");
    drop(node);
    wait_for("the node's own agent to end with it", || !alive(pid));
}

#[test]
fn the_agent_gets_the_whole_environment_the_node_sent_and_none_of_the_holders_own() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "env",
        &agent(
            "echo VAR=[$AGORA_HOLD_NODE_TEST_VAR] STALE=[$AGORA_HOLD_STALE_VAR]; sleep 600",
            "echo VAR=[!AGORA_HOLD_NODE_TEST_VAR!] STALE=[!AGORA_HOLD_STALE_VAR!]& ping -n 600 127.0.0.1 >nul",
        ),
    );
    let node = rig.node();
    // The first agent starts the holder, whose environment is then a snapshot of this process as it is now.
    std::env::set_var("AGORA_HOLD_STALE_VAR", "stale");
    let first = rig.launch(&node);
    assert!(held(&node, &first));
    // Changed after the holder began: only what the node sends with the start can reach the next agent.
    std::env::remove_var("AGORA_HOLD_STALE_VAR");
    std::env::set_var("AGORA_HOLD_NODE_TEST_VAR", "from-the-node");
    let second = rig.launch(&node);
    assert!(held(&node, &second));
    wait_for("the listing", || {
        screen(&node, &second).contains("VAR=[from-the-node]")
    });
    let seen = screen(&node, &second);
    // Unset: empty to the shell, left as written by `cmd`.
    let unset = if cfg!(windows) {
        "STALE=[!AGORA_HOLD_STALE_VAR!]"
    } else {
        "STALE=[]"
    };
    assert!(
        seen.contains(unset),
        "the holder's own environment reached the agent: {seen}"
    );
    std::env::remove_var("AGORA_HOLD_NODE_TEST_VAR");
}

#[test]
fn an_agent_that_ends_while_the_node_is_attached_is_collected_and_the_holder_ends_with_its_last() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "ends",
        &agent(
            "echo done-here; read -r go; exit 0",
            "echo done-here& set /p go=& exit 0",
        ),
    );
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("the agent", || screen(&node, &id).contains("done-here"));
    assert!(held(&node, &id));
    // It ends when the test says so, not after a time of its own: a slow launch would miss it.
    type_into(&node, &id, &format!("go{ENTER}"));
    wait_for("the agent to end", || {
        node.supervisor
            .lock()
            .unwrap()
            .list()
            .iter()
            .any(|v| v.id.as_str() == id && !v.running)
    });
    // Its status was taken (`Release`), and a holder with nothing left ends.
    wait_for("the holder to end", || !rig.hold_pid_file().exists());
}

/// ADR-0079: a process the next node cannot match to an agent record is ended, as when the list and its second copy are both damaged. The
/// warning describes that result.
#[test]
fn an_unreadable_list_and_copy_mean_a_held_agent_cannot_be_taken_up() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("bad-list", &up_and_wait());
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("the agent", || screen(&node, &id).contains("up"));
    assert!(held(&node, &id));
    let pid = pid_of(&node, &id);
    drop(node);
    assert!(alive(pid));
    let path = rig.root.join("data/sessions/ledger.json");
    assert!(path.is_file());
    std::fs::write(&path, "{broken").unwrap();
    std::fs::write(rig.root.join("data/sessions/ledger-last.json"), "{broken").unwrap();
    let _next = rig.node();
    wait_for("the unmatched agent to end", || !alive(pid));
    let copy = std::fs::read_dir(rig.root.join("data/sessions"))
        .unwrap()
        .flatten()
        .find(|f| {
            f.file_name()
                .to_string_lossy()
                .starts_with("ledger.json.unreadable-")
        })
        .unwrap();
    assert_eq!(std::fs::read_to_string(copy.path()).unwrap(), "{broken");
}

#[test]
fn stopping_a_held_agent_ends_its_process() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("stop", &up_and_wait());
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("the agent", || screen(&node, &id).contains("up"));
    let pid = pid_of(&node, &id);
    node.supervisor
        .lock()
        .unwrap()
        .stop(&AgentId::new(id.clone()))
        .expect("stop");
    wait_for("the process to end", || !alive(pid));
    wait_for("the holder to end", || !rig.hold_pid_file().exists());
}

/// ADR-0118 T80: a held agent's own reporter (a child of the agent, which runs below the holder, not the node) is taken; this test
/// process, outside the agent's tree, is refused with the same token.
#[test]
fn a_held_agents_own_reporter_is_taken_and_one_outside_its_tree_is_not() {
    if !holder_here() || cfg!(windows) {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("report", &up_and_wait());
    let answer_file = rig.root.join("held-answer");
    let line = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state", "params": {"token": "@TOKEN@", "state": "blocked", "seq": 1}}).to_string();
    let q = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let launch = agent(
        &format!(
            "{} --send-report {} {}; sleep 600",
            q(&fake_agent_bin::path()),
            q(&line),
            q(&answer_file.display().to_string())
        ),
        "",
    );
    std::fs::write(
        rig.root.join("manifests/k.toml"),
        format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {}\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\n[[hooks.event]]\nname = \"Stop\"\nstate = \"idle\"\n",
            serde_json::to_string(&launch).unwrap()
        ),
    )
    .unwrap();
    let node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id));
    wait_for("the reporter's answer", || answer_file.exists());
    let answer: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&answer_file).unwrap()).unwrap();
    assert_eq!(answer["result"]["accepted"], true, "{answer}");
    // The agent's process the node knows is the program the holder started (the walk's root), not the holder.
    let root = pid_of(&node, &id);
    let holder: u32 = std::fs::read_to_string(rig.hold_pid_file())
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert_ne!(root, holder);
    assert!(agora_platform::descends_from(
        root,
        holder,
        agora_platform::ANCESTRY_DEPTH
    ));
    let agent_id = AgentId::new(&id);
    let token = node
        .supervisor
        .lock()
        .unwrap()
        .report_token(&agent_id)
        .unwrap();
    let mut s = agora_platform::local_connect(&node.mesh.socket_path(&agent_id)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    std::io::Write::write_all(
        &mut s,
        format!(
            "{}\n",
            line.replace("@TOKEN@", &token)
                .replace("\"seq\":1", "\"seq\":2")
        )
        .as_bytes(),
    )
    .unwrap();
    let mut outside = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(s), &mut outside).unwrap();
    let outside: serde_json::Value = serde_json::from_str(&outside).unwrap();
    assert_eq!(outside["error"]["data"]["reason"], "process", "{outside}");
}

/// ADR-0118 Amendment E (t-12359): a terminal agent of a kind with `[hooks]`, started through the holder: it keeps the hooks file it
/// was given at launch (as Claude Code reads its settings once) and, on the test's word, sends one report numbered 1 and later runs
/// that file's `Notification` command. The node in this process writes its own program (this test) into the commands; the agent's copy
/// names the real `agora` in its place, every other word as the node wrote it.
fn token_rig(tag: &str) -> (Rig, PathBuf) {
    let rig = Rig::new(tag, &up_and_wait());
    let q = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let at = |name: &str| rig.folder.join(name).display().to_string();
    let script = at("agent-script.toml");
    std::fs::write(
        &script,
        "[[frame]]\ntext = \"reported\"\nhook = \"Notification\"\n[[frame]]\ntext = \"after\"\nclear = false\ndelay_ms = 600000\n",
    )
    .expect("script");
    let line = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state",
        "params": {"token": "@TOKEN@", "state": "working", "seq": 1}})
    .to_string();
    let me = std::env::current_exe()
        .expect("this test")
        .display()
        .to_string();
    let fake = fake_agent_bin::path();
    let wrap = format!(
        "sed \"s|{me}|{AGORA}|g\" \"$1\" > {snap}; echo up; while [ ! -e {stale} ]; do sleep 0.1; done; {fake} --send-report {line} {answer}; \
         while [ ! -e {go} ]; do sleep 0.1; done; exec {fake} --script {script} --settings {snap}",
        snap = q(&at("launch-hooks.json")),
        stale = q(&at("stale-now")),
        go = q(&at("report-now")),
        answer = q(&at("stale-answer")),
        fake = q(&fake),
        line = q(&line),
        script = q(&script),
    );
    let launch = serde_json::to_string(&["/bin/sh".to_string(), "-c".into(), wrap]).unwrap();
    std::fs::write(
        rig.root.join("manifests/k.toml"),
        format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\n\
             [[hooks.event]]\nname = \"Notification\"\nstate = \"blocked\"\n",
        ),
    )
    .unwrap();
    let folder = rig.folder.clone();
    (rig, folder)
}

fn state_of(node: &Node, id: &str) -> Option<agora_core::AgentState> {
    node.supervisor
        .lock()
        .unwrap()
        .list()
        .into_iter()
        .find(|v| v.id.as_str() == id)
        .map(|v| v.state)
}

/// Every file below `dir` (not following links) whose bytes hold `needle`.
fn files_holding(dir: &Path, needle: &[u8]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(read) = std::fs::read_dir(dir) else {
        return found;
    };
    for e in read.flatten() {
        let path = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => found.extend(files_holding(&path, needle)),
            Ok(t)
                if t.is_file()
                    && std::fs::read(&path)
                        .is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle)) =>
            {
                found.push(path)
            }
            _ => {}
        }
    }
    found
}

/// A [`token_rig`] agent launched, the node dropped and the next one up: the new node, the agent's id, its pid and launch token.
fn launched_and_taken_up(rig: &Rig) -> (Node, String, u32, String) {
    let node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id));
    let launched = node
        .supervisor
        .lock()
        .unwrap()
        .report_token(&AgentId::new(&id))
        .expect("a token at launch");
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    wait_for("the launch's hooks file copied", || {
        rig.folder.join("launch-hooks.json").exists()
    });
    let pid = pid_of(&node, &id);
    drop(node);
    let node = rig.node();
    wait_for("the take-up", || {
        held(&node, &id) && pid_of(&node, &id) == pid
    });
    (node, id, pid, launched)
}

/// ADR-0118 Amendment E (t-12359): a run the next node takes up from the holder keeps its report token, so the hook command written at
/// its launch reports after the node restart, and a report numbered below the take-up is refused as stale. The token is written to no
/// file under the node's home or the agent's folder. Before the amendment the taken-up run had no token and every report was refused
/// (`disabled`) until its next launch.
#[test]
fn a_run_taken_up_after_a_node_restart_keeps_its_report_token_and_its_hooks_report() {
    if !holder_here() || cfg!(windows) {
        return;
    }
    let _serial = serial();
    let (rig, folder) = token_rig("token");
    let (node, id, _, launched) = launched_and_taken_up(&rig);
    assert_eq!(
        node.supervisor
            .lock()
            .unwrap()
            .report_token(&AgentId::new(&id))
            .as_deref(),
        Some(launched.as_str()),
        "the taken-up run keeps the token it was launched with"
    );
    // A report numbered 1 is older than the take-up: refused as stale, not as lacking a token.
    std::fs::write(folder.join("stale-now"), b"").unwrap();
    wait_for("the stale report's answer", || {
        folder.join("stale-answer").exists()
    });
    let answer: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(folder.join("stale-answer")).unwrap())
            .unwrap();
    assert_eq!(answer["error"]["data"]["reason"], "stale", "{answer}");
    assert_ne!(state_of(&node, &id), Some(agora_core::AgentState::Blocked));
    // The hook written at the launch reports after the take-up.
    std::fs::write(folder.join("report-now"), b"").unwrap();
    wait_for("the launch hook's report after the take-up", || {
        state_of(&node, &id) == Some(agora_core::AgentState::Blocked)
    });
    let on_disk = files_holding(&rig.root, launched.as_bytes());
    assert!(
        on_disk.is_empty(),
        "the report token is written to {on_disk:?}"
    );
}

/// t-19338: a run whose hooks the tool starts without a shell (`[hooks] windows_direct`) names its second file, `<agent>.direct.json`. The
/// next node's sweep leaves it with the agent it takes up, and a hook read from it then, started as the tool does, still reports.
/// PowerShell stands in for the tool: a program of Windows with version information, that product named in the manifest.
#[cfg(windows)]
#[test]
fn a_run_taken_up_keeps_the_hooks_file_its_tool_starts_without_a_shell() {
    let git_bash = agora_platform::status_line_shell(true, None);
    if !holder_here() || !matches!(git_bash, Some(agora_platform::StatusLineShell::GitBash(_))) {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("direct", &up_and_wait());
    let program = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let product = agora_platform::program_version(&program).unwrap().product;
    // The node in this process writes its own program (this test) into the commands; the real `agora` runs in its place, with the words
    // as the node wrote them.
    let script = rig.folder.join("agent.ps1");
    std::fs::write(
        &script,
        format!(
            "Set-Content -LiteralPath named.txt -Value $args[1]\n\
             Write-Output up\n\
             while (-not (Test-Path go)) {{ Start-Sleep -Milliseconds 100 }}\n\
             $hook = (Get-Content -Raw -LiteralPath $args[1] | ConvertFrom-Json).hooks.Notification[0].hooks[0]\n\
             $words = @($hook.args)\n\
             '{{}}' | & '{AGORA}' @words\n\
             Set-Content -LiteralPath answered.txt -Value \"$($words.Count) $LASTEXITCODE\"\n\
             Start-Sleep -Seconds 600\n"
        ),
    )
    .unwrap();
    let launch = serde_json::to_string(&[
        &*program.to_string_lossy(),
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &*script.to_string_lossy(),
    ])
    .unwrap();
    std::fs::write(
        rig.root.join("manifests/k.toml"),
        format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 57\n[process]\nlaunch = {launch}\n\
             [hooks]\nformat = \"claude_settings_json\"\nflag = [\"--settings\", \"{{hooks_file}}\"]\nwindows_shell = \"git_bash\"\n\
             windows_direct = {{ product = {product:?}, min_version = [1, 0, 0] }}\n\
             [[hooks.event]]\nname = \"Notification\"\nstate = \"blocked\"\n\
             [status_line]\nwindows_bash_env = \"CLAUDE_CODE_GIT_BASH_PATH\"\nformat = \"claude_settings_json\"\n\
             flag = [\"--settings\", \"{{settings_file}}\"]\n[[status_line.window]]\npercent = \"a\"\nresets = \"b\"\nminutes = 300\n",
        ),
    )
    .unwrap();
    let node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id));
    let named = || std::fs::read_to_string(rig.folder.join("named.txt")).unwrap_or_default();
    wait_for("the agent's start", || named().ends_with('\n'));
    let file = rig.root.join(format!("data/hooks/{id}.direct.json"));
    assert_eq!(Path::new(named().trim()), file);
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    let pid = pid_of(&node, &id);
    drop(node);
    let gone = rig.root.join("data/hooks/agent-999.direct.json");
    std::fs::write(&gone, "{}").unwrap();
    let node = rig.node();
    wait_for("the take-up", || {
        held(&node, &id) && pid_of(&node, &id) == pid
    });
    assert!(file.exists(), "the file of a run taken up stays");
    assert!(!gone.exists(), "the file of an agent that is gone goes");
    assert_ne!(state_of(&node, &id), Some(agora_core::AgentState::Blocked));
    std::fs::write(rig.folder.join("go"), b"").unwrap();
    wait_for("the hook's report after the take-up", || {
        state_of(&node, &id) == Some(agora_core::AgentState::Blocked)
    });
    let answered = || std::fs::read_to_string(rig.folder.join("answered.txt")).unwrap_or_default();
    wait_for("the hook's end", || answered().ends_with('\n'));
    assert!(answered().trim().ends_with(" 0"), "{}", answered());
}

/// t-13632: the supervision loop writes what it sees of an agent only over the record of the same run. An agent the next node takes up
/// from the holder has the run its start wrote down, and one whose record has no run (an older version wrote it) is written too: what
/// is wrong in the record is put right by the loop in both.
#[test]
fn what_the_loop_sees_of_a_run_taken_up_is_still_written() {
    if !holder_here() || cfg!(windows) {
        return;
    }
    let _serial = serial();
    let (rig, _folder) = token_rig("still-written");
    let (node, id, pid, _) = launched_and_taken_up(&rig);
    let seen = |node: &Node| {
        let views = node.supervisor.lock().unwrap().list();
        let view = views.iter().find(|v| v.id.as_str() == id).unwrap();
        (view.run_id, view.picked)
    };
    let put_right = |node: &Node, what: &str| {
        let (_, picked) = seen(node);
        assert!(node.ledger.set_picked(&id, !picked, 1));
        wait_for(what, || node.ledger.get(&id).unwrap().picked == picked);
    };
    let (run, _) = seen(&node);
    assert!(run.is_some());
    assert_eq!(
        node.ledger.get(&id).unwrap().run,
        run,
        "the start's own run"
    );
    put_right(&node, "the record of the run taken up");
    drop(node);

    let file = rig.root.join("data/sessions/ledger.json");
    let mut ledger: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for e in ledger["entries"].as_array_mut().unwrap() {
        assert!(e.as_object_mut().unwrap().remove("run").is_some());
    }
    std::fs::write(&file, ledger.to_string()).unwrap();
    let node = rig.node();
    wait_for("the second take-up", || {
        held(&node, &id) && pid_of(&node, &id) == pid
    });
    assert_eq!(node.ledger.get(&id).unwrap().run, None);
    put_right(&node, "the record without a run");
}

/// Who owns `/proc/<pid>/environ` of a process a holder that is not dumpable has just started, once it is `me`, or after ten seconds
/// whoever it is then. The start is answered when the program's `exec` closes the starter's close-on-exec pipe, and the kernel does that
/// a moment before it makes the new program dumpable again: read at once, the entry can still be root's (seen in CI).
#[cfg(target_os = "linux")]
fn owner_when_started(pid: u32, me: u32) -> u32 {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let entry = std::fs::metadata(format!("/proc/{pid}/environ")).unwrap();
        let owner = std::os::unix::fs::MetadataExt::uid(&entry);
        if owner == me || Instant::now() >= end {
            return owner;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// ADR-0118 Amendment E: the holder is not dumpable once it keeps a report token: its `/proc` entry belongs to root, so no core is
/// written and no process of the user reads its memory there. Before any token it is as before (its descriptors can be checked).
#[cfg(target_os = "linux")]
#[test]
fn the_holder_is_not_dumpable_once_it_keeps_a_token() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let owner = |rig: &Rig| {
        let holder: u32 = std::fs::read_to_string(rig.hold_pid_file())
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let meta = std::fs::metadata(format!("/proc/{holder}/environ")).unwrap();
        std::os::unix::fs::MetadataExt::uid(&meta)
    };
    // A kind without hooks gets no token: the holder stays as it was.
    let plain = Rig::new("dump-plain", &up_and_wait());
    let node = plain.node();
    let _ = plain.launch(&node);
    assert_ne!(
        owner(&plain),
        0,
        "the holder was made not dumpable though it keeps no token"
    );
    drop(node);
    let (rig, _) = token_rig("dump");
    let node = rig.node();
    let _ = rig.launch(&node);
    assert_eq!(
        owner(&rig),
        0,
        "the holder is still dumpable though it keeps a token"
    );
    // agent-249's S1: an agent the holder starts after that gets its own setting back when it runs its program (the kernel resets it
    // at `execve`): its `/proc` entry is the user's.
    let later = rig.launch(&node);
    let me = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata("/proc/self").unwrap());
    assert_eq!(
        owner_when_started(pid_of(&node, &later), me),
        me,
        "an agent started after the first token is not dumpable"
    );
}

fn agora(rig: &Rig, args: &[&str]) -> (bool, String) {
    let out = Command::new(AGORA)
        .args(args)
        .env("AGORA_HOME", &rig.root)
        .env("AGORA_LANG", "en")
        .output()
        .expect("run agora");
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

#[test]
fn down_keeps_the_agents_and_down_agents_stops_them() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("down", &up_and_wait());
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("the agent", || screen(&node, &id).contains("up"));
    let pid = pid_of(&node, &id);
    wait_for("the holder to say it keeps one", || {
        std::fs::read_to_string(rig.hold_pid_file()).is_ok_and(|t| t.trim_end().ends_with(" 1"))
    });
    let holder: u32 = std::fs::read_to_string(rig.hold_pid_file())
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse().ok())
        .expect("the holder's pid");
    drop(node);
    // No lock names a live node any more (the test process stands for it); `agora down` finds only the holder.
    std::fs::remove_file(rig.root.join("run/node.lock")).expect("lock");

    let (ok, text) = agora(&rig, &["down"]);
    assert!(ok, "{text}");
    assert!(text.contains("1 agent keeps running"), "{text}");
    assert!(alive(pid), "plain `agora down` ended an agent");

    let (ok, text) = agora(&rig, &["down", "--agents"]);
    assert!(ok, "{text}");
    assert!(text.contains("Stopped 1 agent"), "{text}");
    wait_for("the agent to end", || !alive(pid));
    // The holder ends a moment after its last agent (CI run on a396ff13 looked at once and found it still there).
    wait_for("the holder to end", || !alive(holder));
    // Asked to stop (`SIGTERM` on Unix, its stop event on Windows), the holder ends its agents and removes its file.
    assert!(!rig.hold_pid_file().exists(), "the holder left its file");
}

/// F517804: an agent that outlives its keeper (it runs as another user, so the kill was refused) is not said to be stopped. A shell
/// stands for the keeper: it ends when asked, and its child does not.
#[cfg(unix)]
#[test]
fn down_agents_does_not_call_an_agent_stopped_that_still_runs() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("left", &up_and_wait());
    std::fs::remove_file(rig.root.join("run/node.lock")).expect("lock");
    let mut keeper = Command::new("/bin/sh")
        .args(["-c", "sleep 60 & echo $!; wait"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("keeper");
    let mut line = String::new();
    let mut out = std::io::BufReader::new(keeper.stdout.take().expect("stdout"));
    std::io::BufRead::read_line(&mut out, &mut line).expect("the agent's pid");
    let agent: u32 = line.trim().parse().expect("a pid");
    let started = agora_platform::process_start_time(agent).expect("the agent");
    let (pid, start) = (
        keeper.id(),
        agora_platform::process_start_time(keeper.id()).expect("start"),
    );
    std::fs::write(rig.hold_pid_file(), format!("{pid} {start} 1\n")).expect("hold.pid");
    // Collected as it ends, so that it is gone for the command.
    let reaped = std::thread::spawn(move || keeper.wait());
    let (ok, text) = agora(&rig, &["down", "--agents"]);
    let runs = agora_platform::process_start_time(agent) == Some(started);
    let _ = agora_platform::terminate_if_started(agent, started);
    let _ = reaped.join();
    let _ = std::fs::remove_file(rig.hold_pid_file());
    assert!(
        runs,
        "the test's own premise: the agent outlived its keeper"
    );
    assert!(!ok && !text.contains("Stopped 1 agent"), "{text}");
    assert!(text.contains("still running"), "{text}");
}

/// ADR-0202 decision 2: `agora down --agents` beside a holder that never answers (stopped with a signal) ends the agents the ledger
/// proves, with what they started in their group though it ignores being asked, then the holder; an agent whose recorded process
/// is another one now is sent nothing and named (both ignore the hangup their terminal's end is).
#[cfg(unix)]
#[test]
fn down_agents_ends_what_a_silent_keeper_keeps_and_names_what_it_cannot_prove() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "forced",
        &agent(
            "trap '' HUP; (trap '' TERM; echo child-$(exec sh -c 'echo $PPID')-; while :; do sleep 1; done) & echo up; wait",
            "",
        ),
    );
    let node = rig.node();
    let (first, second) = (rig.launch(&node), rig.launch(&node));
    let child_of = |id: &str| {
        wait_for("the child", || screen(&node, id).contains("child-"));
        let text = screen(&node, id);
        let after = text.split("child-").nth(1).expect("its number").to_string();
        after
            .split('-')
            .next()
            .and_then(|p| p.trim().parse::<u32>().ok())
            .expect("a number")
    };
    let (child, other_child) = (child_of(&first), child_of(&second));
    let (pid, other) = (pid_of(&node, &first), pid_of(&node, &second));
    wait_for("both in the ledger", || {
        [&first, &second].iter().all(|id| {
            node.ledger
                .get(id)
                .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
        })
    });
    let started = node.ledger.get(&second).expect("entry").process_started;
    drop(node);
    let holder: u32 = std::fs::read_to_string(rig.hold_pid_file())
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse().ok())
        .expect("the holder's pid");
    std::fs::remove_file(rig.root.join("run/node.lock")).expect("lock");
    // The second agent's record names another process than the one that runs under its number.
    let ledger = rig.root.join("data/sessions/ledger.json");
    // That entry alone: two agents started within one clock tick have the same start time, and the first one's record stays right.
    let text = std::fs::read_to_string(&ledger).expect("the ledger");
    let mut all: serde_json::Value = serde_json::from_str(&text).expect("the ledger's JSON");
    let entry = all["entries"]
        .as_array_mut()
        .expect("its entries")
        .iter_mut()
        .find(|e| e["agent_id"] == second.as_str())
        .expect("the second agent's entry");
    assert_eq!(entry["process_started"], started, "the test's own premise");
    entry["process_started"] = (started + 1).into();
    std::fs::write(&ledger, all.to_string()).expect("the ledger");
    let signal = |name: &str, pid: u32| {
        let done = Command::new("kill").args([name, &pid.to_string()]).status();
        assert!(done.expect("kill").success());
    };
    signal("-STOP", holder);

    let (ok, text) = agora(&rig, &["down", "--agents"]);
    let now = [pid, child, other, other_child, holder].map(alive);
    for (p, runs) in [pid, child, other, other_child, holder].iter().zip(now) {
        if runs {
            signal("-KILL", *p);
        }
    }
    assert_eq!(now, [false, false, true, true, false], "{text}");
    assert!(!ok, "one was left: {text}");
    assert!(
        text.contains(&format!("Ended agent {first} (process {pid})")),
        "{text}"
    );
    assert!(
        text.contains(&format!("Sent nothing to agent {second}"))
            && text.contains(&other.to_string()),
        "{text}"
    );
    assert!(text.contains("Ended the agents' keeper"), "{text}");
}

/// The holder's process id, from its file.
#[cfg(unix)]
fn keeper_of(rig: &Rig) -> u32 {
    std::fs::read_to_string(rig.hold_pid_file())
        .ok()
        .and_then(|t| t.split_whitespace().next()?.parse().ok())
        .expect("the holder's pid")
}

/// A holder stopped with `SIGSTOP`, going on when dropped, however the test ends.
#[cfg(unix)]
struct Stopped(u32);

#[cfg(unix)]
impl Stopped {
    fn new(pid: u32) -> Self {
        let done = Command::new("kill")
            .args(["-STOP", &pid.to_string()])
            .status();
        assert!(done.expect("kill").success());
        Self(pid)
    }
}

#[cfg(unix)]
impl Drop for Stopped {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-CONT", &self.0.to_string()])
            .status();
    }
}

#[cfg(unix)]
fn stop_agent(node: &Node, id: &str) -> Result<(), v1::ErrorInfo> {
    Client::connect(node.socket().unwrap())
        .expect("control")
        .call(Cmd::AgentStop(v1::AgentStop {
            agent_id: id.into(),
            ..Default::default()
        }))
        .unwrap()
        .map(|_| ())
}

/// The node's start ends an agent of the keeper that it does not know. A keeper that is late just then keeps the others: the node goes on
/// with them through it, and so does the next node.
#[cfg(unix)]
#[test]
fn an_agent_that_could_not_be_ended_at_the_start_costs_the_others_nothing() {
    use agora_node::holder::HolderHub;
    use agora_node::holder_link::{AgentInfo, AgentState, Held, StartRequest, TerminalInfo};
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("notended", &answering());
    let node = rig.node();
    let id = rig.launch(&node);
    all_answer(&node, &[&id], "one");
    wait_for("the keeper in the ledger", || {
        node.ledger.get(&id).is_some_and(|e| e.holder_pid != 0)
    });
    let first = pid_of(&node, &id);
    drop(node);
    let node = rig.node();
    assert_eq!(pid_of(&node, &id), first, "taken up");
    let hub = node.holder_hub().expect("a hub");
    let session = hub.holding(&id).expect("its session");
    // One that the node does not know.
    let (stray, _terminal) = session
        .start(&StartRequest {
            agent: "stray".into(),
            argv: vec!["sleep".into(), "600".into()],
            env: vec![("PATH".into(), "/usr/bin:/bin".into())],
            cols: 80,
            rows: 24,
            ..StartRequest::default()
        })
        .expect("the stray agent");
    let handed = Held {
        snapshot: None,
        info: TerminalInfo {
            info: AgentInfo {
                agent: "stray".into(),
                pid: stray,
                state: AgentState::Running,
            },
            buffer_dropped: false,
            buffer: Vec::new(),
        },
        terminal: None,
        token: None,
    };
    let keeper = Stopped::new(session.pid);
    // What the start does with it.
    assert!(!HolderHub::end_unadopted(&session, vec![handed]));
    hub.retire_session(&session);
    drop(keeper);
    wait_for("the keeper's answer", || session.late().is_none());
    wait_for("the stray agent's end", || !alive(stray));
    // Several passes of the loop.
    std::thread::sleep(Duration::from_secs(2));
    let found = hub.holding(&id).is_some();
    let noted = node.ledger.get(&id).is_some_and(|e| e.holder_pid != 0);
    let second = rig.launch(&node);
    let second_held = held(&node, &second);
    drop((session, hub));
    drop(node);
    let node = rig.node();
    let taken_up = alive(first)
        && node
            .supervisor
            .lock()
            .unwrap()
            .agent_pids()
            .iter()
            .any(|(a, p)| a.as_str() == id && *p == first);
    assert_eq!(
        (found, noted, second_held, taken_up),
        (true, true, true, true),
        "(its keeper is known, the ledger names it, a new agent goes there, the next node takes it up)"
    );
    all_answer(&node, &[&id, &second], "two");
}

/// The processes that ever began as an agent of `rig` ([`noting`]).
#[cfg(unix)]
fn noted(rig: &Rig) -> Vec<u32> {
    std::fs::read_to_string(rig.folder.join("began"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect()
}

/// An agent that notes its process and then answers each line it is given.
#[cfg(unix)]
fn noting() -> Vec<String> {
    agent(
        "echo $$ >> began; echo ready; while read a; do echo got-$a; done",
        "",
    )
}

/// ADR-0202 decision 1: a holder that answers late costs nobody an agent. Its agents run on and can be typed to; a start and a stop are
/// refused with a reason, at once after the first; the agent of the start whose answer came late is ended; then all works as before.
#[cfg(unix)]
#[test]
fn a_keeper_that_answers_late_costs_no_agent() {
    late_costs_no_agent("late", &noting());
}

/// The same with a start larger than a system's own socket buffer takes from a holder that reads nothing (macOS 8 KiB; Linux about
/// 98 KiB in the link's pieces): it goes out whole all the same, so the answer is waited for and the link is not given up.
#[cfg(unix)]
#[test]
fn a_large_start_to_a_late_keeper_costs_no_agent() {
    let mut launch = noting();
    // One argument the agent never looks at; Linux takes at most 128 KiB in one.
    launch.push("x".repeat(120_000));
    late_costs_no_agent("big", &launch);
}

#[cfg(unix)]
fn late_costs_no_agent(tag: &str, launch: &[String]) {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(tag, launch);
    let node = rig.node();
    let ids = [rig.launch(&node), rig.launch(&node)];
    for id in &ids {
        wait_for("ready", || screen(&node, id).contains("ready"));
    }
    let pids = ids.each_ref().map(|id| pid_of(&node, id));
    let keeper = keeper_of(&rig);
    let stopped = Stopped::new(keeper);

    // Three starts at once, all before anything is known to be late: one asks the holder, and the others, which wait for the link
    // meanwhile, end with it. None asks once more or waits a time of its own.
    let asked = Instant::now();
    std::thread::scope(|s| {
        let starts = [(); 3].map(|()| s.spawn(|| rig.try_launch(&node, &[])));
        for start in starts {
            let refused = start.join().unwrap().expect_err("a late holder");
            assert_eq!(refused.code, "agent.keeper_late", "{refused:?}");
            assert_eq!(
                refused.params.get("since").and_then(|p| p.value.clone()),
                Some(v1::param_value::Value::Str("short".into()))
            );
        }
    });
    assert!(asked.elapsed() < Duration::from_secs(18), "waited twice");
    let asked = Instant::now();
    for r in [
        rig.try_launch(&node, &[]).map(|_| ()),
        stop_agent(&node, &ids[0]),
    ] {
        assert_eq!(r.expect_err("still late").code, "agent.keeper_late");
    }
    assert!(asked.elapsed() < Duration::from_secs(5), "waited again");
    for id in &ids {
        type_into(&node, id, &format!("one{ENTER}"));
        wait_for("its answer while the holder is late", || {
            screen(&node, id).contains("got-one")
        });
    }
    // Past the 10 s in which the old link was given up, with the ticks that found the agents ended then.
    std::thread::sleep(Duration::from_secs(3));
    drop(stopped);

    // The late start's agent is ended, and the first start that is taken after it runs in the holder.
    let third = {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            match rig.try_launch(&node, &[]) {
                Ok(id) => break id,
                Err(e) if e.code == "agent.keeper_late" && Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => panic!("{e:?}"),
            }
        }
    };
    wait_for("the third agent", || {
        screen(&node, &third).contains("ready")
    });
    assert!(held(&node, &third), "it did not run in the holder");
    let third_pid = pid_of(&node, &third);
    assert_eq!(keeper_of(&rig), keeper);
    for (id, pid) in ids.iter().zip(pids) {
        assert!(alive(pid), "an agent was ended");
        assert_eq!(pid_of(&node, id), pid, "started again");
    }
    // Only the late start's agent may have begun beside the three, and it is gone.
    assert!(noted(&rig).len() <= 4, "a second start was asked");
    for p in noted(&rig) {
        assert!(
            pids.contains(&p) || p == third_pid || !alive(p),
            "a process of a refused start runs on"
        );
    }
    stop_agent(&node, &ids[0]).expect("a stop after it");
    wait_for("the stopped agent to end", || !alive(pids[0]));
    assert!(alive(pids[1]));
}

/// Two agents in a holder that says nothing when the next node starts: that node, how long its start took, and the agents' processes.
/// `meanwhile` is run beside the start, from its beginning on, with the holder's process.
#[cfg(unix)]
fn start_beside_a_silent_keeper(
    rig: &Rig,
    meanwhile: impl FnOnce(u32) + Send,
) -> (Node, Duration, [(String, u32); 2]) {
    let node = rig.node();
    let agents = [(); 2].map(|()| {
        let id = rig.launch(&node);
        wait_for("ready", || screen(&node, &id).contains("ready"));
        wait_for("the holder in the ledger", || {
            node.ledger
                .get(&id)
                .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
        });
        let pid = pid_of(&node, &id);
        (id, pid)
    });
    let keeper = keeper_of(rig);
    drop(node);
    let stopped = Stopped::new(keeper);
    let began = Instant::now();
    let (node, took) = std::thread::scope(|s| {
        s.spawn(|| {
            meanwhile(keeper);
            drop(stopped);
        });
        let node = rig.node();
        (node, began.elapsed())
    });
    (node, took, agents)
}

/// The agents are the node's as before: the same processes, none started twice, and they answer.
#[cfg(unix)]
fn taken_up(rig: &Rig, node: &Node, agents: &[(String, u32)], word: &str) {
    for (id, pid) in agents {
        assert!(held(node, id), "{id} was not taken up");
        assert_eq!(pid_of(node, id), *pid);
        type_into(node, id, &format!("{word}{ENTER}"));
        wait_for("its answer", || {
            screen(node, id).contains(&format!("got-{word}"))
        });
    }
    assert_eq!(noted(rig).len(), agents.len(), "one was started again");
}

/// t-13472: the holder of this home's agents answers the start of the node only after `silent`: the start waits, and has them all.
#[cfg(unix)]
fn a_start_waits_for_a_keeper_silent_for(tag: &str, silent: Duration) {
    let rig = Rig::new(tag, &noting());
    let (node, took, agents) = start_beside_a_silent_keeper(&rig, |_| std::thread::sleep(silent));
    taken_up(&rig, &node, &agents, "one");
    assert!(took < silent + Duration::from_secs(5), "{took:?}");
    // One node and one link: the holder is the same, and a new agent runs in it too.
    let third = rig.launch(&node);
    assert!(held(&node, &third), "it did not run in the holder");
}

/// Past the time a start has, the node comes up without them; they run on, nothing is ended, and the next start has them.
#[cfg(unix)]
fn a_start_beside_a_keeper_silent_for_45_s_leaves_its_agents_to_the_next() {
    let rig = Rig::new("wait45", &noting());
    let (node, took, agents) =
        start_beside_a_silent_keeper(&rig, |_| std::thread::sleep(Duration::from_secs(45)));
    assert!(took < Duration::from_secs(40), "{took:?}");
    for (id, pid) in &agents {
        assert!(alive(*pid), "an agent was ended");
        let e = node.ledger.get(id).expect("its entry");
        assert!(e.interrupted() && e.still_running(), "{e:?}");
    }
    drop(node);
    let node = rig.node();
    taken_up(&rig, &node, &agents, "two");
}

/// A holder that dies while a start waits for it is not waited for any longer.
#[cfg(unix)]
fn a_start_does_not_wait_on_for_a_keeper_that_died() {
    let rig = Rig::new("waitdies", &noting());
    let (node, took, _) = start_beside_a_silent_keeper(&rig, |keeper| {
        std::thread::sleep(Duration::from_secs(14));
        let done = Command::new("kill")
            .args(["-KILL", &keeper.to_string()])
            .status();
        assert!(done.expect("kill").success());
    });
    assert!(took > Duration::from_secs(13), "it did not wait: {took:?}");
    assert!(took < Duration::from_secs(20), "{took:?}");
    let id = rig.launch(&node);
    wait_for("a new agent", || screen(&node, &id).contains("ready"));
}

/// A holder that keeps no agent of this node is waited for no longer than before.
#[cfg(unix)]
fn a_start_does_not_wait_on_for_a_keeper_without_a_living_agent() {
    let rig = Rig::new("waitnone", &noting());
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("ready", || screen(&node, &id).contains("ready"));
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    let pid = pid_of(&node, &id);
    let keeper = keeper_of(&rig);
    drop(node);
    let stopped = Stopped::new(keeper);
    let done = Command::new("kill")
        .args(["-KILL", &pid.to_string()])
        .status();
    assert!(done.expect("kill").success());
    let began = Instant::now();
    let node = rig.node();
    let took = began.elapsed();
    drop(stopped);
    drop(node);
    assert!(took < Duration::from_secs(15), "{took:?}");
}

/// Each in a home of its own, beside each other: they mostly wait.
#[cfg(unix)]
#[test]
fn a_start_beside_a_silent_keeper_waits_where_it_pays() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let runs: [(&str, fn()); 5] = [
        ("silent for 15 s", || {
            a_start_waits_for_a_keeper_silent_for("wait15", Duration::from_secs(15));
        }),
        ("silent for 25 s", || {
            a_start_waits_for_a_keeper_silent_for("wait25", Duration::from_secs(25));
        }),
        (
            "silent for 45 s",
            a_start_beside_a_keeper_silent_for_45_s_leaves_its_agents_to_the_next,
        ),
        ("dies", a_start_does_not_wait_on_for_a_keeper_that_died),
        (
            "no living agent",
            a_start_does_not_wait_on_for_a_keeper_without_a_living_agent,
        ),
    ];
    let bad: Vec<_> = runs
        .map(|(what, run)| (what, std::thread::spawn(run)))
        .into_iter()
        .filter_map(|(what, run)| run.join().is_err().then_some(what))
        .collect();
    assert!(bad.is_empty(), "failed: {bad:?}");
}

/// ADR-0202 decision 1: a node that ends while its holder is late leaves the agents to the next one, which takes them all up; the agent
/// of a start whose answer nobody waited for runs on for nobody.
#[cfg(unix)]
#[test]
fn a_node_that_ends_while_its_keeper_is_late_leaves_the_agents_to_the_next() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("lateend", &noting());
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("ready", || screen(&node, &id).contains("ready"));
    let pid = pid_of(&node, &id);
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    let stopped = Stopped::new(keeper_of(&rig));
    let refused = rig.try_launch(&node, &[]).expect_err("a late holder");
    assert_eq!(refused.code, "agent.keeper_late", "{refused:?}");
    drop(node);
    drop(stopped);
    let node = rig.node();
    assert_eq!(pid_of(&node, &id), pid, "taken up");
    type_into(&node, &id, &format!("one{ENTER}"));
    wait_for("its answer", || screen(&node, &id).contains("got-one"));
    wait_for("the late start's agent to end", || {
        noted(&rig).iter().all(|p| *p == pid || !alive(*p))
    });
}

/// ADR-0210 beside a holder that does not answer (ADR-0202 decision 1): no agent is said to be paused, since it runs on; none is ended
/// when the holder answers again, and a new pause stops them.
#[cfg(unix)]
#[test]
fn a_pause_beside_a_silent_keeper_says_that_no_agent_was_stopped() {
    use agora_node::pause::{Pause, Phase, Row};
    use agora_node::pause_run::{Ask, Person};
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("latepause", &noting());
    let node = rig.node();
    let ids = [rig.launch(&node), rig.launch(&node)];
    for id in &ids {
        wait_for("ready", || screen(&node, id).contains("ready"));
    }
    let pids = ids.each_ref().map(|id| pid_of(&node, id));
    let run = std::sync::Arc::clone(node.supervisor.lock().unwrap().pauses());
    let pause = |name: &str| {
        let ask = Ask {
            id: name.into(),
            scope: None,
            by: Person {
                id: "person:p".into(),
                name: "P".into(),
            },
            text: String::new(),
            off_text: String::new(),
            go_on: false,
            wait: Duration::from_secs(600),
        };
        assert_eq!(run.open(ask, Instant::now()), Ok(true));
        wait_for("the agents seen", || run.rows(name).len() == 2);
        run.change(name, Pause::stop_now).unwrap();
        wait_for("the end of the pause's stops", || {
            let rows = run.rows(name);
            rows.len() == 2
                && rows
                    .iter()
                    .all(|r| matches!(r.1, Row::Paused | Row::NotStopped))
        });
        run.rows(name)
    };
    let stopped = Stopped::new(keeper_of(&rig));
    let rows = pause("p1");
    assert!(rows.iter().all(|r| r.1 == Row::NotStopped), "{rows:?}");
    drop(stopped);
    std::thread::sleep(Duration::from_secs(1));
    for id in &ids {
        type_into(&node, id, &format!("one{ENTER}"));
        wait_for("its answer", || screen(&node, id).contains("got-one"));
    }
    assert!(pids.into_iter().all(alive));
    wait_for("the first pause's end", || {
        run.phase("p1") != Some(Phase::Stopping)
    });
    let rows = pause("p2");
    assert!(rows.iter().all(|r| r.1 == Row::Paused), "{rows:?}");
    wait_for("both ended", || !pids.into_iter().any(alive));
}

/// ADR-0202 decision 1 point 4: a holder that ends while it is late is gone, as one that ends at any other time.
#[cfg(unix)]
#[test]
fn a_keeper_that_ends_while_it_is_late_is_gone() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("lategone", &noting());
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("ready", || screen(&node, &id).contains("ready"));
    let first = pid_of(&node, &id);
    let keeper = keeper_of(&rig);
    let stopped = Stopped::new(keeper);
    let refused = rig.try_launch(&node, &[]).expect_err("a late holder");
    assert_eq!(refused.code, "agent.keeper_late", "{refused:?}");
    let done = Command::new("kill")
        .args(["-KILL", &keeper.to_string()])
        .status();
    assert!(done.expect("kill").success());
    std::mem::forget(stopped);
    wait_for("the agent started again", || {
        node.supervisor
            .lock()
            .unwrap()
            .agent_pids()
            .iter()
            .any(|(a, p)| a.as_str() == id && *p != first)
    });
    let second = rig.launch(&node);
    wait_for("a start after it", || {
        screen(&node, &second).contains("ready")
    });
}

/// A node that started, ran an agent and stopped; then `change` is done to what the next node will find; then a node starts. Returns the
/// agent's pid.
fn next_node_finds(tag: &str, change: impl FnOnce(&Rig)) -> (Rig, Node, u32) {
    next_node_finds_of(tag, |rig, _| change(rig))
}

/// [`next_node_finds`], `change` given the agent's pid too.
fn next_node_finds_of(tag: &str, change: impl FnOnce(&Rig, u32)) -> (Rig, Node, u32) {
    let rig = Rig::new(tag, &up_and_wait());
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("the agent", || screen(&node, &id).contains("up"));
    let pid = pid_of(&node, &id);
    // Both, here and wherever this is asked: they are two writes, and a node that ends between them leaves an entry with one alone.
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    drop(node);
    std::thread::sleep(Duration::from_millis(300));
    assert!(alive(pid));
    change(&rig, pid);
    let node = rig.node();
    (rig, node, pid)
}

/// An agent the holder kept that the next node does not take up (nothing in the ledger knows it) must not be
/// left attached and unread: the attach made the holder stop reading it, so it would block on a full terminal for good. It is ended.
#[test]
fn a_held_agent_the_ledger_does_not_know_is_ended_not_left_unread() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let (rig, node, pid) = next_node_finds("unknown", |rig| {
        for f in ["ledger.json", "ledger-last.json"] {
            std::fs::remove_file(rig.root.join("data/sessions").join(f)).expect("ledger");
        }
    });
    wait_for("the unknown agent to be ended", || !alive(pid));
    wait_for("the holder to end", || !rig.hold_pid_file().exists());
    // The holder is usable for the next agent.
    let id = rig.launch(&node);
    assert!(held(&node, &id));
}

/// ADR-0079 Amendment A: a list that was damaged or is gone costs no running agent: the second copy names the very process.
#[test]
fn a_held_agent_is_taken_up_from_the_second_copy_of_a_lost_list() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    for damaged in [true, false] {
        let (rig, node, pid) = next_node_finds("copy", |rig| {
            let list = rig.root.join("data/sessions/ledger.json");
            if damaged {
                std::fs::write(&list, "{broken").expect("ledger");
            } else {
                std::fs::remove_file(&list).expect("ledger");
            }
        });
        let id = node.ledger.entries()[0].agent_id.clone();
        assert!(alive(pid) && held(&node, &id), "damaged: {damaged}");
        assert_eq!(pid_of(&node, &id), pid);
        let entry = node.ledger.get(&id).unwrap();
        assert!(!entry.interrupted() && !entry.from_copy);
        // Its next id is above every one that may have been given, and the next start finds the agent in the list as before.
        drop(node);
        let node = rig.node();
        assert_eq!(pid_of(&node, &id), pid);
        assert_ne!(rig.launch(&node), id);
    }
}

/// ADR-0079 Amendment A: an entry of the copy does not stand for another process than the one it names, nor for one a stop was asked for.
#[test]
fn an_agent_the_second_copy_does_not_name_exactly_is_ended() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    for (tag, key, value) in [
        ("copy-other", "process_started", serde_json::json!(1)),
        ("copy-none", "pid", serde_json::json!(0)),
        ("copy-stop", "stop_asked", serde_json::json!(true)),
    ] {
        let (_rig, node, pid) = next_node_finds(tag, |rig| {
            let folder = rig.root.join("data/sessions");
            std::fs::remove_file(folder.join("ledger.json")).expect("ledger");
            // No row of the start: a node that stopped before it wrote the process still has one, which names it (the test below).
            let _ = std::fs::remove_file(rig.root.join("data/spawned-processes.json"));
            let copy = folder.join("ledger-last.json");
            let mut v: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&copy).expect("copy")).expect("json");
            assert!(v["entries"][0].get("pid").is_some());
            v["entries"][0][key] = value.clone();
            std::fs::write(&copy, v.to_string()).expect("copy");
        });
        wait_for("the agent to be ended", || !alive(pid));
        assert!(node.supervisor.lock().unwrap().list().is_empty(), "{tag}");
    }
}

/// ADR-0079 Amendment C: an agent started just before its node went, whose process the copy does not name yet. The row its start left in
/// the spawn record names it: that very process is taken up, another one, or none, is ended. An entry that names a process is judged by
/// it alone, whatever a row says.
#[test]
fn the_second_copy_without_a_process_goes_by_the_starts_own_row() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    // What the copy's entry says of its process, what the row adds to its start time, whose row it is, and whether it is taken up.
    for (tag, named, off, whose, taken) in [
        ("row", false, 0, "agent-1", true),
        ("row-other", false, 1, "agent-1", false),
        ("row-anothers", false, 0, "agent-2", false),
        ("row-named", true, 0, "agent-1", false),
    ] {
        let (_rig, node, pid) = next_node_finds_of(tag, |rig, pid| {
            let folder = rig.root.join("data/sessions");
            std::fs::remove_file(folder.join("ledger.json")).expect("ledger");
            let copy = folder.join("ledger-last.json");
            let mut v: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&copy).expect("copy")).expect("json");
            let e = &mut v["entries"][0];
            assert_eq!(e["agent_id"], "agent-1");
            let holder = e["holder_pid"].as_u64().expect("holder");
            assert_ne!(holder, 0);
            // The agent's process as it runs now: its entry may not name it yet.
            let now = agora_platform::process_identity(pid).expect("identity");
            e["pid"] = serde_json::json!(if named { pid } else { 0 });
            e["process_started"] = serde_json::json!(u64::from(named));
            std::fs::write(&copy, v.to_string()).expect("copy");
            let row = serde_json::json!([{
                "agent": whose, "pid": pid, "group": now.group, "started": now.started + off,
                "boot": now.boot, "name": now.name, "before_ms": 1,
            }]);
            std::fs::write(
                rig.root.join("data/spawned-processes.json"),
                row.to_string(),
            )
            .expect("row");
        });
        if taken {
            let id = node.ledger.entries()[0].agent_id.clone();
            assert!(alive(pid) && held(&node, &id), "{tag}");
            assert_eq!(pid_of(&node, &id), pid);
            wait_for("its process in the ledger", || {
                node.ledger
                    .get(&id)
                    .is_some_and(|e| e.pid == pid && !e.from_copy)
            });
        } else {
            wait_for("the agent to be ended", || !alive(pid));
        }
    }
}

/// The same with a real start: a slow `systemd-run`, which the agent's process still is while the node writes the holder and stops.
#[cfg(target_os = "linux")]
#[test]
fn an_agent_whose_scope_helper_is_slow_is_taken_up_from_the_second_copy() {
    use std::os::unix::fs::PermissionsExt as _;
    let scopes = Command::new("systemd-run")
        .args(["--user", "--scope", "--quiet", "--collect", "--", "true"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let real = std::env::var_os("PATH").and_then(|p| {
        std::env::split_paths(&p)
            .map(|d| d.join("systemd-run"))
            .find(|f| f.is_file())
    });
    let (true, true, Some(real)) = (holder_here(), scopes, real) else {
        return;
    };
    let _serial = serial();
    let bin = std::env::temp_dir().join(format!("agora-hn-slow-{}", std::process::id()));
    std::fs::create_dir_all(&bin).expect("bin");
    let slow = bin.join("systemd-run");
    std::fs::write(
        &slow,
        format!("#!/bin/sh\nsleep 0.2\nexec '{}' \"$@\"\n", real.display()),
    )
    .expect("helper");
    std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).expect("mode");
    let before = PathBefore(std::env::var_os("PATH"));
    let path = std::iter::once(bin.clone())
        .chain(before.0.iter().flat_map(std::env::split_paths))
        .collect::<Vec<_>>();
    std::env::set_var("PATH", std::env::join_paths(path).expect("path"));
    for _ in 0..3 {
        let (_rig, node, pid) = next_node_finds("slow", |rig| {
            std::fs::write(rig.root.join("data/sessions/ledger.json"), "{broken").expect("ledger");
        });
        let id = node.ledger.entries()[0].agent_id.clone();
        assert!(alive(pid) && held(&node, &id));
        assert_eq!(pid_of(&node, &id), pid);
    }
    drop(before);
    let _ = std::fs::remove_dir_all(&bin);
}

/// t-13863: a folder deleted under a running agent ends it no more at a node's start than it does while a node runs: it is taken up, is
/// read, and the person can stop it.
#[test]
fn a_held_agent_whose_folder_is_deleted_is_taken_up_and_can_be_stopped() {
    // Windows does not remove a folder a running process works in (sharing violation), so an agent's folder cannot go while it runs
    // there.
    if !holder_here() || cfg!(windows) {
        return;
    }
    let _serial = serial();
    let (rig, node, pid) = next_node_finds("nofolder", |rig| {
        std::fs::remove_dir_all(&rig.folder).expect("folder");
    });
    let id = {
        let views = node.supervisor.lock().unwrap().list();
        assert_eq!(views.len(), 1);
        views[0].id.as_str().to_string()
    };
    assert!(alive(pid) && held(&node, &id), "the agent was ended");
    assert_eq!(pid_of(&node, &id), pid);
    let stopped = node.supervisor.lock().unwrap().stop(&AgentId::new(id));
    stopped.expect("stop");
    wait_for("the agent to be ended", || !alive(pid));
    drop(rig);
}

/// The holder starts the agent but the answer never reaches the node: the node must find that agent and end it before it starts again,
/// never run a second copy.
#[test]
fn a_start_whose_answer_is_lost_leaves_one_agent_not_two() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "lost",
        &agent_ps(
            "echo $$ >> ../pids; echo up; sleep 600",
            "Add-Content ../pids $PID; Write-Output up; Start-Sleep 600",
        ),
    );
    let node = rig.node();
    // The first agent starts the holder; the second one's answer is lost.
    let first = rig.launch(&node);
    wait_for("the first agent", || screen(&node, &first).contains("up"));
    node.supervisor
        .lock()
        .unwrap()
        .holder_hub()
        .expect("a holder")
        .lose_next_start_reply();
    let second = rig.launch(&node);
    wait_for("the second agent", || screen(&node, &second).contains("up"));
    let pids: Vec<u32> = std::fs::read_to_string(rig.root.join("pids"))
        .expect("pids")
        .lines()
        .map(|l| l.trim().parse().expect("a pid"))
        .collect();
    // The first agent's, the lost one's (only when it ran far enough to write it: it is killed at once, and a slow machine, macOS in CI,
    // can end it before its shell wrote anything) and the one that was started again. A second copy would be a live pid beyond two.
    assert!(pids.len() >= 2, "{pids:?}");
    let running: Vec<&u32> = pids.iter().filter(|p| alive(**p)).collect();
    assert_eq!(running.len(), 2, "{pids:?}");
    assert!(alive(pids[0]) && alive(*pids.last().unwrap()), "{pids:?}");
    assert!(held(&node, &second));
}

#[test]
fn an_environment_that_cannot_be_sent_makes_the_node_run_the_agent_itself() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("badenv", &up_and_wait());
    let node = rig.node();
    // A value that is no text: bytes that are not UTF-8 (Unix), a lone surrogate (Windows).
    #[cfg(unix)]
    let value: std::ffi::OsString = {
        use std::os::unix::ffi::OsStrExt;
        std::ffi::OsStr::from_bytes(b"caf\xe9").to_owned()
    };
    #[cfg(windows)]
    let value: std::ffi::OsString = {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(&[0x63, 0x61, 0x66, 0xd800])
    };
    std::env::set_var("AGORA_HOLD_NOT_UTF8", &value);
    let id = rig.launch(&node);
    std::env::remove_var("AGORA_HOLD_NOT_UTF8");
    assert!(
        !held(&node, &id),
        "started through the holder with a smaller environment than the node's own"
    );
    wait_for("the agent", || screen(&node, &id).contains("up"));
}

/// An `agora mesh stdio` bridge (the MCP server an agent's client starts) on an agent's mesh socket, started by the agent itself for
/// this connection (ADR-0158: the fake agent's `--relay-bridge`, see [`mesh_rig`]), so it runs inside the agent's process tree and
/// lives on with the agent across a node restart, as a real agent's bridge does.
struct Bridge {
    stream: agora_platform::LocalStream,
    lines: std::sync::mpsc::Receiver<serde_json::Value>,
    next: u64,
}

impl Bridge {
    /// Through the relay socket of the agent whose mesh socket is `socket` (`<root>/r/<id>.sock`), waiting for it to open.
    fn start(socket: &std::path::Path) -> Bridge {
        use std::io::BufRead;
        let relay = socket
            .parent()
            .and_then(std::path::Path::parent)
            .expect("the mesh folder's parent")
            .join("r")
            .join(socket.file_name().expect("a socket name"));
        let end = Instant::now() + Duration::from_secs(20);
        let stream = loop {
            match agora_platform::local_connect(&relay) {
                Ok(c) => break c,
                Err(e) => {
                    assert!(Instant::now() < end, "{}: {e}", relay.display());
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        let reader = stream.try_clone().expect("clone");
        let (tx, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(reader).lines() {
                let Ok(line) = line else { return };
                let Ok(v) = serde_json::from_str(&line) else {
                    return;
                };
                if tx.send(v).is_err() {
                    return;
                }
            }
        });
        Bridge {
            stream,
            lines,
            next: 0,
        }
    }

    fn send(&mut self, msg: &serde_json::Value) {
        use std::io::Write;
        writeln!(self.stream, "{msg}").expect("write");
        self.stream.flush().expect("flush");
    }

    fn request(&mut self, method: &str, params: serde_json::Value) -> serde_json::Value {
        self.next += 1;
        let id = self.next;
        self.send(&serde_json::json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}));
        let a = self
            .lines
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|_| panic!("no answer to {method}"));
        assert_eq!(a["id"], id, "{a}");
        a
    }

    fn initialize(&mut self) {
        let a = self.request(
            "initialize",
            serde_json::json!({"protocolVersion":"2025-03-26"}),
        );
        assert!(a["result"].is_object(), "{a}");
        self.send(&serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    }

    fn workspace_status(&mut self) -> serde_json::Value {
        self.request(
            "tools/call",
            serde_json::json!({"name": "workspace_status", "arguments": {}}),
        )
    }
}

impl Drop for Bridge {
    /// Ends the connection: the bridge the agent started for it sees its input end and ends too.
    fn drop(&mut self) {
        let _ = self.stream.shutdown();
    }
}

/// ADR-0158: a rig whose kind `k` is the fake agent: it says `up` and waits ten minutes, and its `--relay-bridge` starts
/// `agora mesh stdio` on its own socket for each [`Bridge`] (crates/agora-fake-agent/src/relay.rs). A launch option's arguments must be
/// ones the fake agent takes (`--settings FILE`, a hooks file it may not find). The MCP file goes by `--mcp-config` (a directory
/// launch keeps it in the node's private folder, never the worked-in folder).
fn mesh_rig(tag: &str) -> Rig {
    let rig = Rig::new(tag, &[]);
    let script = rig.root.join("up.toml");
    std::fs::write(&script, "[[frame]]\ntext = \"up\\n\"\ndelay_ms = 600000\n").expect("script");
    let launch = serde_json::to_string(&[
        fake_agent().to_string_lossy().into_owned(),
        "--script".into(),
        script.to_string_lossy().into_owned(),
        // The node runs inside this test, so its configuration names this test's binary: the bridge is `agora`.
        "--relay-bridge".into(),
        AGORA.into(),
    ])
    .expect("launch");
    std::fs::write(
        rig.root.join("manifests/k.toml"),
        format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n[mcp]\nmethod = \"cli_flag\"\npath = \".agora-mcp.json\"\nformat = \"json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\n"),
    )
    .expect("manifest");
    rig
}

fn mesh_unavailable(a: &serde_json::Value) -> bool {
    a["error"]["data"]["code"] == "mesh.unavailable"
}

/// What a hub folds from everything this node recorded, its earlier starts included.
fn hub_view(node: &Node) -> agora_hub::projection::View {
    let mut view = agora_hub::projection::View::default();
    for ev in node.events.events_after(0) {
        view.apply(&ev);
    }
    view
}

/// #906 and #907 (RM-30, RM-34): an agent the holder kept across a node restart is the next node's in full. Its mesh socket is served
/// again at the same path, so a bridge that was open across the restart reconnects and its next call answers, and a new bridge
/// connects; and the hub, which the new node's `NodeOnline` told that everything it ran is gone, shows it running with its terminal,
/// not finished, and still acting without asking (it was started with an option that skips permissions, and it is the same process).
#[test]
fn a_kept_agent_is_on_the_mesh_again_and_shown_running_after_its_node_restarts() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = mesh_rig("kept");
    let manifest = rig.root.join("manifests/k.toml");
    // Launch options need engine 2 (agent-manifest.md).
    let mut text = std::fs::read_to_string(&manifest)
        .expect("manifest")
        .replace("min_engine = 1", "min_engine = 2");
    text.push_str("[[launch.option]]\nid = \"skip\"\nlabel = \"option-skip\"\nargs = [\"--settings\", \"no-such-hooks.json\"]\nskips_permissions = true\n");
    std::fs::write(&manifest, text).expect("manifest");
    let node = rig.node();
    let id = rig.launch_with(&node, &["skip"]);
    assert!(held(&node, &id), "the test agent must start in the holder");
    wait_for("the agent", || screen(&node, &id).contains("up"));
    let pid = pid_of(&node, &id);
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    let socket = rig.root.join("m").join(format!("{id}.sock"));
    let mut bridge = Bridge::start(&socket);
    bridge.initialize();
    let a = bridge.workspace_status();
    assert!(a["result"].is_object(), "before the restart: {a}");
    let before = hub_view(&node);
    let key = agora_hub::projection::qualified("hold-node", &id);
    assert!(before.agents[&key].running);
    assert!(
        before.agents[&key].skips_permissions,
        "the test agent must start skipping permissions"
    );

    // A node's process that ends closes its agents' mesh endpoints with it. This test process stands for the node and lives on (other
    // parts still hold the old node's mesh), so the endpoint is closed here, as the end of the process would.
    node.mesh.unregister(&AgentId::new(id.clone()));
    drop(node);
    assert!(alive(pid), "the agent ended with its node");
    let a = bridge.workspace_status();
    assert!(mesh_unavailable(&a), "with no node: {a}");

    let node = rig.node();
    assert_eq!(pid_of(&node, &id), pid, "the agent was not taken up");
    // The open bridge reconnects to the same path (its backoff is at most 2 s) and the call answers.
    let end = Instant::now() + Duration::from_secs(15);
    let a = loop {
        let a = bridge.workspace_status();
        if !mesh_unavailable(&a) {
            break a;
        }
        assert!(
            Instant::now() < end,
            "the bridge never reconnected: the kept agent's mesh socket is not served"
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(a["result"].is_object(), "after the restart: {a}");
    assert!(a.get("error").is_none(), "after the restart: {a}");
    // A bridge started now connects too.
    let mut fresh = Bridge::start(&socket);
    fresh.initialize();
    let a = fresh.workspace_status();
    assert!(a["result"].is_object(), "a new bridge: {a}");

    // The hub's view: running, not finished, with its terminal.
    let view = hub_view(&node);
    let agent = &view.agents[&key];
    assert!(agent.running, "the hub shows the kept agent finished");
    assert_ne!(agent.state, v1::AgentState::Done);
    assert!(agent.interrupted.is_none());
    assert!(
        agent.skips_permissions,
        "the kept agent acts without asking but is shown as if it asks"
    );
    assert_eq!(agent.launch_options, vec!["skip".to_string()]);
    assert!(node
        .supervisor
        .lock()
        .unwrap()
        .skips_permissions_now(&AgentId::new(id.clone())));
    let terminal = agora_node::control::terminal_id_of(&AgentId::new(&id));
    assert!(
        view.terminals
            .contains_key(&agora_hub::projection::qualified("hold-node", &terminal)),
        "the hub has no terminal for the kept agent"
    );
}

/// The fake agent: this test process's own copy, built once (`crates/agora-fake-agent/support/mod.rs`).
fn fake_agent() -> PathBuf {
    fake_agent_bin::path_buf()
}

/// The arguments the probe agent of process `pid` was started with (`--probe-directory` writes them whole once it runs).
fn probe_args(rig: &Rig, pid: u32) -> Vec<String> {
    let file = rig.root.join(format!("probe-{pid}.json"));
    wait_for("the probe's report", || file.is_file());
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("report")).expect("json");
    report["args"]
        .as_array()
        .expect("args")
        .iter()
        .filter_map(|a| a.as_str().map(str::to_string))
        .collect()
}

/// ADR-0190 Amendment A (t-10413, t-11892): a host-mode run at version 2 says the provider, model and effort it runs. A run the next
/// node takes up from the holder says them again only when they change; the hub, whose view the take-up's `AgentStarted`
/// left without them, still shows the values the run last said, from what the ledger kept.
#[test]
fn a_host_runs_provider_model_and_effort_are_still_shown_after_its_node_restarts() {
    if !holder_here() || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("hostval", &[]);
    let script = rig.root.join("host.toml");
    std::fs::write(
        &script,
        "[[step]]\nreport = \"session_start\"\nprovider = \"anthropic\"\nmodel = \"opus\"\neffort = \"high\"\n",
    )
    .expect("script");
    let launch = serde_json::to_string(&[
        fake_agent().to_string_lossy().into_owned(),
        "--host-script".into(),
        script.to_string_lossy().into_owned(),
    ])
    .expect("launch");
    std::fs::write(
        rig.root.join("manifests/k.toml"),
        format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 42\n[process]\nlaunch = {launch}\n\
             [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n\
             [host]\nargs = [\"--from-agora\"]\nprobe = [\"--version\", \"--json\"]\n\
             version_path = \"hostProtocol.version\"\nversions_path = \"hostProtocol.agoraVersions\"\nmin = 1\n"
        ),
    )
    .expect("manifest");
    let node = rig.node();
    // The node probes the program when it starts; a launch before the answer runs as the screen kinds do, and is stopped.
    let end = Instant::now() + Duration::from_secs(30);
    let id = loop {
        let id = rig.launch(&node);
        let agent = AgentId::new(id.clone());
        if node.supervisor.lock().unwrap().host_protocol(&agent) == Some(2) {
            break id;
        }
        let pid = pid_of(&node, &id);
        node.supervisor.lock().unwrap().stop(&agent).expect("stop");
        wait_for("the screen run to end", || !alive(pid));
        assert!(Instant::now() < end, "never started in host mode");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(held(&node, &id), "the test agent must start in the holder");
    let key = agora_hub::projection::qualified("hold-node", &id);
    // What a window shows of the run: its model, and its effort and provider.
    let shown = |node: &Node| {
        let view = hub_view(node);
        let session = &view.agents[&key].session;
        let model = session.options.as_ref().map(|o| o.current_model.clone());
        let mut config: Vec<(String, String)> = session
            .config
            .iter()
            .flat_map(|c| c.options.iter().map(|o| (o.id.clone(), o.current.clone())))
            .collect();
        config.sort();
        (model, config)
    };
    let said = (
        Some("opus".to_string()),
        vec![
            ("effort".to_string(), "high".to_string()),
            ("provider".to_string(), "anthropic".to_string()),
        ],
    );
    wait_for("the run's values", || shown(&node) == said);
    let pid = pid_of(&node, &id);
    // The host mode is written once the node could read the agent's process, which can be a look after the holder: a node stopped
    // between the two leaves a run without it.
    wait_for("the holder and the host mode in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.host_protocol == 2)
    });
    // The ledger writes what it keeps on a thread of its own: the next node reads it from the file.
    wait_for("the kept values on disk", || {
        kept_file_in(&rig.root.join("data"), &id)
    });
    node.mesh.unregister(&AgentId::new(id.clone()));
    drop(node);
    assert!(alive(pid), "the agent ended with its node");

    let node = rig.node();
    assert_eq!(pid_of(&node, &id), pid, "the agent was not taken up");
    assert_eq!(
        node.supervisor
            .lock()
            .unwrap()
            .host_protocol(&AgentId::new(id.clone())),
        Some(2),
        "a run taken up keeps its host mode (Amendment D)"
    );
    let view = hub_view(&node);
    assert!(
        view.agents[&key].running,
        "the hub shows the kept run finished"
    );
    assert_eq!(
        shown(&node),
        said,
        "the run's provider, model and effort are gone after its node restarted"
    );
}

/// Whether a folder of `data` (the node's) holds the file of the session values the ledger kept for `id`.
fn kept_file_in(data: &Path, id: &str) -> bool {
    std::fs::read_dir(data)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| e.path().join(format!("kept-{id}.pb")).is_file())
}

/// win/agent-63 (2026-11-29): an agent taken up from the holder whose process later ends is restarted with its `[mcp]` flag, as its
/// first launch was; before, the node kept no launch configuration for it, and the restarted agent was off the mesh. Its shared
/// servers' file kept on disk (ADR-0133 decision 2) is given to the restarted process too, not a new one.
#[test]
fn a_kept_agent_restarted_after_its_take_up_keeps_its_mesh_flag() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("mcpflag", &up_and_wait());
    // A probe that records its arguments and waits; `[mcp] shared_flag` needs engine 7 (agent-manifest.md).
    let launch = serde_json::to_string(&[
        fake_agent().to_string_lossy().into_owned(),
        "--probe-directory".into(),
        rig.root
            .join("probe-{pid}.json")
            .to_string_lossy()
            .into_owned(),
    ])
    .expect("launch");
    std::fs::write(
        rig.root.join("manifests/k.toml"),
        format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 7\n[process]\nlaunch = {launch}\n[mcp]\nmethod = \"cli_flag\"\npath = \".mcp.json\"\nflag = [\"--mcp-config\", \"{{config_file}}\"]\nshared_flag = [\"--shared-config\", \"{{shared_config_file}}\"]\n"),
    )
    .expect("manifest");
    let node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id), "the test agent must start in the holder");
    let pid = pid_of(&node, &id);
    let first = probe_args(&rig, pid);
    assert!(
        first.iter().any(|a| a == "--mcp-config"),
        "the first launch has no mesh flag: {first:?}"
    );
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    // As in `a_kept_agent_is_on_the_mesh_again_and_shown_running_after_its_node_restarts`: the end of the node's process closes it.
    node.mesh.unregister(&AgentId::new(id.clone()));
    drop(node);
    assert!(alive(pid), "the agent ended with its node");

    let node = rig.node();
    assert_eq!(pid_of(&node, &id), pid, "the agent was not taken up");
    // The shared servers' file the node keeps for the agent (as one given servers at its launch has).
    let kept = rig
        .root
        .join("data/shared-items/agents")
        .join(format!("{id}.json"));
    std::fs::create_dir_all(kept.parent().expect("parent")).expect("shared folder");
    std::fs::write(&kept, "{\"mcpServers\":{}}").expect("shared file");
    // Its process ends (as at a usage limit); the node starts it again.
    let _ = agora_platform::terminate_process(pid);
    let running = |node: &Node| {
        node.supervisor
            .lock()
            .unwrap()
            .agent_pids()
            .into_iter()
            .find(|(a, _)| a.as_str() == id)
            .map(|(_, p)| p)
    };
    wait_for("the restart", || running(&node).is_some_and(|p| p != pid));
    let restarted = probe_args(&rig, running(&node).expect("restarted"));
    assert!(
        restarted.iter().any(|a| a == "--mcp-config"),
        "the restarted agent lost its mesh flag: {restarted:?}"
    );
    assert!(
        restarted.iter().any(|a| a == "--shared-config"),
        "the restarted agent lost its kept shared servers: {restarted:?}"
    );
}

impl Bridge {
    fn tool(&mut self, name: &str, arguments: serde_json::Value) -> serde_json::Value {
        self.request(
            "tools/call",
            serde_json::json!({"name": name, "arguments": arguments}),
        )
    }

    /// The JSON a tool answered with (its one text item), or the error it answered with.
    fn tool_json(&mut self, name: &str, arguments: serde_json::Value) -> serde_json::Value {
        let a = self.tool(name, arguments);
        let text = a["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{name}: {a}"))
            .to_string();
        serde_json::from_str(&text).unwrap_or_else(|_| panic!("{name}: {a}"))
    }
}

fn inbox_bodies(inbox: &serde_json::Value) -> Vec<String> {
    inbox
        .as_array()
        .unwrap_or_else(|| panic!("{inbox}"))
        .iter()
        .map(|m| m["body"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `inbox` call an agent's client keeps making across the node's restart: messages after the last one it read.
fn read_after(bridge: &mut Bridge, cursor: &str) -> serde_json::Value {
    bridge.tool_json("inbox", serde_json::json!({"since": cursor}))
}

/// #965 (RM-30): an agent the holder kept across a node restart hears the mesh again, also through the cursor its client carried
/// over. Before the restart it read its inbox up to some `message_id`; the restarted node's broker is new, and its ids must not
/// start over below that cursor, or every message for the kept agent (from an agent on its machine, a presence notice, one from
/// another machine) is hidden from `inbox(since)` while the senders are told it was accepted.
#[test]
fn a_kept_agent_hears_the_mesh_after_its_node_restarts_through_the_cursor_it_carried() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = mesh_rig("inbox");
    let socket = |id: &str| rig.root.join("m").join(format!("{id}.sock"));
    let node = rig.node();
    let kept = rig.launch(&node);
    let peer = rig.launch(&node);
    for id in [&kept, &peer] {
        assert!(held(&node, id), "the test agents must start in the holder");
        wait_for("the agent", || screen(&node, id).contains("up"));
        wait_for("the holder in the ledger", || {
            node.ledger
                .get(id)
                .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
        });
    }
    let mut bridge = Bridge::start(&socket(&kept));
    bridge.initialize();
    let mut pb = Bridge::start(&socket(&peer));
    pb.initialize();
    // Enough traffic before the restart that the kept agent's cursor is past the ids a new broker would hand out first.
    for n in 0..8 {
        let a = pb.tool_json(
            "send_message",
            serde_json::json!({"to": kept, "body": format!("before {n}")}),
        );
        assert!(a["message_id"].is_string(), "{a}");
    }
    let before = bridge.tool_json("inbox", serde_json::json!({}));
    assert_eq!(inbox_bodies(&before).len(), 9, "{before}");
    let cursor = before[8]["message_id"].as_str().expect("id").to_string();
    assert!(read_after(&mut bridge, &cursor)
        .as_array()
        .unwrap()
        .is_empty());

    // The node stops and the next one takes both agents up. As `agora node` stops: the node's stop writes the inboxes and what was read
    // of them, and its agents' endpoints close only when its process ends after that. Closed first, what the agent read last may not
    // have been written yet (the writer's pass comes every 50 ms), and it would be shown once more (t-15601).
    let mesh = std::sync::Arc::clone(&node.mesh);
    drop(node);
    mesh.unregister(&AgentId::new(kept.clone()));
    mesh.unregister(&AgentId::new(peer.clone()));
    drop(mesh);
    let node = rig.node();
    assert!(node.mesh.is_registered(&AgentId::new(kept.clone())));
    let end = Instant::now() + Duration::from_secs(15);
    while mesh_unavailable(&bridge.workspace_status()) {
        assert!(Instant::now() < end, "the bridge never reconnected");
        std::thread::sleep(Duration::from_millis(100));
    }

    // (b) A fresh agent joins: the kept agent gets its presence notice.
    let fresh = rig.launch(&node);
    wait_for("the fresh agent", || screen(&node, &fresh).contains("up"));
    // (a) A message from an agent on the same machine.
    let mut fb = Bridge::start(&socket(&fresh));
    fb.initialize();
    let sent = fb.tool_json(
        "send_message",
        serde_json::json!({"to": kept, "body": "from the fresh agent"}),
    );
    assert!(sent["message_id"].is_string(), "{sent}");
    // (c) A message from an agent on another machine, as the node's hub link hands the hub's `MeshPost` to its mesh (t-3086: the
    // control socket refuses a `MeshPost`).
    node.mesh
        .deliver_remote(
            "other-node",
            "agent-9",
            &AgentId::new(kept.clone()),
            "from another machine",
            &[],
        )
        .expect("the remote message is accepted");

    let after = read_after(&mut bridge, &cursor);
    let bodies = inbox_bodies(&after);
    assert!(
        bodies
            .iter()
            .any(|b| b.contains(&fresh) && b.contains("joined")),
        "no presence notice for the fresh agent after the cursor: {after}"
    );
    assert!(
        bodies.iter().any(|b| b == "from the fresh agent"),
        "the local message is hidden behind the carried cursor: {after}"
    );
    assert!(
        bodies.iter().any(|b| b == "from another machine"),
        "the cross-node message is hidden behind the carried cursor: {after}"
    );
    // Nothing from before the restart comes back as new.
    assert!(!bodies.iter().any(|b| b.starts_with("before ")), "{after}");
    // The fresh agent's own cursor works the same way: its next read after what it saw is empty.
    let seen = fb.tool_json("inbox", serde_json::json!({}));
    if let Some(last) = seen.as_array().and_then(|a| a.last()) {
        let id = last["message_id"].as_str().expect("id").to_string();
        assert!(read_after(&mut fb, &id).as_array().unwrap().is_empty());
    }
}

/// Plain git with an identity, none of a calling git's repository variables; its output.
fn plain_git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .env_remove("GIT_DIR")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .expect("git");
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// An agent started in a worktree the node made from a checkout, kept by the holder while no node runs, with `change` made to its
/// worktree meanwhile; the next node, the agent's id and its process.
fn next_node_finds_in_worktree(tag: &str, change: impl FnOnce(&Path)) -> (Rig, Node, String, u32) {
    let rig = Rig::new(tag, &up_and_wait());
    let repo = rig.root.join("repo");
    std::fs::create_dir_all(&repo).expect("repo");
    plain_git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "one\n").expect("file");
    plain_git(&repo, &["add", "-A"]);
    plain_git(&repo, &["commit", "-q", "-m", "first"]);
    let cfg = NodeConfig {
        projects: vec![repo],
        ..rig.cfg()
    };
    let node = Node::start_with_holder(&cfg, Some(rig.setup())).expect("node");
    let mut c = Client::connect(node.socket().unwrap()).expect("control");
    let id = match c
        .call(Cmd::AgentStart(v1::AgentStart {
            kind: "k".into(),
            ..Default::default()
        }))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::AgentStart(r)) => r.agent_id,
        other => panic!("{other:?}"),
    };
    wait_for("the agent", || screen(&node, &id).contains("up"));
    let pid = pid_of(&node, &id);
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    let worktree = PathBuf::from(node.ledger.get(&id).expect("entry").folder);
    drop(node);
    std::thread::sleep(Duration::from_millis(300));
    assert!(alive(pid));
    // A node process that restarts has no record of the worktrees an earlier one made; this one is the same process.
    agora_node::git::forget_made_worktree(&worktree);
    change(&worktree);
    let node = Node::start_with_holder(&cfg, Some(rig.setup())).expect("node");
    (rig, node, id, pid)
}

#[test]
fn a_held_agent_in_a_node_made_worktree_is_taken_up_again() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let (_rig, node, id, pid) = next_node_finds_in_worktree("wt-same", |_| {});
    assert!(held(&node, &id), "not taken up");
    assert_eq!(pid_of(&node, &id), pid);
}

/// T8b: a node-made worktree whose branch was given a root commit of its own while no node ran (by its agent, another agent of the
/// repository, or an unrelated merge) does not make its running agent another project's, nor end it: it is taken up in the project the
/// ledger recorded when the node started it.
#[test]
fn a_held_agent_whose_worktree_branch_moved_is_taken_up_in_its_recorded_project() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let mut before = String::new();
    let (_rig, node, id, pid) = next_node_finds_in_worktree("wt-moved", |wt| {
        before = plain_git(wt, &["rev-list", "--max-parents=0", "HEAD"]);
        let tree = plain_git(wt, &["rev-parse", "HEAD^{tree}"]);
        let root = plain_git(wt, &["commit-tree", &tree, "-m", "another root"]);
        plain_git(wt, &["update-ref", "HEAD", &root]);
    });
    assert!(held(&node, &id), "not taken up");
    assert_eq!(pid_of(&node, &id), pid);
    assert!(alive(pid));
    let views = node.supervisor.lock().unwrap().list();
    let view = views
        .iter()
        .find(|v| v.id.as_str() == id)
        .expect("the agent");
    assert_eq!(
        view.project,
        format!("#{before}"),
        "taken up as another project's"
    );
}

/// The project a running agent is shown in.
fn project_of(node: &Node, id: &str) -> String {
    let views = node.supervisor.lock().unwrap().list();
    let view = views.iter().find(|v| v.id.as_str() == id);
    view.expect("the agent").project.clone()
}

/// Three agents in one picked folder with a Git history, kept by the holder while no node runs; `change` is done to the folder
/// meanwhile. The rig, and each agent's id, process and project from before.
fn kept_in_a_picked_repository(
    tag: &str,
    change: impl FnOnce(&Path),
) -> (Rig, Vec<(String, u32, String)>) {
    kept_in(Rig::new(tag, &up_and_wait()), change)
}

/// [`kept_in_a_picked_repository`] for a rig made before.
fn kept_in(rig: Rig, change: impl FnOnce(&Path)) -> (Rig, Vec<(String, u32, String)>) {
    plain_git(&rig.folder, &["init", "-q", "-b", "main"]);
    std::fs::write(rig.folder.join("a.txt"), "one\n").expect("file");
    plain_git(&rig.folder, &["add", "-A"]);
    plain_git(&rig.folder, &["commit", "-q", "-m", "first"]);
    let node = rig.node();
    let mut agents = Vec::new();
    for _ in 0..3 {
        let id = rig.launch(&node);
        wait_for("the agent", || screen(&node, &id).contains("up"));
        wait_for("the holder in the ledger", || {
            node.ledger
                .get(&id)
                .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
        });
        let (pid, project) = (pid_of(&node, &id), project_of(&node, &id));
        assert!(project.starts_with('#'), "{project}");
        agents.push((id, pid, project));
    }
    drop(node);
    std::thread::sleep(Duration::from_millis(300));
    change(&rig.folder);
    (rig, agents)
}

fn assert_all_kept(node: &Node, agents: &[(String, u32, String)]) {
    for (id, pid, project) in agents {
        assert!(alive(*pid), "{id} was ended");
        assert!(held(node, id), "{id} was not taken up");
        assert_eq!(pid_of(node, id), *pid);
        assert_eq!(&project_of(node, id), project, "another project's");
    }
}

/// t-13820: a picked folder that cannot be read as a project at the node's start (here a half-written identity file) ends no agent that
/// runs in it.
#[test]
fn held_agents_whose_picked_folder_cannot_be_read_now_are_taken_up() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let (rig, agents) = kept_in_a_picked_repository("pick-half", |folder| {
        std::fs::write(folder.join(".agent-project.json"), "{\"project_id\": \"").expect("file");
    });
    let node = rig.node();
    assert_all_kept(&node, &agents);
}

/// t-13863: a folder that is not there at the node's start (a drive not mounted yet, or a folder deleted under its agents) ends no agent
/// that runs in it, as a running node ends none for it. Each stays in its project, so who may see it does not change.
#[test]
fn held_agents_whose_folder_is_away_are_taken_up() {
    if !holder_here() || cfg!(windows) {
        // Windows moves no folder a process runs in.
        return;
    }
    let _serial = serial();
    let (rig, agents) = kept_in_a_picked_repository("pick-away", |folder| {
        std::fs::rename(folder, folder.with_extension("away")).expect("move");
    });
    let node = rig.node();
    assert_all_kept(&node, &agents);
    drop(node);
    std::thread::sleep(Duration::from_millis(300));
    std::fs::rename(rig.folder.with_extension("away"), &rig.folder).expect("move back");
    let node = rig.node();
    assert_all_kept(&node, &agents);
}

/// t-13820, T8b: what a run writes into its picked folder while no node runs does not make it another project's.
#[test]
fn held_agents_whose_picked_folder_names_another_project_stay_in_their_own() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let (rig, agents) = kept_in_a_picked_repository("pick-other", |folder| {
        std::fs::write(
            folder.join(".agent-project.json"),
            "{\"project_id\": \"0f8fad5b-d9cb-469f-a165-70867728950e\"}",
        )
        .expect("file");
    });
    let node = rig.node();
    assert_all_kept(&node, &agents);
}

/// A folder outside any repository, and one whose Git repository was made while no node ran: the agent stays in the project it had.
#[test]
fn a_held_agent_in_a_plain_folder_is_taken_up_in_that_folders_project() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("pick-plain", &up_and_wait());
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("the agent", || screen(&node, &id).contains("up"));
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    let agents = [(id.clone(), pid_of(&node, &id), project_of(&node, &id))];
    assert!(agents[0].2.starts_with("folder:"), "{}", agents[0].2);
    drop(node);
    std::thread::sleep(Duration::from_millis(300));
    let node = rig.node();
    assert_all_kept(&node, &agents);
    drop(node);
    std::thread::sleep(Duration::from_millis(300));
    plain_git(&rig.folder, &["init", "-q", "-b", "main"]);
    plain_git(
        &rig.folder,
        &["commit", "-q", "--allow-empty", "-m", "first"],
    );
    let node = rig.node();
    assert_all_kept(&node, &agents);
}

/// The PATH this process had, put back when dropped.
#[cfg(unix)]
struct PathBefore(Option<std::ffi::OsString>);

#[cfg(unix)]
impl Drop for PathBefore {
    fn drop(&mut self) {
        match self.0.take() {
            Some(p) => std::env::set_var("PATH", p),
            None => std::env::remove_var("PATH"),
        }
    }
}

/// t-13820: a Git that gives no answer holds up neither the node's start nor the agents that ran on. (On WHITE 14 agents' histories,
/// read one after another, kept the node away for more than two minutes.)
#[cfg(unix)]
#[test]
fn a_git_that_does_not_answer_holds_up_no_take_up() {
    use std::os::unix::fs::PermissionsExt;
    if !holder_here() {
        return;
    }
    let _serial = serial();
    // Agents with a mesh settings file, which the take-up writes again in the node's own folder, here inside a repository as well.
    let rig = mesh_rig("pick-slow");
    plain_git(&rig.root, &["init", "-q", "-b", "main"]);
    plain_git(&rig.root, &["commit", "-q", "--allow-empty", "-m", "first"]);
    let (rig, agents) = kept_in(rig, |_| {});
    let bin = rig.root.join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    let (git, asked) = (bin.join("git"), rig.root.join("asked"));
    std::fs::write(
        &git,
        format!(
            "#!/bin/sh\necho \"$@\" >> '{}'\n[ \"$1\" = here ] && exit 0\nexec sleep 20\n",
            asked.display()
        ),
    )
    .expect("git");
    std::fs::set_permissions(&git, std::fs::Permissions::from_mode(0o755)).expect("mode");
    let before = PathBefore(std::env::var_os("PATH"));
    let mut path = vec![bin];
    path.extend(std::env::split_paths(
        before.0.as_deref().unwrap_or_default(),
    ));
    std::env::set_var("PATH", std::env::join_paths(path).expect("path"));
    // This Git is the one the node would ask, and it writes down that it was asked: without that an empty list proves nothing.
    let here = agora_platform::git_command().arg("here").status();
    assert!(here.expect("git").success());
    assert_eq!(std::fs::read_to_string(&asked).expect("asked"), "here\n");
    std::fs::remove_file(&asked).expect("asked");
    let start = Instant::now();
    let node = rig.node();
    let took = start.elapsed();
    drop(before);
    let asked = std::fs::read_to_string(&asked).unwrap_or_default();
    // A busy disk alone can make a start this long (26 s seen): only one that asked Git and waited for it is the fault looked for here.
    assert!(
        asked.is_empty() || took < Duration::from_secs(15),
        "{took:?}, asked: {asked}"
    );
    assert_all_kept(&node, &agents);
    for (id, ..) in &agents {
        let config = rig
            .root
            .join("worktrees/.sessions")
            .join(format!("resume-{id}"));
        assert!(
            config.join(".agora-mcp.json").is_file(),
            "{id} has no settings file"
        );
        // t-14134: its start's own folder names it, so a later node knows whose it is; the node that took it up kept it.
        let mine = std::fs::read_dir(rig.root.join("worktrees/.sessions"))
            .expect("sessions")
            .flatten()
            .any(|e| e.file_name().to_string_lossy().ends_with(&format!(".{id}")));
        assert!(mine, "{id}'s first settings folder is gone");
    }
}

/// Turns Windows confinement on (`AGORA_WINDOWS_CONFINEMENT=1`, off by default) for one test, and off again when dropped.
struct ConfinementOn;

impl ConfinementOn {
    fn new() -> ConfinementOn {
        std::env::set_var("AGORA_WINDOWS_CONFINEMENT", "1");
        ConfinementOn
    }
}

impl Drop for ConfinementOn {
    fn drop(&mut self) {
        std::env::remove_var("AGORA_WINDOWS_CONFINEMENT");
    }
}

/// M2.6 with Windows confinement on (ADR-0050 Amendment B). An agent started while its kind is not confined is kept unconfined. When a
/// later node confines its kind and its process ends, the node starts it again confined, which the holder keeps (ADR-0160 Amendment C,
/// on since t-11636 step D), and that process must still reach its mesh endpoint. Before, the take-up made the endpoint again for no identity
/// (owner only), the restart ran under a fresh identity the endpoint did not name, and the agent was off the mesh. Windows only:
/// elsewhere a confined agent reaches its endpoint through its profile, not an identity.
#[test]
fn a_kept_agent_started_again_confined_after_its_take_up_reaches_its_mesh_endpoint() {
    if !cfg!(windows) || !holder_here() {
        return;
    }
    let _serial = serial();
    let _confinement = ConfinementOn::new();
    if !agora_platform::sandbox_supported() {
        return;
    }
    let rig = Rig::new("confined-restart", &up_and_wait());
    // Every second the agent opens its mesh endpoint (its pipe name is given in `pipe.txt`) and writes how that went in `result.txt`.
    let probe = rig.folder.join("probe.cmd");
    std::fs::write(
        &probe,
        "@echo off\r\n:loop\r\nset P=\r\nif exist pipe.txt set /p P=<pipe.txt\r\nif defined P (\r\n  (echo x> \"%P%\") 2>nul && (echo REACHED>result.txt) || (echo REFUSED>result.txt)\r\n)\r\nping -n 2 127.0.0.1 >nul\r\ngoto loop\r\n",
    )
    .expect("probe");
    let launch =
        serde_json::to_string(&["cmd.exe", "/d", "/c", &probe.to_string_lossy()]).expect("launch");
    std::fs::write(
        rig.root.join("manifests/k.toml"),
        format!("kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 1\n[process]\nlaunch = {launch}\n"),
    )
    .expect("manifest");
    let result = rig.folder.join("result.txt");
    let reached = || std::fs::read_to_string(&result).is_ok_and(|r| r.trim() == "REACHED");

    let node = rig.node();
    let id = rig.launch(&node);
    assert!(held(&node, &id), "the test agent must start in the holder");
    let pid = pid_of(&node, &id);
    let socket = rig.root.join("m").join(format!("{id}.sock"));
    let pipe = agora_platform::local_endpoint_name(&socket).expect("the endpoint's pipe name");
    std::fs::write(rig.folder.join("pipe.txt"), pipe).expect("pipe name");
    wait_for("the kept agent to reach its endpoint", reached);
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    // As in `a_kept_agent_is_on_the_mesh_again_and_shown_running_after_its_node_restarts`: the end of the node's process closes it.
    node.mesh.unregister(&AgentId::new(id.clone()));
    drop(node);
    assert!(alive(pid), "the agent ended with its node");

    // The next node confines agents in their folders.
    std::fs::write(rig.root.join("data/policy"), "sandbox = worktree\n").expect("policy");
    let node = rig.node();
    assert_eq!(pid_of(&node, &id), pid, "the agent was not taken up");
    let _ = std::fs::remove_file(&result);
    wait_for("the kept agent to reach its endpoint again", reached);

    // Its process ends; the node starts it again, confined, kept by the holder (a kept start).
    let _ = agora_platform::terminate_process(pid);
    let running = |node: &Node| {
        node.supervisor
            .lock()
            .unwrap()
            .agent_pids()
            .into_iter()
            .find(|(a, _)| a.as_str() == id)
            .map(|(_, p)| p)
    };
    wait_for("the restart", || running(&node).is_some_and(|p| p != pid));
    assert!(
        held(&node, &id),
        "the confined restart is a kept start: the holder keeps it"
    );
    let _ = std::fs::remove_file(&result);
    wait_for("the restarted agent's first try", || result.is_file());
    wait_for(
        "the confined restart to reach its endpoint (REFUSED: the endpoint does not admit its identity)",
        reached,
    );
}

/// ADR-0170 decision 6 (t-6180 F1): "Stop the agents started by agents" (`StartedAgentsStop`) finds every agent a project's start grant
/// started, also after the node restarts and takes it up when its asker is no longer in the ledger (removed here; an asker on another
/// machine never is). Before, the grant's project was guessed again at the take-up from the asker's ledger row, else the helper's own
/// folder, and a helper in a plain folder's subfolder (a project of its own) was lost to the stop.
#[test]
fn a_granted_helper_is_still_found_by_the_stop_after_its_node_restarts() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("granted-stop", &up_and_wait());
    std::fs::create_dir_all(rig.folder.join("sub")).expect("sub");
    let data = rig.root.join("data");
    let (device, _) = agora_tui::device::Device::generate().expect("device");
    agora_node::approvals::trust_device(
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
        &device.id,
        &device.public_key_hex(),
    )
    .expect("trust");
    std::fs::write(
        data.join(agora_node::device_trust::OWNERS_FILE),
        format!("{} {}\n", device.id, device.public_key_hex()),
    )
    .expect("owners");
    let node = rig.node();
    let mut c = Client::connect(node.socket().unwrap()).expect("control");
    let inspect = |c: &mut Client, path: &Path| match c
        .call(Cmd::DirectoryInspect(v1::DirectoryInspect {
            path: path.to_string_lossy().into_owned(),
            create_project_id: false,
            authorization: None,
        }))
        .unwrap()
        .unwrap()
        .result
    {
        Some(Ok_::DirectoryInfo(i)) => i,
        other => panic!("{other:?}"),
    };
    let work = inspect(&mut c, &rig.folder);
    let sub = inspect(&mut c, &rig.folder.join("sub"));
    assert_ne!(
        work.project_id, sub.project_id,
        "the subfolder must be a project of its own"
    );
    let now = agora_node::grants::now_ms();
    let mut g = v1::StartGrant {
        node_id: "hold-node".into(),
        project_id: work.project_id.clone(),
        grant_id: format!("{:032x}", u128::from(now) << 16 | 0x6180),
        who: vec!["any".into()],
        kinds: vec!["k".into()],
        folders: vec![work.path.clone()],
        skip_permissions: false,
        max_running: 6,
        starts_per_hour: 20,
        quota_percent: 80,
        issued_at_ms: now,
        expires_at_ms: now + 3_600_000,
        signer_device_id: device.id.clone(),
        signature: Vec::new(),
    };
    g.signature = device
        .sign(&agora_protocol::start_grant::message_of(&g))
        .expect("sign");
    node.spawner.start_grant_set(g, now).expect("grant set");
    let asker = rig.launch(&node);
    let running = |node: &Node, id: &str| {
        node.supervisor
            .lock()
            .unwrap()
            .list()
            .iter()
            .any(|v| v.id.as_str() == id && v.running)
    };
    wait_for("the asker", || running(&node, &asker));
    use agora_node::mesh_server::Helpers;
    let ticket = node
        .spawner
        .start(
            &AgentId::new(asker.clone()),
            &agora_node::mesh_server::StartArgs {
                kind: "k".into(),
                prompt: String::new(),
                folder: Some("sub".into()),
                worktree: false,
                node: None,
                settings: Vec::new(),
                options: Vec::new(),
            },
        )
        .expect("a start under the grant");
    let mut started = None;
    wait_for("the granted start", || {
        started = node.spawner.started(ticket);
        started.is_some()
    });
    let helper = started.unwrap().expect("started");
    assert!(held(&node, &helper), "the helper must start in the holder");
    wait_for("the helper's holder in the ledger", || {
        node.ledger.get(&helper).is_some_and(|e| e.holder_pid != 0)
    });
    // The asker ends and the person removes it (ADR-0108); its helper keeps running. Its end is seen by a later supervision tick than
    // the one that wrote the helper's holder (and, with it, the grant's project) to the ledger.
    let _ = c.call(Cmd::AgentStop(v1::AgentStop {
        agent_id: asker.clone(),
        stop_helpers: false,
    }));
    wait_for("the asker to end", || !running(&node, &asker));
    c.call(Cmd::AgentForget(v1::AgentForget {
        agent_id: asker.clone(),
    }))
    .unwrap()
    .unwrap();
    assert!(running(&node, &helper), "the helper ended with its asker");
    let found = |node: &Node| {
        node.spawner
            .started_for_project(&work.project_id)
            .expect("start grants here")
    };
    assert_eq!(
        found(&node),
        vec![AgentId::new(helper.clone())],
        "before the restart"
    );

    drop(c);
    node.mesh.unregister(&AgentId::new(helper.clone()));
    drop(node);
    let node = rig.node();
    wait_for("the helper taken up", || running(&node, &helper));
    let after = found(&node);
    let mut c = Client::connect(node.socket().unwrap()).expect("control");
    let _ = c.call(Cmd::AgentStop(v1::AgentStop {
        agent_id: helper.clone(),
        stop_helpers: true,
    }));
    assert_eq!(
        after,
        vec![AgentId::new(helper.clone())],
        "after the restart the stop no longer finds the helper its project's grant started"
    );
}

/// A terminal agent whose entry in the list names no keeper is taken up by the process the entry names, also with no row in the spawn
/// record (a row goes once the list has the process).
#[test]
fn a_held_agent_whose_entry_names_no_keeper_is_taken_up_by_its_process() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let (_rig, node, pid) = next_node_finds("nokeeper", |rig| {
        let list = rig.root.join("data/sessions/ledger.json");
        let mut whole: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&list).expect("ledger")).expect("json");
        fn forget(v: &mut serde_json::Value, found: &mut u32) {
            match v {
                serde_json::Value::Object(o) => {
                    if o.get("holder_pid").is_some_and(|p| p != 0) {
                        assert_ne!(o["pid"], 0, "its process is in the list");
                        o.insert("holder_pid".into(), 0.into());
                        o.insert("holder_started".into(), 0.into());
                        *found += 1;
                    }
                    o.values_mut().for_each(|v| forget(v, found));
                }
                serde_json::Value::Array(a) => a.iter_mut().for_each(|v| forget(v, found)),
                _ => {}
            }
        }
        let mut found = 0;
        forget(&mut whole, &mut found);
        assert_eq!(found, 1);
        std::fs::write(&list, whole.to_string()).expect("ledger");
        let _ = std::fs::remove_file(rig.root.join("data/spawned-processes.json"));
    });
    let id = node.ledger.entries()[0].agent_id.clone();
    assert!(alive(pid) && held(&node, &id));
    assert_eq!(pid_of(&node, &id), pid);
    assert_ne!(node.ledger.get(&id).unwrap().holder_pid, 0);
}

/// The other order: the node wrote the keeper and ended before it wrote the process. The keeper's own word is enough, also with no row
/// in the spawn record.
#[test]
fn a_held_agent_whose_entry_names_its_keeper_and_no_process_is_taken_up() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let (_rig, node, pid) = next_node_finds("noprocess", |rig| {
        let list = rig.root.join("data/sessions/ledger.json");
        let mut whole: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&list).expect("ledger")).expect("json");
        let entries = whole["entries"].as_array_mut().expect("entries");
        assert_eq!(entries.len(), 1);
        let e = &mut entries[0];
        assert_ne!(e["holder_pid"], 0, "its keeper is in the list");
        assert_ne!(e["pid"], 0, "its process is in the list");
        e["pid"] = 0.into();
        e["process_started"] = 0.into();
        e["process_boot"] = "".into();
        e["process_name"] = "".into();
        std::fs::write(&list, whole.to_string()).expect("ledger");
        let _ = std::fs::remove_file(rig.root.join("data/spawned-processes.json"));
    });
    let id = node.ledger.entries()[0].agent_id.clone();
    assert!(alive(pid) && held(&node, &id));
    assert_eq!(pid_of(&node, &id), pid);
    // And the list learns the process again.
    wait_for("the process in the ledger", || {
        node.ledger.get(&id).is_some_and(|e| e.pid == pid)
    });
}

/// t-6472 follow-up: a held agent whose node went away right after its start, before a supervision tick wrote its holder to the ledger
/// (ADR-0079 decision 9), is the holder's still. The next node takes it up from the holder, the same process, instead of ending it as
/// one the ledger names no holder for: the node's spawn record (t-6465), or the process a tick wrote in the instant the ledger began to
/// hold the agent (that tick's holder write skipped it), names the process the holder reports. The stop comes before any later tick
/// (the supervision loop takes nothing once the node is stopping); a run whose tick wrote the holder first proves nothing and is tried
/// again, up to 20 times.
#[test]
fn a_held_agent_started_just_before_its_node_went_is_taken_up_not_ended() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    for _ in 0..20 {
        let rig = Rig::new("just-started", &up_and_wait());
        let node = rig.node();
        let id = rig.launch(&node);
        let pid = {
            let s = node.supervisor.lock().unwrap();
            node.begin_stop();
            s.agent_pids()
                .into_iter()
                .find(|(a, _)| a.as_str() == id)
                .map(|(_, p)| p)
                .expect("a running agent")
        };
        assert!(held(&node, &id), "not started through the holder");
        let ledger = std::sync::Arc::clone(&node.ledger);
        drop(node);
        let entry = ledger.get(&id).expect("the agent in the ledger");
        if entry.holder_pid != 0 {
            // The tick wrote the holder before the stop: not the case this test is for.
            continue;
        }
        assert!(alive(pid), "the agent ended with its node");
        let node = rig.node();
        let running = node
            .supervisor
            .lock()
            .unwrap()
            .list()
            .iter()
            .any(|v| v.id.as_str() == id && v.running);
        let interrupted = node.ledger.get(&id).is_some_and(|e| e.interrupted());
        let still = alive(pid);
        assert!(
            running && still && !interrupted,
            "running {running}, its process alive {still}, interrupted {interrupted}"
        );
        assert!(held(&node, &id));
        assert_eq!(
            pid_of(&node, &id),
            pid,
            "a new process stands for the agent"
        );
        return;
    }
    // About one try in four reaches the case (gmktec): never a failure when none did, the unit test of `spawned_as` covers it.
    eprintln!("case not reached: the tick wrote the holder first in every try");
}

/// t-13602: a message whose answer was lost is sent again under its first key after the machine restarted. The agent, which ran on, gets it
/// once; the same words under another key are a new message.
#[test]
fn a_message_sent_again_after_a_restart_reaches_its_agent_once() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "sent-again",
        &agent_ps(
            "stty -echo; echo up; while read l; do echo \"got:$l\"; done",
            "'up'; while ($true) { $l = [Console]::ReadLine(); 'got:' + $l }",
        ),
    );
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("the agent's first line", || {
        screen(&node, &id).contains("up")
    });
    let send = |node: &Node, key: &str, text: &str| {
        Client::connect(node.socket().unwrap())
            .unwrap()
            .call_with_key(
                key,
                Cmd::AgentPrompt(v1::AgentPrompt {
                    agent_id: id.clone(),
                    text: text.into(),
                    ..Default::default()
                }),
            )
            .unwrap()
            .expect("the message is taken");
    };
    let got = |node: &Node, text: &str| screen(node, &id).matches(&format!("got:{text}")).count();
    send(&node, "key-1", "alpha");
    wait_for("the message", || got(&node, "alpha") == 1);
    drop(node);
    let node = rig.node();
    assert!(held(&node, &id), "the agent was not taken up");
    send(&node, "key-1", "alpha");
    // The next message is typed after it: once that is there, the first would be too.
    send(&node, "key-2", "beta");
    wait_for("the next message", || got(&node, "beta") == 1);
    assert_eq!(got(&node, "alpha"), 1, "the message was typed again");
    send(&node, "key-3", "alpha");
    wait_for("the same words as a new message", || {
        got(&node, "alpha") == 2
    });
}

/// ADR-0190 Amendment D (t-12464), through a real holder, `agora mesh stdio` and the fake host: a host run is woken by a message and
/// acknowledges it; its node restarts and takes it up with its mode and token, the next message wakes it too, and its reports are taken.
/// Before, no message woke it any more. Its token is written to no file under the node's home.
#[cfg(unix)]
#[test]
fn a_host_run_is_woken_again_after_its_node_restarted() {
    host_run_after_a_restart("hostmail", true);
}

/// ADR-0190 Amendment D decisions 3 and 6: the same run when the ledger has no mode for it (as a node from before leaves it): neither its
/// mode nor its token is taken up, no message wakes it, nothing is typed into it, and a sender and `agora doctor`'s file say why.
#[cfg(unix)]
#[test]
fn a_host_run_whose_mode_was_not_kept_is_not_woken_and_says_why() {
    host_run_after_a_restart("hostold", false);
}

#[cfg(unix)]
fn host_run_after_a_restart(tag: &str, kept: bool) {
    use agora_node::mesh_notice::Route;
    if !holder_here() || !agora_platform::LOCAL_SOCKETS_SUPPORTED {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(tag, &[]);
    std::fs::write(rig.root.join("data/policy"), "mesh.wake_terminal = any\n").expect("policy");
    let log = rig.root.join("host.log");
    std::env::set_var("AGORA_FAKE_HOST_LOG", &log);
    let script = rig.root.join("host.toml");
    let stale = rig.root.join("stale-now");
    let mut steps =
        "[[step]]\nreport = \"turn_start\"\n[[step]]\nreport = \"turn_end\"\n".to_string();
    if kept {
        // After the restart: a report numbered below the take-up.
        steps += &format!(
            "[[step]]\nwait_file = '{}'\n[[step]]\nraw_report = '{}'\n",
            stale.display(),
            serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "agora/report_state",
                "params": {"token": "@TOKEN@", "state": "blocked", "seq": 1}})
        );
    }
    std::fs::write(&script, steps).expect("script");
    let bridge = rig.root.join("bridge.json");
    let command = format!("exec '{AGORA}' mesh stdio --socket \"$AGORA_AGENT_SOCKET\"");
    let config = serde_json::json!({"mcpServers": {"agora-mesh": {"command": "sh", "args": ["-c", command]}}});
    std::fs::write(&bridge, config.to_string()).expect("bridge config");
    let launch = serde_json::to_string(&[
        fake_agent().to_string_lossy().into_owned(),
        "--host-script".into(),
        script.to_string_lossy().into_owned(),
        "--mcp-config".into(),
        bridge.to_string_lossy().into_owned(),
    ])
    .expect("launch");
    std::fs::write(
        rig.root.join("manifests/k.toml"),
        format!(
            "kind = \"k\"\ndisplay_name = \"K\"\nversion = \"1\"\nmin_engine = 42\n[process]\nlaunch = {launch}\n\
             [mcp]\nmethod = \"env\"\n[mcp.env]\nAGORA_MCP_SOCKET = \"{{socket}}\"\n\
             [host]\nargs = [\"--from-agora\"]\nprobe = [\"--version\", \"--json\"]\n\
             version_path = \"hostProtocol.version\"\nversions_path = \"hostProtocol.agoraVersions\"\nmin = 1\n"
        ),
    )
    .expect("manifest");
    let quick = |node: &Node| {
        node.mesh
            .notices()
            .set_timing(agora_node::mesh_notice::Timing {
                grace: Duration::from_secs(1),
                repeat: Duration::from_secs(1),
                retry: Duration::from_secs(1),
                quiet: Duration::from_secs(1),
            });
    };
    let logged = |kind: &str| {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter(|l| l["kind"] == kind)
            .collect::<Vec<_>>()
    };
    let mail = |node: &Node, id: &str| {
        let mesh = node.mesh.mesh();
        let mut mesh = mesh.lock().unwrap();
        let project = mesh.agent_info(&AgentId::new(id)).unwrap().project.clone();
        mesh.register(agora_mesh::broker::AgentInfo {
            id: AgentId::new("sender"),
            kind: "fixture".into(),
            node: "hold-node".into(),
            project,
            label: "sender".into(),
            worktree: String::new(),
            state: "idle".into(),
        });
        mesh.send_message(
            &AgentId::new("sender"),
            id,
            "hello",
            &[],
            None,
            agora_node::grants::now_ms(),
        )
        .expect("sent");
    };
    let node = rig.node();
    quick(&node);
    let end = Instant::now() + Duration::from_secs(30);
    let id = loop {
        let id = rig.launch(&node);
        let agent = AgentId::new(id.clone());
        if node.supervisor.lock().unwrap().host_protocol(&agent) == Some(2) {
            break id;
        }
        let pid = pid_of(&node, &id);
        node.supervisor.lock().unwrap().stop(&agent).expect("stop");
        wait_for("the screen run to end", || !alive(pid));
        assert!(Instant::now() < end, "never started in host mode");
        std::thread::sleep(Duration::from_millis(100));
    };
    let agent = AgentId::new(id.clone());
    assert!(held(&node, &id), "the test agent must start in the holder");
    wait_for("its turn and its bridge", || {
        logged("report").len() >= 2 && !logged("mesh").is_empty()
    });
    // Control: launched by this node, it is told through its host, and the acknowledgement is taken.
    let route = node.supervisor.lock().unwrap().notice_route(&agent);
    assert_eq!(route.map(|(r, _)| r), Some(Route::Host));
    let asked = Instant::now();
    mail(&node, &id);
    wait_for("the first wake's acknowledgement", || {
        logged("ack")
            .iter()
            .any(|a| a["answer"]["result"]["accepted"] == true)
    });
    let took = asked.elapsed();
    let pid = pid_of(&node, &id);
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    wait_for("the mode in the ledger", || {
        node.ledger.get(&id).is_some_and(|e| e.host_protocol == 2)
    });
    let token = node.supervisor.lock().unwrap().report_token(&agent);
    let token = token.expect("a host run has a token");
    node.mesh.unregister(&agent);
    drop(node);
    assert!(alive(pid), "the agent ended with its node");
    let data = rig.root.join("data");
    let on_disk = files_holding(&data, token.as_bytes());
    assert!(on_disk.is_empty(), "the token is written to {on_disk:?}");
    if !kept {
        // As a node from before writes the entry: without the mode.
        let holding = files_holding(&data, b"\"host_protocol\"");
        assert!(!holding.is_empty(), "no file holds the mode");
        for file in holding {
            let text = std::fs::read_to_string(&file).expect("ledger");
            std::fs::write(&file, text.replace("\"host_protocol\"", "\"not_known\""))
                .expect("ledger");
        }
    }

    let node = rig.node();
    quick(&node);
    assert_eq!(pid_of(&node, &id), pid, "the agent was not taken up");
    let connected = node.mesh.mesh();
    wait_for("its bridge connected again", || {
        connected.lock().unwrap().has_connected(&agent)
    });
    let before = logged("unread")
        .iter()
        .filter(|u| u["params"]["unread"] != 0)
        .count();
    let acks = || {
        logged("ack")
            .iter()
            .filter(|a| a["answer"]["result"]["accepted"] == true)
            .count()
    };
    let (acked, reports) = (acks(), logged("report").len());
    mail(&node, &id);
    if kept {
        wait_for("the wake after the restart and its acknowledgement", || {
            acks() > acked
        });
    } else {
        std::thread::sleep(took * 4 + Duration::from_secs(8));
    }
    let after = logged("unread")
        .iter()
        .filter(|u| u["params"]["unread"] != 0)
        .count();
    let s = node.supervisor.lock().unwrap();
    let route = s.notice_route(&agent);
    let (mode, now) = (s.host_protocol(&agent), s.report_token(&agent));
    drop(s);
    let reach = connected
        .lock()
        .unwrap()
        .reach_for(&AgentId::new("sender"), &agent);
    eprintln!("first wake after {took:?}; after the restart: wakes {before} -> {after}, reports {reports} -> {}, route {route:?}, mode {mode:?}, token kept {}, reach {reach:?}", logged("report").len(), now.is_some());
    let told = agora_node::mesh_standby::read_host_restarted(&data);
    if kept {
        assert!(after > before);
        assert_eq!(route.map(|(r, _)| r), Some(Route::Host));
        assert_eq!((mode, now.as_deref()), (Some(2), Some(token.as_str())));
        assert_eq!(told, Vec::<String>::new());
        assert_ne!(reach.1, Some("host_restarted"));
        // One numbered below the take-up is refused as stale, not as lacking a token.
        std::fs::write(&stale, b"").expect("stale-now");
        wait_for("the stale report's answer", || {
            !logged("raw_report").is_empty()
        });
        assert_eq!(
            logged("raw_report")[0]["answer"]["error"]["data"]["reason"],
            "stale"
        );
        // Its own reports count again: a person's line starts and ends a turn, and both are taken.
        type_into(&node, &id, "go\r");
        wait_for("the reports of a turn after the restart", || {
            logged("report")
                .iter()
                .skip(reports)
                .filter(|r| r["answer"]["result"]["accepted"] == true)
                .count()
                >= 2
        });
    } else {
        assert_eq!(after, before, "a run with no known mode was woken");
        assert_eq!(
            (route, mode, now, reach),
            (None, None, None, ("unread", Some("host_restarted")))
        );
        assert_eq!(told, std::slice::from_ref(&id));
        // A line typed into it would have started a turn.
        assert_eq!(
            logged("report").len(),
            reports,
            "something was typed into it"
        );
    }
    assert!(alive(pid));
    std::env::remove_var("AGORA_FAKE_HOST_LOG");
}

/// t-13472: a keeper that did not answer while its node started keeps that node's agents; when it answers later, the next start of an
/// agent does not end them, and the next node takes them up.
#[cfg(unix)]
#[test]
fn a_keeper_silent_at_the_nodes_start_does_not_lose_its_agents_at_the_next_launch() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "silent",
        &agent("echo ready; while read a; do echo got-$a; done", ""),
    );
    let node = rig.node();
    let id = rig.launch(&node);
    wait_for("ready", || screen(&node, &id).contains("ready"));
    let holder = || {
        let text = std::fs::read_to_string(rig.hold_pid_file()).expect("hold.pid");
        text.split_whitespace()
            .next()
            .and_then(|p| p.parse::<u32>().ok())
            .expect("the holder's pid")
    };
    wait_for("the holder in the ledger", || {
        node.ledger
            .get(&id)
            .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
    });
    let (first, keeper) = (pid_of(&node, &id), holder());
    drop(node);
    let signal = |name: &str| {
        let done = Command::new("kill")
            .args([name, &keeper.to_string()])
            .status();
        assert!(done.expect("kill").success());
    };
    signal("-STOP");
    let node = rig.node();
    signal("-CONT");
    assert!(node.ledger.get(&id).is_some_and(|e| e.still_running()));
    // ADR-0202 decision 3: its keeper runs on, so it does too.
    let kept = node.ledger.get(&id).expect("kept").interrupted_event(false);
    assert_eq!(kept.kept, v1::KeptThroughRestart::Yes as i32);
    // It answers again: a second agent starts, in the node itself, and the first one is left alone.
    let second = rig.launch(&node);
    wait_for("the second agent", || {
        screen(&node, &second).contains("ready")
    });
    std::thread::sleep(Duration::from_secs(1));
    assert!(alive(first), "the first agent was ended");
    assert!(!held(&node, &second));
    assert_eq!(holder(), keeper);
    drop(node);
    let node = rig.node();
    assert_eq!(pid_of(&node, &id), first, "the same process, taken up");
    type_into(&node, &id, &format!("one{ENTER}"));
    wait_for("its answer", || screen(&node, &id).contains("got-one"));
}

/// t-18809: what a run keeps in the data folder is still there for the start that takes it up, over two starts that could not; files of
/// an agent that is not there go as ever. One that ends before that and is started again has nothing of its earlier run.
#[cfg(unix)]
#[test]
fn starts_beside_a_silent_keeper_leave_what_its_agents_need_later() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new(
        "spared",
        &agent("echo ready; while read a; do echo got-$a; done", ""),
    );
    let data = rig.root.join("data");
    std::fs::write(data.join("policy"), "jobs = on\n").expect("policy");
    let node = rig.node();
    let ids = [(); 4].map(|()| rig.launch(&node));
    wait_for("all in the ledger", || {
        ids.iter().all(|id| {
            screen(&node, id).contains("ready")
                && node
                    .ledger
                    .get(id)
                    .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
        })
    });
    let pids = [0, 1, 2, 3].map(|i| pid_of(&node, &ids[i]));
    for id in &ids {
        let mode = v1::AgentSessionOptions {
            agent_id: id.clone(),
            current_mode: "old".into(),
            ..Default::default()
        };
        let body = v1::event::Body::AgentSessionOptions(mode);
        node.ledger.observe(&body, 1);
    }
    node.ledger.flush_all().expect("kept sessions");
    let keeper = keeper_of(&rig);
    drop(node);
    let files = |id: &str| {
        [
            format!("hooks/{id}.json"),
            format!("jobs/env/{id}"),
            format!("attachments/{id}/a.png"),
            format!("sessions/kept-{id}.pb"),
        ]
        .map(|f| data.join(f))
    };
    let (gone, [waits, ends, stopped, forgotten]) = ("agent-999", &ids);
    for id in [gone, waits, ends, stopped, forgotten] {
        for f in files(id) {
            agora_platform::ensure_private_dir(f.parent().unwrap()).expect("folder");
            if !f.exists() {
                std::fs::write(f, "x").expect("file");
            }
        }
    }
    let mode = |node: &Node, id: &str| {
        let options = node.ledger.kept_session(id).options;
        options.map(|o| o.current_mode)
    };
    let silent = Stopped::new(keeper);
    let node = rig.node();
    for f in ids.iter().flat_map(|id| files(id)) {
        assert!(f.exists(), "{} was swept", f.display());
    }
    for f in files(gone) {
        assert!(!f.exists(), "{} was left", f.display());
    }
    assert_eq!(mode(&node, ends).as_deref(), Some("old"));
    for pid in [pids[1], pids[3]] {
        let killed = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
        assert!(killed.expect("kill").success());
    }
    drop(silent);
    wait_for("their ends", || {
        [ends, forgotten]
            .iter()
            .all(|id| !node.ledger.get(id).is_some_and(|e| e.still_running()))
    });
    let mut c = Client::connect(node.socket().unwrap()).expect("control");
    // One that is stopped or forgotten before any start takes it up leaves nothing behind, in this very run.
    stop_agent(&node, stopped).expect("stopped");
    c.call(Cmd::AgentForget(v1::AgentForget {
        agent_id: forgotten.clone(),
    }))
    .unwrap()
    .expect("forgotten");
    node.ledger.flush_all().expect("the ledger");
    for f in files(stopped).iter().chain(&files(forgotten)) {
        assert!(!f.exists(), "{} was left behind", f.display());
    }
    c.call(Cmd::AgentResume(v1::AgentResume {
        agent_id: ends.clone(),
        new_session: true,
        ..Default::default()
    }))
    .unwrap()
    .expect("started again");
    wait_for("its new run", || screen(&node, ends).contains("ready"));
    assert_eq!(mode(&node, ends), None, "a mode of its earlier run");
    drop(node);
    let silent = Stopped::new(keeper);
    let node = rig.node();
    drop(silent);
    for f in files(waits) {
        assert!(f.exists(), "{} was swept by the second", f.display());
    }
    drop(node);
    let node = rig.node();
    assert_eq!(pid_of(&node, waits), pids[0], "the same process, taken up");
    assert_eq!(mode(&node, waits).as_deref(), Some("old"));
    assert!(files(waits)[0].exists() && files(waits)[2].exists());
}

/// The process of the keeper in `place`, and how many agents it says it has.
fn keeper_in(rig: &Rig, place: Place) -> Option<(u32, usize)> {
    read_identity(&rig.root, place).map(|(pid, _, agents)| (pid, agents))
}

/// The keeper `id` runs in, as the node says.
fn keeper_for(node: &Node, id: &str) -> Option<u32> {
    let sup = node.supervisor.lock().unwrap();
    let (_, keepers) = sup.held_agents();
    keepers.get(&AgentId::new(id)).map(|k| k.0)
}

/// `node` says it started, and the wait after that is over.
fn started(node: &Node) {
    node.holder_hub().expect("a hub").allow_beside();
    std::thread::sleep(Duration::from_millis(2100));
}

/// An agent that says `up` and answers each line it is given.
fn answering() -> Vec<String> {
    agent(
        "echo up; while read a; do echo got-$a; done",
        "echo up& for /l %i in (1,1,9999) do (set /p a=& echo got-!a!)",
    )
}

/// Each of `ids` answers what is typed to it.
fn all_answer(node: &Node, ids: &[&String], word: &str) {
    for id in ids {
        type_into(node, id, &format!("{word}{ENTER}"));
        wait_for("its answer", || {
            screen(node, id).contains(&format!("got-{word}"))
        });
    }
}

/// ADR-0079 Amendment B (t-15499): beside a keeper from an earlier version a new one is started for new agents, once the node said that it
/// started and only one for two starts at once. A next node takes up the agents of both; the older keeper ends with its last agent; no
/// agent changes its process.
#[test]
fn new_agents_start_in_a_new_keeper_beside_an_older_one_which_ends_with_its_last_agent() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("beside", &answering());
    let node = rig.node();
    node.holder_hub()
        .expect("a hub")
        .start_speaking(LINK_VERSION_NEWEST - 1);
    let old = rig.launch(&node);
    wait_for("up", || screen(&node, &old).contains("up"));
    drop(node);

    let node = rig.node();
    let first = keeper_in(&rig, Place::First).expect("a keeper").0;
    // Until the node said that it started, its release may still be put back: the keeper that runs takes the agent.
    let early = rig.launch(&node);
    assert_eq!(keeper_for(&node, &early), Some(first));
    assert!(keeper_in(&rig, Place::Second).is_none());
    started(&node);
    let (a, b) = std::thread::scope(|s| {
        let (a, b) = (s.spawn(|| rig.launch(&node)), s.spawn(|| rig.launch(&node)));
        (a.join().unwrap(), b.join().unwrap())
    });
    let second = keeper_for(&node, &a).expect("a keeper");
    assert_ne!(second, first);
    assert_eq!(keeper_for(&node, &b), Some(second));
    assert_eq!(keeper_for(&node, &old), Some(first));
    wait_for("each keeper's count", || {
        keeper_in(&rig, Place::First) == Some((first, 2))
            && keeper_in(&rig, Place::Second) == Some((second, 2))
    });
    let all = [&old, &early, &a, &b];
    all_answer(&node, &all, "one");
    let pids = all.map(|id| pid_of(&node, id));
    wait_for("the ledger", || {
        all.iter().all(|id| {
            let holder = keeper_for(&node, id);
            node.ledger
                .get(id)
                .is_some_and(|e| Some(e.holder_pid) == holder && e.process().is_some())
        })
    });
    drop(node);

    let node = rig.node();
    assert_eq!(all.map(|id| pid_of(&node, id)), pids);
    assert_eq!(
        all.map(|id| keeper_for(&node, id)),
        [first, first, second, second].map(Some)
    );
    all_answer(&node, &all, "two");
    // One of the older keeper's agents goes, then its last one.
    for id in [&old, &early] {
        node.supervisor
            .lock()
            .unwrap()
            .stop(&AgentId::new(id.clone()))
            .expect("stop");
    }
    wait_for("the older keeper's end", || !alive(first));
    let next = rig.launch(&node);
    assert_eq!(keeper_for(&node, &next), Some(second));
    all_answer(&node, &[&a, &b], "three");
    assert_eq!([&a, &b].map(|id| pid_of(&node, id)), [pids[2], pids[3]]);
}

/// ADR-0079 Amendment B: with a keeper from an earlier version in each place no third one is made; new agents go to the newer of the two.
#[test]
fn no_third_keeper_is_made() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("third", &up_and_wait());
    let node = rig.node();
    let speak = |v: u16| node.holder_hub().expect("a hub").start_speaking(v);
    speak(LINK_VERSION_NEWEST - 2);
    let oldest = rig.launch(&node);
    speak(LINK_VERSION_NEWEST - 1);
    started(&node);
    let older = rig.launch(&node);
    speak(0);
    let new = rig.launch(&node);
    let keepers = Place::ALL.map(|p| keeper_in(&rig, p).expect("a keeper").0);
    assert_ne!(keepers[0], keepers[1]);
    assert_eq!(keeper_for(&node, &oldest), Some(keepers[0]));
    assert_eq!(keeper_for(&node, &older), Some(keepers[1]));
    assert_eq!(keeper_for(&node, &new), Some(keepers[1]));
}

/// ADR-0079 Amendment B decision 5: an older keeper that does not answer holds up no start, and `agora down --agents` ends both keepers with
/// every agent, the silent one by force.
#[cfg(unix)]
#[test]
fn an_older_keeper_that_is_silent_holds_up_neither_a_start_nor_the_others_end() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("besidesilent", &up_and_wait());
    let node = rig.node();
    let hub = node.holder_hub().expect("a hub");
    hub.start_speaking(LINK_VERSION_NEWEST - 1);
    let old = rig.launch(&node);
    hub.start_speaking(0);
    started(&node);
    let first = keeper_of(&rig);
    let stopped = Stopped::new(first);
    let asked = Instant::now();
    let new = rig.launch(&node);
    assert!(
        asked.elapsed() < Duration::from_secs(8),
        "it waited for the older keeper"
    );
    let second = keeper_for(&node, &new).expect("a keeper");
    assert_ne!(second, first);
    let pids = [&old, &new].map(|id| pid_of(&node, id));
    wait_for("both in the ledger", || {
        [&old, &new].iter().all(|id| {
            node.ledger
                .get(id)
                .is_some_and(|e| e.holder_pid != 0 && e.process().is_some())
        })
    });
    drop(node);
    std::fs::remove_file(rig.root.join("run/node.lock")).expect("lock");
    let (ok, text) = agora(&rig, &["down", "--agents"]);
    drop(stopped);
    assert_eq!(
        [first, second, pids[0], pids[1]].map(alive),
        [false; 4],
        "{text}"
    );
    assert!(ok, "{text}");
}

/// ADR-0079 Amendment B: `agora down --agents` names a keeper whose record does not name it and leaves it and its agents alone; the
/// other one ends all the same.
#[cfg(unix)]
#[test]
fn down_agents_leaves_a_keeper_it_cannot_prove_and_ends_the_other() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("besideunproved", &up_and_wait());
    let node = rig.node();
    let hub = node.holder_hub().expect("a hub");
    hub.start_speaking(LINK_VERSION_NEWEST - 1);
    let old = rig.launch(&node);
    hub.start_speaking(0);
    started(&node);
    let new = rig.launch(&node);
    let keepers = [&old, &new].map(|id| keeper_for(&node, id).expect("a keeper"));
    assert_ne!(keepers[0], keepers[1]);
    let pids = [&old, &new].map(|id| pid_of(&node, id));
    wait_for("each keeper's count", || {
        Place::ALL
            .iter()
            .all(|p| keeper_in(&rig, *p).is_some_and(|k| k.1 == 1))
    });
    drop(node);
    std::thread::sleep(Duration::from_millis(300));
    std::fs::remove_file(rig.root.join("run/node.lock")).expect("lock");
    let note = agora_node::holder_note::info_path(&rig.root, Place::Second);
    let right = std::fs::read_to_string(&note).expect("the note");
    let (pid, start, kept) = read_identity(&rig.root, Place::Second).expect("a keeper");
    std::fs::write(&note, format!("{pid} {} {kept}\n", start + 1)).expect("the note");

    let (ok, text) = agora(&rig, &["down", "--agents"]);
    let now = [keepers[0], pids[0], keepers[1], pids[1]].map(alive);
    std::fs::write(&note, right).expect("the note");
    let (after, last) = agora(&rig, &["down", "--agents"]);
    assert_eq!(now, [false, false, true, true], "{text}");
    assert!(!ok, "one was left: {text}");
    assert!(
        text.contains(&*Place::Second.dir(&rig.root).to_string_lossy()),
        "{text}"
    );
    assert!(after, "{last}");
    assert!(![keepers[1], pids[1]].into_iter().any(alive), "{last}");
}

/// ADR-0079 Amendment B: a home whose path leaves no room for the second place's socket has no second keeper: agents start in the one that
/// runs, as before.
#[cfg(unix)]
#[test]
fn a_home_with_no_room_for_a_second_keeper_goes_on_with_the_first() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    // The first place's socket fits by two bytes, so one byte more in the rig's count does not matter; the second's is two longer.
    let room = |tag: &str| {
        let home = std::env::temp_dir().join(format!("agora-hn-{tag}-{}-0", std::process::id()));
        agora_platform::local_socket_fits(&home.join("run/hold.sock.."))
    };
    let mut tag = String::from("p");
    assert!(
        room(&tag),
        "the folder for temporary files is too deep for this test"
    );
    while room(&format!("{tag}p")) {
        tag.push('p');
    }
    tag.push('p');
    let rig = Rig::new(&tag, &up_and_wait());
    let socket = |p| agora_node::holder_link::socket_in(&rig.root, p);
    assert!(agora_platform::local_socket_fits(&socket(Place::First)));
    assert!(!agora_platform::local_socket_fits(&socket(Place::Second)));
    let node = rig.node();
    let hub = node.holder_hub().expect("a hub");
    hub.start_speaking(LINK_VERSION_NEWEST - 1);
    let old = rig.launch(&node);
    hub.start_speaking(0);
    started(&node);
    let new = rig.launch(&node);
    assert!(held(&node, &new));
    assert_eq!(keeper_for(&node, &new), keeper_for(&node, &old));
    assert!(keeper_in(&rig, Place::Second).is_none());
}

/// ADR-0079 Amendment B decision 2: an agent that starts while the older keeper ends with its last one runs in a keeper all the same, before
/// and after a second one may be made.
#[test]
fn an_agent_that_starts_while_the_older_keeper_ends_gets_a_keeper() {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    let rig = Rig::new("besideends", &up_and_wait());
    let node = rig.node();
    let hub = node.holder_hub().expect("a hub");
    for round in 0..4 {
        if round == 2 {
            started(&node);
        }
        hub.start_speaking(LINK_VERSION_NEWEST - 1);
        let old = rig.launch(&node);
        wait_for("up", || screen(&node, &old).contains("up"));
        let (first, pid) = (
            keeper_for(&node, &old).expect("a keeper"),
            pid_of(&node, &old),
        );
        hub.start_speaking(0);
        let new = std::thread::scope(|s| {
            let stop = s.spawn(|| {
                node.supervisor
                    .lock()
                    .unwrap()
                    .stop(&AgentId::new(old.clone()))
                    .expect("stop");
            });
            let new = rig.launch(&node);
            stop.join().unwrap();
            new
        });
        assert!(
            held(&node, &new),
            "round {round}: it did not run in a keeper"
        );
        wait_for("up", || screen(&node, &new).contains("up"));
        assert!(!alive(pid));
        node.supervisor
            .lock()
            .unwrap()
            .stop(&AgentId::new(new))
            .expect("stop");
        wait_for("both keepers' end", || {
            !alive(first) && Place::ALL.iter().all(|p| keeper_in(&rig, *p).is_none())
        });
    }
}

/// t-15499 (agent-305's review): the link to a keeper fails while the keeper and its agents live on. An agent that was in it starts again only
/// once that keeper ended its copy, so never two run for one id; the other keeper's agents keep their processes, and a new agent does not
/// wait. `older`: the older keeper's link fails, else the newer one's.
fn a_failed_link_makes_no_second_copy(older: bool) {
    if !holder_here() {
        return;
    }
    let _serial = serial();
    // Each process adds its own number to a file.
    let rig = Rig::new(
        if older { "lostold" } else { "lostnew" },
        &agent(
            "echo $$ >> pids; echo up; while read a; do echo got-$a; done",
            "echo up& for /l %i in (1,1,9999) do (set /p a=& echo got-!a!)",
        ),
    );
    let node = rig.node();
    let hub = node.holder_hub().expect("a hub");
    hub.start_speaking(LINK_VERSION_NEWEST - 1);
    let old = rig.launch(&node);
    hub.start_speaking(0);
    started(&node);
    let new = rig.launch(&node);
    let (lost, other) = if older { (&old, &new) } else { (&new, &old) };
    let kept = pid_of(&node, other);
    let first = pid_of(&node, lost);
    let session = hub.holding(lost).expect("its session");
    assert_ne!(Some(session.pid), keeper_for(&node, other));
    session.break_link();
    // Nobody asks for the agent in it: a new one starts at once.
    let asked = Instant::now();
    let third = rig.launch(&node);
    assert!(asked.elapsed() < Duration::from_secs(3), "it waited");
    let end = Instant::now() + Duration::from_secs(40);
    let running = || {
        let sup = node.supervisor.lock().unwrap();
        let pids = sup.agent_pids();
        pids.into_iter()
            .find(|(a, _)| a.as_str() == lost)
            .map(|(_, p)| p)
    };
    loop {
        let now = running().filter(|p| *p != first && alive(*p));
        if now.is_some() {
            assert!(!alive(first), "two processes run for one agent");
            break;
        }
        assert!(Instant::now() < end, "it did not start again");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(pid_of(&node, other), kept, "the other keeper's agent");
    all_answer(&node, &[&old, &new, &third], "after");
    #[cfg(unix)]
    {
        let pids = std::fs::read_to_string(rig.folder.join("pids")).expect("pids");
        let living = pids.lines().filter(|p| p.parse().is_ok_and(alive)).count();
        assert_eq!(living, 3, "one process for each agent: {pids}");
    }
}

#[test]
fn an_agent_whose_older_keepers_link_fails_never_runs_twice() {
    a_failed_link_makes_no_second_copy(true);
}

#[test]
fn an_agent_whose_newer_keepers_link_fails_never_runs_twice() {
    a_failed_link_makes_no_second_copy(false);
}

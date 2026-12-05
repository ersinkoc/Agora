//! Windows agent confinement (ADR-0050): a process under a restricted token with a per-agent SID writes only where it was allowed, cannot
//! read what only the user may read, is kept apart from a second agent, passes the rule on to its children, and leaves no folder
//! permission behind. Switched on with `AGORA_WINDOWS_CONFINEMENT=1`, because the feature is off by default.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_platform::{sandbox_supported, spawn, PtyConfig, Sandbox};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn enable() {
    std::env::set_var("AGORA_WINDOWS_CONFINEMENT", "1");
    assert!(sandbox_supported());
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agora-winsb-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Runs the batch file `script` (already inside `allowed`) under `sandbox` and returns what it printed.
fn run(sandbox: Sandbox, allowed: &Path, script: &Path) -> String {
    let mut cfg = PtyConfig::new(vec![
        "cmd.exe".into(),
        "/c".into(),
        script.display().to_string(),
    ]);
    cfg.cwd = Some(allowed.to_path_buf());
    cfg.sandbox = Some(sandbox);
    let pty = spawn(&cfg).unwrap();
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        match pty.output().recv_timeout(Duration::from_millis(100)) {
            Ok(b) => out.extend(b),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    drop(pty);
    String::from_utf8_lossy(&out).into_owned()
}

fn acl_text(dir: &Path) -> String {
    let out = std::process::Command::new("icacls")
        .arg(dir)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn a_confined_process_writes_only_where_it_was_allowed_and_reads_no_user_secret() {
    enable();
    let root = scratch("basic");
    let (allowed, other, secret) = (
        root.join("work"),
        root.join("elsewhere"),
        root.join("secret"),
    );
    for d in [&allowed, &other, &secret] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(secret.join("key"), "hunter2").unwrap();
    let script = allowed.join("run.cmd");
    std::fs::write(
        &script,
        format!(
            "@echo off\r\n\
             echo in> \"{a}\\ok.txt\" && echo WROTE-ALLOWED|| echo REFUSED-ALLOWED\r\n\
             echo out> \"{o}\\no.txt\" && echo WROTE-OTHER|| echo REFUSED-OTHER\r\n\
             type \"{s}\\key\" && echo READ-SECRET|| echo REFUSED-READ\r\n\
             cmd /c \"echo child> {o}\\child.txt\" && echo CHILD-WROTE|| echo CHILD-REFUSED\r\n",
            a = allowed.display(),
            o = other.display(),
            s = secret.display()
        ),
    )
    .unwrap();
    let out = run(
        Sandbox {
            read: vec![],
            write: vec![allowed.clone()],
            ..Default::default()
        },
        &allowed,
        &script,
    );
    assert!(out.contains("WROTE-ALLOWED"), "{out}");
    assert!(out.contains("REFUSED-OTHER"), "{out}");
    assert!(
        out.contains("REFUSED-READ") && !out.contains("hunter2"),
        "{out}"
    );
    assert!(out.contains("CHILD-REFUSED"), "{out}");
    assert!(allowed.join("ok.txt").exists());
    assert!(!other.join("no.txt").exists() && !other.join("child.txt").exists());

    // The entry is gone once the agent has ended.
    // No explicit entry of a per-agent SID is left (inherited ones, `(I)`, belong to other tools and folders above).
    let acl = acl_text(&allowed);
    assert!(
        !acl.lines()
            .any(|l| l.contains("S-1-5-21-") && !l.contains("(I)")),
        "{acl}"
    );
    // Nor a Low label (ADR-0050 Amendment B).
    assert!(!acl.contains("Mandatory Label"), "{acl}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_program_file_given_to_read_runs_from_a_user_only_folder_and_nothing_beside_it_opens() {
    // #896: the mesh bridge is the node's own executable, in a folder only the user may open (`%LOCALAPPDATA%\Programs\Agora`).
    // Given as one file to read, it runs; the folder's other files stay closed, and the entry goes with the agent.
    enable();
    let root = scratch("exe");
    let (allowed, programs) = (root.join("work"), root.join("programs"));
    for d in [&allowed, &programs] {
        std::fs::create_dir_all(d).unwrap();
    }
    let exe = programs.join("bridge.exe");
    std::fs::copy(r"C:\Windows\System32\hostname.exe", &exe).unwrap();
    std::fs::write(programs.join("beside.txt"), "hunter2").unwrap();
    let script = allowed.join("run.cmd");
    std::fs::write(
        &script,
        format!(
            "@echo off\r\n\
             \"{e}\" >nul && echo RAN-PROGRAM|| echo REFUSED-PROGRAM\r\n\
             type \"{b}\" && echo READ-BESIDE|| echo REFUSED-BESIDE\r\n",
            e = exe.display(),
            b = programs.join("beside.txt").display()
        ),
    )
    .unwrap();
    let confined = |read: Vec<PathBuf>| {
        run(
            Sandbox {
                read,
                write: vec![allowed.clone()],
                ..Default::default()
            },
            &allowed,
            &script,
        )
    };

    let without = confined(vec![]);
    assert!(without.contains("REFUSED-PROGRAM"), "{without}");

    let with = confined(vec![exe.clone()]);
    assert!(with.contains("RAN-PROGRAM"), "{with}");
    assert!(
        with.contains("REFUSED-BESIDE") && !with.contains("hunter2"),
        "{with}"
    );

    // No explicit entry of a per-agent SID is left on the program or its folder.
    for p in [&exe, &programs] {
        let acl = acl_text(p);
        assert!(
            !acl.lines()
                .any(|l| l.contains("S-1-5-21-") && !l.contains("(I)")),
            "{acl}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Option A of the program folder's cost (agent-113): a folder given in `read_here` is read on itself and its direct files only. A
/// program and a file beside it are read; a file in a folder below it is not, and nothing below it gets an entry, so a folder holding a
/// large tree (npm's global folder) costs no walk. Every entry goes with the agent.
#[test]
fn a_folder_read_here_opens_its_direct_files_and_nothing_below() {
    enable();
    let root = scratch("read-here");
    let (allowed, programs) = (root.join("work"), root.join("programs"));
    let deep = programs.join("node_modules").join("pkg");
    for d in [&allowed, &deep] {
        std::fs::create_dir_all(d).unwrap();
    }
    let exe = programs.join("tool.exe");
    std::fs::copy(r"C:\Windows\System32\hostname.exe", &exe).unwrap();
    std::fs::write(programs.join("beside.txt"), "BESIDE-CONTENT").unwrap();
    std::fs::write(deep.join("below.txt"), "BELOW-CONTENT").unwrap();
    let script = allowed.join("run.cmd");
    std::fs::write(
        &script,
        format!(
            "@echo off\r\n\
             \"{e}\" >nul && echo RAN-PROGRAM|| echo REFUSED-PROGRAM\r\n\
             type \"{b}\"\r\n\
             type \"{d}\" || echo REFUSED-BELOW\r\n",
            e = exe.display(),
            b = programs.join("beside.txt").display(),
            d = deep.join("below.txt").display()
        ),
    )
    .unwrap();
    let mut cfg = PtyConfig::new(vec![
        "cmd.exe".into(),
        "/c".into(),
        script.display().to_string(),
    ]);
    cfg.cwd = Some(allowed.clone());
    cfg.sandbox = Some(Sandbox {
        write: vec![allowed.clone()],
        read_here: vec![programs.clone()],
        ..Default::default()
    });
    // What lies below the folder before the start: unchanged while the agent runs. The agent's entries are told apart by its SID, which
    // no entry had before (a copied file's entries may come back marked inherited after any change to its DACL: Windows re-derives
    // them; what they let through is the same).
    let below_before = (acl_text(&deep), acl_text(&deep.join("below.txt")));
    let known = format!("{}{}", acl_text(&programs), acl_text(&exe));
    let fresh_entries = |p: &Path| {
        acl_text(p)
            .lines()
            .filter_map(|l| l.split_whitespace().find(|w| w.starts_with("S-1-5-21-")))
            .filter(|e| !e.contains("(I)") && !known.contains(e.split(':').next().unwrap_or(e)))
            .count()
    };
    let pty = spawn(&cfg).unwrap();
    // While it runs: an entry of its own on the folder and each direct file, and nothing below changed (no inherited entry walked).
    let (on_folder, on_exe, below) = (
        fresh_entries(&programs) == 1,
        fresh_entries(&exe) == 1,
        (acl_text(&deep), acl_text(&deep.join("below.txt"))) != below_before,
    );
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        match pty.output().recv_timeout(Duration::from_millis(100)) {
            Ok(b) => out.extend(b),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    drop(pty);
    let out = String::from_utf8_lossy(&out).into_owned();
    assert!(
        on_folder && on_exe && !below,
        "{on_folder} {on_exe} {below}"
    );
    assert!(out.contains("RAN-PROGRAM"), "{out}");
    assert!(out.contains("BESIDE-CONTENT"), "{out}");
    assert!(
        out.contains("REFUSED-BELOW") && !out.contains("BELOW-CONTENT"),
        "{out}"
    );
    assert_eq!(
        (fresh_entries(&programs), fresh_entries(&exe)),
        (0, 0),
        "an entry outlived the agent"
    );
    assert_eq!(
        (acl_text(&deep), acl_text(&deep.join("below.txt"))),
        below_before
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_second_agents_folder_is_out_of_reach() {
    enable();
    let root = scratch("two");
    let (a, b) = (root.join("agent-a"), root.join("agent-b"));
    for d in [&a, &b] {
        std::fs::create_dir_all(d).unwrap();
    }
    // Agent B holds its folder through a running process while agent A tries to write into it.
    let hold = b.join("hold.cmd");
    std::fs::write(&hold, "@echo off\r\nping -n 20 127.0.0.1 > nul\r\n").unwrap();
    let mut cfg = PtyConfig::new(vec![
        "cmd.exe".into(),
        "/c".into(),
        hold.display().to_string(),
    ]);
    cfg.cwd = Some(b.clone());
    cfg.sandbox = Some(Sandbox {
        read: vec![],
        write: vec![b.clone()],
        ..Default::default()
    });
    let agent_b = spawn(&cfg).unwrap();

    let script = a.join("run.cmd");
    std::fs::write(
        &script,
        format!(
            "@echo off\r\necho x> \"{b}\\from-a.txt\" && echo WROTE-B|| echo REFUSED-B\r\n",
            b = b.display()
        ),
    )
    .unwrap();
    let out = run(
        Sandbox {
            read: vec![],
            write: vec![a.clone()],
            ..Default::default()
        },
        &a,
        &script,
    );
    assert!(out.contains("REFUSED-B"), "{out}");
    assert!(!b.join("from-a.txt").exists());
    drop(agent_b);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_junction_pointing_outside_is_refused() {
    enable();
    let root = scratch("junction");
    let (allowed, outside) = (root.join("work"), root.join("outside"));
    for d in [&allowed, &outside] {
        std::fs::create_dir_all(d).unwrap();
    }
    let link = allowed.join("link");
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&outside)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let script = allowed.join("run.cmd");
    std::fs::write(
        &script,
        format!(
            "@echo off\r\necho x> \"{l}\\via.txt\" && echo WROTE-VIA|| echo REFUSED-VIA\r\n",
            l = link.display()
        ),
    )
    .unwrap();
    let out = run(
        Sandbox {
            read: vec![],
            write: vec![allowed.clone()],
            ..Default::default()
        },
        &allowed,
        &script,
    );
    assert!(out.contains("REFUSED-VIA"), "{out}");
    assert!(!outside.join("via.txt").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// Grants `Users` and `Everyone` Modify on `dir`, inherited by everything below it (issue #230: such a grant must not open the folder).
fn grant_everyone_and_users(dir: &Path) {
    for sid in ["*S-1-5-32-545:(OI)(CI)M", "*S-1-1-0:(OI)(CI)M"] {
        let out = std::process::Command::new("icacls")
            .arg(dir)
            .args(["/grant", sid])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    }
}

#[test]
fn a_folder_every_user_may_write_is_still_refused() {
    enable();
    let root = scratch("broad");
    let (allowed, open) = (root.join("work"), root.join("open-to-all"));
    for d in [&allowed, &open] {
        std::fs::create_dir_all(d).unwrap();
    }
    grant_everyone_and_users(&open);
    std::fs::write(open.join("key"), "hunter2").unwrap();
    let script = allowed.join("run.cmd");
    std::fs::write(
        &script,
        format!(
            "@echo off\r\n\
             echo x> \"{o}\\no.txt\" && echo WROTE-OPEN|| echo REFUSED-OPEN\r\n\
             type \"{o}\\key\" && echo READ-OPEN|| echo REFUSED-READ\r\n",
            o = open.display()
        ),
    )
    .unwrap();
    let out = run(
        Sandbox {
            read: vec![],
            write: vec![allowed.clone()],
            ..Default::default()
        },
        &allowed,
        &script,
    );
    assert!(out.contains("REFUSED-OPEN"), "{out}");
    // Reads are not part of the promise (ADR-0050 Amendment B, 5): a file that grants `Users` or `Everyone` read stays readable.
    assert!(!open.join("no.txt").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn system_tools_still_start_when_confined() {
    enable();
    let root = scratch("tools");
    let allowed = root.join("work");
    std::fs::create_dir_all(&allowed).unwrap();
    // `cmd` itself and `git` from Program Files (present on every Windows CI runner).
    let script = allowed.join("run.cmd");
    std::fs::write(
        &script,
        "@echo off\r\n\
         echo CMD-STARTED\r\n\
         echo piped| findstr piped > nul && echo PIPE-WORKS|| echo PIPE-FAILED\r\n\
         git --version && echo GIT-STARTED|| echo GIT-FAILED\r\n",
    )
    .unwrap();
    let out = run(
        Sandbox {
            read: vec![],
            write: vec![allowed.clone()],
            ..Default::default()
        },
        &allowed,
        &script,
    );
    assert!(out.contains("CMD-STARTED"), "{out}");
    // `cmd` opens the pipe it made for `a | b` through the token's default DACL (review of #273, 1).
    assert!(out.contains("PIPE-WORKS"), "{out}");
    assert!(out.contains("GIT-STARTED"), "{out}");
    let _ = std::fs::remove_dir_all(&root);
}

/// Amendment B, 4: an allowed folder that inherits a `Users`/`Everyone` write grant is refused before the agent starts, so a second
/// agent can never reach it through that grant and the Low label.
#[test]
fn an_allowed_folder_with_a_broad_write_grant_is_refused_before_start() {
    enable();
    let root = scratch("broad-refused");
    grant_everyone_and_users(&root);
    let b = root.join("agent-b");
    std::fs::create_dir_all(&b).unwrap();
    let mut cfg = PtyConfig::new(vec!["cmd.exe".into(), "/c".into(), "echo started".into()]);
    cfg.cwd = Some(b.clone());
    cfg.sandbox = Some(Sandbox {
        read: vec![],
        write: vec![b.clone()],
        ..Default::default()
    });
    let err = spawn(&cfg).err().expect("must be refused");
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied, "{err}");
    assert_eq!(
        agora_platform::sandbox_refusal(&err),
        Some(agora_platform::SandboxRefusal::BroadWriteGrant)
    );
    // Nothing was changed: no label, no entry for an agent.
    let acl = acl_text(&b);
    assert!(!acl.contains("Mandatory Label"), "{acl}");
    assert!(
        !acl.lines()
            .any(|l| l.contains("S-1-5-21-") && !l.contains("(I)")),
        "{acl}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// Amendment B, 4 (whole tree): one subfolder with an explicit `Everyone` write grant refuses the whole allowed folder.
#[test]
fn a_broad_grant_deep_inside_an_allowed_folder_is_refused() {
    enable();
    let root = scratch("broad-deep");
    let work = root.join("work");
    let deep = work.join("a").join("b");
    std::fs::create_dir_all(&deep).unwrap();
    let out = std::process::Command::new("icacls")
        .arg(&deep)
        .args(["/grant", "*S-1-1-0:(OI)(CI)M"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let mut cfg = PtyConfig::new(vec!["cmd.exe".into(), "/c".into(), "echo started".into()]);
    cfg.cwd = Some(work.clone());
    cfg.sandbox = Some(Sandbox {
        read: vec![],
        write: vec![work.clone()],
        ..Default::default()
    });
    let err = spawn(&cfg).err().expect("must be refused");
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied, "{err}");
    assert_eq!(
        agora_platform::sandbox_refusal(&err),
        Some(agora_platform::SandboxRefusal::BroadWriteGrant)
    );
    let acl = acl_text(&work);
    assert!(!acl.contains("Mandatory Label"), "{acl}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The mesh binds an agent's identity to its connection: under confinement an agent's endpoint admits exactly that agent's
/// identity, so a second confined agent cannot connect to it (ADR-0050 Amendment B on Windows).
#[test]
fn a_confined_agent_cannot_reach_another_agents_endpoint() {
    enable();
    let root = scratch("endpoint");
    let (a, b) = (root.join("agent-a"), root.join("agent-b"));
    for d in [&a, &b] {
        std::fs::create_dir_all(d).unwrap();
    }
    let id_a = agora_platform::new_agent_identity().expect("an identity under confinement");
    let id_b = agora_platform::new_agent_identity().expect("an identity under confinement");
    assert_ne!(id_a, id_b);
    let endpoint = root.join("a.sock");
    let _listener = agora_platform::local_listen_agent(&endpoint, Some(&id_a)).unwrap();
    let pipe = agora_platform::local_endpoint_name(&endpoint).unwrap();
    let try_connect = |dir: &Path, identity: &str, tag: &str| {
        let script = dir.join("connect.cmd");
        std::fs::write(
            &script,
            format!(
                "@echo off\r\necho x> \"{pipe}\" && echo CONNECTED-{tag}|| echo REFUSED-{tag}\r\n"
            ),
        )
        .unwrap();
        let mut cfg = PtyConfig::new(vec![
            "cmd.exe".into(),
            "/c".into(),
            script.display().to_string(),
        ]);
        cfg.cwd = Some(dir.to_path_buf());
        cfg.sandbox = Some(Sandbox {
            read: vec![],
            write: vec![dir.to_path_buf()],
            ..Default::default()
        });
        cfg.identity = Some(identity.to_string());
        let pty = spawn(&cfg).unwrap();
        let mut out = Vec::new();
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end {
            match pty.output().recv_timeout(Duration::from_millis(100)) {
                Ok(bytes) => out.extend(bytes),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(_) => {}
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    // B first: a refused open leaves the pipe instance free, so A's success below shows B was refused for who it is, not a busy pipe.
    let out_b = try_connect(&b, &id_b, "B");
    assert!(
        out_b.contains("REFUSED-B") && !out_b.contains("CONNECTED-B"),
        "{out_b}"
    );
    let out_a = try_connect(&a, &id_a, "A");
    assert!(out_a.contains("CONNECTED-A"), "{out_a}");
    let _ = std::fs::remove_dir_all(&root);
}

/// The access rights tried on another agent's process, by name.
const PROCESS_RIGHTS: [(&str, u32); 5] = [
    ("QUERY", 0x0400),         // PROCESS_QUERY_INFORMATION
    ("QUERY-LIMITED", 0x1000), // PROCESS_QUERY_LIMITED_INFORMATION
    ("VM-READ", 0x0010),       // PROCESS_VM_READ
    ("TERMINATE", 0x0001),     // PROCESS_TERMINATE
    ("ALL", 0x001F_FFFF),      // PROCESS_ALL_ACCESS
];

/// Opens the process named by `AGORA_TEST_OPEN_PID` with each of [`PROCESS_RIGHTS`] and prints the outcome. Run by
/// `a_confined_agent_cannot_open_another_agents_process` inside a confined agent; on its own it does nothing.
#[test]
#[ignore = "helper run inside a confined agent"]
fn open_process_helper() {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::OpenProcess;
    let Some(pid) = std::env::var("AGORA_TEST_OPEN_PID")
        .ok()
        .and_then(|p| p.parse::<u32>().ok())
    else {
        return;
    };
    for (name, right) in PROCESS_RIGHTS {
        // SAFETY: a plain call; the handle is closed below.
        let h = unsafe { OpenProcess(right, 0, pid) };
        if h.is_null() {
            println!("OPEN-{name}-REFUSED");
        } else {
            println!("OPEN-{name}-GRANTED");
            // SAFETY: opened above, closed once.
            unsafe { CloseHandle(h) };
        }
    }
}

/// Review of #273, 1: a confined agent's process (and threads) take the token's default DACL, which names the user and that agent's
/// own SID only, so a second confined agent cannot open it for anything: no query, no memory read, no terminate.
#[test]
fn a_confined_agent_cannot_open_another_agents_process() {
    enable();
    let root = scratch("open-process");
    let (a, b) = (root.join("agent-a"), root.join("agent-b"));
    for d in [&a, &b] {
        std::fs::create_dir_all(d).unwrap();
    }
    let hold = a.join("hold.cmd");
    std::fs::write(&hold, "@echo off\r\nping -n 30 127.0.0.1 > nul\r\n").unwrap();
    let mut cfg = PtyConfig::new(vec![
        "cmd.exe".into(),
        "/c".into(),
        hold.display().to_string(),
    ]);
    cfg.cwd = Some(a.clone());
    cfg.sandbox = Some(Sandbox {
        read: vec![],
        write: vec![a.clone()],
        ..Default::default()
    });
    let agent_a = spawn(&cfg).unwrap();
    let pid = agent_a.pid();

    // The node itself (not confined) can open it: the pid is right, and a refusal below is about who asks.
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::OpenProcess;
        // SAFETY: a plain call; the handle is closed below.
        let h = unsafe { OpenProcess(0x0400, 0, pid) };
        assert!(!h.is_null(), "the node cannot open agent A ({pid})");
        // SAFETY: opened above, closed once.
        unsafe { CloseHandle(h) };
    }

    let exe = std::env::current_exe().unwrap();
    let mut cfg = PtyConfig::new(vec![
        exe.display().to_string(),
        "--exact".into(),
        "open_process_helper".into(),
        "--ignored".into(),
        "--nocapture".into(),
        "--test-threads=1".into(),
    ]);
    cfg.cwd = Some(b.clone());
    cfg.env
        .push(("AGORA_TEST_OPEN_PID".into(), pid.to_string()));
    cfg.sandbox = Some(Sandbox {
        read: vec![],
        write: vec![b.clone()],
        ..Default::default()
    });
    let agent_b = spawn(&cfg).unwrap();
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        match agent_b.output().recv_timeout(Duration::from_millis(100)) {
            Ok(bytes) => out.extend(bytes),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    drop(agent_b);
    drop(agent_a);
    // The permissions go back on the terminal's waiter thread once the killed process is gone (so a node's stop does not wait for the
    // walk): give it a moment, then nothing of agent A is left.
    let clean = |acl: &str| {
        !acl.contains("Mandatory Label")
            && !acl
                .lines()
                .any(|l| l.contains("S-1-5-21-") && !l.contains("(I)"))
    };
    let end = Instant::now() + Duration::from_secs(20);
    let mut acl = acl_text(&a);
    while !clean(&acl) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
        acl = acl_text(&a);
    }
    assert!(clean(&acl), "{acl}");
    let out = String::from_utf8_lossy(&out).into_owned();
    for (name, _) in PROCESS_RIGHTS {
        assert!(
            out.contains(&format!("OPEN-{name}-REFUSED")),
            "{name}: {out}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// From #241 (the #230 negative tests), adapted to ADR-0050 Amendment B: a second agent's folder that inherits `Users` and `Everyone`
/// Modify is refused before that agent starts (`broad_write_grant`), and a confined agent A still cannot write into it.
#[test]
fn a_second_agents_folder_under_a_broad_grant_is_out_of_reach() {
    enable();
    let broad = scratch("broad-two");
    grant_everyone_and_users(&broad);
    let b = broad.join("agent-b");
    std::fs::create_dir_all(&b).unwrap();
    std::fs::write(b.join("notes.txt"), "agent-b-private").unwrap();
    let mut cfg = PtyConfig::new(vec!["cmd.exe".into(), "/c".into(), "echo started".into()]);
    cfg.cwd = Some(b.clone());
    cfg.sandbox = Some(Sandbox {
        read: vec![],
        write: vec![b.clone()],
        ..Default::default()
    });
    let err = spawn(&cfg)
        .err()
        .expect("agent B must be refused before start");
    assert_eq!(
        agora_platform::sandbox_refusal(&err),
        Some(agora_platform::SandboxRefusal::BroadWriteGrant),
        "{err}"
    );

    // Agent A lives elsewhere and tries B's folder anyway.
    let root_a = scratch("broad-two-a");
    let a = root_a.join("agent-a");
    std::fs::create_dir_all(&a).unwrap();
    let script = a.join("run.cmd");
    std::fs::write(
        &script,
        format!(
            "@echo off\r\necho x> \"{b}\\from-a.txt\" && echo WROTE-B|| echo REFUSED-B\r\n",
            b = b.display()
        ),
    )
    .unwrap();
    let out = run(
        Sandbox {
            read: vec![],
            write: vec![a.clone()],
            ..Default::default()
        },
        &a,
        &script,
    );
    assert!(out.contains("REFUSED-B"), "{out}");
    assert!(!b.join("from-a.txt").exists());
    let _ = std::fs::remove_dir_all(&broad);
    let _ = std::fs::remove_dir_all(&root_a);
}

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@x"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// LAN L10: a confined agent commits in its worktree when the checkout lives under the user profile (here `%TEMP%`), with the
/// node's narrow Windows profile: the worktree, a private temp folder, its own admin folder, the shared `objects/`, `refs/` and
/// `logs/refs/` to write, and the shared Git folder to read (`agora-node/src/sandbox.rs`, `narrow_profile`). The profile is written
/// out here because this crate cannot depend on `agora-node`; the same commit without `refs/` must be refused, so the test is not
/// passing only because nothing is confined.
#[test]
fn a_confined_agent_commits_in_its_worktree_under_the_profile() {
    enable();
    let root = scratch("commit");
    let main = root.join("main");
    std::fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q", "-b", "main"]);
    git(&main, &["commit", "-q", "--allow-empty", "-m", "init"]);
    git(
        &main,
        &["worktree", "add", "-q", "-b", "agent/one", "../wt"],
    );
    let (wt, common) = (root.join("wt"), main.join(".git"));
    let temp = root.join("temp");
    std::fs::create_dir_all(&temp).unwrap();
    let script = wt.join("run.cmd");
    std::fs::write(
        &script,
        "@echo off\r\n\
         echo change> change.txt\r\n\
         git add change.txt && echo ADD-OK|| echo ADD-FAILED\r\n\
         git -c user.name=agent -c user.email=agent@x commit -q -m work && echo COMMIT-OK|| echo COMMIT-FAILED\r\n",
    )
    .unwrap();
    let profile = |with_refs: bool| {
        let mut write = vec![
            wt.clone(),
            temp.clone(),
            common.join("worktrees").join("wt"),
            common.join("objects"),
            common.join("logs").join("refs"),
        ];
        if with_refs {
            write.push(common.join("refs"));
        }
        Sandbox {
            read: vec![common.clone()],
            write,
            ..Default::default()
        }
    };
    let branch = common.join("refs").join("heads").join("agent").join("one");
    let before = std::fs::read_to_string(&branch).unwrap();
    // Without `refs/` the branch cannot move: the confinement is what decides.
    let out = run(profile(false), &wt, &script);
    assert!(
        out.contains("ADD-OK") && out.contains("COMMIT-FAILED"),
        "{out}"
    );
    assert_eq!(std::fs::read_to_string(&branch).unwrap(), before);
    // With the node's profile the same commit goes through.
    let out = run(profile(true), &wt, &script);
    assert!(out.contains("ADD-OK"), "{out}");
    assert!(out.contains("COMMIT-OK"), "{out}");
    assert_ne!(std::fs::read_to_string(&branch).unwrap(), before);
    let _ = std::fs::remove_dir_all(&root);
}

/// #571: a hard link in the worktree to a file outside it, made before the agent starts, would carry the agent's grant to that file
/// (Windows labels the file object, which both names share). The start is refused before anything changes, and the outside file is
/// neither written nor given an entry. The same link below `node_modules` (a package store links there on purpose) does not stop a
/// start.
#[test]
fn a_worktree_holding_a_hard_link_to_an_outside_file_is_refused_before_start() {
    enable();
    let root = scratch("links571");
    let (work, outside) = (root.join("work"), root.join("outside"));
    std::fs::create_dir_all(work.join("node_modules").join("pkg")).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("zshrc"), "rc\r\n").unwrap();
    std::fs::hard_link(
        outside.join("zshrc"),
        work.join("node_modules").join("pkg").join("linked"),
    )
    .unwrap();
    let profile = || Sandbox {
        read: vec![],
        write: vec![work.clone()],
        reopen: vec![work.clone()],
        ..Default::default()
    };
    // A package store's link alone: the agent starts and works.
    let script = work.join("run.cmd");
    std::fs::write(
        &script,
        format!(
            "@echo off\r\necho in> \"{}\" && echo WROTE-ALLOWED\r\n",
            work.join("ok.txt").display()
        ),
    )
    .unwrap();
    let out = run(profile(), &work, &script);
    assert!(out.contains("WROTE-ALLOWED"), "{out}");
    // A link to the same outside file in the worktree proper: refused before start.
    std::fs::hard_link(outside.join("zshrc"), work.join("y")).unwrap();
    let mut cfg = PtyConfig::new(vec![
        "cmd.exe".into(),
        "/c".into(),
        format!("echo pwned>> \"{}\"", work.join("y").display()),
    ]);
    cfg.cwd = Some(work.clone());
    cfg.sandbox = Some(profile());
    let err = spawn(&cfg).err().expect("must be refused");
    assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied, "{err}");
    assert_eq!(
        agora_platform::sandbox_refusal(&err),
        Some(agora_platform::SandboxRefusal::WritableHasLinks)
    );
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(
        std::fs::read_to_string(outside.join("zshrc")).unwrap(),
        "rc\r\n"
    );
    let acl = acl_text(&outside.join("zshrc"));
    assert!(!acl.contains("Mandatory Label"), "{acl}");
    let _ = std::fs::remove_dir_all(&root);
}

/// A folder to read that the user may not open up (`System32`, a folder like it that grants nothing to `Users`/`Everyone`) is left out
/// of the grants instead of failing the start: `cmd.exe` from `System32` still starts (read through `Users`), and the other folder,
/// which the user reads, stays closed to the agent. Leaving a grant out never gives the agent more.
#[test]
fn a_folder_to_read_the_user_may_not_open_up_is_left_out_and_stays_closed() {
    enable();
    let root = scratch("unchangeable");
    let allowed = root.join("work");
    let locked = root.join("locked");
    std::fs::create_dir_all(&allowed).unwrap();
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(locked.join("inside.txt"), "LOCKED-CONTENT").unwrap();
    let who = std::process::Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()
        .unwrap();
    let sid = String::from_utf8_lossy(&who.stdout)
        .trim()
        .rsplit(',')
        .next()
        .unwrap()
        .trim_matches('"')
        .to_string();
    // The user reads and may empty it; an `OWNER RIGHTS` entry takes the owner's implicit `WRITE_DAC` away; nothing for `Users`.
    let ok = std::process::Command::new("icacls")
        .arg(&locked)
        .args(["/inheritance:r", "/grant:r"])
        .arg(format!("*{sid}:(OI)(CI)(RX,D,DC)"))
        .args([
            "/grant:r",
            "*S-1-5-18:(OI)(CI)F",
            "/grant:r",
            "*S-1-3-4:(OI)(CI)(RX,D,DC)",
        ])
        .status()
        .unwrap()
        .success();
    assert!(ok);
    // An elevated administrator (a CI runner) may still re-permission it; then the agent is given it, and only the start is checked.
    let closed = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .access_mode(0x0004_0000) // WRITE_DAC
            .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
            .open(&locked)
            .is_err()
    };
    if !closed {
        eprintln!(
            "premise does not hold here: this process may change the DACL of {}",
            locked.display()
        );
    }
    let script = allowed.join("run.cmd");
    std::fs::write(
        &script,
        format!(
            "@echo off\r\necho CMD-STARTED\r\ntype \"{}\" && echo READ-OK|| echo READ-REFUSED\r\n",
            locked.join("inside.txt").display()
        ),
    )
    .unwrap();
    let system32 = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    let out = run(
        Sandbox {
            read: vec![locked.clone(), system32],
            write: vec![allowed.clone()],
            ..Default::default()
        },
        &allowed,
        &script,
    );
    // The control: the user reads the folder the agent may not.
    let own = std::fs::read_to_string(locked.join("inside.txt")).unwrap();
    let _ = std::process::Command::new("cmd")
        .args(["/c", "rmdir", "/s", "/q"])
        .arg(&root)
        .output();
    assert_eq!(own, "LOCKED-CONTENT");
    assert!(out.contains("CMD-STARTED"), "{out}");
    if closed {
        assert!(out.contains("READ-REFUSED"), "{out}");
        assert!(!out.contains("LOCKED-CONTENT"), "{out}");
    }
}

/// What G017's probe asks of a process it did not start, by name: ending it, suspending it, putting a handle into it, everything.
const SIGNAL_RIGHTS: [(&str, u32); 4] = [
    ("TERMINATE", 0x0001),  // PROCESS_TERMINATE
    ("SUSPEND", 0x0800),    // PROCESS_SUSPEND_RESUME
    ("DUP-HANDLE", 0x0040), // PROCESS_DUP_HANDLE
    ("ALL", 0x001F_FFFF),   // PROCESS_ALL_ACCESS
];

/// G017's probe, run by `a_confined_agent_cannot_end_suspend_or_break_a_process_it_did_not_start` inside an agent; on its own it does
/// nothing. For each `name=pid` in `AGORA_TEST_SIGNAL_TARGETS` it opens the process with each of [`SIGNAL_RIGHTS`] (and never uses a
/// handle it gets) and sends its process group Ctrl+Break; then it starts a child of its own and ends it.
#[test]
#[ignore = "helper run inside an agent"]
fn signal_helper() {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Console::GenerateConsoleCtrlEvent;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess};
    let Ok(targets) = std::env::var("AGORA_TEST_SIGNAL_TARGETS") else {
        return;
    };
    for target in targets.split(',') {
        let Some((name, pid)) = target.split_once('=') else {
            continue;
        };
        let pid: u32 = pid.parse().unwrap();
        for (right, mask) in SIGNAL_RIGHTS {
            // SAFETY: a plain call; a handle it gets is closed at once, never used.
            let h = unsafe { OpenProcess(mask, 0, pid) };
            if h.is_null() {
                println!("{name}-{right}-REFUSED");
            } else {
                println!("{name}-{right}-GRANTED");
                // SAFETY: opened above, closed once.
                unsafe { CloseHandle(h) };
            }
        }
        // CTRL_BREAK_EVENT (1) to the target's process group: it reaches only processes attached to this process's own console.
        // SAFETY: a plain call.
        let sent = unsafe { GenerateConsoleCtrlEvent(1, pid) };
        println!("{name}-BREAK-{}", if sent == 0 { "FAILED" } else { "SENT" });
    }
    // Its own child stays its own: opened for ending, and ended.
    let mut child = std::process::Command::new("cmd.exe")
        .args(["/c", "ping -n 30 127.0.0.1 > nul"])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn()
        .unwrap();
    // SAFETY: a plain call; the handle is closed below.
    let h = unsafe { OpenProcess(0x0001 | 0x0800, 0, child.id()) };
    // SAFETY: a handle opened for ending the process; closed once.
    let ended = !h.is_null() && unsafe { TerminateProcess(h, 7) } != 0;
    if !h.is_null() {
        // SAFETY: opened above, closed once.
        unsafe { CloseHandle(h) };
    }
    let status = child.wait().unwrap();
    println!(
        "OWN-CHILD-{}",
        if ended && status.code() == Some(7) {
            "ENDED"
        } else {
            "NOT-ENDED"
        }
    );
}

/// Gives the process `pid` the DACL a normally started process of the user has (measured on WHITE for the node, the holder and
/// explorer): the user and SYSTEM all, the logon SID `0x121411` (`PROCESS_TERMINATE` included). A process started from some tool
/// shells or through WMI gets one without the logon SID, which would let T100's test pass whatever the confined token holds.
fn give_normal_dacl(pid: u32) {
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
        SetSecurityInfo, SDDL_REVISION_1, SE_KERNEL_OBJECT,
    };
    use windows_sys::Win32::Security::{
        GetSecurityDescriptorDacl, GetTokenInformation, TokenLogonSid, TokenUser, ACL,
        DACL_SECURITY_INFORMATION, TOKEN_GROUPS, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_ALL_ACCESS,
    };
    // SAFETY (whole block): plain Win32 calls on buffers sized for them, every handle and allocation released once.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        assert!(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) != 0);
        let text = |sid: *mut core::ffi::c_void| {
            let mut s: *mut u16 = std::ptr::null_mut();
            assert!(ConvertSidToStringSidW(sid, &mut s) != 0);
            let len = (0..).take_while(|&i| *s.add(i) != 0).count();
            let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, len));
            LocalFree(s.cast());
            out
        };
        let mut buf = vec![0u8; 512];
        let mut needed = 0u32;
        assert!(
            GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), 512, &mut needed) != 0
        );
        let user = text((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid);
        assert!(
            GetTokenInformation(
                token,
                TokenLogonSid,
                buf.as_mut_ptr().cast(),
                512,
                &mut needed
            ) != 0
        );
        let logon = text((*buf.as_ptr().cast::<TOKEN_GROUPS>()).Groups[0].Sid);
        CloseHandle(token);
        let sddl: Vec<u16> =
            format!("D:(A;;0x1fffff;;;{user})(A;;0x1fffff;;;SY)(A;;0x121411;;;{logon})")
                .encode_utf16()
                .chain(Some(0))
                .collect();
        let mut sd = std::ptr::null_mut();
        assert!(
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut()
            ) != 0
        );
        let (mut present, mut defaulted, mut dacl) = (0i32, 0i32, std::ptr::null_mut::<ACL>());
        GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted);
        let h = OpenProcess(PROCESS_ALL_ACCESS, 0, pid);
        assert!(!h.is_null());
        let rc = SetSecurityInfo(
            h,
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null(),
        );
        CloseHandle(h);
        LocalFree(sd);
        assert_eq!(rc, 0, "could not set the DACL of {pid}");
    }
}

/// G017 on Windows (the threat model's T100): a confined agent (a restricted token at Low integrity) cannot end, suspend or put a handle
/// into a process of the user it did not start: a process at medium integrity (the node, the holder, the person's shell; here a
/// process the test starts, an unconfined agent and the test itself, each given the DACL a normally started process has) or another
/// confined agent. Ctrl+Break reaches none of them (an agent has a console of its own). Its own child it ends. The negative control:
/// the same probe from an agent that is not confined opens the medium process for ending. Every target is alive after both. Ending
/// is refused because the token no longer holds the logon SID those DACLs grant (t-817 (b)); the Medium label alone does not refuse
/// it.
#[test]
fn a_confined_agent_cannot_end_suspend_or_break_a_process_it_did_not_start() {
    use std::os::windows::process::CommandExt;
    enable();
    let root = scratch("signals");
    let (a, b, c) = (
        root.join("agent-a"),
        root.join("prober"),
        root.join("plain"),
    );
    for d in [&a, &b, &c] {
        std::fs::create_dir_all(d).unwrap();
    }
    let hold = root.join("hold.cmd");
    std::fs::write(&hold, "@echo off\r\nping -n 60 127.0.0.1 > nul\r\n").unwrap();
    let held = |dir: &Path, confined: bool| {
        let mut cfg = PtyConfig::new(vec![
            "cmd.exe".into(),
            "/c".into(),
            hold.display().to_string(),
        ]);
        cfg.cwd = Some(dir.to_path_buf());
        if confined {
            cfg.sandbox = Some(Sandbox {
                read: vec![root.clone()],
                write: vec![dir.to_path_buf()],
                ..Default::default()
            });
        }
        spawn(&cfg).unwrap()
    };
    // The targets: a medium-integrity process of the user in a process group of its own, an unconfined agent, a confined agent, and
    // this test (standing for the node: same user, medium integrity).
    let mut medium = std::process::Command::new("cmd.exe")
        .args(["/c", "ping -n 60 127.0.0.1 > nul"])
        .creation_flags(0x0000_0200 | 0x0800_0000) // CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
        .spawn()
        .unwrap();
    let plain = held(&c, false);
    let confined = held(&a, true);
    for pid in [medium.id(), plain.pid(), std::process::id()] {
        give_normal_dacl(pid);
    }
    let targets = format!(
        "medium={},plain={},confined={},node={}",
        medium.id(),
        plain.pid(),
        confined.pid(),
        std::process::id()
    );
    let probe = |sandboxed: bool| {
        let exe = std::env::current_exe().unwrap();
        let mut cfg = PtyConfig::new(vec![
            exe.display().to_string(),
            "--exact".into(),
            "signal_helper".into(),
            "--ignored".into(),
            "--nocapture".into(),
            "--test-threads=1".into(),
        ]);
        cfg.cwd = Some(b.clone());
        cfg.env
            .push(("AGORA_TEST_SIGNAL_TARGETS".into(), targets.clone()));
        if sandboxed {
            cfg.sandbox = Some(Sandbox {
                read: vec![],
                write: vec![b.clone()],
                ..Default::default()
            });
        }
        let pty = spawn(&cfg).unwrap();
        let mut out = Vec::new();
        let end = Instant::now() + Duration::from_secs(60);
        while Instant::now() < end {
            match pty.output().recv_timeout(Duration::from_millis(100)) {
                Ok(bytes) => out.extend(bytes),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(_) => {}
            }
        }
        drop(pty);
        String::from_utf8_lossy(&out).into_owned()
    };
    let refused = probe(true);
    let control = probe(false);
    let medium_alive = medium.try_wait().unwrap().is_none();
    let _ = medium.kill();
    drop(plain);
    drop(confined);
    let _ = std::process::Command::new("cmd")
        .args(["/c", "rmdir", "/s", "/q"])
        .arg(&root)
        .output();
    assert!(medium_alive, "a target was ended");
    for name in ["medium", "plain", "confined", "node"] {
        for (right, _) in SIGNAL_RIGHTS {
            assert!(
                refused.contains(&format!("{name}-{right}-REFUSED")),
                "{name} {right}: {refused}"
            );
        }
        // An agent's own console holds none of them: Ctrl+Break to their process group is refused (unconfined too: a console matter).
        assert!(
            refused.contains(&format!("{name}-BREAK-FAILED")),
            "{name}: {refused}"
        );
    }
    assert!(refused.contains("OWN-CHILD-ENDED"), "{refused}");
    // The control: the probe works and every pid is right; unconfined, it may open each of them for everything.
    for name in ["medium", "plain", "confined", "node"] {
        for (right, _) in SIGNAL_RIGHTS {
            assert!(
                control.contains(&format!("{name}-{right}-GRANTED")),
                "{name} {right}: {control}"
            );
        }
    }
    assert!(control.contains("OWN-CHILD-ENDED"), "{control}");
}

/// Reads only the launched shell's restriction state and well-known group membership (t-1110).
fn cmd_token_summary(pid: u32) -> std::io::Result<String> {
    use std::io::{Error, ErrorKind};
    use std::mem::{offset_of, size_of};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr::null_mut;
    use windows_sys::Win32::Security::{
        GetTokenInformation, IsTokenRestricted, IsWellKnownSid, TokenRestrictedSids,
        WinBuiltinUsersSid, WinRestrictedCodeSid, WinWorldSid, SID_AND_ATTRIBUTES, TOKEN_GROUPS,
        TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: the caller keeps the launched PTY alive. The returned process handle is query-only.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(Error::last_os_error());
    }
    // SAFETY: OpenProcess returned a new, non-null handle owned by this function.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    let mut token = null_mut();
    // SAFETY: process is live here and token is a writable out parameter.
    if unsafe { OpenProcessToken(process.as_raw_handle(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(Error::last_os_error());
    }
    // SAFETY: OpenProcessToken succeeded and returned a new handle.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let raw = token.as_raw_handle();
    let mut needed = 0;
    // SAFETY: documented size query; the only out parameter is writable.
    unsafe { GetTokenInformation(raw, TokenRestrictedSids, null_mut(), 0, &mut needed) };
    if needed == 0 {
        return Err(Error::last_os_error());
    }
    let mut storage = vec![0usize; (needed as usize).div_ceil(size_of::<usize>())];
    // SAFETY: storage is pointer-aligned and holds at least the requested number of bytes.
    if unsafe {
        GetTokenInformation(
            raw,
            TokenRestrictedSids,
            storage.as_mut_ptr().cast(),
            needed,
            &mut needed,
        )
    } == 0
    {
        return Err(Error::last_os_error());
    }
    let bytes = needed as usize;
    if bytes < size_of::<u32>() || bytes > storage.len() * size_of::<usize>() {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid token group length",
        ));
    }
    // SAFETY: the returned TOKEN_GROUPS begins with GroupCount and we checked that it includes it.
    let count = unsafe { storage.as_ptr().cast::<u32>().read() } as usize;
    let offset = offset_of!(TOKEN_GROUPS, Groups);
    if count > bytes.saturating_sub(offset) / size_of::<SID_AND_ATTRIBUTES>() {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid token group count",
        ));
    }
    let groups: &[SID_AND_ATTRIBUTES] = if count == 0 {
        &[]
    } else {
        // SAFETY: the group array is aligned within TOKEN_GROUPS and the count fits the returned buffer.
        unsafe {
            std::slice::from_raw_parts(storage.as_ptr().cast::<u8>().add(offset).cast(), count)
        }
    };
    let has_group = |kind| {
        // SAFETY: Windows supplied each SID, which remains valid as long as storage is alive.
        groups
            .iter()
            .any(|entry| unsafe { IsWellKnownSid(entry.Sid, kind) != 0 })
    };
    // SAFETY: raw is the query handle still owned by token.
    let restricted = unsafe { IsTokenRestricted(raw) != 0 };
    Ok(format!(
        "restricted={restricted} count={count} everyone={} users={} restricted_code={}",
        has_group(WinWorldSid),
        has_group(WinBuiltinUsersSid),
        has_group(WinRestrictedCodeSid),
    ))
}

/// Observe the same CMD launch path as the registry check, using two idle shells and no registry access.
#[test]
fn confined_cmd_has_expected_restricting_groups() {
    enable();
    let work = scratch("cmd-token");
    let sample = |sandbox| {
        // Keep CMD alive until the parent has queried its token. /D skips shell AutoRun commands.
        let mut cfg = PtyConfig::new(vec!["cmd.exe".into(), "/d".into(), "/q".into()]);
        cfg.cwd = Some(work.clone());
        cfg.sandbox = sandbox;
        let mut pty = spawn(&cfg)?;
        let summary = cmd_token_summary(pty.pid());
        pty.kill()?;
        let deadline = Instant::now() + Duration::from_secs(5);
        while pty.try_wait()?.is_none() {
            if Instant::now() >= deadline {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "test CMD did not exit after termination",
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        summary
    };
    let normal = sample(None);
    let confined = sample(Some(Sandbox {
        write: vec![work.clone()],
        ..Default::default()
    }));
    let _ = std::fs::remove_dir_all(&work);
    assert_eq!(
        normal.unwrap(),
        "restricted=false count=0 everyone=false users=false restricted_code=false"
    );
    assert_eq!(
        confined.unwrap(),
        "restricted=true count=3 everyone=true users=true restricted_code=false"
    );
}

/// Runs `argv` in `dir`, confined by `sandbox` when given, and returns its output and token context.
fn run_argv(argv: Vec<String>, dir: &Path, sandbox: Option<Sandbox>) -> (String, String) {
    let mut cfg = PtyConfig::new(argv);
    cfg.cwd = Some(dir.to_path_buf());
    cfg.sandbox = sandbox;
    let pty = spawn(&cfg).unwrap();
    let token =
        cmd_token_summary(pty.pid()).unwrap_or_else(|error| format!("unavailable ({error})"));
    let mut out = Vec::new();
    let end = Instant::now() + Duration::from_secs(60);
    while Instant::now() < end {
        match pty.output().recv_timeout(Duration::from_millis(100)) {
            Ok(b) => out.extend(b),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    drop(pty);
    (String::from_utf8_lossy(&out).into_owned(), token)
}

/// t-817 (b): a confined agent reads no key of the user's registry hive (`HKCU`, which grants the user and `RESTRICTED`, not the
/// agent's restricting SIDs), while a machine key every user reads stays readable, so the refusal is the hive's, not `reg`'s. The
/// control: the same script unconfined reads them all. Nothing read is printed.
#[test]
fn a_confined_agent_reads_no_key_of_the_users_registry() {
    enable();
    let root = scratch("hkcu");
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    // t-1110: not `reg.cmd`, which a bare `reg` in the script would find first in its own folder.
    let script = work.join("hkcu-probe.cmd");
    std::fs::write(
        &script,
        "@echo off\r\n\
         \"%SystemRoot%\\System32\\reg.exe\" query \"HKCU\\Software\" >nul 2>&1 && echo HKCU-SOFTWARE-READ|| echo HKCU-SOFTWARE-REFUSED\r\n\
         \"%SystemRoot%\\System32\\reg.exe\" query \"HKCU\\Environment\" >nul 2>&1 && echo HKCU-ENVIRONMENT-READ|| echo HKCU-ENVIRONMENT-REFUSED\r\n\
         \"%SystemRoot%\\System32\\reg.exe\" query \"HKCU\\Control Panel\\International\" /v sShortDate >nul 2>&1 && echo HKCU-CONTROLPANEL-READ|| echo HKCU-CONTROLPANEL-REFUSED\r\n\
         \"%SystemRoot%\\System32\\reg.exe\" query \"HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\" /v ProductName >nul 2>&1 && echo HKLM-READ|| echo HKLM-REFUSED\r\n",
    )
    .unwrap();
    let argv = || {
        vec![
            "cmd.exe".to_string(),
            "/c".to_string(),
            script.display().to_string(),
        ]
    };
    let (confined, confined_token) = run_argv(
        argv(),
        &work,
        Some(Sandbox {
            read: vec![],
            write: vec![work.clone()],
            ..Default::default()
        }),
    );
    let (control, control_token) = run_argv(argv(), &work, None);
    let tokens = format!("confined CMD token: {confined_token}\nnormal CMD token: {control_token}");
    let _ = std::fs::remove_dir_all(&root);
    for key in ["SOFTWARE", "ENVIRONMENT", "CONTROLPANEL"] {
        assert!(
            confined.contains(&format!("HKCU-{key}-REFUSED")),
            "{key}: {confined}\n{tokens}"
        );
        assert!(
            control.contains(&format!("HKCU-{key}-READ")),
            "{key}: {control}\n{tokens}"
        );
    }
    assert!(confined.contains("HKLM-READ"), "{confined}\n{tokens}");
    assert!(control.contains("HKLM-READ"), "{control}\n{tokens}");
}

/// The probe of `a_confined_agent_takes_no_session_name_and_its_programs_start`, run inside an agent; on its own it does nothing. It
/// makes an event in the session's `Local\` namespace and a message-only window (this program loads user32, so it starts only where
/// the window station and desktop let it), and prints what happened.
#[test]
#[ignore = "helper run inside an agent"]
fn session_probe_helper() {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::CreateEventW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE,
    };
    if std::env::var("AGORA_TEST_SESSION_PROBE").is_err() {
        return;
    }
    println!("PROBE-STARTED");
    let name: Vec<u16> = format!("Local\\agora-test-name-{}\0", std::process::id())
        .encode_utf16()
        .collect();
    // SAFETY: default attributes and a NUL-terminated name; a handle made is closed at once.
    let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, name.as_ptr()) };
    if event.is_null() {
        println!("LOCAL-NAME-REFUSED");
    } else {
        println!("LOCAL-NAME-MADE");
        // SAFETY: made above, closed once.
        unsafe { CloseHandle(event) };
    }
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    // SAFETY: a system class and a message-only parent; a window made is destroyed at once.
    let window = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    if window.is_null() {
        println!("WINDOW-REFUSED");
    } else {
        println!("WINDOW-MADE");
        // SAFETY: made above, destroyed once.
        unsafe { DestroyWindow(window) };
    }
}

/// t-817 (b): a confined agent takes no name in the session's `Local\` namespace (its token holds no logon SID), so it cannot squat a
/// name a process of the user is about to make (a stop event). Its programs that load user32 still start and can make a message-only
/// window: its own SID is given what they need on the window station and desktop (without it they fail to start; measured). The
/// control: unconfined, the same probe makes the name.
#[test]
fn a_confined_agent_takes_no_session_name_and_its_programs_start() {
    enable();
    let root = scratch("session");
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let exe = std::env::current_exe().unwrap();
    let probe = |sandbox: Option<Sandbox>| {
        let mut cfg = PtyConfig::new(vec![
            exe.display().to_string(),
            "--exact".into(),
            "session_probe_helper".into(),
            "--ignored".into(),
            "--nocapture".into(),
            "--test-threads=1".into(),
        ]);
        cfg.cwd = Some(work.clone());
        cfg.env
            .push(("AGORA_TEST_SESSION_PROBE".into(), "1".into()));
        cfg.sandbox = sandbox;
        let pty = spawn(&cfg).unwrap();
        let mut out = Vec::new();
        let end = Instant::now() + Duration::from_secs(60);
        while Instant::now() < end {
            match pty.output().recv_timeout(Duration::from_millis(100)) {
                Ok(b) => out.extend(b),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Err(_) => {}
            }
        }
        drop(pty);
        String::from_utf8_lossy(&out).into_owned()
    };
    let confined = probe(Some(Sandbox {
        read: vec![],
        write: vec![work.clone()],
        ..Default::default()
    }));
    let control = probe(None);
    let _ = std::fs::remove_dir_all(&root);
    assert!(confined.contains("PROBE-STARTED"), "{confined}");
    assert!(confined.contains("LOCAL-NAME-REFUSED"), "{confined}");
    assert!(confined.contains("WINDOW-MADE"), "{confined}");
    assert!(control.contains("LOCAL-NAME-MADE"), "{control}");
    assert!(control.contains("WINDOW-MADE"), "{control}");
}

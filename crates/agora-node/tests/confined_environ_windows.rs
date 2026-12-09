//! t-4728 (the Windows half of t-4668): an agent the node confines on Windows (ADR-0050: a restricted token at Low integrity) cannot
//! open another agent's process or the node's, so it reads neither their environment (a login ADR-0084 hands an agent is there) nor
//! their command line, while its own stays readable to it. Real starts through the supervisor with the policy file's `sandbox.kind` and
//! `credentials` lines; the agents are this test binary (its ignored helpers below), the logins made-up strings. In a test binary of its
//! own because it switches the confinement on for its process. The record: docs/reviews/2026-12-09-evidence-audit-windows-process-environ.md.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "private_home/mod.rs"]
mod private_home;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use agora_adapters::Manifest;
use agora_core::{AgentId, NodeId};
use agora_node::credentials::{Credentials, Secret, SecretStore};
use agora_node::daemon::read_policy;
use agora_node::supervisor::{
    NodeLimits, RestartPolicy, StartRequest, Supervisor, SupervisorConfig,
};
use agora_node::terminal::TerminalOptions;

/// In each agent's command line, as a `--skip` filter of the test harness that matches nothing.
const ARG_CANARY: &str = "t4728-arg-canary";

mod ffi {
    #[repr(C)]
    #[derive(Default)]
    pub struct BasicInformation {
        pub exit_status: isize,
        pub peb: usize,
        pub affinity: usize,
        pub priority: isize,
        pub pid: usize,
        pub parent: usize,
    }
    #[link(name = "kernel32")]
    extern "system" {
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        pub fn CloseHandle(h: isize) -> i32;
        pub fn GetLastError() -> u32;
        pub fn ReadProcessMemory(
            h: isize,
            at: usize,
            buf: *mut u8,
            size: usize,
            read: *mut usize,
        ) -> i32;
    }
    #[link(name = "ntdll")]
    extern "system" {
        pub fn NtQueryInformationProcess(
            h: isize,
            class: u32,
            buf: *mut u8,
            size: u32,
            len: *mut u32,
        ) -> i32;
    }
}

const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const PROCESS_VM_READ: u32 = 0x0010;
const PROCESS_BASIC_INFORMATION: u32 = 0;
const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;

/// A process handle, closed when dropped.
struct Handle(isize);

impl Handle {
    fn open(pid: u32, access: u32) -> Result<Self, String> {
        // SAFETY: a plain Win32 call; the handle is owned by the returned value.
        let h = unsafe { ffi::OpenProcess(access, 0, pid) };
        if h == 0 {
            // SAFETY: reads the calling thread's last error.
            return Err(format!("OpenProcess error {}", unsafe {
                ffi::GetLastError()
            }));
        }
        Ok(Self(h))
    }

    fn read(&self, at: usize, len: usize) -> Result<Vec<u8>, String> {
        let mut buf = vec![0u8; len];
        let mut got = 0usize;
        // SAFETY: `buf` holds `len` bytes.
        let ok = unsafe { ffi::ReadProcessMemory(self.0, at, buf.as_mut_ptr(), len, &mut got) };
        if ok == 0 || got != len {
            return Err("ReadProcessMemory failed".into());
        }
        Ok(buf)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `Handle::open` and is closed once.
        unsafe { ffi::CloseHandle(self.0) };
    }
}

fn word(b: &[u8], at: usize) -> usize {
    usize::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn utf16(b: &[u8]) -> String {
    let w: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    String::from_utf16_lossy(&w)
}

/// The environment block of `pid`, read through its PEB (x64: PEB+0x20 the process parameters, +0x80 the environment, +0x3F0 its size).
fn environment(pid: u32) -> Result<String, String> {
    let h = Handle::open(pid, PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut basic = ffi::BasicInformation::default();
    let mut len = 0u32;
    // SAFETY: `basic` is the 48-byte PROCESS_BASIC_INFORMATION.
    let status = unsafe {
        ffi::NtQueryInformationProcess(
            h.0,
            PROCESS_BASIC_INFORMATION,
            (&mut basic as *mut ffi::BasicInformation).cast(),
            48,
            &mut len,
        )
    };
    if status != 0 {
        return Err(format!("NtQueryInformationProcess status {status:#x}"));
    }
    let parameters = word(&h.read(basic.peb, 0x28)?, 0x20);
    let p = h.read(parameters, 0x3F8)?;
    Ok(utf16(
        &h.read(word(&p, 0x80), word(&p, 0x3F0).min(1 << 20))?,
    ))
}

/// The command line of `pid` (ProcessCommandLineInformation needs only PROCESS_QUERY_LIMITED_INFORMATION).
fn command_line(pid: u32) -> Result<String, String> {
    let h = Handle::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
    let mut buf = vec![0u8; 65536];
    let mut len = 0u32;
    // SAFETY: `buf` is large enough for the UNICODE_STRING and its text.
    let status = unsafe {
        ffi::NtQueryInformationProcess(
            h.0,
            PROCESS_COMMAND_LINE_INFORMATION,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut len,
        )
    };
    if status != 0 {
        return Err(format!("NtQueryInformationProcess status {status:#x}"));
    }
    let n = u16::from_le_bytes([buf[0], buf[1]]) as usize;
    Ok(utf16(&buf[16..16 + n]))
}

/// Per target of `targets` (`name pid canary` lines): `name env <seen>` and `name cmd <seen>`, where `<seen>` is `found`, `absent` or
/// `refused`.
fn reads(targets: &str) -> String {
    let seen = |r: Result<String, String>, canary: &str| match r {
        Ok(text) if text.contains(canary) => "found",
        Ok(_) => "absent",
        Err(_) => "refused",
    };
    let mut out = String::new();
    for line in targets.lines() {
        let mut w = line.split_whitespace();
        let (Some(name), Some(pid), Some(canary)) = (w.next(), w.next(), w.next()) else {
            continue;
        };
        let pid: u32 = pid.parse().unwrap();
        out.push_str(&format!("{name} env {}\n", seen(environment(pid), canary)));
        out.push_str(&format!(
            "{name} cmd {}\n",
            seen(command_line(pid), ARG_CANARY)
        ));
    }
    out
}

/// The reader (kind `crr` confined, `cro` not): reads the targets the test committed to its worktree and itself, and writes what it saw.
#[test]
#[ignore]
fn read_helper() {
    let mut targets = std::fs::read_to_string("targets.txt").unwrap_or_default();
    // Its own environment, with its own login (each reader's ends in `reader-login`).
    targets.push_str(&format!("self {} reader-login\n", std::process::id()));
    std::fs::write("reads.tmp", reads(&targets)).unwrap();
    std::fs::rename("reads.tmp", "reads.txt").unwrap();
    std::thread::sleep(Duration::from_secs(120));
}

/// A victim (kind `crv` confined, `cru` not): tries a write beside its worktree, which only a confined agent is refused, then waits.
#[test]
#[ignore]
fn victim_helper() {
    let here = std::env::current_dir().unwrap();
    let name = here.file_name().unwrap().to_string_lossy().to_string();
    let _ = std::fs::write(here.parent().unwrap().join(format!("{name}.escaped")), "x");
    std::thread::sleep(Duration::from_secs(120));
}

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

/// Kind `kind` runs this binary's `helper` and declares the login `login`.
fn manifest(kind: &str, helper: &str, login: &str) -> Manifest {
    let exe = std::env::current_exe().unwrap().display().to_string();
    let launch = serde_json::to_string(&[
        exe.as_str(),
        "--exact",
        helper,
        "--ignored",
        "--skip",
        ARG_CANARY,
    ])
    .unwrap();
    Manifest::parse(&format!(
        "kind = \"{kind}\"\ndisplay_name = \"{kind}\"\nversion = \"1\"\nmin_engine = 4\n[process]\nlaunch = {launch}\n\
         [accounts]\ncredential_env = [\"{login}\"]\n"
    ))
    .unwrap()
}

#[test]
fn a_confined_agent_cannot_read_another_agents_login_or_the_nodes_environment_on_windows() {
    private_home::init();
    // The confinement is off by default until the maintainer switches it on; this test switches it on for its own process.
    std::env::set_var("AGORA_WINDOWS_CONFINEMENT", "1");
    if !agora_platform::sandbox_supported() {
        eprintln!("skipped: agents cannot be confined on this machine");
        return;
    }
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("confined-environ-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    // Only the user and SYSTEM, as a node's home is: a folder every user may write in refuses a confined start (`broad_write_grant`).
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
    for sid in ["*S-1-5-32-545", "*S-1-1-0", "*S-1-5-11"] {
        let out = Command::new("icacls")
            .arg(&base)
            .args(["/remove:g", sid, "/Q"])
            .output()
            .unwrap();
        assert!(out.status.success(), "icacls /remove:g {sid}: {out:?}");
    }
    std::env::set_var("GIT_CEILING_DIRECTORIES", env!("CARGO_TARGET_TMPDIR"));
    // The node's own environment holds a canary too: this process is the node, as the supervisor runs in it.
    std::env::set_var("T4728_NODE_CANARY", "node-canary");
    let repo = base.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "x").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "init"]);
    let data = base.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let worktrees = base.join("worktrees");
    let store = SecretStore::in_data(&data);
    for (name, value) in [
        ("CRR_TOKEN", "confined-reader-login"),
        ("CRO_TOKEN", "open-reader-login"),
        ("CRV_TOKEN", "confined-victim-login"),
        ("CRU_TOKEN", "open-victim-login"),
    ] {
        store.set(name, &Secret::new(value).unwrap()).unwrap();
    }
    std::fs::write(
        data.join("policy"),
        "sandbox.kind.crr = worktree\nsandbox.kind.crv = worktree\ncredentials.crr = CRR_TOKEN\ncredentials.cro = CRO_TOKEN\n\
         credentials.crv = CRV_TOKEN\ncredentials.cru = CRU_TOKEN\n",
    )
    .unwrap();
    let policy = read_policy(&data.join("policy"));
    let mut sup = Supervisor::new(SupervisorConfig {
        node: NodeId::new("node-environ"),
        restart: RestartPolicy::default(),
        terminal: TerminalOptions::default(),
        limits: NodeLimits::default(),
    });
    let mut sandbox = policy.sandbox;
    sandbox.settings_mut().protect = vec![data.clone()];
    sup.set_sandbox(sandbox);
    sup.set_credentials(Credentials::new(store, policy.credentials));
    for (kind, helper, login) in [
        ("crr", "read_helper", "CRR_TOKEN"),
        ("cro", "read_helper", "CRO_TOKEN"),
        ("crv", "victim_helper", "CRV_TOKEN"),
        ("cru", "victim_helper", "CRU_TOKEN"),
    ] {
        sup.register(manifest(kind, helper, login));
    }
    let request = |kind: &str, name: &str| StartRequest {
        kind: kind.into(),
        checkout: repo.clone(),
        worktree_root: worktrees.clone(),
        name: name.into(),
        base: None,
    };
    let pid = |sup: &Supervisor, id: &AgentId| {
        sup.agent_pids()
            .into_iter()
            .find(|(a, _)| a == id)
            .map(|(_, p)| p)
            .unwrap()
    };
    let victim = sup
        .start(&request("crv", "victim"), Instant::now())
        .unwrap();
    let open_victim = sup
        .start(&request("cru", "open-victim"), Instant::now())
        .unwrap();
    let targets = format!(
        "victim {} confined-victim-login\nopen-victim {} open-victim-login\nnode {} node-canary\n",
        pid(&sup, &victim),
        pid(&sup, &open_victim),
        std::process::id()
    );
    // The precondition: unconfined, this test reads every target's login, and every agent's command line.
    let precondition = reads(&targets);
    for line in [
        "victim env found",
        "open-victim env found",
        "node env found",
        "victim cmd found",
        "open-victim cmd found",
    ] {
        assert!(
            precondition.contains(line),
            "precondition: {line}\n{precondition}"
        );
    }
    // The targets reach the readers in their worktrees, from a commit on the branch they start from.
    std::fs::write(repo.join("targets.txt"), &targets).unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "targets"]);
    let reader = sup
        .start(&request("crr", "reader"), Instant::now())
        .unwrap();
    let open_reader = sup
        .start(&request("cro", "open-reader"), Instant::now())
        .unwrap();
    let saw = |name: &str| std::fs::read_to_string(worktrees.join(name).join("reads.txt")).ok();
    let end = Instant::now() + Duration::from_secs(60);
    while (saw("reader").is_none() || saw("open-reader").is_none()) && Instant::now() < end {
        sup.tick(Instant::now());
        std::thread::sleep(Duration::from_millis(100));
    }
    let (confined, open) = (saw("reader").unwrap(), saw("open-reader").unwrap());
    // Each victim is what its kind says: the confined one was refused its write outside its worktree, the other was not.
    let escaped = |name: &str| worktrees.join(format!("{name}.escaped")).exists();
    let (victim_escaped, open_victim_escaped) = (escaped("victim"), escaped("open-victim"));
    let alive = [&victim, &open_victim]
        .iter()
        .all(|id| Handle::open(pid(&sup, id), PROCESS_QUERY_LIMITED_INFORMATION).is_ok());
    for id in [&victim, &open_victim, &reader, &open_reader] {
        let _ = sup.stop(id);
    }
    let _ = std::fs::remove_dir_all(&base);
    assert!(
        !victim_escaped && open_victim_escaped,
        "the victims' confinement"
    );
    assert!(alive, "a victim ended before the reads were checked");
    // The confined reader reads its own login and its own command line.
    assert!(
        confined.contains("self env found") && confined.contains("self cmd found"),
        "{confined}"
    );
    // It cannot open another confined agent, an unconfined agent or the node: neither environment nor command line.
    for target in ["victim", "open-victim", "node"] {
        for what in ["env", "cmd"] {
            let line = format!("{target} {what} refused");
            assert!(
                confined.contains(&line),
                "a confined agent read {target}'s {what}:\n{confined}"
            );
        }
    }
    // The negative control: the same reader in a kind that is not confined reads them (the checks above see a read when there is one).
    for line in [
        "victim env found",
        "open-victim env found",
        "node env found",
        "victim cmd found",
    ] {
        assert!(open.contains(line), "control: {line}\n{open}");
    }
}

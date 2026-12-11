//! ADR-0166 (t-5518): a stand-in for a tool's own updater, so the node's runner is tested without any real updater. It keeps its
//! state in files beside its own program (each test copies it into a folder of its own):
//!
//! - `update-version`: prints the version in `fake-update-version.txt` (else `1.0.0`); once `fake-update-broken.txt` exists it
//!   prints an error and ends with status 1, as a program whose update left it unable to start (t-6307).
//! - `update [words...]`: writes its words to `fake-update-args.txt` and its environment's names to `fake-update-env.txt`, prints
//!   a line to its output and one to its error stream, then by its words: `--break` writes `fake-update-broken.txt` first;
//!   `--fail` ends with status 2; `--hang` waits an hour; `--child` starts `update-sleep` and ends at once (the child outlives it);
//!   `--long` prints a progress bar redrawn with `\r` and one line of 10000 bytes; otherwise it writes `2.0.0` as its version and
//!   says so.
//! - `update-sleep`: writes its process id to `fake-update-grandchild.pid` and waits an hour.
//!
//! Run as `npm` (a link of that name, t-6307), it is a stand-in for npm's two answers the node reads: `--version` prints
//! `fake-npm-version.txt` (else `12.0.2`), and `config get KEY...` prints `KEY=value` lines from `fake-npm-config.txt`'s own
//! `KEY=value` lines (else empty). Each call's words are appended to `fake-npm-calls.txt`.

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

fn beside(name: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Handles `args` (without the program) when they ask for the updater, or when this program runs as `npm`; `None` otherwise.
pub fn run(args: &[String]) -> Option<ExitCode> {
    let me = std::env::current_exe().ok();
    if me
        .as_deref()
        .and_then(|p| p.file_stem())
        .is_some_and(|s| s == "npm")
    {
        return Some(npm(args));
    }
    match args.first().map(String::as_str) {
        Some("update-version") => {
            if beside("fake-update-broken.txt").exists() {
                eprintln!("Error: fake program not installed");
                return Some(ExitCode::from(1));
            }
            let v = std::fs::read_to_string(beside("fake-update-version.txt"))
                .unwrap_or_else(|_| "1.0.0".into());
            println!("fake {}", v.trim());
            Some(ExitCode::SUCCESS)
        }
        Some("update-sleep") => {
            let _ = std::fs::write(
                beside("fake-update-grandchild.pid"),
                std::process::id().to_string(),
            );
            std::thread::sleep(Duration::from_secs(3600));
            Some(ExitCode::SUCCESS)
        }
        Some("update") => Some(update(&args[1..])),
        _ => None,
    }
}

fn update(words: &[String]) -> ExitCode {
    let _ = std::fs::write(beside("fake-update-args.txt"), words.join("\n"));
    let names: Vec<String> = std::env::vars_os()
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect();
    let _ = std::fs::write(beside("fake-update-env.txt"), names.join("\n"));
    println!("Checking for updates...");
    eprintln!("note: fake updater");
    let has = |w: &str| words.iter().any(|x| x == w);
    if has("--break") {
        let _ = std::fs::write(beside("fake-update-broken.txt"), "");
    }
    if has("--fail") {
        eprintln!("error: could not update");
        return ExitCode::from(2);
    }
    if has("--hang") {
        std::thread::sleep(Duration::from_secs(3600));
        return ExitCode::SUCCESS;
    }
    if has("--child") {
        if let Ok(me) = std::env::current_exe() {
            let _ = std::process::Command::new(me)
                .arg("update-sleep")
                .stdin(std::process::Stdio::null())
                .spawn();
        }
        // Long enough for the child to write its id.
        std::thread::sleep(Duration::from_millis(500));
        return ExitCode::SUCCESS;
    }
    if has("--long") {
        let mut out = std::io::stdout().lock();
        for pct in [10, 50, 100] {
            let _ = write!(out, "\rdownloading {pct}%");
        }
        let _ = writeln!(out, "\n{}", "x".repeat(10_000));
        let _ = out.flush();
        return ExitCode::SUCCESS;
    }
    let _ = std::fs::write(beside("fake-update-version.txt"), "2.0.0");
    println!("Updated to 2.0.0");
    ExitCode::SUCCESS
}

/// npm's stand-in: `--version` and `config get KEY...`.
fn npm(args: &[String]) -> ExitCode {
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(beside("fake-npm-calls.txt"))
    {
        let _ = writeln!(f, "{}", args.join(" "));
    }
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--version"] => {
            let v = std::fs::read_to_string(beside("fake-npm-version.txt"))
                .unwrap_or_else(|_| "12.0.2".into());
            println!("{}", v.trim());
            ExitCode::SUCCESS
        }
        ["config", "get", keys @ ..] if !keys.is_empty() => {
            let config = std::fs::read_to_string(beside("fake-npm-config.txt")).unwrap_or_default();
            for key in keys {
                let value = config
                    .lines()
                    .find_map(|l| l.split_once('=').filter(|(k, _)| k == key).map(|(_, v)| v))
                    .unwrap_or("");
                println!("{key}={value}");
            }
            ExitCode::SUCCESS
        }
        _ => ExitCode::from(1),
    }
}

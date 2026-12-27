//! t-15740: what a flow test counts on its own, so that it does not lean on the hub's word.
//!
//! - `--record-input DIR` (beside `--script`): everything typed into the agent's terminal is written to `DIR/<socket name>.typed`, the
//!   name of the agent's mesh socket (`agent-1.typed`), as it came. Not for a script whose frames read input themselves.
//!   With `--adapter` it is each prompt the adapter gets.
//! - `--stand-in-check FILE` as the program of a flow's check: adds the folder it runs in as a line to FILE, then ends with the number on
//!   the first line of `FILE.ends`, which it takes away (nothing there: 0). It says `check <n>` with that number. While `FILE.hold` is there
//!   it runs on, for at most a minute.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn after<'a>(args: &'a [String], name: &str) -> Option<&'a String> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1)
}

fn add(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?
        .write_all(bytes)
}

/// Starts writing down what is typed, on a thread of its own, when `args` ask for it.
pub fn start(args: &[String]) {
    let Some(dir) = after(args, "--record-input") else {
        return;
    };
    // An adapter's input is the node's protocol; it writes its prompts down itself ([`prompt`]).
    if args.iter().any(|a| a == "--adapter") {
        return;
    }
    let Some(name) = crate::relay::own_socket(args)
        .as_deref()
        .and_then(Path::file_stem)
        .map(|s| s.to_string_lossy().into_owned())
    else {
        eprintln!(
            "agora-fake-agent: --record-input: no agora-mesh socket in the MCP configuration"
        );
        return;
    };
    let file = PathBuf::from(dir).join(format!("{name}.typed"));
    // As a real terminal program: without it a Windows console keeps the paste's marks to itself and hands over whole lines only. Before
    // the first frame, which says that a paste may come.
    let raw = agora_platform::RawMode::enable()
        .map_err(|e| eprintln!("agora-fake-agent: --record-input: {e}"));
    let _ = std::thread::Builder::new()
        .name("fake-record-input".into())
        .spawn(move || {
            let _raw = raw;
            let mut input = std::io::stdin();
            let mut buf = [0u8; 4096];
            // Why nothing more is written down goes to `NAME.ended`: silence alone would look as if nothing was typed.
            let why = loop {
                match input.read(&mut buf) {
                    Ok(0) => break "a read of 0 bytes".to_string(),
                    Ok(n) => {
                        if let Err(e) = add(&file, &buf[..n]) {
                            break format!("write: {e}");
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => break format!("read: {e}"),
                }
            };
            let _ = add(&file.with_extension("ended"), why.as_bytes());
        });
}

/// An adapter's prompt, for an adapter started with `--record-input DIR`: written as a terminal agent's is, with the mark a paste ends
/// with behind it. `servers` are the `mcpServers` of its session.
pub(crate) fn prompt(servers: &serde_json::Value, text: &str) -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let name = crate::relay::socket_in_servers(servers);
    let name = name.as_deref().and_then(Path::file_stem);
    if let (Some(dir), Some(name)) = (after(&args, "--record-input"), name) {
        let file = PathBuf::from(dir).join(format!("{}.typed", name.to_string_lossy()));
        add(&file, format!("{text}\x1b[201~\r").as_bytes())?;
    }
    Ok(())
}

/// The check's stand-in, when `args` are one: the number it ends with.
pub fn check(args: &[String]) -> Option<u8> {
    let [first, file] = args else {
        return None;
    };
    if first != "--stand-in-check" {
        return None;
    }
    let dir = std::env::current_dir().unwrap_or_default();
    let ends = PathBuf::from(format!("{file}.ends"));
    let text = std::fs::read_to_string(&ends).unwrap_or_default();
    let mut lines = text.lines();
    let code = lines
        .next()
        .and_then(|l| l.trim().parse().ok())
        .unwrap_or(0);
    let rest: String = lines.map(|l| format!("{l}\n")).collect();
    if !text.is_empty() && std::fs::write(&ends, rest).is_err() {
        return Some(3);
    }
    if add(Path::new(file), format!("{}\n", dir.display()).as_bytes()).is_err() {
        return Some(3);
    }
    let hold = PathBuf::from(format!("{file}.hold"));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while hold.exists() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    println!("check {code}");
    Some(code)
}

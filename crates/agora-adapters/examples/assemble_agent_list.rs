//! M2.9 (ADR-0092 step 4): assemble the first-party agent list's payload from the reviewed entries, ready for the release step to sign.
//! `cargo run -p agora-adapters --example assemble_agent_list -- <reviewed dir> <version> <expires_ms> <out>`
//! `<reviewed dir>` holds `publishers.json` (an array of `{id, key, revoked}`) and one reviewed entry per `*.entry.json` file (the
//! format of `docs/specs/agent-packages.md`). The payload is the same bytes on every run for the same files (`assemble_list`), and every
//! entry passes the node's own checks or nothing is written. It prints the number of entries and the payload's SHA-256, which a second
//! person can compare before signing. It signs nothing: the key is the release step's.

use std::{fs, path::Path, process::ExitCode};

use agora_adapters::agent_packages::assemble_list;

fn main() -> ExitCode {
    let mut a = std::env::args().skip(1);
    let (Some(dir), Some(version), Some(expires), Some(out)) =
        (a.next(), a.next(), a.next(), a.next())
    else {
        eprintln!("usage: assemble_agent_list <reviewed dir> <version> <expires_ms> <out>");
        return ExitCode::from(2);
    };
    let (Ok(version), Ok(expires_ms)) = (version.parse::<u64>(), expires.parse::<u64>()) else {
        eprintln!("assemble_agent_list: version and expires_ms are whole numbers");
        return ExitCode::from(2);
    };
    let dir = Path::new(&dir);
    let read = |p: &Path| -> Result<serde_json::Value, String> {
        let text = fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))
    };
    let publishers = match read(&dir.join("publishers.json")) {
        Ok(serde_json::Value::Array(p)) => p,
        Ok(_) => {
            eprintln!("assemble_agent_list: publishers.json is not an array");
            return ExitCode::from(1);
        }
        Err(e) => {
            eprintln!("assemble_agent_list: {e}");
            return ExitCode::from(1);
        }
    };
    let mut files: Vec<_> = match fs::read_dir(dir) {
        Ok(d) => d
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().ends_with(".entry.json"))
            .collect(),
        Err(e) => {
            eprintln!("assemble_agent_list: {}: {e}", dir.display());
            return ExitCode::from(1);
        }
    };
    files.sort();
    let mut entries = Vec::new();
    for f in &files {
        match read(f) {
            Ok(v) => entries.push(v),
            Err(e) => {
                eprintln!("assemble_agent_list: {e}");
                return ExitCode::from(1);
            }
        }
    }
    let payload = match assemble_list(version, expires_ms, &publishers, &entries) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("assemble_agent_list: refused: {e:?}");
            return ExitCode::from(1);
        }
    };
    if let Err(e) = fs::write(&out, &payload) {
        eprintln!("assemble_agent_list: {out}: {e}");
        return ExitCode::from(1);
    }
    let digest = ring::digest::digest(&ring::digest::SHA256, payload.as_bytes());
    let hex: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    println!("{} entries, payload sha256 {hex}", entries.len());
    ExitCode::SUCCESS
}

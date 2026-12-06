//! ADR-0117 Amendment A (step 6, S3): assemble the detection-rule list's payload from the shipped manifests, ready for the release step
//! to sign. `cargo run -p agora-adapters --example assemble_rules_list -- <manifests dir> <version> <expires_ms> <out>`
//! `<manifests dir>` holds the built-in manifests (`*.toml`, as `manifests/agents/`). The payload is the same bytes on every run for the
//! same files (`assemble_rules_list`), and every entry laid over its own manifest gives back that manifest's rules, or nothing is
//! written. It prints the number of kinds and the payload's SHA-256, which a second person can compare before signing. It signs nothing
//! (the key is the release step's), and it does not replay the fixtures: the release step runs that test on what this wrote.

use std::{fs, path::Path, process::ExitCode};

use agora_adapters::rules_update::assemble_rules_list;

fn main() -> ExitCode {
    let mut a = std::env::args().skip(1);
    let (Some(dir), Some(version), Some(expires), Some(out)) =
        (a.next(), a.next(), a.next(), a.next())
    else {
        eprintln!("usage: assemble_rules_list <manifests dir> <version> <expires_ms> <out>");
        return ExitCode::from(2);
    };
    let (Ok(version), Ok(expires_ms)) = (version.parse::<u64>(), expires.parse::<u64>()) else {
        eprintln!("assemble_rules_list: version and expires_ms are whole numbers");
        return ExitCode::from(2);
    };
    let dir = Path::new(&dir);
    let mut files: Vec<_> = match fs::read_dir(dir) {
        Ok(d) => d
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect(),
        Err(e) => {
            eprintln!("assemble_rules_list: {}: {e}", dir.display());
            return ExitCode::from(1);
        }
    };
    files.sort();
    let mut texts = Vec::new();
    for f in &files {
        match fs::read_to_string(f) {
            Ok(t) => texts.push(t),
            Err(e) => {
                eprintln!("assemble_rules_list: {}: {e}", f.display());
                return ExitCode::from(1);
            }
        }
    }
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let payload = match assemble_rules_list(version, expires_ms, &refs) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("assemble_rules_list: refused: {e:?}");
            return ExitCode::from(1);
        }
    };
    if let Err(e) = fs::write(&out, &payload) {
        eprintln!("assemble_rules_list: {out}: {e}");
        return ExitCode::from(1);
    }
    let kinds = serde_json::from_str::<serde_json::Value>(&payload)
        .ok()
        .and_then(|v| v["kinds"].as_array().map(Vec::len))
        .unwrap_or(0);
    let digest = ring::digest::digest(&ring::digest::SHA256, payload.as_bytes());
    let hex: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    println!("{kinds} kinds, payload sha256 {hex}");
    ExitCode::SUCCESS
}

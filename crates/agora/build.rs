//! Embeds the built web app (`apps/web/dist`) into the binary so `agora hub run` serves it with no extra files.
//! When the app has not been built (a plain `cargo build`, CI's Rust jobs) nothing is embedded and `--web DIR` is the
//! way to serve it. Release builds run `npm run build` in `apps/web` first.
//! Each file is stored raw deflate when that makes it smaller (t-4458: about 5.5 MB of web app takes 1.4 MB, which keeps the
//! binary under ADR-0022's 40 MB); the hub inflates it once, on its first request (`agora_hub::web::PackedAssets`). The level is
//! fixed and raw deflate has no header, so two builds of one tree embed the same bytes.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let path = e.path();
        if path.is_dir() {
            walk(&path, root, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            let name = rel.to_string_lossy().replace('\\', "/");
            out.push((name, path));
        }
    }
}

/// Raw deflate (RFC 1951) at a fixed level; `None` if the encoder fails.
fn deflate(raw: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write as _;
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(9));
    e.write_all(raw).ok()?;
    e.finish().ok()
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let dist = manifest.join("../../apps/web/dist");
    println!("cargo:rerun-if-changed={}", dist.display());
    println!("cargo:rerun-if-env-changed=AGORA_NO_EMBED_WEB");
    let mut files = Vec::new();
    if dist.join("index.html").is_file() && std::env::var_os("AGORA_NO_EMBED_WEB").is_none() {
        walk(&dist, &dist, &mut files);
    }
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
    let packed_dir = out_dir.join("web");
    let _ = std::fs::remove_dir_all(&packed_dir);
    let mut src = String::from("pub static WEB_FILES: &[agora_hub::web::PackedFile] = &[\n");
    for (i, (name, path)) in files.iter().enumerate() {
        let abs = path.canonicalize().unwrap_or_else(|_| path.clone());
        let Ok(raw) = std::fs::read(&abs) else {
            println!("cargo:warning=could not read {}", abs.display());
            continue;
        };
        // Stored deflated only when that is smaller; a file that cannot be written deflated is embedded raw.
        let packed = deflate(&raw).filter(|d| d.len() < raw.len()).and_then(|d| {
            std::fs::create_dir_all(&packed_dir).ok()?;
            let at = packed_dir.join(format!("{i}.deflate"));
            std::fs::write(&at, d).ok()?;
            Some(at)
        });
        let (deflated, from) = match packed {
            Some(at) => (true, at),
            None => (false, abs),
        };
        let _ = writeln!(
            src,
            "    agora_hub::web::PackedFile {{ name: {name:?}, deflated: {deflated}, len: {}, bytes: include_bytes!({:?}) }},",
            raw.len(),
            from.display().to_string()
        );
    }
    src.push_str("];\n");
    let out = out_dir.join("web_files.rs");
    if let Err(e) = std::fs::write(&out, src) {
        println!("cargo:warning=could not write {}: {e}", out.display());
    }
}

//! Embeds the built web app (`apps/web/dist`) into the binary so `agora hub run` serves it with no extra files.
//! When the app has not been built (a plain `cargo build`, CI's Rust jobs) nothing is embedded and `--web DIR` is the
//! way to serve it. Release builds run `npm run build` in `apps/web` first.
//! Each file is stored raw deflate when that makes it smaller (t-4458: about 5.5 MB of web app takes 1.4 MB, which keeps the
//! binary under ADR-0022's 40 MB); the hub inflates it once, on its first request (`agora_hub::web::PackedAssets`). A release build
//! packs with zopfli (t-15599): the same format, searched for longer, about 4 % smaller for every download; other builds take flate2
//! at a fixed level, which is quick. Both give the same bytes for the same input and raw deflate has no header, so two builds of one
//! tree embed the same bytes. Every packed file is unpacked again here and compared with its source; a difference stops the build.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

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

/// Raw deflate (RFC 1951); `None` if the encoder fails.
fn deflate(raw: &[u8], small: bool) -> Option<Vec<u8>> {
    use std::io::Write as _;
    if small {
        let mut out = Vec::new();
        zopfli::compress(
            zopfli::Options::default(),
            zopfli::Format::Deflate,
            raw,
            &mut out,
        )
        .ok()?;
        return Some(out);
    }
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::new(9));
    e.write_all(raw).ok()?;
    e.finish().ok()
}

/// Whether `packed` unpacks to exactly `raw`.
fn unpacks_to(packed: &[u8], raw: &[u8]) -> bool {
    use std::io::Read as _;
    let mut back = Vec::with_capacity(raw.len());
    flate2::read::DeflateDecoder::new(packed)
        .read_to_end(&mut back)
        .is_ok()
        && back == raw
}

/// Each file's bytes and, where that is smaller, its packed bytes; in the order of `files`. Several files at once: the largest takes
/// seconds with zopfli. `None` for a file that could not be read.
type Packed = Option<(Vec<u8>, Option<Vec<u8>>)>;
fn pack_all(files: &[(String, PathBuf)], small: bool) -> Vec<Packed> {
    // The largest first, so that none of them starts last.
    let mut order: Vec<usize> = (0..files.len()).collect();
    order
        .sort_by_key(|&i| std::cmp::Reverse(std::fs::metadata(&files[i].1).map_or(0, |m| m.len())));
    // Cargo's own number of jobs, so that `-j` holds here too.
    let jobs = std::env::var("NUM_JOBS")
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 8);
    let next = AtomicUsize::new(0);
    let mut out: Vec<Packed> = files.iter().map(|_| None).collect();
    let done: Vec<(usize, Packed)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..jobs)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    while let Some(&i) = order.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let (name, path) = &files[i];
                        let Ok(raw) = std::fs::read(path) else {
                            mine.push((i, None));
                            continue;
                        };
                        // Stored deflated only when that is smaller; a file that cannot be written deflated is embedded raw.
                        let packed = deflate(&raw, small).filter(|d| d.len() < raw.len());
                        if let Some(d) = &packed {
                            assert!(unpacks_to(d, &raw), "{name} does not unpack to its source");
                        }
                        mine.push((i, Some((raw, packed))));
                    }
                    mine
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| match w.join() {
                Ok(done) => done,
                Err(e) => std::panic::resume_unwind(e),
            })
            .collect()
    });
    for (i, packed) in done {
        out[i] = packed;
    }
    out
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
    // "release" for every profile that inherits it (the published programs are built with release-lto).
    let small = std::env::var("PROFILE").is_ok_and(|p| p == "release");
    let packed = pack_all(&files, small);
    for (i, ((name, path), packed)) in files.iter().zip(packed).enumerate() {
        let abs = path.canonicalize().unwrap_or_else(|_| path.clone());
        let Some((raw, packed)) = packed else {
            println!("cargo:warning=could not read {}", abs.display());
            continue;
        };
        let packed = packed.and_then(|d| {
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

//! Registry packages on disk (ADR-0044): a package is a plain tar of a manifest and, for an L3 adapter, the files its command runs.
//! Nothing in it is trusted: this reads only regular files with safe relative paths, within fixed limits, and never executes anything.

use std::path::{Path, PathBuf};

const MAX_FILES: usize = 64;
const MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageError {
    /// Not a tar this reader accepts (links, devices, extended headers and truncated archives are refused).
    Malformed,
    /// An absolute path, a `..`, an empty name or a name with a backslash, a colon or a NUL (a colon is a drive or a stream on
    /// Windows, where joining such a name to the package folder would leave it).
    UnsafePath(String),
    TooManyFiles,
    TooLarge,
    /// No `manifest.toml` at the top.
    NoManifest,
    /// The manifest is not TOML, or its `kind` is not the package's name.
    BadManifest,
    /// The package name is not a plain lowercase name.
    BadName,
    /// An `[adapter] command` entry names a file the package does not hold.
    MissingFile(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub data: Vec<u8>,
    pub executable: bool,
}

/// A package or kind name: lowercase letters, digits, `-` and `_`, starting with a letter or digit, at most 64 characters.
pub fn valid_name(name: &str) -> bool {
    let mut c = name.chars();
    matches!(c.next(), Some(f) if f.is_ascii_lowercase() || f.is_ascii_digit())
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn octal(field: &[u8]) -> Option<usize> {
    let s: String = field
        .iter()
        .take_while(|b| **b != 0)
        .map(|b| *b as char)
        .collect();
    let s = s.trim();
    if s.is_empty() {
        return Some(0);
    }
    usize::from_str_radix(s, 8).ok()
}

fn text(field: &[u8]) -> String {
    String::from_utf8_lossy(&field[..field.iter().position(|b| *b == 0).unwrap_or(field.len())])
        .into_owned()
}

/// A file's path in a package: relative, `/`-separated, and every part a plain name on every system (`.` aside, as tar writes `./x`):
/// no drive, `:` stream, reserved device name (`CON`, `NUL`, `COM1`...), trailing dot or space, 8.3 short name or wildcard, which
/// Windows would give a second meaning (follow-ups, t-581).
fn safe(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains(['\\', ':', '\0'])
        && path.split('/').all(agora_platform::portable_component)
}

/// Reads the regular files of a plain (uncompressed, ustar) tar.
pub fn unpack(bytes: &[u8]) -> Result<Vec<Entry>, PackageError> {
    let mut out = Vec::new();
    let (mut at, mut total) = (0usize, 0usize);
    loop {
        let Some(h) = bytes.get(at..at + 512) else {
            return Err(PackageError::Malformed);
        };
        if h.iter().all(|b| *b == 0) {
            return Ok(out);
        }
        let size = octal(&h[124..136]).ok_or(PackageError::Malformed)?;
        let mode = octal(&h[100..108]).ok_or(PackageError::Malformed)?;
        let name = text(&h[0..100]);
        let prefix = text(&h[345..500]);
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let start = at.checked_add(512).ok_or(PackageError::Malformed)?;
        let padded = size
            .checked_next_multiple_of(512)
            .ok_or(PackageError::Malformed)?;
        at = start.checked_add(padded).ok_or(PackageError::Malformed)?;
        match h[156] {
            b'0' | 0 => {
                let mut trimmed = path.as_str();
                while let Some(rest) = trimmed.strip_prefix("./") {
                    trimmed = rest;
                }
                let path = trimmed.to_string();
                if !safe(&path) {
                    return Err(PackageError::UnsafePath(path));
                }
                if out
                    .iter()
                    .any(|e: &Entry| e.path.eq_ignore_ascii_case(&path))
                {
                    return Err(PackageError::Malformed);
                }
                total = total.saturating_add(size);
                if total > MAX_BYTES {
                    return Err(PackageError::TooLarge);
                }
                if out.len() >= MAX_FILES {
                    return Err(PackageError::TooManyFiles);
                }
                let end = start.checked_add(size).ok_or(PackageError::Malformed)?;
                let data = bytes
                    .get(start..end)
                    .ok_or(PackageError::Malformed)?
                    .to_vec();
                out.push(Entry {
                    path,
                    data,
                    executable: mode & 0o111 != 0,
                });
            }
            b'5' => {
                if size != 0 {
                    return Err(PackageError::Malformed);
                }
            }
            _ => return Err(PackageError::Malformed),
        }
    }
}

/// The manifest to register: the package's own `manifest.toml`, checked to be the kind `name`, with each `[adapter] command` entry
/// that starts with `./` pointing into `dir` (and required to be a file of the package).
pub fn registered_manifest(
    name: &str,
    entries: &[Entry],
    dir: &Path,
) -> Result<String, PackageError> {
    if !valid_name(name) {
        return Err(PackageError::BadName);
    }
    let m = entries
        .iter()
        .find(|e| e.path == "manifest.toml")
        .ok_or(PackageError::NoManifest)?;
    let src = std::str::from_utf8(&m.data).map_err(|_| PackageError::BadManifest)?;
    let mut doc: toml::Table = src.parse().map_err(|_| PackageError::BadManifest)?;
    if doc.get("kind").and_then(|k| k.as_str()) != Some(name) {
        return Err(PackageError::BadManifest);
    }
    if let Some(cmd) = doc
        .get_mut("adapter")
        .and_then(|a| a.get_mut("command"))
        .and_then(|c| c.as_array_mut())
    {
        for item in cmd.iter_mut() {
            let Some(s) = item.as_str() else { continue };
            if let Some(rel) = s.strip_prefix("./") {
                if !safe(rel) || !entries.iter().any(|e| e.path == rel) {
                    return Err(PackageError::MissingFile(s.to_string()));
                }
                *item = toml::Value::String(dir.join(rel).to_string_lossy().into_owned());
            }
        }
    }
    toml::to_string(&doc).map_err(|_| PackageError::BadManifest)
}

/// The program an adapter manifest runs, for the question "do you want to install this".
pub fn adapter_command(entries: &[Entry]) -> Option<Vec<String>> {
    let m = entries.iter().find(|e| e.path == "manifest.toml")?;
    let doc: toml::Table = std::str::from_utf8(&m.data).ok()?.parse().ok()?;
    let cmd = doc.get("adapter")?.get("command")?.as_array()?;
    Some(
        cmd.iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
    )
}

/// Where a package's files go: `<home>/adapters/<name>/<version>`.
pub fn package_dir(home: &Path, name: &str, version: &str) -> PathBuf {
    home.join("adapters").join(name).join(version)
}

/// The Agora folder (`AGORA_HOME`, else `~/.agora`), where installed adapters and the stored registry index live.
pub fn agora_home() -> PathBuf {
    if let Some(h) = std::env::var_os("AGORA_HOME").filter(|h| !h.is_empty()) {
        return PathBuf::from(h);
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map_or_else(
            || PathBuf::from(".agora"),
            |h| PathBuf::from(h).join(".agora"),
        )
}

/// When `program` is a file of a package installed under `<home>/adapters/<name>/<version>/` whose publisher the stored registry
/// index marks revoked, that publisher's id (ADR-0044: such an adapter is not started until the user removes or replaces it).
pub fn revoked_publisher_of(home: &Path, program: &str) -> Option<String> {
    let rel = Path::new(program)
        .strip_prefix(home.join("adapters"))
        .ok()?;
    let mut parts = rel.components();
    let (name, version) = (parts.next()?, parts.next()?);
    parts.next()?;
    let dir = home.join("adapters").join(name).join(version);
    let publisher = std::fs::read_to_string(dir.join("publisher"))
        .ok()?
        .trim()
        .to_string();
    let index = std::fs::read_to_string(home.join("registry-index")).ok()?;
    crate::registry::revoked_publishers(&index)
        .contains(&publisher)
        .then_some(publisher)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    pub fn tar(files: &[(&str, &[u8], u8)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, data, kind) in files {
            let mut h = [0u8; 512];
            h[..name.len()].copy_from_slice(name.as_bytes());
            h[100..107].copy_from_slice(b"0000755");
            h[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
            h[156] = *kind;
            out.extend_from_slice(&h);
            out.extend_from_slice(data);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
        out.extend_from_slice(&[0u8; 1024]);
        out
    }

    #[test]
    fn space_padded_octal_keeps_the_next_entry_aligned() {
        let mut bytes = tar(&[("one", b"x", b'0'), ("two", b"y", b'0')]);
        bytes[100..108].copy_from_slice(b"    755 ");
        bytes[124..136].copy_from_slice(b"          1 ");
        let entries = unpack(&bytes).unwrap();
        assert!(entries[0].executable);
        assert_eq!(entries[0].data, b"x");
        assert_eq!(entries[1].data, b"y");
        assert_eq!(octal(b"1 2"), None);
    }

    #[test]
    fn regular_files_come_out_and_everything_else_is_refused() {
        let ok = unpack(&tar(&[
            ("manifest.toml", b"kind = \"x\"", b'0'),
            ("bin/run", b"#!", b'0'),
        ]))
        .unwrap();
        assert_eq!(ok.len(), 2);
        assert!(ok[1].executable && ok[1].data == b"#!");
        for bad in ["/etc/passwd", "../x", "a/../b", "a//b"] {
            assert!(
                matches!(
                    unpack(&tar(&[(bad, b"x", b'0')])),
                    Err(PackageError::UnsafePath(_))
                ),
                "{bad}"
            );
        }
        assert_eq!(
            unpack(&tar(&[("l", b"", b'2')])),
            Err(PackageError::Malformed)
        );
        assert_eq!(
            unpack(&tar(&[("p", b"", b'x')])),
            Err(PackageError::Malformed)
        );
        assert_eq!(unpack(&[1u8; 100]), Err(PackageError::Malformed));
    }

    /// Follow-ups, t-581: a part Windows gives a second meaning is refused on every system: a reserved device name (also with an
    /// extension, `con.txt` opens the console), a trailing dot or space (dropped when written, so another name), an 8.3 short name
    /// (another file's alias) or a wildcard. Ordinary names, dotfiles and a leading `./` still unpack.
    #[test]
    fn a_name_windows_gives_a_second_meaning_is_refused_on_every_system() {
        for bad in [
            "CON",
            "bin/nul",
            "lib/con.txt",
            "COM1/x",
            "LPT9.js",
            "aux.d/run",
            "run.",
            "lib/x ",
            "PROGRA~1/x",
            "bin/r*n",
            "bin/r?n",
        ] {
            assert!(
                matches!(
                    unpack(&tar(&[(bad, b"x", b'0')])),
                    Err(PackageError::UnsafePath(_))
                ),
                "{bad}"
            );
        }
        for ok in [
            "./package/bin/run.js",
            "node_modules/.bin/x",
            ".env.example",
            "console/x",
            "COM/x",
            "my file.txt",
        ] {
            assert!(unpack(&tar(&[(ok, b"x", b'0')])).is_ok(), "{ok}");
        }
    }

    /// t-581: a name with a drive or a stream (`C:/...`, `C:x`, `run:s`) is absolute or another file on Windows, where `Path::join`
    /// with it replaces the package folder; `agora adapter install` would then write the entry wherever it names. Refused everywhere,
    /// so a package cannot hold one on any system.
    #[test]
    fn a_name_with_a_drive_or_a_stream_is_refused_on_every_system() {
        for bad in [
            "C:/Users/me/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup/x.bat",
            "C:x",
            "D:",
            "bin/run:stream",
        ] {
            assert!(
                matches!(
                    unpack(&tar(&[(bad, b"x", b'0')])),
                    Err(PackageError::UnsafePath(_))
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_program_of_a_package_whose_publisher_is_revoked_is_found() {
        let home = std::env::temp_dir().join(format!("agora-revoked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let dir = home.join("adapters/demo/1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("publisher"), "acme\n").unwrap();
        let program = dir.join("run").to_string_lossy().into_owned();
        let index = |revoked: bool| {
            let payload = format!("{{\"version\":1,\"expires_ms\":1,\"publishers\":[{{\"id\":\"acme\",\"key\":\"00\",\"revoked\":{revoked}}}],\"packages\":[]}}");
            format!(
                "{{\"payload\":{},\"sig\":\"\"}}",
                serde_json::to_string(&payload).unwrap()
            )
        };
        // No stored index, a clean one, a revoking one; and a program that is not part of any package.
        assert_eq!(revoked_publisher_of(&home, &program), None);
        std::fs::write(home.join("registry-index"), index(false)).unwrap();
        assert_eq!(revoked_publisher_of(&home, &program), None);
        std::fs::write(home.join("registry-index"), index(true)).unwrap();
        assert_eq!(revoked_publisher_of(&home, &program), Some("acme".into()));
        assert_eq!(revoked_publisher_of(&home, "/usr/bin/sh"), None);
        assert_eq!(revoked_publisher_of(&home, "demo"), None);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_package_may_not_hold_more_than_sixty_four_files() {
        let names: Vec<String> = (0..65).map(|i| format!("f{i}")).collect();
        let files: Vec<(&str, &[u8], u8)> = names
            .iter()
            .map(|n| (n.as_str(), &b"x"[..], b'0'))
            .collect();
        assert_eq!(unpack(&tar(&files)), Err(PackageError::TooManyFiles));
    }

    #[test]
    fn the_registered_manifest_points_into_the_install_folder() {
        let manifest = b"kind = \"demo\"\n[adapter]\ncommand = [\"./run\", \"--x\", \"node\"]\n";
        let e = unpack(&tar(&[
            ("manifest.toml", manifest, b'0'),
            ("run", b"#!", b'0'),
        ]))
        .unwrap();
        let dir = Path::new("/h/adapters/demo/1");
        let out = registered_manifest("demo", &e, dir).unwrap();
        let doc: toml::Table = out.parse().unwrap();
        let cmd: Vec<&str> = doc["adapter"]["command"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        let run = dir.join("run");
        assert_eq!(cmd, [run.to_str().unwrap(), "--x", "node"]);
        assert_eq!(adapter_command(&e).unwrap()[0], "./run");
        // A different kind, a missing file and a bad name are refused.
        assert_eq!(
            registered_manifest("other", &e, Path::new("/h")),
            Err(PackageError::BadManifest)
        );
        let e2 = unpack(&tar(&[("manifest.toml", manifest, b'0')])).unwrap();
        assert!(matches!(
            registered_manifest("demo", &e2, Path::new("/h")),
            Err(PackageError::MissingFile(_))
        ));
        assert_eq!(
            registered_manifest("../x", &e, Path::new("/h")),
            Err(PackageError::BadName)
        );
        assert!(
            valid_name("wrong-stack_2")
                && !valid_name("Up")
                && !valid_name("")
                && !valid_name("a/b")
                && !valid_name("-a")
        );
    }

    #[test]
    fn f484_unpack_rejects_leading_slash_and_keeps_dotfile() {
        let mut hdr = [0u8; 512];
        let name = b"/etc/passwd";
        hdr[..name.len()].copy_from_slice(name);
        hdr[100..108].copy_from_slice(b"0000644\0");
        hdr[124..136].copy_from_slice(b"00000000000\0");
        hdr[148..156].fill(b' ');
        hdr[156] = b'0';
        let sum: u32 = hdr.iter().map(|&b| u32::from(b)).sum();
        let chk = format!("{sum:06o}\0 ");
        hdr[148..156].copy_from_slice(chk.as_bytes());
        let mut tar = hdr.to_vec();
        tar.extend_from_slice(&[0u8; 1024]);
        assert!(unpack(&tar).is_err());
    }

    #[test]
    fn f516902_unpack_rejects_dot_components() {
        for bad in [".", "./.", "a/./b", "a/."] {
            assert!(
                matches!(
                    unpack(&tar(&[(bad, b"x", b'0')])),
                    Err(PackageError::UnsafePath(_))
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn f516964_unpack_rejects_duplicate_entries() {
        assert_eq!(
            unpack(&tar(&[
                ("manifest.toml", b"kind = \"demo\"", b'0'),
                ("manifest.toml", b"kind = \"evil\"", b'0'),
            ])),
            Err(PackageError::Malformed)
        );
        assert_eq!(
            unpack(&tar(&[
                ("manifest.toml", b"kind = \"demo\"", b'0'),
                ("./manifest.toml", b"kind = \"evil\"", b'0'),
            ])),
            Err(PackageError::Malformed)
        );
        assert_eq!(
            unpack(&tar(&[
                ("bin/run", b"ok", b'0'),
                ("BIN/RUN", b"evil", b'0')
            ])),
            Err(PackageError::Malformed)
        );
    }
}

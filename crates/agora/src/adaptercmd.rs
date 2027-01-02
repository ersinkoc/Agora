//! `agora adapter install|list|remove` (ADR-0044): adapters and manifests from a signed registry. The index and the package are
//! checked by `agora_adapters::registry` and read by `agora_adapters::package`; this is the download, the question and the files.
//! Nothing that is installed runs here.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};

use agora_adapters::package::{self, PackageError};
use agora_adapters::registry::{self, RegistryError};
use agora_i18n::key;

use crate::{home, Opts, Say};

fn url_allowed(url: &str) -> bool {
    if let Some(rest) = url.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        return !authority.is_empty() && !authority.contains('@');
    }
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let port_ok = |tail: &str| {
        tail.is_empty()
            || tail.strip_prefix(':').is_some_and(|p| {
                !p.is_empty()
                    && p.bytes().all(|b| b.is_ascii_digit())
                    && p.parse::<u16>().is_ok_and(|n| n != 0)
            })
    };
    ["127.0.0.1", "localhost", "[::1]"]
        .iter()
        .any(|host| authority.strip_prefix(host).is_some_and(port_ok))
}

fn curl(say: &Say, url: &str) -> Result<Vec<u8>, String> {
    if !url_allowed(url) {
        return Err(say.text(key!("cli-adapter-registry-https"), &[]));
    }
    // t-10322: `url_allowed` is a check of the first address only. The release files' rule holds for the rest: https stays https, over
    // other hosts too (the signature decides). A registry on this machine, over http, may send on to https alone, since `curl` cannot
    // be told that another http address must be on this machine too.
    let out = crate::releasehost::release_curl(url)
        .args([
            "--show-error",
            "--proto-redir",
            "=https",
            "--max-redirs",
            "5",
            "--max-time",
            "300",
        ])
        .arg(url)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| say.text(key!("cli-reason-curl-missing"), &[]))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn read_trim(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    agora_platform::restrict_to_owner(path)
}

fn fail(say: &Say, id: &'static str, reason: String) -> ExitCode {
    say.err(id, &[("reason", reason.into())]);
    ExitCode::from(1)
}

fn registry_error(say: &Say, e: &RegistryError) -> String {
    match e {
        RegistryError::Malformed => say.text(key!("cli-adapter-registry-malformed"), &[]),
        RegistryError::BadSignature => say.text(key!("cli-adapter-registry-bad-signature"), &[]),
        RegistryError::Expired => say.text(key!("cli-adapter-registry-expired"), &[]),
        RegistryError::Rollback { .. } => say.text(key!("cli-adapter-registry-rollback"), &[]),
        RegistryError::UnknownPackage(n) => say.text(
            key!("cli-adapter-unknown-package"),
            &[("name", n.clone().into())],
        ),
        RegistryError::UnknownPublisher(p) => say.text(
            key!("cli-adapter-unknown-publisher"),
            &[("publisher", p.clone().into())],
        ),
        RegistryError::PublisherRevoked(p) => say.text(
            key!("cli-adapter-publisher-revoked"),
            &[("publisher", p.clone().into())],
        ),
        RegistryError::HashMismatch => say.text(key!("cli-adapter-registry-hash-mismatch"), &[]),
    }
}

fn package_error(say: &Say, e: &PackageError) -> String {
    match e {
        PackageError::Malformed => say.text(key!("cli-adapter-package-malformed"), &[]),
        PackageError::UnsafePath(_) => say.text(
            key!("cli-adapter-package-refused"),
            &[("code", "unsafe_path".into())],
        ),
        PackageError::TooManyFiles => say.text(key!("cli-adapter-package-too-many-files"), &[]),
        PackageError::TooLarge => say.text(key!("cli-adapter-package-too-large"), &[]),
        PackageError::NoManifest => say.text(key!("cli-adapter-package-no-manifest"), &[]),
        PackageError::BadManifest => say.text(key!("cli-adapter-package-bad-manifest"), &[]),
        PackageError::BadName => say.text(
            key!("cli-adapter-package-refused"),
            &[("code", "bad_name".into())],
        ),
        PackageError::MissingFile(_) => say.text(
            key!("cli-adapter-package-refused"),
            &[("code", "missing_file".into())],
        ),
    }
}

fn approved(h: &Path, id: &str, key: &str) -> bool {
    read_trim(&h.join("publishers")).is_some_and(|t| {
        t.lines().any(|l| {
            let mut p = l.split_whitespace();
            p.next() == Some(id) && p.next() == Some(key)
        })
    })
}

fn ask() -> bool {
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).is_ok()
        && matches!(
            line.trim().to_ascii_lowercase().as_str(),
            "y" | "yes" | "e" | "evet"
        )
}

pub fn install(say: &Say, o: &Opts) -> ExitCode {
    let Some(name) = o.positional.first().cloned() else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    install_named(say, o, &name, false)
}

/// `agora adapter update [NAME]`: every installed package (or the named one) whose registry entry names a newer version goes
/// through the same checks and the same question as an install; one already at the newest version is left alone.
pub fn update(say: &Say, o: &Opts) -> ExitCode {
    let h = home();
    let names: Vec<String> = match o.positional.first() {
        Some(n) => vec![n.clone()],
        None => std::fs::read_dir(h.join("adapters"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| package::valid_name(n))
            .collect(),
    };
    if names.is_empty() {
        say.out(key!("cli-adapter-none"), &[]);
        return ExitCode::SUCCESS;
    }
    let mut code = ExitCode::SUCCESS;
    for name in names {
        if !h.join("adapters").join(&name).exists() {
            code = fail(
                say,
                key!("cli-adapter-failed"),
                say.text(
                    key!("cli-adapter-not-installed"),
                    &[("name", name.clone().into())],
                ),
            );
            continue;
        }
        let r = install_named(say, o, &name, true);
        if r != ExitCode::SUCCESS {
            code = r;
        }
    }
    code
}

fn install_named(say: &Say, o: &Opts, name: &str, only_newer: bool) -> ExitCode {
    let h = home();
    let name = name.to_string();
    if !package::valid_name(&name) {
        return fail(
            say,
            key!("cli-adapter-failed"),
            "not a valid package name".into(),
        );
    }
    let base = o
        .registry
        .clone()
        .or_else(|| read_trim(&crate::hubcli::hub_dir(o).join("registry-url")))
        .filter(|u| !u.is_empty());
    let Some(base) = base else {
        return fail(say, key!("cli-adapter-no-registry"), String::new());
    };
    let key_file = o
        .root_key
        .clone()
        .unwrap_or_else(|| h.join("registry-root-key"));
    let Some(root) = read_trim(&key_file) else {
        return fail(say, key!("cli-adapter-no-key"), String::new());
    };
    let base = base.trim_end_matches('/').to_string();
    let seen: u64 = match read_seen_registry_version(say, &h.join("registry-version")) {
        Ok(v) => v,
        Err(reason) => return fail(say, key!("cli-adapter-failed"), reason),
    };
    let index_text = match curl(say, &format!("{base}/index.json")) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) => return fail(say, key!("cli-adapter-failed"), e),
    };
    let index = match registry::verify_index(&index_text, &root, now_ms(), seen) {
        Ok(i) => i,
        Err(e) => return fail(say, key!("cli-adapter-failed"), registry_error(say, &e)),
    };
    let Some(entry) = index.packages.iter().find(|p| p.name == name).cloned() else {
        return fail(
            say,
            key!("cli-adapter-failed"),
            registry_error(say, &RegistryError::UnknownPackage(name)),
        );
    };
    if !package::valid_name(&entry.name) || !valid_entry_version(&entry.version) {
        return fail(
            say,
            key!("cli-adapter-failed"),
            say.text(key!("cli-adapter-registry-unsafe-name"), &[]),
        );
    }
    if only_newer && package::package_dir(&h, &name, &entry.version).exists() {
        say.out(
            key!("cli-adapter-current"),
            &[("name", name.into()), ("version", entry.version.into())],
        );
        return ExitCode::SUCCESS;
    }
    let stem = format!("{base}/packages/{}-{}", entry.name, entry.version);
    let bytes = match curl(say, &format!("{stem}.tar")) {
        Ok(b) => b,
        Err(e) => return fail(say, key!("cli-adapter-failed"), e),
    };
    let sig = match curl(say, &format!("{stem}.sig")) {
        Ok(b) => String::from_utf8_lossy(&b).trim().to_string(),
        Err(e) => return fail(say, key!("cli-adapter-failed"), e),
    };
    if let Err(e) = index.verify_package(&name, &bytes, &sig) {
        return fail(say, key!("cli-adapter-failed"), registry_error(say, &e));
    }
    let entries = match package::unpack(&bytes) {
        Ok(e) => e,
        Err(e) => return fail(say, key!("cli-adapter-failed"), package_error(say, &e)),
    };
    let dir = package::package_dir(&h, &name, &entry.version);
    let manifest = match package::registered_manifest(&name, &entries, &dir) {
        Ok(m) => m,
        Err(e) => return fail(say, key!("cli-adapter-failed"), package_error(say, &e)),
    };
    let manifests = o.manifests.clone().unwrap_or_else(|| h.join("manifests"));
    let target = manifests.join(format!("{name}.toml"));
    if target.exists() && !h.join("adapters").join(&name).exists() {
        return fail(say, key!("cli-adapter-exists"), String::new());
    }
    let pub_key = index
        .publishers()
        .get(entry.publisher.as_str())
        .map(|p| p.key.clone())
        .unwrap_or_default();
    let known = approved(&h, &entry.publisher, &pub_key);
    let command = package::adapter_command(&entries)
        .map(|c| c.join(" "))
        .unwrap_or_default();
    say.out(
        key!("cli-adapter-about"),
        &[
            ("name", name.clone().into()),
            ("version", entry.version.clone().into()),
            ("publisher", entry.publisher.clone().into()),
            ("key", pub_key.clone().into()),
            ("hash", entry.sha256.clone().into()),
            ("command", command.into()),
        ],
    );
    if !(known && o.yes) {
        say.out(
            if known {
                key!("cli-adapter-ask-known")
            } else {
                key!("cli-adapter-ask-new")
            },
            &[],
        );
        if !ask() {
            say.out(key!("cli-adapter-declined"), &[]);
            return ExitCode::from(1);
        }
    }
    let write = || -> std::io::Result<()> {
        private_dir(&h)?;
        let parent = dir.parent().unwrap_or(&h).to_path_buf();
        private_dir(&parent)?;
        let tmp: PathBuf = parent.join(format!(".tmp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
        for e in &entries {
            let to = tmp.join(&e.path);
            if let Some(p) = to.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::fs::write(&to, &e.data)?;
            agora_platform::set_executable(&to, e.executable)?;
        }
        std::fs::write(tmp.join("publisher"), format!("{}\n", entry.publisher))?;
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::rename(&tmp, &dir)?;
        for old in std::fs::read_dir(&parent)?.flatten() {
            if old.path() != dir {
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
        std::fs::create_dir_all(&manifests)?;
        std::fs::write(&target, &manifest)?;
        std::fs::write(h.join("registry-version"), format!("{}\n", index.version))?;
        std::fs::write(h.join("registry-index"), &index_text)?;
        if !known {
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(h.join("publishers"))?;
            writeln!(f, "{} {}", entry.publisher, pub_key)?;
        }
        Ok(())
    };
    match write() {
        Ok(()) => {
            say.out(
                key!("cli-adapter-installed"),
                &[("name", name.into()), ("version", entry.version.into())],
            );
            ExitCode::SUCCESS
        }
        Err(e) => fail(say, key!("cli-adapter-failed"), e.to_string()),
    }
}

pub fn list(say: &Say, _o: &Opts) -> ExitCode {
    let h = home();
    let revoked = read_trim(&h.join("registry-index"))
        .map(|t| registry::revoked_publishers(&t))
        .unwrap_or_default();
    let mut any = false;
    for n in std::fs::read_dir(h.join("adapters"))
        .into_iter()
        .flatten()
        .flatten()
    {
        for v in std::fs::read_dir(n.path()).into_iter().flatten().flatten() {
            let publisher = read_trim(&v.path().join("publisher")).unwrap_or_default();
            any = true;
            let id = if revoked.contains(&publisher) {
                key!("cli-adapter-listed-revoked")
            } else {
                key!("cli-adapter-listed")
            };
            say.out(
                id,
                &[
                    ("name", n.file_name().to_string_lossy().into_owned().into()),
                    (
                        "version",
                        v.file_name().to_string_lossy().into_owned().into(),
                    ),
                    ("publisher", publisher.into()),
                ],
            );
        }
    }
    if !any {
        say.out(key!("cli-adapter-none"), &[]);
    }
    ExitCode::SUCCESS
}

pub fn remove(say: &Say, o: &Opts) -> ExitCode {
    let h = home();
    let Some(name) = o
        .positional
        .first()
        .cloned()
        .filter(|n| package::valid_name(n))
    else {
        say.bad_arguments();
        return ExitCode::from(2);
    };
    let dir = h.join("adapters").join(&name);
    if !dir.exists() {
        say.err(key!("cli-adapter-not-installed"), &[("name", name.into())]);
        return ExitCode::from(1);
    }
    let manifests = o.manifests.clone().unwrap_or_else(|| h.join("manifests"));
    let r = std::fs::remove_dir_all(&dir).and_then(|()| {
        match std::fs::remove_file(manifests.join(format!("{name}.toml"))) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    });
    match r {
        Ok(()) => {
            say.out(key!("cli-adapter-removed"), &[("name", name.into())]);
            ExitCode::SUCCESS
        }
        Err(e) => fail(say, key!("cli-adapter-failed"), e.to_string()),
    }
}

fn read_seen_registry_version(say: &Say, path: &Path) -> Result<u64, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => s
            .trim()
            .parse()
            .map_err(|_| say.text(key!("cli-adapter-state-unreadable"), &[])),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e.to_string()),
    }
}

fn valid_entry_version(version: &str) -> bool {
    !version.is_empty()
        && version != "."
        && version != ".."
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn read_seen_registry_version_fails_closed_on_corrupt_or_unreadable() {
        let say = Say(agora_i18n::Catalog::for_locale("en"));
        let dir =
            std::env::temp_dir().join(format!("agora-adaptercmd-f102-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert_eq!(
            read_seen_registry_version(&say, &dir.join("missing")),
            Ok(0)
        );

        let corrupt = dir.join("corrupt");
        std::fs::write(&corrupt, "not-a-number\n").unwrap();
        assert!(read_seen_registry_version(&say, &corrupt).is_err());

        let valid = dir.join("valid");
        std::fs::write(&valid, "42\n").unwrap();
        assert_eq!(read_seen_registry_version(&say, &valid), Ok(42));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn valid_entry_version_rejects_dot_and_dot_dot() {
        assert!(!valid_entry_version(""));
        assert!(!valid_entry_version("."));
        assert!(!valid_entry_version(".."));
        assert!(!valid_entry_version("../1.0"));
        assert!(valid_entry_version("1.0.0"));
        assert!(valid_entry_version("2.1.0-rc1"));
    }

    #[test]
    fn url_allowed_rejects_userinfo_and_non_port_loopback_tricks() {
        assert!(url_allowed("https://registry.example.com/index.json"));
        assert!(url_allowed("http://127.0.0.1:8080/index.json"));
        assert!(url_allowed("http://localhost/index.json"));
        assert!(url_allowed("http://[::1]:8443/index.json"));
        assert!(!url_allowed("http://127.0.0.1:8080@evil.com/index.json"));
        assert!(!url_allowed("http://localhost:secret@evil.com/index.json"));
        assert!(!url_allowed("http://[::1]:8080@evil.com/index.json"));
        assert!(!url_allowed("http://127.0.0.1:0/index.json"));
        assert!(!url_allowed("http://example.com/index.json"));
    }
}

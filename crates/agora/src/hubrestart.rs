//! ADR-0019 Amendment C, C3 step 3 (t-5509): the hub restarts into the release its machine's node just put in place, on its owner's
//! `HubRestart`, and only under `agora supervise hub`, which starts the new program at once and puts the previous one back when it does
//! not come up.
//!
//! The proof that the program on disk is a release (the ADR's build note): its SHA-256 equals this machine's target in a release the hub
//! keeps, newer than the hub, whose manifest verifies again under the hub's pin. The bytes are checked against what the release key
//! signed, never against a node's note.

use std::io::Read;
use std::path::{Path, PathBuf};

use agora_node::release;
use agora_protocol::{Error, ErrorCode};

/// `<home>/run/hub.version`: `version pid` of the hub, written once it listens under a supervisor that restarts into an update. What
/// `agora supervise hub` waits for after a restart into a new release.
pub(crate) const VERSION_FILE: &str = "hub.version";
/// `<home>/run/hub.update`: the release the hub restarts into (`version`, the program's `sha256`, the `previous` program to put back),
/// written before it ends with the update code; read by its supervisor only after that end.
pub(crate) const HANDOFF_FILE: &str = "hub.update";
/// `<home>/run/hub.update.unchecked`: a restart whose new hub had not said it was up when its supervisor was asked to stop, in the
/// lines of [`HANDOFF_FILE`]. The next supervisor finishes its check (as a node's, t-601).
pub(crate) const UNCHECKED_FILE: &str = "hub.update.unchecked";

/// The program the hub runs, as its supervisor resolved it (`AGORA_PROGRAM`), when that supervisor restarts it into an update and puts
/// the previous program back (`AGORA_SUPERVISOR=update-v1`): `agora supervise hub` of this release or later. `None` otherwise (an older
/// supervisor, `agora hub run` by hand), and then the hub offers no restart.
pub(crate) fn supervised_program() -> Option<PathBuf> {
    let program = std::env::var_os(agora_node::updates::PROGRAM_ENV)?;
    agora_node::updates::supervised_by(
        std::env::var(agora_node::updates::SUPERVISOR_ENV)
            .ok()
            .as_deref(),
        Some(&program),
    )
    .then(|| PathBuf::from(program))
}

/// Says that this hub (`version`, `pid`) is up ([`VERSION_FILE`] in `run_dir`).
pub(crate) fn write_started(run_dir: &Path, version: &str, pid: u32) -> std::io::Result<()> {
    agora_platform::write_private(
        &run_dir.join(VERSION_FILE),
        format!("{version} {pid}\n").as_bytes(),
    )
}

/// The version and pid in [`VERSION_FILE`], when there is one.
pub(crate) fn read_started(run_dir: &Path) -> Option<(String, u32)> {
    let text = std::fs::read_to_string(run_dir.join(VERSION_FILE)).ok()?;
    let mut words = text.split_whitespace();
    let version = words.next()?.to_string();
    let pid = words.next()?.parse().ok()?;
    agora_protocol::release::version_shape(&version).then_some((version, pid))
}

/// The restart a hub handed to its supervisor ([`HANDOFF_FILE`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Handoff {
    pub version: String,
    pub sha256: String,
    pub previous: PathBuf,
}

impl Handoff {
    /// Writes it in `run_dir`, one `key=value` per line, private to this user.
    pub(crate) fn write(&self, run_dir: &Path) -> std::io::Result<()> {
        self.write_as(&run_dir.join(HANDOFF_FILE))
    }

    /// Keeps it for the next supervisor ([`UNCHECKED_FILE`]): its new hub had not said it was up when this one was asked to stop.
    pub(crate) fn keep_unchecked(&self, run_dir: &Path) -> std::io::Result<()> {
        self.write_as(&run_dir.join(UNCHECKED_FILE))
    }

    fn write_as(&self, file: &Path) -> std::io::Result<()> {
        let text = format!(
            "version={}\nsha256={}\nprevious={}\n",
            self.version,
            self.sha256,
            self.previous.display()
        );
        agora_platform::write_private(file, text.as_bytes())
    }

    /// The one in `run_dir`, when it is whole (a small regular file, never through a link).
    pub(crate) fn read(run_dir: &Path) -> Option<Self> {
        Self::read_as(&run_dir.join(HANDOFF_FILE))
    }

    /// The restart a stopped supervisor left unchecked, when it is whole; taken (the file is removed either way).
    pub(crate) fn take_unchecked(run_dir: &Path) -> Option<Self> {
        let file = run_dir.join(UNCHECKED_FILE);
        let h = Self::read_as(&file);
        let _ = std::fs::remove_file(file);
        h
    }

    /// Forgets it (the supervisor took it, or it was not used).
    pub(crate) fn clear(run_dir: &Path) {
        let _ = std::fs::remove_file(run_dir.join(HANDOFF_FILE));
    }

    fn read_as(file: &Path) -> Option<Self> {
        let bytes = agora_platform::read_small_regular_file_no_follow(file, 4096).ok()?;
        Self::parse(std::str::from_utf8(&bytes).ok()?)
    }

    fn parse(text: &str) -> Option<Self> {
        let get = |k: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(k).and_then(|r| r.strip_prefix('=')))
                .map(str::to_string)
        };
        let h = Self {
            version: get("version")?,
            sha256: get("sha256")?,
            previous: PathBuf::from(get("previous")?),
        };
        let hex = h.sha256.len() == 64 && h.sha256.bytes().all(|b| b.is_ascii_hexdigit());
        (agora_protocol::release::version_shape(&h.version) && hex).then_some(h)
    }
}

/// The SHA-256 of the program at `path` (lowercase hex), as [`check`] reads it.
pub(crate) fn program_sha256(path: &Path) -> Option<String> {
    sha256_of(path)
}

/// The SHA-256 of `path` (lowercase hex), read once, `None` past [`release::MAX_PROGRAM_BYTES`] or when it cannot be read.
fn sha256_of(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = file.take(release::MAX_PROGRAM_BYTES + 1);
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > release::MAX_PROGRAM_BYTES {
            return None;
        }
        ctx.update(&buf[..n]);
    }
    Some(
        ctx.finish()
            .as_ref()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
    )
}

/// The release the program at `program` is, when it is one the hub may restart into: a release kept in `releases` (`<hub>/releases`),
/// newer than `running` (the hub's own version), whose manifest verifies again under the pin `key_file` (`<hub>/release-key`, else the
/// key this program carries) and names `target` (this machine's) with exactly this program's size and SHA-256. Its previous program
/// (`<program>.previous`, as a node's update keeps it) must be there too, so its supervisor has one to put back. Otherwise
/// `update.hub_not_newer` with the hub's own `version` (a pin that cannot be read keeps its own code).
pub(crate) fn check(
    program: &Path,
    releases: &Path,
    key_file: &Path,
    running: &str,
    target: Option<&str>,
) -> Result<Handoff, Error> {
    let refused = || Error::new(ErrorCode::UpdateHubNotNewer).with("version", running);
    let target = target.ok_or_else(refused)?;
    let previous = agora_node::updates::beside(program, ".previous");
    if !std::fs::symlink_metadata(&previous).is_ok_and(|m| m.is_file()) {
        return Err(refused());
    }
    let key = release::pinned_key(key_file)?;
    let newer: Vec<String> = agora_hub::releases::kept(releases)
        .into_iter()
        .filter(|v| agora_protocol::release::newer(v, running))
        .collect();
    if newer.is_empty() {
        return Err(refused());
    }
    let size = std::fs::metadata(program).map_err(|_| refused())?.len();
    let sha256 = sha256_of(program).ok_or_else(refused)?;
    for version in newer.iter().rev() {
        let Some(kept) = agora_hub::releases::entry(
            releases,
            version,
            agora_platform::open_read_beneath_no_follow,
        ) else {
            continue;
        };
        let Ok(manifest) = release::verify_manifest(&kept.manifest, &kept.manifest_sig, &key)
        else {
            continue;
        };
        let Ok(t) = release::entry(&manifest, version, release::channel_of(version), target) else {
            continue;
        };
        if t.size == size && t.sha256 == sha256 {
            return Ok(Handoff {
                version: version.clone(),
                sha256,
                previous,
            });
        }
    }
    Err(refused())
}

/// [`check`], then the hand-off written for the supervisor (in `run_dir`): the version the hub restarts into. What `agora hub run`
/// gives the hub as its [`agora_hub::releases::Restarter`].
pub(crate) fn ready(
    program: &Path,
    hub_dir: &Path,
    run_dir: &Path,
    running: &str,
) -> Result<String, Error> {
    let h = check(
        program,
        &agora_hub::releases::dir_in(hub_dir),
        &hub_dir.join("release-key"),
        running,
        agora_protocol::release::this_target().map(|(t, _)| t),
    )?;
    h.write(run_dir)
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "hub-restart"))?;
    Ok(h.version)
}

/// ADR-0019 Amendment D, D2 (t-6297): what `agora hub run` gives the hub as its plain restarter (`HubRestartPlain`): refused within
/// [`agora_node::updates::RESTART_AFTER_START_MS`] of this hub's start (`node.restart_too_soon`, with the seconds left, rounded up), as a
/// node refuses its own; otherwise the restart marker for this hub's `pid` in `run_dir` (D3: its supervisor starts the same program at
/// once), and the version it runs, which is what it comes back on.
pub(crate) fn plain(
    run_dir: &Path,
    running: &str,
    pid: u32,
    up: std::time::Duration,
) -> Result<String, Error> {
    let after = std::time::Duration::from_millis(agora_node::updates::RESTART_AFTER_START_MS);
    if let Some(left) = after.checked_sub(up).filter(|left| !left.is_zero()) {
        let secs = left.as_millis().div_ceil(1000).max(1);
        return Err(Error::new(ErrorCode::NodeRestartTooSoon)
            .with("retry_after_s", i64::try_from(secs).unwrap_or(i64::MAX)));
    }
    agora_node::updates::mark_hub_restart(run_dir, pid)
        .map_err(|_| Error::new(ErrorCode::Internal).with("incident_id", "hub-restart"))?;
    Ok(running.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::process::Command;

    use agora_protocol::ParamValue;

    const TARGET: &str = "x86_64-unknown-linux-gnu";

    /// D2: refused for the first two minutes with the seconds left; then the marker names this hub and the answer is its own version.
    #[test]
    fn a_plain_restart_waits_two_minutes_then_marks_this_hub() {
        use std::time::Duration;
        let run = std::env::temp_dir().join(format!("agora-hr-plain-{}", std::process::id()));
        std::fs::create_dir_all(&run).unwrap();
        let retry = |up: Duration| {
            let e = plain(&run, "0.3.69", 77, up).unwrap_err();
            assert_eq!(e.code, ErrorCode::NodeRestartTooSoon);
            e.params.get("retry_after_s").cloned()
        };
        assert_eq!(retry(Duration::ZERO), Some(ParamValue::Int(120)));
        assert_eq!(
            retry(Duration::from_millis(60_500)),
            Some(ParamValue::Int(60))
        );
        assert_eq!(
            retry(Duration::from_millis(119_001)),
            Some(ParamValue::Int(1))
        );
        assert!(!run.join(agora_node::updates::HUB_RESTART_FILE).exists());
        assert_eq!(
            plain(&run, "0.3.69", 77, Duration::from_secs(120)).unwrap(),
            "0.3.69"
        );
        assert!(agora_node::updates::take_hub_restart(&run, 77));
        let _ = std::fs::remove_dir_all(&run);
    }

    fn keygen(dir: &Path, name: &str) -> PathBuf {
        let key = dir.join(name);
        assert!(Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "t", "-f"])
            .arg(&key)
            .status()
            .unwrap()
            .success());
        key
    }

    /// The pin file (`allowed_signers` form) for `key`.
    fn pin(dir: &Path, key: &Path) -> PathBuf {
        let public = std::fs::read_to_string(format!("{}.pub", key.display())).unwrap();
        let parts: Vec<&str> = public.split_whitespace().collect();
        let path = dir.join("release-key");
        std::fs::write(&path, format!("agora-release {} {}\n", parts[0], parts[1])).unwrap();
        path
    }

    fn sign(dir: &Path, bytes: &[u8], key: &Path) -> String {
        let file = dir.join("manifest-to-sign");
        std::fs::write(&file, bytes).unwrap();
        assert!(Command::new("ssh-keygen")
            .args(["-Y", "sign", "-n", release::MANIFEST_NAMESPACE, "-f"])
            .arg(key)
            .arg(&file)
            .output()
            .unwrap()
            .status
            .success());
        let sig = std::fs::read_to_string(dir.join("manifest-to-sign.sig")).unwrap();
        std::fs::remove_file(dir.join("manifest-to-sign.sig")).unwrap();
        sig
    }

    fn sha_hex(b: &[u8]) -> String {
        ring::digest::digest(&ring::digest::SHA256, b)
            .as_ref()
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect()
    }

    fn manifest(version: &str, program: &[u8]) -> Vec<u8> {
        format!(
            "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"{}\",\"published_ms\":1,\"targets\":[{{\"target\":\"{TARGET}\",\"file\":\"agora-{TARGET}\",\"size\":{},\"sha256\":\"{}\"}}]}}\n",
            release::channel_of(version),
            program.len(),
            sha_hex(program)
        )
        .into_bytes()
    }

    /// Keeps `version` in `releases` as `agora hub releases add` leaves it: its manifest and signature in a folder of its own.
    fn keep(releases: &Path, version: &str, manifest: &[u8], sig: &str) {
        let at = releases.join(version);
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join(release::MANIFEST_FILE), manifest).unwrap();
        std::fs::write(at.join(format!("{}.sig", release::MANIFEST_FILE)), sig).unwrap();
    }

    fn refused(r: Result<Handoff, Error>) -> bool {
        matches!(r, Err(e) if e.code == ErrorCode::UpdateHubNotNewer
            && e.params.get("version") == Some(&agora_protocol::ParamValue::Str("0.3.66".into())))
    }

    /// The program on disk is restarted into only when it is a kept release newer than the hub, under the pin, for this target, with
    /// its previous program beside it; anything else is `update.hub_not_newer` naming the hub's own version.
    #[test]
    fn the_hub_restarts_only_into_a_kept_verified_newer_release() {
        if Command::new("ssh-keygen").arg("-?").output().is_err() {
            return;
        }
        let dir =
            std::env::temp_dir().join(format!("agora-test-hubrestart-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = keygen(&dir, "release");
        let other = keygen(&dir, "other");
        let key_file = pin(&dir, &key);
        let releases = dir.join("releases");
        let program = dir.join("agora");
        let new = b"the new program".to_vec();
        std::fs::write(&program, &new).unwrap();
        let previous = dir.join("agora.previous");
        let check = |running: &str| check(&program, &releases, &key_file, running, Some(TARGET));

        // Nothing kept.
        std::fs::write(&previous, b"old").unwrap();
        assert!(refused(check("0.3.66")));
        // Kept, but signed by another key.
        let m = manifest("0.3.67", &new);
        keep(&releases, "0.3.67", &m, &sign(&dir, &m, &other));
        assert!(refused(check("0.3.66")));
        // Under the pin: ready, with the program's SHA-256 and the previous program to put back.
        keep(&releases, "0.3.67", &m, &sign(&dir, &m, &key));
        assert_eq!(
            check("0.3.66").unwrap(),
            Handoff {
                version: "0.3.67".into(),
                sha256: sha_hex(&new),
                previous: previous.clone(),
            }
        );
        // Not newer than the hub (the same version, or the hub ahead).
        assert!(matches!(check("0.3.67"), Err(e) if e.code == ErrorCode::UpdateHubNotNewer));
        assert!(matches!(check("0.3.68"), Err(e) if e.code == ErrorCode::UpdateHubNotNewer));
        // Another machine's target only.
        assert!(refused(super::check(
            &program,
            &releases,
            &key_file,
            "0.3.66",
            Some("aarch64-apple-darwin")
        )));
        assert!(refused(super::check(
            &program, &releases, &key_file, "0.3.66", None
        )));
        // The program on disk is not that release's (one byte changed).
        std::fs::write(&program, b"the new programX").unwrap();
        assert!(refused(check("0.3.66")));
        std::fs::write(&program, &new).unwrap();
        // No previous program to put back, or a folder in its place.
        std::fs::remove_file(&previous).unwrap();
        assert!(refused(check("0.3.66")));
        std::fs::create_dir(&previous).unwrap();
        assert!(refused(check("0.3.66")));
        std::fs::remove_dir(&previous).unwrap();
        std::fs::write(&previous, b"old").unwrap();
        // A manifest naming another version than its folder's.
        std::fs::remove_dir_all(&releases).unwrap();
        let m68 = manifest("0.3.68", &new);
        keep(&releases, "0.3.67", &m68, &sign(&dir, &m68, &key));
        assert!(refused(check("0.3.66")));
        // A pin that cannot be read keeps its own code.
        std::fs::remove_file(&key_file).unwrap();
        std::fs::create_dir(&key_file).unwrap();
        assert!(matches!(check("0.3.66"), Err(e) if e.code == ErrorCode::UpdateSignature));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `ready` writes the hand-off its supervisor reads, private to this user, and answers the version.
    #[test]
    fn ready_writes_the_hand_off_for_the_supervisor() {
        if Command::new("ssh-keygen").arg("-?").output().is_err() {
            return;
        }
        let Some((target, _)) = agora_protocol::release::this_target() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("agora-test-hubready-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (hub, run) = (dir.join("hub"), dir.join("run"));
        std::fs::create_dir_all(&hub).unwrap();
        std::fs::create_dir_all(&run).unwrap();
        let key = keygen(&dir, "release");
        let key_file = pin(&dir, &key);
        std::fs::rename(&key_file, hub.join("release-key")).unwrap();
        let program = dir.join("agora");
        let new = b"new".to_vec();
        std::fs::write(&program, &new).unwrap();
        std::fs::write(dir.join("agora.previous"), b"old").unwrap();
        let m = format!(
            "{{\"format\":1,\"version\":\"0.3.67\",\"channel\":\"stable\",\"published_ms\":1,\"targets\":[{{\"target\":\"{target}\",\"file\":\"agora-{target}\",\"size\":3,\"sha256\":\"{}\"}}]}}\n",
            sha_hex(&new)
        )
        .into_bytes();
        keep(
            &agora_hub::releases::dir_in(&hub),
            "0.3.67",
            &m,
            &sign(&dir, &m, &key),
        );
        assert!(!run.join(HANDOFF_FILE).exists());
        assert_eq!(ready(&program, &hub, &run, "0.3.66").unwrap(), "0.3.67");
        let text = std::fs::read_to_string(run.join(HANDOFF_FILE)).unwrap();
        assert_eq!(
            text,
            format!(
                "version=0.3.67\nsha256={}\nprevious={}\n",
                sha_hex(&new),
                dir.join("agora.previous").display()
            )
        );
        // Refused: nothing is written.
        std::fs::remove_file(run.join(HANDOFF_FILE)).unwrap();
        assert!(ready(&program, &hub, &run, "0.3.67").is_err());
        assert!(!run.join(HANDOFF_FILE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A hand-off is read back whole or not at all: a version that is not a release's, a SHA-256 that is not 64 hex digits, or a
    /// missing line is no hand-off.
    #[test]
    fn a_hand_off_is_read_back_only_whole() {
        let dir =
            std::env::temp_dir().join(format!("agora-test-hubhandoff-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let h = Handoff {
            version: "0.3.70".into(),
            sha256: "a".repeat(64),
            previous: dir.join("agora.previous"),
        };
        h.write(&dir).unwrap();
        assert_eq!(Handoff::read(&dir), Some(h.clone()));
        Handoff::clear(&dir);
        assert_eq!(Handoff::read(&dir), None);
        for text in [
            "version=main\nsha256=aaaa\nprevious=/x\n".to_string(),
            format!("version=0.3.70\nsha256={}\nprevious=/x\n", "a".repeat(63)),
            format!("version=0.3.70\nsha256={}\n", "a".repeat(64)),
        ] {
            std::fs::write(dir.join(HANDOFF_FILE), text).unwrap();
            assert_eq!(Handoff::read(&dir), None);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The hub's version file has the lines `agora supervise hub` reads: `version pid`.
    #[test]
    fn the_started_hub_says_its_version_and_pid() {
        let dir =
            std::env::temp_dir().join(format!("agora-test-hubstarted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_started(&dir, "0.3.67", 4242).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join(VERSION_FILE)).unwrap(),
            "0.3.67 4242\n"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Only a supervisor that says `update-v1` and names its program makes the hub one that restarts.
    #[test]
    fn only_a_supervisor_that_restarts_into_an_update_makes_the_hub_offer_it() {
        use agora_node::updates::supervised_by;
        let p = std::ffi::OsStr::new("/opt/agora");
        assert!(supervised_by(Some("update-v1"), Some(p)));
        assert!(!supervised_by(None, Some(p)));
        assert!(!supervised_by(Some("update-v1"), None));
        assert!(!supervised_by(
            Some("update-v1"),
            Some(std::ffi::OsStr::new(""))
        ));
    }
}

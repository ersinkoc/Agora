//! ADR-0019 Amendment C, C1 (t-5509): the hub's own check of the release host. Every 6 h (up to 30 min later at random), and when its
//! owner looks at the releases and the last check is older than 10 minutes ("Check now", `agora_hub::releases::Check`), the hub follows
//! `releases/latest`, reads that release's `agora-manifest.json` and its signature only (each size-capped, never a program), and checks
//! them under its pin as a node would (`<hub dir>/release-key`, else the key this program carries; namespace `agora-release-manifest`).
//! A verified stable manifest newer than the hub's own version and every kept release is a **known release**, kept in
//! `<hub dir>/releases/known/<version>/` (the newest per channel), which the owner's window shows as available (C2).
//!
//! `<hub dir>/hub-policy.toml` says whether it runs, read at each check: `hub.releases.check = on | off` (default `on`). A file the hub
//! cannot read whole, or a line it does not understand, turns the check off (a hub that must not reach the internet may have meant
//! `off`), and `agora doctor` says so. The check never runs right after a start (10 minutes at the least, and the random part): a hub
//! restarted in a loop, or started for a short test, would ask the host each time.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agora_hub::releases::{self, known_dir, prune_known, ADDED_FILE};
use agora_node::doctor::{Check, Status};
use agora_node::release;
use agora_protocol::release::{channel_of, newer, version_shape};

use crate::update::{create_staging_dir, curl, fetch_small, version_from_redirect};

/// The hub's own settings file, in its data folder.
pub(crate) const POLICY_FILE: &str = "hub-policy.toml";
/// The longest hub-policy file read.
const MAX_POLICY_BYTES: u64 = 64 * 1024;
/// How often the hub checks.
const EVERY_MS: u64 = 6 * 60 * 60 * 1000;
/// The most a check is put off at random, so hubs started together do not ask together.
const JITTER_MS: u64 = 30 * 60 * 1000;
/// The least time from a start to the first check: a hub restarted in a loop, or started for a short test, never asks the host.
const FIRST_FLOOR_MS: u64 = 10 * 60 * 1000;
/// When the last check ended (milliseconds), in the known releases' folder, so a restart does not check again at once.
const CHECKED_FILE: &str = "checked-ms";
/// How long the lookup of the newest release's address may take.
const LATEST_SECONDS: &str = "60";

/// What `hub-policy.toml` says about the check.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Policy {
    /// The hub checks the release host.
    pub check: bool,
    /// How many lines it did not understand (1 for a file it could not read).
    pub problems: usize,
}

/// The hub's policy in `text`: any line it does not understand turns the check off.
pub(crate) fn policy_of(text: &str) -> Policy {
    let (mut off, mut problems) = (false, 0);
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let Some((k, v)) = line.split_once('=') else {
            problems += 1;
            continue;
        };
        let v = v.trim();
        let v = v
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(v);
        match (k.trim(), v) {
            ("hub.releases.check", "on") => {}
            ("hub.releases.check", "off") => off = true,
            // `auto` comes with the hub's own downloads (C3).
            ("hub.releases.fetch", "manual") => {}
            _ => problems += 1,
        }
    }
    Policy {
        check: !off && problems == 0,
        problems,
    }
}

/// ADR-0019 Amendment C (t-5509 slice 2b): `ReleaseKeep` asks the release host too, so the policy that turns the check off refuses it
/// as well (read now, as each check reads it): `off` means no request at all. `agora hub releases add` still keeps one by hand.
pub(crate) fn keep_allowed(hub_dir: &Path) -> Result<(), agora_protocol::Error> {
    if read_policy(&hub_dir.join(POLICY_FILE)).check {
        return Ok(());
    }
    Err(
        agora_protocol::Error::new(agora_protocol::ErrorCode::NodePolicyDenied)
            .with("node_id", "")
            .with("rule", "release_check_off"),
    )
}

/// The policy in `path`: the defaults when there is no file; the check off when it is there but is not a regular file of its own (a
/// link is not followed), is longer than [`MAX_POLICY_BYTES`] or is not text.
pub(crate) fn read_policy(path: &Path) -> Policy {
    use std::io::Read;
    let unreadable = Policy {
        check: false,
        problems: 1,
    };
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Policy {
                check: true,
                problems: 0,
            }
        }
        Ok(m) if m.is_file() => {}
        _ => return unreadable,
    }
    let mut text = String::new();
    match std::fs::File::open(path)
        .and_then(|f| f.take(MAX_POLICY_BYTES + 1).read_to_string(&mut text))
    {
        Ok(n) if n as u64 <= MAX_POLICY_BYTES => policy_of(&text),
        _ => unreadable,
    }
}

/// `agora doctor` on the hub's machine: `hub-policy-problems` (detail: how many lines) when the hub does not check for releases because
/// it could not understand its policy file. Nothing when there is no hub folder, or the file is fine.
pub(crate) fn doctor_checks(hub_dir: &Path) -> Vec<Check> {
    if !hub_dir.is_dir() {
        return Vec::new();
    }
    let p = read_policy(&hub_dir.join(POLICY_FILE));
    if p.problems == 0 {
        return Vec::new();
    }
    vec![Check {
        id: "hub-policy-problems",
        status: Status::Warn,
        detail: p.problems.to_string(),
        args: Vec::new(),
    }]
}

/// How a check ended (for its tests and the hub's log line).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The release host could not be reached, or did not answer with a release.
    Unreachable,
    /// The latest release is not newer than the hub or a kept release.
    NotNewer(String),
    /// It is known already.
    AlreadyKnown(String),
    /// Refused, with the code (`update.signature`, `update.manifest`, `update.channel`).
    Refused(String),
    /// It could not be written to the hub's folder.
    Unwritable,
    /// It is known now.
    Known(String),
}

/// Where a check reads from: the release host, or a test's.
pub(crate) trait Feed {
    /// The version `releases/latest` names now; `None` when it cannot be reached.
    fn latest(&self) -> Option<String>;
    /// At most `max` bytes of release `version`'s file `file`.
    fn get(&self, version: &str, file: &str, max: usize) -> Option<Vec<u8>>;
}

/// The release host at `base` (`…/releases/download`), through `curl`.
pub(crate) struct Host {
    pub base: String,
}

impl Feed for Host {
    fn latest(&self) -> Option<String> {
        let latest = format!(
            "{}/latest",
            self.base
                .trim_end_matches('/')
                .trim_end_matches("/download")
        );
        // The second `--max-time` is the one curl uses.
        curl(&[
            "--max-time",
            LATEST_SECONDS,
            "-o",
            agora_platform::NULL_DEVICE,
            "-w",
            "%{url_effective}",
            &latest,
        ])
        .ok()
        .as_deref()
        .and_then(version_from_redirect)
    }

    fn get(&self, version: &str, file: &str, max: usize) -> Option<Vec<u8>> {
        fetch_small(
            &format!("{}/v{version}/{file}", self.base.trim_end_matches('/')),
            max,
        )
        .ok()
    }
}

/// One check of `feed` for the hub whose folder is `hub_dir`, which runs `hub_version`, its manifest checked under `key_file`'s pin; a
/// release it keeps is marked added at `now_ms`.
pub(crate) fn round(
    hub_dir: &Path,
    feed: &dyn Feed,
    hub_version: &str,
    key_file: &Path,
    now_ms: u64,
) -> Outcome {
    let dir = releases::dir_in(hub_dir);
    let known = known_dir(&dir);
    let Some(version) = feed.latest() else {
        return Outcome::Unreachable;
    };
    // What the host names is checked before it reaches an address or a path; `releases/latest` never names a preview.
    if !version_shape(&version) || channel_of(&version) != "stable" {
        return Outcome::Refused("update.channel".into());
    }
    let not_newer = !newer(&version, hub_version)
        || releases::kept(&dir)
            .iter()
            .any(|k| channel_of(k) == "stable" && !newer(&version, k));
    if not_newer {
        return Outcome::NotNewer(version);
    }
    if releases::entry(
        &known,
        &version,
        agora_platform::open_read_beneath_no_follow,
    )
    .is_some()
    {
        return Outcome::AlreadyKnown(version);
    }
    let Some(bytes) = feed.get(
        &version,
        release::MANIFEST_FILE,
        release::MAX_MANIFEST_BYTES,
    ) else {
        return Outcome::Unreachable;
    };
    let sig_file = format!("{}.sig", release::MANIFEST_FILE);
    let Some(sig) = feed.get(
        &version,
        &sig_file,
        agora_protocol::sshsig::MAX_SIGNATURE_TEXT,
    ) else {
        return Outcome::Unreachable;
    };
    let Ok(sig_text) = String::from_utf8(sig.clone()) else {
        return Outcome::Refused("update.signature".into());
    };
    let key = match release::pinned_key(key_file) {
        Ok(k) => k,
        Err(e) => return Outcome::Refused(e.code.as_str().to_string()),
    };
    let manifest = match release::verify_manifest(&bytes, &sig_text, &key) {
        Ok(m) => m,
        Err(e) => return Outcome::Refused(e.code.as_str().to_string()),
    };
    // The version it was asked for: a signed manifest of another release served under this one's name is refused.
    if manifest.version != version || manifest.channel != channel_of(&version) {
        return Outcome::Refused("update.manifest".into());
    }
    if keep_known(&dir, &known, &version, &bytes, &sig, now_ms).is_err() {
        return Outcome::Unwritable;
    }
    prune_known(&known);
    Outcome::Known(version)
}

/// Writes the manifest and its signature into a private staging folder in `known` and renames it to `known/<version>`.
fn keep_known(
    dir: &Path,
    known: &Path,
    version: &str,
    manifest: &[u8],
    sig: &[u8],
    now_ms: u64,
) -> std::io::Result<()> {
    agora_platform::ensure_private_dir(dir)?;
    agora_platform::ensure_private_dir(known)?;
    sweep_staging(known);
    let staging = create_staging_dir(known)?;
    let written = (|| {
        agora_platform::write_private(&staging.join(release::MANIFEST_FILE), manifest)?;
        agora_platform::write_private(
            &staging.join(format!("{}.sig", release::MANIFEST_FILE)),
            sig,
        )?;
        agora_platform::write_private(&staging.join(ADDED_FILE), now_ms.to_string().as_bytes())?;
        let at = known.join(version);
        // One that is there but does not read back whole (checked above) is replaced.
        if std::fs::symlink_metadata(&at).is_ok() {
            std::fs::remove_dir_all(&at)?;
        }
        std::fs::rename(&staging, &at)
    })();
    if written.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    written
}

/// Staging folders an earlier check left in `known` when it ended halfway (only this module writes there).
fn sweep_staging(known: &Path) {
    for e in std::fs::read_dir(known).into_iter().flatten().flatten() {
        let name = e.file_name();
        if name.to_string_lossy().starts_with("agora-update-")
            && e.file_type().is_ok_and(|t| t.is_dir())
        {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn jitter_ms() -> u64 {
    let mut b = [0u8; 8];
    // Without random bytes the check is not put off (it still runs at most every 6 h).
    let _ = getrandom::getrandom(&mut b);
    u64::from_le_bytes(b) % JITTER_MS
}

/// When the first check after a start is due: [`EVERY_MS`] after the last one, and never sooner than [`FIRST_FLOOR_MS`] and a random
/// part of [`JITTER_MS`] from now.
fn first_due(last_ms: u64, now_ms: u64, jitter_ms: u64) -> u64 {
    let soonest = now_ms + FIRST_FLOOR_MS + jitter_ms;
    if last_ms == 0 {
        return soonest;
    }
    (last_ms + EVERY_MS + jitter_ms).max(soonest)
}

/// The hub's check, for as long as it runs: `hub_dir` is its folder, `base` the release host (`…/releases/download`).
pub(crate) async fn watch(hub: Arc<agora_hub::hub::Hub>, hub_dir: PathBuf, base: String) {
    let check = hub.release_check();
    check.enable();
    let checked_file = known_dir(&releases::dir_in(&hub_dir)).join(CHECKED_FILE);
    let last = std::fs::read_to_string(&checked_file)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let start = now_ms();
    // The owner's "Check now" counts from the last check, or from this start when there was none.
    let mut last_done = if last == 0 { start } else { last.min(start) };
    check.checked(last_done);
    let mut due = first_due(last, start, jitter_ms());
    loop {
        let wait = Duration::from_millis(due.saturating_sub(now_ms()));
        let woken = tokio::time::timeout(wait, check.woken().notified())
            .await
            .is_ok();
        let now = now_ms();
        // A wake stored while a check ran (the owner looked meanwhile) is not a second check.
        if woken && now.saturating_sub(last_done) < releases::REFRESH_AFTER_MS {
            continue;
        }
        if !woken && now < due {
            continue;
        }
        // Read at each check: `off` means no request at all, the owner's included.
        if read_policy(&hub_dir.join(POLICY_FILE)).check {
            let (dir, base) = (hub_dir.clone(), base.clone());
            let outcome = tokio::task::spawn_blocking(move || {
                round(
                    &dir,
                    &Host { base },
                    env!("CARGO_PKG_VERSION"),
                    &dir.join("release-key"),
                    now_ms(),
                )
            })
            .await;
            if let Ok(o) = outcome {
                // No person's words here: the outcome's name for the hub's log.
                eprintln!("agora hub: release check: {o:?}");
            }
            last_done = now_ms();
            if agora_platform::ensure_private_dir(&releases::dir_in(&hub_dir)).is_ok()
                && agora_platform::ensure_private_dir(&known_dir(&releases::dir_in(&hub_dir)))
                    .is_ok()
            {
                let _ =
                    agora_platform::write_private(&checked_file, last_done.to_string().as_bytes());
            }
        } else {
            last_done = now_ms();
        }
        check.checked(last_done);
        due = last_done + EVERY_MS + jitter_ms();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::process::Command;

    #[test]
    fn the_policy_turns_the_check_off_for_off_and_for_any_line_it_does_not_understand() {
        assert_eq!(
            policy_of(""),
            Policy {
                check: true,
                problems: 0
            }
        );
        assert!(policy_of("# a comment\nhub.releases.check = on\n").check);
        assert!(policy_of("hub.releases.check = \"on\"\nhub.releases.fetch = manual\n").check);
        assert_eq!(
            policy_of("hub.releases.check = off\n"),
            Policy {
                check: false,
                problems: 0
            }
        );
        for bad in [
            "hub.releases.check = of\n",
            "hub.release.check = on\n",
            "hub.releases.check off\n",
            "hub.releases.fetch = auto\n",
        ] {
            assert_eq!(
                policy_of(bad),
                Policy {
                    check: false,
                    problems: 1
                },
                "{bad}"
            );
        }
    }

    #[test]
    fn a_policy_file_that_is_not_a_readable_file_turns_the_check_off() {
        let dir =
            std::env::temp_dir().join(format!("agora-test-hub-policy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(POLICY_FILE);
        assert!(read_policy(&file).check);
        assert!(doctor_checks(&dir).is_empty());
        std::fs::create_dir(&file).unwrap();
        assert!(!read_policy(&file).check);
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, "x".repeat(MAX_POLICY_BYTES as usize + 1)).unwrap();
        assert!(!read_policy(&file).check);
        std::fs::write(&file, "hub.releases.check = maybe\n").unwrap();
        let c = doctor_checks(&dir);
        assert_eq!(
            (c.len(), c[0].id, c[0].detail.as_str()),
            (1, "hub-policy-problems", "1")
        );
        assert!(doctor_checks(&dir.join("absent")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeping_a_release_is_refused_while_the_check_is_off() {
        let dir = std::env::temp_dir().join(format!("agora-keep-allowed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(keep_allowed(&dir).is_ok(), "no file: the defaults, on");
        let file = dir.join(POLICY_FILE);
        for (text, allowed) in [
            ("hub.releases.check = on\n", true),
            ("hub.releases.check = off\n", false),
            ("hub.releases.check = maybe\n", false),
        ] {
            std::fs::write(&file, text).unwrap();
            match keep_allowed(&dir) {
                Ok(()) => assert!(allowed, "{text}"),
                Err(e) => {
                    assert!(!allowed, "{text}");
                    assert_eq!(
                        e.code,
                        agora_protocol::ErrorCode::NodePolicyDenied,
                        "{text}"
                    );
                    let rule = format!("{:?}", e.params.get("rule"));
                    assert!(rule.contains("release_check_off"), "{rule}");
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_first_check_after_a_start_waits() {
        // Never checked, even with no random part: 10 minutes from the start at the least.
        assert_eq!(first_due(0, 1_000, 0), 1_000 + FIRST_FLOOR_MS);
        assert_eq!(first_due(0, 1_000, 7), 1_000 + FIRST_FLOOR_MS + 7);
        // Checked an hour ago: the next is 6 h after it.
        let now = 10 * EVERY_MS;
        assert_eq!(
            first_due(now - 3_600_000, now, 5),
            now - 3_600_000 + EVERY_MS + 5
        );
        // Checked long ago, or a moment ago and restarted: the floor and the random part from now.
        assert_eq!(first_due(1, now, 5), now + FIRST_FLOOR_MS + 5);
        assert!(first_due(now - 1, now, 0) >= now + FIRST_FLOOR_MS);
    }

    /// A feed of fixed files.
    struct Fake {
        latest: Option<String>,
        files: HashMap<String, Vec<u8>>,
    }

    impl Feed for Fake {
        fn latest(&self) -> Option<String> {
            self.latest.clone()
        }
        fn get(&self, version: &str, file: &str, max: usize) -> Option<Vec<u8>> {
            self.files
                .get(&format!("{version}/{file}"))
                .filter(|b| b.len() <= max)
                .cloned()
        }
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

    fn sign(dir: &Path, bytes: &[u8], key: &Path) -> Vec<u8> {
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
        let sig = std::fs::read(dir.join("manifest-to-sign.sig")).unwrap();
        // ssh-keygen does not write over a signature file that is there.
        std::fs::remove_file(dir.join("manifest-to-sign.sig")).unwrap();
        sig
    }

    fn manifest(version: &str) -> Vec<u8> {
        format!(
            "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"{}\",\"published_ms\":1,\"targets\":[{{\"target\":\"x86_64-unknown-linux-gnu\",\"file\":\"agora-x86_64-unknown-linux-gnu\",\"size\":3,\"sha256\":\"{}\"}}]}}\n",
            channel_of(version),
            "a".repeat(64)
        )
        .into_bytes()
    }

    fn feed(latest: &str, served: &[(&str, Vec<u8>, Vec<u8>)]) -> Fake {
        let mut files = HashMap::new();
        for (v, m, s) in served {
            files.insert(format!("{v}/{}", release::MANIFEST_FILE), m.clone());
            files.insert(format!("{v}/{}.sig", release::MANIFEST_FILE), s.clone());
        }
        Fake {
            latest: Some(latest.to_string()),
            files,
        }
    }

    #[test]
    fn a_verified_newer_manifest_becomes_known_and_nothing_else_does() {
        if Command::new("ssh-keygen").arg("-?").output().is_err() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-test-hub-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = keygen(&dir, "release");
        let other = keygen(&dir, "other");
        let key_file = pin(&dir, &key);
        let hub = dir.join("hub");
        std::fs::create_dir_all(&hub).unwrap();
        let known = known_dir(&releases::dir_in(&hub));
        let good = manifest("0.3.70");
        let good_sig = sign(&dir, &good, &key);

        // Unreachable, not newer than the hub, a preview or a name that is not a version: nothing is fetched or kept.
        let none = Fake {
            latest: None,
            files: HashMap::new(),
        };
        assert_eq!(
            round(&hub, &none, "0.3.65", &key_file, 9),
            Outcome::Unreachable
        );
        let f = feed("0.3.70", &[("0.3.70", good.clone(), good_sig.clone())]);
        assert_eq!(
            round(&hub, &f, "0.3.70", &key_file, 9),
            Outcome::NotNewer("0.3.70".into())
        );
        assert_eq!(
            round(&hub, &feed("0.3.71-preview.1", &[]), "0.3.65", &key_file, 9),
            Outcome::Refused("update.channel".into())
        );
        assert_eq!(
            round(&hub, &feed("../0.3.70", &[]), "0.3.65", &key_file, 9),
            Outcome::Refused("update.channel".into())
        );
        assert!(!known.exists());

        // Signed by another key, or the manifest of another version under this one's name: refused, nothing kept.
        let f = feed(
            "0.3.70",
            &[("0.3.70", good.clone(), sign(&dir, &good, &other))],
        );
        assert_eq!(
            round(&hub, &f, "0.3.65", &key_file, 9),
            Outcome::Refused("update.signature".into())
        );
        let older = manifest("0.3.69");
        let f = feed(
            "0.3.70",
            &[("0.3.70", older.clone(), sign(&dir, &older, &key))],
        );
        assert_eq!(
            round(&hub, &f, "0.3.65", &key_file, 9),
            Outcome::Refused("update.manifest".into())
        );
        assert!(releases::kept(&known).is_empty());

        // The real one is kept, read back as the window gets it, and not fetched again.
        let f = feed("0.3.70", &[("0.3.70", good.clone(), good_sig.clone())]);
        assert_eq!(
            round(&hub, &f, "0.3.65", &key_file, 9),
            Outcome::Known("0.3.70".into())
        );
        let shown = releases::available(
            &releases::dir_in(&hub),
            "",
            "0.3.65",
            agora_platform::open_read_beneath_no_follow,
        );
        assert_eq!(
            (shown.len(), shown[0].version.as_str(), shown[0].added_ms),
            (1, "0.3.70", 9)
        );
        assert_eq!(
            round(&hub, &f, "0.3.65", &key_file, 10),
            Outcome::AlreadyKnown("0.3.70".into())
        );
        // A kept release as new as it: not newer any more.
        std::fs::create_dir_all(releases::dir_in(&hub).join("0.3.70")).unwrap();
        assert_eq!(
            round(&hub, &f, "0.3.65", &key_file, 10),
            Outcome::NotNewer("0.3.70".into())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

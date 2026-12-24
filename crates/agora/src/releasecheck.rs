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
use std::time::{Duration, Instant};

use agora_core::steady_clock::LongWait;
use agora_hub::releases::{self, known_dir, prune_known, ADDED_FILE};
use agora_node::doctor::{Check, Status};
use agora_node::release;
use agora_protocol::release::{channel_of, newer, version_shape};

use crate::update::{create_staging_dir, fetch_small, latest_of};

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

/// What `hub-policy.toml` says about the check.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Policy {
    /// The hub checks the release host.
    pub check: bool,
    /// How many lines it did not understand (1 for a file it could not read).
    pub problems: usize,
    /// `hub.releases.fetch = auto`: the hub keeps the known release it finds, as the owner's `ReleaseKeep` would (t-6746).
    pub fetch_auto: bool,
}

/// The hub's policy in `text`: any line it does not understand turns the check off.
pub(crate) fn policy_of(text: &str) -> Policy {
    let (mut off, mut problems, mut auto) = (false, 0, false);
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
            ("hub.releases.fetch", "manual") => auto = false,
            ("hub.releases.fetch", "auto") => auto = true,
            _ => problems += 1,
        }
    }
    Policy {
        check: !off && problems == 0,
        problems,
        // A file with a line it does not understand turns every part of the policy off, `auto` too.
        fetch_auto: auto && !off && problems == 0,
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
        fetch_auto: false,
    };
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Policy {
                check: true,
                problems: 0,
                fetch_auto: false,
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

/// What the hub's own keeping did after a check (t-6746, `hub.releases.fetch = auto`), for the hub's log line.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum AutoKept {
    /// The known release is kept now, its program checked as `agora hub releases add` checks it.
    Kept(String),
    /// It was not kept, with the code (`update.signature`, `update.feed_unreachable`, `internal`, ...). The same release is not tried
    /// again for [`RETRY_AFTER_MS`], so a download that keeps failing (about 200 MB each time) is not fetched at every check.
    Failed(String, String),
}

/// How long a release whose keeping failed is left alone before the hub tries it again (agent-224's review of t-6746).
pub(crate) const RETRY_AFTER_MS: u64 = 6 * 60 * 60 * 1000;

/// The release the hub's own keeping last failed on, and when; a newer release replaces it.
#[derive(Debug, Default)]
pub(crate) struct AutoGuard {
    failed: Option<(String, u64)>,
}

/// After a check that made `outcome`: with `hub.releases.fetch = auto`, keeps the release the check found, through `keep` (the same path
/// as the owner's `ReleaseKeep`: fetch the programs, check them under the hub's pin, put the release in place). A release is the one just
/// made known (`Known`), or one made known by an earlier check that no keep has put in place yet (`AlreadyKnown`: a kept release is
/// `NotNewer`, so it never comes here again). One release a check; a release whose keep failed within [`RETRY_AFTER_MS`] of `now_ms` is
/// not tried again. Nothing for any other outcome, and nothing when `policy` is not `auto`.
pub(crate) fn auto_keep(
    outcome: &Outcome,
    policy: &Policy,
    guard: &mut AutoGuard,
    now_ms: u64,
    keep: &dyn Fn(&str) -> Result<(), agora_protocol::Error>,
) -> Option<AutoKept> {
    let (Outcome::Known(version) | Outcome::AlreadyKnown(version)) = outcome else {
        return None;
    };
    if !policy.check || !policy.fetch_auto {
        return None;
    }
    if let Some((failed, at)) = &guard.failed {
        if failed == version && now_ms.saturating_sub(*at) < RETRY_AFTER_MS {
            return None;
        }
    }
    Some(match keep(version) {
        Ok(()) => {
            guard.failed = None;
            AutoKept::Kept(version.clone())
        }
        Err(e) => {
            guard.failed = Some((version.clone(), now_ms));
            AutoKept::Failed(version.clone(), e.code.as_str().to_string())
        }
    })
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
        latest_of(&self.base)
    }

    fn get(&self, version: &str, file: &str, max: usize) -> Option<Vec<u8>> {
        fetch_small(
            &format!("{}/v{version}/{file}", self.base.trim_end_matches('/')),
            max,
        )
        .ok()
    }
}

/// How much an outcome is worth when several hosts were asked: what the check found, then what it already knew, then that there was
/// nothing newer, and only then why it found nothing.
/// The release an outcome names, when it names one.
fn named(o: &Outcome) -> Option<&str> {
    match o {
        Outcome::Known(v) | Outcome::AlreadyKnown(v) | Outcome::NotNewer(v) => Some(v),
        _ => None,
    }
}

/// Whether `o` is a better answer than `than`: worth first; between two of the same worth that each name a release, the higher one.
fn better(o: &Outcome, than: &Outcome) -> bool {
    match worth(o).cmp(&worth(than)) {
        std::cmp::Ordering::Equal => match (named(o), named(than)) {
            (Some(a), Some(b)) => crate::releasehost::newer_version(a, b),
            _ => false,
        },
        other => other == std::cmp::Ordering::Greater,
    }
}

fn worth(o: &Outcome) -> u8 {
    match o {
        Outcome::Known(_) => 5,
        Outcome::AlreadyKnown(_) => 4,
        Outcome::NotNewer(_) => 3,
        Outcome::Unwritable => 2,
        Outcome::Refused(_) => 1,
        Outcome::Unreachable => 0,
    }
}

/// [`round`] at each of `hosts` (`feed_of` makes the feed of one), the best outcome kept: a host that serves a manifest the pinned key
/// does not accept (a refusal) never hides what another host serves, and every manifest that is kept was checked under the pin whatever
/// host it came from. The first of equal outcomes wins.
pub(crate) fn round_hosts(
    hub_dir: &Path,
    hosts: &crate::releasehost::Hosts,
    feed_of: &dyn Fn(&str) -> Box<dyn Feed>,
    hub_version: &str,
    key_file: &Path,
    now_ms: u64,
) -> Outcome {
    let mut best: Option<Outcome> = None;
    for base in &hosts.bases {
        let o = round(hub_dir, &*feed_of(base), hub_version, key_file, now_ms);
        if best.as_ref().is_none_or(|b| better(&o, b)) {
            best = Some(o);
        }
    }
    best.unwrap_or(Outcome::Unreachable)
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
/// part of [`JITTER_MS`] from now. A last one still to come was written while the clock read ahead: it counts as now (t-14148).
fn first_due(last_ms: u64, now_ms: u64, jitter_ms: u64) -> u64 {
    let last_ms = last_ms.min(now_ms);
    let soonest = now_ms + FIRST_FLOOR_MS + jitter_ms;
    if last_ms == 0 {
        return soonest;
    }
    (last_ms + EVERY_MS + jitter_ms).max(soonest)
}

/// How long after a check that reached no release host the next one comes, and up to as long again at random (t-14148): a check soon after
/// a wake may come before the network does.
const AGAIN_MS: u64 = 10 * 60 * 1000;
/// How many such checks in a row, before the next waits [`EVERY_MS`] again.
const AGAIN_MOST: u32 = 3;

/// The wait after a check that ended as `reached` says; `missed` counts the ones in a row that reached nothing.
fn next_wait(reached: bool, missed: &mut u32, jitter_ms: u64) -> u64 {
    if reached || *missed >= AGAIN_MOST {
        *missed = 0;
        return EVERY_MS + jitter_ms;
    }
    *missed += 1;
    AGAIN_MS + jitter_ms % AGAIN_MS
}

/// The hub's check, for as long as it runs: `hub_dir` is its folder, `hosts` the release hosts.
pub(crate) async fn watch(
    hub: Arc<agora_hub::hub::Hub>,
    hub_dir: PathBuf,
    hosts: crate::releasehost::Hosts,
) {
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
    // Both clocks: a machine that slept past the next check does it soon after its wake.
    let wait_from = |now: u64, ms| LongWait::new(Duration::from_millis(ms), now, Instant::now());
    let mut due = wait_from(start, first_due(last, start, jitter_ms()) - start);
    // The release the hub's own keeping failed on last (t-6746), kept across checks.
    let guard = Arc::new(std::sync::Mutex::new(AutoGuard::default()));
    let mut missed = 0;
    loop {
        let mut reached = true;
        let wait = due.rest(now_ms(), Instant::now()).unwrap_or_default();
        let woken = tokio::time::timeout(wait, check.woken().notified())
            .await
            .is_ok();
        let now = now_ms();
        // A wake stored while a check ran (the owner looked meanwhile) is not a second check.
        if woken && now.saturating_sub(last_done) < releases::REFRESH_AFTER_MS {
            continue;
        }
        if !woken && due.rest(now, Instant::now()).is_some() {
            continue;
        }
        // Read at each check: `off` means no request at all, the owner's included.
        if read_policy(&hub_dir.join(POLICY_FILE)).check {
            let (dir, hosts, guard) = (hub_dir.clone(), hosts.clone(), Arc::clone(&guard));
            let outcome = tokio::task::spawn_blocking(move || {
                let o = round_hosts(
                    &dir,
                    &hosts,
                    &|base| {
                        Box::new(Host {
                            base: base.to_string(),
                        })
                    },
                    env!("CARGO_PKG_VERSION"),
                    &dir.join("release-key"),
                    now_ms(),
                );
                // t-6746: `hub.releases.fetch = auto` keeps what the check just made known, read again here as the check reads it.
                let mut guard = guard.lock().unwrap_or_else(|e| e.into_inner());
                let kept = auto_keep(
                    &o,
                    &read_policy(&dir.join(POLICY_FILE)),
                    &mut guard,
                    now_ms(),
                    &|version| {
                        crate::releasescmd::keep_any(
                            &hosts,
                            &dir,
                            version,
                            &dir.join("release-key"),
                        )
                        .map(|_| ())
                        .map_err(crate::releasescmd::KeepError::protocol)
                    },
                );
                (o, kept)
            })
            .await;
            if let Ok((o, kept)) = outcome {
                reached = o != Outcome::Unreachable;
                // No person's words here: the outcome's name for the hub's log.
                eprintln!("agora hub: release check: {o:?}");
                if let Some(k) = kept {
                    eprintln!("agora hub: release keep (fetch = auto): {k:?}");
                }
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
        due = wait_from(last_done, next_wait(reached, &mut missed, jitter_ms()));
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
                problems: 0,
                fetch_auto: false
            }
        );
        assert!(policy_of("# a comment\nhub.releases.check = on\n").check);
        assert!(policy_of("hub.releases.check = \"on\"\nhub.releases.fetch = manual\n").check);
        assert_eq!(
            policy_of("hub.releases.check = off\n"),
            Policy {
                check: false,
                problems: 0,
                fetch_auto: false
            }
        );
        for bad in [
            "hub.releases.check = of\n",
            "hub.release.check = on\n",
            "hub.releases.check off\n",
            "hub.releases.fetch = sometimes\n",
            "hub.releases.fetch auto\n",
        ] {
            assert_eq!(
                policy_of(bad),
                Policy {
                    check: false,
                    problems: 1,
                    fetch_auto: false
                },
                "{bad}"
            );
        }
    }

    /// t-6746 (ADR-0019 Amendment C): `hub.releases.fetch = auto` is a line the hub understands, and only it turns the hub's own keeping
    /// on; `manual` is the default and turns it off again (the last line wins); a line it does not understand, or `check = off`, leaves
    /// nothing automatic.
    #[test]
    fn fetch_auto_is_understood_and_only_it_turns_the_hubs_own_keeping_on() {
        let auto = |t: &str| policy_of(t);
        assert!(!auto("").fetch_auto, "manual is the default");
        let on = auto("hub.releases.fetch = auto\n");
        assert_eq!((on.check, on.problems, on.fetch_auto), (true, 0, true));
        assert!(auto("hub.releases.fetch = \"auto\"\nhub.releases.check = on\n").fetch_auto);
        assert!(!auto("hub.releases.fetch = auto\nhub.releases.fetch = manual\n").fetch_auto);
        assert!(!auto("hub.releases.fetch = manual\n").fetch_auto);
        // Off keeps nothing, and a line it does not understand turns every part of the policy off.
        assert!(!auto("hub.releases.fetch = auto\nhub.releases.check = off\n").fetch_auto);
        let bad = auto("hub.releases.fetch = auto\nhub.releases.what = 1\n");
        assert_eq!((bad.check, bad.problems, bad.fetch_auto), (false, 1, false));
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
        // Written while the clock read a year ahead, and set right since: a check within a day, not in a year (t-14148).
        let ahead = now + 365 * 24 * 3_600_000;
        assert!(first_due(ahead, now, 5) <= now + EVERY_MS + 5);
        // Checked long ago, or a moment ago and restarted: the floor and the random part from now.
        assert_eq!(first_due(1, now, 5), now + FIRST_FLOOR_MS + 5);
        assert!(first_due(now - 1, now, 0) >= now + FIRST_FLOOR_MS);
    }

    /// t-14148: three more tries soon after a check that reached nothing, then six hours again; one that reached a host ends the count.
    #[test]
    fn a_check_that_reached_no_host_comes_again_soon() {
        let mut missed = 0;
        let mut waits = |reached: &[bool]| -> Vec<u64> {
            reached
                .iter()
                .map(|r| next_wait(*r, &mut missed, JITTER_MS - 1) / 60_000)
                .collect()
        };
        assert_eq!(waits(&[true, true]), [389, 389]);
        assert_eq!(
            waits(&[false, false, false, false, false]),
            [19, 19, 19, 389, 19]
        );
        assert_eq!(waits(&[true, false]), [389, 19]);
    }

    /// A feed of fixed files.
    #[derive(Clone)]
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

    /// t-6746: with `hub.releases.fetch = auto` the hub keeps the release its check found, through the keep it is given (the owner's
    /// `ReleaseKeep` path); `manual` keeps nothing; no other outcome and no `check = off` reaches the keep.
    #[test]
    fn auto_keeps_only_the_release_a_check_found() {
        use std::cell::RefCell;
        let auto = policy_of("hub.releases.fetch = auto\n");
        let manual = policy_of("hub.releases.fetch = manual\n");
        let asked = RefCell::new(Vec::<String>::new());
        let ok = |v: &str| {
            asked.borrow_mut().push(v.to_string());
            Ok(())
        };
        let mut guard = AutoGuard::default();
        let known = Outcome::Known("0.3.71".into());
        assert_eq!(
            auto_keep(&known, &auto, &mut guard, 0, &ok),
            Some(AutoKept::Kept("0.3.71".into()))
        );
        assert_eq!(*asked.borrow(), ["0.3.71"], "one release, once");
        // Manual (the default), and a policy that is off: nothing is asked of the release host.
        asked.borrow_mut().clear();
        assert_eq!(auto_keep(&known, &manual, &mut guard, 0, &ok), None);
        assert_eq!(auto_keep(&known, &policy_of(""), &mut guard, 0, &ok), None);
        let off = policy_of("hub.releases.fetch = auto\nhub.releases.check = off\n");
        assert_eq!(auto_keep(&known, &off, &mut guard, 0, &ok), None);
        // Any other outcome of the check is not a release to keep (a kept release is `NotNewer`).
        for o in [
            Outcome::Unreachable,
            Outcome::NotNewer("0.3.71".into()),
            Outcome::Refused("update.signature".into()),
            Outcome::Unwritable,
        ] {
            assert_eq!(auto_keep(&o, &auto, &mut guard, 0, &ok), None, "{o:?}");
        }
        assert!(asked.borrow().is_empty(), "the keep was never reached");
    }

    /// t-6746 (agent-224's review): a release the hub keeps by itself is tried again at the next check when the first try failed (it is
    /// `AlreadyKnown` then, not `Known`), but not within [`RETRY_AFTER_MS`] of the failure, so a download that keeps failing is not fetched
    /// at every check; a newer release is not held back by it, and a success clears it.
    #[test]
    fn a_failed_auto_keep_is_not_tried_again_within_six_hours() {
        use std::cell::{Cell, RefCell};
        let auto = policy_of("hub.releases.fetch = auto\n");
        let calls = RefCell::new(Vec::<String>::new());
        let fail = Cell::new(true);
        let keep = |v: &str| {
            calls.borrow_mut().push(v.to_string());
            if fail.get() {
                Err(agora_protocol::Error::new(
                    agora_protocol::ErrorCode::UpdateFeedUnreachable,
                ))
            } else {
                Ok(())
            }
        };
        let mut guard = AutoGuard::default();
        let known = |v: &str| Outcome::Known(v.into());
        let again = |v: &str| Outcome::AlreadyKnown(v.into());
        let hour = 60 * 60 * 1000;
        // The first try fails, and says why by code.
        assert_eq!(
            auto_keep(&known("0.3.71"), &auto, &mut guard, 0, &keep),
            Some(AutoKept::Failed(
                "0.3.71".into(),
                "update.feed_unreachable".into()
            ))
        );
        // The next check, inside six hours, finds it known already and leaves it alone.
        assert_eq!(
            auto_keep(&again("0.3.71"), &auto, &mut guard, 5 * hour, &keep),
            None
        );
        assert_eq!(calls.borrow().len(), 1, "no second fetch inside six hours");
        // A newer release is not held back by the older one's failure.
        assert!(auto_keep(&known("0.3.72"), &auto, &mut guard, hour, &keep).is_some());
        assert_eq!(calls.borrow().len(), 2);
        // The newer release's own failure was at hour 1: at hour 7 less a moment it is still left alone, at hour 7 it is tried again.
        assert!(auto_keep(&again("0.3.72"), &auto, &mut guard, 7 * hour - 1, &keep).is_none());
        assert_eq!(calls.borrow().len(), 2);
        fail.set(false);
        assert_eq!(
            auto_keep(&again("0.3.72"), &auto, &mut guard, 7 * hour, &keep),
            Some(AutoKept::Kept("0.3.72".into()))
        );
        assert_eq!(calls.borrow().len(), 3);
        // A success leaves no guard behind: the same release asked again is simply kept again.
        assert_eq!(
            auto_keep(&again("0.3.72"), &auto, &mut guard, 7 * hour + 1, &keep),
            Some(AutoKept::Kept("0.3.72".into()))
        );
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

    /// Between two hosts whose outcomes are worth the same, the one that names the higher release wins, whatever the order.
    #[test]
    fn equal_outcomes_are_told_apart_by_the_release_they_name() {
        let (low, high) = (
            Outcome::NotNewer("0.3.9".into()),
            Outcome::NotNewer("0.3.10".into()),
        );
        assert!(better(&high, &low));
        assert!(!better(&low, &high));
        assert!(!better(&low, &Outcome::NotNewer("0.3.9".into())));
        assert!(better(&Outcome::Known("0.3.1".into()), &high));
        assert!(!better(&Outcome::Unreachable, &Outcome::Unreachable));
    }

    /// ADR-0019 Amendment E: a host that names a newer release but serves a manifest the pin refuses (a squatter on the new address)
    /// never hides the release another host serves, in either order; with only that host, the refusal is the outcome.
    #[test]
    fn a_host_the_pin_refuses_never_hides_a_release_another_host_serves() {
        if Command::new("ssh-keygen").arg("-?").output().is_err() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("agora-test-hub-hosts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = keygen(&dir, "release");
        let other = keygen(&dir, "other");
        let key_file = pin(&dir, &key);
        let hub = dir.join("hub");
        std::fs::create_dir_all(&hub).unwrap();
        let (good, forged) = (manifest("0.3.70"), manifest("0.3.99"));
        let real = feed(
            "0.3.70",
            &[("0.3.70", good.clone(), sign(&dir, &good, &key))],
        );
        let squatter = feed(
            "0.3.99",
            &[("0.3.99", forged.clone(), sign(&dir, &forged, &other))],
        );
        let feed_of = |base: &str| -> Box<dyn Feed> {
            Box::new(if base == "squatter" {
                squatter.clone()
            } else {
                real.clone()
            })
        };
        let hosts = |names: &[&str]| crate::releasehost::Hosts {
            bases: names.iter().map(|n| (*n).to_string()).collect(),
            why: crate::releasehost::Why::Default,
        };
        assert_eq!(
            round_hosts(
                &hub,
                &hosts(&["squatter"]),
                &feed_of,
                "0.3.65",
                &key_file,
                9
            ),
            Outcome::Refused("update.signature".into())
        );
        assert_eq!(
            round_hosts(
                &hub,
                &hosts(&["squatter", "real"]),
                &feed_of,
                "0.3.65",
                &key_file,
                9
            ),
            Outcome::Known("0.3.70".into())
        );
        assert_eq!(
            round_hosts(
                &hub,
                &hosts(&["real", "squatter"]),
                &feed_of,
                "0.3.65",
                &key_file,
                10
            ),
            Outcome::AlreadyKnown("0.3.70".into())
        );
        assert_eq!(
            round_hosts(&hub, &hosts(&[]), &feed_of, "0.3.65", &key_file, 10),
            Outcome::Unreachable
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

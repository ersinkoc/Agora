//! `agora hub standby run` (ADR-0086 step 4, t-947 slice 4c1): this machine keeps a standby copy of the hub its node follows, seconds
//! behind, while the owner allows it (docs/specs/protocol.md "Replication"). It dials the hub as its node does (the node's link: its
//! certificate, the pinned CA, the address) on a connection of its own, follows it (`agora_hub::standby_client`), and writes the copy
//! (`agora_hub::standby_copy`) in `<home>/standby`, a folder only this user can enter. It listens on nothing and serves nothing.
//!
//! What ends a conversation decides what comes next:
//! - the connection closed or went silent: dial again, waiting longer each time as the node does;
//! - the owner's signed withdrawal, checked here against this machine's own owner devices: the copy is deleted (`withdrawn`);
//! - this machine's certificate revoked (`auth.device_revoked`, which the hub sends only for a revocation it knows for certain): the copy
//!   is kept, marked `revoked` since then, for the owner to remove by hand (any hub the link points to could say it to every standby;
//!   threat model T109);
//! - any other refusal (no grant in force, a withdrawal that does not verify, another schema, the hub stepped down): the copy is kept,
//!   marked, and the hub asked again every 10 minutes and at the next start (an update fixes another schema at once);
//! - a message the copy did not take: asked again; after 3 in a row the copy is moved aside (one kept, private) and started again.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use agora_hub::standby_client::{self, Ended, FollowError};
use agora_hub::standby_copy::{self, Copy};
use agora_protocol::v1;

use crate::{key, Opts, Say};

/// How long a refused standby waits before it asks again.
pub const RETRY_REFUSED: Duration = Duration::from_secs(10 * 60);
/// A copy that diverges this many times in a row is moved aside and started again.
pub const DIVERGED_LIMIT: u32 = 3;
/// What the standby is doing, for `agora status`: `<word> <since_ms> <detail>`.
pub const STATE_FILE: &str = "state";
/// The last acknowledgement: `<pos> <feed_seq> <at_ms>`.
pub const ACKED_FILE: &str = "acked";
/// Why the copy was deleted: `withdrawn <at_ms> <signer> <serial>`.
pub const DELETED_FILE: &str = "deleted";
/// This machine's certificate revoked, said by the hub: `revoked <since_ms>`. The copy is kept (agent-113's decision: a hub, a
/// compromised one or an old one with the same CA, can say it to every standby, and a revoked machine's deletion cannot be relied on);
/// the owner removes it by hand.
pub const REVOKED_FILE: &str = "revoked";
/// Divergences counted within this long set the copy aside at [`DIVERGED_LIMIT`].
pub const DIVERGED_WINDOW: Duration = Duration::from_secs(10 * 60);
/// A session that ran this long ends the backoff (the next dial waits the least again).
pub const HEALTHY: Duration = Duration::from_secs(60);

/// [`RETRY_REFUSED`], or `AGORA_STANDBY_RETRY_MS` when set (tests; as the hub's `AGORA_RECHECK_MS`).
fn retry_refused() -> Duration {
    std::env::var("AGORA_STANDBY_RETRY_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map_or(RETRY_REFUSED, Duration::from_millis)
}

fn now_ms() -> u64 {
    agora_hub::server::now_ms()
}

/// The standby's folder.
pub fn standby_dir() -> PathBuf {
    crate::home().join("standby")
}

fn write_state(dir: &Path, word: &str, detail: &str) {
    let _ = agora_platform::write_private(
        &dir.join(STATE_FILE),
        format!("{word} {} {detail}\n", now_ms()).as_bytes(),
    );
}

/// Whether `g` is the owner's signed withdrawal of this machine's grant for the copy's group: signed by one of the owner's own devices
/// this machine trusts now (`DeviceTrust::owner_signer`: trusted, alive, marked as the owner's, not limited, never revoked here),
/// naming this machine and the group of the copy, and withdrawing.
fn withdrawal_verifies(
    trust: &agora_node::device_trust::DeviceTrust,
    node_id: &str,
    group: &str,
    g: &v1::StandbyGrant,
    now_ms: u64,
) -> bool {
    if g.allowed || g.node_id != node_id || group.is_empty() || g.group_id != group {
        return false;
    }
    let Ok(key) = trust.owner_signer(&g.signer_device_id, now_ms) else {
        return false;
    };
    ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_FIXED, key)
        .verify(
            &agora_protocol::standby_grant::signed_message(g),
            &g.signature,
        )
        .is_ok()
}

/// Moves the copy aside after it diverged: one kept (an older one deleted first), in the same private folder. When it cannot be moved
/// the copy stays as it is (nothing deleted) and `false` says so.
fn move_aside(dir: &Path) -> bool {
    let aside = dir.join(standby_copy::DIVERGED_FILE);
    let moving = dir.join(format!("{}.new", standby_copy::DIVERGED_FILE));
    let _ = std::fs::remove_file(&moving);
    // Moved beside first; only then does it replace the older one, so a move that fails loses nothing.
    if std::fs::rename(dir.join(standby_copy::COPY_FILE), &moving).is_err()
        || std::fs::rename(&moving, &aside).is_err()
    {
        let _ = std::fs::rename(&moving, dir.join(standby_copy::COPY_FILE));
        return false;
    }
    standby_copy::delete_copy_only(dir);
    true
}

/// The limits on what a hub can make the copy hold, the disk's free space asked of the platform.
fn limits() -> standby_copy::Limits {
    standby_copy::Limits {
        pending_bytes: standby_copy::MAX_PENDING_BYTES,
        snapshot_bytes: std::env::var("AGORA_STANDBY_MAX_SNAPSHOT_BYTES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(standby_copy::MAX_SNAPSHOT_BYTES),
        free_space: Some(Box::new(|p: &Path| agora_platform::free_space(p))),
    }
}

/// Sleeps `d`, or less when a stop is asked for. Returns whether one was.
async fn wait(d: Duration) -> bool {
    let until = Instant::now() + d;
    while Instant::now() < until {
        if agora_platform::stop_requested() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(200).min(until - Instant::now())).await;
    }
    agora_platform::stop_requested()
}

fn jitter() -> u8 {
    u8::try_from(now_ms() % 256).unwrap_or(0)
}

pub fn run(say: &Say, o: &Opts) -> ExitCode {
    let dir = standby_dir();
    if let Err(e) = agora_platform::ensure_private_dir(&dir) {
        say.err(
            key!("cli-standby-run-failed"),
            &[("reason", format!("{}: {e}", dir.display()).into())],
        );
        return ExitCode::from(1);
    }
    let _ = agora_platform::catch_stop_requests();
    let data = o.data.clone().unwrap_or_else(|| crate::home().join("data"));
    let socket = crate::socket_path(o);
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            say.err(
                key!("cli-standby-run-failed"),
                &[("reason", e.to_string().into())],
            );
            return ExitCode::from(1);
        }
    };
    say.out(
        key!("cli-standby-run-start"),
        &[("dir", dir.display().to_string().into())],
    );
    rt.block_on(follow_forever(say, &dir, &data, &socket));
    rt.shutdown_timeout(Duration::from_secs(2));
    ExitCode::SUCCESS
}

async fn follow_forever(say: &Say, dir: &Path, data: &Path, socket: &Path) {
    let replace: fn() -> Box<standby_copy::Replace> =
        || Box::new(|from: &Path, to: &Path| agora_platform::rename_replace_durable(from, to));
    let mut attempt = 0u32;
    let mut diverged: std::collections::VecDeque<Instant> = std::collections::VecDeque::new();
    let mut away_since = Instant::now();
    loop {
        if agora_platform::stop_requested() {
            return;
        }
        // The node's link, read again each time: a renewed certificate, a new hub after a takeover.
        let (node_id, link) = match crate::hubcli::load_link(socket.to_path_buf()) {
            Ok(Some(found)) => found,
            _ => {
                write_state(dir, "no_link", "");
                if wait(retry_refused()).await {
                    return;
                }
                continue;
            }
        };
        let mut copy = match Copy::open(dir, replace()) {
            Ok(mut c) => {
                c.set_limits(limits());
                // The group and epoch this machine's node follows: no hub of another group or an older epoch feeds the copy.
                if let Some(r) = agora_node::hub_record::read(data) {
                    c.expect(r.group_id, r.epoch);
                }
                // The floor a withdrawal must reach: raised from every grant of this machine the copy holds and applies.
                if let Err(e) = c.watch_grants(&node_id) {
                    say.err(
                        key!("cli-standby-run-failed"),
                        &[("reason", e.to_string().into())],
                    );
                }
                c
            }
            Err(e) => {
                say.err(
                    key!("cli-standby-run-failed"),
                    &[("reason", e.to_string().into())],
                );
                write_state(dir, "copy_unreadable", "");
                if wait(retry_refused()).await {
                    return;
                }
                continue;
            }
        };
        write_state(dir, "connecting", &link.url);
        let mut conn = match agora_node::uplink_client::open_conn(&link, "standby").await {
            Ok(c) => c,
            Err(e) => {
                write_state(dir, "down", &format!("{e:?}"));
                attempt = attempt.saturating_add(1);
                let d =
                    agora_node::uplink_client::redial_wait(attempt, away_since.elapsed(), jitter());
                if wait(d).await {
                    return;
                }
                continue;
            }
        };
        write_state(dir, "following", &link.url);
        let acked_dir = dir.to_path_buf();
        let mut first = true;
        let mut on_ack = move |ack: &v1::ReplicaAck| {
            if first {
                // Served again: a deletion's marker no longer says what the copy is.
                let _ = std::fs::remove_file(acked_dir.join(DELETED_FILE));
                let _ = std::fs::remove_file(acked_dir.join(REVOKED_FILE));
                first = false;
            }
            let _ = agora_platform::write_private(
                &acked_dir.join(ACKED_FILE),
                format!("{} {} {}\n", ack.pos, ack.feed_seq, now_ms()).as_bytes(),
            );
        };
        let session = Instant::now();
        let ended = tokio::select! {
            r = standby_client::follow(&mut conn, &mut copy, standby_client::Timing::default(), &mut on_ack) => r,
            () = stopped() => return,
        };
        let group = copy.group().unwrap_or_default();
        drop(copy);
        if session.elapsed() >= HEALTHY {
            attempt = 0;
            away_since = Instant::now();
        }
        let next = match ended {
            Ok(Ended::Closed | Ended::Silent) | Err(FollowError::Transport(_)) => {
                write_state(dir, "down", "closed");
                attempt = attempt.saturating_add(1);
                agora_node::uplink_client::redial_wait(attempt, away_since.elapsed(), jitter())
            }
            Err(FollowError::Store(e)) => {
                say.err(
                    key!("cli-standby-run-failed"),
                    &[("reason", e.to_string().into())],
                );
                write_state(dir, "copy_unwritable", "");
                retry_refused()
            }
            // A hub of another group or an older epoch, or one that sends too much: refused, the copy kept as it is.
            Ok(Ended::Problem(p)) if !p.diverged() => {
                say.out(
                    key!("cli-standby-run-refused"),
                    &[("code", p.word().into())],
                );
                write_state(dir, p.word(), "");
                retry_refused()
            }
            Ok(Ended::Problem(p)) => {
                // Divergences counted within the window; at the limit the copy is set aside (kept, one) and made again.
                let now = Instant::now();
                diverged.push_back(now);
                while diverged
                    .front()
                    .is_some_and(|t| now.duration_since(*t) > DIVERGED_WINDOW)
                {
                    diverged.pop_front();
                }
                say.err(
                    key!("cli-standby-run-diverged"),
                    &[
                        ("reason", p.word().into()),
                        (
                            "count",
                            i64::try_from(diverged.len()).unwrap_or(i64::MAX).into(),
                        ),
                    ],
                );
                write_state(dir, "diverged", p.word());
                if diverged.len() >= usize::try_from(DIVERGED_LIMIT).unwrap_or(3) {
                    diverged.clear();
                    if !move_aside(dir) {
                        write_state(dir, "diverged_kept", p.word());
                    }
                }
                attempt = attempt.saturating_add(1);
                agora_node::uplink_client::redial_wait(attempt, away_since.elapsed(), jitter())
            }
            Ok(Ended::Refused { code, withdrawal }) => {
                attempt = 0;
                away_since = Instant::now();
                let trust = agora_node::device_trust::DeviceTrust::new(
                    &node_id,
                    &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
                );
                let verified = withdrawal
                    .as_ref()
                    .filter(|g| withdrawal_verifies(&trust, &node_id, &group, g, now_ms()));
                // Taken only at or above the floor: every grant and withdrawal of this machine ever seen (`grant-serial`, never lowered).
                let replayed = verified
                    .is_some_and(|g| g.serial < standby_copy::grant_floor(dir, &g.group_id));
                if let Some(g) = verified.filter(|_| !replayed) {
                    standby_copy::delete(dir);
                    let _ =
                        standby_copy::raise_grant_floor(dir, &g.group_id, g.serial, &*replace());
                    let _ = agora_platform::write_private(
                        &dir.join(DELETED_FILE),
                        format!(
                            "withdrawn {} {} {}\n",
                            now_ms(),
                            g.signer_device_id,
                            g.serial
                        )
                        .as_bytes(),
                    );
                    say.out(
                        key!("cli-standby-run-withdrawn"),
                        &[("device", g.signer_device_id.clone().into())],
                    );
                    write_state(dir, "withdrawn", &g.signer_device_id);
                } else if replayed {
                    // An older withdrawal than this machine's grants: an old one sent again. The copy is kept.
                    say.out(
                        key!("cli-standby-run-refused"),
                        &[("code", "withdrawal_replayed".into())],
                    );
                    write_state(dir, "withdrawal_replayed", "");
                } else if code == agora_protocol::ErrorCode::AuthDeviceRevoked.as_str() {
                    // Kept, marked since when; the owner removes it by hand (`agora status` says so).
                    if !dir.join(REVOKED_FILE).exists() {
                        let _ = agora_platform::write_private(
                            &dir.join(REVOKED_FILE),
                            format!("revoked {}\n", now_ms()).as_bytes(),
                        );
                    }
                    say.out(key!("cli-standby-run-revoked"), &[]);
                    write_state(dir, "revoked", "");
                } else {
                    say.out(
                        key!("cli-standby-run-refused"),
                        &[("code", code.clone().into())],
                    );
                    write_state(dir, "refused", &code);
                }
                if code == agora_protocol::ErrorCode::RateLimited.as_str() {
                    Duration::from_secs(60).min(retry_refused())
                } else {
                    retry_refused()
                }
            }
        };
        if wait(next).await {
            return;
        }
    }
}

async fn stopped() {
    while !agora_platform::stop_requested() {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    fn scratch(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("agora-standbyrun-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A copy that diverged is moved aside, one kept: the next one replaces it, and nothing else of the copy stays.
    #[test]
    fn a_diverged_copy_is_moved_aside_and_only_one_is_kept() {
        let dir = scratch("aside");
        for content in [b"first".as_slice(), b"second"] {
            std::fs::write(dir.join(standby_copy::COPY_FILE), content).unwrap();
            std::fs::write(dir.join(standby_copy::POSITION_FILE), b"1 1").unwrap();
            assert!(move_aside(&dir));
        }
        assert_eq!(
            std::fs::read(dir.join(standby_copy::DIVERGED_FILE)).unwrap(),
            b"second"
        );
        // No copy to move: nothing is deleted, the one set aside stays.
        assert!(!move_aside(&dir));
        assert_eq!(
            std::fs::read(dir.join(standby_copy::DIVERGED_FILE)).unwrap(),
            b"second"
        );
        // Only the owner's withdrawal deletes everything, the copy set aside too.
        std::fs::write(dir.join(standby_copy::COPY_FILE), b"third").unwrap();
        std::fs::write(
            dir.join(format!("{}.new", standby_copy::POSITION_FILE)),
            b"x",
        )
        .unwrap();
        standby_copy::delete(&dir);
        for name in [
            standby_copy::COPY_FILE.to_string(),
            standby_copy::DIVERGED_FILE.to_string(),
            format!("{}.new", standby_copy::POSITION_FILE),
        ] {
            assert!(!dir.join(&name).exists(), "{name}");
        }
        assert!(!dir.join(standby_copy::COPY_FILE).exists());
        assert!(!dir.join(standby_copy::POSITION_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A withdrawal deletes the copy only when one of the owner's own devices this machine trusts signed it, for this machine and the
    /// copy's group, and it withdraws.
    #[test]
    fn only_the_owners_signed_withdrawal_of_this_machine_verifies() {
        let dir = scratch("withdrawal");
        let file = dir.join("trusted-devices");
        let rng = ring::rand::SystemRandom::new();
        let key = |rng: &ring::rand::SystemRandom| {
            let p = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, rng).unwrap();
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, p.as_ref(), rng).unwrap()
        };
        let (owner, other) = (key(&rng), key(&rng));
        agora_node::device_trust::confirm(&file, "tui-owner", owner.public_key().as_ref(), true)
            .unwrap();
        agora_node::device_trust::confirm(&file, "web-other", other.public_key().as_ref(), false)
            .unwrap();
        let trust = agora_node::device_trust::DeviceTrust::new("laptop", &file);
        let group = "0123456789abcdef0123456789abcdef";
        let signed = |k: &EcdsaKeyPair, by: &str, node: &str, group: &str, allowed: bool| {
            let mut g = v1::StandbyGrant {
                group_id: group.into(),
                node_id: node.into(),
                allowed,
                serial: 2,
                issued_at_ms: 1,
                signer_device_id: by.into(),
                signature: vec![],
            };
            g.signature = k
                .sign(&rng, &agora_protocol::standby_grant::signed_message(&g))
                .unwrap()
                .as_ref()
                .to_vec();
            g
        };
        let now = now_ms();
        let ok = |g: &v1::StandbyGrant| withdrawal_verifies(&trust, "laptop", group, g, now);
        assert!(ok(&signed(&owner, "tui-owner", "laptop", group, false)));
        assert!(
            !ok(&signed(&owner, "tui-owner", "laptop", group, true)),
            "a grant, not a withdrawal"
        );
        assert!(
            !ok(&signed(&owner, "tui-owner", "build", group, false)),
            "another machine"
        );
        assert!(
            !ok(&signed(
                &owner,
                "tui-owner",
                "laptop",
                "f".repeat(32).as_str(),
                false
            )),
            "another group"
        );
        assert!(
            !ok(&signed(&other, "web-other", "laptop", group, false)),
            "not the owner's device"
        );
        assert!(
            !ok(&signed(&other, "tui-owner", "laptop", group, false)),
            "signed by another key"
        );
        let mut altered = signed(&owner, "tui-owner", "laptop", group, false);
        altered.serial = 3;
        assert!(!ok(&altered), "altered after signing");
        assert!(
            !withdrawal_verifies(
                &trust,
                "laptop",
                "",
                &signed(&owner, "tui-owner", "laptop", group, false),
                now
            ),
            "a copy with no group: nothing to bind it to"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

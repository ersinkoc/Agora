//! ADR-0170 (t-5861): the bytes a machine's owner signs for that machine's start grant (`agora-start-grant-v1`), and the grant's own
//! rules. One place for the node, the command line and the window's vectors (`schema/fixtures/signing/start-grant-v1.json`). Pure: no
//! hashing, no I/O.

use crate::signing::{field, nonce_ok};

const DOMAIN: &[u8] = b"agora-start-grant-v1\0";

/// Who a grant lets start agents (ADR-0170 decision 3), in the order the signed bytes list them: every agent of the project (`any`, for
/// helpers), the project's bound leader run (`leader`).
pub const WHO: [&str; 2] = ["any", "leader"];

/// How long a grant lasts unless the owner chooses otherwise, and the longest it may (ADR-0170 decision 3).
pub const DEFAULT_GRANT_MS: u64 = 7 * 24 * 60 * 60 * 1000;
pub const MAX_GRANT_MS: u64 = 30 * 24 * 60 * 60 * 1000;

/// The limits of decision 5 unless the owner chooses others: agents running on the machine at once (every agent, not only granted
/// ones), starts by agents per project in one hour, and the share of the plan's window past which a start waits.
pub const DEFAULT_MAX_RUNNING: u32 = 6;
pub const DEFAULT_STARTS_PER_HOUR: u32 = 20;
pub const DEFAULT_QUOTA_PERCENT: u32 = 80;
/// The widest each limit may be signed.
pub const MAX_RUNNING_CAP: u32 = 64;
pub const STARTS_PER_HOUR_CAP: u32 = 360;

/// How many kinds and folders one grant may name.
pub const MAX_KINDS: usize = 64;
pub const MAX_FOLDERS: usize = 32;

/// How far a grant's signing time may be from the checking machine's clock, either way (as for the leader's grant).
pub const ISSUE_WINDOW_MS: u64 = crate::team_grant::ISSUE_WINDOW_MS;

/// What a grant says, as the owner signs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantText<'a> {
    pub node_id: &'a str,
    pub project_id: &'a str,
    pub grant_id: &'a str,
    pub who: &'a [String],
    pub kinds: &'a [String],
    pub folders: &'a [String],
    pub skip_permissions: bool,
    pub max_running: u32,
    pub starts_per_hour: u32,
    pub quota_percent: u32,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
    pub signer_device_id: &'a str,
}

/// The signed bytes: the domain, then `F(node_id) F(project_id) F(grant_id) F(who joined by ",") F(kinds joined by ",")
/// F(F(folder 1) F(folder 2) ...) F("1"|"0" skip_permissions) F(max_running) F(starts_per_hour) F(quota_percent) F(issued_at_ms)
/// F(expires_at_ms) F(signer_device_id)`, the numbers as canonical decimals. The folders are framed one by one inside their field, so no
/// character of a path changes where one ends. The lists in the order the grant carries them (sorted, see [`shape`]).
pub fn grant_message(g: &GrantText<'_>) -> Vec<u8> {
    let mut folders = Vec::new();
    for f in g.folders {
        field(&mut folders, f.as_bytes());
    }
    let mut out = DOMAIN.to_vec();
    for x in [
        g.node_id.as_bytes(),
        g.project_id.as_bytes(),
        g.grant_id.as_bytes(),
        g.who.join(",").as_bytes(),
        g.kinds.join(",").as_bytes(),
        &folders,
        if g.skip_permissions {
            b"1".as_slice()
        } else {
            b"0".as_slice()
        },
        g.max_running.to_string().as_bytes(),
        g.starts_per_hour.to_string().as_bytes(),
        g.quota_percent.to_string().as_bytes(),
        g.issued_at_ms.to_string().as_bytes(),
        g.expires_at_ms.to_string().as_bytes(),
        g.signer_device_id.as_bytes(),
    ] {
        field(&mut out, x);
    }
    out
}

/// The signed bytes of a `StartGrant` as it is carried (the signature is not part of them; the signer's id is).
pub fn message_of(g: &crate::v1::StartGrant) -> Vec<u8> {
    grant_message(&GrantText {
        node_id: &g.node_id,
        project_id: &g.project_id,
        grant_id: &g.grant_id,
        who: &g.who,
        kinds: &g.kinds,
        folders: &g.folders,
        skip_permissions: g.skip_permissions,
        max_running: g.max_running,
        starts_per_hour: g.starts_per_hour,
        quota_percent: g.quota_percent,
        issued_at_ms: g.issued_at_ms,
        expires_at_ms: g.expires_at_ms,
        signer_device_id: &g.signer_device_id,
    })
}

/// Sorted by their bytes and without repeats: one list, one signed text.
fn sorted(items: &[String]) -> bool {
    items.windows(2).all(|w| w[0].as_bytes() < w[1].as_bytes())
}

/// A kind id as manifests name kinds: 1 to 64 of `a-z`, `0-9`, `.`, `_`, `-`, starting with a letter or digit (so never a `,`).
pub fn kind_ok(kind: &str) -> bool {
    let b = kind.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_alphanumeric()
        && b.iter().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-')
        })
}

/// A folder as the grant names it: a path of this machine, not empty, at most 4096 bytes, without control characters. Whether it is
/// absolute and whose it is the machine judges by its own rules (ADR-0052).
fn folder_ok(folder: &str) -> bool {
    !folder.is_empty() && folder.len() <= 4096 && !folder.chars().any(char::is_control)
}

/// An id a grant names (`node_id`, `project_id`): not empty, at most 512 bytes, without control characters.
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 512 && !id.chars().any(char::is_control)
}

/// Why a grant's shape refuses it before any signature is checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrantShape {
    /// An empty or unknown `who`, kinds or folders that are not ids or paths, lists not sorted or with repeats, limits out of range, or a
    /// lifetime past [`MAX_GRANT_MS`] (`protocol.invalid_message` `field` `grant`).
    Invalid,
    /// Past its expiry at `now_ms` (`agent.start_not_granted` `reason` `ended`).
    Expired,
    /// No signer, a grant id that is not 32 lowercase hex characters, a signature not of 64 bytes, or signed outside [`ISSUE_WINDOW_MS`]
    /// of `now_ms` (`approval.signature_invalid` `approval_id` `start_grant`).
    Signature,
}

/// The rules a machine holds a grant to as it takes it, before it checks the owner's signature: one place, so the node and the window's
/// own check cannot drift.
pub fn shape(g: &crate::v1::StartGrant, now_ms: u64) -> Result<(), GrantShape> {
    let who_ok =
        !g.who.is_empty() && g.who.iter().all(|w| WHO.contains(&w.as_str())) && sorted(&g.who);
    let kinds_ok = !g.kinds.is_empty()
        && g.kinds.len() <= MAX_KINDS
        && g.kinds.iter().all(|k| kind_ok(k))
        && sorted(&g.kinds);
    let folders_ok = !g.folders.is_empty()
        && g.folders.len() <= MAX_FOLDERS
        && g.folders.iter().all(|f| folder_ok(f))
        && sorted(&g.folders);
    let limits_ok = (1..=MAX_RUNNING_CAP).contains(&g.max_running)
        && (1..=STARTS_PER_HOUR_CAP).contains(&g.starts_per_hour)
        && (1..=100).contains(&g.quota_percent);
    let lifetime_ok =
        g.expires_at_ms > g.issued_at_ms && g.expires_at_ms - g.issued_at_ms <= MAX_GRANT_MS;
    if !(id_ok(&g.node_id)
        && id_ok(&g.project_id)
        && who_ok
        && kinds_ok
        && folders_ok
        && limits_ok
        && lifetime_ok)
    {
        return Err(GrantShape::Invalid);
    }
    if g.expires_at_ms <= now_ms {
        return Err(GrantShape::Expired);
    }
    let device = g.signer_device_id.as_str();
    if device.is_empty()
        || device.len() > 4096
        || device.contains('\0')
        || !nonce_ok(&g.grant_id)
        || g.signature.len() != 64
        || g.issued_at_ms.abs_diff(now_ms) > ISSUE_WINDOW_MS
    {
        return Err(GrantShape::Signature);
    }
    Ok(())
}

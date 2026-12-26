//! Which devices this machine trusts, and how that changes (ADR-0061).
//!
//! The trusted-devices file (`<data>/trusted-devices`, owner-only) holds one device per line: `<id> <public key as 130 hex digits>`,
//! as `agora node trust ID KEY` has always written it. ADR-0061 adds optional fields after the key: `since=<ms>` (when its trust here
//! began: the owner's confirmation, or the endorsement's signing time), and for a device another device endorsed `expires=<ms>` and
//! `via=<device>`. A line with any other field is skipped, never trusted, so a typo cannot widen trust; a node from before ADR-0061
//! skips such a line too (it trusts less, never more).
//!
//! Trust grows only two ways: the owner says yes on the machine (`agora node trust`, `agora node enroll`, `agora node trust
//! --from-hub`), or a device this machine already trusts signs an endorsement, verified here ([`DeviceTrust::endorse`]); chains are at
//! most two endorsements deep and an endorsed device never outlasts its endorser. The hub only carries endorsements; it can neither
//! make nor change one. A revocation signed by a trusted device ([`DeviceTrust::revoke`]) and `agora node untrust` narrow it at once
//! (with every device the removed one endorsed), and are remembered (`<data>/device-revocations`) so an older endorsement the hub
//! sends again cannot bring the device back; a revocation removes only trust that began at or before it was signed, so one sent again
//! later cannot undo a newer decision. A revocation dated ahead of this clock when it arrives is also kept by what its revoker signed
//! (`<data>/device-revocations-ahead`, ADR-0081), so the owner trusting the device again on the machine overrides it even when the hub
//! sends it again (its date may be later than that confirmation). Every change happens under a lock file shared by every process
//! (`<file>.lock`) and is written beside the file and renamed over it. Every endorsement and revocation applied or refused is written to
//! `<data>/device-trust.log`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use agora_protocol::v1::{DeviceEndorsement, DeviceInfo, DeviceRevocation};
use agora_protocol::{Error, ErrorCode};

/// The longest an endorsement lasts from when it was signed, and how far each use renews it (ADR-0061: 90 days, renewable by use).
pub const MAX_ENDORSEMENT_MS: u64 = 90 * 24 * 60 * 60 * 1000;
/// How far ahead of this machine's clock a signer's clock may be.
const SKEW_MS: u64 = 5 * 60 * 1000;
/// A renewal is written only when it moves the expiry by more than this (a device used all day writes once).
const RENEW_STEP_MS: u64 = 24 * 60 * 60 * 1000;
/// Endorsements in a row: a device the owner confirmed, one it endorsed, one that one endorsed. No deeper.
pub const MAX_DEPTH: u32 = 2;
/// Revocations remembered: at most this many (beyond it, ones older than any endorsement can be are forgotten first)...
pub const MAX_REVOCATIONS: usize = 256;
/// ...and none longer than this: every endorsement signed before such a revocation expired long ago.
pub const REVOCATION_KEPT_MS: u64 = 400 * 24 * 60 * 60 * 1000;

/// Remembered revocations, one `<device id> <issued ms>` per line.
pub const REVOCATIONS_FILE: &str = "device-revocations";
/// Revocations dated ahead of this machine's clock when they arrived, by what their revoker signed (ADR-0081), one
/// `<device id> <revoker id> <issued ms>` per line, with ` overridden=<since>` once the owner trusted the device again on the machine.
pub const REVOCATIONS_AHEAD_FILE: &str = "device-revocations-ahead";
/// What this machine did with each endorsement and revocation, one line each, for its owner.
pub const AUDIT_FILE: &str = "device-trust.log";

/// One device of the trusted-devices file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub key: Vec<u8>,
    /// `None`: confirmed on the machine, no end. `Some`: endorsed, trusted until then (and never past its endorser).
    pub expires_ms: Option<u64>,
    /// The device that endorsed it.
    pub via: Option<String>,
    /// When its trust here began; `None` on a line written before ADR-0061's review (counts as the beginning of time).
    pub since: Option<u64>,
    /// ADR-0049 limits it inherited from a limited endorser (`projects=a,b`; empty: none): it may act only in these projects, like
    /// the device that endorsed it. `None`: no inherited limit (the policy file may still name it).
    pub projects: Option<std::collections::BTreeSet<String>>,
}

impl Entry {
    fn line(&self) -> String {
        let mut l = format!("{} {}", self.id, hex(&self.key));
        if let Some(s) = self.since {
            l.push_str(&format!(" since={s}"));
        }
        if let Some(e) = self.expires_ms {
            l.push_str(&format!(" expires={e}"));
        }
        if let Some(v) = &self.via {
            l.push_str(&format!(" via={v}"));
        }
        if let Some(p) = &self.projects {
            l.push_str(" projects=");
            l.push_str(&p.iter().cloned().collect::<Vec<_>>().join(","));
        }
        l
    }
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn from_hex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

/// `[A-Za-z0-9._-]{1,64}`: what the file can hold.
pub fn valid_device_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// An uncompressed P-256 point encoding (65 bytes, `04` first).
pub fn valid_key(key: &[u8]) -> bool {
    key.len() == 65 && key.first() == Some(&4)
}

/// Text from the hub (a device's name, a person) as this machine may show it: every control, escape, bidi, zero-width and other
/// hidden character removed (agora-core's list, ADR-0057), at most `max` characters (then `…`). A name can then neither move the
/// cursor, erase a line nor reorder what is printed after it.
pub fn shown(text: &str, max: usize) -> String {
    let clean: Vec<char> = text
        .chars()
        .filter(|c| !c.is_control() && !agora_core::text::is_hidden(*c))
        .collect();
    if clean.len() > max {
        let mut s: String = clean[..max].iter().collect();
        s.push('…');
        s
    } else {
        clean.into_iter().collect()
    }
}

/// A value for the log: an id as it is when it is one, anything else with every character outside `[A-Za-z0-9._-]` as `?` and at most
/// 64 characters, so a value can never start a line of its own.
fn logged(value: &str) -> String {
    if valid_device_id(value) {
        return value.to_string();
    }
    value
        .chars()
        .take(64)
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '?'
            }
        })
        .collect()
}

/// One line of the file: `None` for a blank line or a comment, `Some(None)` for a line that does not parse (skipped, never
/// trusted), `Some(Some(entry))` for a device.
pub fn parse_line(line: &str) -> Option<Option<Entry>> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let mut words = line.split_whitespace();
    let (Some(id), Some(key)) = (words.next(), words.next()) else {
        return Some(None);
    };
    let Some(key) = from_hex(key).filter(|k| valid_device_id(id) && valid_key(k)) else {
        return Some(None);
    };
    let mut entry = Entry {
        id: id.to_string(),
        key,
        expires_ms: None,
        via: None,
        since: None,
        projects: None,
    };
    for w in words {
        match w.split_once('=') {
            Some(("expires", v)) if entry.expires_ms.is_none() => match v.parse() {
                Ok(ms) => entry.expires_ms = Some(ms),
                Err(_) => return Some(None),
            },
            Some(("since", v)) if entry.since.is_none() => match v.parse() {
                Ok(ms) => entry.since = Some(ms),
                Err(_) => return Some(None),
            },
            Some(("projects", v)) if entry.projects.is_none() => {
                entry.projects = Some(
                    v.split(',')
                        .filter(|p| !p.is_empty())
                        .map(str::to_string)
                        .collect(),
                );
            }
            Some(("via", v)) if entry.via.is_none() && valid_device_id(v) => {
                entry.via = Some(v.to_string());
            }
            _ => return Some(None),
        }
    }
    // An endorsed device has an end; a line naming an endorser without one is not trusted.
    if entry.via.is_some() && entry.expires_ms.is_none() {
        return Some(None);
    }
    Some(Some(entry))
}

/// Every device the file lists (the last line wins for an id written twice) and how many lines were skipped. A file that is not
/// there or cannot be read as text lists nothing here; which of the two it is, only the caller who reads the file can tell.
pub fn read_entries(path: &Path) -> (Vec<Entry>, usize) {
    read_text(path)
        .map(|text| parse_entries(&text))
        .unwrap_or_default()
}

/// The longest trusted-devices or owners file read (far more than any number of devices a person has).
const MAX_TRUST_FILE: u64 = 4 * 1024 * 1024;

/// The bytes of a file of this machine's trust, read as [`read_entries`] reads it.
pub(crate) fn read_bytes(path: &Path) -> std::io::Result<Vec<u8>> {
    agora_platform::read_small_regular_file_no_follow(path, MAX_TRUST_FILE)
}

/// The text of a file of this machine's trust: a regular file read without following a link and no longer than [`MAX_TRUST_FILE`].
/// Missing: `None`. A link, anything that is not a regular file, one too long or not text: `None` too, and the node's log says why
/// (defence in depth: the data folder is the owner's alone). Never the file a link points at.
/// The old text of a trust file about to be rewritten: empty only when there is no file. Anything else that cannot be read whole as
/// text of this machine's own (a link, not a regular file, too long, not text, an error) refuses the write: rewriting from nothing
/// would drop every other device in it (review of f3c716f75). The error names the file; the node's log says so too.
fn read_text_for_write(path: &Path) -> std::io::Result<String> {
    let refuse = |why: String| {
        crate::log_line!("trusted devices: {} not rewritten ({why})", path.display());
        std::io::Error::other(Unreadable {
            file: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            text: format!(
                "{} cannot be read whole ({why}); nothing was changed",
                path.display()
            ),
        })
    };
    match agora_platform::read_small_regular_file_no_follow(path, MAX_TRUST_FILE) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_| refuse("not text".into())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(refuse(e.to_string())),
    }
}

/// t-11955: why the owner check refused a signed action. `Code` is the refusal the caller says in its own words, as before;
/// `TrustFileUnreadable` is a signature that verified on a machine that cannot read a trust file whole, answered as
/// `device.trust_file_unreadable` (the machine and the file's name) so the person learns what to fix.
#[derive(Debug, Clone, PartialEq)]
pub enum OwnerRefusal {
    Code(ErrorCode),
    TrustFileUnreadable(Error),
}

impl OwnerRefusal {
    /// The code of the answer.
    pub fn code(&self) -> ErrorCode {
        match self {
            OwnerRefusal::Code(code) => code.clone(),
            OwnerRefusal::TrustFileUnreadable(e) => e.code.clone(),
        }
    }

    /// The answer: the file named, or the caller's own words for `Code`.
    pub fn error(self, words: impl FnOnce(ErrorCode) -> Error) -> Error {
        match self {
            OwnerRefusal::Code(code) => words(code),
            OwnerRefusal::TrustFileUnreadable(e) => e,
        }
    }
}

/// t-11955: what [`DeviceTrust::owner_signer_checked`] refuses with.
#[derive(Debug, Clone, PartialEq)]
pub enum OwnerSignerRefusal {
    /// `unknown`, `not_owner`, `limited`, `depth` or `revoked`.
    Refused(&'static str),
    /// The device could sign as far as the trusted devices go, but `file` cannot be read whole: its key, and the answer naming it.
    TrustFileUnreadable {
        key: Vec<u8>,
        file: String,
        error: Error,
    },
}

/// t-10555: what [`read_text_for_write`] refuses with, so an answer to the hub can say which file (by its name: never its path, which
/// names the person's folders) instead of a bare `internal`.
#[derive(Debug)]
struct Unreadable {
    file: String,
    text: String,
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl std::error::Error for Unreadable {}

fn read_text(path: &Path) -> Option<String> {
    match agora_platform::read_small_regular_file_no_follow(path, MAX_TRUST_FILE) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => Some(text),
            Err(_) => {
                crate::log_line!(
                    "trusted devices: {} is not text; read as empty",
                    path.display()
                );
                None
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            crate::log_line!(
                "trusted devices: {} not read ({}); read as empty",
                path.display(),
                e
            );
            None
        }
    }
}

/// [`read_entries`] for the text of a file that was read.
pub(crate) fn parse_entries(text: &str) -> (Vec<Entry>, usize) {
    let mut out: Vec<Entry> = Vec::new();
    let mut skipped = 0;
    for line in text.lines() {
        match parse_line(line) {
            None => {}
            Some(None) => skipped += 1,
            Some(Some(e)) => {
                out.retain(|o| o.id != e.id);
                out.push(e);
            }
        }
    }
    (out, skipped)
}

/// How many endorsements lead to `e` (0: confirmed on the machine); `None` when the chain is broken (an endorser that is gone), loops,
/// or is deeper than any chain this node accepts.
pub fn depth(entries: &[Entry], e: &Entry) -> Option<u32> {
    let mut d = 0;
    let mut at = e;
    while let Some(v) = &at.via {
        d += 1;
        if d > MAX_DEPTH {
            return None;
        }
        at = entries.iter().find(|x| x.id == *v)?;
    }
    Some(d)
}

/// Until when `e` is trusted here: `Some(None)` with no end (confirmed), `Some(Some(t))` until `t` (its own expiry and every
/// endorser's up the chain, whichever comes first), `None` when its chain is broken.
pub fn effective_expiry(entries: &[Entry], e: &Entry) -> Option<Option<u64>> {
    depth(entries, e)?;
    let mut end = e.expires_ms;
    let mut at = e;
    while let Some(v) = &at.via {
        at = entries.iter().find(|x| x.id == *v)?;
        end = match (end, at.expires_ms) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
    Some(end)
}

/// What `id` may act in here (ADR-0049 with ADR-0061): the policy's line for it, what it inherited when it was endorsed, and what its
/// endorser may act in NOW, up the chain (at most two endorsements), all at once. So a device demoted or narrowed by the owner's
/// policy takes the devices it endorsed down with it, and the policy can never widen what was inherited. `None`: not limited. A chain
/// whose endorser is gone limits to nothing.
pub fn effective_limit(
    entries: &[Entry],
    policy: &std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    id: &str,
) -> Option<std::collections::BTreeSet<String>> {
    let mut limit: Option<std::collections::BTreeSet<String>> = None;
    let mut at = id.to_string();
    for _ in 0..=MAX_DEPTH {
        let entry = entries.iter().find(|e| e.id == at);
        limit = crate::limits::combine(limit, policy.get(&at).cloned());
        limit = crate::limits::combine(limit, entry.and_then(|e| e.projects.clone()));
        match entry.and_then(|e| e.via.clone()) {
            None => return limit,
            Some(v) if entries.iter().any(|e| e.id == v) => at = v,
            Some(_) => return Some(std::collections::BTreeSet::new()),
        }
    }
    // Deeper than any chain this node accepts.
    Some(std::collections::BTreeSet::new())
}

/// Is `e` trusted at `now_ms`?
pub fn alive(entries: &[Entry], e: &Entry, now_ms: u64) -> bool {
    matches!(effective_expiry(entries, e), Some(end) if end.is_none_or(|t| now_ms < t))
}

/// `entries` without `id` and without every device whose chain of endorsers leads to it.
fn without(entries: &[Entry], id: &str) -> Vec<Entry> {
    let mut gone = vec![id.to_string()];
    loop {
        let more: Vec<String> = entries
            .iter()
            .filter(|e| !gone.contains(&e.id) && e.via.as_ref().is_some_and(|v| gone.contains(v)))
            .map(|e| e.id.clone())
            .collect();
        if more.is_empty() {
            break;
        }
        gone.extend(more);
    }
    entries
        .iter()
        .filter(|e| !gone.contains(&e.id))
        .cloned()
        .collect()
}

/// Holds the lock file beside the trusted-devices file (every process that changes it takes it), released when dropped.
struct FileLock(std::fs::File);

impl FileLock {
    fn take(file: &Path) -> std::io::Result<Self> {
        let mut name = file.as_os_str().to_owned();
        name.push(".lock");
        let f = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(PathBuf::from(name))?;
        f.lock()?;
        Ok(Self(f))
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Writes `entries` back: every line of the file that is not a device (comments, blank lines, lines it skipped) is kept as it was,
/// and devices keep their order. Written beside the file and renamed over it, owner-only from the start.
fn write_entries(path: &Path, entries: &[Entry]) -> std::io::Result<()> {
    let old = read_text_for_write(path)?;
    let mut written: Vec<&str> = Vec::new();
    let mut out = String::new();
    for l in old.lines() {
        match parse_line(l) {
            Some(Some(e)) => {
                if let Some(n) = entries.iter().find(|n| n.id == e.id) {
                    if !written.contains(&n.id.as_str()) {
                        out.push_str(&n.line());
                        out.push('\n');
                        written.push(&n.id);
                    }
                }
            }
            _ => {
                out.push_str(l);
                out.push('\n');
            }
        }
    }
    for n in entries {
        if !written.contains(&n.id.as_str()) {
            out.push_str(&n.line());
            out.push('\n');
        }
    }
    agora_platform::write_private(path, out.as_bytes())
}

fn now() -> u64 {
    crate::grants::now_ms()
}

/// ADR-0086 step 2: beside the trusted-devices file, the owner's own devices among them, one `<id> <key hex>` per line. Kept apart so
/// the trusted-devices lines stay exactly as every earlier program reads them (one that meets a word it does not know skips the line
/// and stops trusting the device: a put-back or a downgrade would cost trust). An older program ignores this file. A line counts only
/// while the trusted-devices file holds that id with that same key.
pub const OWNERS_FILE: &str = "trusted-devices.owners";

/// t-2416: every file that decides whether a device may sign a hub record here ([`DeviceTrust::owner_signer`]): the trusted-devices file,
/// its owners file and the revocations beside it.
pub(crate) fn trust_files(file: &Path) -> [std::path::PathBuf; 3] {
    [
        file.to_path_buf(),
        owners_path(file),
        file.with_file_name(REVOCATIONS_FILE),
    ]
}

pub fn owners_path(file: &Path) -> std::path::PathBuf {
    let name = file
        .file_name()
        .map(|n| format!("{}.owners", n.to_string_lossy()))
        .unwrap_or_else(|| OWNERS_FILE.to_string());
    file.with_file_name(name)
}

fn read_owners(file: &Path) -> Vec<(String, Vec<u8>)> {
    parse_owners(&read_text(&owners_path(file)).unwrap_or_default())
}

fn parse_owners(text: &str) -> Vec<(String, Vec<u8>)> {
    text.lines().filter_map(parse_owner).collect()
}

fn parse_owner(l: &str) -> Option<(String, Vec<u8>)> {
    let (id, key) = l.trim().split_once(' ')?;
    let key = from_hex(key.trim()).filter(|k| valid_device_id(id) && valid_key(k))?;
    Some((id.to_string(), key))
}

/// t-10553: the rows of a file this program rewrites whole that `parse` reads, and every other non-blank line as it was (a hand edit, a
/// damaged row, a comment): a rewrite keeps those after its own rows, so nothing the person wrote there is lost; they are never read.
fn split_rows<T>(text: &str, parse: impl Fn(&str) -> Option<T>) -> (Vec<T>, Vec<String>) {
    let mut rows = Vec::new();
    let mut kept = Vec::new();
    for l in text.lines() {
        match parse(l) {
            Some(r) => rows.push(r),
            None if !l.trim().is_empty() => kept.push(l.to_string()),
            None => {}
        }
    }
    (rows, kept)
}

/// The lines [`split_rows`] kept, to be written after a file's own rows; the node's log says how many.
fn kept_lines(path: &Path, kept: &[String]) -> String {
    if !kept.is_empty() {
        crate::log_line!(
            "trusted devices: {} keeps {} line(s) it cannot read, unchanged",
            path.display(),
            kept.len()
        );
    }
    kept.iter().map(|l| format!("{l}\n")).collect()
}

/// Marks (`owner`) or unmarks `id` with `key` in the owners file, written whole and owner-only. The caller holds the file's lock.
fn set_owner(file: &Path, id: &str, key: &[u8], owner: bool) -> std::io::Result<()> {
    // Rewritten whole, so read whole first: an owners file that cannot be read is never replaced by one holding a single mark.
    let path = owners_path(file);
    let (list, kept) = split_rows(&read_text_for_write(&path)?, parse_owner);
    let mut list: Vec<(String, Vec<u8>)> = list.into_iter().filter(|(i, _)| i != id).collect();
    if owner {
        list.push((id.to_string(), key.to_vec()));
    }
    if list.is_empty() && !path.exists() {
        return Ok(());
    }
    let mut text: String = list
        .iter()
        .map(|(i, k)| format!("{i} {}\n", hex(k)))
        .collect();
    text.push_str(&kept_lines(&path, &kept));
    agora_platform::write_private(&path, text.as_bytes())
}

/// ADR-0086 step 2: whether `entry` is one of the owner's own devices: listed in the owners file with the key it is trusted with now
/// (a key changed since, or a device gone, gives no mark).
pub fn is_owner(file: &Path, entry: &Entry) -> bool {
    read_owners(file)
        .iter()
        .any(|(id, key)| *id == entry.id && *key == entry.key)
}

/// The owner on the machine trusts `id` with `key`, with no end, from now (`agora node trust`, and a yes at enrollment or
/// `--from-hub`). It replaces a key already trusted under `id` (what `agora node trust ID KEY` has always done; the hub-fed paths ask
/// first, see `--replace`). The revocations of it this machine received dated at or after now are overridden (ADR-0081): sent
/// again, they leave this trust alone. Returns the devices that signed them (sorted, each once); empty when there were none. A
/// remembered revocation of it stays remembered: endorsements of it and by it signed at or before that revocation stay refused.
///
/// `owner` (ADR-0086 step 2): it is one of the owner's own devices (one the hub lists as the owner's, or one added by hand here), so it
/// may sign a hub record; another person's device trusted with `--include-others` is not. The mark is kept in [`OWNERS_FILE`], never on
/// the device's line. Confirming the same key again sets the mark as given (how a device trusted before the mark is marked). An
/// endorsed device is never marked by its endorsement: its signed bytes name no person, so this machine cannot tell an owner's new
/// device from another person's the owner's device endorsed.
pub fn confirm(file: &Path, id: &str, key: &[u8], owner: bool) -> Result<Vec<String>, String> {
    confirm_at(file, id, key, owner, now())
}

fn confirm_at(
    file: &Path,
    id: &str,
    key: &[u8],
    owner: bool,
    now_ms: u64,
) -> Result<Vec<String>, String> {
    if !valid_device_id(id) {
        return Err("the device id may contain only letters, digits, '.', '_' and '-'".into());
    }
    if !valid_key(key) {
        return Err("the key is not an uncompressed P-256 point (65 bytes)".into());
    }
    let _lock = FileLock::take(file).map_err(|e| e.to_string())?;
    // Both files are rewritten whole: each must read whole first, or nothing is changed (review of f3c716f75).
    read_text_for_write(file).map_err(|e| e.to_string())?;
    read_text_for_write(&owners_path(file)).map_err(|e| e.to_string())?;
    let (mut entries, _) = read_entries(file);
    let replaced = entries.iter().any(|e| e.id == id && e.key != key);
    // A new key under the id ends what the old key endorsed.
    if replaced {
        entries = without(&entries, id);
    }
    entries.retain(|e| e.id != id);
    entries.push(Entry {
        id: id.to_string(),
        key: key.to_vec(),
        expires_ms: None,
        via: None,
        since: Some(now_ms),
        projects: None,
    });
    // ADR-0081: every revocation of it received dated at or after this trust began would otherwise remove it when sent again.
    // The marks are written before the device is trusted: if this write fails nothing changed, and if the trust write below fails the
    // marks name a `since` no trusted line has, so they match nothing.
    let path = file.with_file_name(REVOCATIONS_AHEAD_FILE);
    let old = read_ahead(&path);
    let mut list = old.clone();
    let mut revokers: Vec<String> = Vec::new();
    for a in list.iter_mut().filter(|a| a.device == id) {
        if a.issued_ms >= now_ms {
            a.overridden = Some(now_ms);
            revokers.push(a.revoker.clone());
        }
    }
    prune_ahead(&mut list, &entries, now_ms);
    if list != old {
        write_ahead(&path, &list).map_err(|e| e.to_string())?;
    }
    write_entries(file, &entries).map_err(|e| e.to_string())?;
    // ADR-0086 step 2: the mark beside the file (never on its lines: an older program skips a line with a word it does not know, and
    // a put-back after a failed update must not cost a device's trust). Written after the trust, under the same lock.
    set_owner(file, id, key, owner).map_err(|e| e.to_string())?;
    revokers.sort();
    revokers.dedup();
    Ok(revokers)
}

/// Why [`untrust`] changed nothing. The command line says each in its own words (`locales/<lang>/cli.ftl`); this type holds no
/// sentence meant for a person.
#[derive(Debug)]
pub enum UntrustError {
    /// The device id has a character a device id never has.
    BadId,
    /// A trust file of this machine cannot be read whole, so nothing was rewritten (t-10555). `file` is its name, never its path.
    FileUnreadable { file: String },
    /// Any other failure (the lock, a full disk), as the system words it.
    Failed(String),
}

impl std::fmt::Display for UntrustError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadId => f.write_str("bad device id"),
            Self::FileUnreadable { file } => write!(f, "{file} cannot be read whole"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for UntrustError {}

fn untrust_failed(e: std::io::Error) -> UntrustError {
    match e.get_ref().and_then(|r| r.downcast_ref::<Unreadable>()) {
        Some(u) => UntrustError::FileUnreadable {
            file: u.file.clone(),
        },
        None => UntrustError::Failed(e.to_string()),
    }
}

/// The owner on the machine stops trusting `id` (`agora node untrust`): removed with every device it endorsed, and remembered as
/// revoked now so the hub cannot bring it back with an endorsement it carried before. `Ok(false)`: it was not trusted (it is remembered
/// as revoked all the same).
pub fn untrust(file: &Path, id: &str, now_ms: u64) -> Result<bool, UntrustError> {
    if !valid_device_id(id) {
        return Err(UntrustError::BadId);
    }
    let _lock = FileLock::take(file).map_err(untrust_failed)?;
    read_text_for_write(file).map_err(untrust_failed)?;
    read_text_for_write(&owners_path(file)).map_err(untrust_failed)?;
    let (entries, _) = read_entries(file);
    let was = entries.iter().any(|e| e.id == id);
    // Remembered before it is removed (as `revoke` does): a failure in between never leaves it gone but not remembered, which an
    // older endorsement the hub sends again would undo.
    remember_revocation(&file.with_file_name(REVOCATIONS_FILE), id, now_ms, now_ms)
        .map_err(untrust_failed)?;
    if was {
        write_entries(file, &without(&entries, id)).map_err(untrust_failed)?;
    }
    // ADR-0086 step 2: its owner mark goes with it.
    set_owner(file, id, &[], false).map_err(untrust_failed)?;
    audit(
        &file.with_file_name(AUDIT_FILE),
        now_ms,
        "untrust",
        id,
        "owner",
        "ok",
    );
    Ok(was)
}

/// A revocation that applies: the device is removed and its owner mark goes with it (ADR-0086 step 2, same as `untrust`). `clear_mark`
/// is the mark's removal, a parameter so a test can make it fail. The caller holds the file's lock.
fn apply_revocation(
    file: &Path,
    id: &str,
    entries: &[Entry],
    clear_mark: impl FnOnce(&Path, &str) -> std::io::Result<()>,
) -> std::io::Result<()> {
    read_text_for_write(&owners_path(file))?;
    // The mark first: a failure here leaves the device listed, so a retry finds it and clears the mark again. Removed first, a retry
    // would see no device, skip the cleanup, and a later endorsement of the same id would come back as an owner's.
    clear_mark(file, id)?;
    write_entries(file, &without(entries, id))
}

fn read_revocations(path: &Path) -> std::io::Result<Vec<(String, u64)>> {
    Ok(read_revocations_whole(path)?.0)
}

/// The revocations (device id, revoked at) and, apart, the non-blank lines that are none (kept when the file is rewritten, t-10553).
type RevocationsWhole = (Vec<(String, u64)>, Vec<String>);

/// The revocations file read whole, as [`RevocationsWhole`].
fn read_revocations_whole(path: &Path) -> std::io::Result<RevocationsWhole> {
    Ok(split_rows(&read_text_for_write(path)?, parse_revocation))
}

fn parse_revocation(l: &str) -> Option<(String, u64)> {
    let (id, at) = l.trim().split_once(' ')?;
    valid_device_id(id).then_some(())?;
    Some((id.to_string(), at.trim().parse().ok()?))
}

fn write_revocations(path: &Path, list: &[(String, u64)], kept: &[String]) -> std::io::Result<()> {
    let mut text: String = list.iter().map(|(id, at)| format!("{id} {at}\n")).collect();
    text.push_str(&kept_lines(path, kept));
    agora_platform::write_private(path, text.as_bytes())
}

/// Keeps the latest revocation time of `id`, and keeps the list bounded: records older than 400 days go (every endorsement signed
/// before them has expired, so forgetting them cannot bring a device back), then, beyond [`MAX_REVOCATIONS`], the oldest of those older
/// than any endorsement can last.
fn remember_revocation(path: &Path, id: &str, at_ms: u64, now_ms: u64) -> std::io::Result<()> {
    let (mut list, kept) = read_revocations_whole(path)?;
    let latest = list
        .iter()
        .filter(|(d, _)| d == id)
        .map(|(_, a)| *a)
        .max()
        .unwrap_or(0)
        .max(at_ms);
    list.retain(|(d, a)| d != id && a.saturating_add(REVOCATION_KEPT_MS) >= now_ms);
    list.push((id.to_string(), latest));
    if list.len() > MAX_REVOCATIONS {
        list.sort_by_key(|(_, a)| *a);
        let old = now_ms.saturating_sub(MAX_ENDORSEMENT_MS + SKEW_MS);
        let over = list.len() - MAX_REVOCATIONS;
        let mut dropped = 0;
        list.retain(|(_, a)| {
            if dropped < over && *a < old {
                dropped += 1;
                false
            } else {
                true
            }
        });
    }
    write_revocations(path, &list, &kept)
}

/// One line of [`REVOCATIONS_AHEAD_FILE`]: a revocation identified by the fields its revoker signed (never by its signature, which can be
/// made into another valid one without the key), and the `since` of the owner's confirmation that overrode it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ahead {
    device: String,
    revoker: String,
    issued_ms: u64,
    overridden: Option<u64>,
}

impl Ahead {
    fn is(&self, r: &DeviceRevocation) -> bool {
        self.device == r.device_id
            && self.revoker == r.revoker_device_id
            && self.issued_ms == r.issued_at_ms
    }
}

/// The lines of [`REVOCATIONS_AHEAD_FILE`]; a missing file is empty, and a line that does not parse is skipped (it then overrides
/// nothing: a replay of that revocation is judged by its date, as before ADR-0081).
fn read_ahead(path: &Path) -> Vec<Ahead> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let (device, revoker, issued) = (w.next()?, w.next()?, w.next()?);
            (valid_device_id(device) && valid_device_id(revoker)).then_some(())?;
            let overridden = match w.next() {
                None => None,
                Some(o) => Some(o.strip_prefix("overridden=")?.parse().ok()?),
            };
            w.next().is_none().then_some(())?;
            Some(Ahead {
                device: device.to_string(),
                revoker: revoker.to_string(),
                issued_ms: issued.parse().ok()?,
                overridden,
            })
        })
        .collect()
}

fn write_ahead(path: &Path, list: &[Ahead]) -> std::io::Result<()> {
    let text: String = list
        .iter()
        .map(|a| match a.overridden {
            Some(s) => format!(
                "{} {} {} overridden={s}\n",
                a.device, a.revoker, a.issued_ms
            ),
            None => format!("{} {} {}\n", a.device, a.revoker, a.issued_ms),
        })
        .collect();
    agora_platform::write_private(path, text.as_bytes())
}

/// Drops what can no longer matter: a line not overridden once the clock passed its date (a confirmation made from now on begins after
/// it, so the `since` rule handles it), and an overridden one once its device's trusted line no longer has that `since` (untrusted,
/// revoked, replaced, or confirmed again; also a stale line left by an older node). Then at most [`MAX_REVOCATIONS`], the earliest-dated
/// dropped first (fails closed: that revocation sent again may remove the device, as before ADR-0081).
fn prune_ahead(list: &mut Vec<Ahead>, entries: &[Entry], now_ms: u64) {
    list.retain(|a| match a.overridden {
        None => a.issued_ms >= now_ms,
        Some(s) => entries
            .iter()
            .any(|e| e.id == a.device && e.since == Some(s)),
    });
    if list.len() > MAX_REVOCATIONS {
        list.sort_by_key(|a| a.issued_ms);
        let over = list.len() - MAX_REVOCATIONS;
        list.drain(..over);
    }
}

/// One line of the machine's own record (best effort: a full disk must not stop a revocation). Every value is passed through
/// [`logged`], so nothing a hub sends can add a line.
pub(crate) fn audit(path: &Path, now_ms: u64, action: &str, device: &str, by: &str, outcome: &str) {
    let _ = audit_checked(path, now_ms, action, device, by, outcome);
}

/// [`audit`], saying whether the line was written whole: for a change that may happen only together with its line (ADR-0067
/// Amendment B, a way in turned on from the window).
pub(crate) fn audit_checked(
    path: &Path,
    now_ms: u64,
    action: &str,
    device: &str,
    by: &str,
    outcome: &str,
) -> std::io::Result<()> {
    use std::io::Write;
    let line = format!(
        "{now_ms} {action} {} by={} {}\n",
        logged(device),
        logged(by),
        logged(outcome)
    );
    // How the file is made the user's only differs per OS and lives in agora-platform. The log only: never the terminal of whoever
    // ran the command (`agora node untrust` says what happened in words of its own).
    let mut f = agora_platform::open_append_owner_created(path)?;
    f.write_all(line.as_bytes())?;
    f.flush()
}

fn field(out: &mut Vec<u8>, x: &[u8]) {
    out.extend_from_slice(x.len().to_string().as_bytes());
    out.push(b':');
    out.extend_from_slice(x);
}

/// The exact bytes an endorser signs (docs/specs/protocol.md "Devices"; vectors in `schema/fixtures/signing/device-trust-v1.json`).
pub fn endorse_message(e: &DeviceEndorsement) -> Vec<u8> {
    let mut m = b"agora-device-endorse-v1\0".to_vec();
    field(&mut m, e.device_id.as_bytes());
    field(&mut m, hex(&e.public_key).as_bytes());
    field(&mut m, e.name.as_bytes());
    field(&mut m, e.nodes.len().to_string().as_bytes());
    for n in &e.nodes {
        field(&mut m, n.as_bytes());
    }
    field(&mut m, e.issued_at_ms.to_string().as_bytes());
    field(&mut m, e.expires_at_ms.to_string().as_bytes());
    field(&mut m, e.endorser_device_id.as_bytes());
    m
}

/// The exact bytes a revoker signs.
pub fn revoke_message(r: &DeviceRevocation) -> Vec<u8> {
    let mut m = b"agora-device-revoke-v1\0".to_vec();
    field(&mut m, r.device_id.as_bytes());
    field(&mut m, r.issued_at_ms.to_string().as_bytes());
    field(&mut m, r.revoker_device_id.as_bytes());
    m
}

/// The exact bytes a device signs to register itself (its proof of possession).
pub fn register_message(
    device_id: &str,
    name: &str,
    public_key: &[u8],
    signed_at_ms: u64,
) -> Vec<u8> {
    let mut m = b"agora-device-register-v1\0".to_vec();
    field(&mut m, device_id.as_bytes());
    field(&mut m, name.as_bytes());
    field(&mut m, hex(public_key).as_bytes());
    field(&mut m, signed_at_ms.to_string().as_bytes());
    m
}

/// Did the holder of the device's key register it as listed (id, name, key)? A device the hub lists without that proof is not
/// offered: the hub cannot make one up for a key nobody holds.
pub fn registration_verifies(d: &DeviceInfo) -> bool {
    valid_key(&d.public_key)
        && verifies(
            &d.public_key,
            &register_message(&d.device_id, &d.name, &d.public_key, d.signed_at_ms),
            &d.registration_signature,
        )
}

/// What people compare: the first 12 bytes (96 bits) of the SHA-256 of the key, lowercase hex in groups of 4 digits joined by `-`.
/// Always computed here from the key bytes, never taken from the hub.
pub fn fingerprint(public_key: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, public_key);
    digest
        .as_ref()
        .get(..12)
        .unwrap_or_default()
        .chunks(2)
        .map(hex)
        .collect::<Vec<_>>()
        .join("-")
}

/// A fingerprint as someone typed it: hex digits only, lowercased (`F947 3CB5…`, `f947:3cb5…` and `f947-3cb5-…` are the same). Only the
/// whole fingerprint (24 digits) matches a device.
pub fn normalize_fingerprint(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_hexdigit)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub(crate) fn verifies(key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    ring::signature::UnparsedPublicKey::new(&ring::signature::ECDSA_P256_SHA256_FIXED, key)
        .verify(message, signature)
        .is_ok()
}

/// What a verified revocation did here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Revoked {
    /// The device was trusted from before it was signed, and is not any more.
    Applied,
    /// Remembered; nothing trusted here began at or before it.
    Remembered,
    /// The owner trusted the device again on the machine after this machine received it (ADR-0081).
    Overridden,
}

/// What an endorsement did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endorsed {
    /// The device is trusted here from now on (until the returned expiry).
    Trusted(u64),
    /// It was trusted already; its expiry is now this (or it has none: confirmed on the machine).
    Already(Option<u64>),
}

/// The node's side of ADR-0061: verifies what the hub carries and keeps the trusted-devices file.
pub struct DeviceTrust {
    node_id: String,
    file: PathBuf,
    /// One change at a time from this process (other processes wait on the lock file).
    lock: Mutex<()>,
    /// The node policy's `device.<id>.projects` lines (ADR-0049).
    policy: Mutex<std::collections::BTreeMap<String, std::collections::BTreeSet<String>>>,
}

impl DeviceTrust {
    /// `file` is the trusted-devices file; the revocations and the record live beside it.
    pub fn new(node_id: &str, file: &Path) -> Self {
        Self {
            node_id: node_id.to_string(),
            file: file.to_path_buf(),
            lock: Mutex::new(()),
            policy: Mutex::new(std::collections::BTreeMap::new()),
        }
    }

    /// The node policy's per-device project limits (ADR-0049), which endorsements and revocations respect.
    pub fn set_policy_limits(
        &self,
        limits: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
    ) {
        *self.policy.lock().unwrap_or_else(|p| p.into_inner()) = limits;
    }

    /// What `id` may act in here: the policy file's line for it, else what it inherited from a limited endorser; `None`: anything.
    fn limits_of(&self, entries: &[Entry], id: &str) -> Option<std::collections::BTreeSet<String>> {
        let policy = self
            .policy
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        effective_limit(entries, &policy, id)
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    fn revocations(&self) -> PathBuf {
        self.file.with_file_name(REVOCATIONS_FILE)
    }

    fn record(&self, now_ms: u64, action: &str, device: &str, by: &str, outcome: &str) {
        audit(
            &self.file.with_file_name(AUDIT_FILE),
            now_ms,
            action,
            device,
            by,
            outcome,
        );
    }

    /// The devices trusted now, sorted: what `NodeTrustedDevices` reports.
    pub fn trusted_ids(&self, now_ms: u64) -> Vec<String> {
        let (entries, _) = read_entries(&self.file);
        let mut ids: Vec<String> = entries
            .iter()
            .filter(|e| alive(&entries, e, now_ms))
            .map(|e| e.id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// A trusted device that verifies `message`, or the error that says why not.
    fn signer(
        &self,
        entries: &[Entry],
        signer: &str,
        subject: &str,
        message: &[u8],
        signature: &[u8],
        now_ms: u64,
    ) -> Result<Entry, Error> {
        let Some(e) = entries
            .iter()
            .find(|e| e.id == signer && alive(entries, e, now_ms))
        else {
            return Err(Error::new(ErrorCode::DeviceUntrusted)
                .with("device_id", signer)
                .with("node_id", self.node_id.as_str()));
        };
        if !verifies(&e.key, message, signature) {
            return Err(Error::new(ErrorCode::DeviceSignatureInvalid).with("device_id", subject));
        }
        Ok(e.clone())
    }

    /// A trust file that cannot be read whole is named (`device.trust_file_unreadable`); any other failure (the lock, a full disk) is
    /// `internal`.
    fn io(&self, e: std::io::Error) -> Error {
        match e.get_ref().and_then(|r| r.downcast_ref::<Unreadable>()) {
            Some(u) => Error::new(ErrorCode::DeviceTrustFileUnreadable)
                .with("node_id", self.node_id.as_str())
                .with("file", u.file.as_str()),
            None => Error::new(ErrorCode::Internal).with("incident_id", "trusted-devices"),
        }
    }

    /// ADR-0086 step 2: the key of `id` when it may sign a hub record now: trusted here and alive, one of the owner's own devices (marked
    /// in [`OWNERS_FILE`] with the key it is trusted with), not limited to some projects (by an endorser or the policy file), within the endorsement depth an endorser may
    /// have, and never revoked here (whatever a record says about when it was signed: a revoked device could backdate one). `Err`
    /// says which: `unknown`, `not_owner`, `limited`, `depth` or `revoked`.
    /// A revocations file that cannot be read whole: `trust_file_unreadable` (t-11955; [`Self::owner_signer_checked`] says more).
    pub fn owner_signer(&self, id: &str, now_ms: u64) -> Result<Vec<u8>, &'static str> {
        self.owner_signer_checked(id, now_ms).map_err(|r| match r {
            OwnerSignerRefusal::Refused(why) => why,
            OwnerSignerRefusal::TrustFileUnreadable { .. } => "trust_file_unreadable",
        })
    }

    /// [`Self::owner_signer`], saying apart (t-11955) a device that could sign as far as the trusted devices go but whose revocation
    /// cannot be known, since the revocations file cannot be read whole: refused all the same, with its key (so a caller checks a
    /// signature before it names the file, agent-249's M1) and the answer that names the file.
    pub fn owner_signer_checked(
        &self,
        id: &str,
        now_ms: u64,
    ) -> Result<Vec<u8>, OwnerSignerRefusal> {
        let _g = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let (entries, _) = read_entries(&self.file);
        let revocations = read_revocations(&self.revocations());
        if let Ok(list) = &revocations {
            if list.iter().any(|(d, _)| d == id) {
                return Err(OwnerSignerRefusal::Refused("revoked"));
            }
        }
        let Some(e) = entries
            .iter()
            .find(|e| e.id == id && alive(&entries, e, now_ms))
        else {
            return Err(OwnerSignerRefusal::Refused("unknown"));
        };
        self.owner_eligibility(&entries, e)
            .map_err(OwnerSignerRefusal::Refused)?;
        match revocations {
            Ok(_) => Ok(e.key.clone()),
            Err(err) => Err(match self.owner_refusal(err) {
                OwnerRefusal::TrustFileUnreadable(error) => {
                    OwnerSignerRefusal::TrustFileUnreadable {
                        key: e.key.clone(),
                        file: REVOCATIONS_FILE.to_string(),
                        error,
                    }
                }
                OwnerRefusal::Code(_) => OwnerSignerRefusal::Refused("revoked"),
            }),
        }
    }

    fn owner_eligibility(&self, entries: &[Entry], entry: &Entry) -> Result<(), &'static str> {
        if !is_owner(&self.file, entry) {
            return Err("not_owner");
        }
        if self.limits_of(entries, &entry.id).is_some() {
            return Err("limited");
        }
        if depth(entries, entry).is_none_or(|d| d >= MAX_DEPTH) {
            return Err("depth");
        }
        Ok(())
    }

    /// Verifies an owner action against one trust snapshot. Only an authenticated,
    /// currently trusted signer can receive an owner-policy refusal.
    /// t-11955: a signature that verifies, on a machine whose revocations file cannot be read whole, is refused naming that file
    /// ([`OwnerRefusal::TrustFileUnreadable`]); one that does not verify is `approval.signature_invalid` whatever the file holds, so an
    /// asker learns nothing of this machine's files without a valid signature (agent-249's M1).
    pub(crate) fn verify_owner_action(
        &self,
        id: &str,
        message: &[u8],
        signature: &[u8],
        now_ms: u64,
    ) -> Result<(), OwnerRefusal> {
        let _g = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let (entries, _) = read_entries(&self.file);
        let entry = self
            .signer(&entries, id, id, message, signature, now_ms)
            .map_err(|_| OwnerRefusal::Code(ErrorCode::ApprovalSignatureInvalid))?;
        let revocations =
            read_revocations(&self.revocations()).map_err(|e| self.owner_refusal(e))?;
        if revocations.iter().any(|(device, _)| device == id) {
            return Err(OwnerRefusal::Code(ErrorCode::ApprovalSignatureInvalid));
        }
        self.owner_eligibility(&entries, &entry)
            .map_err(|_| OwnerRefusal::Code(ErrorCode::AuthForbidden))
    }

    /// t-11955: a trust file the owner check could not read whole, named as [`Self::io`] names it; any other failure is a refusal of the
    /// signature, as before.
    fn owner_refusal(&self, e: std::io::Error) -> OwnerRefusal {
        if e.get_ref().is_some_and(|r| r.is::<Unreadable>()) {
            OwnerRefusal::TrustFileUnreadable(self.io(e))
        } else {
            OwnerRefusal::Code(ErrorCode::ApprovalSignatureInvalid)
        }
    }

    /// Applies an endorsement the hub carried, after checking everything ADR-0061 asks (docs/specs/protocol.md "Devices").
    pub fn endorse(&self, e: &DeviceEndorsement, now_ms: u64) -> Result<Endorsed, Error> {
        let _g = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let result = self.endorse_locked(e, now_ms);
        let outcome = match &result {
            Ok(Endorsed::Trusted(_)) => "trusted".to_string(),
            Ok(Endorsed::Already(_)) => "already".to_string(),
            Err(err) => err.code.as_str().to_string(),
        };
        self.record(
            now_ms,
            "endorse",
            &e.device_id,
            &e.endorser_device_id,
            &outcome,
        );
        result
    }

    fn endorse_locked(&self, e: &DeviceEndorsement, now_ms: u64) -> Result<Endorsed, Error> {
        let invalid = |f: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", f);
        if !valid_device_id(&e.device_id) {
            return Err(invalid("device_id"));
        }
        if !valid_device_id(&e.endorser_device_id) || e.endorser_device_id == e.device_id {
            return Err(invalid("endorser_device_id"));
        }
        let _lock = FileLock::take(&self.file).map_err(|e| self.io(e))?;
        let (entries, _) = read_entries(&self.file);
        let endorser = self.signer(
            &entries,
            &e.endorser_device_id,
            &e.device_id,
            &endorse_message(e),
            &e.signature,
            now_ms,
        )?;
        // Two endorsements deep at most: a device endorsed by an endorsed device cannot endorse.
        if depth(&entries, &endorser).is_none_or(|d| d >= MAX_DEPTH) {
            return Err(Error::new(ErrorCode::DeviceUntrusted)
                .with("device_id", e.endorser_device_id.as_str())
                .with("node_id", self.node_id.as_str()));
        }
        if !valid_key(&e.public_key) {
            return Err(invalid("public_key"));
        }
        if !e.nodes.is_empty() && !e.nodes.contains(&self.node_id) {
            return Err(Error::new(ErrorCode::DeviceNotInScope)
                .with("device_id", e.device_id.as_str())
                .with("node_id", self.node_id.as_str()));
        }
        // Trust starts no later than now, whatever the signer's clock said: a revocation signed now always wins over it.
        let began = e.issued_at_ms.min(now_ms);
        if now_ms >= e.expires_at_ms
            || e.expires_at_ms <= e.issued_at_ms
            || e.issued_at_ms > now_ms.saturating_add(SKEW_MS)
            || e.expires_at_ms - e.issued_at_ms > MAX_ENDORSEMENT_MS
        {
            return Err(Error::new(ErrorCode::DeviceEndorsementExpired)
                .with("device_id", e.device_id.as_str()));
        }
        let revocations = read_revocations(&self.revocations()).map_err(|e| self.io(e))?;
        if revocations
            .iter()
            .any(|(d, at)| *d == e.device_id && *at >= began)
        {
            return Err(
                Error::new(ErrorCode::DeviceRevoked).with("device_id", e.device_id.as_str())
            );
        }
        // Nor what its endorser signed before the endorser itself was revoked (the hub keeps and replays it), even if the endorser
        // was trusted again since.
        if revocations
            .iter()
            .any(|(d, at)| *d == e.endorser_device_id && *at >= e.issued_at_ms)
        {
            return Err(Error::new(ErrorCode::DeviceRevoked)
                .with("device_id", e.endorser_device_id.as_str()));
        }
        // Never longer than the endorser's own trust here.
        let expires = match effective_expiry(&entries, &endorser) {
            Some(Some(x)) => x.min(e.expires_at_ms),
            _ => e.expires_at_ms,
        };
        // THE RULE for a device already listed here, endorsed (not confirmed on the machine):
        // - its own endorser (`via`) may renew it, also after it ran out, while that endorser's current limit still covers what the
        //   device was given; the device keeps its endorser and limits;
        // - another endorser E may take it over (re-parent it) only if E's current effective limit covers (is a superset of) both
        //   the device's current effective limit and its current endorser's current effective limit: a wider-or-equal holder wins,
        //   a narrower one never displaces a wider one; and only with an endorsement signed at or after the device's trust ran out
        //   (its effective expiry, or its own expiry when its chain is broken), so an older endorsement the hub kept and replays
        //   cannot land later.
        let policy = self
            .policy
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let endorser_limits = effective_limit(&entries, &policy, &e.endorser_device_id);
        let covers =
            |had: &Option<std::collections::BTreeSet<String>>| match (&endorser_limits, had) {
                (None, _) => true,
                (Some(_), None) => false,
                (Some(mine), Some(theirs)) => theirs.is_subset(mine),
            };
        let forbidden = || Error::new(ErrorCode::AuthForbidden).with("action", "device.endorse");
        let current = entries.iter().find(|x| x.id == e.device_id);
        let renewal = match current {
            Some(x) if x.key != e.public_key => {
                return Err(Error::new(ErrorCode::DeviceKeyMismatch)
                    .with("device_id", e.device_id.as_str()));
            }
            Some(x) if x.expires_ms.is_none() => return Ok(Endorsed::Already(None)),
            Some(x) if x.via.as_deref() == Some(e.endorser_device_id.as_str()) => {
                if !covers(&x.projects) {
                    return Err(forbidden());
                }
                if alive(&entries, x, now_ms) && x.expires_ms.is_some_and(|old| old >= expires) {
                    return Ok(Endorsed::Already(x.expires_ms));
                }
                true
            }
            Some(x) => {
                let held_by = x
                    .via
                    .as_ref()
                    .filter(|v| entries.iter().any(|y| y.id == **v))
                    .map(|v| effective_limit(&entries, &policy, v));
                let wider = covers(&effective_limit(&entries, &policy, &x.id))
                    && held_by.as_ref().is_none_or(covers);
                let ran_out = match effective_expiry(&entries, x) {
                    Some(end) => end,
                    None => x.expires_ms,
                };
                // `began` (never later than this node's clock): a signer's clock running ahead cannot reach into the last minutes.
                if !wider || ran_out.is_some_and(|t| began < t) {
                    return Err(forbidden());
                }
                false
            }
            None => false,
        };
        // A project name the trusted-devices file cannot hold (`projects=a,b`): refused, never silently dropped.
        if endorser_limits.as_ref().is_some_and(|p| {
            p.iter()
                .any(|n| n.is_empty() || n.contains(',') || n.chars().any(char::is_whitespace))
        }) {
            return Err(Error::new(ErrorCode::NodePolicyDenied)
                .with("node_id", self.node_id.as_str())
                .with("rule", "device.projects"));
        }
        let entry = match current.filter(|_| renewal) {
            // A renewal keeps who endorsed it and what it may do.
            Some(x) => Entry {
                expires_ms: Some(expires),
                ..x.clone()
            },
            None => Entry {
                id: e.device_id.clone(),
                key: e.public_key.clone(),
                expires_ms: Some(expires),
                via: Some(e.endorser_device_id.clone()),
                since: Some(began),
                // ADR-0049: a limited endorser vouches only within its own projects; the device it endorses carries them.
                projects: endorser_limits,
            },
        };
        let existing = current.filter(|_| renewal);
        let mut all: Vec<Entry> = entries
            .iter()
            .filter(|x| x.id != e.device_id)
            .cloned()
            .collect();
        all.push(entry);
        write_entries(&self.file, &all).map_err(|e| self.io(e))?;
        Ok(match existing {
            Some(_) => Endorsed::Already(Some(expires)),
            None => Endorsed::Trusted(expires),
        })
    }

    /// Applies a revocation the hub carried. `Ok(true)`: the device was trusted here (from before the revocation was signed) and is not
    /// any more, nor is any device it endorsed. `Ok(false)`: remembered, and nothing removed (also when the owner overrode it, ADR-0081).
    pub fn revoke(&self, r: &DeviceRevocation, now_ms: u64) -> Result<bool, Error> {
        let _g = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let result = self.revoke_locked(r, now_ms);
        let outcome = match &result {
            Ok(Revoked::Applied) => "revoked".to_string(),
            Ok(Revoked::Remembered) => "remembered".to_string(),
            Ok(Revoked::Overridden) => "overridden".to_string(),
            Err(err) => err.code.as_str().to_string(),
        };
        self.record(
            now_ms,
            "revoke",
            &r.device_id,
            &r.revoker_device_id,
            &outcome,
        );
        result.map(|done| done == Revoked::Applied)
    }

    fn revoke_locked(&self, r: &DeviceRevocation, now_ms: u64) -> Result<Revoked, Error> {
        let invalid = |f: &str| Error::new(ErrorCode::ProtocolInvalidMessage).with("field", f);
        if !valid_device_id(&r.device_id) {
            return Err(invalid("device_id"));
        }
        if !valid_device_id(&r.revoker_device_id) {
            return Err(invalid("revoker_device_id"));
        }
        // A revocation dated ahead of this clock would outlive every bound on what is remembered.
        if r.issued_at_ms > now_ms.saturating_add(SKEW_MS) {
            return Err(invalid("issued_at_ms"));
        }
        let _lock = FileLock::take(&self.file).map_err(|e| self.io(e))?;
        let (entries, _) = read_entries(&self.file);
        self.signer(
            &entries,
            &r.revoker_device_id,
            &r.device_id,
            &revoke_message(r),
            &r.signature,
            now_ms,
        )?;
        // ADR-0049: a limited device removes only itself or a device limited to projects it has too (never the owner's).
        if r.device_id != r.revoker_device_id {
            if let Some(mine) = self.limits_of(&entries, &r.revoker_device_id) {
                let within = entries.iter().any(|e| e.id == r.device_id)
                    && self
                        .limits_of(&entries, &r.device_id)
                        .is_some_and(|theirs| theirs.is_subset(&mine));
                if !within {
                    return Err(
                        Error::new(ErrorCode::AuthForbidden).with("action", "device.revoke")
                    );
                }
            }
        }
        remember_revocation(&self.revocations(), &r.device_id, r.issued_at_ms, now_ms)
            .map_err(|e| self.io(e))?;
        // ADR-0081: one dated ahead of this clock is kept by what its revoker signed; a confirmation by the owner made after it arrived
        // can begin before its date, and overrides it. Best effort: a line not written only means that confirmation cannot override it
        // (fails closed, as before).
        let path = self.file.with_file_name(REVOCATIONS_AHEAD_FILE);
        let old = read_ahead(&path);
        let mut ahead = old.clone();
        prune_ahead(&mut ahead, &entries, now_ms);
        let overridden = ahead.iter().any(|a| a.is(r) && a.overridden.is_some());
        if r.issued_at_ms >= now_ms && !ahead.iter().any(|a| a.is(r)) {
            ahead.push(Ahead {
                device: r.device_id.clone(),
                revoker: r.revoker_device_id.clone(),
                issued_ms: r.issued_at_ms,
                overridden: None,
            });
            prune_ahead(&mut ahead, &entries, now_ms);
        }
        if ahead != old {
            let _ = write_ahead(&path, &ahead);
        }
        if overridden {
            return Ok(Revoked::Overridden);
        }
        // Only trust that began at or before the revocation was signed: one the hub sends again later cannot undo a newer decision.
        let applies = entries
            .iter()
            .any(|e| e.id == r.device_id && e.since.unwrap_or(0) <= r.issued_at_ms);
        if applies {
            apply_revocation(&self.file, &r.device_id, &entries, |file, id| {
                set_owner(file, id, &[], false)
            })
            .map_err(|e| self.io(e))?;
            return Ok(Revoked::Applied);
        }
        Ok(Revoked::Remembered)
    }

    /// A device endorsed here was used (its signature verified): its trust runs 90 days from now, never past its endorser's own.
    /// Written at most once a day per device; a device confirmed on the machine has no end and is left alone.
    pub fn renew(&self, device_id: &str, now_ms: u64) {
        let _g = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let Ok(_lock) = FileLock::take(&self.file) else {
            return;
        };
        let (entries, _) = read_entries(&self.file);
        let Some(e) = entries
            .iter()
            .find(|e| e.id == device_id && alive(&entries, e, now_ms))
        else {
            return;
        };
        let Some(old) = e.expires_ms else { return };
        // Not renewed when its endorser's limits today no longer cover what it was given: it then runs out, and the owner decides.
        if let Some(v) = &e.via {
            let policy = self
                .policy
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            let covered = match (effective_limit(&entries, &policy, v), &e.projects) {
                (None, _) => true,
                (Some(_), None) => false,
                (Some(now), Some(given)) => given.is_subset(&now),
            };
            if !covered {
                return;
            }
        }
        let mut new = now_ms.saturating_add(MAX_ENDORSEMENT_MS);
        if let Some(endorser) = e
            .via
            .as_ref()
            .and_then(|v| entries.iter().find(|x| x.id == *v))
        {
            if let Some(Some(limit)) = effective_expiry(&entries, endorser) {
                new = new.min(limit);
            }
        }
        if new > old.saturating_add(RENEW_STEP_MS) {
            let all: Vec<Entry> = entries
                .iter()
                .map(|x| {
                    let mut x = x.clone();
                    if x.id == device_id {
                        x.expires_ms = Some(new);
                    }
                    x
                })
                .collect();
            let _ = write_entries(&self.file, &all);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};

    const VECTORS: &str = include_str!("../../../schema/fixtures/signing/device-trust-v1.json");
    const DAY: u64 = 24 * 60 * 60 * 1000;

    fn vectors() -> serde_json::Value {
        serde_json::from_str(VECTORS).unwrap()
    }

    fn endorsement_of(c: &serde_json::Value) -> DeviceEndorsement {
        DeviceEndorsement {
            device_id: c["device_id"].as_str().unwrap().into(),
            public_key: from_hex(c["public_key"].as_str().unwrap()).unwrap(),
            name: c["name"].as_str().unwrap().into(),
            nodes: c["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_str().unwrap().to_string())
                .collect(),
            issued_at_ms: c["issued_at_ms"].as_u64().unwrap(),
            expires_at_ms: c["expires_at_ms"].as_u64().unwrap(),
            endorser_device_id: c["endorser_device_id"].as_str().unwrap().into(),
            signature: from_hex(c["signature"].as_str().unwrap()).unwrap(),
        }
    }

    #[test]
    fn the_signed_bytes_and_fingerprints_match_the_shared_vectors() {
        let v = vectors();
        let endorser = from_hex(v["endorser_public_key"].as_str().unwrap()).unwrap();
        for c in v["endorsements"].as_array().unwrap() {
            let e = endorsement_of(c);
            let m = endorse_message(&e);
            assert_eq!(hex(&m), c["hex"].as_str().unwrap(), "{}", c["case"]);
            assert!(verifies(&endorser, &m, &e.signature), "{}", c["case"]);
        }
        for c in v["revocations"].as_array().unwrap() {
            let r = DeviceRevocation {
                device_id: c["device_id"].as_str().unwrap().into(),
                issued_at_ms: c["issued_at_ms"].as_u64().unwrap(),
                revoker_device_id: c["revoker_device_id"].as_str().unwrap().into(),
                signature: from_hex(c["signature"].as_str().unwrap()).unwrap(),
            };
            let m = revoke_message(&r);
            assert_eq!(hex(&m), c["hex"].as_str().unwrap(), "{}", c["case"]);
            assert!(verifies(&endorser, &m, &r.signature));
        }
        for f in v["fingerprints"].as_array().unwrap() {
            let k = from_hex(f["public_key"].as_str().unwrap()).unwrap();
            assert_eq!(fingerprint(&k), f["fingerprint"].as_str().unwrap());
        }
        assert_eq!(
            normalize_fingerprint("3F9A 07c2:11BE-d4e0"),
            "3f9a07c211bed4e0"
        );
    }

    struct Key {
        pair: EcdsaKeyPair,
    }

    impl Key {
        fn new() -> Self {
            let rng = SystemRandom::new();
            let pkcs8 =
                EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
            Key {
                pair: EcdsaKeyPair::from_pkcs8(
                    &ECDSA_P256_SHA256_FIXED_SIGNING,
                    pkcs8.as_ref(),
                    &rng,
                )
                .unwrap(),
            }
        }
        fn public(&self) -> Vec<u8> {
            self.pair.public_key().as_ref().to_vec()
        }
        fn sign(&self, m: &[u8]) -> Vec<u8> {
            self.pair
                .sign(&SystemRandom::new(), m)
                .unwrap()
                .as_ref()
                .to_vec()
        }
        fn endorse(
            &self,
            by: &str,
            device: &str,
            key: &[u8],
            nodes: &[&str],
            issued: u64,
            ttl: u64,
        ) -> DeviceEndorsement {
            let mut e = DeviceEndorsement {
                device_id: device.into(),
                public_key: key.to_vec(),
                name: "New browser".into(),
                nodes: nodes.iter().map(|n| (*n).to_string()).collect(),
                issued_at_ms: issued,
                expires_at_ms: issued + ttl,
                endorser_device_id: by.into(),
                signature: Vec::new(),
            };
            e.signature = self.sign(&endorse_message(&e));
            e
        }
        fn revoke(&self, by: &str, device: &str, issued: u64) -> DeviceRevocation {
            let mut r = DeviceRevocation {
                device_id: device.into(),
                issued_at_ms: issued,
                revoker_device_id: by.into(),
                signature: Vec::new(),
            };
            r.signature = self.sign(&revoke_message(&r));
            r
        }
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("agora-dt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn an_endorsement_counts_only_from_a_trusted_device_for_this_machine_in_time_and_not_revoked() {
        let d = dir("endorse");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (old, new, stranger) = (Key::new(), Key::new(), Key::new());
        confirm(&file, "web-old", &old.public(), true).unwrap();
        let t = DeviceTrust::new("laptop", &file);
        let now = crate::grants::now_ms();
        let code = |r: Result<Endorsed, Error>| r.unwrap_err().code;

        // The hub lists a device and makes up an endorsement for it: signed by no device this machine trusts.
        let forged = stranger.endorse("web-old", "web-new", &new.public(), &[], now, DAY);
        assert_eq!(
            code(t.endorse(&forged, now)),
            ErrorCode::DeviceSignatureInvalid
        );
        let unknown = stranger.endorse("web-x", "web-new", &new.public(), &[], now, DAY);
        assert_eq!(code(t.endorse(&unknown, now)), ErrorCode::DeviceUntrusted);
        // A real endorsement altered on the way (another key swapped in, a machine dropped).
        let mut swapped = old.endorse("web-old", "web-new", &new.public(), &[], now, DAY);
        swapped.public_key = stranger.public();
        assert_eq!(
            code(t.endorse(&swapped, now)),
            ErrorCode::DeviceSignatureInvalid
        );
        let mut widened = old.endorse("web-old", "web-new", &new.public(), &["vps"], now, DAY);
        widened.nodes.clear();
        assert_eq!(
            code(t.endorse(&widened, now)),
            ErrorCode::DeviceSignatureInvalid
        );
        // Signed, but for other machines, expired, too long, or from the future.
        let other = old.endorse("web-old", "web-new", &new.public(), &["vps"], now, DAY);
        assert_eq!(code(t.endorse(&other, now)), ErrorCode::DeviceNotInScope);
        let expired = old.endorse("web-old", "web-new", &new.public(), &[], now - 2 * DAY, DAY);
        assert_eq!(
            code(t.endorse(&expired, now)),
            ErrorCode::DeviceEndorsementExpired
        );
        let long = old.endorse(
            "web-old",
            "web-new",
            &new.public(),
            &[],
            now,
            MAX_ENDORSEMENT_MS + 1,
        );
        assert_eq!(
            code(t.endorse(&long, now)),
            ErrorCode::DeviceEndorsementExpired
        );
        let ahead = old.endorse("web-old", "web-new", &new.public(), &[], now + DAY, DAY);
        assert_eq!(
            code(t.endorse(&ahead, now)),
            ErrorCode::DeviceEndorsementExpired
        );
        assert_eq!(t.trusted_ids(now), ["web-old"], "nothing above added trust");

        // The real one, for this machine among others.
        let good = old.endorse(
            "web-old",
            "web-new",
            &new.public(),
            &["vps", "laptop"],
            now,
            30 * DAY,
        );
        assert_eq!(
            t.endorse(&good, now).unwrap(),
            Endorsed::Trusted(now + 30 * DAY)
        );
        assert_eq!(
            t.endorse(&good, now + 1).unwrap(),
            Endorsed::Already(Some(now + 30 * DAY))
        );
        assert_eq!(t.trusted_ids(now), ["web-new", "web-old"]);
        // It lasts until its expiry, then the machine stops trusting it.
        assert_eq!(t.trusted_ids(now + 30 * DAY), ["web-old"]);
        // A different key under the same id is refused.
        let clash = old.endorse("web-old", "web-new", &stranger.public(), &[], now, DAY);
        assert_eq!(code(t.endorse(&clash, now)), ErrorCode::DeviceKeyMismatch);

        let log = std::fs::read_to_string(d.join(AUDIT_FILE)).unwrap();
        assert!(log.contains("endorse web-new by=web-old trusted"));
        assert!(log.contains("device.signature_invalid"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn an_endorsed_device_lasts_no_longer_than_its_endorser_and_use_renews_it() {
        let d = dir("chain");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (a, b, c) = (Key::new(), Key::new(), Key::new());
        confirm(&file, "a", &a.public(), true).unwrap();
        let t = DeviceTrust::new("laptop", &file);
        let now = crate::grants::now_ms();
        t.endorse(&a.endorse("a", "b", &b.public(), &[], now, 10 * DAY), now)
            .unwrap();
        // b (trusted for 10 days) endorses c for 60: c ends with b.
        assert_eq!(
            t.endorse(&b.endorse("b", "c", &c.public(), &[], now, 60 * DAY), now)
                .unwrap(),
            Endorsed::Trusted(now + 10 * DAY)
        );
        // Using b renews it to 90 days from the use.
        t.renew("b", now + 5 * DAY);
        let b_entry = read_entries(&file)
            .0
            .into_iter()
            .find(|e| e.id == "b")
            .unwrap();
        assert_eq!(b_entry.expires_ms, Some(now + 5 * DAY + MAX_ENDORSEMENT_MS));
        assert_eq!(b_entry.via.as_deref(), Some("a"));
        // A device confirmed on the machine has no end to renew.
        t.renew("a", now);
        assert_eq!(read_entries(&file).0[0].expires_ms, None);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_revocation_narrows_at_once_and_an_older_endorsement_cannot_bring_the_device_back() {
        let d = dir("revoke");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (old, new, stranger) = (Key::new(), Key::new(), Key::new());
        confirm(&file, "web-old", &old.public(), true).unwrap();
        let t = DeviceTrust::new("laptop", &file);
        let now = crate::grants::now_ms();
        let e = old.endorse("web-old", "web-new", &new.public(), &[], now, DAY);
        t.endorse(&e, now).unwrap();
        // A revocation the hub made up does nothing.
        assert_eq!(
            t.revoke(&stranger.revoke("web-old", "web-new", now + 1), now + 1)
                .unwrap_err()
                .code,
            ErrorCode::DeviceSignatureInvalid
        );
        assert!(t.trusted_ids(now + 1).contains(&"web-new".to_string()));
        assert!(t
            .revoke(&old.revoke("web-old", "web-new", now + 2), now + 2)
            .unwrap());
        assert_eq!(t.trusted_ids(now + 2), ["web-old"]);
        // The hub sends the old endorsement again: refused.
        assert_eq!(
            t.endorse(&e, now + 3).unwrap_err().code,
            ErrorCode::DeviceRevoked
        );
        // A new endorsement signed after the revocation is a new decision.
        let again = old.endorse("web-old", "web-new", &new.public(), &[], now + 4, DAY);
        assert!(matches!(
            t.endorse(&again, now + 4),
            Ok(Endorsed::Trusted(_))
        ));
        // The owner untrusts it on the machine: same effect, without the hub.
        assert!(untrust(&file, "web-new", now + 5).unwrap());
        assert_eq!(
            t.endorse(&again, now + 6).unwrap_err().code,
            ErrorCode::DeviceRevoked
        );
        // A revoked revoker can sign nothing more.
        assert!(t
            .revoke(&old.revoke("web-old", "web-old", now + 7), now + 7)
            .unwrap());
        assert_eq!(t.trusted_ids(now + 7), Vec::<String>::new());
        assert_eq!(
            t.revoke(&old.revoke("web-old", "web-new", now + 8), now + 8)
                .unwrap_err()
                .code,
            ErrorCode::DeviceUntrusted
        );
        // Trusting it again on the machine trusts it again (what was remembered stays: ADR-0081).
        confirm(&file, "web-old", &old.public(), true).unwrap();
        assert_eq!(t.trusted_ids(now + 9), ["web-old"]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_file_keeps_its_format_and_unknown_fields_are_never_trusted() {
        let d = dir("format");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let k = Key::new();
        let h = hex(&k.public());
        std::fs::write(
            &file,
            format!(
                "# mine\nphone {h}\nweb-1 {h} expires=5 via=phone\nweb-2 {h} expire=5\nweb-3 {h} expires=x\nweb-4 {h} expires=1 expires=2\n"
            ),
        )
        .unwrap();
        let (entries, skipped) = read_entries(&file);
        assert_eq!(skipped, 3, "a typo in a field never widens trust");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].expires_ms, Some(5));
        // Changing one device keeps every other line (and the comment) as it was, owner-only.
        confirm(&file, "web-9", &k.public(), true).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("# mine\nphone "));
        assert!(text
            .lines()
            .last()
            .unwrap()
            .starts_with(&format!("web-9 {h} since=")));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_audit_log_keeps_every_line() {
        let d = dir("audit-private");
        let log = d.join(AUDIT_FILE);
        audit(&log, 1, "untrust", "web-1", "owner", "done");
        audit(&log, 2, "endorse", "web-2", "web-1", "refused");
        let text = std::fs::read_to_string(&log).unwrap();
        assert_eq!(text.lines().count(), 2, "{text}");
        assert!(
            text.starts_with("1 untrust web-1 by=owner done\n"),
            "{text}"
        );
        // That the file is the user's only is agora-platform's test (`open_append_owner_created`).
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_revocation_sent_again_never_undoes_a_newer_trust() {
        // Review finding 2: the hub resends every revocation on each reconnect.
        let d = dir("replay");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (old, new) = (Key::new(), Key::new());
        confirm(&file, "web-old", &old.public(), true).unwrap();
        let t = DeviceTrust::new("laptop", &file);
        let now = crate::grants::now_ms();
        t.endorse(
            &old.endorse("web-old", "web-new", &new.public(), &[], now, DAY),
            now,
        )
        .unwrap();
        let revocation = old.revoke("web-old", "web-new", now + 2);
        assert!(t.revoke(&revocation, now + 2).unwrap());
        // A newer endorsement (signed after the revocation) trusts it again...
        let again = old.endorse("web-old", "web-new", &new.public(), &[], now + 4, DAY);
        assert!(matches!(
            t.endorse(&again, now + 4),
            Ok(Endorsed::Trusted(_))
        ));
        // ...and the old revocation sent again keeps it.
        assert!(!t.revoke(&revocation, now + 5).unwrap());
        assert!(t.trusted_ids(now + 5).contains(&"web-new".to_string()));
        // The same after the owner confirms it on the machine. Both revocations here date from the
        // endorsement's instant: older than whatever the owner's confirmation records (the sleep above
        // guarantees the wall clock has moved at least 5 ms past `now`, so since >= now + 5 > now + 4),
        // so a replay can never undo the newer decision, on any clock.
        assert!(t
            .revoke(&old.revoke("web-old", "web-new", now + 4), now + 4)
            .unwrap());
        // The confirmation takes the real clock: it must come after the revocation signed at `now + 6`, or that revocation is the
        // newer fact and wins (a fixed 5 ms sleep left that to chance: the test failed about one run in two on a fast machine).
        while crate::grants::now_ms() <= now + 6 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        confirm(&file, "web-new", &new.public(), true).unwrap();
        assert!(!t
            .revoke(
                &old.revoke("web-old", "web-new", now + 4),
                crate::grants::now_ms()
            )
            .unwrap());
        assert!(t
            .trusted_ids(crate::grants::now_ms())
            .contains(&"web-new".to_string()));
        let _ = std::fs::remove_dir_all(d);
    }

    const MIN: u64 = 60 * 1000;

    /// web-old confirmed at `now - 2`, web-two at `now - 1`, web-new endorsed by web-old at `now`.
    fn three(name: &str) -> (PathBuf, PathBuf, [Key; 3], DeviceTrust, u64) {
        let d = dir(name);
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let keys = [Key::new(), Key::new(), Key::new()];
        let now = crate::grants::now_ms();
        confirm_at(&file, "web-old", &keys[0].public(), true, now - 2).unwrap();
        confirm_at(&file, "web-two", &keys[1].public(), true, now - 1).unwrap();
        let t = DeviceTrust::new("laptop", &file);
        t.endorse(
            &keys[0].endorse("web-old", "web-new", &keys[2].public(), &[], now, DAY),
            now,
        )
        .unwrap();
        (d, file, keys, t, now)
    }

    #[test]
    fn a_revocation_dated_ahead_sent_again_does_not_undo_the_owners_re_trust() {
        // Audit F220, ADR-0081: a revoker whose clock runs 4 minutes fast; the owner trusts the device again on the machine a minute
        // later (before the revocation's date); the hub sends the revocation again.
        let (d, file, [old, _, new], t, now) = three("ahead-replay");
        let r = old.revoke("web-old", "web-new", now + 4 * MIN);
        assert!(t.revoke(&r, now).unwrap());
        assert_eq!(
            confirm_at(&file, "web-new", &new.public(), true, now + MIN).unwrap(),
            ["web-old"]
        );
        assert!(!t.revoke(&r, now + 2 * MIN).unwrap(), "the replay");
        assert!(!t.revoke(&r, now + 5 * MIN).unwrap(), "also after its date");
        // The same decision under another signature (ES256 signatures differ each time, and can be changed without the key).
        let resigned = old.revoke("web-old", "web-new", now + 4 * MIN);
        assert_ne!(resigned.signature, r.signature);
        assert!(!t.revoke(&resigned, now + 5 * MIN).unwrap());
        assert!(t
            .trusted_ids(now + 5 * MIN)
            .contains(&"web-new".to_string()));
        let log = std::fs::read_to_string(d.join(AUDIT_FILE)).unwrap();
        assert!(
            log.contains("revoke web-new by=web-old overridden"),
            "{log}"
        );
        // A restart reads it back from the files.
        let again = DeviceTrust::new("laptop", &file);
        assert!(!again.revoke(&r, now + 6 * MIN).unwrap());
        // A new revocation by the same device, signed after the re-trust, applies.
        let newer = old.revoke("web-old", "web-new", now + 4 * MIN + 1);
        assert!(again.revoke(&newer, now + 6 * MIN).unwrap());
        assert!(!again
            .trusted_ids(now + 6 * MIN)
            .contains(&"web-new".to_string()));
        // Once the device is gone, so is the override.
        let _ = again.revoke(&old.revoke("web-old", "x", now), now + 6 * MIN);
        assert!(read_ahead(&d.join(REVOCATIONS_AHEAD_FILE))
            .iter()
            .all(|a| a.overridden.is_none()));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_re_trust_overrides_only_the_revocations_the_machine_had_received() {
        let (d, file, [old, two, new], t, now) = three("ahead-only-seen");
        let r = old.revoke("web-old", "web-new", now + 4 * MIN);
        assert!(t.revoke(&r, now).unwrap());
        confirm_at(&file, "web-new", &new.public(), true, now + MIN).unwrap();
        // Another device revokes it at the same instant: another decision.
        assert!(t
            .revoke(
                &two.revoke("web-two", "web-new", now + 4 * MIN),
                now + 2 * MIN
            )
            .unwrap());
        // The owner trusts it again: both received revocations are overridden.
        assert_eq!(
            confirm_at(&file, "web-new", &new.public(), true, now + 3 * MIN).unwrap(),
            ["web-old", "web-two"]
        );
        // One signed before that re-trust that reaches the machine only after it (it was offline): the owner did not override it.
        let unseen = old.revoke("web-old", "web-new", now + 3 * MIN + 30_000);
        assert!(t.revoke(&unseen, now + 3 * MIN + 1).unwrap());
        // Confirming again recomputes from the new start: what is dated before it is the date rule's, and overrides nothing.
        assert!(
            confirm_at(&file, "web-new", &new.public(), true, now + 4 * MIN + 1)
                .unwrap()
                .is_empty()
        );
        assert!(!t.revoke(&unseen, now + 4 * MIN + 2).unwrap());
        assert!(!t.revoke(&r, now + 4 * MIN + 2).unwrap());
        assert!(read_ahead(&d.join(REVOCATIONS_AHEAD_FILE)).is_empty());
        assert!(t
            .trusted_ids(now + 4 * MIN + 2)
            .contains(&"web-new".to_string()));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn revocations_dated_ahead_are_bounded_expire_and_old_or_stale_lines_override_nothing() {
        let (d, file, [old, _, new], t, now) = three("ahead-bounds");
        let path = d.join(REVOCATIONS_AHEAD_FILE);
        // Expiry: a line nobody overrode goes once the clock passes its date.
        assert!(!t
            .revoke(&old.revoke("web-old", "x", now + 1000), now)
            .unwrap());
        assert_eq!(read_ahead(&path).len(), 1);
        let _ = t.revoke(&old.revoke("web-old", "y", now), now + 2000);
        assert!(read_ahead(&path).is_empty());
        // Full: the earliest-dated goes first, and that replay may remove the device again (fails closed).
        let r = old.revoke("web-old", "web-new", now + 4 * MIN);
        assert!(t.revoke(&r, now).unwrap());
        for i in 0..MAX_REVOCATIONS as u64 {
            let filler = old.revoke("web-old", &format!("gone-{i}"), now + 4 * MIN + 1 + i);
            assert!(!t.revoke(&filler, now).unwrap());
        }
        assert_eq!(read_ahead(&path).len(), MAX_REVOCATIONS);
        assert!(confirm_at(&file, "web-new", &new.public(), true, now + MIN)
            .unwrap()
            .is_empty());
        assert!(t.revoke(&r, now + 2 * MIN).unwrap());
        // Stale (a downgrade and upgrade) and unreadable lines override nothing, and are dropped.
        confirm_at(&file, "web-new", &new.public(), true, now + 2 * MIN).unwrap();
        let at = now + 4 * MIN;
        std::fs::write(
            &path,
            format!(
                "web-new web-old {at} overridden=1\nweb-new web-old {at} overridden=x\nbad/id web-old {at}\nweb-new web-old {at} overridden={} extra\n",
                now + 2 * MIN
            ),
        )
        .unwrap();
        assert!(t.revoke(&r, now + 3 * MIN).unwrap());
        assert!(read_ahead(&path).iter().all(|a| a.overridden.is_none()));
        assert!(!std::fs::read_to_string(&path).unwrap().contains("bad/id"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_device_trusted_again_cannot_land_what_it_signed_before_its_revocation() {
        // ADR-0081 point 5 (T21): confirming a device used to forget its revocation, so an endorsement it signed before it was revoked,
        // kept and sent again by the hub, then landed.
        let (d, file, [old, two, _], t, now) = three("ahead-t21");
        let third = Key::new();
        let kept = two.endorse("web-two", "web-third", &third.public(), &[], now, DAY);
        assert!(t
            .revoke(&old.revoke("web-old", "web-two", now + 1), now + 1)
            .unwrap());
        confirm_at(&file, "web-two", &two.public(), true, now + 2).unwrap();
        assert_eq!(
            t.endorse(&kept, now + 3).unwrap_err().code,
            ErrorCode::DeviceRevoked
        );
        assert!(!t.trusted_ids(now + 3).contains(&"web-third".to_string()));
        // What it signs after the re-trust lands.
        let fresh = two.endorse("web-two", "web-third", &third.public(), &[], now + 3, DAY);
        assert!(matches!(
            t.endorse(&fresh, now + 3),
            Ok(Endorsed::Trusted(_))
        ));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn an_untrust_that_cannot_be_remembered_leaves_the_device_as_it_was() {
        // Audit F221: removed first and remembered after, a failure in between let the hub's replayed endorsement bring it back.
        let d = dir("untrust-fails");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (old, new) = (Key::new(), Key::new());
        confirm(&file, "web-old", &old.public(), true).unwrap();
        let t = DeviceTrust::new("laptop", &file);
        let now = crate::grants::now_ms();
        let e = old.endorse("web-old", "web-new", &new.public(), &[], now, DAY);
        t.endorse(&e, now).unwrap();
        // The revocations file cannot be replaced (a directory stands where it is renamed to).
        let blocker = d.join(REVOCATIONS_FILE);
        std::fs::create_dir_all(blocker.join("x")).unwrap();
        assert!(untrust(&file, "web-new", now + 1).is_err());
        assert!(t.trusted_ids(now + 1).contains(&"web-new".to_string()));
        // Once it can be written, the owner's retry removes it for good.
        std::fs::remove_dir_all(&blocker).unwrap();
        assert!(untrust(&file, "web-new", now + 2).unwrap());
        assert_eq!(
            t.endorse(&e, now + 3).unwrap_err().code,
            ErrorCode::DeviceRevoked
        );
        assert_eq!(t.trusted_ids(now + 3), ["web-old"]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn nothing_a_hub_sends_can_add_a_line_to_the_log() {
        // Review finding 3.
        let d = dir("log");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let old = Key::new();
        confirm(&file, "web-old", &old.public(), true).unwrap();
        let t = DeviceTrust::new("laptop", &file);
        let now = crate::grants::now_ms();
        let evil = "x\n2 untrust web-old by=owner ok";
        let e = old.endorse("web-old", evil, &old.public(), &[], now, DAY);
        assert_eq!(
            t.endorse(&e, now).unwrap_err().code,
            ErrorCode::ProtocolInvalidMessage
        );
        let mut e = old.endorse(evil, "web-new", &old.public(), &[], now, DAY);
        e.device_id = "web-new".into();
        assert!(t.endorse(&e, now).is_err());
        let r = old.revoke(evil, "web-new", now);
        assert_eq!(
            t.revoke(&r, now).unwrap_err().code,
            ErrorCode::ProtocolInvalidMessage
        );
        let r = old.revoke("web-old", evil, now);
        assert_eq!(
            t.revoke(&r, now).unwrap_err().code,
            ErrorCode::ProtocolInvalidMessage
        );
        let log = std::fs::read_to_string(d.join(AUDIT_FILE)).unwrap();
        assert_eq!(log.lines().count(), 4, "{log}");
        assert!(log.lines().all(|l| !l.starts_with("2 ")), "{log}");
        assert!(
            log.lines().all(|l| l.split(' ').count() == 5),
            "one record per line: {log}"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn revoking_a_device_removes_what_it_endorsed_and_chains_stay_short() {
        // Review finding 4.
        let d = dir("cascade");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (a, b, c, x) = (Key::new(), Key::new(), Key::new(), Key::new());
        confirm(&file, "a", &a.public(), true).unwrap();
        let t = DeviceTrust::new("laptop", &file);
        let now = crate::grants::now_ms();
        t.endorse(&a.endorse("a", "b", &b.public(), &[], now, 10 * DAY), now)
            .unwrap();
        t.endorse(&b.endorse("b", "c", &c.public(), &[], now, 60 * DAY), now)
            .unwrap();
        // c was endorsed by an endorsed device: it cannot endorse in turn.
        assert_eq!(
            t.endorse(&c.endorse("c", "x", &x.public(), &[], now, DAY), now)
                .unwrap_err()
                .code,
            ErrorCode::DeviceUntrusted
        );
        // Using c does not carry it past b's own trust.
        t.renew("c", now + DAY + 1);
        let c_entry = read_entries(&file)
            .0
            .into_iter()
            .find(|e| e.id == "c")
            .unwrap();
        assert!(c_entry.expires_ms.unwrap() <= now + 10 * DAY, "{c_entry:?}");
        // b stolen: revoking it removes c too.
        assert!(t.revoke(&a.revoke("a", "b", now + 3), now + 3).unwrap());
        assert_eq!(t.trusted_ids(now + 3), ["a"]);
        // The owner untrusting a on the machine removes all it endorsed.
        t.endorse(
            &a.endorse("a", "x", &x.public(), &[], now + 4, DAY),
            now + 4,
        )
        .unwrap();
        assert!(untrust(&file, "a", now + 5).unwrap());
        assert!(t.trusted_ids(now + 5).is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn remembered_revocations_are_bounded_and_forgotten_only_when_harmless() {
        // Review finding 5.
        let d = dir("bounded");
        let path = d.join(REVOCATIONS_FILE);
        let now = crate::grants::now_ms();
        remember_revocation(&path, "ancient", now - REVOCATION_KEPT_MS - 1, now).unwrap();
        for i in 0..MAX_REVOCATIONS + 10 {
            remember_revocation(&path, &format!("old-{i}"), now - 200 * DAY, now).unwrap();
        }
        remember_revocation(&path, "recent", now - DAY, now).unwrap();
        let list = read_revocations(&path).unwrap();
        assert!(list.len() <= MAX_REVOCATIONS, "{}", list.len());
        assert!(!list.iter().any(|(id, _)| id == "ancient"));
        assert!(
            list.iter().any(|(id, _)| id == "recent"),
            "a recent one is never dropped"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_change_waits_for_another_process_holding_the_lock() {
        let d = dir("lock");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let k = Key::new();
        let held = FileLock::take(&file).unwrap();
        let (f2, key) = (file.clone(), k.public());
        let other = std::thread::spawn(move || confirm(&f2, "web-1", &key, true));
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(read_entries(&file).0.is_empty(), "it waited");
        drop(held);
        other.join().unwrap().unwrap();
        assert_eq!(read_entries(&file).0.len(), 1);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn names_from_the_hub_are_shown_without_anything_that_moves_or_hides_text() {
        let evil = "Phone\u{1b}[2K\r\u{1b}[1A  fake · 0000-0000\u{202e}gnp\u{200b}x";
        let s = shown(evil, 40);
        assert!(
            !s.chars()
                .any(|c| c.is_control() || agora_core::text::is_hidden(c)),
            "{s:?}"
        );
        assert_eq!(shown(&"a".repeat(50), 40).chars().count(), 41);
        assert_eq!(shown("Firefox · Linux", 40), "Firefox · Linux");
    }

    #[test]
    fn a_registration_counts_only_with_the_devices_own_signature() {
        let v = vectors();
        for c in v["registrations"].as_array().unwrap() {
            let mut d = DeviceInfo {
                device_id: c["device_id"].as_str().unwrap().into(),
                name: c["name"].as_str().unwrap().into(),
                public_key: from_hex(c["public_key"].as_str().unwrap()).unwrap(),
                signed_at_ms: c["signed_at_ms"].as_u64().unwrap(),
                registration_signature: from_hex(c["signature"].as_str().unwrap()).unwrap(),
                ..Default::default()
            };
            assert_eq!(
                hex(&register_message(
                    &d.device_id,
                    &d.name,
                    &d.public_key,
                    d.signed_at_ms
                )),
                c["hex"].as_str().unwrap()
            );
            assert!(registration_verifies(&d));
            d.name.push('!');
            assert!(!registration_verifies(&d), "a hub cannot rename it");
            d.name.pop();
            d.public_key = Key::new().public();
            assert!(!registration_verifies(&d), "nor put another key under it");
        }
    }

    /// ADR-0086 step 2: each way a device becomes one of the owner's own devices (by hand, or from the hub's list of the owner's devices
    /// with a yes), and each way it cannot sign a hub record: never marked (a device trusted before the mark), another person's, one
    /// endorsed by the owner's device (an endorsement names no person), limited by the policy file, revoked (also when the revocation came
    /// after a record says it was signed), unknown.
    #[test]
    fn only_the_owners_own_devices_may_sign_a_hub_record() {
        let d = dir("owner-signer");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let now = crate::grants::now_ms();
        let keys: Vec<Key> = (0..8).map(|_| Key::new()).collect();
        confirm(&file, "web-mine", &keys[0].public(), true).unwrap();
        confirm(&file, "web-eda", &keys[1].public(), false).unwrap();
        // Trusted before the mark existed: in the file, not in the owners file.
        confirm(&file, "web-old", &keys[2].public(), false).unwrap();
        let t = DeviceTrust::new("laptop", &file);
        assert_eq!(t.owner_signer("web-mine", now), Ok(keys[0].public()));
        assert_eq!(t.owner_signer("web-eda", now), Err("not_owner"));
        assert_eq!(t.owner_signer("web-old", now), Err("not_owner"));
        assert_eq!(t.owner_signer("web-none", now), Err("unknown"));
        // Confirming the same key again with the mark marks it.
        confirm(&file, "web-old", &keys[2].public(), true).unwrap();
        assert_eq!(t.owner_signer("web-old", now), Ok(keys[2].public()));
        // Endorsed by the owner's device or by another person's: never marked by the endorsement.
        let by_mine = keys[0].endorse("web-mine", "web-new", &keys[3].public(), &[], now, DAY);
        t.endorse(&by_mine, now).unwrap();
        assert_eq!(t.owner_signer("web-new", now), Err("not_owner"));
        let by_eda = keys[1].endorse("web-eda", "web-eda2", &keys[4].public(), &[], now, DAY);
        t.endorse(&by_eda, now).unwrap();
        assert_eq!(t.owner_signer("web-eda2", now), Err("not_owner"));
        // Limited by the policy file to some projects.
        t.set_policy_limits([("web-mine".to_string(), ["p".to_string()].into())].into());
        assert_eq!(t.owner_signer("web-mine", now), Err("limited"));
        t.set_policy_limits(Default::default());
        assert_eq!(t.owner_signer("web-mine", now), Ok(keys[0].public()));
        // Revoked: refused whatever a record says about when it was signed, also for a revocation dated after that.
        confirm(&file, "web-rev", &keys[5].public(), true).unwrap();
        let revoked = keys[0].revoke("web-mine", "web-rev", now + 1000);
        t.revoke(&revoked, now).unwrap();
        assert_eq!(t.owner_signer("web-rev", now), Err("revoked"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ADR-0086 step 2, review of 4de32d64c: the mark never changes the trusted-devices lines, so an older program (one that skips a line
    /// with a word it does not know) keeps every device after a put-back or a downgrade; a mark whose device is gone, or whose key
    /// changed, counts for nothing; untrusting a device removes its mark.
    #[test]
    fn the_owner_mark_lives_beside_the_trusted_devices_lines() {
        let d = dir("owner-file");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (a, b, c) = (Key::new(), Key::new(), Key::new());
        confirm(&file, "web-a", &a.public(), true).unwrap();
        confirm(&file, "web-b", &b.public(), true).unwrap();
        // Every line is in the format earlier programs read: `<id> <key> since=<ms>`, nothing else.
        let text = std::fs::read_to_string(&file).unwrap();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            assert!(matches!(parse_line(line), Some(Some(_))), "{line}");
            let words: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(words.len(), 3, "{line}");
            assert!(words[2].starts_with("since="), "{line}");
        }
        let fixture = format!("web-a {} since=1700000000000", hex(&a.public()));
        assert_eq!(
            parse_line(&fixture).flatten().map(|e| (e.id, e.key)),
            Some(("web-a".to_string(), a.public()))
        );
        let owners = std::fs::read_to_string(d.join(OWNERS_FILE)).unwrap();
        assert!(owners.contains(&format!("web-a {}", hex(&a.public()))));
        let entry = |id: &str| {
            read_entries(&file)
                .0
                .into_iter()
                .find(|e| e.id == id)
                .unwrap()
        };
        assert!(is_owner(&file, &entry("web-a")));
        // The key changed (replaced by hand without the mark): the old mark does not carry over.
        confirm_at(&file, "web-b", &c.public(), false, crate::grants::now_ms()).unwrap();
        assert!(!is_owner(&file, &entry("web-b")));
        // A mark left for a key the file no longer trusts under that id counts for nothing.
        std::fs::write(
            d.join(OWNERS_FILE),
            format!("web-a {}\nweb-b {}\n", hex(&a.public()), hex(&b.public())),
        )
        .unwrap();
        assert!(!is_owner(&file, &entry("web-b")));
        // Untrusted: gone from the owners file too.
        untrust(&file, "web-a", crate::grants::now_ms()).unwrap();
        assert!(!std::fs::read_to_string(d.join(OWNERS_FILE))
            .unwrap()
            .contains("web-a"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-13471: a trusted-devices file that cannot be read for a while (no more open files) names nobody then, and everybody again once
    /// it can be, though it did not change: the node looks every two seconds and tells the hub what differs from what it said last.
    #[cfg(unix)]
    #[test]
    fn the_devices_the_hub_is_told_come_back_once_the_file_can_be_read() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("unreadable-for-a-while");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        confirm(&file, "web-1", &Key::new().public(), true).unwrap();
        let trust = DeviceTrust::new("laptop", &file);
        let told = || trust.trusted_ids(crate::grants::now_ms());
        let mode = |m| {
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(m)).unwrap();
        };
        assert_eq!(told(), ["web-1"]);
        mode(0o000);
        let meanwhile = told();
        mode(0o600);
        assert_eq!(meanwhile, Vec::<String>::new());
        assert_eq!(told(), ["web-1"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Review of 36b1fb35a: the trusted-devices file and the owners file are read only as regular files of this machine's own: a link
    /// in their place (to a file that would trust a device and mark it) reads as nothing, never as what it points at.
    #[cfg(unix)]
    #[test]
    fn a_link_in_place_of_a_trust_file_trusts_and_marks_nothing() {
        let d = dir("links");
        let elsewhere = dir("links-target");
        let k = Key::new();
        // A real pair of files elsewhere, which a link would lead to.
        let real = elsewhere.join(crate::approvals::TRUSTED_DEVICES_FILE);
        confirm(&real, "web-1", &k.public(), true).unwrap();
        assert_eq!(read_entries(&real).0.len(), 1);
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        std::os::unix::fs::symlink(&real, &file).unwrap();
        assert!(
            read_entries(&file).0.is_empty(),
            "followed the trusted-devices link"
        );
        // The trusted-devices file is a real one here, the owners file a link.
        std::fs::remove_file(&file).unwrap();
        std::fs::copy(&real, &file).unwrap();
        std::os::unix::fs::symlink(elsewhere.join(OWNERS_FILE), d.join(OWNERS_FILE)).unwrap();
        let entry = read_entries(&file).0.into_iter().next().unwrap();
        assert!(!is_owner(&file, &entry), "followed the owners link");
        assert_eq!(
            DeviceTrust::new("laptop", &file).owner_signer("web-1", crate::grants::now_ms()),
            Err("not_owner")
        );
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&elsewhere);
    }

    /// Review of f3c716f75: a trust file that cannot be read whole (a link, longer than the cap, not text) is never rewritten from
    /// nothing: confirming or untrusting a device fails, and both files stay byte for byte as they were.
    #[cfg(unix)]
    #[test]
    fn a_trust_file_that_cannot_be_read_whole_is_never_rewritten() {
        let k = Key::new();
        type Make = fn(&Path);
        let bad_cases: [(&str, Make); 3] = [
            ("link", |p| {
                let target = p.with_file_name("elsewhere");
                std::fs::write(&target, "web-x 00\n").unwrap();
                std::os::unix::fs::symlink(&target, p).unwrap();
            }),
            ("long", |p| {
                std::fs::write(p, vec![b'#'; (MAX_TRUST_FILE + 1) as usize]).unwrap();
            }),
            ("not-text", |p| {
                std::fs::write(p, b"web-1 \xff\xfe\n").unwrap();
            }),
        ];
        for (name, make) in bad_cases {
            for owners_side in [false, true] {
                let d = dir(&format!("unreadable-{name}-{owners_side}"));
                let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
                confirm(&file, "web-keep", &k.public(), true).unwrap();
                let target = if owners_side {
                    d.join(OWNERS_FILE)
                } else {
                    file.clone()
                };
                std::fs::remove_file(&target).unwrap();
                make(&target);
                let before = (
                    std::fs::read(&file).ok(),
                    std::fs::read(d.join(OWNERS_FILE)).ok(),
                );
                assert!(
                    confirm(&file, "web-new", &Key::new().public(), true).is_err(),
                    "{name} {owners_side}"
                );
                assert!(
                    untrust(&file, "web-keep", crate::grants::now_ms()).is_err(),
                    "{name} {owners_side}"
                );
                let after = (
                    std::fs::read(&file).ok(),
                    std::fs::read(d.join(OWNERS_FILE)).ok(),
                );
                assert_eq!(before, after, "{name} {owners_side}: changed");
                let _ = std::fs::remove_dir_all(&d);
            }
        }
    }

    #[test]
    fn signed_revoke_clears_owner_mark_f2755() {
        let d = dir("revoke-owner-f2755");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let a = Key::new();
        let b = Key::new();
        confirm(&file, "dev-a", &a.public(), true).unwrap();
        confirm(&file, "dev-b", &b.public(), false).unwrap();
        let trust = DeviceTrust::new("node-a", &file);
        let now = crate::grants::now_ms() + 1_000;

        let mut r = DeviceRevocation {
            device_id: "dev-a".into(),
            revoker_device_id: "dev-b".into(),
            issued_at_ms: now + 1,
            signature: Vec::new(),
        };
        r.signature = b.sign(&revoke_message(&r));
        assert!(trust.revoke(&r, now + 1).unwrap());

        let mut e = DeviceEndorsement {
            device_id: "dev-a".into(),
            public_key: a.public(),
            endorser_device_id: "dev-b".into(),
            issued_at_ms: now + 2,
            expires_at_ms: now + DAY,
            ..Default::default()
        };
        e.signature = b.sign(&endorse_message(&e));
        trust.endorse(&e, now + 2).unwrap();

        let (entries, _) = read_entries(&file);
        let entry_a = entries.iter().find(|x| x.id == "dev-a").unwrap();
        assert!(
            !is_owner(&file, entry_a),
            "signed revoke must clear owner mark just like untrust"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unreadable_revocations_file_fails_closed_and_is_not_overwritten_f2756() {
        use std::io::Write;
        let d = dir("revocations-fail-closed-f2756");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let owner = Key::new();
        let old = Key::new();
        confirm(&file, "dev-owner", &owner.public(), true).unwrap();
        let trust = DeviceTrust::new("node-a", &file);
        let t0 = crate::grants::now_ms() + 1_000;

        let mut e = DeviceEndorsement {
            device_id: "dev-old".into(),
            public_key: old.public(),
            endorser_device_id: "dev-owner".into(),
            issued_at_ms: t0,
            expires_at_ms: t0 + DAY,
            ..Default::default()
        };
        e.signature = owner.sign(&endorse_message(&e));
        trust.endorse(&e, t0).unwrap();

        let mut r = DeviceRevocation {
            device_id: "dev-old".into(),
            revoker_device_id: "dev-owner".into(),
            issued_at_ms: t0 + 1,
            signature: Vec::new(),
        };
        r.signature = owner.sign(&revoke_message(&r));
        assert!(trust.revoke(&r, t0 + 1).unwrap());

        let rev_path = d.join(REVOCATIONS_FILE);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&rev_path)
            .unwrap()
            .write_all(b"\xff\xfe\n")
            .unwrap();
        let before = std::fs::read(&rev_path).unwrap();

        assert!(trust.endorse(&e, t0 + 2).is_err());
        assert!(trust.owner_signer("dev-owner", t0 + 2).is_err());
        // The command line says it in its own words: the error names the file and holds no sentence (t-10555 left this open).
        assert!(
            matches!(
                untrust(&file, "dev-other", t0 + 2),
                Err(UntrustError::FileUnreadable { ref file }) if file == REVOCATIONS_FILE
            ),
            "an unreadable revocations file is named"
        );
        assert!(matches!(
            untrust(&file, "bad id!", t0 + 2),
            Err(UntrustError::BadId)
        ));
        assert_eq!(std::fs::read(&rev_path).unwrap(), before);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// t-11955: the owner check and the owner signer name a revocations file that cannot be read whole (not text, a folder in its
    /// place, a mode that forbids reading), but only for a signature that verifies: a bad one learns nothing of the file (agent-249's
    /// M1). A missing file is nothing revoked, and a readable one that names the device refuses it as before.
    #[test]
    fn the_owner_check_names_an_unreadable_revocations_file_only_for_a_signature_that_verifies() {
        let d = dir("owner-check-unreadable");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let owner = Key::new();
        confirm(&file, "dev-owner", &owner.public(), true).unwrap();
        let trust = DeviceTrust::new("node-a", &file);
        let now = crate::grants::now_ms();
        let msg = b"an owner action";
        let good = owner.sign(msg);
        let mut bad = good.clone();
        bad[5] ^= 1;
        let rev = d.join(REVOCATIONS_FILE);
        assert_eq!(
            trust.verify_owner_action("dev-owner", msg, &good, now),
            Ok(())
        );
        assert_eq!(trust.owner_signer("dev-owner", now), Ok(owner.public()));
        let named = Error::new(ErrorCode::DeviceTrustFileUnreadable)
            .with("node_id", "node-a")
            .with("file", REVOCATIONS_FILE);
        let unreadable = |what: &str| {
            assert_eq!(
                trust.verify_owner_action("dev-owner", msg, &good, now),
                Err(OwnerRefusal::TrustFileUnreadable(named.clone())),
                "{what}"
            );
            assert_eq!(
                trust.verify_owner_action("dev-owner", msg, &bad, now),
                Err(OwnerRefusal::Code(ErrorCode::ApprovalSignatureInvalid)),
                "{what}: a bad signature learns nothing of the file"
            );
            assert_eq!(
                trust.owner_signer_checked("dev-owner", now),
                Err(OwnerSignerRefusal::TrustFileUnreadable {
                    key: owner.public(),
                    file: REVOCATIONS_FILE.to_string(),
                    error: named.clone(),
                }),
                "{what}"
            );
            assert_eq!(
                trust.owner_signer("dev-owner", now),
                Err("trust_file_unreadable"),
                "{what}"
            );
        };
        std::fs::write(&rev, b"dev-gone 1\n\xff\xfe\n").unwrap();
        unreadable("not text");
        std::fs::remove_file(&rev).unwrap();
        std::fs::create_dir(&rev).unwrap();
        unreadable("a folder in its place");
        std::fs::remove_dir(&rev).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&rev, b"dev-gone 1\n").unwrap();
            std::fs::set_permissions(&rev, std::fs::Permissions::from_mode(0o000)).unwrap();
            // A user that reads it anyway (root) has nothing to check here.
            if std::fs::read(&rev).is_err() {
                unreadable("a mode that forbids reading");
            }
            std::fs::set_permissions(&rev, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        // Readable, and the device revoked: refused as before, whatever the signature.
        std::fs::write(&rev, b"dev-owner 1\n").unwrap();
        assert_eq!(
            trust.verify_owner_action("dev-owner", msg, &good, now),
            Err(OwnerRefusal::Code(ErrorCode::ApprovalSignatureInvalid))
        );
        assert_eq!(trust.owner_signer("dev-owner", now), Err("revoked"));
        let _ = std::fs::remove_dir_all(&d);
    }

    // t-10555: a trust file that cannot be read whole is named in the answer the window gets (`device.trust_file_unreadable`, the
    // machine and the file's name, never its path), instead of a bare `internal`.
    #[test]
    fn an_unreadable_trust_file_is_named_in_the_answer() {
        use std::io::Write;
        let d = dir("unreadable-named");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (owner, old, other) = (Key::new(), Key::new(), Key::new());
        confirm(&file, "dev-owner", &owner.public(), true).unwrap();
        confirm(&file, "dev-other", &other.public(), true).unwrap();
        let trust = DeviceTrust::new("node-a", &file);
        let t0 = crate::grants::now_ms() + 1_000;
        let mut e = DeviceEndorsement {
            device_id: "dev-old".into(),
            public_key: old.public(),
            endorser_device_id: "dev-owner".into(),
            issued_at_ms: t0,
            expires_at_ms: t0 + DAY,
            ..Default::default()
        };
        e.signature = owner.sign(&endorse_message(&e));
        let named = |r: Result<(), Error>, name: &str| {
            let err = r.unwrap_err();
            assert_eq!(err.code.as_str(), "device.trust_file_unreadable", "{err:?}");
            assert_eq!(
                err.params.get("file"),
                Some(&agora_protocol::ParamValue::Str(name.into())),
                "{err:?}"
            );
            assert_eq!(
                err.params.get("node_id"),
                Some(&agora_protocol::ParamValue::Str("node-a".into())),
                "{err:?}"
            );
        };

        // The revocations file: endorsing and revoking both read it whole.
        let rev_path = d.join(REVOCATIONS_FILE);
        std::fs::write(&rev_path, b"dev-gone 1\n\xff\xfe\n").unwrap();
        named(trust.endorse(&e, t0).map(|_| ()), REVOCATIONS_FILE);
        named(
            trust
                .revoke(&owner.revoke("dev-owner", "dev-other", t0), t0)
                .map(|_| ()),
            REVOCATIONS_FILE,
        );
        std::fs::remove_file(&rev_path).unwrap();

        // The owners file: a revocation that applies rewrites it.
        let owners = owners_path(&file);
        std::fs::OpenOptions::new()
            .append(true)
            .open(&owners)
            .unwrap()
            .write_all(b"\xff\xfe\n")
            .unwrap();
        named(
            trust
                .revoke(&owner.revoke("dev-owner", "dev-other", t0), t0)
                .map(|_| ()),
            OWNERS_FILE,
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_revoke_whose_mark_removal_fails_can_be_retried_and_still_clears_the_mark() {
        let d = dir("revoke-mark-retry");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let a = Key::new();
        let b = Key::new();
        confirm(&file, "dev-a", &a.public(), true).unwrap();
        confirm(&file, "dev-b", &b.public(), false).unwrap();
        let (entries, _) = read_entries(&file);
        let entry_a = entries.iter().find(|x| x.id == "dev-a").unwrap().clone();
        assert!(is_owner(&file, &entry_a));

        // The mark cannot be removed this time: the revoke reports it, and the device is still there to be revoked again.
        let failed = apply_revocation(&file, "dev-a", &entries, |_, _| {
            Err(std::io::Error::other("injected"))
        });
        assert!(failed.is_err());
        let (after, _) = read_entries(&file);
        assert!(
            after.iter().any(|x| x.id == "dev-a"),
            "the device was removed although its owner mark was not cleared, so a retry skips the cleanup"
        );

        // The retry (as `revoke` does it) clears both.
        apply_revocation(&file, "dev-a", &after, |f, i| set_owner(f, i, &[], false)).unwrap();
        let (done, _) = read_entries(&file);
        assert!(!done.iter().any(|x| x.id == "dev-a"));
        assert!(!is_owner(&file, &entry_a));
        let _ = std::fs::remove_dir_all(&d);
    }

    // t-10553: a row of the revocations file that does not parse (a hand edit, a damaged line) is kept as it was when the file is
    // rewritten, never dropped: it is the person's to fix, and it may be the one that stops an old endorsement coming back.
    #[test]
    fn a_revocations_row_that_does_not_parse_survives_a_rewrite() {
        let d = dir("rev-keep-rows");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let k = Key::new();
        confirm(&file, "dev-a", &k.public(), false).unwrap();
        let now = crate::grants::now_ms();
        let path = d.join(REVOCATIONS_FILE);
        let rows = format!(
            "dev-old {}\ndev-typo 17x0\n# kept by hand\nnot a row at all\n",
            now - DAY
        );
        std::fs::write(&path, &rows).unwrap();

        assert!(untrust(&file, "dev-a", now).unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        for row in ["dev-typo 17x0", "# kept by hand", "not a row at all"] {
            assert!(
                text.lines().any(|l| l == row),
                "{row:?} was dropped:\n{text}"
            );
        }
        let list = read_revocations(&path).unwrap();
        assert!(list.iter().any(|(id, _)| id == "dev-old"), "{list:?}");
        assert!(
            list.iter().any(|(id, at)| id == "dev-a" && *at == now),
            "{list:?}"
        );
        // Kept, not read: a row that does not parse revokes nothing.
        assert!(!list.iter().any(|(id, _)| id == "dev-typo"), "{list:?}");
        // A second rewrite keeps each of them once.
        remember_revocation(&path, "dev-b", now, now).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        for row in ["dev-typo 17x0", "# kept by hand", "not a row at all"] {
            assert_eq!(text.lines().filter(|l| *l == row).count(), 1, "{text}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    // t-10553: the same for the owners file: a row that does not parse stays as it was, and never makes a device an owner's.
    #[test]
    fn an_owners_row_that_does_not_parse_survives_a_rewrite() {
        let d = dir("owners-keep-rows");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (a, b, c) = (Key::new(), Key::new(), Key::new());
        confirm(&file, "dev-a", &a.public(), true).unwrap();
        let owners = owners_path(&file);
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&owners)
            .unwrap();
        std::io::Write::write_all(&mut f, b"dev-bad 04zz\n# the old laptop\n").unwrap();
        drop(f);

        confirm(&file, "dev-b", &b.public(), true).unwrap();
        confirm(&file, "dev-c", &c.public(), false).unwrap();
        assert!(untrust(&file, "dev-a", crate::grants::now_ms()).unwrap());
        let text = std::fs::read_to_string(&owners).unwrap();
        for row in ["dev-bad 04zz", "# the old laptop"] {
            assert!(
                text.lines().any(|l| l == row),
                "{row:?} was dropped:\n{text}"
            );
        }
        let (entries, _) = read_entries(&file);
        let b_entry = entries.iter().find(|e| e.id == "dev-b").unwrap();
        let c_entry = entries.iter().find(|e| e.id == "dev-c").unwrap();
        assert!(is_owner(&file, b_entry));
        assert!(!is_owner(&file, c_entry));
        assert!(!text.lines().any(|l| l.starts_with("dev-a ")), "{text}");
        // A second rewrite keeps each of them once.
        confirm(&file, "dev-c", &c.public(), true).unwrap();
        let text = std::fs::read_to_string(&owners).unwrap();
        for row in ["dev-bad 04zz", "# the old laptop"] {
            assert_eq!(text.lines().filter(|l| *l == row).count(), 1, "{text}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    // t-10553: the trusted-devices file already keeps a line it skipped when it is rewritten (write_entries); held here so it stays so.
    #[test]
    fn a_trusted_devices_line_that_does_not_parse_survives_a_rewrite() {
        let d = dir("entries-keep-rows");
        let file = d.join(crate::approvals::TRUSTED_DEVICES_FILE);
        let (a, b) = (Key::new(), Key::new());
        confirm(&file, "dev-a", &a.public(), false).unwrap();
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .unwrap();
        std::io::Write::write_all(&mut f, b"dev-broken nothex\n").unwrap();
        drop(f);

        confirm(&file, "dev-b", &b.public(), false).unwrap();
        assert!(untrust(&file, "dev-a", crate::grants::now_ms()).unwrap());
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(
            text.lines().any(|l| l == "dev-broken nothex"),
            "dropped:\n{text}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}

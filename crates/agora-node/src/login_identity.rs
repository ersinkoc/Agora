//! ADR-0156 note 9 (t-10725): the node's own sight of its default login, so a changed login is seen.
//!
//! A kind's manifest (`[login_identity]`) names a JSON file in the person's home and a key in it that holds the account of the tool's
//! default login. The node reads that value at most once a minute per kind, off the supervision loop, and keeps only a keyed hash of
//! it (HMAC-SHA-256 with a random key that lives beside it on this node): in `<data>/quota-login` the kind, the hash and when this hash
//! was first seen, mode 0600. The value itself is never stored, logged or sent, nor is the hash: only the opaque route a reading
//! resolves to leaves the node (ADR-0156 decision 9). The hash is per node: it cannot tell that two machines hold the same login.
//!
//! What the rest of the node asks is [`LoginIdentities::since`]: `None` when the kind's identity is not known now (no manifest table, a
//! file or key that is missing or odd, or a key the node could not keep: every default-login reading is then `mixed`), else when the
//! current identity was first seen: `0` for the first one this node ever saw, the time of the sight for a different one after it. An
//! owner's group signed before that time was signed for another login and does not apply (`quota_routes::resolve`).

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use agora_adapters::manifest::LoginIdentity;

/// At most one look per kind in this time.
pub const EVERY: Duration = Duration::from_secs(60);
/// The most a file may hold; a larger one has no identity.
pub const MAX_FILE: u64 = 4 * 1024 * 1024;
/// The longest value taken as an account.
const MAX_VALUE: usize = 256;
/// The most kinds the node keeps.
const MAX_KINDS: usize = 64;

const STATE_FILE: &str = "quota-login";
const KEY_FILE: &str = "quota-login.key";
const KEY_LEN: usize = 32;

#[derive(Default)]
struct State {
    /// The key of the hash, once read or made; `None` while the node cannot keep one.
    key: Option<Vec<u8>>,
    loaded: bool,
    /// Per kind: the hash last seen and when it was first seen (the persisted part).
    seen: HashMap<String, (String, u64)>,
    /// Per kind: when the identity in force now was first seen; absent while it is not known.
    current: HashMap<String, u64>,
    began: HashMap<String, Instant>,
}

struct Inner {
    dir: PathBuf,
    home: Option<PathBuf>,
    state: Mutex<State>,
    running: AtomicBool,
}

/// The node's sight of its kinds' default logins.
#[derive(Clone)]
pub struct LoginIdentities {
    inner: Arc<Inner>,
}

impl LoginIdentities {
    /// Keeps its files in `data_dir`, reads the kinds' files in `home`.
    pub fn new(data_dir: &Path, home: Option<PathBuf>) -> Self {
        Self {
            inner: Arc::new(Inner {
                dir: data_dir.to_path_buf(),
                home,
                state: Mutex::new(State::default()),
                running: AtomicBool::new(false),
            }),
        }
    }

    /// When the identity of `kind`'s default login in force now was first seen, or `None` when it is not known now.
    pub fn since(&self, kind: &str) -> Option<u64> {
        let state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        state.current.get(kind).copied()
    }

    /// The supervision loop's look at `now_ms`, with the kinds that have a `[login_identity]`: the kinds whose last look is [`EVERY`] or
    /// more ago are read on a thread of their own (one at a time), so the loop never waits for a file.
    pub fn look(&self, now: Instant, now_ms: u64, kinds: &[(String, LoginIdentity)]) {
        let due = self.take_due(now, kinds);
        if due.is_empty() || self.inner.running.swap(true, Ordering::AcqRel) {
            return;
        }
        let this = self.clone();
        let spawned = std::thread::Builder::new()
            .name("agora-login-identity".into())
            .spawn(move || {
                this.observe(&due, now_ms);
                this.inner.running.store(false, Ordering::Release);
            });
        if spawned.is_err() {
            self.inner.running.store(false, Ordering::Release);
        }
    }

    /// The kinds due now, marked as looked at.
    fn take_due(
        &self,
        now: Instant,
        kinds: &[(String, LoginIdentity)],
    ) -> Vec<(String, LoginIdentity)> {
        let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut due = Vec::new();
        for (kind, spec) in kinds.iter().take(MAX_KINDS) {
            let is_due = state
                .began
                .get(kind)
                .is_none_or(|at| now.saturating_duration_since(*at) >= EVERY);
            if is_due {
                state.began.insert(kind.clone(), now);
                due.push((kind.clone(), spec.clone()));
            }
        }
        due
    }

    /// Reads each kind's file now and updates what is known (the work of a look; tests call it directly).
    pub fn observe(&self, kinds: &[(String, LoginIdentity)], now_ms: u64) {
        let values: Vec<(&String, Option<String>)> = kinds
            .iter()
            .map(|(kind, spec)| (kind, self.read_value(spec)))
            .collect();
        let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if !self.load(&mut state) {
            // What was seen before is not known now: judged from nothing, a changed login would count from the start.
            state.current.clear();
            return;
        }
        let mut changed = false;
        for (kind, value) in values {
            let hash = value.and_then(|v| self.hash(&mut state, kind, &v));
            let Some(hash) = hash else {
                // Not known now; what was seen stays, so the same login seen again keeps its time.
                state.current.remove(kind);
                continue;
            };
            let since = match state.seen.get(kind) {
                Some((h, since)) if *h == hash => *since,
                Some(_) => now_ms,
                None => 0,
            };
            if state.seen.get(kind).map(|(h, s)| (h.as_str(), *s)) != Some((hash.as_str(), since)) {
                if state.seen.len() >= MAX_KINDS && !state.seen.contains_key(kind) {
                    state.current.remove(kind);
                    continue;
                }
                state.seen.insert(kind.clone(), (hash, since));
                changed = true;
            }
            state.current.insert(kind.clone(), since);
        }
        if changed {
            self.save(&state);
        }
    }

    /// The value at the spec's key, when the file is a regular one below the size limit and the value is a short string or a whole number.
    /// The file is the tool's own (it may hold its tokens too): it is read whole into memory, one field taken, the rest dropped at once.
    fn read_value(&self, spec: &LoginIdentity) -> Option<String> {
        let rest = spec.file.strip_prefix("{home}/")?;
        let path = self.inner.home.as_ref()?.join(rest);
        // Opened without waiting and checked on the handle: a FIFO or a device in the file's place must never block the look for good.
        let file = agora_platform::open_read(&path).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 > MAX_FILE {
            return None;
        }
        let root: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        let mut at = &root;
        for part in spec.key.split('.') {
            at = at.as_object()?.get(part)?;
        }
        let value = match at {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) if n.is_u64() || n.is_i64() => n.to_string(),
            _ => return None,
        };
        (!value.is_empty() && value.len() <= MAX_VALUE).then_some(value)
    }

    /// The keyed hash of `value` for `kind`, in hex; `None` while the node cannot keep its key.
    fn hash(&self, state: &mut State, kind: &str, value: &str) -> Option<String> {
        if state.key.is_none() {
            state.key = self.key_file();
        }
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, state.key.as_deref()?);
        let mut message = Vec::with_capacity(kind.len() + 1 + value.len());
        message.extend_from_slice(kind.as_bytes());
        message.push(0);
        message.extend_from_slice(value.as_bytes());
        let tag = ring::hmac::sign(&key, &message);
        Some(tag.as_ref().iter().map(|b| format!("{b:02x}")).collect())
    }

    /// The key beside the state: read, or made once (a lost key makes every identity a changed one: `mixed` until the owner signs again).
    fn key_file(&self) -> Option<Vec<u8>> {
        let path = self.inner.dir.join(KEY_FILE);
        // One that cannot be read now is not a lost one: no other is made over it.
        if let Some(bytes) = crate::if_there::bytes(&path).ok()? {
            if bytes.len() == KEY_LEN {
                return Some(bytes);
            }
        }
        let mut key = vec![0u8; KEY_LEN];
        getrandom::getrandom(&mut key).ok()?;
        agora_platform::write_private(&path, &key).ok()?;
        Some(key)
    }

    /// Reads what an earlier run kept, once. `false` while it cannot be read.
    fn load(&self, state: &mut State) -> bool {
        if state.loaded {
            return true;
        }
        let Ok(text) = crate::if_there::text(&self.inner.dir.join(STATE_FILE)) else {
            return false;
        };
        state.loaded = true;
        let Some(text) = text else {
            return true;
        };
        for line in text.lines().take(MAX_KINDS) {
            let mut words = line.split(' ');
            if let (Some(kind), Some(hash), Some(since), None) =
                (words.next(), words.next(), words.next(), words.next())
            {
                if let Ok(since) = since.parse::<u64>() {
                    state
                        .seen
                        .insert(kind.to_string(), (hash.to_string(), since));
                }
            }
        }
        true
    }

    fn save(&self, state: &State) {
        let mut kinds: Vec<_> = state.seen.iter().collect();
        kinds.sort();
        let text: String = kinds
            .into_iter()
            .map(|(kind, (hash, since))| format!("{kind} {hash} {since}\n"))
            .collect();
        let _ = agora_platform::write_private(&self.inner.dir.join(STATE_FILE), text.as_bytes());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)] // unwrap and expect are allowed in tests
mod tests;

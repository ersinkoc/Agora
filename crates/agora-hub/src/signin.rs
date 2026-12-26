//! Client sign-in: a one-time code the owner gets from the hub (`agora hub login`, or printed at start) is exchanged
//! once for a session token. Sessions expire and are stored only as hashes, so a leaked database or log does not hold a
//! usable credential; the code is single use, short lived, and guessing is rate limited like enrollment. Passkeys
//! (ADR-0015) will replace the code as the way to prove who is signing in; the session stays.

use std::sync::Arc;

use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::enroll::{hash, new_code, Lockout, CODE_TTL_MS};
use crate::hub::Hub;
use crate::password::{Client, Guard, PasswordError, Scope, ScreenPassword};
use crate::refused_signins::Step;
use crate::store::{SqliteStore, StoreError};

/// How long a session lasts.
/// A session lasts 30 days and is extended on use (see `check`), so a person who uses the window is not asked for a code again; signing out
/// or revoking ends it at once.
pub const SESSION_TTL_MS: u64 = 30 * 24 * 60 * 60 * 1000;

#[derive(Debug, PartialEq, Eq)]
pub enum SignInError {
    /// A wrong, expired or used code: indistinguishable on purpose.
    BadCode,
    LockedOut {
        retry_after_ms: u64,
    },
    Store(String),
}

impl From<StoreError> for SignInError {
    fn from(e: StoreError) -> Self {
        Self::Store(e.to_string())
    }
}

impl From<rusqlite::Error> for SignInError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Store(e.to_string())
    }
}

/// Keeps `code` (its hash) for `user`, valid from `now_ms` for [`CODE_TTL_MS`]; codes that ran out go.
pub(crate) fn keep_code(
    tx: &rusqlite::Transaction<'_>,
    code: &str,
    user: Option<&str>,
    now_ms: u64,
) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM signin_codes WHERE expires_ms <= ?1",
        [to_i64(now_ms)],
    )?;
    tx.execute(
        "INSERT INTO signin_codes (code_hash, expires_ms, user_id) VALUES (?1, ?2, ?3)",
        params![hash(code), to_i64(now_ms.saturating_add(CODE_TTL_MS)), user],
    )?;
    Ok(())
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// How a preview token names the session it was asked from: the session token's hash, hex (ADR-0088 Amendment A; see
/// `crate::preview_net::Validity`).
pub fn session_key(token: &str) -> String {
    token_hash(token)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// ADR-0203: which devices a session registered goes when the session goes. Called in the transaction of everything that deletes
/// sessions, so no pair outlives its session.
pub(crate) fn drop_ended_pairs(tx: &rusqlite::Connection) -> rusqlite::Result<usize> {
    tx.execute(
        "DELETE FROM session_devices WHERE token_hash NOT IN (SELECT token_hash FROM sessions)",
        [],
    )
}

/// F518959: every session over by the clock at `now_ms` goes when the clock is `confirmed`. Until then it is held: kept with its end
/// negated, so every reader takes it as ended, and [`SignIn::check`] judges it again once the clock is confirmed. A clock that reads
/// weeks ahead for a moment then signs nobody out for good, and one set back brings no ended session back by itself (F386).
fn end_over(tx: &rusqlite::Connection, now_ms: u64, confirmed: bool) -> rusqlite::Result<()> {
    if confirmed {
        tx.execute(
            "DELETE FROM sessions WHERE abs(expires_ms) <= ?1",
            [to_i64(now_ms)],
        )?;
        drop_ended_pairs(tx)?;
    } else {
        tx.execute(
            "UPDATE sessions SET expires_ms = -expires_ms WHERE expires_ms > 0 AND expires_ms <= ?1",
            [to_i64(now_ms)],
        )?;
    }
    Ok(())
}

/// The most of a sign-in's origin a session keeps (its browser's name is the caller's to write).
const MAX_ORIGIN: usize = 256;

fn capped(origin: &str) -> &str {
    let mut end = origin.len().min(MAX_ORIGIN);
    while !origin.is_char_boundary(end) {
        end -= 1;
    }
    &origin[..end]
}

/// How the list of where a person is signed in names a session (ADR-0067 rung 5): 128 bits of a hash of the token's hash under its
/// own domain, so the handle is neither the token nor the key previews name a session by, and cannot be turned into either.
pub fn session_handle(token_hash: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(b"agora-session-handle-v1\0");
    h.update(token_hash);
    h.finalize()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// One of a person's sessions, as their list of where they are signed in shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    pub handle: String,
    pub created_ms: u64,
    pub expires_ms: u64,
    pub origin: String,
    /// The session the list was asked from.
    pub current: bool,
}

/// A query value with its `%XX` escapes decoded, as UTF-8 (F519062). A `%` not followed by two hex digits, or bytes that are not UTF-8,
/// make it `None`; nothing else (a `+` either) is changed.
fn percent_decoded(v: &str) -> Option<String> {
    let bytes = v.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            if !hex.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            // Two ASCII hex digits: both the str and the number are always there.
            out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn new_token() -> Result<String, SignInError> {
    let mut raw = [0u8; 16];
    getrandom::getrandom(&mut raw).map_err(|e| SignInError::Store(e.to_string()))?;
    Ok(raw.iter().map(|b| format!("{b:02x}")).collect())
}

pub struct SignIn<'a> {
    store: &'a SqliteStore,
    lockout: Arc<Lockout>,
    audit_hub: Option<&'a Hub>,
}

impl<'a> SignIn<'a> {
    pub fn new(store: &'a SqliteStore, lockout: Arc<Lockout>) -> Self {
        Self {
            store,
            lockout,
            audit_hub: None,
        }
    }

    fn on_hub(mut self, hub: &'a Hub) -> Self {
        self.audit_hub = Some(hub);
        self
    }

    fn audit_success(&self, token: &str, now_ms: u64, user: &str, origin: &str) {
        let session = crate::audit::session_id(&token_hash(token));
        if let Some(hub) = self.audit_hub {
            hub.record_access_audit(
                &session,
                now_ms,
                user,
                "sign_in",
                crate::hub::AuditDisposition::Retry("ok"),
                &crate::audit::Target::of_node(origin),
            );
        } else if crate::audit::Audit::new(self.store)
            .record_target_immediate(
                &session,
                now_ms,
                user,
                "sign_in",
                "ok",
                &crate::audit::Target::of_node(origin),
            )
            .missing
            .is_some()
        {
            crate::log_line!("audit.row_missing[action=sign_in]");
        }
    }

    /// A new one-time sign-in code (`XXXX-XXXX`, valid 10 minutes).
    pub fn create_code(&self, now_ms: u64) -> Result<String, SignInError> {
        self.create_code_for(None, now_ms)
    }

    /// As [`Self::create_code`], for a person of the team (ADR-0049): the session it is exchanged for is theirs.
    pub fn create_code_for(&self, user: Option<&str>, now_ms: u64) -> Result<String, SignInError> {
        let code = new_code()?;
        let mut conn = self.store.lock()?;
        let tx = crate::store::write_tx(&mut conn)?;
        keep_code(&tx, &code, user, now_ms)?;
        tx.commit()?;
        Ok(code)
    }

    /// Spends `code` and returns a new session token (128 random bits, hex).
    pub fn redeem(&self, code: &str, now_ms: u64) -> Result<String, SignInError> {
        // Counted when it starts, as enrollment's (t-832 F2220): attempts that arrive together are counted together.
        let attempt = self
            .lockout
            .begin(now_ms)
            .map_err(|retry_after_ms| SignInError::LockedOut { retry_after_ms })?;
        match self.exchange(code, now_ms, "") {
            Err(SignInError::BadCode) => {
                attempt.failed(now_ms);
                Err(SignInError::BadCode)
            }
            Ok(token) => {
                attempt.succeeded();
                Ok(token)
            }
            // Dropped: not counted.
            Err(e) => Err(e),
        }
    }

    /// [`Self::redeem`] without its lockout: the caller rate limits (the hub's [`crate::password::Guard`]). `origin` is what the
    /// audit row names (the client's address and browser).
    pub fn exchange(&self, code: &str, now_ms: u64, origin: &str) -> Result<String, SignInError> {
        let token = new_token()?;
        let confirmed = self.store.clock_confirmed(now_ms);
        let mut conn = self.store.lock()?;
        let tx = crate::store::write_tx(&mut conn)?;
        let code_hash = hash(code);
        let live: Option<(i64, Option<String>)> = tx
            .query_row(
                "SELECT expires_ms, user_id FROM signin_codes WHERE code_hash = ?1",
                [&code_hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((expires_ms, user)) = live else {
            return Err(SignInError::BadCode);
        };
        if expires_ms <= to_i64(now_ms) {
            tx.execute(
                "DELETE FROM signin_codes WHERE code_hash = ?1",
                [&code_hash],
            )?;
            tx.commit()?;
            return Err(SignInError::BadCode);
        }
        tx.execute(
            "DELETE FROM signin_codes WHERE code_hash = ?1",
            [&code_hash],
        )?;
        end_over(&tx, now_ms, confirmed)?;
        tx.execute(
            "INSERT INTO sessions (token_hash, created_ms, expires_ms, user_id, origin) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                token_hash(&token),
                to_i64(now_ms),
                to_i64(now_ms.saturating_add(SESSION_TTL_MS)),
                user,
                capped(origin)
            ],
        )?;
        tx.commit()?;
        drop(conn);
        self.audit_success(&token, now_ms, user.as_deref().unwrap_or("owner"), origin);
        Ok(token)
    }

    /// A session without a code: the caller has already proved who it is (a passkey assertion).
    pub fn start_session(&self, now_ms: u64) -> Result<String, SignInError> {
        self.start_session_for(None, now_ms)
    }

    /// As [`Self::start_session`], for a person of the team: their passkey proved who is here (ADR-0049).
    pub fn start_session_for(
        &self,
        user: Option<&str>,
        now_ms: u64,
    ) -> Result<String, SignInError> {
        self.start_session_from(user, now_ms, "passkey")
    }

    /// As [`Self::start_session_for`], audited with `origin` (how and from where).
    pub fn start_session_from(
        &self,
        user: Option<&str>,
        now_ms: u64,
        origin: &str,
    ) -> Result<String, SignInError> {
        let token = new_token()?;
        let confirmed = self.store.clock_confirmed(now_ms);
        let mut conn = self.store.lock()?;
        let tx = crate::store::write_tx(&mut conn)?;
        end_over(&tx, now_ms, confirmed)?;
        tx.execute(
            "INSERT INTO sessions (token_hash, created_ms, expires_ms, user_id, origin) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                token_hash(&token),
                to_i64(now_ms),
                to_i64(now_ms.saturating_add(SESSION_TTL_MS)),
                user,
                capped(origin)
            ],
        )?;
        tx.commit()?;
        drop(conn);
        self.audit_success(&token, now_ms, user.unwrap_or("owner"), origin);
        Ok(token)
    }

    /// Is this a live session?
    pub fn check(&self, token: &str, now_ms: u64) -> bool {
        let confirmed = self.store.clock_confirmed(now_ms);
        let Ok(mut conn) = self.store.lock() else {
            return false;
        };
        let hash = token_hash(token);
        let Ok(tx) = crate::store::write_tx(&mut conn) else {
            return false;
        };
        let ok = Self::check_in_tx(&tx, &hash, now_ms, confirmed);
        if tx.commit().is_err() {
            return false;
        }
        ok
    }

    fn check_in_tx(
        tx: &rusqlite::Transaction<'_>,
        hash: &[u8],
        now_ms: u64,
        confirmed: bool,
    ) -> bool {
        let expires_ms = tx
            .query_row(
                "SELECT expires_ms FROM sessions WHERE token_hash = ?1",
                [hash],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .ok()
            .flatten();
        let Some(expires_ms) = expires_ms else {
            return false;
        };
        let held = expires_ms < 0;
        let expires_ms = expires_ms.saturating_abs();
        if expires_ms <= to_i64(now_ms) || (held && !confirmed) {
            if confirmed {
                let _ = tx.execute("DELETE FROM sessions WHERE token_hash = ?1", [hash]);
                let _ = drop_ended_pairs(tx);
            } else if !held {
                // F518959: refused, and held until the clock is confirmed ([`end_over`]).
                let _ = tx.execute(
                    "UPDATE sessions SET expires_ms = -expires_ms WHERE token_hash = ?1",
                    [hash],
                );
            }
            return false;
        }
        if held {
            let _ = tx.execute(
                "UPDATE sessions SET expires_ms = ?2 WHERE token_hash = ?1",
                params![hash, expires_ms],
            );
        }
        // Use extends the session: once less than half of its time is left it runs a full term again from now.
        if expires_ms - to_i64(now_ms) < to_i64(SESSION_TTL_MS / 2) {
            let _ = tx.execute(
                "UPDATE sessions SET expires_ms = ?2 WHERE token_hash = ?1",
                params![hash, to_i64(now_ms.saturating_add(SESSION_TTL_MS))],
            );
        }
        true
    }

    /// What the holder of this session may do (ADR-0049); `None` for a session that is not live or whose person was removed.
    pub fn access(&self, token: &str, now_ms: u64) -> Option<crate::users::Access> {
        let confirmed = self.store.clock_confirmed(now_ms);
        let mut conn = self.store.lock().ok()?;
        Self::access_in(&mut conn, token, now_ms, confirmed)
    }

    /// The outer option says whether the store was available for a decision.
    /// A busy store has made no decision and the caller must wait before retrying.
    pub fn access_if_ready(
        &self,
        token: &str,
        now_ms: u64,
    ) -> Option<Option<crate::users::Access>> {
        let confirmed = self.store.clock_confirmed(now_ms);
        let mut conn = match self.store.try_lock() {
            Ok(Some(conn)) => conn,
            Ok(None) => return None,
            Err(_) => return Some(None),
        };
        Some(Self::access_in(&mut conn, token, now_ms, confirmed))
    }

    fn access_in(
        conn: &mut rusqlite::Connection,
        token: &str,
        now_ms: u64,
        confirmed: bool,
    ) -> Option<crate::users::Access> {
        let hash = token_hash(token);
        let tx = conn.unchecked_transaction().ok()?;
        let expires_ms = tx
            .query_row(
                "SELECT expires_ms FROM sessions WHERE token_hash = ?1",
                [&hash],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .ok()
            .flatten()?;
        if expires_ms > to_i64(now_ms) && expires_ms - to_i64(now_ms) >= to_i64(SESSION_TTL_MS / 2)
        {
            return crate::users::Users::access_of_session_in(&tx, &hash);
        }
        drop(tx);
        let tx = crate::store::write_tx(conn).ok()?;
        if !Self::check_in_tx(&tx, &hash, now_ms, confirmed) {
            let _ = tx.commit();
            return None;
        }
        let access = crate::users::Users::access_of_session_in(&tx, &hash);
        tx.commit().ok()?;
        access
    }

    /// Ends every session (the owner's "sign out everywhere").
    /// A future in-process caller must complete the revocation against the standby before replying.
    pub fn revoke_all(&self) -> Result<usize, SignInError> {
        self.delete_sessions("DELETE FROM sessions", [])
    }

    /// Ends every session but `keep`. A future in-process caller must complete the revocation against the standby before replying.
    pub fn revoke_others(&self, keep: &str) -> Result<usize, SignInError> {
        self.delete_sessions(
            "DELETE FROM sessions WHERE token_hash != ?1",
            [token_hash(keep)],
        )
    }

    /// The live sessions of the person who holds `token` (theirs only: the same `user_id`, the owner's being none), newest first.
    /// `None` when `token` is not a live session.
    pub fn own_sessions(
        &self,
        token: &str,
        now_ms: u64,
    ) -> Result<Option<Vec<SessionRow>>, SignInError> {
        let conn = self.store.lock()?;
        let tx = conn.unchecked_transaction()?;
        let mine = token_hash(token);
        let now = to_i64(now_ms);
        let owner: Option<Option<String>> = tx
            .query_row(
                "SELECT user_id FROM sessions WHERE token_hash = ?1 AND expires_ms > ?2",
                params![mine, now],
                |r| r.get(0),
            )
            .optional()?;
        let Some(owner) = owner else {
            return Ok(None);
        };
        let mut stmt = tx.prepare(
            "SELECT token_hash, created_ms, expires_ms, origin FROM sessions
             WHERE user_id IS ?1 AND expires_ms > ?2 ORDER BY created_ms DESC, token_hash",
        )?;
        let rows = stmt
            .query_map(params![owner, now], |r| {
                let hash: Vec<u8> = r.get(0)?;
                Ok(SessionRow {
                    handle: session_handle(&hash),
                    created_ms: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                    expires_ms: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
                    origin: r.get(3)?,
                    current: hash == mine,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(rows))
    }

    /// Ends the session `handle` names if it belongs to the same person as `token` (live), in one transaction. Returns the ended
    /// session's token hash; `None` for a handle that names none of theirs (another person's looks the same as none).
    pub fn end_own(
        &self,
        token: &str,
        handle: &str,
        now_ms: u64,
    ) -> Result<Option<Vec<u8>>, SignInError> {
        let mut conn = self.store.lock()?;
        let tx = crate::store::write_tx(&mut conn)?;
        let now = to_i64(now_ms);
        let owner: Option<Option<String>> = tx
            .query_row(
                "SELECT user_id FROM sessions WHERE token_hash = ?1 AND expires_ms > ?2",
                params![token_hash(token), now],
                |r| r.get(0),
            )
            .optional()?;
        let Some(owner) = owner else {
            return Ok(None);
        };
        let target = {
            let mut stmt = tx.prepare(
                "SELECT token_hash FROM sessions WHERE user_id IS ?1 AND expires_ms > ?2",
            )?;
            let hashes = stmt
                .query_map(params![owner, now], |r| r.get::<_, Vec<u8>>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            hashes.into_iter().find(|h| session_handle(h) == handle)
        };
        let Some(target) = target else {
            return Ok(None);
        };
        tx.execute(
            "DELETE FROM sessions WHERE token_hash = ?1 AND user_id IS ?2",
            params![target, owner],
        )?;
        drop_ended_pairs(&tx)?;
        tx.commit()?;
        Ok(Some(target))
    }

    /// Ends this one session (sign out, or "Lock" in the window).
    pub fn end(&self, token: &str) -> Result<bool, SignInError> {
        Ok(self.delete_sessions(
            "DELETE FROM sessions WHERE token_hash = ?1",
            [token_hash(token)],
        )? > 0)
    }

    /// Runs `sql`, which deletes sessions, and drops their device pairs in the same transaction. How many sessions ended.
    fn delete_sessions(
        &self,
        sql: &str,
        params: impl rusqlite::Params,
    ) -> Result<usize, SignInError> {
        let mut conn = self.store.lock()?;
        let tx = crate::store::write_tx(&mut conn)?;
        let ended = tx.execute(sql, params)?;
        drop_ended_pairs(&tx)?;
        tx.commit()?;
        Ok(ended)
    }
}

/// The hub's sign-in: answers `/api/session`, `/api/password` and `/api/passkey/*`, and decides whether a bearer
/// token is a live session. Codes, the screen password and passkeys are rate limited per address and for the hub by one
/// [`Guard`] (ADR-0067).
pub struct HubSessions {
    hub: Arc<crate::hub::Hub>,
    lockout: Arc<Lockout>,
    guard: Guard,
    /// Limits on opening WebSockets, per address and for the hub (ADR-0067 rung 5, t-6753).
    upgrades: crate::upgrade_limit::UpgradeLimit,
    challenges: crate::passkey::Challenges,
    password_rounds: u32,
    remote_password_slots: Arc<tokio::sync::Semaphore>,
    owner_password_slot: Arc<tokio::sync::Semaphore>,
    proxy: Option<Arc<crate::proxy::ProxyHandle>>,
    /// Whether the actual bound direct listener is local-only; unknown until the server records its bound address.
    loopback_only: std::sync::OnceLock<bool>,
}

/// The most remote HTTP operations that may hash a screen password at once on this hub.
const PASSWORD_JOBS: usize = 2;

/// What a failed sign-in step leaves in the audit trail (the owner sees why; the client never does).
const WRONG_CODE: &str = "signin.wrong_code";
const WRONG_PASSWORD: &str = "signin.wrong_password";
const LOCKED_OUT: &str = "signin.locked_out";
const PASSKEY_REFUSED: &str = "signin.passkey_refused";

impl HubSessions {
    pub fn new(hub: Arc<crate::hub::Hub>) -> Self {
        Self {
            hub,
            lockout: Arc::new(Lockout::new()),
            guard: Guard::new(),
            upgrades: crate::upgrade_limit::UpgradeLimit::new(),
            challenges: crate::passkey::Challenges::new(),
            password_rounds: crate::password::ITERATIONS,
            remote_password_slots: Arc::new(tokio::sync::Semaphore::new(PASSWORD_JOBS)),
            owner_password_slot: Arc::new(tokio::sync::Semaphore::new(1)),
            proxy: None,
            loopback_only: std::sync::OnceLock::new(),
        }
    }

    /// Records the actual listener after binding, once per hub process. A host header, proxy address or configured name is never
    /// evidence of where it listens. Embedders that do not supply this fact keep the optional HTTP field absent.
    pub fn listening_on(&self, address: std::net::SocketAddr) {
        let _ = self
            .loopback_only
            .set(address.ip().to_canonical().is_loopback());
    }

    /// ADR-0067 rung 4: consults `proxy` for a trusted reverse proxy (off unless the owner turned it on).
    pub fn with_proxy(mut self, proxy: Arc<crate::proxy::ProxyHandle>) -> Self {
        self.proxy = Some(proxy);
        self
    }

    /// Hashes passwords set from the window with `rounds` PBKDF2 rounds instead of [`crate::password::ITERATIONS`]. For tests only.
    pub fn with_password_rounds(mut self, rounds: u32) -> Self {
        self.password_rounds = rounds;
        self
    }

    fn signin(&self) -> SignIn<'_> {
        SignIn::new(self.hub.store(), Arc::clone(&self.lockout)).on_hub(&self.hub)
    }

    fn screen_password(&self) -> ScreenPassword<'_> {
        ScreenPassword::with_iterations(self.hub.store(), self.password_rounds)
    }

    /// An audit row for a step that did not prove anyone: who is unknown, the session is none.
    fn audit_failure(&self, action: &str, how: &str, client: &Client, now: u64, outcome: &str) {
        self.hub.record_access_audit(
            "",
            now,
            "-",
            action,
            crate::hub::AuditDisposition::Once(outcome),
            &crate::audit::Target::of_node(&format!("{how} {}", client.describe())),
        );
    }

    /// A step refused because its address (or the hub) is locked out: the first is a row, the ones after it are counted
    /// ([`crate::refused_signins`]), since refusing costs the sender nothing and the trail is never trimmed.
    fn locked_out(&self, action: &'static str, how: &'static str, client: &Client, now: u64) {
        self.hub.sign_in_locked_out(
            Step {
                action,
                how,
                who: "-".to_string(),
                session: String::new(),
                outcome: LOCKED_OUT,
            },
            client.bucket(),
            &format!("{how} {}", client.describe()),
            now,
        );
    }
}

impl crate::web::SessionApi for HubSessions {
    fn proxy(&self) -> Option<&crate::proxy::ProxyHandle> {
        self.proxy.as_deref()
    }

    fn upgrade(&self, client: &Client) -> Result<(), crate::upgrade_limit::Refused> {
        self.upgrades.check(client, crate::server::now_ms())
    }

    fn complete_revocation(&self, action: &'static str) -> crate::web::SessionReply<'_, ()> {
        Box::pin(crate::server::complete_web_revocation(&self.hub, action))
    }

    fn passkey<'a>(
        &'a self,
        op: &'a str,
        bearer: Option<&'a str>,
        host: &'a str,
        client: &'a Client,
        body: &'a serde_json::Value,
    ) -> crate::web::SessionReply<'a, (u16, String)> {
        Box::pin(self.passkey_op(op, bearer, host, client, body))
    }

    fn reach<'a>(&'a self, bearer: Option<&'a str>) -> crate::web::SessionReply<'a, (u16, String)> {
        Box::pin(async move {
            // The owner first: nothing is computed, and no cache is touched, for anyone else.
            let Some(token) = bearer else {
                return (401, String::new());
            };
            match self.signin().access(token, crate::server::now_ms()) {
                None => return (401, String::new()),
                Some(a) if a.role != crate::users::Role::Owner => return (403, String::new()),
                Some(_) => {}
            }
            match self.hub.reach_json().await {
                Some(text) => (200, text),
                None => (404, String::new()),
            }
        })
    }

    fn audit(&self, bearer: Option<&str>, query: &str) -> (u16, String) {
        let Some(token) = bearer else {
            return (401, String::new());
        };
        match self.signin().access(token, crate::server::now_ms()) {
            None => return (401, String::new()),
            Some(a) if a.role != crate::users::Role::Owner => return (403, String::new()),
            Some(_) => {}
        }
        let (mut since, mut who, mut limit) = (0u64, None, 500usize);
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            match pair.split_once('=') {
                Some(("since", v)) => since = v.parse().unwrap_or(0),
                Some(("limit", v)) => limit = v.parse().unwrap_or(500).clamp(1, 5000),
                // F519062: a person's id keeps the letters of their name (`Users::add`: "Ayşe K." is `ayşe-k`), sent percent-encoded.
                Some(("who", v)) => match percent_decoded(v) {
                    Some(v) if v.chars().all(|c| c.is_alphanumeric() || c == '-') => who = Some(v),
                    _ => return (400, String::new()),
                },
                _ => return (400, String::new()),
            }
        }
        match crate::audit::Audit::new(self.hub.store()).list(since, who.as_deref(), limit) {
            Ok(rows) => (
                200,
                serde_json::Value::Array(rows.iter().map(crate::audit::json_value).collect())
                    .to_string(),
            ),
            Err(_) => (500, String::new()),
        }
    }

    fn metrics_on(&self) -> bool {
        self.hub.metrics_on()
    }

    fn hub_record(&self, path: &str, peer: Option<std::net::IpAddr>) -> Option<Vec<u8>> {
        self.hub.record_for_path(path, peer)
    }

    fn metrics(&self, bearer: Option<&str>, client: &Client) -> (u16, String) {
        // The token first: nobody but the owner, or a metrics token, makes the hub count anything (#562 review).
        let Some(token) = bearer else {
            return (401, String::new());
        };
        let now = crate::server::now_ms();
        // A try is counted when it starts and given back when it proves itself (ADR-0076 item 4): a burst of wrong tokens from one
        // address locks that address out of sign-in too. Per address only, so a stranger cannot lock the hub for everyone.
        let Ok(undo) = self.guard.attempt_undoable(client, Scope::AddressOnly, now) else {
            return (429, String::new());
        };
        // A metrics token is looked up among metrics tokens only, and anything else among sessions only.
        let allowed = if crate::metrics_token::looks_like(token) {
            crate::metrics_token::MetricsTokens::new(self.hub.store()).check(token, now)
        } else {
            match self.signin().access(token, now) {
                None => false,
                Some(a) if a.role != crate::users::Role::Owner => {
                    self.guard.undo(undo);
                    return (403, String::new());
                }
                Some(_) => true,
            }
        };
        if !allowed {
            return (401, String::new());
        }
        // Only this try's own count goes back: a valid token must not wipe the failures of sign-in guesses (review F1).
        self.guard.undo(undo);
        self.hub
            .metrics_text()
            .map_or((404, String::new()), |text| (200, text))
    }

    fn info(&self, client: &Client) -> serde_json::Value {
        let set = self.screen_password().is_set();
        serde_json::json!({ "passwordRequired": set && !client.is_local(), "passwordSet": set })
    }

    fn sign_in<'a>(
        &'a self,
        req: &'a crate::web::SignInRequest<'a>,
    ) -> crate::web::SessionReply<'a, crate::web::SignInReply> {
        Box::pin(self.code_sign_in(req))
    }

    fn pair_browser(
        &self,
        op: crate::web::BrowserPairOp<'_>,
        client: &Client,
    ) -> crate::web::BrowserPairReply {
        crate::pairing_net::browser_pair(&self.hub, op, client, |user| {
            let origin = format!("pair {}", client.describe());
            self.signin()
                .start_session_from(user, crate::server::now_ms(), &origin)
                .ok()
        })
    }

    fn end(&self, bearer: &str) -> u16 {
        let now = crate::server::now_ms();
        let signin = self.signin();
        let Some(access) = signin.access(bearer, now) else {
            return 401;
        };
        match signin.end(bearer) {
            Ok(_) => {
                // ADR-0088 Amendment A: a person who signs out ends their previews too, live connections included.
                self.hub.previews().end_user(&access.user);
                self.hub.record_access_audit(
                    &access.session,
                    now,
                    &access.user,
                    "sign_out",
                    crate::hub::AuditDisposition::Retry("ok"),
                    &crate::audit::Target::default(),
                );
                200
            }
            Err(_) => 500,
        }
    }

    fn account<'a>(
        &'a self,
        op: &'a str,
        bearer: Option<&'a str>,
        client: &'a Client,
        body: &'a serde_json::Value,
    ) -> crate::web::SessionReply<'a, (u16, String)> {
        Box::pin(self.account_op(op, bearer, client, body))
    }

    fn sessions(&self, bearer: Option<&str>) -> (u16, String) {
        let Some(token) = bearer else {
            return (401, String::new());
        };
        let now = crate::server::now_ms();
        let signin = self.signin();
        let Some(access) = signin.access(token, now) else {
            return (401, String::new());
        };
        match signin.own_sessions(token, now) {
            Ok(Some(rows)) => {
                let mut body = serde_json::json!({
                    "sessions": rows.iter().map(|r| serde_json::json!({
                        "id": r.handle,
                        "createdMs": r.created_ms,
                        "expiresMs": r.expires_ms,
                        "origin": r.origin,
                        "current": r.current,
                    })).collect::<Vec<_>>(),
                });
                if access.role == crate::users::Role::Owner {
                    if let Some(local) = self.loopback_only.get() {
                        body["loopbackOnly"] = serde_json::json!(local);
                    }
                }
                (200, body.to_string())
            }
            Ok(None) => (401, String::new()),
            Err(_) => (500, String::new()),
        }
    }

    fn end_session(&self, bearer: Option<&str>, id: &str) -> (u16, String) {
        let Some(token) = bearer else {
            return (401, String::new());
        };
        let now = crate::server::now_ms();
        let signin = self.signin();
        let Some(access) = signin.access(token, now) else {
            return (401, String::new());
        };
        if id.len() != 32 || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return (404, String::new());
        }
        match signin.end_own(token, id, now) {
            Ok(Some(ended)) => {
                // Its live connections end at their next check; its previews' at once (their tokens name the session).
                self.hub.previews().recheck();
                self.hub.record_access_audit(
                    &access.session,
                    now,
                    &access.user,
                    "session_end",
                    crate::hub::AuditDisposition::Retry("ok"),
                    &crate::audit::Target::of_node(&crate::audit::session_id(&ended)),
                );
                (200, "{}".to_string())
            }
            Ok(None) => (404, String::new()),
            Err(_) => (500, String::new()),
        }
    }

    fn preview_frame_src(&self, host: &str) -> Option<String> {
        self.hub.previews().frame_src(host)
    }

    fn preview_enter(
        &self,
        bearer: Option<&str>,
        host: &str,
        body: &serde_json::Value,
    ) -> (u16, String) {
        let now = crate::server::now_ms();
        // A session is a person who passed the screen password where it applies (ADR-0067): no password is asked again here.
        let Some(access) = bearer.and_then(|t| self.signin().access(t, now)) else {
            return (401, String::new());
        };
        let field = |k: &str| body.get(k).and_then(|v| v.as_str()).unwrap_or("");
        let (node, forward) = (field("node"), field("forward"));
        if node.is_empty() || forward.is_empty() || node.len() > 128 || forward.len() > 64 {
            return (400, String::new());
        }
        let store = self.hub.store();
        let device_user = |device: &str| -> Option<String> {
            let conn = store.lock().ok()?;
            conn.query_row(
                "SELECT user_id FROM user_devices WHERE device_id = ?1 AND revoked_ms = 0",
                [device],
                |r| r.get(0),
            )
            .ok()
        };
        // The row names the person, the machine, the forward, its port (once the entry is let in) and the outcome, never content.
        let audit = |outcome: &str, port: u16| {
            self.hub.record_access_audit(
                &access.session,
                now,
                &access.user,
                "preview.enter",
                if outcome == "ok" {
                    crate::hub::AuditDisposition::Retry(outcome)
                } else {
                    crate::hub::AuditDisposition::Once(outcome)
                },
                &crate::audit::Target::of_preview(node, forward, port),
            );
        };
        // ADR-0194: the desktop app's window says it is `mirrored`; only the literal `true` counts.
        let mirrored = body.get("mirrored").and_then(|v| v.as_bool()) == Some(true);
        match self.hub.previews().enter_with(
            &access.user,
            &session_key(bearer.unwrap_or("")),
            device_user,
            node,
            forward,
            host,
            mirrored,
        ) {
            Ok((port, ticket)) => {
                audit("ok", port);
                (
                    200,
                    serde_json::json!({ "port": port, "ticket": ticket }).to_string(),
                )
            }
            Err(r) => {
                audit(r.code, 0);
                (
                    r.status,
                    serde_json::json!({ "code": r.code, "reason": r.reason }).to_string(),
                )
            }
        }
    }
}

impl HubSessions {
    fn password_slot(&self, client: &Client) -> Option<tokio::sync::OwnedSemaphorePermit> {
        let slots = if client.is_local() {
            &self.owner_password_slot
        } else {
            &self.remote_password_slots
        };
        Arc::clone(slots).try_acquire_owned().ok()
    }

    /// A remote request needs a slot only when there is a hash to verify.
    fn remote_password_work(
        &self,
        client: &Client,
    ) -> Result<Option<(String, tokio::sync::OwnedSemaphorePermit)>, ()> {
        if client.is_local() {
            return Ok(None);
        }
        let stored = match self.screen_password().stored() {
            Ok(Some(s)) => s,
            Ok(None) => return Ok(None),
            Err(_) => return Err(()),
        };
        self.password_slot(client)
            .map(|slot| Some((stored, slot)))
            .ok_or(())
    }

    async fn password_job<T: Send + 'static>(
        slot: tokio::sync::OwnedSemaphorePermit,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        tokio::task::spawn_blocking(move || {
            // If the HTTP task goes away, the blocking work still owns the slot.
            let _slot = slot;
            work()
        })
        .await
        .ok()
    }

    async fn verify_screen_password(
        slot: tokio::sync::OwnedSemaphorePermit,
        stored: String,
        candidate: &str,
    ) -> Option<bool> {
        let candidate = candidate.to_owned();
        Self::password_job(slot, move || crate::password::verify(&stored, &candidate)).await
    }

    async fn code_sign_in(&self, req: &crate::web::SignInRequest<'_>) -> crate::web::SignInReply {
        use crate::web::SignInReply;
        let now = crate::server::now_ms();
        let client = req.client;
        let Ok(check) = self.remote_password_work(client) else {
            return SignInReply::Busy;
        };
        if let Err(wait_ms) = self.guard.attempt(client, Scope::All, now) {
            self.locked_out("sign_in", "code", client, now);
            return SignInReply::TooMany(wait_ms);
        }
        // The password is checked before the code, and whenever one is asked for, so the time taken says nothing about the code.
        if let Some((stored, slot)) = check {
            match Self::verify_screen_password(slot, stored, req.password.unwrap_or("")).await {
                Some(true) => {}
                Some(false) => {
                    self.audit_failure("sign_in", "code", client, now, WRONG_PASSWORD);
                    return SignInReply::Refused;
                }
                None => return SignInReply::Failed,
            }
        }
        match self
            .signin()
            .exchange(req.code, now, &format!("code {}", client.describe()))
        {
            Ok(t) => {
                self.guard.succeeded(client, Scope::All);
                SignInReply::Token(t)
            }
            Err(SignInError::BadCode) => {
                self.audit_failure("sign_in", "code", client, now, WRONG_CODE);
                SignInReply::Refused
            }
            Err(_) => SignInReply::Failed,
        }
    }

    async fn account_op(
        &self,
        op: &str,
        bearer: Option<&str>,
        client: &Client,
        body: &serde_json::Value,
    ) -> (u16, String) {
        let now = crate::server::now_ms();
        let Some(token) = bearer else {
            return (401, String::new());
        };
        let Some(access) = self.signin().access(token, now) else {
            return (401, String::new());
        };
        let text = |k: &str| body.get(k).and_then(|v| v.as_str());
        let audit = |action: &str, outcome: &str| {
            self.hub.record_access_audit(
                &access.session,
                now,
                &access.user,
                action,
                if outcome == "ok" {
                    crate::hub::AuditDisposition::Retry(outcome)
                } else {
                    crate::hub::AuditDisposition::Once(outcome)
                },
                &crate::audit::Target::of_node(&client.describe()),
            );
        };
        match op {
            // Setting or changing the screen password: the owner only, with the current one when there is one; every other
            // session ends.
            "password" => {
                if access.role != crate::users::Role::Owner {
                    return (403, String::new());
                }
                let Some(new) = text("password") else {
                    return (400, String::new());
                };
                if let Err(e) = crate::password::check_new(new) {
                    let code = match e {
                        PasswordError::TooLong => "password.too_long",
                        _ => "password.too_short",
                    };
                    return (400, serde_json::json!({ "code": code }).to_string());
                }
                let Some(slot) = self.password_slot(client) else {
                    return (503, String::new());
                };
                let Ok(stored) = self.screen_password().stored() else {
                    return (500, String::new());
                };
                let needs_current = stored.is_some();
                if needs_current && self.guard.attempt(client, Scope::All, now).is_err() {
                    self.hub.sign_in_locked_out(
                        Step {
                            action: "password_set",
                            how: "",
                            who: access.user.clone(),
                            session: access.session.clone(),
                            outcome: LOCKED_OUT,
                        },
                        client.bucket(),
                        &client.describe(),
                        now,
                    );
                    return (429, String::new());
                }
                let current = text("current").unwrap_or("").to_owned();
                let new = new.to_owned();
                let rounds = self.password_rounds;
                let expected = stored.clone();
                let result = Self::password_job(slot, move || {
                    if stored.is_some_and(|stored| !crate::password::verify(&stored, &current)) {
                        return None;
                    }
                    Some(crate::password::hash_with(&new, rounds))
                })
                .await;
                match result {
                    Some(Some(result)) => {
                        if needs_current {
                            self.guard.succeeded(client, Scope::All);
                        }
                        let Ok(hashed) = result else {
                            return (500, String::new());
                        };
                        // The hash, the other sessions' end and the unvouched passkeys' removal land together or not at all.
                        let Ok(committed) = crate::password::commit_change_if(
                            self.hub.store(),
                            expected.as_deref(),
                            &hashed,
                            &token_hash(token),
                        ) else {
                            return (500, String::new());
                        };
                        let Some(revoked) = committed else {
                            audit("password_set", WRONG_PASSWORD);
                            return (401, String::new());
                        };
                        audit("password_set", "ok");
                        // The other sessions ended: their previews end now too.
                        self.hub.previews().recheck();
                        (200, serde_json::json!({ "revoked": revoked }).to_string())
                    }
                    Some(None) => {
                        audit("password_set", WRONG_PASSWORD);
                        (401, String::new())
                    }
                    None => (500, String::new()),
                }
            }
            _ => (404, String::new()),
        }
    }

    /// The screen password for a step that a passkey could otherwise skip later: asked of a client on another machine when one is
    /// set, rate limited and audited like a sign-in. `Ok(true)` when the step is vouched for (the hub's own machine, or the right
    /// password); `Ok(false)` when no password is set and the client is elsewhere (such a passkey is dropped when a password is set).
    async fn remote_password(
        &self,
        client: &Client,
        body: &serde_json::Value,
        now: u64,
    ) -> Result<bool, (u16, String)> {
        if client.is_local() {
            return Ok(true);
        }
        let Some((stored, slot)) = self
            .remote_password_work(client)
            .map_err(|_| (503, String::new()))?
        else {
            return Ok(false);
        };
        if self.guard.attempt(client, Scope::All, now).is_err() {
            self.locked_out("passkey_add", "password", client, now);
            return Err((429, String::new()));
        }
        let candidate = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
        match Self::verify_screen_password(slot, stored, candidate).await {
            Some(true) => {}
            Some(false) => {
                self.audit_failure("passkey_add", "password", client, now, WRONG_PASSWORD);
                return Err((401, String::new()));
            }
            None => return Err((500, String::new())),
        }
        self.guard.succeeded(client, Scope::All);
        Ok(true)
    }

    async fn passkey_op(
        &self,
        op: &str,
        bearer: Option<&str>,
        host: &str,
        client: &Client,
        body: &serde_json::Value,
    ) -> (u16, String) {
        use crate::passkey::{self as pk, Purpose};
        let now = crate::server::now_ms();
        let store = self.hub.store();
        let field = |k: &str| {
            body.get(k)
                .and_then(|v| v.as_str())
                .and_then(pk::b64url_decode)
        };
        // Who is asking: a passkey belongs to the person whose session added it (ADR-0049), never to someone else.
        let who = bearer
            .and_then(|t| self.signin().access(t, now))
            .map(|a| (a.user != "owner").then_some(a.user));
        let signed_in = who.is_some();
        let json = |v: serde_json::Value| (200, v.to_string());
        match op {
            // Adding a passkey needs a signed-in session: the code (or another passkey) proved who is here. From another machine,
            // with a screen password set, it needs the password too: a passkey replaces the password, so a session token alone
            // (taken from a window) must not be able to make one (ADR-0067).
            "register-begin" | "register-finish" if signed_in => {
                let vouched = match self.remote_password(client, body, now).await {
                    Ok(v) => v,
                    Err(e) => return e,
                };
                if op == "register-begin" {
                    return match self.challenges.issue(Purpose::Register, client, now) {
                        Ok(c) => {
                            json(serde_json::json!({ "challenge": c, "rpId": pk::rp_id(host) }))
                        }
                        Err(_) => (500, String::new()),
                    };
                }
                let id = body.get("id").and_then(|v| v.as_str()).unwrap_or("");
                // The passkey and its vouch are stored together; one added without the password never inherits a vouch left by a
                // removed passkey with the same id.
                match (field("publicKey"), field("clientDataJSON")) {
                    (Some(key), Some(cd)) => {
                        match pk::register(
                            store,
                            &self.challenges,
                            host,
                            id,
                            &key,
                            &cd,
                            now,
                            who.as_ref().and_then(|u| u.as_deref()),
                            vouched,
                        ) {
                            Ok(()) => {
                                self.hub.replication().flush();
                                (200, "{}".into())
                            }
                            Err(pk::PasskeyError::Refused) => (403, String::new()),
                            Err(_) => (500, String::new()),
                        }
                    }
                    _ => (400, String::new()),
                }
            }
            "register-begin" | "register-finish" => (401, String::new()),
            "login-begin" => match (
                pk::ids(store),
                self.challenges.issue(Purpose::Login, client, now),
            ) {
                (Ok(ids), Ok(c)) => {
                    json(serde_json::json!({ "challenge": c, "rpId": pk::rp_id(host), "ids": ids }))
                }
                _ => (500, String::new()),
            },
            // A passkey assertion replaces the screen password for that device (ADR-0067): only the per-address limit applies,
            // so the owner can still get in while the global cap holds.
            "login-finish" => {
                let id = body.get("id").and_then(|v| v.as_str()).unwrap_or("");
                let (Some(auth), Some(cd), Some(sig)) = (
                    field("authenticatorData"),
                    field("clientDataJSON"),
                    field("signature"),
                ) else {
                    return (400, String::new());
                };
                if self.guard.attempt(client, Scope::AddressOnly, now).is_err() {
                    self.locked_out("sign_in", "passkey", client, now);
                    return (429, String::new());
                }
                match pk::login(store, &self.challenges, host, id, &auth, &cd, &sig, now) {
                    Ok(user) => match self.signin().start_session_from(
                        user.as_deref(),
                        now,
                        &format!("passkey {}", client.describe()),
                    ) {
                        Ok(t) => {
                            self.guard.succeeded(client, Scope::AddressOnly);
                            json(serde_json::json!({ "token": t }))
                        }
                        Err(_) => (500, String::new()),
                    },
                    Err(pk::PasskeyError::Refused) => {
                        self.hub.passkey_refused(
                            Step {
                                action: "sign_in",
                                how: "passkey",
                                who: "-".to_string(),
                                session: String::new(),
                                outcome: PASSKEY_REFUSED,
                            },
                            client.bucket(),
                            &format!("passkey {}", client.describe()),
                            now,
                        );
                        (401, String::new())
                    }
                    Err(_) => (500, String::new()),
                }
            }
            _ => (404, String::new()),
        }
    }
}

impl crate::server::ClientAuth for HubSessions {
    fn access_if_ready(&self, token: &str) -> Option<Option<crate::users::Access>> {
        self.signin()
            .access_if_ready(token, crate::server::now_ms())
    }

    fn check(&self, token: &str) -> bool {
        self.access(token).is_some()
    }

    fn access(&self, token: &str) -> Option<crate::users::Access> {
        self.signin().access(token, crate::server::now_ms())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn si(store: &SqliteStore) -> SignIn<'_> {
        SignIn::new(store, Arc::new(Lockout::new()))
    }

    /// ADR-0203: a sign-in's devices go with it, whichever way it ends, and nobody else's do.
    #[test]
    fn every_way_a_session_ends_takes_its_devices_with_it() {
        type End = fn(&SqliteStore, &str, &str);
        let ways: [(&str, usize, End); 10] = [
            ("end", 1, |s, t, _| assert!(si(s).end(t).unwrap())),
            ("end_own", 1, |s, t, keep| {
                assert!(si(s)
                    .end_own(keep, &session_handle(&token_hash(t)), 2)
                    .unwrap()
                    .is_some());
            }),
            ("revoke_others", 1, |s, _, keep| {
                assert_eq!(si(s).revoke_others(keep).unwrap(), 1);
            }),
            ("revoke_all", 0, |s, _, _| {
                assert_eq!(si(s).revoke_all().unwrap(), 2);
            }),
            ("password set", 0, |s, _, _| {
                crate::password::set_and_sign_out_all(s, "x", 1, None).unwrap();
            }),
            ("password changed", 1, |s, _, keep| {
                crate::password::set_and_sign_out_all(s, "x", 1, None).unwrap();
                put(s, keep);
                put(s, "other");
                crate::password::commit_change_if(s, Some("x"), "y", &token_hash(keep)).unwrap();
            }),
            ("expired at a check", 1, |s, t, _| {
                expire(s, t);
                assert!(!si(s).check(t, 2));
            }),
            ("expired at a passkey sign-in", 1, |s, t, _| {
                expire(s, t);
                si(s).start_session(2).unwrap();
            }),
            ("expired at a code", 1, |s, t, _| {
                expire(s, t);
                let code = si(s).create_code(2).unwrap();
                si(s).redeem(&code, 2).unwrap();
            }),
            ("person removed", 1, |s, t, _| {
                s.lock()
                    .unwrap()
                    .execute(
                        "UPDATE sessions SET user_id = 'eda' WHERE token_hash = ?1",
                        [token_hash(t)],
                    )
                    .unwrap();
                crate::users::Users::new(s).remove("eda").unwrap();
            }),
        ];
        for (way, left, end) in ways {
            let store = SqliteStore::open_in_memory().unwrap();
            // F518959: an ended one goes only by a confirmed clock.
            store.confirm_clock(true);
            put(&store, "gone");
            put(&store, "keep");
            end(&store, "gone", "keep");
            let conn = store.lock().unwrap();
            let devices: Vec<Vec<u8>> = conn
                .prepare("SELECT token_hash FROM session_devices")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            assert_eq!(devices, vec![token_hash("keep"); left], "{way}");
        }
    }

    /// A live session of the owner's with one device.
    fn put(store: &SqliteStore, token: &str) {
        let conn = store.lock().unwrap();
        conn.execute(
            "INSERT INTO sessions (token_hash, created_ms, expires_ms) VALUES (?1, 1, 9999999999999)",
            [token_hash(token)],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session_devices (token_hash, device_id) VALUES (?1, 'phone')",
            [token_hash(token)],
        )
        .unwrap();
    }

    fn expire(store: &SqliteStore, token: &str) {
        store
            .lock()
            .unwrap()
            .execute(
                "UPDATE sessions SET expires_ms = 1 WHERE token_hash = ?1",
                [token_hash(token)],
            )
            .unwrap();
    }

    #[test]
    fn a_session_key_prints_nothing_of_the_session() {
        let store = SqliteStore::open_in_memory().unwrap();
        let token = si(&store).start_session(1).unwrap();
        let access = si(&store).access(&token, 1).unwrap();
        assert_eq!(
            access.session_key.as_ref().map(|k| k.as_bytes().to_vec()),
            Some(token_hash(&token))
        );
        let said = format!("{access:?}");
        assert!(said.contains("SessionKey(..)"), "{said}");
        let hash = session_key(&token);
        assert!(!said.contains(&hash) && !said.contains(&format!("{:?}", token_hash(&token))));
    }

    #[test]
    fn a_busy_store_makes_no_access_decision() {
        let store = SqliteStore::open_in_memory().unwrap();
        let signin = si(&store);
        let token = signin.start_session(0).unwrap();
        let held = store.lock().unwrap();
        assert!(signin.access_if_ready(&token, 1).is_none());
        drop(held);
        assert!(signin.access_if_ready(&token, 1).flatten().is_some());
        assert!(signin.access_if_ready("wrong", 1).flatten().is_none());
    }

    #[test]
    fn a_ready_check_keeps_renewal_and_expiry_deletion() {
        let store = SqliteStore::open_in_memory().unwrap();
        let signin = si(&store);
        let token = signin.start_session(0).unwrap();
        let held = store.lock().unwrap();
        assert!(signin
            .access_if_ready(&token, SESSION_TTL_MS * 3 / 4)
            .is_none());
        drop(held);
        assert!(signin
            .access_if_ready(&token, SESSION_TTL_MS * 3 / 4)
            .flatten()
            .is_some());
        assert!(signin
            .access_if_ready(&token, SESSION_TTL_MS + 1)
            .flatten()
            .is_some());
        let expired = signin.start_session(0).unwrap();
        assert!(signin
            .access_if_ready(&expired, SESSION_TTL_MS)
            .flatten()
            .is_none());
        assert!(signin.access_if_ready(&expired, 1).flatten().is_none());
    }

    #[test]
    fn a_ready_check_reads_the_current_role_after_the_wait() {
        use crate::users::{Role, Users};
        let store = SqliteStore::open_in_memory().unwrap();
        let signin = si(&store);
        let user = Users::new(&store).add("Eda", Role::Viewer, 1).unwrap();
        let token = signin
            .redeem(&signin.create_code_for(Some(&user.id), 10).unwrap(), 11)
            .unwrap();
        let held = store.lock().unwrap();
        assert!(signin.access_if_ready(&token, 12).is_none());
        drop(held);
        Users::new(&store).set_role(&user.id, Role::Member).unwrap();
        assert_eq!(
            signin.access_if_ready(&token, 12).flatten().map(|a| a.role),
            Some(Role::Member)
        );
    }

    #[test]
    fn a_ready_check_observes_an_in_process_sign_out() {
        let store = SqliteStore::open_in_memory().unwrap();
        let signin = si(&store);
        let token = signin.start_session(0).unwrap();
        let held = store.lock().unwrap();
        assert!(signin.access_if_ready(&token, 1).is_none());
        drop(held);
        assert_eq!(signin.revoke_all().unwrap(), 1);
        assert!(signin.access_if_ready(&token, 1).unwrap().is_none());
    }

    #[test]
    fn using_a_session_extends_it() {
        let store = SqliteStore::open_in_memory().unwrap();
        let s = si(&store);
        let code = s.create_code(0).unwrap();
        let token = s.redeem(&code, 1_000).unwrap();
        // Used after more than half of its term: it runs a full term again from then.
        let later = SESSION_TTL_MS * 3 / 4;
        assert!(s.check(&token, later));
        assert!(
            s.check(&token, SESSION_TTL_MS + 2_000),
            "alive after its first deadline: it was extended"
        );
        // Not used again: it ends one full term after that use, not at its first deadline, and not later.
        assert!(
            !s.check(&token, later + SESSION_TTL_MS + 5_000),
            "but not for ever"
        );
        let code = s.create_code(later).unwrap();
        let other = s.redeem(&code, later).unwrap();
        assert!(
            s.check(&other, later + SESSION_TTL_MS - 1_000),
            "a fresh session lasts a full term"
        );
    }

    #[test]
    fn a_code_is_exchanged_once_for_a_session_that_expires() {
        let store = SqliteStore::open_in_memory().unwrap();
        let s = si(&store);
        let code = s.create_code(0).unwrap();
        let token = s.redeem(&code.to_lowercase(), 1_000).unwrap();
        assert_eq!(token.len(), 32);
        assert!(s.check(&token, 2_000));
        assert!(!s.check("nope", 2_000));
        assert!(!s.check(&token, SESSION_TTL_MS + 2_000), "sessions expire");
        assert_eq!(
            s.redeem(&code, 3_000),
            Err(SignInError::BadCode),
            "single use"
        );
    }

    #[test]
    fn f385_an_expired_signin_code_cannot_return_after_clock_rollback() {
        let control_store = SqliteStore::open_in_memory().unwrap();
        let control = si(&control_store);
        let fresh = control.create_code(0).unwrap();
        assert!(control.exchange(&fresh, CODE_TTL_MS - 1, "").is_ok());
        println!("CONTROL OK");

        let store = SqliteStore::open_in_memory().unwrap();
        let signin = si(&store);
        let code = signin.create_code(0).unwrap();
        assert_eq!(
            signin.exchange(&code, CODE_TTL_MS, ""),
            Err(SignInError::BadCode)
        );
        let actual = signin.exchange(&code, 1, "").map(|_| ());
        println!("EXPECTED: Err(BadCode)");
        println!("ACTUAL: {actual:?}");
        if actual == Err(SignInError::BadCode) {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert_eq!(actual, Err(SignInError::BadCode));
    }

    #[test]
    fn verifies_f385_signin_code_expiry_boundaries() {
        let fresh_store = SqliteStore::open_in_memory().unwrap();
        let fresh = si(&fresh_store);
        let code = fresh.create_code(0).unwrap();
        assert!(fresh.exchange(&code, CODE_TTL_MS - 1, "").is_ok());

        let exact_store = SqliteStore::open_in_memory().unwrap();
        let exact = si(&exact_store);
        let code = exact.create_code(0).unwrap();
        assert_eq!(
            exact.exchange(&code, CODE_TTL_MS, ""),
            Err(SignInError::BadCode)
        );
        assert_eq!(exact.exchange(&code, 1, ""), Err(SignInError::BadCode));

        let late_store = SqliteStore::open_in_memory().unwrap();
        let late = si(&late_store);
        let code = late.create_code(0).unwrap();
        assert_eq!(
            late.exchange(&code, CODE_TTL_MS + 500, ""),
            Err(SignInError::BadCode)
        );
        assert_eq!(late.exchange(&code, 2, ""), Err(SignInError::BadCode));
        assert_eq!(late.exchange("unknown", 2, ""), Err(SignInError::BadCode));
        println!("FIX VERIFIED");
    }

    #[test]
    fn f386_an_expired_session_cannot_return_after_clock_rollback() {
        let store = SqliteStore::open_in_memory().unwrap();
        let signin = si(&store);
        let control = signin.start_session(0).unwrap();
        assert!(signin.check(&control, 1));
        assert!(!signin.check("unknown", 1));
        println!("CONTROL OK");

        let target = signin.start_session(0).unwrap();
        assert!(!signin.check(&target, SESSION_TTL_MS));
        let actual = signin.check(&target, 1);
        println!("EXPECTED: false");
        println!("ACTUAL: {actual}");
        if !actual {
            println!("PROBLEM NOT REPRODUCED");
        } else {
            println!("PROBLEM CONFIRMED");
        }
        assert!(!actual);
    }

    /// F518959: a clock that reads past a session's end for a moment holds it, whether the session is used then or only somebody signs in:
    /// refused until the clock is confirmed, whatever it reads, and then judged by it.
    #[test]
    fn a_clock_that_reads_ahead_for_a_moment_signs_nobody_out_for_good() {
        let count = |store: &SqliteStore| -> i64 {
            let conn = store.lock().unwrap();
            conn.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0))
                .unwrap()
        };
        for used_then in [true, false] {
            let store = SqliteStore::open_in_memory().unwrap();
            let signin = si(&store);
            let session = signin.start_session(0).unwrap();
            let ahead = SESSION_TTL_MS + 5;
            if used_then {
                assert!(!signin.check(&session, ahead));
                assert!(signin.access(&session, ahead).is_none());
            } else {
                signin.start_session(ahead).unwrap();
            }
            // Set back, and not confirmed: not accepted, and no reader takes it as live.
            assert!(!signin.check(&session, 1), "{used_then}");
            assert!(signin.access(&session, 1).is_none());
            assert!(signin.own_sessions(&session, 1).unwrap().is_none());
            store.confirm_clock(true);
            assert!(signin.check(&session, 2), "{used_then}");
            assert!(signin.access(&session, 2).is_some());
            store.confirm_clock(false);
            assert!(signin.check(&session, 3), "and is an ordinary one again");
        }
        // Held, and the confirmed clock says it is over: gone, by its use and by a sign-in.
        for used_then in [true, false] {
            let store = SqliteStore::open_in_memory().unwrap();
            let signin = si(&store);
            let session = signin.start_session(0).unwrap();
            assert!(!signin.check(&session, SESSION_TTL_MS));
            assert_eq!(count(&store), 1);
            store.confirm_clock(true);
            if used_then {
                assert!(!signin.check(&session, SESSION_TTL_MS + 1));
                assert_eq!(count(&store), 0);
            } else {
                signin.start_session(SESSION_TTL_MS + 1).unwrap();
                assert_eq!(count(&store), 1, "only the new one");
            }
            assert!(!signin.check(&session, 1));
        }
    }

    #[test]
    fn verifies_f386_session_expiry_boundaries() {
        let store = SqliteStore::open_in_memory().unwrap();
        let signin = si(&store);

        let fresh = signin.start_session(0).unwrap();
        assert!(signin.check(&fresh, SESSION_TTL_MS - 1));

        let exact = signin.start_session(0).unwrap();
        assert!(!signin.check(&exact, SESSION_TTL_MS));
        assert!(!signin.check(&exact, 1));

        let late = signin.start_session(0).unwrap();
        assert!(!signin.check(&late, SESSION_TTL_MS + 500));
        assert!(!signin.check(&late, 2));

        let extended = signin.start_session(0).unwrap();
        assert!(signin.check(&extended, SESSION_TTL_MS * 3 / 4));
        assert!(signin.check(&extended, SESSION_TTL_MS + 1));
        println!("FIX VERIFIED");
    }

    #[test]
    fn each_session_has_its_own_id_in_the_audit_trail() {
        // L16: two windows of the same person are told apart by their session's short id, on the sign-in row and on what they do.
        let store = SqliteStore::open_in_memory().unwrap();
        let s = si(&store);
        let a = s.redeem(&s.create_code(0).unwrap(), 1_000).unwrap();
        let b = s.start_session(1_100).unwrap();
        let (ida, idb) = (
            s.access(&a, 2_000).unwrap().session,
            s.access(&b, 2_000).unwrap().session,
        );
        assert_eq!(ida.len(), 6);
        assert!(ida.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(ida, idb);
        assert!(!a.contains(&ida), "the id is not part of the token");
        let audit = crate::audit::Audit::new(&store);
        audit
            .record_in(&ida, 3_000, "owner", "AgentStop", "n1", "sent")
            .unwrap();
        let rows = audit.list(0, None, 10).unwrap();
        let sessions: Vec<(&str, &str)> = rows
            .iter()
            .map(|r| (r.action.as_str(), r.session.as_str()))
            .collect();
        assert_eq!(
            sessions,
            [
                ("sign_in", ida.as_str()),
                ("sign_in", idb.as_str()),
                ("AgentStop", ida.as_str())
            ]
        );
        let conn = store.lock().unwrap();
        assert!(
            conn.execute(
                "UPDATE audit SET session = 'x' WHERE action = 'AgentStop'",
                []
            )
            .is_err(),
            "the session of a row is as fixed as the rest of it"
        );
    }

    #[test]
    fn expired_codes_and_guessing_are_refused_alike_and_locked_out() {
        let store = SqliteStore::open_in_memory().unwrap();
        let s = si(&store);
        let code = s.create_code(0).unwrap();
        assert_eq!(s.redeem(&code, CODE_TTL_MS + 1), Err(SignInError::BadCode));
        for _ in 1..crate::enroll::MAX_FAILURES {
            assert_eq!(s.redeem("AAAA-AAAA", 10), Err(SignInError::BadCode));
        }
        let fresh = s.create_code(20).unwrap();
        // Five misses in a row (the expired code counted): even a valid code is refused until the lockout passes.
        assert!(matches!(
            s.redeem(&fresh, 30),
            Err(SignInError::LockedOut { .. })
        ));
        let after = crate::enroll::LOCKOUT_MS + 1_000;
        assert!(s.redeem(&fresh, after).is_ok());
    }

    #[test]
    fn sign_out_everywhere_ends_all_sessions_and_only_hashes_are_stored() {
        let store = SqliteStore::open_in_memory().unwrap();
        let s = si(&store);
        let token = s.redeem(&s.create_code(0).unwrap(), 1).unwrap();
        let stored: Vec<u8> = store
            .lock()
            .unwrap()
            .query_row("SELECT token_hash FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert!(!String::from_utf8_lossy(&stored).contains(&token));
        assert_eq!(s.revoke_all().unwrap(), 1);
        assert!(!s.check(&token, 2));
    }

    #[test]
    fn a_code_made_for_a_person_gives_a_session_with_their_role_and_removing_them_ends_it() {
        use crate::users::{Role, Users};
        let store = SqliteStore::open_in_memory().unwrap();
        let signin = si(&store);
        let user = Users::new(&store).add("Eda", Role::Viewer, 1).unwrap();
        let token = signin
            .redeem(&signin.create_code_for(Some(&user.id), 10).unwrap(), 11)
            .unwrap();
        assert_eq!(
            signin.access(&token, 12).map(|a| a.role),
            Some(Role::Viewer)
        );
        // The owner's code has no person: the owner's role, as before.
        let owner = signin.redeem(&signin.create_code(10).unwrap(), 11).unwrap();
        assert_eq!(signin.access(&owner, 12).map(|a| a.role), Some(Role::Owner));
        Users::new(&store).set_role(&user.id, Role::Member).unwrap();
        assert_eq!(
            signin.access(&token, 12).map(|a| a.role),
            Some(Role::Member)
        );
        Users::new(&store).remove(&user.id).unwrap();
        assert_eq!(signin.access(&token, 12), None);
        assert_eq!(signin.access("not-a-token", 12), None);
    }

    /// ADR-0067 Amendment A, A5.1 (pairing.md section 6): a browser signing in by the owner's approval, through the hub's own session
    /// API (what the HTTP routes call).
    mod browser_pair {
        use super::super::*;
        use super::si;
        use crate::password::Client;
        use crate::web::{BrowserPairOp as Op, SessionApi};

        fn hub() -> (Arc<crate::hub::Hub>, HubSessions) {
            let hub =
                Arc::new(crate::hub::Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
            hub.pairing().enable([1; 32]);
            let api = HubSessions::new(Arc::clone(&hub));
            (hub, api)
        }

        fn away(last: u8) -> Client {
            Client::new(
                Some([203, 0, 113, last].into()),
                "Mozilla/5.0 (Macintosh) Chrome/140.0",
            )
        }

        fn json(r: &crate::web::BrowserPairReply) -> serde_json::Value {
            serde_json::from_str(&r.body).unwrap_or(serde_json::Value::Null)
        }

        fn ask(api: &HubSessions, last: u8) -> (String, String, String) {
            let r = api.pair_browser(
                Op::Ask {
                    name: "Chrome on Mac",
                    device: None,
                },
                &away(last),
            );
            assert_eq!(r.status, 200, "{}", r.body);
            assert!(r.session.is_none());
            let v = json(&r);
            (
                v["pairId"].as_str().unwrap().to_string(),
                v["number"].as_str().unwrap().to_string(),
                v["pollToken"].as_str().unwrap().to_string(),
            )
        }

        fn approve(hub: &crate::hub::Hub, id: &str, user: &str) {
            let bytes: Vec<u8> = (0..16)
                .map(|i| u8::from_str_radix(&id[2 * i..2 * i + 2], 16).unwrap())
                .collect();
            let now = crate::pairing_net::mono();
            hub.pairing()
                .with(|p| p.approve_as(now, &bytes, false, user))
                .unwrap();
        }

        #[test]
        fn the_session_is_made_by_the_one_poll_that_proves_the_token_after_the_owner_approved() {
            let (hub, api) = hub();
            let (id, number, token) = ask(&api, 1);
            assert_eq!(number.len(), 6);
            // Not approved yet: the poll says pending, and no session is made.
            let r = api.pair_browser(
                Op::Poll {
                    id: &id,
                    token: &token,
                },
                &away(1),
            );
            assert_eq!(
                (r.status, json(&r)["pending"].clone()),
                (200, serde_json::json!(true))
            );
            assert!(r.session.is_none());
            assert_eq!(count_sessions(&hub), 0);
            approve(&hub, &id, "owner");
            std::thread::sleep(std::time::Duration::from_millis(2_100));
            let r = api.pair_browser(
                Op::Poll {
                    id: &id,
                    token: &token,
                },
                &away(1),
            );
            assert_eq!(r.status, 200);
            assert_eq!(json(&r)["outcome"], "approved");
            let session = r.session.clone().expect("the session, once");
            assert!(
                !r.body.contains(&session),
                "the token is in the header, never in the body"
            );
            assert!(si(hub.store()).check(&session, crate::server::now_ms()));
            assert_eq!(count_sessions(&hub), 1);
            // Collected: the same poll again finds nothing and makes nothing.
            std::thread::sleep(std::time::Duration::from_millis(2_100));
            let again = api.pair_browser(
                Op::Poll {
                    id: &id,
                    token: &token,
                },
                &away(1),
            );
            assert_eq!(again.status, 404);
            assert!(again.session.is_none());
            assert_eq!(count_sessions(&hub), 1);
        }

        fn count_sessions(hub: &crate::hub::Hub) -> i64 {
            hub.store()
                .lock()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
                .unwrap()
        }

        #[test]
        fn nothing_is_made_for_a_wrong_token_a_denied_request_or_an_approval_nobody_collects() {
            let (hub, api) = hub();
            let (id, _, token) = ask(&api, 1);
            approve(&hub, &id, "owner");
            let wrong = "f".repeat(64);
            let r = api.pair_browser(
                Op::Poll {
                    id: &id,
                    token: &wrong,
                },
                &away(2),
            );
            assert_eq!((r.status, r.session.is_none()), (404, true));
            // A cancel with the wrong token does nothing; with the right one it ends the request.
            let r = api.pair_browser(
                Op::Cancel {
                    id: &id,
                    token: &wrong,
                },
                &away(2),
            );
            assert_eq!(r.status, 404);
            let r = api.pair_browser(
                Op::Cancel {
                    id: &id,
                    token: &token,
                },
                &away(1),
            );
            assert_eq!(r.status, 200);
            assert_eq!(
                count_sessions(&hub),
                0,
                "an approval nobody collected leaves no session"
            );
            let r = api.pair_browser(
                Op::Poll {
                    id: &id,
                    token: &token,
                },
                &away(1),
            );
            assert_eq!(r.status, 404);
            // A denied request is told as denied, with no session.
            let (id2, _, token2) = ask(&api, 3);
            let bytes: Vec<u8> = (0..16)
                .map(|i| u8::from_str_radix(&id2[2 * i..2 * i + 2], 16).unwrap())
                .collect();
            let now = crate::pairing_net::mono();
            hub.pairing().with(|p| p.deny(now, &bytes)).unwrap();
            let r = api.pair_browser(
                Op::Poll {
                    id: &id2,
                    token: &token2,
                },
                &away(3),
            );
            assert_eq!(json(&r)["outcome"], "denied");
            assert!(r.session.is_none());
            assert_eq!(count_sessions(&hub), 0);
        }

        #[test]
        fn a_refused_extra_request_says_too_many_and_makes_no_card() {
            let (hub, api) = hub();
            ask(&api, 1);
            // The same address again: one pending request each.
            let r = api.pair_browser(
                Op::Ask {
                    name: "Edge",
                    device: None,
                },
                &away(1),
            );
            assert_eq!(r.status, 429);
            assert_eq!(json(&r)["error"], "pair.limit");
            assert!(r.retry_after.is_some_and(|s| s >= 1));
            for last in [2, 3] {
                ask(&api, last);
            }
            let r = api.pair_browser(
                Op::Ask {
                    name: "Firefox",
                    device: None,
                },
                &away(4),
            );
            assert_eq!(
                (r.status, json(&r)["error"].clone()),
                (429, serde_json::json!("pair.limit"))
            );
            let now = crate::pairing_net::mono();
            assert_eq!(hub.pairing().with(|p| p.cards(now).0.len()), 3);
        }

        #[test]
        fn bad_ids_and_bad_names_are_refused_the_same_way_as_unknown_requests() {
            let (_hub, api) = hub();
            for id in ["", "zz", "00", &"0".repeat(32), &"é".repeat(16)] {
                let r = api.pair_browser(
                    Op::Poll {
                        id,
                        token: &"0".repeat(64),
                    },
                    &away(9),
                );
                assert_eq!(r.status, 404, "{id}");
                assert_eq!(json(&r)["error"], "pair.unknown");
            }
            let r = api.pair_browser(
                Op::Ask {
                    name: "line\nbreak",
                    device: None,
                },
                &away(5),
            );
            assert_eq!(r.status, 400);
        }

        #[test]
        fn a_hub_that_does_not_pair_answers_404_and_the_audit_trail_holds_no_secret() {
            let hub =
                Arc::new(crate::hub::Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
            let api = HubSessions::new(Arc::clone(&hub));
            assert_eq!(
                api.pair_browser(
                    Op::Ask {
                        name: "Chrome",
                        device: None
                    },
                    &away(1)
                )
                .status,
                404
            );
            let (hub, api) = self::hub();
            let (id, number, token) = ask(&api, 1);
            approve(&hub, &id, "owner");
            std::thread::sleep(std::time::Duration::from_millis(100));
            let r = api.pair_browser(
                Op::Poll {
                    id: &id,
                    token: &token,
                },
                &away(1),
            );
            let session = r.session.unwrap();
            let rows = crate::audit::Audit::new(hub.store())
                .list(0, None, 100)
                .unwrap();
            let text = rows
                .iter()
                .map(|e| {
                    format!(
                        "{} {} {} {} {}",
                        e.who, e.session, e.action, e.node, e.outcome
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                text.contains("pair.request") && text.contains("pair.issued"),
                "{text}"
            );
            assert!(text.contains("pair:203.0.113.1"), "{text}");
            for secret in [&token, &number, &session] {
                assert!(!text.contains(secret.as_str()), "{secret} in {text}");
            }
            let _ = hub;
        }
    }

    mod screen_password {
        use super::super::*;
        use super::si;
        use crate::password::{Client, ScreenPassword, ADDRESS_FREE_FAILURES};
        use crate::web::{SessionApi, SignInReply, SignInRequest};

        const PW: &str = "correct horse battery";

        fn hub() -> (Arc<crate::hub::Hub>, HubSessions) {
            let hub =
                Arc::new(crate::hub::Hub::open(SqliteStore::open_in_memory().unwrap()).unwrap());
            let api = HubSessions::new(Arc::clone(&hub)).with_password_rounds(1_000);
            (hub, api)
        }

        fn code(hub: &crate::hub::Hub) -> String {
            si(hub.store())
                .create_code(crate::server::now_ms())
                .unwrap()
        }

        fn away(last: u8) -> Client {
            Client::new(
                Some([203, 0, 113, last].into()),
                "Mozilla/5.0 (Android 15) Firefox/140.0",
            )
        }

        fn home() -> Client {
            Client::new(Some("127.0.0.1".parse().unwrap()), "")
        }

        async fn sign_in(
            api: &HubSessions,
            code: &str,
            password: Option<&str>,
            client: &Client,
        ) -> SignInReply {
            api.sign_in(&SignInRequest {
                code,
                password,
                client,
            })
            .await
        }

        fn token(r: SignInReply) -> Option<String> {
            match r {
                SignInReply::Token(t) => Some(t),
                _ => None,
            }
        }

        #[tokio::test]
        async fn a_wrong_code_audit_failure_is_counted_without_a_second_write() {
            let (hub, api) = hub();
            hub.store().fail_next_audit_insert_for_test();
            assert!(matches!(
                sign_in(&api, "WRONG", None, &away(7)).await,
                SignInReply::Refused
            ));
            assert_eq!(hub.audit_rows_delayed(), 0);
            assert_eq!(hub.audit_rows_lost(), 1);
            assert!(crate::audit::Audit::new(hub.store())
                .list(0, None, 10)
                .unwrap()
                .is_empty());
        }

        #[tokio::test]
        async fn remote_saturation_leaves_owner_capacity_and_skips_jobs_without_a_hash() {
            let (hub, api) = hub();
            let remote = away(1);
            let local = home();
            let _busy = Arc::clone(&api.remote_password_slots)
                .try_acquire_many_owned(PASSWORD_JOBS as u32)
                .unwrap();
            let owner = token(sign_in(&api, &code(&hub), None, &remote).await).unwrap();
            let no_password = serde_json::json!({});
            assert_eq!(
                register(&api, &owner, &remote, no_password.clone()).await,
                200
            );

            ScreenPassword::with_iterations(hub.store(), 1_000)
                .set(PW)
                .unwrap();
            let change = serde_json::json!({"password":"new screen password","current":PW});
            assert_eq!(
                api.account("password", Some("invalid"), &remote, &change)
                    .await
                    .0,
                401
            );
            assert_eq!(register(&api, "invalid", &remote, no_password).await, 401);
            assert_eq!(
                api.account("password", Some(&owner), &remote, &change)
                    .await
                    .0,
                503
            );
            assert_eq!(
                register(&api, &owner, &remote, serde_json::json!({"password": PW})).await,
                503
            );
            let c = code(&hub);
            assert!(matches!(
                sign_in(&api, &c, Some(PW), &remote).await,
                SignInReply::Busy
            ));
            assert!(token(sign_in(&api, &c, None, &local).await).is_some());
            assert_eq!(
                api.account("password", Some(&owner), &local, &change)
                    .await
                    .0,
                200
            );
            assert!(ScreenPassword::new(hub.store()).verify("new screen password"));
        }

        #[tokio::test]
        async fn unreadable_screen_password_fails_closed_for_remote_signin_and_password_change() {
            use crate::store::EventStore as _;
            let (hub, api) = hub();
            let remote = away(10);
            let local = home();
            hub.store()
                .set_setting("screen_password", &[0xff, 0xfe])
                .unwrap();
            let c = code(&hub);
            assert!(matches!(
                sign_in(&api, &c, None, &remote).await,
                SignInReply::Busy
            ));
            let owner = token(sign_in(&api, &c, None, &local).await).unwrap();
            let change = serde_json::json!({"password": "new screen password"});
            assert_eq!(
                api.account("password", Some(&owner), &remote, &change)
                    .await
                    .0,
                500
            );
        }

        #[tokio::test]
        async fn account_password_change_returns_500_when_drop_unvouched_passkeys_fails() {
            use crate::store::EventStore as _;
            let (hub, api) = hub();
            let local = home();
            hub.store()
                .set_setting("passkeys_vouched", &[0xff, 0xfe])
                .unwrap();
            let c = code(&hub);
            let owner = token(sign_in(&api, &c, None, &local).await).unwrap();
            let change = serde_json::json!({"password": "new screen password"});
            assert_eq!(
                api.account("password", Some(&owner), &local, &change)
                    .await
                    .0,
                500
            );
        }

        /// Codex review of #1027: a password change that fails part way changes nothing. The new hash, the other sessions' end and
        /// the unvouched passkeys' removal are one transaction, so a 500 never leaves the new password stored with the old sessions.
        #[tokio::test]
        async fn a_password_change_that_fails_part_way_keeps_the_old_password_and_sessions() {
            use crate::store::EventStore as _;
            let (hub, api) = hub();
            let local = home();
            ScreenPassword::with_iterations(hub.store(), 1_000)
                .set("old screen password")
                .unwrap();
            let owner = token(sign_in(&api, &code(&hub), None, &local).await).unwrap();
            let other = token(sign_in(&api, &code(&hub), None, &local).await).unwrap();
            hub.store()
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO passkeys (id, public_key, sign_count, created_ms) VALUES ('unvouched', x'00', 0, 1)",
                    [],
                )
                .unwrap();
            hub.store()
                .set_setting("passkeys_vouched", &[0xff, 0xfe])
                .unwrap();
            let change = serde_json::json!({"password": "new screen password", "current": "old screen password"});
            assert_eq!(
                api.account("password", Some(&owner), &local, &change)
                    .await
                    .0,
                500
            );
            let screen = ScreenPassword::new(hub.store());
            assert!(screen.verify("old screen password"));
            assert!(!screen.verify("new screen password"));
            assert!(api.signin().check(&other, crate::server::now_ms()));
            let kept: i64 = hub
                .store()
                .lock()
                .unwrap()
                .query_row(
                    "SELECT COUNT(*) FROM passkeys WHERE id = 'unvouched'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(kept, 1);
        }

        /// Codex review of #1027: a passkey whose vouch cannot be stored is not added either (the credential and its vouch are one
        /// transaction), so a 500 never leaves a passkey behind that the next password change would treat as never vouched.
        #[tokio::test]
        async fn a_passkey_whose_vouch_cannot_be_stored_is_not_added() {
            use crate::store::EventStore as _;
            use ring::signature::KeyPair as _;
            let (hub, api) = hub();
            let owner = token(sign_in(&api, &code(&hub), None, &home()).await).unwrap();
            let (status, begun) = api
                .passkey(
                    "register-begin",
                    Some(&owner),
                    "hub.example",
                    &home(),
                    &serde_json::json!({}),
                )
                .await;
            assert_eq!(status, 200);
            let challenge = serde_json::from_str::<serde_json::Value>(&begun).unwrap()["challenge"]
                .as_str()
                .unwrap()
                .to_string();
            let rng = ring::rand::SystemRandom::new();
            let pkcs8 = ring::signature::EcdsaKeyPair::generate_pkcs8(
                &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
                &rng,
            )
            .unwrap();
            let pair = ring::signature::EcdsaKeyPair::from_pkcs8(
                &ring::signature::ECDSA_P256_SHA256_ASN1_SIGNING,
                pkcs8.as_ref(),
                &rng,
            )
            .unwrap();
            let mut spki = crate::passkey::SPKI_P256_PREFIX.to_vec();
            spki.extend_from_slice(pair.public_key().as_ref());
            let cd = serde_json::json!({"type": "webauthn.create", "challenge": challenge, "origin": "https://hub.example"})
                .to_string();
            hub.store()
                .set_setting("passkeys_vouched", &[0xff, 0xfe])
                .unwrap();
            let finish = serde_json::json!({
                "id": "pk-new",
                "publicKey": crate::passkey::b64url_encode(&spki),
                "clientDataJSON": crate::passkey::b64url_encode(cd.as_bytes()),
            });
            let (status, _) = api
                .passkey(
                    "register-finish",
                    Some(&owner),
                    "hub.example",
                    &home(),
                    &finish,
                )
                .await;
            assert_eq!(status, 500);
            let added: i64 = hub
                .store()
                .lock()
                .unwrap()
                .query_row(
                    "SELECT COUNT(*) FROM passkeys WHERE id = 'pk-new'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(added, 0);
        }

        #[tokio::test]
        async fn a_blocking_password_job_holds_its_slot_after_the_caller_is_cancelled() {
            let (_hub, api) = hub();
            let client = home();
            let slot = api.password_slot(&client).unwrap();
            let (started, running) = tokio::sync::oneshot::channel();
            let (release, released) = std::sync::mpsc::channel();
            let job = tokio::spawn(HubSessions::password_job(slot, move || {
                started.send(()).unwrap();
                released
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap();
            }));
            running.await.unwrap();
            job.abort();
            assert!(job.await.unwrap_err().is_cancelled());
            assert!(api.password_slot(&client).is_none());
            release.send(()).unwrap();
            assert!(api.owner_password_slot.acquire().await.is_ok());
        }

        #[tokio::test]
        async fn without_a_password_a_code_is_enough_from_anywhere() {
            let (hub, api) = hub();
            assert_eq!(
                api.info(&away(1)),
                serde_json::json!({"passwordRequired": false, "passwordSet": false})
            );
            assert!(token(sign_in(&api, &code(&hub), None, &away(1)).await).is_some());
            assert!(token(sign_in(&api, &code(&hub), None, &home()).await).is_some());
        }

        #[tokio::test]
        async fn another_machine_needs_the_password_and_the_hubs_own_does_not() {
            let (hub, api) = hub();
            ScreenPassword::with_iterations(hub.store(), 1_000)
                .set(PW)
                .unwrap();
            assert_eq!(api.info(&away(1))["passwordRequired"], true);
            assert_eq!(api.info(&home())["passwordRequired"], false);
            assert_eq!(api.info(&home())["passwordSet"], true);
            let c = code(&hub);
            assert!(matches!(
                sign_in(&api, &c, None, &away(1)).await,
                SignInReply::Refused
            ));
            assert!(matches!(
                sign_in(&api, &c, Some("wrong one!"), &away(1)).await,
                SignInReply::Refused
            ));
            // A wrong password does not spend the code: the owner can type it again.
            let t = token(sign_in(&api, &c, Some(PW), &away(1)).await).unwrap();
            assert!(api.signin().check(&t, crate::server::now_ms()));
            // The owner at the machine is never asked.
            assert!(token(sign_in(&api, &code(&hub), None, &home()).await).is_some());
            // The right password with a wrong code is refused the same way.
            assert!(matches!(
                sign_in(&api, "AAAA-AAAA", Some(PW), &away(2)).await,
                SignInReply::Refused
            ));
            // Every step is in the audit trail with where it came from; the password never is.
            let rows = crate::audit::Audit::new(hub.store())
                .list(0, None, 50)
                .unwrap();
            let seen: Vec<(String, String)> = rows
                .iter()
                .map(|r| (r.node.clone(), r.outcome.clone()))
                .collect();
            assert!(
                seen.contains(&(
                    "code 203.0.113.1 firefox/android".into(),
                    "signin.wrong_password".into()
                )),
                "{seen:?}"
            );
            assert!(
                seen.contains(&("code 203.0.113.1 firefox/android".into(), "ok".into())),
                "{seen:?}"
            );
            assert!(
                seen.contains(&("code 127.0.0.1".into(), "ok".into())),
                "{seen:?}"
            );
            assert!(
                seen.contains(&(
                    "code 203.0.113.2 firefox/android".into(),
                    "signin.wrong_code".into()
                )),
                "{seen:?}"
            );
            assert!(!format!("{rows:?}").contains(PW));
        }

        #[tokio::test]
        async fn guessing_from_one_address_locks_it_out_but_not_the_owner_at_the_machine() {
            let (hub, api) = hub();
            ScreenPassword::with_iterations(hub.store(), 1_000)
                .set(PW)
                .unwrap();
            let c = code(&hub);
            for _ in 0..ADDRESS_FREE_FAILURES {
                assert!(matches!(
                    sign_in(&api, &c, Some("guess guess"), &away(9)).await,
                    SignInReply::Refused
                ));
            }
            // Locked: even the right password and code are refused, as "too many".
            assert!(matches!(
                sign_in(&api, &c, Some(PW), &away(9)).await,
                SignInReply::TooMany(ms) if ms > 0 && ms <= crate::password::FIRST_LOCKOUT_MS
            ));
            assert!(
                token(sign_in(&api, &c, Some(PW), &away(10)).await).is_some(),
                "another address"
            );
            assert!(
                token(sign_in(&api, &code(&hub), None, &home()).await).is_some(),
                "the owner"
            );
            let rows = crate::audit::Audit::new(hub.store())
                .list(0, None, 50)
                .unwrap();
            assert!(rows.iter().any(|r| r.outcome == "signin.locked_out"));
        }

        /// How many refusals the locked-out rows stand for, by where they came from, and how many rows that took.
        fn locked_out_rows(
            hub: &crate::hub::Hub,
        ) -> (std::collections::BTreeMap<String, u64>, usize) {
            let rows = crate::audit::Audit::new(hub.store())
                .list(0, None, 5_000)
                .unwrap();
            let mut said = std::collections::BTreeMap::new();
            let mut n = 0;
            for r in rows {
                let Some(rest) = r.outcome.strip_prefix(LOCKED_OUT) else {
                    continue;
                };
                n += 1;
                let count = match rest {
                    "" => 1,
                    c => c
                        .strip_prefix("[count=")
                        .and_then(|c| c.strip_suffix(']'))
                        .unwrap()
                        .parse()
                        .unwrap(),
                };
                let mut words = r.node.split(' ');
                let place = format!("{} {}", words.next().unwrap(), words.next().unwrap());
                *said.entry(place).or_insert(0) += count;
            }
            (said, n)
        }

        #[tokio::test]
        async fn a_thousand_locked_out_sign_ins_are_a_few_rows_that_add_up() {
            let (hub, api) = hub();
            let lock = async |last: u8| {
                for _ in 0..ADDRESS_FREE_FAILURES {
                    assert!(matches!(
                        sign_in(&api, "WRONG", None, &away(last)).await,
                        SignInReply::Refused
                    ));
                }
            };
            lock(7).await;
            lock(8).await;
            for n in 0..1_000 {
                let last = if n % 4 == 0 { 8 } else { 7 };
                assert!(matches!(
                    sign_in(&api, "WRONG", None, &away(last)).await,
                    SignInReply::TooMany(_)
                ));
            }
            let assertion = serde_json::json!({
                "id": "x", "authenticatorData": "AA", "clientDataJSON": "AA", "signature": "AA"
            });
            for _ in 0..50 {
                let r = api
                    .passkey("login-finish", None, "hub.example", &away(7), &assertion)
                    .await;
                assert_eq!(r.0, 429);
            }
            // The first of each is there at once; a tick within the minute adds nothing.
            let (said, rows) = locked_out_rows(&hub);
            assert_eq!(rows, 3, "{said:?}");
            assert_eq!(
                hub.flush_refused_sign_ins(std::time::Instant::now(), 1, false),
                0
            );
            // An orderly stop writes what is counted; the wrong guesses before it kept their own rows.
            crate::server::flush_audit_rollups_at_stop(
                Arc::clone(&hub),
                std::time::Duration::from_secs(5),
            )
            .await
            .unwrap();
            let (said, rows) = locked_out_rows(&hub);
            assert_eq!(rows, 6, "{said:?}");
            assert_eq!(
                said.into_iter().collect::<Vec<_>>(),
                [
                    ("code 203.0.113.7".to_string(), 750),
                    ("code 203.0.113.8".to_string(), 250),
                    ("passkey 203.0.113.7".to_string(), 50),
                ]
            );
            let wrong = crate::audit::Audit::new(hub.store())
                .list(0, None, 5_000)
                .unwrap()
                .iter()
                .filter(|r| r.outcome == WRONG_CODE)
                .count();
            assert_eq!(wrong, 2 * ADDRESS_FREE_FAILURES as usize);
        }

        #[tokio::test]
        async fn refused_passkeys_from_many_addresses_are_a_few_rows_that_add_up() {
            let (hub, api) = hub();
            let assertion = serde_json::json!({
                "id": "x", "authenticatorData": "AA", "clientDataJSON": "AA", "signature": "AA"
            });
            // 200 addresses, none of them past its own limit: each try is refused as wrong, not as too many.
            for last in 0..200 {
                for _ in 0..ADDRESS_FREE_FAILURES {
                    let r = api
                        .passkey("login-finish", None, "hub.example", &away(last), &assertion)
                        .await;
                    assert_eq!(r.0, 401);
                }
            }
            let rows = |hub: &crate::hub::Hub| {
                let mut said = 0;
                let mut n = 0;
                for r in crate::audit::Audit::new(hub.store())
                    .list(0, None, 5_000)
                    .unwrap()
                {
                    let rest = r.outcome.strip_prefix(PASSKEY_REFUSED).unwrap();
                    n += 1;
                    said += rest
                        .strip_prefix("[count=")
                        .and_then(|c| c.strip_suffix(']'))
                        .map_or(1, |c| c.parse::<u64>().unwrap());
                }
                (said, n)
            };
            assert_eq!(rows(&hub), (5, 5));
            hub.flush_refused_sign_ins(std::time::Instant::now(), 1, true);
            assert_eq!(rows(&hub), (1_000, 5 + 64 + 1));
        }

        #[tokio::test]
        async fn a_refusal_the_store_did_not_take_is_in_the_next_row() {
            let (hub, api) = hub();
            for _ in 0..ADDRESS_FREE_FAILURES {
                sign_in(&api, "WRONG", None, &away(7)).await;
            }
            let block = |sql: &str| hub.store().lock().unwrap().execute_batch(sql).unwrap();
            block(
                "CREATE TEMP TRIGGER no_audit BEFORE INSERT ON main.audit
                 BEGIN SELECT RAISE(FAIL, 'full'); END;",
            );
            sign_in(&api, "WRONG", None, &away(7)).await;
            sign_in(&api, "WRONG", None, &away(7)).await;
            assert_eq!(
                hub.audit_rows_lost(),
                0,
                "refusals are put back into the pending count"
            );
            let now = std::time::Instant::now();
            assert_eq!(hub.flush_refused_sign_ins(now, 1, true), 0);
            block("DROP TRIGGER no_audit;");
            sign_in(&api, "WRONG", None, &away(7)).await;
            assert_eq!(hub.flush_refused_sign_ins(now, 1, true), 1);
            let (said, rows) = locked_out_rows(&hub);
            assert_eq!((said["code 203.0.113.7"], rows), (3, 1));
        }

        #[tokio::test]
        async fn changing_the_password_needs_the_old_one_and_signs_out_everywhere_else() {
            let (hub, api) = hub();
            let owner = token(sign_in(&api, &code(&hub), None, &home()).await).unwrap();
            let other = token(sign_in(&api, &code(&hub), None, &away(3)).await).unwrap();
            let set = async |tok: Option<&str>, body: serde_json::Value| {
                api.account("password", tok, &away(4), &body).await
            };
            assert_eq!(set(None, serde_json::json!({"password": PW})).await.0, 401);
            assert_eq!(
                set(Some(&owner), serde_json::json!({"password": "short"})).await,
                (400, r#"{"code":"password.too_short"}"#.into())
            );
            // No password yet: none to give.
            assert_eq!(
                set(Some(&owner), serde_json::json!({"password": PW}))
                    .await
                    .0,
                200
            );
            let now = crate::server::now_ms();
            assert!(
                api.signin().check(&owner, now),
                "this window stays signed in"
            );
            assert!(!api.signin().check(&other, now), "every other session ends");
            // Changing it needs the current one.
            assert_eq!(
                set(
                    Some(&owner),
                    serde_json::json!({"password": "a new password"})
                )
                .await
                .0,
                401
            );
            assert_eq!(
                set(
                    Some(&owner),
                    serde_json::json!({"password": "a new password", "current": "nope nope"})
                )
                .await
                .0,
                401
            );
            assert_eq!(
                set(
                    Some(&owner),
                    serde_json::json!({"password": "a new password", "current": PW})
                )
                .await
                .0,
                200
            );
            assert!(ScreenPassword::new(hub.store()).verify("a new password"));
            let rows = crate::audit::Audit::new(hub.store())
                .list(0, None, 50)
                .unwrap();
            assert_eq!(
                rows.iter()
                    .filter(|r| r.action == "password_set" && r.outcome == "ok")
                    .count(),
                2
            );
            assert!(rows
                .iter()
                .any(|r| r.action == "password_set" && r.outcome == "signin.wrong_password"));
            // Only the owner may.
            let member = crate::users::Users::new(hub.store())
                .add("Eda", crate::users::Role::Member, 1)
                .unwrap();
            let m = api
                .signin()
                .redeem(
                    &api.signin().create_code_for(Some(&member.id), now).unwrap(),
                    now,
                )
                .unwrap();
            assert_eq!(
                set(
                    Some(&m),
                    serde_json::json!({"password": "x2345678", "current": "a new password"})
                )
                .await
                .0,
                403
            );
        }

        #[tokio::test]
        async fn locking_ends_the_session_and_leaves_machines_alone() {
            let (hub, api) = hub();
            let tok = token(sign_in(&api, &code(&hub), None, &home()).await).unwrap();
            // Locking or signing out ends a window's session only: machines keep their own credentials and their agents run on.
            hub.store()
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO devices (serial, node_id, enrolled_ms) VALUES ('01', 'laptop', 1)",
                    [],
                )
                .unwrap();
            assert_eq!(api.end(&tok), 200);
            assert!(crate::enroll::Enrollment::new(hub.store())
                .is_active("01")
                .unwrap());
            assert!(!api.signin().check(&tok, crate::server::now_ms()));
            assert_eq!(api.end(&tok), 401);
            let rows = crate::audit::Audit::new(hub.store())
                .list(0, None, 50)
                .unwrap();
            assert!(rows.iter().any(|r| r.action == "sign_out"));
        }

        fn listed(api: &HubSessions, tok: &str) -> Vec<serde_json::Value> {
            let (status, body) = api.sessions(Some(tok));
            assert_eq!(status, 200, "{body}");
            serde_json::from_str::<serde_json::Value>(&body).unwrap()["sessions"]
                .as_array()
                .unwrap()
                .clone()
        }

        fn ids(rows: &[serde_json::Value]) -> Vec<String> {
            rows.iter()
                .map(|r| r["id"].as_str().unwrap().to_string())
                .collect()
        }

        fn session_body(api: &HubSessions, token: &str) -> serde_json::Value {
            let (status, body) = api.sessions(Some(token));
            assert_eq!(status, 200, "{body}");
            serde_json::from_str(&body).unwrap()
        }

        #[tokio::test]
        async fn the_listener_hint_is_optional_and_only_the_owner_can_read_it() {
            use crate::users::{Role, Users};
            let (hub, api) = hub();
            let now = crate::server::now_ms();
            let owner = token(sign_in(&api, &code(&hub), None, &home()).await).unwrap();
            assert!(session_body(&api, &owner).get("loopbackOnly").is_none());
            api.listening_on("127.0.0.1:7443".parse().unwrap());
            assert_eq!(session_body(&api, &owner)["loopbackOnly"], true);
            for role in [Role::Member, Role::Viewer] {
                let user = Users::new(hub.store())
                    .add(role.as_str(), role, now)
                    .unwrap();
                let code = si(hub.store())
                    .create_code_for(Some(&user.id), now)
                    .unwrap();
                let token = token(sign_in(&api, &code, None, &away(8)).await).unwrap();
                assert!(session_body(&api, &token).get("loopbackOnly").is_none());
            }
            for token in [None, Some("not-a-token")] {
                let (status, body) = api.sessions(token);
                assert_eq!(status, 401);
                assert!(!body.contains("loopbackOnly"));
            }
        }

        /// ADR-0067 Amendment A, A2 (t-6759): how the hub can be reached goes to the signed-in owner only; every other caller gets an
        /// empty 401 or 403 before anything is computed, and the answer is reused for a while.
        #[tokio::test]
        async fn the_reach_answer_is_the_owners_alone_and_computed_once_for_a_while() {
            use crate::users::{Role, Users};
            use std::sync::atomic::{AtomicUsize, Ordering};
            use std::sync::Arc;
            let (hub, api) = hub();
            let now = crate::server::now_ms();
            let owner = token(sign_in(&api, &code(&hub), None, &home()).await).unwrap();
            // No source (a hub run without the binary's probes): nothing to say, whoever asks.
            assert_eq!(api.reach(Some(&owner)).await, (404, String::new()));
            let runs = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&runs);
            hub.set_reach_source(Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
                serde_json::json!({ "passwordSet": true, "tailscale": { "state": "ok", "name": "box.tail1234.ts.net" } })
            }));
            for role in [Role::Member, Role::Viewer] {
                let user = Users::new(hub.store())
                    .add(role.as_str(), role, now)
                    .unwrap();
                let code = si(hub.store())
                    .create_code_for(Some(&user.id), now)
                    .unwrap();
                let token = token(sign_in(&api, &code, None, &away(8)).await).unwrap();
                assert_eq!(api.reach(Some(&token)).await, (403, String::new()));
            }
            for bad in [None, Some("not-a-token")] {
                assert_eq!(api.reach(bad).await, (401, String::new()));
            }
            assert_eq!(
                runs.load(Ordering::SeqCst),
                0,
                "nobody but the owner makes the hub probe"
            );
            let (status, body) = api.reach(Some(&owner)).await;
            assert_eq!(status, 200, "{body}");
            let v: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(
                (v["passwordSet"].clone(), v["tailscale"]["name"].clone()),
                (true.into(), "box.tail1234.ts.net".into())
            );
            // A second and a third ask inside the window run nothing more, and give the same text.
            assert_eq!(api.reach(Some(&owner)).await, (200, body.clone()));
            assert_eq!(api.reach(Some(&owner)).await, (200, body));
            assert_eq!(runs.load(Ordering::SeqCst), 1);
            // No machine of its own that offers a turn on or off of a way in: no button (ADR-0067 Amendment A3, t-6760 step 3).
            assert_eq!(v["fromWindow"], false);
        }

        /// ADR-0067 Amendment A3 (t-6760 step 3): `fromWindow` is true only while the node on the hub's own machine is connected and
        /// offers `remote.access.v1`; another machine's offer, or the same node without it, says false. It is read at each answer, not
        /// taken from the reused text.
        #[tokio::test]
        async fn the_reach_answer_says_whether_the_hubs_own_machine_offers_the_button() {
            use std::sync::Arc;
            let (hub, api) = hub();
            let owner = token(sign_in(&api, &code(&hub), None, &home()).await).unwrap();
            hub.set_reach_source(Arc::new(|| serde_json::json!({ "passwordSet": true })));
            let from_window = |body: String| {
                serde_json::from_str::<serde_json::Value>(&body).unwrap()["fromWindow"].clone()
            };
            // The hub's own machine, `home`, by its id and certificate.
            let ca = crate::ca::Ca::generate("hub ca").unwrap();
            let mut e = crate::enroll::Enrollment::new(hub.store());
            let code = e.create_code(crate::server::now_ms()).unwrap();
            let (_, csr) = crate::ca::new_device_request().unwrap();
            let home_cert = e
                .redeem(&ca, &code, "home", &csr, crate::server::now_ms())
                .unwrap()
                .cert_pem;
            hub.set_local_node_source(Box::new(move || {
                Some((b"home".to_vec(), home_cert.clone().into_bytes()))
            }));
            let offer = || vec![agora_protocol::handshake::REMOTE_ACCESS_V1.to_string()];
            // Another machine offers it, `home` is not connected: false.
            let (_other, _rx) = hub.router().register_with_capabilities("desk", offer());
            assert_eq!(from_window(api.reach(Some(&owner)).await.1), false);
            // `home` connected without it: false.
            let (_h, _rx2) = hub
                .router()
                .register_with_capabilities("home", vec!["agents.install".into()]);
            assert_eq!(from_window(api.reach(Some(&owner)).await.1), false);
            // `home` offers it: true, though the rest of the answer is the reused one.
            let (_h2, _rx3) = hub.router().register_with_capabilities("home", offer());
            assert_eq!(from_window(api.reach(Some(&owner)).await.1), true);
            // ADR-0067 Amendment B: A3's offer says nothing about the proxy; only `remote.proxy.v1` of `home` does.
            let proxy = |body: String| {
                serde_json::from_str::<serde_json::Value>(&body).unwrap()["proxyFromWindow"].clone()
            };
            assert_eq!(proxy(api.reach(Some(&owner)).await.1), false);
            let (_o2, _rx4) = hub.router().register_with_capabilities(
                "desk",
                vec![agora_protocol::handshake::REMOTE_PROXY_V1.to_string()],
            );
            assert_eq!(proxy(api.reach(Some(&owner)).await.1), false);
            let (_h3, _rx5) = hub.router().register_with_capabilities(
                "home",
                vec![agora_protocol::handshake::REMOTE_PROXY_V1.to_string()],
            );
            assert_eq!(proxy(api.reach(Some(&owner)).await.1), true);
            assert_eq!(from_window(api.reach(Some(&owner)).await.1), false);
        }

        #[tokio::test]
        async fn the_listener_hint_uses_the_bound_ip_including_ipv6_and_mapped_loopback() {
            for (address, local) in [
                ("127.0.0.1:7443", true),
                ("[::1]:7443", true),
                ("[::ffff:127.0.0.1]:7443", true),
                ("0.0.0.0:7443", false),
                ("[::]:7443", false),
                ("192.0.2.1:7443", false),
            ] {
                let (hub, api) = hub();
                api.listening_on(address.parse().unwrap());
                let owner = token(sign_in(&api, &code(&hub), None, &home()).await).unwrap();
                assert_eq!(
                    session_body(&api, &owner)["loopbackOnly"],
                    local,
                    "{address}"
                );
            }
        }

        #[tokio::test]
        async fn each_person_lists_and_ends_only_their_own_sessions() {
            use crate::users::{Role, Users};
            let (hub, api) = hub();
            let now = crate::server::now_ms();
            let owner_home = token(sign_in(&api, &code(&hub), None, &home()).await).unwrap();
            let owner_away = token(sign_in(&api, &code(&hub), None, &away(7)).await).unwrap();
            let users = Users::new(hub.store());
            let eda = users.add("Eda", Role::Member, 1).unwrap();
            let ali = users.add("Ali", Role::Viewer, 1).unwrap();
            let person = |id: &str| si(hub.store()).create_code_for(Some(id), now).unwrap();
            let eda_1 = token(sign_in(&api, &person(&eda.id), None, &away(8)).await).unwrap();
            let eda_2 = token(sign_in(&api, &person(&eda.id), None, &away(9)).await).unwrap();
            let ali_1 = token(sign_in(&api, &person(&ali.id), None, &away(10)).await).unwrap();
            // An expired session of the owner's is not listed.
            hub.store()
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO sessions (token_hash, created_ms, expires_ms, origin) VALUES (x'aa', 1, 2, 'old')",
                    [],
                )
                .unwrap();

            let owner = listed(&api, &owner_home);
            assert_eq!(owner.len(), 2, "{owner:?}");
            assert_eq!(owner.iter().filter(|r| r["current"] == true).count(), 1);
            let away_row = owner.iter().find(|r| r["current"] == false).unwrap();
            assert!(
                away_row["origin"].as_str().unwrap().contains("203.0.113.7"),
                "{away_row}"
            );
            assert!(
                away_row["origin"]
                    .as_str()
                    .unwrap()
                    .contains("firefox/android"),
                "{away_row}"
            );
            let eda_rows = listed(&api, &eda_1);
            let ali_rows = listed(&api, &ali_1);
            assert_eq!(eda_rows.len(), 2);
            assert_eq!(ali_rows.len(), 1);
            assert!(ids(&eda_rows)
                .iter()
                .all(|id| !ids(&owner).contains(id) && !ids(&ali_rows).contains(id)));

            // Another person's session, an unknown id and a malformed one all look like none.
            for id in ids(&owner).iter().chain(ids(&ali_rows).iter()) {
                assert_eq!(api.end_session(Some(&eda_1), id).0, 404);
            }
            assert_eq!(api.end_session(Some(&eda_1), &"0".repeat(32)).0, 404);
            assert_eq!(api.end_session(Some(&eda_1), "zz").0, 404);
            assert!(api.signin().check(&owner_away, crate::server::now_ms()));
            assert!(api.signin().check(&ali_1, crate::server::now_ms()));
            assert_eq!(api.end_session(None, &ids(&eda_rows)[0]).0, 401);
            assert_eq!(api.sessions(None).0, 401);
            assert_eq!(api.sessions(Some("not-a-token")).0, 401);

            // Her other session ends; hers that asked goes on, and the trail says who ended which.
            let other = eda_rows.iter().find(|r| r["current"] == false).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string();
            assert_eq!(api.end_session(Some(&eda_1), &other).0, 200);
            assert!(!api.signin().check(&eda_2, crate::server::now_ms()));
            assert!(api.signin().check(&eda_1, crate::server::now_ms()));
            assert_eq!(api.end_session(Some(&eda_1), &other).0, 404);
            assert_eq!(listed(&api, &eda_1).len(), 1);
            let rows = crate::audit::Audit::new(hub.store())
                .list(0, None, 50)
                .unwrap();
            assert!(
                rows.iter()
                    .any(|r| r.action == "session_end" && r.who == eda.id),
                "{rows:?}"
            );

            // The owner ends the session on the other machine.
            let away_id = away_row["id"].as_str().unwrap();
            assert_eq!(api.end_session(Some(&owner_home), away_id).0, 200);
            assert!(!api.signin().check(&owner_away, crate::server::now_ms()));
            assert!(api.signin().check(&owner_home, crate::server::now_ms()));
        }

        #[test]
        fn a_sessions_origin_is_kept_cut_on_a_character_boundary() {
            let long = format!("code 203.0.113.1 {}", "é".repeat(400));
            let kept = capped(&long);
            assert!(
                kept.len() <= MAX_ORIGIN && kept.len() > MAX_ORIGIN - 2,
                "{}",
                kept.len()
            );
            assert!(kept.starts_with("code 203.0.113.1 é"));
            assert_eq!(capped("passkey 127.0.0.1"), "passkey 127.0.0.1");
        }

        async fn register(
            api: &HubSessions,
            tok: &str,
            client: &Client,
            body: serde_json::Value,
        ) -> u16 {
            api.passkey("register-begin", Some(tok), "hub.example", client, &body)
                .await
                .0
        }

        #[tokio::test]
        async fn a_session_alone_adds_no_passkey_from_elsewhere_once_a_password_is_set() {
            let (hub, api) = hub();
            let local = token(sign_in(&api, &code(&hub), None, &home()).await).unwrap();
            // No password yet: unchanged.
            assert_eq!(
                register(&api, &local, &away(6), serde_json::json!({})).await,
                200
            );
            ScreenPassword::with_iterations(hub.store(), 1_000)
                .set(PW)
                .unwrap();
            // The token was taken at the machine, used from the LAN: the password is needed, and misses count.
            assert_eq!(
                register(&api, &local, &away(6), serde_json::json!({})).await,
                401
            );
            assert_eq!(
                register(
                    &api,
                    &local,
                    &away(6),
                    serde_json::json!({"password": "nope nope"})
                )
                .await,
                401
            );
            assert_eq!(
                register(&api, &local, &away(6), serde_json::json!({"password": PW})).await,
                200
            );
            assert_eq!(
                register(&api, &local, &home(), serde_json::json!({})).await,
                200,
                "the hub's own machine is not asked"
            );
            for _ in 0..ADDRESS_FREE_FAILURES {
                let _ = register(
                    &api,
                    &local,
                    &away(7),
                    serde_json::json!({"password": "guess guess"}),
                )
                .await;
            }
            assert_eq!(
                register(&api, &local, &away(7), serde_json::json!({"password": PW})).await,
                429
            );
            let rows = crate::audit::Audit::new(hub.store())
                .list(0, None, 50)
                .unwrap();
            assert!(rows
                .iter()
                .any(|r| r.action == "passkey_add" && r.outcome == WRONG_PASSWORD));
        }

        #[tokio::test]
        async fn a_password_change_keeps_only_passkeys_that_never_skipped_it() {
            let (hub, api) = hub();
            let add = |id: &str| {
                hub.store()
                    .lock()
                    .unwrap()
                    .execute(
                        "INSERT INTO passkeys (id, public_key, sign_count, created_ms) VALUES (?1, x'00', 0, 1)",
                        [id],
                    )
                    .unwrap();
            };
            add("from-elsewhere-before");
            add("at-the-machine");
            crate::password::vouch_passkey(hub.store(), "at-the-machine").unwrap();
            let owner = token(sign_in(&api, &code(&hub), None, &home()).await).unwrap();
            assert_eq!(
                api.account(
                    "password",
                    Some(&owner),
                    &home(),
                    &serde_json::json!({"password": PW})
                )
                .await
                .0,
                200
            );
            assert_eq!(
                crate::passkey::ids(hub.store()).unwrap(),
                ["at-the-machine"]
            );
        }

        /// A passkey's id is chosen by the client: one added from elsewhere without the password under the id of a vouched
        /// passkey that went with its person must not inherit that vouch (an audit found it survived the password being set).
        #[tokio::test]
        async fn a_reused_id_does_not_inherit_the_vouch_of_a_removed_passkey() {
            use crate::passkey::{b64url_encode, SPKI_P256_PREFIX};
            let (hub, api) = hub();
            let add = async |tok: &str, client: &Client, id: &str| {
                let (st, out) = api
                    .passkey(
                        "register-begin",
                        Some(tok),
                        "hub.example",
                        client,
                        &serde_json::json!({}),
                    )
                    .await;
                assert_eq!(st, 200);
                let ch: serde_json::Value = serde_json::from_str(&out).unwrap();
                let cd = serde_json::json!({"type": "webauthn.create", "challenge": ch["challenge"], "origin": "https://hub.example"});
                let mut spki = SPKI_P256_PREFIX.to_vec();
                spki.extend_from_slice(&[4; 65]);
                let body = serde_json::json!({"id": id, "publicKey": b64url_encode(&spki), "clientDataJSON": b64url_encode(cd.to_string().as_bytes())});
                api.passkey("register-finish", Some(tok), "hub.example", client, &body)
                    .await
                    .0
            };
            let now = crate::server::now_ms();
            let member = crate::users::Users::new(hub.store())
                .add("Eda", crate::users::Role::Member, now)
                .unwrap();
            let m = si(hub.store())
                .redeem(
                    &si(hub.store())
                        .create_code_for(Some(&member.id), now)
                        .unwrap(),
                    now,
                )
                .unwrap();
            assert_eq!(
                add(&m, &home(), "reused").await,
                200,
                "vouched: at the machine"
            );
            crate::users::Users::new(hub.store())
                .remove(&member.id)
                .unwrap();
            let owner = token(sign_in(&api, &code(&hub), None, &home()).await).unwrap();
            assert_eq!(
                add(&owner, &away(5), "reused").await,
                200,
                "no password yet"
            );
            assert_eq!(add(&owner, &home(), "kept").await, 200);
            assert_eq!(
                add(&owner, &away(5), "kept").await,
                403,
                "a live id is not taken"
            );
            assert_eq!(
                api.account(
                    "password",
                    Some(&owner),
                    &home(),
                    &serde_json::json!({"password": PW})
                )
                .await
                .0,
                200
            );
            assert_eq!(crate::passkey::ids(hub.store()).unwrap(), ["kept"]);
        }
    }
}

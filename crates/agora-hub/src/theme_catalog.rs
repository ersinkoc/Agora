//! The community theme catalog (ADR-0113 decision 6, `docs/ux/themes.md`, "The community catalog").
//!
//! The hub, never the browser, fetches the catalog, and only on its owner's command (`agora hub themes update`, like
//! `agora hub prices update`): an index of themes, then each listed theme file. Everything fetched is untrusted:
//! - the index is read strictly (a format marker, no field it does not know, at most [`MAX_ENTRIES`] entries, each field of a closed
//!   kind); an entry with a problem is refused, the others go on;
//! - a theme file is fetched only from a relative path under the index's own folder on the same host, so an index cannot send the
//!   hub to another address; no redirect is followed (a 3xx is a refusal), and plain `http` is accepted only for this machine;
//! - every answer is capped ([`MAX_INDEX_BYTES`], [`MAX_THEME_BYTES`], [`MAX_TOTAL_BYTES`]) and bounded in time (each step and the
//!   whole update);
//! - each file must have the SHA-256 the index gives, and must pass the theme rules (`check`, given by the caller: the terminal
//!   client's reader, the same rules as the web window's), or it is refused.
//!
//! The accepted themes replace the stored catalog in one transaction; a failure to reach the catalog changes nothing. The catalog is
//! off until the owner turns it on; while it is off a window is told so and gets no theme. Turning it on or off and every update are
//! in the audit trail as the owner's. Nothing here writes prose: refusals are codes the command line words from `locales/`.

use std::time::{Duration, Instant};

use agora_protocol::v1;
use agora_protocol::{Error, ErrorCode};
use rusqlite::{params, OptionalExtension};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::deliver::{get_within, Url};
use crate::store::{EventStore, SqliteStore, StoreError};

/// The catalog's address until the owner gives one with `--url`: a placeholder that can never resolve (`.invalid`, RFC 6761), since
/// the catalog's repository does not exist yet. [`index_url`] refuses it, so nothing is ever fetched from it.
pub const DEFAULT_INDEX_URL: &str = "https://themes.agora.invalid/index.json";
/// The field that marks an index, and the only format this hub reads.
pub const INDEX_FORMAT_KEY: &str = "agora-theme-catalog";
/// The newest index format this hub reads: 2 adds the optional `added` and `popularity` of each entry (ADR-0120); 1 is still read.
pub const INDEX_FORMAT: u64 = 2;
/// The largest `popularity` an index may give (ADR-0120).
pub const MAX_POPULARITY: u64 = 1_000_000_000;
/// The largest index read.
pub const MAX_INDEX_BYTES: usize = 256 * 1024;
/// The largest theme file read (the theme rules' own cap, `docs/ux/themes.md`).
pub const MAX_THEME_BYTES: usize = 256 * 1024;
/// The most theme data one catalog keeps; themes past it are refused.
pub const MAX_TOTAL_BYTES: usize = 4 * 1024 * 1024;
/// The most entries one index may list.
pub const MAX_ENTRIES: usize = 200;
pub const MAX_ID: usize = 40;
pub const MAX_NAME: usize = 60;
pub const MAX_AUTHOR: usize = 100;
pub const MAX_LICENCE: usize = 64;
pub const MAX_FILE: usize = 200;
/// The highest version number read.
pub const MAX_VERSION: u64 = 1_000_000;
/// How long connecting, and then each read or write, may take.
pub const STEP: Duration = Duration::from_secs(10);
/// How long a whole update (the index and every theme) may take.
pub const UPDATE_DEADLINE: Duration = Duration::from_secs(120);

/// The hub settings: the owner's switch (`on` / `off`, off when missing), the address of the last update, and when it was.
pub const SWITCH_SETTING: &str = "theme_catalog";
pub const URL_SETTING: &str = "theme_catalog_url";
pub const UPDATED_SETTING: &str = "theme_catalog_updated_ms";

/// One theme as the index lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub author: String,
    pub licence: String,
    pub sha256: String,
    /// The file's path, relative to the index's folder.
    pub file: String,
    /// ADR-0120 (format 2): the day the catalog first listed it, `YYYY-MM-DD`; empty when not given.
    pub added: String,
    /// ADR-0120 (format 2): the popularity the catalog publishes, 0 when not given. Never counted here.
    pub popularity: u64,
}

/// Why the index could not be used; nothing was changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexError {
    /// Not an `https://` address (or `http://` on this machine), or still the placeholder.
    Address,
    /// It could not be reached or read.
    Fetch,
    /// It took longer than allowed.
    TimedOut,
    /// It answered with another status than 200 (a redirect included: none is followed).
    Status(u16),
    TooLarge,
    /// Not UTF-8 JSON.
    Json,
    /// Not an index: no format marker, or no list of themes.
    Format,
    /// An index of a newer format than this hub reads.
    Newer,
    UnknownField(String),
    TooMany,
}

impl IndexError {
    /// The stable code the command line words (`cli-hub-themes-index-<code>`).
    pub fn code(&self) -> &'static str {
        match self {
            IndexError::Address => "address",
            IndexError::Fetch => "fetch",
            IndexError::TimedOut => "timeout",
            IndexError::Status(_) => "status",
            IndexError::TooLarge => "too-large",
            IndexError::Json => "json",
            IndexError::Format => "format",
            IndexError::Newer => "newer",
            IndexError::UnknownField(_) => "unknown-field",
            IndexError::TooMany => "too-many",
        }
    }
}

/// Why one theme was refused; the others are kept.
#[derive(Debug, Clone, PartialEq)]
pub enum Refusal<P> {
    /// A field of the entry is missing or not of its kind (`field` names it).
    Entry(&'static str),
    UnknownField(String),
    Duplicate,
    /// Its file answered another status than 200 (a redirect included).
    Status(u16),
    TooLarge,
    /// The catalog's themes together are over [`MAX_TOTAL_BYTES`].
    Total,
    /// The file's SHA-256 is not the one the index gives.
    Hash,
    NotText,
    /// The theme rules refuse it, with every reason.
    Theme(P),
}

impl<P> Refusal<P> {
    /// The stable code the command line words (`cli-hub-themes-refused-<code>`).
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::Entry(_) => "entry",
            Refusal::UnknownField(_) => "unknown-field",
            Refusal::Duplicate => "duplicate",
            Refusal::Status(_) => "status",
            Refusal::TooLarge => "too-large",
            Refusal::Total => "total",
            Refusal::Hash => "hash",
            Refusal::NotText => "not-text",
            Refusal::Theme(_) => "theme",
        }
    }
}

/// Why an update changed nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    Index(IndexError),
    /// A theme's file could not be reached in time (`id`); the catalog is kept as it was, so a network failure half way never drops
    /// themes that are fine.
    Theme {
        id: String,
        error: IndexError,
    },
    Store(String),
}

impl From<StoreError> for UpdateError {
    fn from(e: StoreError) -> Self {
        UpdateError::Store(e.to_string())
    }
}

/// A theme that passed every check, with its file exactly as fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Accepted {
    pub entry: Entry,
    pub data: String,
}

/// What an update found. `refused` names each refused entry by its id (or `#n`, its place in the list, when it has no usable id).
#[derive(Debug, Clone, PartialEq)]
pub struct Fetched<P> {
    pub accepted: Vec<Accepted>,
    pub refused: Vec<(String, Refusal<P>)>,
}

/// Time limits of one update (tests make them short).
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub step: Duration,
    pub deadline: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            step: STEP,
            deadline: UPDATE_DEADLINE,
        }
    }
}

/// The index's address: `https://`, or `http://` only to this machine (`localhost`, `127.0.0.1`), and never the placeholder.
pub fn index_url(s: &str) -> Option<Url> {
    if s == DEFAULT_INDEX_URL {
        return None;
    }
    let url = Url::parse(s)?;
    (url.https || matches!(url.host.as_str(), "localhost" | "127.0.0.1")).then_some(url)
}

/// A theme file's address: `file` is a relative path under the index's folder (letters, digits, `.`, `_`, `-` and `/`, ending in
/// `.json`; no empty, `.` or `..` part), on the same scheme, host and port. `None` for anything else.
pub fn file_url(index: &Url, file: &str) -> Option<Url> {
    file_url_ending(index, file, &[".json"])
}

/// [`file_url`] for a file that ends in one of `endings` (ADR-0120: a screenshot's `.png` or `.webp`).
pub(crate) fn file_url_ending(index: &Url, file: &str, endings: &[&str]) -> Option<Url> {
    if file.is_empty()
        || file.len() > MAX_FILE
        || !endings.iter().any(|e| file.ends_with(e))
        || !file
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))
        || file
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return None;
    }
    let path = index.path.split(['?', '#']).next().unwrap_or("/");
    let folder = &path[..path.rfind('/').map_or(0, |i| i + 1)];
    Some(Url {
        https: index.https,
        host: index.host.clone(),
        port: index.port,
        path: format!("{}{file}", if folder.is_empty() { "/" } else { folder }),
    })
}

/// Text from the network as a terminal may print it: every control character (escape, line break and tab included) and every
/// character that is invisible or turns text around ([`agora_core::text::HIDDEN`]) written as a visible `\u{…}`, so a catalog can
/// neither run terminal sequences (a clipboard write, a cleared screen) nor make a line read other than it is (#1225 review F2).
pub fn printable(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_control() || agora_core::text::is_hidden(c) {
            out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) fn plain_text(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.chars().count() <= max
        && s.trim() == s
        && !s
            .chars()
            .any(|c| c.is_control() || agora_core::text::is_hidden(c))
}

pub(crate) fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !s.starts_with('-')
}

pub(crate) fn valid_licence(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_LICENCE
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | ' ' | '(' | ')'))
        && s.trim() == s
}

pub(crate) fn valid_sha256(s: &str) -> bool {
    s.len() == 64
        && s.chars()
            .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

const ENTRY_FIELDS: [&str; 7] = [
    "id", "name", "version", "author", "licence", "sha256", "file",
];
/// What format 2 adds to an entry (ADR-0120).
const ENTRY_FIELDS_2: [&str; 2] = ["added", "popularity"];

/// The day number (days since 1970-01-01) of a `YYYY-MM-DD` that names a real day from 1970 to 9999; `None` for anything else.
pub(crate) fn day_number(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        s.get(r)
            .filter(|t| t.bytes().all(|c| c.is_ascii_digit()))?
            .parse()
            .ok()
    };
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days_in = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1970..=9999).contains(&y)
        || !(1..=12).contains(&m)
        || d < 1
        || d > days_in[(m - 1) as usize]
    {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm), March-based years.
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Today's day number at `now_ms` (UTC).
pub(crate) fn today(now_ms: u64) -> i64 {
    i64::try_from(now_ms / 86_400_000).unwrap_or(i64::MAX)
}

/// Reads one entry of the index (`format` 1 or 2); `Err` names the first problem.
fn read_entry<P>(v: &Value, format: u64) -> Result<Entry, Refusal<P>> {
    let Some(o) = v.as_object() else {
        return Err(Refusal::Entry("entry"));
    };
    let known = |k: &str| ENTRY_FIELDS.contains(&k) || (format >= 2 && ENTRY_FIELDS_2.contains(&k));
    if let Some(k) = o.keys().find(|k| !known(k.as_str())) {
        return Err(Refusal::UnknownField(printable(
            &k.chars().take(MAX_ID).collect::<String>(),
        )));
    }
    let text = |k: &'static str, ok: &dyn Fn(&str) -> bool| -> Result<String, Refusal<P>> {
        o.get(k)
            .and_then(Value::as_str)
            .filter(|s| ok(s))
            .map(str::to_string)
            .ok_or(Refusal::Entry(k))
    };
    let id = text("id", &valid_id)?;
    let name = text("name", &|s| plain_text(s, MAX_NAME))?;
    let version = o
        .get("version")
        .and_then(Value::as_u64)
        .filter(|v| (1..=MAX_VERSION).contains(v))
        .and_then(|v| u32::try_from(v).ok())
        .ok_or(Refusal::Entry("version"))?;
    let author = text("author", &|s| plain_text(s, MAX_AUTHOR))?;
    let licence = text("licence", &valid_licence)?;
    let sha256 = text("sha256", &valid_sha256)?;
    let file = text("file", &|s| !s.is_empty())?;
    let added = match o.get("added") {
        None => String::new(),
        Some(_) => text("added", &|s| day_number(s).is_some())?,
    };
    let popularity = match o.get("popularity") {
        None => 0,
        Some(p) => p
            .as_u64()
            .filter(|p| *p <= MAX_POPULARITY)
            .ok_or(Refusal::Entry("popularity"))?,
    };
    Ok(Entry {
        id,
        name,
        version,
        author,
        licence,
        sha256,
        file,
        added,
        popularity,
    })
}

/// The id an entry is reported by: its own when it is a usable one, else its place in the list.
fn label_of(v: &Value, i: usize) -> String {
    v.get("id")
        .and_then(Value::as_str)
        .filter(|s| valid_id(s))
        .map_or_else(|| format!("#{}", i + 1), str::to_string)
}

/// Reads an index's text: the entries that can be fetched, and those refused already.
#[allow(clippy::type_complexity)]
pub fn read_index<P>(text: &str) -> Result<(Vec<Entry>, Vec<(String, Refusal<P>)>), IndexError> {
    let v: Value = serde_json::from_str(text).map_err(|_| IndexError::Json)?;
    let o: &Map<String, Value> = v.as_object().ok_or(IndexError::Format)?;
    let format = o
        .get(INDEX_FORMAT_KEY)
        .and_then(Value::as_u64)
        .filter(|f| *f >= 1)
        .ok_or(IndexError::Format)?;
    if format > INDEX_FORMAT {
        return Err(IndexError::Newer);
    }
    if let Some(k) = o.keys().find(|k| *k != INDEX_FORMAT_KEY && *k != "themes") {
        return Err(IndexError::UnknownField(printable(
            &k.chars().take(MAX_ID).collect::<String>(),
        )));
    }
    let list = o
        .get("themes")
        .and_then(Value::as_array)
        .ok_or(IndexError::Format)?;
    if list.len() > MAX_ENTRIES {
        return Err(IndexError::TooMany);
    }
    let (mut entries, mut refused): (Vec<Entry>, Vec<_>) = (Vec::new(), Vec::new());
    for (i, v) in list.iter().enumerate() {
        match read_entry(v, format) {
            Ok(e) if entries.iter().any(|x: &Entry| x.id == e.id) => {
                refused.push((e.id, Refusal::Duplicate))
            }
            Ok(e) => entries.push(e),
            Err(r) => refused.push((label_of(v, i), r)),
        }
    }
    Ok((entries, refused))
}

pub(crate) fn io_error(e: &std::io::Error) -> IndexError {
    match e.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => IndexError::TimedOut,
        std::io::ErrorKind::InvalidData if e.to_string().contains("too large") => {
            IndexError::TooLarge
        }
        _ => IndexError::Fetch,
    }
}

/// Fetches the index at `url` and every theme it lists, and checks them (`check`: the theme rules, `Err` with every reason). Changes
/// nothing; [`save`] keeps the result.
pub fn fetch<P>(
    url: &Url,
    limits: Limits,
    check: impl Fn(&str) -> Result<(), P>,
) -> Result<Fetched<P>, UpdateError> {
    let deadline = Instant::now()
        .checked_add(limits.deadline)
        .unwrap_or_else(|| Instant::now() + Duration::from_secs(365 * 86_400));
    let (status, body) = get_within(url, MAX_INDEX_BYTES, limits.step, deadline)
        .map_err(|e| UpdateError::Index(io_error(&e)))?;
    if status != 200 {
        return Err(UpdateError::Index(IndexError::Status(status)));
    }
    let text = String::from_utf8(body).map_err(|_| UpdateError::Index(IndexError::Json))?;
    let (entries, mut refused) = read_index::<P>(&text).map_err(UpdateError::Index)?;
    let mut accepted = Vec::new();
    let mut total = 0usize;
    for entry in entries {
        let Some(at) = file_url(url, &entry.file) else {
            refused.push((entry.id, Refusal::Entry("file")));
            continue;
        };
        let body = match get_within(&at, MAX_THEME_BYTES, limits.step, deadline) {
            Ok((200, body)) => body,
            // The server is busy or failing, not the theme wrong: the update stops with nothing changed, so a theme that is fine is
            // never dropped from the catalog for it (#1225 review F3).
            Ok((status, _)) if status == 429 || status >= 500 => {
                return Err(UpdateError::Theme {
                    id: entry.id,
                    error: IndexError::Status(status),
                })
            }
            Ok((status, _)) => {
                refused.push((entry.id, Refusal::Status(status)));
                continue;
            }
            Err(e) => match io_error(&e) {
                IndexError::TooLarge => {
                    refused.push((entry.id, Refusal::TooLarge));
                    continue;
                }
                error => {
                    return Err(UpdateError::Theme {
                        id: entry.id,
                        error,
                    })
                }
            },
        };
        let hash: String = Sha256::digest(&body)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if hash != entry.sha256 {
            refused.push((entry.id, Refusal::Hash));
            continue;
        }
        let Ok(data) = String::from_utf8(body) else {
            refused.push((entry.id, Refusal::NotText));
            continue;
        };
        if total + data.len() > MAX_TOTAL_BYTES {
            refused.push((entry.id, Refusal::Total));
            continue;
        }
        if let Err(p) = check(&data) {
            refused.push((entry.id, Refusal::Theme(p)));
            continue;
        }
        total += data.len();
        accepted.push(Accepted { entry, data });
    }
    Ok(Fetched { accepted, refused })
}

/// Replaces the stored catalog with `accepted`, says when and, with `url`, remembers the address it came from, in one transaction.
pub fn save(
    store: &SqliteStore,
    accepted: &[Accepted],
    url: Option<&str>,
    now_ms: u64,
) -> Result<(), StoreError> {
    let mut conn = store.lock()?;
    let tx = crate::store::write_tx(&mut conn)?;
    tx.execute("DELETE FROM theme_catalog", [])?;
    for a in accepted {
        let e = &a.entry;
        tx.execute(
            "INSERT INTO theme_catalog (id, name, version, author, licence, sha256, data, added, popularity)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                e.id,
                e.name,
                e.version,
                e.author,
                e.licence,
                e.sha256,
                a.data,
                e.added,
                i64::try_from(e.popularity).unwrap_or(i64::MAX)
            ],
        )?;
    }
    tx.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![UPDATED_SETTING, now_ms.to_string().into_bytes()],
    )?;
    if let Some(url) = url {
        tx.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![URL_SETTING, url.as_bytes()],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// `agora hub themes update`: fetches the catalog at `url` (the owner's `--url`, else the address of the last update), keeps what
/// passed, remembers the address, and records the update in the audit trail (`ok`, `partial` when some theme was refused, or
/// `failed`). A failure changes nothing but the audit trail.
pub fn update<P>(
    store: &SqliteStore,
    url: &str,
    limits: Limits,
    check: impl Fn(&str) -> Result<(), P>,
    now_ms: u64,
) -> Result<Fetched<P>, UpdateError> {
    let result = index_url(url)
        .ok_or(UpdateError::Index(IndexError::Address))
        .and_then(|u| fetch(&u, limits, check))
        .map(|mut f| {
            // ADR-0120: a day after today's (UTC) is not one the catalog can have listed it on.
            let today = today(now_ms);
            let (later, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut f.accepted)
                .into_iter()
                .partition(|a| day_number(&a.entry.added).is_some_and(|d| d > today));
            f.accepted = kept;
            f.refused.extend(
                later
                    .into_iter()
                    .map(|a| (a.entry.id, Refusal::Entry("added"))),
            );
            f
        })
        .and_then(|f| {
            save(store, &f.accepted, Some(url), now_ms)?;
            Ok(f)
        });
    let outcome = match &result {
        Ok(f) if f.refused.is_empty() => "ok",
        Ok(_) => "partial",
        Err(_) => "failed",
    };
    crate::audit::Audit::new(store).record_owner_action(
        now_ms,
        "theme_catalog.update",
        "cli",
        outcome,
        false,
        None,
    );
    result
}

/// The address the next update uses without `--url`: the last update's, else the placeholder.
pub fn saved_url(store: &SqliteStore) -> Result<String, StoreError> {
    Ok(store
        .setting(URL_SETTING)?
        .and_then(|v| String::from_utf8(v).ok())
        .unwrap_or_else(|| DEFAULT_INDEX_URL.to_string()))
}

/// Whether the owner turned the catalog on. Off when missing.
pub fn is_on(store: &SqliteStore) -> Result<bool, StoreError> {
    Ok(store.setting(SWITCH_SETTING)?.as_deref() == Some(b"on".as_slice()))
}

/// Turns the catalog on or off, recorded in the audit trail as the owner's.
pub fn set_on(store: &SqliteStore, on: bool, now_ms: u64) -> Result<(), StoreError> {
    set_on_with_notice(store, on, now_ms, None)
}

/// A CLI can show its localized warning when the setting was kept but the audit row was not.
pub fn set_on_with_notice(
    store: &SqliteStore,
    on: bool,
    now_ms: u64,
    notice: Option<&dyn Fn()>,
) -> Result<(), StoreError> {
    store.set_setting(SWITCH_SETTING, if on { b"on" } else { b"off" })?;
    crate::audit::Audit::new(store).record_owner_action(
        now_ms,
        if on {
            "theme_catalog.on"
        } else {
            "theme_catalog.off"
        },
        "cli",
        "ok",
        false,
        notice,
    );
    Ok(())
}

/// What `agora hub themes status` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub on: bool,
    pub url: String,
    pub updated_ms: u64,
    pub themes: usize,
}

pub fn status(store: &SqliteStore) -> Result<Status, StoreError> {
    use rusqlite::OptionalExtension;
    let conn = store.lock()?;
    let tx = conn.unchecked_transaction()?;
    let setting = |k: &str| -> Result<Option<Vec<u8>>, StoreError> {
        Ok(tx
            .query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| {
                r.get(0)
            })
            .optional()?)
    };
    let updated_ms = setting(UPDATED_SETTING)?
        .and_then(|v| String::from_utf8(v).ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let themes: i64 = tx.query_row("SELECT COUNT(*) FROM theme_catalog", [], |r| r.get(0))?;
    let on = setting(SWITCH_SETTING)?.as_deref() == Some(b"on".as_slice());
    let url = setting(URL_SETTING)?
        .and_then(|v| String::from_utf8(v).ok())
        .unwrap_or_else(|| DEFAULT_INDEX_URL.to_string());
    Ok(Status {
        on,
        url,
        updated_ms,
        themes: usize::try_from(themes).unwrap_or(0),
    })
}

fn entry_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<v1::ThemeCatalogEntry> {
    Ok(v1::ThemeCatalogEntry {
        id: r.get(0)?,
        name: r.get(1)?,
        version: r.get(2)?,
        author: r.get(3)?,
        licence: r.get(4)?,
        sha256: r.get(5)?,
        size: r.get(6)?,
        added: r.get(7)?,
        popularity: u64::try_from(r.get::<_, i64>(8)?).unwrap_or(0),
    })
}

/// `ThemeCatalogList`: the catalog's themes by name, without their files; `on: false` and nothing else while it is off.
pub fn list(store: &SqliteStore) -> Result<v1::ThemeCatalogListResult, StoreError> {
    let conn = store.lock()?;
    let tx = conn.unchecked_transaction()?;
    let on: Option<Vec<u8>> = tx
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [SWITCH_SETTING],
            |r| r.get(0),
        )
        .optional()?;
    if on.as_deref() != Some(b"on".as_slice()) {
        return Ok(v1::ThemeCatalogListResult::default());
    }
    let updated: Option<Vec<u8>> = tx
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [UPDATED_SETTING],
            |r| r.get(0),
        )
        .optional()?;
    let updated_at_ms = updated
        .and_then(|v| String::from_utf8(v).ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let entries = {
        let mut stmt = tx.prepare(
            "SELECT id, name, version, author, licence, sha256, length(CAST(data AS BLOB)), added, popularity FROM theme_catalog
             ORDER BY name, id",
        )?;
        let rows = stmt.query_map([], entry_of)?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    Ok(v1::ThemeCatalogListResult {
        on: true,
        entries,
        updated_at_ms,
    })
}

/// `ThemeCatalogGet`: one theme's file. `theme.catalog_off` while the catalog is off, `theme.not_found` for an id it lacks.
pub fn get(store: &SqliteStore, id: &str) -> Result<v1::ThemeCatalogTheme, Error> {
    let internal = |_| Error::new(ErrorCode::Internal);
    let not_found = || {
        Error::new(ErrorCode::ThemeNotFound).with(
            "id",
            agora_protocol::ParamValue::Str(id.chars().take(MAX_ID).collect()),
        )
    };
    let conn = store.lock().map_err(internal)?;
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| internal(e.into()))?;
    let on = tx
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            [SWITCH_SETTING],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .optional()
        .map_err(|e| internal(e.into()))?
        .as_deref()
        == Some(b"on".as_slice());
    if !on {
        return Err(Error::new(ErrorCode::ThemeCatalogOff));
    }
    if !valid_id(id) {
        return Err(not_found());
    }
    let found = tx
        .query_row(
            "SELECT id, name, version, author, licence, sha256, length(CAST(data AS BLOB)), added, popularity, data FROM theme_catalog
             WHERE id = ?1",
            [id],
            |r| Ok((entry_of(r)?, r.get::<_, String>(9)?)),
        )
        .optional()
        .map_err(|_| Error::new(ErrorCode::Internal))?;
    let (entry, data) = found.ok_or_else(not_found)?;
    Ok(v1::ThemeCatalogTheme {
        entry: Some(entry),
        data,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn a_theme_file_comes_only_from_under_the_index_folder_on_the_same_host() {
        let i = url("https://raw.example.org/agora-themes/main/index.json?x=1");
        assert_eq!(
            file_url(&i, "themes/harbour.json").unwrap(),
            url("https://raw.example.org/agora-themes/main/themes/harbour.json")
        );
        let root = url("https://h.example/index.json");
        assert_eq!(file_url(&root, "a.json").unwrap().path, "/a.json");
        for bad in [
            "",
            "/etc/a.json",
            "../a.json",
            "themes/../../a.json",
            "./a.json",
            "themes//a.json",
            "https://evil.example/a.json",
            "a.json?x",
            "a.json#x",
            "a b.json",
            "a\\b.json",
            "a.txt",
            "%2e%2e/a.json",
        ] {
            assert_eq!(file_url(&i, bad), None, "{bad}");
        }
    }

    #[test]
    fn printable_text_shows_every_control_and_hidden_character() {
        assert_eq!(printable("ok · Ünï"), "ok · Ünï");
        assert_eq!(
            printable("\u{1b}]52;c;x\u{7}\u{1b}[2J\u{202e}\n\t\u{2066}"),
            r"\u{1b}]52;c;x\u{7}\u{1b}[2J\u{202e}\u{a}\u{9}\u{2066}"
        );
        assert_eq!(printable(&printable("\u{1b}")), printable("\u{1b}"));
    }

    #[test]
    fn only_https_or_this_machine_and_never_the_placeholder() {
        assert!(index_url("https://h.example/i.json").is_some());
        assert!(index_url("http://127.0.0.1:9/i.json").is_some());
        assert!(index_url("http://localhost/i.json").is_some());
        assert!(index_url("http://h.example/i.json").is_none());
        assert!(index_url(DEFAULT_INDEX_URL).is_none());
        assert!(index_url("ftp://h/i.json").is_none());
    }

    fn entry(id: &str) -> serde_json::Value {
        serde_json::json!({"id": id, "name": "Harbour", "version": 2, "author": "Ada", "licence": "MIT",
            "sha256": "0".repeat(64), "file": format!("themes/{id}.json")})
    }

    #[test]
    fn the_index_is_read_strictly_and_a_bad_entry_is_refused_alone() {
        let mut extra = entry("extra");
        extra["homepage"] = "https://x".into();
        let mut bad_version = entry("v");
        bad_version["version"] = "2.0".into();
        let mut hidden = entry("hidden");
        hidden["name"] = "Har\u{202e}bour".into();
        let index = serde_json::json!({"agora-theme-catalog": 1, "themes": [
            entry("harbour"), entry("harbour"), extra, bad_version, hidden, {"id": "BAD"}, 7
        ]});
        let (ok, refused) = read_index::<()>(&index.to_string()).unwrap();
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].version, 2);
        let codes: Vec<(String, &str)> = refused
            .iter()
            .map(|(id, r)| (id.clone(), r.code()))
            .collect();
        assert_eq!(
            codes,
            [
                ("harbour".into(), "duplicate"),
                ("extra".into(), "unknown-field"),
                ("v".into(), "entry"),
                ("hidden".into(), "entry"),
                ("#6".into(), "entry"),
                ("#7".into(), "entry"),
            ]
        );
    }

    /// ADR-0120: format 2 adds an entry's `added` day and `popularity`; format 1 still refuses them as unknown fields.
    #[test]
    fn format_2_gives_a_day_and_a_popularity() {
        let mut e = entry("harbour");
        e["added"] = "2026-11-20".into();
        e["popularity"] = 42.into();
        let index = |format: u64, list: Vec<serde_json::Value>| {
            serde_json::json!({"agora-theme-catalog": format, "themes": list}).to_string()
        };
        let (kept, refused) = read_index::<()>(&index(2, vec![e.clone()])).unwrap();
        assert!(refused.is_empty());
        assert_eq!(
            (kept[0].added.as_str(), kept[0].popularity),
            ("2026-11-20", 42)
        );
        let (kept, refused) = read_index::<()>(&index(1, vec![e.clone(), entry("plain")])).unwrap();
        assert_eq!(kept.len(), 1, "the format-1 entry without them is kept");
        assert!(
            matches!(&refused[0].1, Refusal::UnknownField(f) if f == "added" || f == "popularity")
        );
        for (field, bad) in [
            ("added", serde_json::json!("2026-13-01")),
            ("added", serde_json::json!("26-11-20")),
            ("added", serde_json::json!(20261120)),
            ("popularity", serde_json::json!(MAX_POPULARITY + 1)),
            ("popularity", serde_json::json!(-1)),
            ("popularity", serde_json::json!("7")),
        ] {
            let mut x = entry("x");
            x[field] = bad.clone();
            let (_, refused) = read_index::<()>(&index(2, vec![x])).unwrap();
            assert!(
                matches!(refused[0].1, Refusal::Entry(f) if f == field),
                "{field} {bad}"
            );
        }
    }

    #[test]
    fn a_day_number_is_a_real_day_from_1970() {
        assert_eq!(day_number("1970-01-01"), Some(0));
        assert_eq!(day_number("2026-11-26"), Some(20_783));
        assert_eq!(day_number("2024-02-29"), Some(19_782));
        for bad in [
            "2023-02-29",
            "1900-03-01",
            "1969-12-31",
            "2026-00-10",
            "2026-04-31",
            "2026-1-01",
            "２０２６-11-26",
            "",
        ] {
            assert_eq!(day_number(bad), None, "{bad}");
        }
        assert_eq!(today(1_795_651_200_000), 20_783);
    }

    #[test]
    fn an_index_that_is_not_one_is_refused_whole() {
        let r = |s: &str| read_index::<()>(s).map(|_| ()).unwrap_err();
        assert_eq!(r("[]"), IndexError::Format);
        assert_eq!(r("{"), IndexError::Json);
        assert_eq!(r(r#"{"themes": []}"#), IndexError::Format);
        assert_eq!(
            r(r#"{"agora-theme-catalog": 3, "themes": []}"#),
            IndexError::Newer
        );
        assert_eq!(
            r(r#"{"agora-theme-catalog": 1, "themes": [], "x": 1}"#),
            IndexError::UnknownField("x".into())
        );
        let many = serde_json::json!({"agora-theme-catalog": 1, "themes": vec![entry("a"); MAX_ENTRIES + 1]});
        assert_eq!(r(&many.to_string()), IndexError::TooMany);
    }

    fn accepted(id: &str, version: u32) -> Accepted {
        Accepted {
            entry: Entry {
                id: id.into(),
                name: format!("Theme {id}"),
                version,
                author: "Ada".into(),
                licence: "MIT".into(),
                sha256: "a".repeat(64),
                file: format!("{id}.json"),
                added: String::new(),
                popularity: 0,
            },
            data: format!("{{\"agora-theme\": 2, \"name\": \"{id}\"}}"),
        }
    }

    #[test]
    fn the_list_and_a_theme_are_given_only_while_the_catalog_is_on() {
        let store = SqliteStore::open_in_memory().unwrap();
        save(&store, &[accepted("b", 1), accepted("a", 3)], None, 42).unwrap();
        assert_eq!(list(&store).unwrap(), v1::ThemeCatalogListResult::default());
        assert_eq!(
            get(&store, "a").unwrap_err().code,
            ErrorCode::ThemeCatalogOff
        );
        set_on(&store, true, 50).unwrap();
        let l = list(&store).unwrap();
        assert!(l.on);
        assert_eq!(l.updated_at_ms, 42);
        assert_eq!(
            l.entries
                .iter()
                .map(|e| (e.id.as_str(), e.version))
                .collect::<Vec<_>>(),
            [("a", 3), ("b", 1)]
        );
        let t = get(&store, "a").unwrap();
        assert_eq!(t.data, accepted("a", 3).data);
        assert_eq!(t.entry.unwrap().size as usize, accepted("a", 3).data.len());
        let e = get(&store, "zz").unwrap_err();
        assert_eq!(e.code, ErrorCode::ThemeNotFound);
        assert_eq!(
            e.params.get("id"),
            Some(&agora_protocol::ParamValue::Str("zz".into()))
        );
        // An update replaces the whole catalog.
        save(&store, &[accepted("c", 1)], None, 60).unwrap();
        assert_eq!(list(&store).unwrap().entries.len(), 1);
        assert_eq!(get(&store, "a").unwrap_err().code, ErrorCode::ThemeNotFound);
        set_on(&store, false, 70).unwrap();
        assert!(!list(&store).unwrap().on);
    }

    #[test]
    fn switching_and_updating_are_in_the_audit_trail_as_the_owners() {
        let store = SqliteStore::open_in_memory().unwrap();
        set_on(&store, true, 1).unwrap();
        set_on(&store, false, 2).unwrap();
        let r = update(
            &store,
            DEFAULT_INDEX_URL,
            Limits::default(),
            |_| Ok::<(), ()>(()),
            3,
        );
        assert_eq!(r.unwrap_err(), UpdateError::Index(IndexError::Address));
        let rows = crate::audit::Audit::new(&store).list(0, None, 10).unwrap();
        let seen: Vec<(String, String, String)> = rows
            .iter()
            .map(|e| (e.who.clone(), e.action.clone(), e.outcome.clone()))
            .collect();
        for want in [
            ("owner", "theme_catalog.on", "ok"),
            ("owner", "theme_catalog.off", "ok"),
            ("owner", "theme_catalog.update", "failed"),
        ] {
            assert!(
                seen.iter()
                    .any(|(w, a, o)| (w.as_str(), a.as_str(), o.as_str()) == want),
                "{want:?} in {seen:?}"
            );
        }
        // A failed update kept nothing and remembered no address.
        assert_eq!(status(&store).unwrap().url, DEFAULT_INDEX_URL);
    }

    #[test]
    fn a_kept_switch_with_a_missing_audit_row_notifies_the_cli() {
        let store = SqliteStore::open_in_memory().unwrap();
        let notices = std::cell::Cell::new(0);
        store.fail_next_audit_insert_for_test();
        set_on_with_notice(&store, true, 1, Some(&|| notices.set(notices.get() + 1))).unwrap();
        assert!(is_on(&store).unwrap());
        assert_eq!(notices.get(), 1);
        assert!(crate::audit::Audit::new(&store)
            .list(0, None, 10)
            .unwrap()
            .is_empty());
    }
}

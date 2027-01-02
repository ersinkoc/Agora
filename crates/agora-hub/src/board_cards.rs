//! t-3461 (store version 27): a shared board's record kept by card. The record the hub writes under `board.<project>` (the
//! `serde_json` text of [`crate::board::Boards::snapshot_through`]: one object, its members in key order, `tasks` an array in task id
//! order) is kept as a header row at that key, the record with its `tasks` emptied behind [`HEADER_MARK`], and one row per card at
//! `board-card.<hex of the project>.<task id>`, holding the card's own JSON text. All of them are `settings` rows, so a header and its
//! cards are read in one statement and applied in one transaction on a standby (a table of their own would be read in a transaction of
//! its own by the feed, and a standby could hold a header of one moment beside cards of another). Replication's whole-table rounds then
//! carry rows of a few KB, never one value of the whole board, and no row nears a frame's size however big the board grows.
//!
//! A record is kept by card only when putting it together again gives back exactly its bytes; any other (a damaged record, one an
//! older hub wrote in another form, a test's bytes) is kept whole at its key, as before, with no card rows. Reading the key always
//! answers the record's bytes, so everything above the store (loading a board, `board_recover`'s export, hash and set-aside copy)
//! sees what it saw at version 26.

use std::collections::BTreeMap;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

/// What every board record key begins with (`board.<project>`). A set-aside copy (`board-set-aside.`) or a merge marker
/// (`board-merged.`) is not under it.
pub(crate) const BOARD_PREFIX: &str = "board.";
/// What every card row key begins with.
pub(crate) const CARD_PREFIX: &str = "board-card.";
/// What a header row begins with. Not JSON, so a reader that took a header for a record would find it damaged, never an empty board.
pub(crate) const HEADER_MARK: &[u8] = b"\0agora-board-by-card-v1\0";

/// Whether `key` is a shared board's record key.
pub(crate) fn is_board_key(key: &str) -> bool {
    key.starts_with(BOARD_PREFIX)
}

/// How often this process wrote or removed each board's rows ([`write`], [`write_changes`], [`remove`] raise it themselves, so no caller
/// can forget it). Raised before the commit: a transaction that fails then costs one whole write, never a wrong one.
#[derive(Default)]
pub(crate) struct Writes(Mutex<BTreeMap<String, u64>>);

impl Writes {
    /// One more write of `key`'s rows; its number.
    pub(crate) fn raise(&self, key: &str) -> u64 {
        let mut writes = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let n = writes.entry(key.to_owned()).or_default();
        *n += 1;
        *n
    }

    fn now(&self, key: &str) -> u64 {
        let writes = self.0.lock().unwrap_or_else(|e| e.into_inner());
        writes.get(key).copied().unwrap_or(0)
    }
}

/// The moment after one write of a board's rows: while it is the last one, the rows are what that write left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    /// This process's number of it ([`Writes`]).
    write: u64,
    /// `PRAGMA data_version`: another one once any other connection committed, as a hub command run by hand does.
    others: i64,
}

impl Stamp {
    fn new(conn: &Connection, write: u64) -> rusqlite::Result<Self> {
        let others = conn.pragma_query_value(None, "data_version", |r| r.get(0))?;
        Ok(Self { write, others })
    }
}

/// The prefix of `project`'s card rows: its bytes in lowercase hex, so no project id (which may hold `.` or a glob character) reaches
/// into another's rows.
fn card_prefix(project: &str) -> String {
    let mut s = String::with_capacity(CARD_PREFIX.len() + project.len() * 2 + 1);
    s.push_str(CARD_PREFIX);
    for b in project.bytes() {
        s.push_str(&format!("{b:02x}"));
    }
    s.push('.');
    s
}

/// The end of the range of keys that begin with `prefix` (which ends in `.`): the same text with that `.` raised to `/`.
fn prefix_end(prefix: &str) -> String {
    format!("{}/", &prefix[..prefix.len() - 1])
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
        i += 1;
    }
    i
}

/// The index just past the JSON string starting at `i` (its opening quote).
fn string_end(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i) != Some(&b'"') {
        return None;
    }
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return Some(j + 1),
            _ => j += 1,
        }
    }
    None
}

/// The index just past the JSON value starting at `i` (no whitespace before it). Strings are skipped by their quotes, so brackets
/// inside them never count. Not a validator: the round trip in [`split`] is what decides.
fn value_end(b: &[u8], i: usize) -> Option<usize> {
    match *b.get(i)? {
        b'"' => string_end(b, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut j = i;
            while j < b.len() {
                match b[j] {
                    b'"' => {
                        j = string_end(b, j)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth = depth.checked_sub(1)?;
                        if depth == 0 {
                            return Some(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            None
        }
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r')
            {
                j += 1;
            }
            (j > i).then_some(j)
        }
    }
}

/// The byte ranges of the top-level object's members: (key, value start, value end).
fn members(b: &[u8]) -> Option<Vec<(String, usize, usize)>> {
    let mut i = skip_ws(b, 0);
    if b.get(i) != Some(&b'{') {
        return None;
    }
    i = skip_ws(b, i + 1);
    let mut out = Vec::new();
    if b.get(i) == Some(&b'}') {
        return (skip_ws(b, i + 1) == b.len()).then_some(out);
    }
    loop {
        let key_end = string_end(b, i)?;
        let key: String = serde_json::from_slice(&b[i..key_end]).ok()?;
        i = skip_ws(b, key_end);
        if b.get(i) != Some(&b':') {
            return None;
        }
        let start = skip_ws(b, i + 1);
        let end = value_end(b, start)?;
        out.push((key, start, end));
        i = skip_ws(b, end);
        match b.get(i) {
            Some(b',') => i = skip_ws(b, i + 1),
            Some(b'}') => return (skip_ws(b, i + 1) == b.len()).then_some(out),
            _ => return None,
        }
    }
}

/// The elements of the array `b` (exactly one array), as byte ranges.
fn elements(b: &[u8]) -> Option<Vec<(usize, usize)>> {
    if b.first() != Some(&b'[') || b.last() != Some(&b']') {
        return None;
    }
    let mut i = skip_ws(b, 1);
    let mut out = Vec::new();
    if i == b.len() - 1 {
        return Some(out);
    }
    loop {
        let end = value_end(b, i)?;
        out.push((i, end));
        i = skip_ws(b, end);
        match b.get(i) {
            Some(b',') => i = skip_ws(b, i + 1),
            Some(b']') if i == b.len() - 1 => return Some(out),
            _ => return None,
        }
    }
}

/// A record kept by card: the header row's value and each card's (task id, JSON text, a piece of the record), in task id order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ByCard<'a> {
    pub(crate) header: Vec<u8>,
    pub(crate) cards: Vec<(String, &'a [u8])>,
}

/// `record` kept by card, or `None` when it must be kept whole: it is not one object with a `tasks` array of cards each with a
/// distinct string `id`, the cards are not in id order, or putting it together again would not give back exactly `record`.
pub(crate) fn split(record: &[u8]) -> Option<ByCard<'_>> {
    if record.starts_with(HEADER_MARK) {
        return None;
    }
    let (_, start, end) = members(record)?
        .into_iter()
        .find(|(k, _, _)| k == "tasks")?;
    let tasks = &record[start..end];
    let mut cards: Vec<(String, &[u8])> = Vec::new();
    // [`assemble`] puts one comma between two cards and nothing else beside them, so it gives back exactly `record` when that is how
    // they stand in it (t-19270: seen here, not by putting tens of megabytes together to compare).
    let mut next = 1;
    for (s, e) in elements(tasks)? {
        if s != next {
            return None;
        }
        next = e + 1;
        let card = &tasks[s..e];
        let (_, s, e) = members(card)?.into_iter().find(|(k, _, _)| k == "id")?;
        let id: String = serde_json::from_slice(&card[s..e]).ok()?;
        // The rows come back in key order: the cards must already be in it, each id once.
        if cards
            .last()
            .is_some_and(|(before, _)| before.as_bytes() >= id.as_bytes())
        {
            return None;
        }
        cards.push((id, card));
    }
    // `next` is one past the last card's end, where the array must end too; with no card the array is `[]`.
    let close = if cards.is_empty() { 2 } else { next };
    if tasks.len() != close {
        return None;
    }
    let mut header = Vec::with_capacity(HEADER_MARK.len() + record.len() - tasks.len() + 2);
    header.extend_from_slice(HEADER_MARK);
    header.extend_from_slice(&record[..start]);
    header.extend_from_slice(b"[]");
    header.extend_from_slice(&record[end..]);
    Some(ByCard { header, cards })
}

/// The record a header row and its cards (in id order) stand for; `None` when `header` is not one.
pub(crate) fn assemble(header: &[u8], cards: &[&[u8]]) -> Option<Vec<u8>> {
    let body = header.strip_prefix(HEADER_MARK)?;
    let (_, start, end) = members(body)?.into_iter().find(|(k, _, _)| k == "tasks")?;
    if &body[start..end] != b"[]" {
        return None;
    }
    let size = body.len() + cards.iter().map(|c| c.len() + 1).sum::<usize>();
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&body[..=start]);
    for (i, card) in cards.iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        out.extend_from_slice(card);
    }
    out.extend_from_slice(&body[start + 1..]);
    Some(out)
}

/// The rows from key `?1` up to `?2`, in key order.
const CARD_ROWS: &str = "SELECT key, value FROM settings WHERE key >= ?1 AND key < ?2 ORDER BY key";

/// `project`'s card rows, in id order.
fn card_rows(conn: &Connection, project: &str) -> rusqlite::Result<Vec<(String, Vec<u8>)>> {
    let prefix = card_prefix(project);
    let mut st = conn.prepare_cached(CARD_ROWS)?;
    let rows = st.query_map(params![&prefix, prefix_end(&prefix)], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
    })?;
    rows.collect()
}

/// The record `value` at board key `key` stands for: itself when kept whole, its header put together with its cards otherwise. A header
/// that does not go together (damaged) is answered as it is: it begins with [`HEADER_MARK`], so it is not JSON and the board reads as
/// damaged, as a damaged record did at version 26, and `board_recover` can still export it and set it aside (agora-ac N2).
pub(crate) fn record(conn: &Connection, key: &str, value: Vec<u8>) -> rusqlite::Result<Vec<u8>> {
    if !value.starts_with(HEADER_MARK) {
        return Ok(value);
    }
    let project = &key[BOARD_PREFIX.len()..];
    let rows = card_rows(conn, project)?;
    let cards: Vec<&[u8]> = rows.iter().map(|(_, c)| c.as_slice()).collect();
    Ok(assemble(&value, &cards).unwrap_or(value))
}

/// Runs `read` in one read snapshot, so a header and its cards are of the same commit even when another connection writes between the
/// two statements. A savepoint, so it works inside a caller's transaction too (it then reads that transaction's state).
pub(crate) fn one_snapshot<T>(
    conn: &Connection,
    read: impl FnOnce() -> rusqlite::Result<T>,
) -> rusqlite::Result<T> {
    conn.execute_batch("SAVEPOINT board_read")?;
    let out = read();
    let end = if out.is_ok() {
        conn.execute_batch("RELEASE board_read")
    } else {
        conn.execute_batch("ROLLBACK TO board_read; RELEASE board_read")
    };
    let out = out?;
    end?;
    Ok(out)
}

/// The record kept at board key `key`, put together; `None` when there is none.
pub(crate) fn read(conn: &Connection, key: &str) -> rusqlite::Result<Option<Vec<u8>>> {
    one_snapshot(conn, || {
        let value: Option<Vec<u8>> = conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?;
        value.map(|v| record(conn, key, v)).transpose()
    })
}

/// Says once per process, in the hub's log, that a board record that is not empty was kept whole: the hub's own records always split,
/// so one that does not (a damaged record, or a writer whose JSON changed form) would otherwise be kept whole forever without a word.
fn kept_whole(record: &[u8]) {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !record.is_empty() && !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
        crate::log_line!(
            "warn: a shared board's record ({} bytes) is kept whole, not by card (t-3461); further ones are not reported",
            record.len()
        );
    }
}

/// Keeps `record` at board key `key`, by card when it can be ([`split`]), whole otherwise; in the caller's transaction. Only a card
/// whose bytes changed is written and only a card that went is deleted, so a change to one card is one row. A record that itself begins
/// with [`HEADER_MARK`] is refused: it could not be told from a header.
pub(crate) fn write(
    conn: &Connection,
    writes: &Writes,
    key: &str,
    record: &[u8],
) -> rusqlite::Result<Stamp> {
    if record.starts_with(HEADER_MARK) {
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "{key}: a board record that begins with the header mark"
        )));
    }
    let project = &key[BOARD_PREFIX.len()..];
    let prefix = card_prefix(project);
    let (value, cards) = match split(record) {
        Some(by) => (by.header, by.cards),
        None => {
            kept_whole(record);
            (record.to_vec(), Vec::new())
        }
    };
    let steps = steps(conn, &prefix, &cards)?;
    let stamp = Stamp::new(conn, writes.raise(key))?;
    put_rows(conn, key, &value, steps)?;
    Ok(stamp)
}

/// Why a board's changes were not written ([`write_changes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotTaken {
    /// This process wrote the rows since.
    WrittenHere,
    /// Another connection wrote the database since.
    WrittenByOther,
    /// The record is not kept by card.
    KeptWhole,
}

/// t-19419: [`write`] for a caller that knows which cards are others than in the rows: `head` is the record with no card in it, `cards`
/// each changed card's text and each that is gone, in id order. [`NotTaken`], with nothing written, unless the rows are still what the write
/// at `last` left and are kept by card; the caller then writes the record whole. In the caller's transaction, which must be one that
/// writes: nobody else commits before it ends.
///
/// Nothing compares the two ways in a running hub, and nothing has to: the first write after each start is a whole one, and that mends
/// any row that were ever wrong. The tests compare them after every write (`Hub::assert_board_rows`).
pub(crate) fn write_changes(
    conn: &Connection,
    writes: &Writes,
    key: &str,
    last: Stamp,
    head: &[u8],
    cards: &[(String, Option<Vec<u8>>)],
) -> rusqlite::Result<Result<Stamp, NotTaken>> {
    let now = Stamp::new(conn, writes.now(key))?;
    if now != last {
        let here = now.write != last.write;
        return Ok(Err(if here {
            NotTaken::WrittenHere
        } else {
            NotTaken::WrittenByOther
        }));
    }
    let by_card = conn
        .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            Ok(r.get_ref(0)?.as_blob()?.starts_with(HEADER_MARK))
        })
        .optional()?;
    if by_card != Some(true) {
        return Ok(Err(NotTaken::KeptWhole));
    }
    let prefix = card_prefix(&key[BOARD_PREFIX.len()..]);
    let steps = cards.iter().map(|(id, card)| {
        let row = format!("{prefix}{id}");
        match card {
            Some(card) => Step::Put(row, card),
            None => Step::Gone(row),
        }
    });
    let stamp = Stamp::new(conn, writes.raise(key))?;
    put_rows(conn, key, &[HEADER_MARK, head].concat(), steps)?;
    Ok(Ok(stamp))
}

/// The header first: a write the hub cannot make (a full disk, a test's trigger on `board.<project>`) fails before any card moves. A row
/// whose bytes stay is not written again, so the file and the feed move only for what changed.
fn put_rows<'a>(
    conn: &Connection,
    key: &str,
    header: &[u8],
    steps: impl IntoIterator<Item = Step<'a>>,
) -> rusqlite::Result<()> {
    let mut put = conn.prepare_cached(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value WHERE value IS NOT excluded.value",
    )?;
    put.execute(params![key, header])?;
    let mut gone = conn.prepare_cached("DELETE FROM settings WHERE key = ?1")?;
    for step in steps {
        match step {
            Step::Gone(card_key) => gone.execute([&card_key])?,
            Step::Put(card_key, card) => put.execute(params![&card_key, card])?,
        };
    }
    Ok(())
}

/// What makes the card rows at `prefix` hold `cards`, in key order.
enum Step<'a> {
    Gone(String),
    Put(String, &'a [u8]),
}

/// Reads the rows one at a time, each beside its card, and keeps only what differs (t-19270: a change of one card held the whole board's
/// rows in memory). They are all read before the first is written: a statement that is still being read may or may not see a row
/// written meanwhile.
fn steps<'a>(
    conn: &Connection,
    prefix: &str,
    cards: &[(String, &'a [u8])],
) -> rusqlite::Result<Vec<Step<'a>>> {
    let mut steps = Vec::new();
    let mut cards = cards
        .iter()
        .map(|(id, card)| (format!("{prefix}{id}"), *card))
        .peekable();
    let mut st = conn.prepare_cached(CARD_ROWS)?;
    let mut rows = st.query(params![prefix, prefix_end(prefix)])?;
    while let Some(row) = rows.next()? {
        let (key, value) = (row.get_ref(0)?.as_str()?, row.get_ref(1)?.as_blob()?);
        while let Some((new, card)) = cards.next_if(|(k, _)| k.as_bytes() < key.as_bytes()) {
            steps.push(Step::Put(new, card));
        }
        match cards.next_if(|(k, _)| k == key) {
            Some((_, card)) if card == value => {}
            Some((changed, card)) => steps.push(Step::Put(changed, card)),
            // The card went from the board.
            None => steps.push(Step::Gone(key.to_owned())),
        }
    }
    steps.extend(cards.map(|(new, card)| Step::Put(new, card)));
    Ok(steps)
}

/// Removes the record at board key `key` and its cards; in the caller's transaction.
pub(crate) fn remove(conn: &Connection, writes: &Writes, key: &str) -> rusqlite::Result<()> {
    writes.raise(key);
    let prefix = card_prefix(&key[BOARD_PREFIX.len()..]);
    conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
    conn.execute(
        "DELETE FROM settings WHERE key >= ?1 AND key < ?2",
        params![&prefix, prefix_end(&prefix)],
    )?;
    Ok(())
}

/// Store version 27's migration: every board record kept whole becomes one kept by card where it can. In the caller's transaction.
pub(crate) fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    let start = BOARD_PREFIX;
    let end = prefix_end(BOARD_PREFIX);
    let rows: Vec<(String, Vec<u8>)> = {
        let mut st =
            conn.prepare("SELECT key, value FROM settings WHERE key >= ?1 AND key < ?2")?;
        let rows = st.query_map(params![start, end], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    for (key, value) in rows {
        if !value.starts_with(HEADER_MARK) {
            // No store has this connection yet, so no stamp of these rows is out.
            write(conn, &Writes::default(), &key, &value)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::replica::tests::Scratch;
    use crate::store::{EventStore, SqliteStore};
    use prost::Message as _;
    use serde_json::{json, Value};

    /// A board record as the hub writes one (`snapshot_through`): `serde_json` text, members in key order, cards in id order.
    fn board(cards: usize, detail: usize) -> Vec<u8> {
        let tasks: Vec<Value> = (0..cards)
            .map(|i| {
                json!({"id": format!("t-{}", 1000 + i), "title": format!("card {i} \"quoted\" é ]}}"), "detail": "x".repeat(detail),
                    "depends_on": [], "done": i % 3 == 0, "owner": null, "review": {"n": 1.5e300}})
            })
            .collect();
        json!({"next": 1000 + cards, "tasks": tasks, "through": 7, "provenance": 1,
            "leases": [{"path": "src/a.rs", "holder": "agent-1", "expires_at_ms": 5, "lease_id": "l-1"}],
            "team": {"tasks": [], "leader": "x"}})
        .to_string()
        .into_bytes()
    }

    fn rows(store: &SqliteStore) -> Vec<(String, Vec<u8>)> {
        let conn = store.lock().unwrap();
        let mut st = conn
            .prepare("SELECT key, value FROM settings ORDER BY key")
            .unwrap();
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    }

    fn changes(store: &SqliteStore) -> u64 {
        store.lock().unwrap().total_changes()
    }

    /// [`split`] as it was before t-19270: it put the record together again and compared.
    #[allow(clippy::type_complexity)]
    fn split_by_joining(record: &[u8]) -> Option<(Vec<u8>, Vec<(String, Vec<u8>)>)> {
        if record.starts_with(HEADER_MARK) {
            return None;
        }
        let (_, start, end) = members(record)?
            .into_iter()
            .find(|(k, _, _)| k == "tasks")?;
        let tasks = &record[start..end];
        let mut cards = Vec::new();
        for (s, e) in elements(tasks)? {
            let card = &tasks[s..e];
            let (_, s, e) = members(card)?.into_iter().find(|(k, _, _)| k == "id")?;
            let id: String = serde_json::from_slice(&card[s..e]).ok()?;
            cards.push((id, card.to_vec()));
        }
        // The rows come back in key order: the cards must already be in it, each id once.
        if !cards
            .windows(2)
            .all(|w| w[0].0.as_bytes() < w[1].0.as_bytes())
        {
            return None;
        }
        let mut header = Vec::with_capacity(HEADER_MARK.len() + record.len() - tasks.len() + 2);
        header.extend_from_slice(HEADER_MARK);
        header.extend_from_slice(&record[..start]);
        header.extend_from_slice(b"[]");
        header.extend_from_slice(&record[end..]);
        let joined: Vec<&[u8]> = cards.iter().map(|(_, c)| c.as_slice()).collect();
        (assemble(&header, &joined).as_deref() == Some(record)).then_some((header, cards))
    }

    /// Every record near a good one, each byte of it taken out, doubled, or with a space, a comma, a bracket or a quote before it, is
    /// split or kept whole as it was when the record was put together again to see.
    #[test]
    fn a_record_is_split_exactly_when_putting_it_together_gives_it_back() {
        let mut seen = [0, 0];
        for good in [board(0, 0), board(1, 1), board(3, 2)] {
            let mut near = vec![good.clone()];
            for at in 0..good.len() {
                let with =
                    |put: &[u8], left: usize| [&good[..at], put, &good[at + left..]].concat();
                near.push(with(b"", 1));
                near.extend([good[at], b' ', b',', b']', b'[', b'"'].map(|b| with(&[b], 0)));
            }
            for record in near {
                let now = split(&record).map(|by| {
                    let cards = by.cards.into_iter().map(|(id, c)| (id, c.to_vec()));
                    (by.header, cards.collect::<Vec<_>>())
                });
                assert!(
                    now == split_by_joining(&record),
                    "{}",
                    String::from_utf8_lossy(&record)
                );
                seen[usize::from(now.is_some())] += 1;
            }
        }
        assert!(seen.iter().all(|n| *n > 100), "{seen:?}");
    }

    /// From every set of three cards to every other, each card absent or one of two texts: the rows are the new board's, and only the
    /// cards that differ were written.
    #[test]
    fn a_boards_rows_become_the_next_boards_and_only_what_differs_is_written() {
        let states: Vec<[usize; 3]> = (0..27).map(|n| [n % 3, n / 3 % 3, n / 9]).collect();
        let record = |state: &[usize; 3]| {
            let tasks: Vec<Value> = (1..)
                .zip(state)
                .filter(|(_, text)| **text > 0)
                .map(|(n, text)| json!({"id": format!("t-{n}"), "title": format!("text {text}")}))
                .collect();
            json!({"next": 9, "tasks": tasks}).to_string().into_bytes()
        };
        let store = SqliteStore::open_in_memory().unwrap();
        // A neighbour's rows on both sides of this board's are never touched.
        for other in ["board.o", "board.q"] {
            store.set_setting(other, &record(&[1, 1, 1])).unwrap();
        }
        let others = rows(&store).len();
        for from in &states {
            for to in &states {
                store.set_setting("board.p", &record(from)).unwrap();
                let before = changes(&store);
                store.set_setting("board.p", &record(to)).unwrap();
                let differ = (0..3).filter(|i| from[*i] != to[*i]).count() as u64;
                assert_eq!(changes(&store) - before, differ, "{from:?} -> {to:?}");
                assert_eq!(store.setting("board.p").unwrap(), Some(record(to)));
                let cards = to.iter().filter(|text| **text > 0).count();
                assert_eq!(rows(&store).len(), others + 1 + cards, "{from:?} -> {to:?}");
            }
        }
    }

    #[test]
    fn a_board_kept_by_card_reads_back_byte_for_byte() {
        let store = SqliteStore::open_in_memory().unwrap();
        let record = board(3, 10);
        store.set_setting("board.p", &record).unwrap();
        assert_eq!(store.setting("board.p").unwrap(), Some(record.clone()));
        let kept = rows(&store);
        let keys: Vec<&str> = kept.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            keys,
            [
                "board-card.70.t-1000",
                "board-card.70.t-1001",
                "board-card.70.t-1002",
                "board.p"
            ]
        );
        assert!(kept[3].1.starts_with(HEADER_MARK));
        // The header holds the board but its cards; each card row is its card alone.
        assert!(kept.iter().all(|(_, v)| v.len() < record.len() / 2));
        assert!(
            serde_json::from_slice::<Value>(&kept[3].1).is_err(),
            "a header is never read as a board"
        );
        // Also through the batch write and the prefix readers the hub uses.
        let other = board(2, 5);
        store
            .append_batch_with_settings(
                "hub",
                1,
                &[(1, b"e".to_vec())],
                &[("board.q", &other), ("plain", b"v")],
            )
            .unwrap();
        assert_eq!(store.setting("board.q").unwrap(), Some(other.clone()));
        assert_eq!(
            store.settings_with_prefix_keyed("board.").unwrap(),
            vec![
                ("board.p".to_string(), record),
                ("board.q".to_string(), other)
            ]
        );
    }

    #[test]
    fn a_record_that_does_not_go_back_together_is_kept_whole() {
        let ordered = String::from_utf8(board(2, 1)).unwrap();
        let unordered = ordered.replace("t-1000", "t-1009");
        let duplicate = ordered.replace("t-1001", "t-1000");
        let pretty =
            serde_json::to_vec_pretty(&serde_json::from_str::<Value>(&ordered).unwrap()).unwrap();
        let no_id = r#"{"next":1,"tasks":[{"title":"a"}]}"#;
        let no_tasks = r#"{"next":1}"#;
        for whole in [
            b"{damaged".as_slice(),
            b"",
            unordered.as_bytes(),
            duplicate.as_bytes(),
            &pretty,
            no_id.as_bytes(),
            no_tasks.as_bytes(),
        ] {
            assert!(split(whole).is_none(), "{}", String::from_utf8_lossy(whole));
            let store = SqliteStore::open_in_memory().unwrap();
            store.set_setting("board.p", &board(3, 1)).unwrap();
            // A board kept by card that then goes whole leaves no card behind, and comes back by card.
            store.set_setting("board.p", whole).unwrap();
            assert_eq!(store.setting("board.p").unwrap().as_deref(), Some(whole));
            assert_eq!(rows(&store), vec![("board.p".to_string(), whole.to_vec())]);
            store.set_setting("board.p", &board(1, 1)).unwrap();
            assert_eq!(rows(&store).len(), 2);
        }
        // An empty board is kept by card, with no card.
        let empty = br#"{"leases":[],"next":1,"tasks":[],"through":0}"#;
        assert_eq!(split(empty).unwrap().cards, Vec::new());
        // A record that begins with the header's mark could not be told from one: refused.
        let store = SqliteStore::open_in_memory().unwrap();
        let mut marked = HEADER_MARK.to_vec();
        marked.extend_from_slice(empty);
        assert!(store.set_setting("board.p", &marked).is_err());
        assert_eq!(store.setting("board.p").unwrap(), None);
    }

    #[test]
    fn one_changed_card_is_one_row_written() {
        let store = SqliteStore::open_in_memory().unwrap();
        let record = board(50, 100);
        store.set_setting("board.p", &record).unwrap();
        let text = String::from_utf8(record).unwrap();
        // One card's title changed: that card only (the header's bytes stay, so it is not written again).
        let changed = text.replace("card 7 ", "card seven ");
        let before = changes(&store);
        store.set_setting("board.p", changed.as_bytes()).unwrap();
        assert_eq!(changes(&store) - before, 1);
        // The same record again: nothing written.
        let before = changes(&store);
        store.set_setting("board.p", changed.as_bytes()).unwrap();
        assert_eq!(changes(&store) - before, 0);
        assert_eq!(
            store.setting("board.p").unwrap().unwrap(),
            changed.as_bytes()
        );
        // A card gone, one added and `next` moved: the header, the deleted row and the new one.
        let mut value: Value = serde_json::from_str(&changed).unwrap();
        let tasks = value["tasks"].as_array_mut().unwrap();
        tasks.remove(3);
        tasks.push(json!({"id": "t-2000", "title": "new"}));
        value["next"] = json!(2001);
        let next = value.to_string();
        let before = changes(&store);
        store.set_setting("board.p", next.as_bytes()).unwrap();
        assert_eq!(changes(&store) - before, 3);
        assert_eq!(store.setting("board.p").unwrap().unwrap(), next.as_bytes());
    }

    #[test]
    fn a_project_never_reaches_into_anothers_cards() {
        let store = SqliteStore::open_in_memory().unwrap();
        let projects = ["p", "p.x", "p*", "p/", "github.com/a/b#00ff", "é"];
        for (i, p) in projects.iter().enumerate() {
            store
                .set_setting(&format!("board.{p}"), &board(i + 1, 1))
                .unwrap();
        }
        store.remove_setting("board.p").unwrap();
        assert_eq!(store.setting("board.p").unwrap(), None);
        for (i, p) in projects.iter().enumerate().skip(1) {
            assert_eq!(
                store.setting(&format!("board.{p}")).unwrap(),
                Some(board(i + 1, 1)),
                "{p}"
            );
        }
        assert!(rows(&store)
            .iter()
            .all(|(k, _)| !k.starts_with("board-card.70.")));
        // The batch write's removal takes the cards too.
        store
            .append_batch_with_setting_changes(
                "hub",
                1,
                &[(1, b"e".to_vec())],
                &[],
                Some("board.p.x"),
            )
            .unwrap();
        assert_eq!(store.setting("board.p.x").unwrap(), None);
        assert!(rows(&store)
            .iter()
            .all(|(k, _)| !k.starts_with("board-card.702e78.")));
    }

    #[test]
    fn the_migration_keeps_each_board_by_card_and_reads_it_back_the_same() {
        let dir = Scratch::new("board-cards-migration");
        let path = dir.0.join("hub.db");
        let record = board(20, 30);
        {
            let store = SqliteStore::open(&path).unwrap();
            let conn = store.lock().unwrap();
            // As a version 26 hub left it: the board whole, beside a damaged one and a set-aside copy.
            conn.execute(
                "INSERT INTO settings (key, value) VALUES ('board.p', ?1)",
                [&record],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO settings (key, value) VALUES ('board.d', X'7b64')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO settings (key, value) VALUES ('board-set-aside.p.1', ?1)",
                [&record],
            )
            .unwrap();
            conn.pragma_update(None, "user_version", 26).unwrap();
        }
        // A version 26 hub's backup is taken in, and opening it runs the migration (a file of a newer version is refused,
        // `check_import`'s `Newer`).
        crate::store::check_import(&path).unwrap();
        let store = SqliteStore::open(&path).unwrap();
        let version: i64 = store
            .lock()
            .unwrap()
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, crate::store::SCHEMA_VERSION);
        assert_eq!(store.setting("board.p").unwrap(), Some(record.clone()));
        assert_eq!(store.setting("board.d").unwrap(), Some(b"{d".to_vec()));
        let kept = rows(&store);
        assert_eq!(
            kept.iter()
                .filter(|(k, _)| k.starts_with("board-card.70."))
                .count(),
            20
        );
        assert!(kept
            .iter()
            .any(|(k, v)| k == "board-set-aside.p.1" && *v == record));
        assert!(kept
            .iter()
            .any(|(k, v)| k == "board.p" && v.starts_with(HEADER_MARK)));
    }

    /// t-2319 E1 / t-3446: a board over a frame's size no longer stops the settings feed, since no row holds the board.
    #[test]
    fn a_board_bigger_than_a_frame_is_fed_in_rows_that_each_fit_one() {
        let store = SqliteStore::open_in_memory().unwrap();
        let record = board(600, 4000);
        assert!(
            record.len() > 2 * agora_protocol::frame::DEFAULT_MAX_PAYLOAD,
            "{}",
            record.len()
        );
        store.set_setting("board.big", &record).unwrap();
        let fed = crate::replica::read_table(&store.lock().unwrap(), "settings").unwrap();
        let largest = fed.rows.iter().map(|r| r.encoded_len()).max().unwrap();
        assert!(largest < 8 * 1024, "{largest}");
        assert_eq!(fed.rows.len(), 601);
        assert_eq!(store.setting("board.big").unwrap(), Some(record));
    }

    /// A record's head (no card in it) and the changes for [`write_changes`].
    type Changes = (Vec<u8>, Vec<(String, Option<Vec<u8>>)>);

    /// What `store` answers a write of `changes` to the rows that `last` left.
    fn by_change(
        store: &SqliteStore,
        seq: u64,
        last: Stamp,
        (head, cards): &Changes,
    ) -> Result<Result<Stamp, NotTaken>, crate::store::StoreError> {
        let board = crate::store::BoardWrite::Changes { last, head, cards };
        let events = [(1, b"e".to_vec())];
        store
            .append_batch_with_board("hub", seq, &events, Some(("board.p", board)), &[], None)
            .map(|stored| stored.map(|(_, stamp)| stamp.unwrap()))
    }

    fn whole(store: &SqliteStore, seq: u64, record: &[u8]) -> Stamp {
        let board = crate::store::BoardWrite::Whole(record);
        let events = [(1, b"e".to_vec())];
        store
            .append_batch_with_board("hub", seq, &events, Some(("board.p", board)), &[], None)
            .unwrap()
            .unwrap()
            .1
            .unwrap()
    }

    /// `record` with card `t-1001` renamed and `t-1000` gone, and the same as changes.
    fn changed(record: &[u8], title: &str) -> (Vec<u8>, Changes) {
        let mut v: Value = serde_json::from_slice(record).unwrap();
        let tasks = v["tasks"].as_array_mut().unwrap();
        tasks.retain(|t| t["id"] != "t-1000");
        tasks[0]["title"] = json!(title);
        let card = serde_json::to_vec(&tasks[0]).unwrap();
        v["through"] = json!(8);
        let all = v.to_string().into_bytes();
        v["tasks"] = json!([]);
        let cards = vec![("t-1000".into(), None), ("t-1001".into(), Some(card))];
        (all, (v.to_string().into_bytes(), cards))
    }

    /// t-19419: the changes give the rows the whole record gives, and only after the write they were made from.
    #[test]
    fn changes_are_written_only_onto_the_rows_they_were_made_from() {
        let dir = Scratch::new("board-changes");
        let path = dir.0.join("hub.db");
        let store = SqliteStore::open(&path).unwrap();
        let other = SqliteStore::open_in_memory().unwrap();
        let first = board(12, 20);
        let one = whole(&store, 1, &first);
        let (next, changes) = changed(&first, "one");
        let before = self::changes(&store);
        let two = by_change(&store, 2, one, &changes).unwrap().unwrap();
        // The event, the number of its maker, the header, one card put and one gone.
        assert_eq!(self::changes(&store) - before, 5);
        other.set_setting("board.p", &next).unwrap();
        let of_board = |s: &SqliteStore| -> Vec<_> {
            let all = rows(s).into_iter();
            all.filter(|(k, _)| k.starts_with("board")).collect()
        };
        assert_eq!(of_board(&store), of_board(&other));
        assert_eq!(store.setting("board.p").unwrap(), Some(next.clone()));

        // Each of these wrote after `two`, and the changes are refused with nothing stored, the event neither.
        let refused = |why: &str, seq: u64, last: Stamp, reason: NotTaken| {
            let before = rows(&store);
            assert_eq!(
                by_change(&store, seq, last, &changes).unwrap(),
                Err(reason),
                "{why}"
            );
            assert_eq!(rows(&store), before, "{why}");
        };
        refused("an older write's stamp", 3, one, NotTaken::WrittenHere);
        store.set_setting("board.p", &next).unwrap();
        refused("a write by set_setting", 3, two, NotTaken::WrittenHere);
        let three = whole(&store, 3, &next);
        store.remove_setting("board.p").unwrap();
        refused("its removal", 4, three, NotTaken::WrittenHere);
        let four = whole(&store, 4, &next);
        let by_hand = rusqlite::Connection::open(&path).unwrap();
        by_hand
            .execute(
                "DELETE FROM settings WHERE key LIKE 'board-card.%.t-1005'",
                [],
            )
            .unwrap();
        refused(
            "another connection's write",
            5,
            four,
            NotTaken::WrittenByOther,
        );
        let five = whole(&store, 5, &next);
        assert_eq!(store.setting("board.p").unwrap(), Some(next.clone()));
        // Another board's writes are not this one's.
        store.set_setting("board.q", &board(2, 2)).unwrap();
        let (_, again) = changed(&first, "two");
        // A checkpoint by a connection of its own, as the hub's thread makes them, is no write: the changes are still taken.
        by_hand
            .query_row("PRAGMA wal_checkpoint(PASSIVE)", [], |_| Ok(()))
            .unwrap();
        let six = by_change(&store, 6, five, &again).unwrap().unwrap();

        // A record kept whole has no rows to change.
        let odd = [next.as_slice(), b" "].concat();
        store
            .set_setting("board.p", &[&b" "[..], &odd].concat())
            .unwrap();
        refused("a write that kept it whole", 7, six, NotTaken::WrittenHere);
        let unlike = b"{\"tasks\":[{\"id\":\"b\"},{\"id\":\"a\"}]}";
        let seven = whole(&store, 7, unlike);
        refused("a record that is kept whole", 8, seven, NotTaken::KeptWhole);
    }

    /// A write that fails after a card moved leaves the rows as they were, and the next one is refused its changes.
    #[test]
    fn changes_that_fail_half_way_leave_the_rows_as_they_were() {
        let store = SqliteStore::open_in_memory().unwrap();
        let first = board(12, 20);
        let one = whole(&store, 1, &first);
        let fault = |sql: &str| store.lock().unwrap().execute_batch(sql).unwrap();
        fault("CREATE TRIGGER late BEFORE UPDATE ON settings WHEN NEW.key LIKE 'board-card.%' BEGIN SELECT RAISE(FAIL, 'test'); END;");
        let before = rows(&store);
        let (next, changes) = changed(&first, "one");
        by_change(&store, 2, one, &changes).unwrap_err();
        assert_eq!(rows(&store), before);
        fault("DROP TRIGGER late;");
        let refused = Err(NotTaken::WrittenHere);
        assert_eq!(by_change(&store, 2, one, &changes).unwrap(), refused);
        whole(&store, 2, &next);
        assert_eq!(store.setting("board.p").unwrap(), Some(next));
    }
}

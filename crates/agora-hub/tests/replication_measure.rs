//! Measurement only (ADR-0086 step 4, `docs/design/hub-replication.md` section 10): what a standby's replication costs on a hub of a
//! real size, before any replication code exists. Run with
//! `AGORA_MEASURE_DB=<copy of a hub.db> [AGORA_MEASURE_SCALE=10] cargo test --release -p agora-hub --test replication_measure -- --ignored --nocapture`.
//! It never opens the source for writing: it works on its own copy in a temporary folder. It measures, at the source's size and at
//! `AGORA_MEASURE_SCALE` times its events and audit rows:
//! - the first copy: `export_to` (the snapshot a cold standby gets) and `verify`, with its size;
//! - catching up: reading every event by `events_after` pages, as the event stream would;
//! - applying: appending those events one transaction each into an empty store (the slowest a standby can apply them);
//! - the table feed: a SHA-256 digest over every exported table's rows, as each 30 s round would compute.
//!
//! And, from 2026-12-04 (ADR-0086 Amendment B, t-947 slice 3), what the audit hash chain adds:
//! - migration 26 at the first start of a hub older than the chain (linking every audit row), on a copy made before any store opens it;
//! - `agora hub audit verify` (the whole chain) and an import's copy and check (`copy_for_import`, which verifies the chain);
//! - the chain's size, and its feed digest whole (the `audit_chain` row of the table feed).
//!
//! The source is only read: copied by `VACUUM INTO` through a read-only connection, never opened as a store (which would migrate it).
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_hub::store::{EventStore, SqliteStore, EXPORTED_TABLES};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Instant;

fn size(path: &Path) -> u64 {
    ["", "-wal"]
        .iter()
        .map(|s| {
            std::fs::metadata(format!("{}{s}", path.display()))
                .map(|m| m.len())
                .unwrap_or(0)
        })
        .sum()
}

fn all_events(store: &SqliteStore) -> (Vec<agora_hub::store::StoredEvent>, f64) {
    let t = Instant::now();
    let (mut out, mut at) = (Vec::new(), 0);
    loop {
        let page = store.events_after(at, 1000).unwrap();
        let Some(last) = page.last() else { break };
        at = last.pos;
        out.extend(page);
    }
    (out, t.elapsed().as_secs_f64())
}

/// A digest per exported table over its rows in rowid order (the feed would order by primary key; the cost is the same scan).
fn digests(path: &Path) -> Vec<(String, usize, f64)> {
    let conn =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let mut out = Vec::new();
    for t in EXPORTED_TABLES.iter().filter(|t| **t != "events") {
        let start = Instant::now();
        let Ok(mut stmt) = conn.prepare(&format!("SELECT * FROM \"{t}\"")) else {
            continue;
        };
        let cols = stmt.column_count();
        let mut h = Sha256::new();
        let mut rows = 0usize;
        let mut q = stmt.query([]).unwrap();
        while let Some(r) = q.next().unwrap() {
            rows += 1;
            for i in 0..cols {
                match r.get_ref(i).unwrap() {
                    rusqlite::types::ValueRef::Null => h.update([0u8]),
                    rusqlite::types::ValueRef::Integer(v) => h.update(v.to_le_bytes()),
                    rusqlite::types::ValueRef::Real(v) => h.update(v.to_le_bytes()),
                    rusqlite::types::ValueRef::Text(b) | rusqlite::types::ValueRef::Blob(b) => {
                        h.update((b.len() as u64).to_le_bytes());
                        h.update(b);
                    }
                }
            }
        }
        let _ = h.finalize();
        out.push(((*t).to_string(), rows, start.elapsed().as_secs_f64()));
    }
    out
}

fn measure(label: &str, db: &Path, dir: &Path) {
    let store = SqliteStore::open(db).unwrap();
    println!("MEASURE [{label}] database {} bytes", size(db));

    let snap = dir.join(format!("{label}-snapshot.db"));
    let _ = std::fs::remove_file(&snap);
    let t = Instant::now();
    store.export_to(&snap).unwrap();
    let export_s = t.elapsed().as_secs_f64();
    let t = Instant::now();
    agora_hub::store::verify(&snap).unwrap();
    let verify_s = t.elapsed().as_secs_f64();
    println!(
        "MEASURE [{label}] first copy: export {export_s:.2} s, verify {verify_s:.2} s, {} bytes",
        size(&snap)
    );

    let (events, read_s) = all_events(&store);
    let bytes: usize = events.iter().map(|e| e.payload.len()).sum();
    println!(
        "MEASURE [{label}] catch-up read: {} events, {} payload bytes in {read_s:.2} s ({:.0} events/s)",
        events.len(),
        bytes,
        events.len() as f64 / read_s.max(1e-9)
    );

    let replica = dir.join(format!("{label}-replica.db"));
    let _ = std::fs::remove_file(&replica);
    let target = SqliteStore::open(&replica).unwrap();
    let sample = events.len().min(20_000);
    let t = Instant::now();
    for e in &events[..sample] {
        target
            .append(&e.producer, e.seq, e.at_ms, &e.payload)
            .unwrap();
    }
    let apply_s = t.elapsed().as_secs_f64();
    println!(
        "MEASURE [{label}] apply one transaction per event: {sample} events in {apply_s:.2} s ({:.0} events/s)",
        sample as f64 / apply_s.max(1e-9)
    );

    let mut total = 0.0;
    for (t, rows, s) in digests(db) {
        total += s;
        if rows > 0 {
            println!(
                "MEASURE [{label}] feed digest {t}: {rows} rows in {:.1} ms",
                s * 1000.0
            );
        }
    }
    println!(
        "MEASURE [{label}] feed digest, every table but events: {:.1} ms",
        total * 1000.0
    );
}

/// Adds `factor - 1` times the source's events (new producer names, same payload sizes) and audit rows, so the copy is `factor` times
/// as large in both. Raw SQL on a file no store has opened yet, so the migrations after it run over all of it.
fn scale(db: &Path, factor: u64) {
    let mut conn = rusqlite::Connection::open(db).unwrap();
    let tx = conn.transaction().unwrap();
    {
        let events: Vec<(String, i64, i64, Vec<u8>)> = tx
            .prepare("SELECT producer, seq, at_ms, payload FROM events ORDER BY pos")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let mut ins = tx
            .prepare("INSERT INTO events (producer, seq, at_ms, payload) VALUES (?1, ?2, ?3, ?4)")
            .unwrap();
        for k in 1..factor {
            for (producer, seq, at_ms, payload) in &events {
                ins.execute(rusqlite::params![
                    format!("{producer}-x{k}"),
                    seq,
                    at_ms,
                    payload
                ])
                .unwrap();
            }
        }
        let audit: i64 = tx
            .query_row("SELECT MAX(id) FROM audit", [], |r| {
                r.get::<_, Option<i64>>(0)
            })
            .unwrap()
            .unwrap_or(0);
        for _ in 1..factor {
            tx.execute(
                "INSERT INTO audit (at_ms, who, action, node, outcome, session) \
                 SELECT at_ms, who, action, node, outcome, session FROM audit WHERE id <= ?1",
                [audit],
            )
            .unwrap();
        }
    }
    tx.commit().unwrap();
}

/// A copy of `src` by `VACUUM INTO` through a read-only connection: the source is only read, and no store opens it.
fn raw_copy(src: &Path, out: &Path) {
    let _ = std::fs::remove_file(out);
    rusqlite::Connection::open_with_flags(src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
        .execute("VACUUM INTO ?1", [out.to_str().unwrap()])
        .unwrap();
}

/// This process's peak resident memory so far (`VmHWM`), in bytes; 0 where it cannot be read.
fn peak_rss() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmHWM:"))
                .map(str::to_string)
        })
        .and_then(|l| {
            l.split_whitespace()
                .nth(1)
                .and_then(|k| k.parse::<u64>().ok())
        })
        .map_or(0, |kb| kb * 1024)
}

/// The audit chain's costs on `db` (a raw copy no store has opened): migration 26, verify, an import's copy and check, the chain's size.
fn chain(label: &str, db: &Path, dir: &Path) {
    let before = size(db);
    let version: i64 = rusqlite::Connection::open(db)
        .unwrap()
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    let rows: i64 = rusqlite::Connection::open(db)
        .unwrap()
        .query_row("SELECT COUNT(*) FROM audit", [], |r| r.get(0))
        .unwrap();
    let t = Instant::now();
    let store = SqliteStore::open(db).unwrap();
    let migrate_s = t.elapsed().as_secs_f64();
    drop(store);
    // Checkpointed, so the size is the file's.
    rusqlite::Connection::open(db)
        .unwrap()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    let after = size(db);
    println!(
        "MEASURE [{label}] migration from schema {version}: {rows} audit rows linked in {migrate_s:.2} s; {before} -> {after} bytes (+{} bytes, {:.1} bytes per link)",
        after.saturating_sub(before),
        after.saturating_sub(before) as f64 / (rows.max(1)) as f64
    );
    let peak0 = peak_rss();
    let t = Instant::now();
    let (report, _) = agora_hub::audit_chain::verify_file(db, None).unwrap();
    let verify_s = t.elapsed().as_secs_f64();
    println!(
        "MEASURE [{label}] audit verify: {} links in {verify_s:.2} s ({:.0} links/s); peak memory {} -> {} bytes",
        report.links,
        report.links as f64 / verify_s.max(1e-9),
        peak0,
        peak_rss()
    );
    let imported = dir.join(format!("{label}-import.db"));
    let _ = std::fs::remove_file(&imported);
    let t = Instant::now();
    agora_hub::store::copy_for_import(db, &imported).unwrap();
    println!(
        "MEASURE [{label}] import copy and check (with the chain's verify): {:.2} s, {} bytes",
        t.elapsed().as_secs_f64(),
        size(&imported)
    );
    let _ = std::fs::remove_file(&imported);
}

#[test]
#[ignore]
fn replication_costs_against_hub_size() {
    let src =
        std::path::PathBuf::from(std::env::var("AGORA_MEASURE_DB").expect("AGORA_MEASURE_DB"));
    let factor: u64 = std::env::var("AGORA_MEASURE_SCALE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let dir =
        std::env::temp_dir().join(format!("agora-replication-measure-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Our own copies, so the source is only read; each is scaled (raw) before any store opens it, so migration 26 runs over all of it.
    let copy = dir.join("copy.db");
    raw_copy(&src, &copy);
    chain("as is", &copy, &dir);
    measure("as is", &copy, &dir);
    if factor > 1 {
        let big = dir.join("big.db");
        raw_copy(&src, &big);
        scale(&big, factor);
        let label = format!("x{factor}");
        chain(&label, &big, &dir);
        measure(&label, &big, &dir);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

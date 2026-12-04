//! Measurement only (ADR-0086 step 4, t-947 slice 4b): what the hub's replication server costs on a hub of a real size. Run with
//! `AGORA_MEASURE_DB=<copy of a hub.db> [AGORA_MEASURE_SCALE=10] cargo test --release -p agora-hub --test replication -- --ignored --nocapture`.
//! The source is only read (copied by `VACUUM INTO` through a read-only connection); everything runs on copies in a private folder
//! under the temporary directory, removed at the end. At the source's size and at `AGORA_MEASURE_SCALE` times its events and audit rows:
//! - a feed round: every fed table read and digested on the reader, when nothing changed and after one change, with the bytes it sends;
//! - the audit tails read from the start (the most a round ever reads, in pages);
//! - the snapshot (`make_snapshot`: the export from a reader, its digests and SHA-256), its size, while a writer keeps writing: the
//!   writer's slowest write meanwhile (the hub's connection is never taken by the snapshot) and the WAL before and after (the one long
//!   read keeps it from being checkpointed past it);
//! - reading and encoding every event as the stream sends them.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use agora_hub::replica;
use agora_hub::store::{EventStore, SqliteStore};
use prost::Message;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn raw_copy(src: &Path, out: &Path) {
    let _ = std::fs::remove_file(out);
    rusqlite::Connection::open_with_flags(src, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
        .execute("VACUUM INTO ?1", [out.to_str().unwrap()])
        .unwrap();
}

/// `factor` times the events and audit rows (the same as `replication_measure.rs`), before any store opens the copy.
fn scale(db: &Path, factor: u64) {
    let mut conn = rusqlite::Connection::open(db).unwrap();
    let tx = conn.transaction().unwrap();
    for k in 1..factor {
        tx.execute(
            "INSERT INTO events (producer, seq, at_ms, payload) SELECT producer || '-x' || ?1, seq, at_ms, payload FROM events \
             WHERE producer NOT LIKE '%-x%' ORDER BY pos",
            [i64::try_from(k).unwrap()],
        )
        .unwrap();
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
    tx.commit().unwrap();
}

fn wal(db: &Path) -> u64 {
    std::fs::metadata(format!("{}-wal", db.display()))
        .map(|m| m.len())
        .unwrap_or(0)
}

fn mb(b: u64) -> f64 {
    b as f64 / 1e6
}

fn feed_round(
    reader: &rusqlite::Connection,
    last: &mut std::collections::HashMap<String, Vec<u8>>,
) -> (f64, u64, usize) {
    let t = Instant::now();
    let (mut bytes, mut tables) = (0u64, 0usize);
    for name in replica::fed_tables() {
        // As the server does: the digest as the rows go by, the rows read only for a table that changed.
        if last.get(name) == Some(&replica::table_digest(reader, name).unwrap()) {
            continue;
        }
        let table = replica::read_table(reader, name).unwrap();
        tables += 1;
        bytes += table
            .rows
            .iter()
            .map(|r| r.encoded_len() as u64)
            .sum::<u64>();
        last.insert(name.to_string(), table.digest);
    }
    (t.elapsed().as_secs_f64() * 1e3, bytes, tables)
}

fn measure(label: &str, db: &Path) {
    // A hub's own store on the copy (this migrates it, as a real hub's first start would).
    let store = Arc::new(SqliteStore::open(db).unwrap());
    let events: i64 = store.lock_free_count("events");
    let audit: i64 = store.lock_free_count("audit");
    println!(
        "REPLICA[{label}] hub.db {:.1} MB, {events} events, {audit} audit rows",
        mb(std::fs::metadata(db).unwrap().len())
    );
    let reader = agora_hub::store::open_reader(db).unwrap();

    let mut last = std::collections::HashMap::new();
    let (first_ms, first_bytes, first_tables) = feed_round(&reader, &mut last);
    let (idle_ms, idle_bytes, idle_tables) = feed_round(&reader, &mut last);
    store.set_setting("measure.replica", b"1").unwrap();
    let (one_ms, one_bytes, one_tables) = feed_round(&reader, &mut last);
    println!(
        "REPLICA[{label}] feed round: first {first_ms:.2} ms ({first_tables} tables, {first_bytes} B), idle {idle_ms:.2} ms ({idle_tables}, {idle_bytes} B), after one change {one_ms:.2} ms ({one_tables}, {one_bytes} B)"
    );

    let t = Instant::now();
    let (mut a, mut c, mut rows, mut bytes) = (0u64, 0u64, 0usize, 0u64);
    loop {
        let tails = replica::tails(&reader, a, c, 2000).unwrap();
        if tails.audit.rows.is_empty() && tails.chain.rows.is_empty() {
            break;
        }
        rows += tails.audit.rows.len() + tails.chain.rows.len();
        bytes += tails
            .audit
            .rows
            .iter()
            .chain(tails.chain.rows.iter())
            .map(|r| r.encoded_len() as u64)
            .sum::<u64>();
        a = tails.audit_last;
        c = tails.chain_last;
    }
    println!(
        "REPLICA[{label}] audit tails from the start: {rows} rows and links, {:.1} MB, {:.2} s",
        mb(bytes),
        t.elapsed().as_secs_f64()
    );

    let t = Instant::now();
    let mut at = 0u64;
    let (mut n, mut bytes) = (0u64, 0u64);
    let mut st = reader
        .prepare("SELECT pos, producer, seq, at_ms, payload FROM events WHERE pos > ?1 ORDER BY pos LIMIT 1000")
        .unwrap();
    loop {
        let page: Vec<(i64, String, i64, i64, Vec<u8>)> = st
            .query_map([i64::try_from(at).unwrap()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let Some(last) = page.last() else { break };
        at = u64::try_from(last.0).unwrap();
        let mut batch = agora_protocol::v1::ReplicaEvents::default();
        for (pos, producer, seq, at_ms, payload) in page {
            let mut event =
                agora_protocol::v1::Event::decode(payload.as_slice()).unwrap_or_default();
            event.producer_id = producer;
            event.seq = u64::try_from(seq).unwrap();
            event.at_ms = u64::try_from(at_ms).unwrap();
            batch.events.push(agora_protocol::v1::PositionedEvent {
                pos: u64::try_from(pos).unwrap(),
                event: Some(event),
            });
            n += 1;
        }
        bytes += batch.encode_to_vec().len() as u64;
    }
    drop(st);
    let s = t.elapsed().as_secs_f64();
    println!(
        "REPLICA[{label}] stream read+encode: {n} events, {:.1} MB, {s:.2} s, {:.0} events/s",
        mb(bytes),
        n as f64 / s
    );

    // The snapshot while a writer keeps writing on the hub's connection.
    let dir = replica::snapshot_dir(db).unwrap();
    // The writer's slowest write with nothing else running.
    let baseline = writer_worst(&store);
    let stop = Arc::new(AtomicBool::new(false));
    let writer = {
        let (store, stop) = (Arc::clone(&store), Arc::clone(&stop));
        std::thread::spawn(move || {
            let mut took = Vec::new();
            while !stop.load(Ordering::SeqCst) {
                let t = Instant::now();
                store
                    .set_setting("measure.writer", &(took.len() as u64).to_be_bytes())
                    .unwrap();
                took.push(t.elapsed().as_secs_f64() * 1e3);
                std::thread::sleep(Duration::from_millis(2));
            }
            took.sort_by(f64::total_cmp);
            took
        })
    };
    // The WAL emptied, so its growth is the snapshot's.
    std::thread::sleep(Duration::from_millis(200));
    rusqlite::Connection::open(db)
        .unwrap()
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    let wal_before = wal(db);
    let t = Instant::now();
    let snap = replica::make_snapshot(db, &dir).unwrap();
    let made = t.elapsed().as_secs_f64();
    let wal_after = wal(db);
    stop.store(true, Ordering::SeqCst);
    let took = writer.join().unwrap();
    let writes = took.len();
    let at = |q: f64| took[((took.len() - 1) as f64 * q) as usize];
    // Once the long read is over, a checkpoint takes the WAL back.
    rusqlite::Connection::open(db)
        .unwrap()
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    let wal_reclaimed = wal(db);
    println!(
        "REPLICA[{label}] snapshot: {made:.2} s, {:.1} MB; meanwhile {writes} writes on the hub's connection, median {:.2} ms, p99 {:.1} ms, slowest {:.1} ms (without a snapshot, slowest {:.1} ms); WAL {:.2} MB before, {:.2} MB after, {:.2} MB after a checkpoint",
        mb(snap.size),
        at(0.5),
        at(0.99),
        at(1.0),
        baseline.as_secs_f64() * 1e3,
        mb(wal_before),
        mb(wal_after),
        mb(wal_reclaimed)
    );
    drop(snap);
    drop(reader);
}

/// The slowest of 300 writes on the hub's connection, 2 ms apart, with nothing else running.
fn writer_worst(store: &SqliteStore) -> Duration {
    let mut worst = Duration::ZERO;
    for i in 0..300u64 {
        let t = Instant::now();
        store
            .set_setting("measure.baseline", &i.to_be_bytes())
            .unwrap();
        worst = worst.max(t.elapsed());
        std::thread::sleep(Duration::from_millis(2));
    }
    worst
}

trait Count {
    fn lock_free_count(&self, table: &str) -> i64;
}

impl Count for SqliteStore {
    fn lock_free_count(&self, table: &str) -> i64 {
        let conn = agora_hub::store::open_reader(&self.path().unwrap()).unwrap();
        conn.query_row(&format!("SELECT COUNT(*) FROM \"{table}\""), [], |r| {
            r.get(0)
        })
        .unwrap()
    }
}

#[test]
#[ignore]
fn replication_server_costs_against_hub_size() {
    let src =
        std::path::PathBuf::from(std::env::var("AGORA_MEASURE_DB").expect("AGORA_MEASURE_DB"));
    let factor: u64 = std::env::var("AGORA_MEASURE_SCALE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(10);
    let dir = std::env::temp_dir().join(format!("agora-replica-measure-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let copy = dir.join("as-is").join("hub.db");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    raw_copy(&src, &copy);
    measure("as is", &copy);
    if factor > 1 {
        let big = dir.join("big").join("hub.db");
        std::fs::create_dir_all(big.parent().unwrap()).unwrap();
        raw_copy(&src, &big);
        scale(&big, factor);
        measure(&format!("x{factor}"), &big);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

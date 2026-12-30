//! Notices that a claim ended (taken back, or handed on), kept until the holder's machine answers (t-17328,
//! t-17688: a link can be dead before the hub sees it). Store the former
//! claim with the board write, not the message text. Only a connected machine
//! needs delivery state in memory. All changes run under the hub lock.
use super::{Hub, Inner};
use crate::projection::{qualified, split_key};
use crate::store::{EventStore, StoreError};
use agora_protocol::v1::{command_response, CommandResponse};
use std::collections::BTreeMap;
use tokio::sync::oneshot::{error::TryRecvError, Receiver};

const LIMIT: usize = 64;
const RETRY_MS: u64 = 30_000;
const LINK_WINDOW_MS: u64 = 10 * 60_000;

// Project, task, previous local agent, the revision of its claim, and
// whether the task was handed on to another agent rather than taken back.
// Keep the revision: a late answer cannot remove a later take-back.
type Claim = (String, String, String, u64, bool);

pub(super) type Pending = BTreeMap<String, Vec<Delivery>>;

pub(super) struct Delivery {
    claim: Claim,
    reply: Option<Receiver<CommandResponse>>,
    next: u64,
    until: u64,
    // Taken back over an open link: a refusal that outlasts the window ends
    // the notice. One kept for an absent machine waits for the next link.
    live: bool,
    done: bool,
}

impl Delivery {
    fn new(claim: Claim) -> Self {
        Delivery {
            claim,
            reply: None,
            next: 0,
            until: 0,
            live: false,
            done: false,
        }
    }
}

fn key(node: &str) -> String {
    format!("board-take-back.{node}")
}

// A stored take-back keeps the four parts it had before hand-ons came.
fn encode(rows: &[Claim]) -> Result<Vec<u8>, StoreError> {
    let rows: Vec<serde_json::Value> = rows
        .iter()
        .map(|(project, task, agent, revision, moved)| match moved {
            true => serde_json::json!([project, task, agent, revision, true]),
            false => serde_json::json!([project, task, agent, revision]),
        })
        .collect();
    serde_json::to_vec(&rows).map_err(|e| StoreError(e.to_string()))
}

fn decode(bytes: &[u8]) -> Result<Vec<Claim>, serde_json::Error> {
    let mut rows: Vec<serde_json::Value> = serde_json::from_slice(bytes)?;
    for parts in rows.iter_mut().filter_map(|row| row.as_array_mut()) {
        if parts.len() == 4 {
            parts.push(false.into());
        }
    }
    rows.into_iter().map(serde_json::from_value).collect()
}

impl Hub {
    fn stored_take_backs(&self, node: &str) -> Result<Vec<Claim>, StoreError> {
        match self.store.setting(&key(node))? {
            None => Ok(Vec::new()),
            // Only malformed content counts as empty. A store read error
            // above must not turn a later write into a replacement queue.
            Some(bytes) => Ok(decode(&bytes).unwrap_or_else(|_| {
                crate::log_line!("board take-back: {node}: unreadable notice data");
                Vec::new()
            })),
        }
    }

    /// Build the setting for store_board. A refused write has no side effects.
    pub(super) fn take_back_setting(
        &self,
        holder: &str,
        project: &str,
        task: &str,
        revision: u64,
        moved: bool,
    ) -> Result<Option<(String, Vec<u8>)>, StoreError> {
        let Some((node, agent)) = split_key(holder) else {
            return Ok(None);
        };
        let mut rows = self.stored_take_backs(node)?;
        rows.retain(|(p, id, a, _, _)| p != project || id != task || a != agent);
        rows.push((project.into(), task.into(), agent.into(), revision, moved));
        let drop_count = rows.len().saturating_sub(LIMIT);
        if drop_count > 0 {
            rows.drain(..drop_count);
            crate::log_line!(
                "board take-back: {node}: dropping {drop_count} oldest pending notices"
            );
        }
        Ok(Some((key(node), encode(&rows)?)))
    }

    /// The board write that kept the notice is stored: send it now when the
    /// machine is connected. It leaves the store only with the answer, so a
    /// link that was already dead loses nothing.
    pub(super) fn send_take_back(
        &self,
        g: &mut Inner,
        holder: &str,
        claim: (&str, &str),
        now: u64,
    ) {
        let Some((node, agent)) = split_key(holder) else {
            return;
        };
        if !self.router().is_connected(node) {
            return;
        }
        let rows = match self.stored_take_backs(node) {
            Ok(rows) => rows,
            Err(e) => {
                crate::log_line!("board take-back: {node}: unable to read pending notices: {e}");
                return;
            }
        };
        // Every stored row gets its place here: what is retired later is
        // written from this list. An older row this link gave up on stays so.
        let mut previous = g.take_backs.remove(node).unwrap_or_default();
        let mut pending = Vec::with_capacity(rows.len());
        for row in rows {
            let mut item = match previous.iter().position(|old| old.claim == row) {
                Some(i) => previous.swap_remove(i),
                None => Delivery::new(row),
            };
            let (project, task, to, _, _) = &item.claim;
            if (project.as_str(), task.as_str(), to.as_str()) == (claim.0, claim.1, agent) {
                item.until = now.saturating_add(LINK_WINDOW_MS);
                item.live = true;
            }
            pending.push(item);
        }
        if self.deliver_take_backs(g, node, &mut pending, now) {
            g.take_backs.insert(node.to_owned(), pending);
        }
    }

    pub(super) fn forget_take_backs(&self, g: &mut Inner, node: &str) {
        g.take_backs.remove(node);
        if let Err(e) = self.store.remove_setting(&key(node)) {
            crate::log_line!("board take-back: {node}: could not forget pending notices: {e}");
        }
    }

    /// A replacement link can open while the previous one's response is
    /// already on the way. Carry that receiver over, keyed by the exact claim.
    pub(super) fn replay_take_backs(&self, g: &mut Inner, node: &str, now: u64) {
        let rows = match self.stored_take_backs(node) {
            Ok(rows) => rows,
            Err(e) => {
                crate::log_line!("board take-back: {node}: unable to read pending notices: {e}");
                return;
            }
        };
        let mut previous = g.take_backs.remove(node).unwrap_or_default();
        if rows.is_empty() {
            return;
        }
        let mut pending = Vec::new();
        for claim in rows {
            let mut item = match previous.iter().position(|old| old.claim == claim) {
                Some(i) => previous.swap_remove(i),
                None => Delivery::new(claim),
            };
            item.live = false;
            item.until = now.saturating_add(LINK_WINDOW_MS);
            if !item.done {
                item.next = 0;
            }
            pending.push(item);
        }
        if self.deliver_take_backs(g, node, &mut pending, now) {
            g.take_backs.insert(node.to_owned(), pending);
        }
    }

    /// Poll on the existing off-runtime board tick. No I/O for an empty queue.
    pub(crate) fn tick_take_backs(&self, now: u64) {
        let mut g = self.lock();
        let mut pending = std::mem::take(&mut g.take_backs);
        pending.retain(|node, rows| {
            // While offline another take-back can be appended to storage. Only
            // rewrite from the fresh list loaded when the machine returns.
            !self.router().is_connected(node) || self.deliver_take_backs(&g, node, rows, now)
        });
        g.take_backs = pending;
    }

    fn deliver_take_backs(
        &self,
        g: &Inner,
        node: &str,
        rows: &mut Vec<Delivery>,
        now: u64,
    ) -> bool {
        for row in rows.iter_mut().filter(|row| !row.done) {
            if let Some(reply) = &mut row.reply {
                match reply.try_recv() {
                    Ok(response)
                        if matches!(response.result, Some(command_response::Result::Ok(_))) =>
                    {
                        row.next = 0;
                        row.done = true;
                        continue;
                    }
                    // A pending post may still arrive. Never start a second concurrent copy.
                    Err(TryRecvError::Empty) => continue,
                    _ => row.reply = None,
                }
            }
            // The agent may not be registered yet. Keep the claim on disk
            // after ten minutes of refusals and try again on the next link.
            if now >= row.until {
                row.done |= row.live;
                continue;
            }
            if now < row.next {
                continue;
            }
            let (project, task, agent, _, moved) = &row.claim;
            let holder = qualified(node, agent);
            let id = qualified(project, task);
            if g.view
                .tasks
                .get(&id)
                .or_else(|| g.view.archived_tasks.get(&id))
                .is_none_or(|card| card.board_revision.is_none() || card.owner == holder)
            {
                row.done = true;
                continue;
            }
            row.reply = if *moved {
                super::task_transfer::tell_holder(self.router(), &holder, task)
            } else {
                super::task_transfer::tell_holder_taken_back(self.router(), &holder, task)
            };
            row.next = now.saturating_add(RETRY_MS);
        }
        // An ACK is final in memory. Back off failed store writes without
        // ever re-sending a notice the machine already acknowledged.
        if rows.iter().any(|r| r.done) && !rows.iter().any(|r| r.done && r.next > now) {
            let left: Vec<_> = rows
                .iter()
                .filter(|r| !r.done)
                .map(|r| r.claim.clone())
                .collect();
            let saved = if left.is_empty() {
                self.store.remove_setting(&key(node))
            } else {
                encode(&left).and_then(|bytes| self.store.set_setting(&key(node), &bytes))
            };
            match saved {
                Ok(()) => rows.retain(|r| !r.done),
                Err(e) => {
                    for row in rows.iter_mut().filter(|row| row.done) {
                        row.next = now.saturating_add(RETRY_MS);
                    }
                    crate::log_line!("board take-back: {node}: could not retire notices: {e}")
                }
            }
        }
        rows.iter()
            .any(|r| r.done || r.reply.is_some() || now < r.until)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    #[test]
    fn offline_holder_read_error_does_not_replace_the_waiting_queue() {
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let _guard = hub.lock();
        let (key, bytes) = hub
            .take_back_setting("alpha/a", "p", "t-1", 1, false)
            .unwrap()
            .unwrap();
        hub.store.set_setting(&key, &bytes).unwrap();
        // Fail the SELECT on this connection only, leaving the durable row intact.
        hub.store
            .lock()
            .unwrap()
            .execute_batch("CREATE TEMP TABLE settings (key TEXT)")
            .unwrap();
        assert!(hub.store.setting(&key).is_err());
        let attempt = hub.take_back_setting("alpha/a", "p", "t-2", 2, false);
        hub.store
            .lock()
            .unwrap()
            .execute_batch("DROP TABLE temp.settings")
            .unwrap();
        assert!(
            attempt.is_err(),
            "a failed read must not produce a replacement"
        );
        let (_, merged) = hub
            .take_back_setting("alpha/a", "p", "t-2", 2, false)
            .unwrap()
            .unwrap();
        let rows = decode(&merged).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].1, "t-1");
    }

    #[test]
    fn a_row_kept_before_hand_ons_came_reads_as_a_take_back_and_is_written_the_same() {
        let old = br#"[["p","t-1","a",7]]"#;
        let mut rows = decode(old).unwrap();
        assert_eq!(rows, [("p".into(), "t-1".into(), "a".into(), 7, false)]);
        assert_eq!(encode(&rows).unwrap(), old);
        rows.push(("p".into(), "t-2".into(), "a".into(), 8, true));
        assert_eq!(decode(&encode(&rows).unwrap()).unwrap(), rows);
    }

    #[test]
    fn offline_holder_queue_bounds_replaces_and_forgets() {
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let mut g = hub.lock();
        for n in 1..=65 {
            let (key, bytes) = hub
                .take_back_setting("alpha/a", "p", &format!("t-{n}"), n, false)
                .unwrap()
                .unwrap();
            hub.store.set_setting(&key, &bytes).unwrap();
        }
        let rows = hub.stored_take_backs("alpha").unwrap();
        assert_eq!(rows.len(), 64);
        assert_eq!(rows[0].1, "t-2");
        let (key, bytes) = hub
            .take_back_setting("alpha/a", "p", "t-2", 99, false)
            .unwrap()
            .unwrap();
        hub.store.set_setting(&key, &bytes).unwrap();
        let rows = hub.stored_take_backs("alpha").unwrap();
        assert_eq!(rows.len(), 64);
        assert_eq!(rows.last().unwrap().3, 99);
        assert_eq!(rows[0].1, "t-3");
        hub.forget_take_backs(&mut g, "alpha");
        assert!(hub.stored_take_backs("alpha").unwrap().is_empty());
    }
}

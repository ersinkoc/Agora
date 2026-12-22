//! t-13332: the node's event log with what could not be written to it yet. A disk without room must never stop agents, and what happened
//! meanwhile must still reach the hub: an agent's end that was dropped left it running there for ever, with no hole in the numbers for
//! the hub to ask about. So an event the disk refuses waits in memory, and everything after it waits behind it.
//!
//! An event gets its number only when it is written, so one that waits is never sent, and a node killed meanwhile never leaves its number
//! to another event the hub would take as a repeat. At most [`MAX_WAITING_BYTES`] wait: past it the oldest go, and once the rest is
//! written the node says afresh what is true now ([`EventSink::write_waiting`]). Those that went are in no record (the operational log
//! says how many); nor is what waited in a node killed, or stopped, before there was room.

use super::*;
use std::collections::VecDeque;
use std::ops::{Deref, DerefMut};

/// How much waits in memory, as the events' encoded bytes.
pub(super) const MAX_WAITING_BYTES: usize = 4 * 1024 * 1024;

/// The log, and what waits for room in it. Everything but the functions here goes to the log as it is.
pub(super) struct EventLog {
    log: DiskEventLog,
    /// Oldest first, each with its encoded size (without a number).
    waiting: VecDeque<(v1::Event, usize)>,
    bytes: usize,
    /// How many of those waiting went for the bound.
    lost: u64,
}

impl Deref for EventLog {
    type Target = DiskEventLog;
    fn deref(&self) -> &DiskEventLog {
        &self.log
    }
}

impl DerefMut for EventLog {
    fn deref_mut(&mut self) -> &mut DiskEventLog {
        &mut self.log
    }
}

impl EventLog {
    pub(super) fn new(log: DiskEventLog) -> Self {
        Self {
            log,
            waiting: VecDeque::new(),
            bytes: 0,
            lost: 0,
        }
    }

    /// Whether nothing waits: then [`Self::write`] is all an event needs.
    pub(super) fn nothing_waits(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Gives `ev` the next number and writes it.
    pub(super) fn write(&mut self, ev: &mut v1::Event) -> io::Result<u64> {
        ev.seq = self.log.next_seq();
        Ok(self.log.append(&ev.encode_to_vec())?.seq)
    }

    /// `ev` waits for room, behind what waits already: the disk refused it, or what is before it.
    pub(super) fn keep(&mut self, mut ev: v1::Event, refused: &io::Error) {
        ev.seq = 0;
        let size = ev.encoded_len();
        // One the log never takes would hold up all those behind it (`+ 16`: its number, not given yet).
        if size + 16 > crate::event_buffer::MAX_PAYLOAD as usize {
            crate::log_line!("events: one of {size} bytes is too large for the log and is dropped");
            return;
        }
        if self.waiting.is_empty() {
            // Operational log, not UI text: said once, until everything is written again.
            crate::log_line!("events: not written, kept in memory until there is room: {refused}");
        }
        self.waiting.push_back((ev, size));
        self.bytes += size;
        while self.bytes > MAX_WAITING_BYTES {
            let Some((_, size)) = self.waiting.pop_front() else {
                break;
            };
            self.bytes -= size;
            self.lost += 1;
        }
    }

    /// Writes what waits, oldest first, as far as the disk takes it: each written with its number.
    pub(super) fn write_waiting(&mut self) -> Vec<(u64, v1::Event)> {
        let mut written = Vec::new();
        while let Some((mut ev, size)) = self.waiting.pop_front() {
            match self.write(&mut ev) {
                Ok(seq) => {
                    self.bytes -= size;
                    written.push((seq, ev));
                }
                Err(_) => {
                    self.waiting.push_front((ev, size));
                    break;
                }
            }
        }
        if !written.is_empty() && self.waiting.is_empty() {
            crate::log_line!("events: written again, {} lost for the bound", self.lost);
        }
        written
    }

    /// Whether some went for the bound and all the others are written: true once.
    pub(super) fn take_lost(&mut self) -> bool {
        self.waiting.is_empty() && std::mem::take(&mut self.lost) > 0
    }

    /// How many wait, those that went included.
    pub(super) fn unwritten(&self) -> u64 {
        self.waiting.len() as u64 + self.lost
    }
}

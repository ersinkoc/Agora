//! A conversation's transcript: appending, seeding from the file, and the entries a run produces.

use super::*;

/// t-17018: what a conversation's file says of prompts that waited, also of those too old for the ring. It is read back to
/// [`crate::transcript::TAIL_READ`] bytes; a prompt older than that with nothing said of it waits on.
#[derive(Default)]
pub(super) struct Settled {
    /// Taken out of the conversation again, or said dropped.
    back: BTreeSet<u64>,
    /// Said dropped.
    said: BTreeSet<u64>,
    /// No longer waiting: sent.
    went: BTreeSet<u64>,
    /// Said to be unsure: its send had begun, and nobody knows whether it arrived.
    unsure: BTreeSet<u64>,
}

impl Settled {
    pub(super) fn of(seed: &Seed) -> Self {
        let entries = || seed.entries.iter().map(|(e, _)| e);
        let named = |code: &str| -> BTreeSet<u64> {
            entries()
                .filter(|e| e.code == code)
                .filter_map(|e| e.params.get("entries"))
                .flat_map(|ids| ids.split(',').filter_map(|id| id.parse().ok()))
                .collect()
        };
        let said = named(QUEUE_DROPPED);
        Self {
            back: seed.removed.union(&said).copied().collect(),
            went: entries()
                .filter(|e| !e.queued)
                .map(|e| e.entry_id)
                .collect(),
            unsure: named(PROMPT_UNSURE),
            said,
        }
    }

    /// t-18269: whether the file says of one of the kept prompts neither that it went, nor that it was taken back, nor that nobody knows.
    pub(super) fn leaves_unsaid(&self, found: &Found, high: u64) -> bool {
        let known = [&self.went, &self.back, &self.unsure];
        let mut tags = found.prompts.iter().chain(&found.sent).map(|p| p.tag);
        found.gap > high || tags.any(|tag| !known.iter().any(|ids| ids.contains(&tag)))
    }
}

impl Transcript {
    pub(super) fn index(&self, id: u64) -> Option<usize> {
        self.entries.binary_search_by_key(&id, |e| e.entry_id).ok()
    }

    pub(super) fn size(e: &ChatEntry) -> usize {
        e.text.len()
            + e.path.len()
            + e.code.len()
            + e.params
                .iter()
                .map(|(k, v)| k.len() + v.len())
                .sum::<usize>()
            + e.call_id.len()
            + e.output.len()
            + e.approval_id.len()
            + e.paths.iter().map(|p| p.path.len()).sum::<usize>()
            + e.plan_steps.iter().map(|s| s.text.len()).sum::<usize>()
    }

    pub(super) fn over(&self) -> bool {
        self.entries.len() > MAX_ENTRIES || self.bytes > MAX_BYTES
    }

    /// Keeps the ring within its bounds, and forgets what pointed at an entry that left it. The agent's words not sent to followers
    /// yet stay until they are (#1147): the operation's end sends them and bounds the ring again (`deliver`).
    pub(super) fn evict(&mut self) {
        while self.over() {
            if self
                .entries
                .front()
                .is_some_and(|e| self.live.unsent.contains_key(&e.entry_id))
            {
                break;
            }
            let Some(old) = self.entries.pop_front() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(Self::size(&old));
            self.keep_unsaved(&old);
            self.forget(&old);
        }
    }

    /// What is kept beside an entry for the file: its call's tool and arguments, and whether it is the plan.
    pub(super) fn side(&self, e: &ChatEntry) -> Side {
        Side {
            tool: (!e.call_id.is_empty())
                .then(|| self.calls.get(&e.call_id))
                .flatten()
                .filter(|c| c.entry == e.entry_id)
                .map(|c| (c.tool.clone(), c.args.clone())),
            plan: self.plan == Some(e.entry_id),
            cuts: {
                let mut c = self.cuts.get(&e.entry_id).cloned().unwrap_or_default();
                // A tool call still running: its output and arguments may stop inside a value the next version completes.
                c.provisional = e.kind == ChatKind::ToolCall as i32 && !finished(e.status);
                Box::new(c)
            },
        }
    }

    /// Review of #1103 (rounds 2 and 3): the words the writer holds back: while the agent is in a turn, each of its words said since it
    /// last left one with fewer than `span - 1` bytes of words after it, where `span` is the longest secret value. A value that starts
    /// in a word is then whole before any part of it is written. Nothing is held when the agent is not in a turn: words it says then
    /// are written at the next batch, and the end of what is written counts as a place cut (see `take`). A kill loses what is held.
    pub(super) fn held(&self, span: usize) -> BTreeSet<u64> {
        let mut held = BTreeSet::new();
        if !self.working {
            return held;
        }
        let mut after = 0usize;
        for e in self
            .entries
            .iter()
            .rev()
            .filter(|e| in_run(e))
            .take_while(|e| e.entry_id > self.closed_upto)
        {
            if after + 1 >= span {
                break;
            }
            held.insert(e.entry_id);
            after += e.text.len();
        }
        held
    }

    /// Notes where the node cut an entry's texts (only on a board that saves; replaces what an update of a field sent again).
    pub(super) fn note_cuts(&mut self, id: u64, f: impl FnOnce(&mut Cuts)) {
        if self.save.is_some() {
            let c = self.cuts.entry(id).or_default();
            f(c);
            if c.is_empty() {
                self.cuts.remove(&id);
            }
        }
    }

    /// An entry leaves the ring: one with a change not written yet goes to the next batch as it is (bounded, oldest dropped first).
    pub(super) fn keep_unsaved(&mut self, old: &ChatEntry) {
        if !self
            .save
            .as_ref()
            .is_some_and(|s| s.dirty.contains(&old.entry_id))
        {
            return;
        }
        let side = self.side(old);
        let size = Self::size(old);
        if let Some(s) = &mut self.save {
            s.dirty.remove(&old.entry_id);
            s.evicted_bytes += size;
            s.evicted.push_back((old.clone(), side));
            let mut gap = false;
            while s.evicted_bytes > EVICTED_MAX {
                let Some((e, _)) = s.evicted.pop_front() else {
                    break;
                };
                s.evicted_bytes = s.evicted_bytes.saturating_sub(Self::size(&e));
                gap |= in_run(&e);
            }
            if gap {
                // Words dropped here are never written: in the file, what was written before (the carry) lies right beside what is
                // written next, and the place between is an edge (review of #1103, round 4).
                self.carry_edges.push(self.carry.len());
                if self.carry.is_empty() {
                    self.carry_open = true;
                }
            }
        }
    }

    /// An entry changed (or is new): the next batch writes it.
    pub(super) fn changed(&mut self, id: u64, bytes: usize) {
        // Counted once per batch: an entry that changes many times (a tool call's output) is written once, as it is then, so its
        // changes neither wake the writer early nor fill the file with copies.
        if let Some(s) = &mut self.save {
            if s.dirty.insert(id) {
                s.grew(bytes);
            }
        }
    }

    /// Takes the entry at `i` out of the transcript (a new subscriber never sees it, and the file says it went).
    pub(super) fn take_out(&mut self, i: usize) {
        if let Some(old) = self.entries.remove(i) {
            self.bytes = self.bytes.saturating_sub(Self::size(&old));
            self.forget(&old);
            if let Some(s) = &mut self.save {
                s.dirty.remove(&old.entry_id);
                s.removed.push(old.entry_id);
                s.grew(16);
            }
        }
    }

    /// [`ChatBoard::drop_queued`] on this transcript. With `words` (F519067: the node dropped them, not the person), each prompt gets a
    /// notice of its own whose text is the prompt's words, so a client that opens the conversation later can give them back; without,
    /// one notice names them all, as before.
    pub(super) fn drop_queued(&mut self, entry_ids: &[u64], now_ms: u64, words: bool) {
        let mut said: Vec<(u64, String, usize)> = Vec::with_capacity(entry_ids.len());
        for id in entry_ids {
            if let Some(i) = self.index(*id) {
                if let Some(e) = self.entries.get(i) {
                    said.push((*id, e.text.clone(), e.attachments.len()));
                }
                self.take_out(i);
            } else {
                said.push((*id, String::new(), 0));
            }
        }
        if !words {
            let mut n = entry(ChatRole::Agent, ChatKind::Notice, String::new(), now_ms);
            n.code = QUEUE_DROPPED.into();
            let ids: Vec<String> = entry_ids.iter().map(u64::to_string).collect();
            n.params = HashMap::from([
                ("count".to_string(), entry_ids.len().to_string()),
                ("entries".to_string(), ids.join(",")),
            ]);
            self.add(n, now_ms);
            return;
        }
        for (id, text, images) in said {
            self.say_words(QUEUE_DROPPED, id, text, images, now_ms);
        }
    }

    /// F519067: the notice `code` about the prompt of entry `id` (it will not be sent, or, t-17018, nobody knows whether it was), with its
    /// words as the ring held them and how many images it had.
    fn say_words(&mut self, code: &str, id: u64, text: String, images: usize, now_ms: u64) {
        // An entry's text is at most `MAX_ENTRY_BYTES`, cut on a character boundary when it was longer, which only a text this close to
        // the cap can be.
        let at_cap = text.len() + 4 > MAX_ENTRY_BYTES;
        let mut n = entry(ChatRole::Agent, ChatKind::Notice, text, now_ms);
        n.code = code.into();
        n.params = HashMap::from([
            ("count".to_string(), "1".to_string()),
            ("entries".to_string(), id.to_string()),
        ]);
        if at_cap {
            n.params.insert("cut".to_string(), "true".to_string());
        }
        if images > 0 {
            n.params.insert("images".to_string(), images.to_string());
        }
        self.add(n, now_ms);
    }

    /// ADR-0104 C1: fills an empty transcript (one that never gave an id) from what its file gave back, and numbers on from the
    /// highest id the file shows. Rebuilds the calls and the plan that change in place; a permission entry still pending is shown
    /// cancelled (this node holds no approval of the node before it: a request still open is asked again under a new id), and a
    /// prompt still queued is dropped as the queue that held it ended with that node. Followers (a window that already follows a
    /// resumed agent) get the entries. False when the transcript already gave ids.
    pub(super) fn seed(&mut self, seed: Seed, now_ms: u64) -> bool {
        let filled = self.fill(seed, now_ms);
        if filled {
            self.drop_waiting(&BTreeSet::new(), now_ms);
        }
        filled
    }

    /// [`Self::seed`] with the queued prompts as they are, for a take-up: [`Self::restore`] settles them.
    pub(super) fn fill(&mut self, seed: Seed, now_ms: u64) -> bool {
        if self.next_id > 0 || !self.entries.is_empty() {
            return false;
        }
        self.conversation = seed.conversation.or(self.conversation);
        // Review of #1103 (N4): what the file says is held to the live path's shapes and bounds before it is kept.
        let entries: Vec<(ChatEntry, Side)> = seed
            .entries
            .into_iter()
            .filter_map(|(e, side)| seeded_entry(e, side))
            .collect();
        let high = seed
            .high
            .max(entries.last().map_or(0, |(e, _)| e.entry_id))
            .min(MAX_SEEDED_ID);
        for (e, side) in entries {
            if let (Some((tool, args)), false) = (side.tool, e.call_id.is_empty()) {
                self.calls.insert(
                    e.call_id.clone(),
                    Call {
                        entry: e.entry_id,
                        tool,
                        args,
                    },
                );
            }
            if side.plan {
                self.plan = Some(e.entry_id);
            }
            self.bytes += Self::size(&e);
            self.entries.push_back(e);
        }
        self.next_id = high;
        // The earlier node's words are all written; whether its last ones ended inside a value is not known here. Its last words
        // as written (redacted, with up to 3 bytes of a value beside a mark or an edge) become the carry, and their end an edge:
        // what this node writes next is looked at together with them (review of #1103, round 3).
        self.closed_upto = high;
        let mut written = String::new();
        let mut bounds = vec![0];
        for e in self.entries.iter().filter(|e| in_run(e)) {
            written.push_str(&e.text);
            bounds.push(written.len());
        }
        self.carry = tail_of(&written, agora_adapters::text::MAX_SECRET_SPAN);
        // Every boundary between the earlier words counts as an edge: the file does not say which of them were a stop's flush or
        // an earlier take-up, beside which pieces of under 4 bytes of a value may have been written (review of #1103, round 4).
        // Their end is where this node takes over.
        let from = written.len() - self.carry.len();
        self.carry_edges = bounds
            .into_iter()
            .filter_map(|b| b.checked_sub(from))
            .collect();
        self.carry_open = false;
        // #1147: what followers were sent before is the file too, so the live stream goes on from the same words and edges.
        self.live.carry = self.carry.clone();
        self.live.carry_edges = self.carry_edges.clone();
        self.live.open = false;
        self.live.at_end = AtEnd::default();
        self.evict();
        // Every seeded entry goes to followers (a window that already follows a resumed agent) as written, redacted again.
        let ids: Vec<u64> = self.entries.iter().map(|e| e.entry_id).collect();
        for id in ids {
            self.out(id, Out::Seeded);
        }
        let pending: Vec<u64> = self
            .entries
            .iter()
            .filter(|e| {
                e.kind == ChatKind::Permission as i32
                    && e.permission_outcome == PermissionOutcome::Pending as i32
            })
            .map(|e| e.entry_id)
            .collect();
        for id in pending {
            self.modify(id, now_ms, false, |e| {
                e.permission_outcome = PermissionOutcome::Cancelled as i32;
            });
        }
        true
    }

    /// The prompts of a seeded transcript that wait and are not `kept` go, each named by a notice, which takes a new id.
    fn drop_waiting(&mut self, kept: &BTreeSet<u64>, now_ms: u64) {
        // The queue that held them ended with the earlier node: the person did not drop them, so their words stay (F519067). A task's
        // prompt, known by its first line (the earlier node's dispatches died with it), keeps none: nobody is offered to send it again.
        let queued: Vec<(u64, bool)> = self
            .entries
            .iter()
            .filter(|e| e.queued && !kept.contains(&e.entry_id))
            .map(|e| (e.entry_id, is_task_prompt(&e.text)))
            .collect();
        let tasks: Vec<u64> = queued
            .iter()
            .filter(|(_, t)| *t)
            .map(|(id, _)| *id)
            .collect();
        let typed: Vec<u64> = queued
            .iter()
            .filter(|(_, t)| !*t)
            .map(|(id, _)| *id)
            .collect();
        if !tasks.is_empty() {
            self.drop_queued(&tasks, now_ms, false);
        }
        if !typed.is_empty() {
            self.drop_queued(&typed, now_ms, true);
        }
    }

    /// t-17901: the waiting prompts of a transcript seeded just now for an agent the start did not take up, settled by what the earlier
    /// node's prompts' file says (`found`): one it sent is not dropped, one whose send had begun may have reached the agent and is said to
    /// be unsure, and only what still waited is dropped (as [`Self::seed`] drops it).
    pub(super) fn close_left(&mut self, found: &Found, now_ms: u64) {
        let mut kept: BTreeSet<u64> = found.ended.iter().copied().collect();
        for id in &found.ended {
            self.modify(*id, now_ms, false, |e| e.queued = false);
        }
        for p in found.prompts.iter().filter(|p| p.going) {
            let there = self.index(p.tag).and_then(|i| self.entries.get(i));
            if there.is_some_and(|e| e.queued) {
                self.modify(p.tag, now_ms, false, |e| e.queued = false);
                let words = cut(p.text.clone());
                self.say_words(PROMPT_UNSURE, p.tag, words, p.images.len(), now_ms);
            }
            kept.insert(p.tag);
        }
        self.drop_waiting(&kept, now_ms);
    }

    /// t-18269: [`Self::close_left`] when the kept prompts are those of the agent's last run: settled as a take-up settles them (one the
    /// conversation's file never had is shown again under its id), but none waits on: nothing sends it, so it is said dropped with its
    /// words.
    pub(super) fn close_last(&mut self, found: Found, settled: &Settled, high: u64, now_ms: u64) {
        let (waiting, _) = self.restore(found, settled, high, true, now_ms);
        for p in waiting {
            if let Some(i) = self.index(p.tag) {
                self.take_out(i);
            }
            self.say_words(QUEUE_DROPPED, p.tag, cut(p.text), p.images.len(), now_ms);
        }
    }

    /// t-17018: settles the prompts an earlier node kept for this very run, once the transcript was seeded from a file whose highest id is
    /// `high`; `filled`: it was, just now, so what else waits in it is dropped. Returns those that wait still, in order, and the ids of the
    /// others.
    pub(super) fn restore(
        &mut self,
        found: Found,
        settled: &Settled,
        high: u64,
        filled: bool,
        now_ms: u64,
    ) -> (Vec<Prompt>, Vec<u64>) {
        let (mut waiting, mut done) = (Vec::new(), Vec::new());
        for id in &found.ended {
            // Sent in the last second, which the conversation's file does not say.
            self.modify(*id, now_ms, false, |e| e.queued = false);
        }
        // Entries whose last second was not written are made again under their ids, all of them before anything else takes an id.
        // A sent record never joins the waiting list, even if its image is gone. Assign ids in the original order.
        let mut missing: Vec<_> = found
            .prompts
            .iter()
            .chain(&found.sent)
            .filter(|p| p.tag > high)
            .collect();
        missing.sort_by_key(|p| p.tag);
        for p in missing {
            let (text, end) = cut_at(p.text.clone());
            let mut e = entry(ChatRole::User, ChatKind::Text, text, p.at_ms);
            e.queued = !found.ended.contains(&p.tag);
            e.attachments = p
                .images
                .iter()
                .map(|i| ChatAttachment {
                    attachment_id: i.id.to_vec(),
                    mime: i.image.mime.clone(),
                    size: i.image.size,
                })
                .collect();
            self.pin = Some(p.tag);
            let id = self.add(e, now_ms);
            if let Some(end) = end {
                self.note_cuts(id, |c| c.text = vec![end]);
            }
        }
        let known = found.ended.iter().copied().max().unwrap_or(0);
        self.next_id = self.next_id.max(known.min(MAX_SEEDED_ID));
        if found.gap > high {
            self.next_id = self.next_id.max(found.gap);
            let mut n = entry(ChatRole::Agent, ChatKind::Notice, String::new(), now_ms);
            n.code = crate::transcript::NOT_SAVED.into();
            self.add(n, now_ms);
        }
        if filled {
            // After the ids of all that was kept: a notice under one of them would read as that prompt's entry, and it would never go.
            let kept = found.prompts.iter().map(|p| p.tag);
            let kept = kept.chain(found.ended.iter().copied()).collect();
            self.drop_waiting(&kept, now_ms);
        }
        for p in found.prompts {
            let there = self.index(p.tag).and_then(|i| self.entries.get(i));
            // Not in the ring and not settled: a long turn's entries pushed it out while it waited. It waits on, as it would have.
            let queued = there.map_or(!settled.went.contains(&p.tag), |e| e.queued);
            match (!settled.back.contains(&p.tag)).then_some(queued) {
                // Its send had begun: the agent may have it.
                Some(true) if p.going => {
                    self.modify(p.tag, now_ms, false, |e| e.queued = false);
                    if !settled.unsure.contains(&p.tag) {
                        self.say_words(PROMPT_UNSURE, p.tag, cut(p.text), p.images.len(), now_ms);
                    }
                }
                Some(true) if p.image_gone => {
                    if let Some(i) = self.index(p.tag) {
                        self.take_out(i);
                    }
                    self.say_words(QUEUE_DROPPED, p.tag, cut(p.text), p.images.len(), now_ms);
                }
                Some(true) => {
                    waiting.push(p);
                    continue;
                }
                // It went, by the conversation.
                Some(false) => {}
                // It was taken back, by a node that keeps no prompts. That node said so; if the file does not, its words are given back.
                None => {
                    if !settled.said.contains(&p.tag) {
                        self.say_words(QUEUE_DROPPED, p.tag, cut(p.text), p.images.len(), now_ms);
                    }
                }
            }
            done.push(p.tag);
        }
        (waiting, done)
    }

    pub(super) fn forget(&mut self, e: &ChatEntry) {
        if !e.call_id.is_empty()
            && self
                .calls
                .get(&e.call_id)
                .is_some_and(|c| c.entry == e.entry_id)
        {
            self.calls.remove(&e.call_id);
        }
        if self.plan == Some(e.entry_id) {
            self.plan = None;
        }
        // t-12009: a file plan that left the ring by any path leaves the list of them too.
        self.file_plans.retain(|p| *p != e.entry_id);
        self.sent_ms.remove(&e.entry_id);
        self.dirty.remove(&e.entry_id);
        self.cuts.remove(&e.entry_id);
        self.live.shown.remove(&e.entry_id);
        self.live.unsent.remove(&e.entry_id);
    }

    pub(super) fn send(&mut self, entry: &ChatEntry) {
        // A follower that fell `FOLLOWER_QUEUE` entries behind is dropped here.
        self.followers
            .retain(|(_, sender)| sender.try_send(entry.clone()).is_ok());
    }

    /// Numbers an entry, keeps it, and hands it to every follower when the operation ends (#1147: `deliver`). Returns its id.
    pub(super) fn add(&mut self, mut entry: ChatEntry, now_ms: u64) -> u64 {
        // Seeding keeps the id far below the end of the range (`MAX_SEEDED_ID`), so this never saturates in practice; if it did, ids
        // would repeat rather than the node panic or wrap under the board's lock.
        if let Some(at) = self.pin.take().filter(|&at| at > self.next_id) {
            self.next_id = at - 1;
        }
        self.next_id = self.next_id.saturating_add(1);
        entry.entry_id = self.next_id;
        let (id, size) = (entry.entry_id, Self::size(&entry));
        self.bytes += size;
        self.entries.push_back(entry);
        self.sent_ms.insert(id, now_ms);
        self.changed(id, size);
        self.evict();
        self.out(id, Out::New);
        id
    }

    /// #1147: an entry to send to followers when the operation ends (once, at the place it was first marked, as it is then).
    pub(super) fn out(&mut self, id: u64, how: Out) {
        if !self.live.outbox.iter().any(|(i, _)| *i == id) {
            self.live.outbox.push((id, how));
        }
    }

    /// #1147: sends what the operation changed, in order. With no secret value held, every entry goes as it is, as before. With one:
    /// an entry that is not the agent's words goes as the writer redacts its line (each version on its own); the agent's words wait
    /// in `unsent` and go when [`Self::release`] lets them, every word held going first when any other new entry comes (so ids still
    /// increase on the stream, which a client may rely on).
    pub(super) fn deliver(&mut self, sec: Option<&Secrets>) {
        let outbox = std::mem::take(&mut self.live.outbox);
        let force = std::mem::take(&mut self.live.force);
        let Some(sec) = sec.filter(|s| !s.is_empty()) else {
            // Whatever went now went with no value held: a later snapshot with one redacts the words again.
            self.live.words_gen = Some(0);
            // No value held (or none any more): words held while one was go first, as they are.
            let held: Vec<u64> = std::mem::take(&mut self.live.unsent).into_keys().collect();
            for id in held.into_iter().chain(outbox.into_iter().map(|(id, _)| id)) {
                if self.followers.is_empty() {
                    break;
                }
                if let Some(i) = self.index(id) {
                    let e = self.entries[i].clone();
                    self.send(&e);
                }
            }
            self.evict();
            return;
        };
        if !self.live.at_end.of(sec) {
            let mut text = self.live.carry.clone();
            for id in self.live.unsent.keys() {
                if let Some(i) = self.index(*id) {
                    text.push_str(&self.entries[i].text);
                }
            }
            self.live.at_end = sec.at_end(&text);
        }
        for (id, how) in outbox {
            let Some(i) = self.index(id) else {
                continue;
            };
            let words = in_run(&self.entries[i]);
            match how {
                Out::New if words => {
                    self.live.unsent.insert(id, self.entries[i].at_ms);
                    sec.feed(&mut self.live.at_end, &self.entries[i].text);
                }
                Out::Seeded if words => {
                    self.live.words_gen = Some(0);
                    let e = &self.entries[i];
                    let view = redact_entry(e, self.side(e), sec);
                    self.show(view);
                }
                _ => {
                    if how == Out::New && !self.live.unsent.is_empty() {
                        self.release(sec, true);
                    }
                    if !self.followers.is_empty() {
                        if let Some(i) = self.index(id) {
                            let e = &self.entries[i];
                            let view = redact_entry(e, self.side(e), sec);
                            self.send(&view);
                        }
                    }
                }
            }
        }
        self.release(sec, force);
        if self.over() {
            // Words held at the ring's front kept it over its bounds: they go now, and it is bounded again.
            self.release(sec, true);
            self.evict();
        }
    }

    /// #1147: how many of the words not sent (`ids`, in order) may go now: those with at least as many bytes after them as the part
    /// of a value the stream ends in, when that part is 4 bytes or more (what mechanism (b) would replace were the end an edge), and
    /// as a value with no automaton is long less one byte.
    pub(super) fn releasable(&self, sec: &Secrets, ids: &[u64]) -> usize {
        let part = self.live.at_end.part();
        let mut wait = if part >= MIN_PART { part } else { 0 };
        if sec.unpieced() > 0 {
            wait = wait.max(sec.unpieced() - 1);
        }
        // The bytes after each piece, from the newest back: the pieces with fewer than `wait` after them stay.
        let mut after = 0usize;
        let mut stay = 0usize;
        for id in ids.iter().rev() {
            if after >= wait {
                break;
            }
            stay += 1;
            after += self.index(*id).map_or(0, |i| self.entries[i].text.len());
        }
        ids.len() - stay
    }

    /// #1147: sends the agent's words that may go ([`Self::releasable`]; all of them when `force`, their end then an edge, as the
    /// writer's end of words written without what may follow). They are redacted as the writer redacts a batch: one run of the
    /// stream sent so far (the carry), the words sent now, and the words still held after them, with every edge the writer would use.
    pub(super) fn release(&mut self, sec: &Secrets, force: bool) {
        if self.live.unsent.is_empty() {
            return;
        }
        let ids: Vec<u64> = self.live.unsent.keys().copied().collect();
        let n = if force {
            ids.len()
        } else {
            self.releasable(sec, &ids)
        };
        if n == 0 {
            return;
        }
        let reach = sec.span().saturating_sub(1);
        let mut run = Run::default();
        run.text.push_str(&self.live.carry);
        if !run.text.is_empty() {
            run.parts.push(RunPart {
                line: None,
                start: 0,
                end: run.text.len(),
            });
        } else if self.live.open {
            self.live.carry_edges = vec![0];
        }
        run.edges.extend(self.live.carry_edges.iter().copied());
        let mut lines = Vec::new();
        let mut cut_edges = Vec::new();
        for id in ids.iter().take(n) {
            let Some(i) = self.index(*id) else {
                continue;
            };
            let e = &self.entries[i];
            let side = self.side(e);
            let at = run.text.len();
            run.text.push_str(&e.text);
            cut_edges.extend(side.cuts.text.iter().map(|c| at + c));
            run.parts.push(RunPart {
                line: Some(lines.len()),
                start: at,
                end: run.text.len(),
            });
            lines.push(Line::Entry(Box::new(e.clone()), side));
        }
        let written = run.text.len();
        let mut ahead = 0usize;
        for id in ids.iter().skip(n) {
            if ahead >= reach {
                break;
            }
            let Some(i) = self.index(*id) else {
                continue;
            };
            let e = &self.entries[i];
            let at = run.text.len();
            run.text.push_str(&e.text);
            ahead += e.text.len();
            if let Some(c) = self.cuts.get(id) {
                run.edges.extend(c.text.iter().map(|c| at + c));
            }
            run.parts.push(RunPart {
                line: None,
                start: at,
                end: run.text.len(),
            });
        }
        if force {
            run.edges.push(written);
        }
        run.edges.extend(cut_edges.iter().copied());
        let views = redact_lines(&lines, std::slice::from_ref(&run), sec);
        self.live.carry = tail_of(&run.text[..written], reach);
        let from = written - self.live.carry.len();
        self.live.carry_edges = self
            .live
            .carry_edges
            .iter()
            .chain(&cut_edges)
            .filter_map(|e| e.checked_sub(from))
            .collect();
        self.live.open = false;
        for id in ids.iter().take(n) {
            self.live.unsent.remove(id);
        }
        self.live.words_gen = match self.live.words_gen {
            None => Some(sec.generation()),
            Some(g) if g == sec.generation() => Some(g),
            _ => Some(0),
        };
        for view in views {
            if let Line::Entry(v, _) = view {
                self.show(*v);
            }
        }
    }

    /// #1147: the agent's words as followers are sent them: kept beside the ring where they differ from it (a snapshot shows them so,
    /// never redacted again with another stream), then sent.
    pub(super) fn show(&mut self, view: ChatEntry) {
        let id = view.entry_id;
        if self.index(id).is_some_and(|i| self.entries[i] == view) {
            self.live.shown.remove(&id);
        } else {
            self.live.shown.insert(id, view.clone());
        }
        self.send(&view);
    }

    /// #1147: what a new follower's snapshot holds: every entry as followers were sent it, the words still held left out (they come
    /// on the stream when they go). The agent's words as they were sent; any other entry redacted as it is now (its newest version).
    pub(super) fn shown_entries(&self, sec: Option<&Secrets>) -> Vec<ChatEntry> {
        let sec = sec.filter(|s| !s.is_empty());
        let mut out: Vec<ChatEntry> = self
            .entries
            .iter()
            .filter(|e| !self.live.unsent.contains_key(&e.entry_id))
            .map(|e| match (self.live.shown.get(&e.entry_id), sec) {
                (Some(v), _) => v.clone(),
                (None, Some(sec)) if !in_run(e) => redact_entry(e, self.side(e), sec),
                (None, _) => e.clone(),
            })
            .collect();
        // Audit of #1157: words shown before a value was added to the store (or seeded from the file) are redacted again as one stream
        // with the values held now, so no later snapshot shows it; the start of the ring's first word is an edge (words before it may
        // have left the ring, a value's start among them). Masks are only added to what was sent.
        if let Some(sec) = sec {
            if self.live.words_gen.is_some_and(|g| g != sec.generation()) {
                let at: Vec<usize> = (0..out.len()).filter(|&i| in_run(&out[i])).collect();
                let mut words: Vec<ChatEntry> = at.iter().map(|&i| out[i].clone()).collect();
                redact_words_again(&mut words, sec);
                for (i, w) in at.into_iter().zip(words) {
                    out[i] = w;
                }
            }
        }
        out
    }

    /// Changes an entry in place. With `coalesce`, a version is sent only when the last one went out at least [`COALESCE_MS`] ago;
    /// otherwise the entry is marked as holding a change and [`ChatBoard::flush_due`] sends it. False when the entry is gone.
    pub(super) fn modify(
        &mut self,
        id: u64,
        now_ms: u64,
        coalesce: bool,
        f: impl FnOnce(&mut ChatEntry),
    ) -> bool {
        let Some(i) = self.index(id) else {
            return false;
        };
        let before = Self::size(&self.entries[i]);
        f(&mut self.entries[i]);
        let after = Self::size(&self.entries[i]);
        self.bytes = (self.bytes + after).saturating_sub(before);
        self.changed(id, after);
        let due = self
            .sent_ms
            .get(&id)
            .is_none_or(|last| now_ms < *last || now_ms - *last >= COALESCE_MS);
        if coalesce && !due {
            self.dirty.insert(id);
        } else {
            self.dirty.remove(&id);
            self.sent_ms.insert(id, now_ms);
            self.out(id, Out::Version);
        }
        self.evict();
        true
    }
}

/// An entry of the agent's words: its text or its thinking, which an agent sends in pieces.
pub(super) fn in_run(e: &ChatEntry) -> bool {
    e.role == ChatRole::Agent as i32
        && (e.kind == ChatKind::Text as i32 || e.kind == ChatKind::Thought as i32)
}

/// The last `keep` bytes of `s`, from a character boundary.
pub(super) fn tail_of(s: &str, keep: usize) -> String {
    let mut from = s.len().saturating_sub(keep);
    while !s.is_char_boundary(from) {
        from += 1;
    }
    s[from..].to_string()
}

/// The highest entry id seeding takes from a file (2^52): ids stay exact in the window (a JavaScript number) and can never reach the
/// end of the `u64` range however many entries come after. An entry with a higher id is not seeded.
pub const MAX_SEEDED_ID: u64 = 1 << 52;

/// Review of #1103 (N4): an entry from a transcript file, held to what the live path makes: a role and kind the protocol knows (a
/// person's entry is text), the size caps, the cleaning of what a tool printed and of labels, enum values in range, and a notice's
/// code and parameters in their shape. `None` for one that cannot be such an entry. The file is the node's own record (only the
/// node's user can write it, and no confined agent can reach it), so its person's prompts and the node's own notices are taken as
/// such, as the ledger and the policy file are.
pub(super) fn seeded_entry(mut e: ChatEntry, mut side: Side) -> Option<(ChatEntry, Side)> {
    if e.entry_id == 0 || e.entry_id > MAX_SEEDED_ID {
        return None;
    }
    let role = ChatRole::try_from(e.role).ok()?;
    let kind = ChatKind::try_from(e.kind).ok()?;
    match (role, kind) {
        (ChatRole::Unspecified, _) | (_, ChatKind::Unspecified) => return None,
        (ChatRole::User, k) if k != ChatKind::Text => return None,
        _ => {}
    }
    if e.call_id.len() > MAX_CALL_ID {
        return None;
    }
    e.text = match kind {
        ChatKind::Thought => tidy(&e.text, MAX_THOUGHT_BYTES, Style::Prose).0,
        ChatKind::Permission => tidy(&e.text, MAX_PERMISSION_BYTES, Style::Label).0,
        _ => cut(std::mem::take(&mut e.text)),
    };
    e.path = tidy(&e.path, MAX_PATH_BYTES, Style::Label).0;
    if kind == ChatKind::Notice {
        let params: Vec<(String, String)> = e.params.drain().collect();
        let (code, params) = notice(&e.code, &params)?;
        (e.code, e.params) = (code, params);
    } else {
        e.code.clear();
        e.params.clear();
    }
    let (output, cut_now) = tidy(&e.output, MAX_OUTPUT_BYTES, Style::Prose);
    e.output = output;
    e.output_truncated |= cut_now;
    e.paths.truncate(MAX_PATHS);
    for p in &mut e.paths {
        p.path = tidy(&p.path, MAX_PATH_BYTES, Style::Label).0;
    }
    // ADR-0199 Amendments A and C: at most 6 images, each a 16-byte id and one of the four types, on words or an agent's tool call.
    if kind == ChatKind::Text || (role == ChatRole::Agent && kind == ChatKind::ToolCall) {
        e.attachments.retain(|a| {
            a.attachment_id.len() == 16 && crate::attachments::TYPES.contains(&a.mime.as_str())
        });
        e.attachments.truncate(crate::attachments::PER_MESSAGE);
    } else {
        e.attachments.clear();
    }
    e.plan_steps.truncate(MAX_PLAN_STEPS);
    for st in &mut e.plan_steps {
        st.text = tidy(&st.text, MAX_PLAN_STEP_BYTES, Style::Step).0;
        st.status = plan_status_valid(st.status);
        st.priority = PlanPriority::try_from(st.priority).map_or(0, |p| p as i32);
    }
    e.tool_kind = ToolKind::try_from(e.tool_kind).map_or(0, |k| k as i32);
    e.status = ToolStatus::try_from(e.status).map_or(0, |k| k as i32);
    e.permission_outcome =
        PermissionOutcome::try_from(e.permission_outcome).map_or(0, |k| k as i32);
    e.approval_id = cap_end(std::mem::take(&mut e.approval_id), MAX_CALL_ID).0;
    side.tool = side
        .tool
        .filter(|_| kind == ChatKind::ToolCall)
        .map(|(tool, args)| {
            (
                tidy(&tool, MAX_PATH_BYTES, Style::Label).0,
                tidy(&args, MAX_ENTRY_BYTES, Style::Code).0,
            )
        });
    side.plan &= kind == ChatKind::Plan;
    Some((e, side))
}

pub(super) fn plan_status_valid(status: i32) -> i32 {
    match ToolStatus::try_from(status) {
        Ok(ToolStatus::Failed) | Err(_) => 0,
        Ok(s) => s as i32,
    }
}

/// F519067: whether a queued entry's words are a task's prompt the node built: its whole first line is the task prompt's own.
pub(super) fn is_task_prompt(text: &str) -> bool {
    text.split('\n').next() == Some(agora_mesh::dispatch::PROMPT_FIRST_LINE)
}

pub(super) fn entry(role: ChatRole, kind: ChatKind, text: String, at_ms: u64) -> ChatEntry {
    ChatEntry {
        entry_id: 0,
        at_ms,
        role: role as i32,
        kind: kind as i32,
        text,
        ..Default::default()
    }
}

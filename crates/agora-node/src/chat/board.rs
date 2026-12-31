//! The chat board: every agent's conversation, subscriptions, and what clients read.

use super::*;

/// The ids of the images an entry names.
fn picture_ids(attachments: &[ChatAttachment]) -> Vec<[u8; 16]> {
    let ids = attachments.iter().map(|a| a.attachment_id.as_slice());
    ids.filter_map(|id| id.try_into().ok()).collect()
}

impl ChatBoard {
    pub fn new() -> Self {
        Self::default()
    }

    /// ADR-0089, ADR-0104 C1: a board whose transcripts are saved to `store` by its writer ([`crate::transcript::spawn_writer`]).
    pub fn saving(store: Arc<Store>) -> Self {
        // #1147: the values the live path replaces, read once now so no operation on the chat path reads the folder.
        store.current();
        Self {
            kept: Some(Arc::new(KeptPrompts::new(store.dir().to_path_buf()))),
            store: Some(store),
            wake: Some(Arc::new(Wake::default())),
            ..Self::default()
        }
    }

    pub fn store(&self) -> Option<Arc<Store>> {
        self.store.clone()
    }

    pub fn wake(&self) -> Option<Arc<Wake>> {
        self.wake.clone()
    }

    /// #1147: the secret values the live path replaces, as the writer last read them (`None` on a board that keeps memory only).
    pub(super) fn secrets(&self) -> Option<Arc<Secrets>> {
        self.store.as_deref().map(Store::current)
    }

    /// #1147 (audit of #1157): `text` the agent chose, with the node's secret values replaced as in a chat entry, for what the node
    /// records as a hub event (an approval's action and detail, a mesh message, a task's title, an option's words).
    pub fn redact_text(&self, text: &str) -> String {
        match self.secrets() {
            Some(sec) => redact_text(text, &sec),
            None => text.to_string(),
        }
    }

    /// ADR-0108: whether the transcript writer runs; set by the writer as it starts and ends.
    pub fn set_writer_running(&self, running: bool) {
        self.writer.store(running, Ordering::Release);
    }

    /// ADR-0108: the person forgot the agent: its ring and what of it was not written yet go now (so a take-up or a resume seeds
    /// nothing from it, and no later batch carries it), and its files are removed by the writer after the batches it already took.
    /// The answer comes on the returned channel: `true` once the files are gone (also when there were none), `false` when they could
    /// not be removed. A board that saves nothing answers at once.
    pub fn forget(&self, agent: &AgentId) -> Receiver<bool> {
        let (done, answer) = sync_channel(1);
        {
            if let Some(kept) = &self.kept {
                kept.forget(agent);
            }
            self.pictures().waiting.retain(|(a, _), _| a != agent);
            let mut g = self.lock();
            g.remove(agent);
            if self.store.is_none() {
                let _ = done.send(true);
                return answer;
            }
            self.forgets
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((agent.clone(), done));
        }
        match (&self.wake, self.writer.load(Ordering::Acquire)) {
            (Some(wake), true) => wake.notify(),
            // No writer: nothing else touches the files, and the ring is already gone, so no batch can carry the agent.
            _ => self.run_forgets(),
        }
        answer
    }

    /// ADR-0108: removes the files of every agent forgotten so far, oldest first. Run by the writer after the batches it took, by
    /// [`crate::transcript::flush`], and by [`Self::forget`] when no writer runs.
    pub fn run_forgets(&self) {
        let jobs = std::mem::take(&mut *self.forgets.lock().unwrap_or_else(|e| e.into_inner()));
        for (agent, done) in jobs {
            let removed = self
                .store
                .as_ref()
                .is_none_or(|s| match s.delete(agent.as_str()) {
                    Ok(()) => true,
                    Err(e) => {
                        // Operational log, not UI text: the node answers the forget with a code.
                        crate::log_line!("transcripts: {}: not removed: {e}", agent.as_str());
                        false
                    }
                });
            let _ = done.send(removed);
        }
    }

    fn pictures(&self) -> std::sync::MutexGuard<'_, Pictures> {
        self.pictures.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// ADR-0199 Amendment C: the pictures `ids` were given with their prompt (`given`), or will not be.
    fn settle_pictures(&self, agent: &AgentId, ids: Vec<[u8; 16]>, given: bool) {
        if ids.is_empty() || self.store.is_none() {
            return;
        }
        let all = ids.into_iter().map(|id| (agent.clone(), id, given));
        self.pictures().settled.extend(all);
        if let Some(wake) = &self.wake {
            wake.notify();
        }
    }

    /// [`Self::settle_pictures`] for the prompt of entry `entry_id`, which waits no more.
    fn settle_waiting(&self, agent: &AgentId, entry_id: u64, given: bool) {
        let ids = self.pictures().waiting.remove(&(agent.clone(), entry_id));
        self.settle_pictures(agent, ids.unwrap_or_default(), given);
    }

    /// ADR-0199 Amendment C: keeps the pictures of the prompts given so far, and removes those of the others. Run by the writer, before the
    /// forgets, and by [`crate::transcript::flush`].
    pub fn run_pictures(&self) {
        let settled = std::mem::take(&mut self.pictures().settled);
        let Some(images) = self.store.as_ref().and_then(|s| s.images()) else {
            return;
        };
        for (agent, id, given) in settled {
            let done = if given {
                images.settle(agent.as_str(), &id)
            } else {
                images.unstage(agent.as_str(), &id).map_err(Into::into)
            };
            if let Err(e) = done {
                crate::log_line!("chat images: {}: {e:?}", agent.as_str());
            }
        }
    }

    /// ADR-0104 C1: fills the agent's transcript from `seed` when it has given no id yet (see `Transcript::seed`).
    pub fn seed(&self, agent: &AgentId, seed: Seed, now_ms: u64) -> bool {
        let mut g = self.lock();
        slot(&mut g, agent, self.wake.as_ref()).seed(seed, now_ms)
    }

    /// ADR-0104 C1: [`Self::seed`] from the agent's file (read before the board's lock is taken), when the node takes the agent up
    /// from the holder or resumes it. A missing or unreadable file seeds nothing.
    pub fn seed_from_disk(&self, agent: &AgentId, now_ms: u64) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        let seed = store.read(agent.as_str());
        if seed.high == 0 && seed.conversation.is_none() {
            // No file (never written, purged, or the earlier node was killed before its first batch): the words that come next may
            // still continue a value the earlier node held (review of #1103, round 4).
            self.mark_taken_up(agent);
            return false;
        }
        self.seed(agent, seed, now_ms)
    }

    /// A take-up or a resume found nothing to seed: the start of the next words is an edge.
    pub(super) fn mark_taken_up(&self, agent: &AgentId) {
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        if t.next_id == 0 {
            t.carry_open = true;
            t.live.open = true;
        }
    }

    /// F519170 (t-13857): an agent a node's start found interrupted is not taken up, so its file is not read, and what in it waits for
    /// the person or for a turn (a pending permission, a queued prompt) waits for nothing now. Seeds the agent's ring from its file only
    /// when the file holds such an entry, or when a prompt of its last run (`run`) was kept that the file says nothing of (t-18269): the
    /// seed ends them (cancelled, dropped, or said to be unsure) and the writer keeps that, so a later start finds nothing waiting and
    /// holds no ring for it. An agent with nothing waiting gets no slot (and is not marked taken up). Returns whether it seeded.
    pub fn close_waiting(&self, agent: &AgentId, run: Option<[u8; 16]>, now_ms: u64) -> bool {
        let Some(store) = &self.store else {
            return false;
        };
        let seed = store.read(agent.as_str());
        let waits = seed.entries.iter().any(|(e, _)| {
            e.queued
                || (e.kind == ChatKind::Permission as i32
                    && e.permission_outcome == PermissionOutcome::Pending as i32)
        });
        // t-17901: what its prompts' file says went is not called dropped (read before the board's lock is taken).
        let (found, last_run) = self
            .kept
            .as_ref()
            .map(|k| k.left_behind(agent, run))
            .unwrap_or_default();
        let settled = Settled::of(&seed);
        // A file of an earlier run was told of when that run was closed, and its ids say nothing about a conversation started anew.
        let unsaid = last_run && settled.leaves_unsaid(&found, seed.high);
        if !waits && !unsaid {
            return false;
        }
        if last_run {
            // ADR-0199 Amendment C, as for a take-up: what may have gone keeps its pictures.
            for p in found.prompts.iter().filter(|p| p.going).chain(&found.sent) {
                self.settle_pictures(agent, p.images.iter().map(|i| i.id).collect(), true);
            }
        }
        let high = seed.high;
        let nothing = high == 0 && seed.conversation.is_none();
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        let filled = t.fill(seed, now_ms);
        if filled {
            if nothing {
                // As in [`Self::mark_taken_up`]: the words of a later resume may still continue what the earlier node held.
                t.carry_open = true;
                t.live.open = true;
            }
            if last_run {
                t.close_last(found, &settled, high, now_ms);
            } else {
                t.close_left(&found, now_ms);
            }
        }
        filled
    }

    /// ADR-0060, ADR-0089 decision 5: what a resume will seed the agent's transcript with, read from its file before the resume (so
    /// no file is read under the supervisor's lock): the newest entries, or for a fresh start ("Start again") only the highest id, so
    /// the new session numbers on after the earlier one. `None` when there is nothing.
    pub fn read_seed(&self, agent: &AgentId, fresh: bool) -> Option<Seed> {
        let mut seed = self.store.as_ref()?.read(agent.as_str());
        if fresh {
            seed.entries.clear();
        }
        (seed.high > 0 || seed.conversation.is_some()).then_some(seed)
    }

    /// ADR-0060, ADR-0089 decision 5: a resume went through (called before its adapter's first words are read): the transcript is
    /// seeded with what [`Self::read_seed`] gave. For a fresh start the earlier session's file is to be moved aside: only marked here
    /// (no file is touched under the supervisor's lock), and moved by the writer before it writes anything of the new session, so a
    /// batch never lands in the file being moved (review of #1103, N5 and N8). A resume that is refused calls nothing.
    pub fn resumed(&self, agent: &AgentId, seed: Option<Seed>, fresh: bool, now_ms: u64) {
        let sec = self.secrets();
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        let high = seed.as_ref().map_or(0, |s| s.high);
        match seed {
            Some(seed) => {
                t.seed(seed, now_ms);
            }
            // Nothing to seed: the next words may still continue the earlier process's (review of #1103, round 4).
            None if t.next_id == 0 => {
                t.carry_open = true;
                t.live.open = true;
            }
            None => {}
        }
        if fresh {
            // #1147: the earlier session's words go to followers now, their end an edge. A follower sees both sessions in one
            // conversation, so the live stream goes on across them (the writer's starts again: its sessions are separate files).
            t.live.force = true;
            t.deliver(sec.as_deref());
        }
        // Marked whether or not a file exists yet: what the earlier session said and was not written yet goes to its own file
        // (review of #1103, probe 5).
        let high = high.max(t.next_id);
        if fresh {
            if let Some(s) = &mut t.save {
                s.fresh.push((high, t.conversation));
                t.conversation = new_conversation();
                s.wake.notify();
            }
        }
    }

    /// Review of #1103 (B1): the chat a resumed session replayed before it answered its start (ACP `session/load`). An agent whose
    /// transcript already gave ids (seeded from its file, or kept in this node's memory across a restart after a crash) holds that
    /// conversation, so the replay is dropped: shown again it would be every turn twice, and written again a copy on every resume.
    /// An agent with an empty transcript (no file: purged, `chat.history_max_bytes = 0`, or a first resume after an upgrade) shows
    /// the replay as before. Returns whether it was kept.
    pub fn replayed(
        &self,
        agent: &AgentId,
        items: &[(ChatItem, Vec<ReportedCut>)],
        now_ms: u64,
    ) -> bool {
        let holds = self.lock().get(agent).is_some_and(|t| t.next_id > 0);
        if holds {
            return false;
        }
        for (item, cuts) in items {
            self.push_item_cut(agent, item, cuts, now_ms);
        }
        // ADR-0161: the replay is history, never the turn's activity.
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        t.replayed_upto = t.next_id;
        t.turns += 1;
        true
    }

    /// ADR-0089 decision 1: everything that changed since the last batch, per agent: the entries as they are now (each once), the
    /// changed ones that left the ring meanwhile, and the ids taken out. Nothing is held back: what a node stopping writes, and what
    /// tests write. Only marks are kept on the chat path: the clones are made here.
    pub fn take_unsaved(&self) -> Vec<Batch> {
        self.take(true)
    }

    /// [`Self::take_unsaved`] as the writer takes it: while an agent is in a turn and the node holds a secret value, its newest
    /// words are held back until a value starting in them is whole (review of #1103; see `Transcript::held`).
    pub fn take_due(&self, _now_ms: u64) -> Vec<Batch> {
        self.take(false)
    }

    /// Review of #1103, round 3: the agent's state, from what it reports. Leaving a turn closes the words said in it: what is held is
    /// written at the next batch, and their end is not a place cut. Words said outside a turn are written at the next batch with their
    /// end counted as a place cut (the agent may go on with them).
    pub fn set_working(&self, agent: &AgentId, working: bool) {
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        if t.working && !working {
            t.closed_upto = t.next_id;
            t.turns += 1;
            if let Some(s) = &t.save {
                s.wake.notify();
            }
            // #1147: the turn's last words go to followers now (their end an edge).
            t.live.force = !t.live.unsent.is_empty();
        }
        t.working = working;
    }

    /// [`Self::set_working`] for agents that have a transcript only (the supervision tick says every agent's state each round, as a
    /// backstop for a change no event carried).
    pub fn set_working_if_known(&self, agent: &AgentId, working: bool) {
        if self.lock().contains_key(agent) {
            self.set_working(agent, working);
        }
    }

    pub(super) fn take(&self, force: bool) -> Vec<Batch> {
        // The longest value looked for, read before the lock (the store caches it): 0 when the node holds none, and then nothing is
        // held back and no context gathered.
        let span = self.store.as_ref().map_or(0, |s| s.longest_secret());
        let reach = span.saturating_sub(1);
        let mut g = self.lock();
        let mut out = Vec::new();
        for (agent, t) in g.iter_mut() {
            let Some(s) = &t.save else {
                continue;
            };
            if s.dirty.is_empty()
                && s.evicted.is_empty()
                && s.removed.is_empty()
                && s.fresh.is_empty()
            {
                continue;
            }
            let held = if !force && span > 0 {
                t.held(span)
            } else {
                BTreeSet::new()
            };
            let Some(s) = &mut t.save else {
                continue;
            };
            let fresh = std::mem::take(&mut s.fresh);
            let dirty = std::mem::take(&mut s.dirty);
            let evicted = std::mem::take(&mut s.evicted);
            let removed = std::mem::take(&mut s.removed);
            (s.bytes, s.evicted_bytes, s.woken) = (0, 0, false);
            // An entry of the session before a fresh start is never held: it goes to that session's file now.
            let (back, dirty): (BTreeSet<u64>, BTreeSet<u64>) = dirty
                .into_iter()
                .partition(|id| held.contains(id) && fresh.last().is_none_or(|(h, _)| id > h));
            s.dirty.extend(back);
            // A fresh start splits what is taken by id: up to the earlier session's highest id goes to its file before it is moved
            // aside, the rest to the new one (review of #1103, probe 5). Each part: which ids it takes, the fresh start's mark it
            // carries, and its highest id.
            let mut start = 0;
            let mut mark = None;
            let mut parts = Vec::new();
            for (high, conversation) in fresh {
                parts.push((start..=high, mark, high, conversation));
                start = high.saturating_add(1);
                mark = Some(high);
            }
            parts.push((start..=u64::MAX, mark, t.next_id, t.conversation));
            for (ids, mark, high, conversation) in parts {
                let mine = |id: u64| ids.contains(&id);
                let mut lines: Vec<Line> = Vec::new();
                // The agent's words written now, in order (the ones that left the ring first), with their line.
                let mut words: Vec<(u64, usize)> = Vec::new();
                for (e, side) in evicted.iter().filter(|(e, _)| mine(e.entry_id)) {
                    if span > 0 && in_run(e) {
                        words.push((e.entry_id, lines.len()));
                    }
                    lines.push(Line::Entry(Box::new(e.clone()), side.clone()));
                }
                for id in dirty.iter().copied().filter(|id| mine(*id)) {
                    if let Some(i) = t.index(id) {
                        let e = &t.entries[i];
                        if span > 0 && in_run(e) {
                            words.push((id, lines.len()));
                        }
                        lines.push(Line::Entry(Box::new(e.clone()), t.side(e)));
                    }
                }
                let gone: Vec<u64> = removed.iter().copied().filter(|id| mine(*id)).collect();
                if !gone.is_empty() {
                    lines.push(Line::Removed(gone));
                }
                if lines.is_empty() && mark.is_none() {
                    continue;
                }
                let mut runs = Vec::new();
                if let Some(&(last_id, _)) = words.last() {
                    if mark.is_some() {
                        // A new session's words do not continue the earlier one's; the start of the first ones still counts as a
                        // place cut, as after a take-up.
                        t.carry.clear();
                        t.carry_open = true;
                        t.carry_edges.clear();
                    }
                    // One stream: what was written of it (the carry), the words written now, then the words held after them.
                    let mut run = Run::default();
                    run.text.push_str(&t.carry);
                    if !run.text.is_empty() {
                        run.parts.push(RunPart {
                            line: None,
                            start: 0,
                            end: run.text.len(),
                        });
                    } else if t.carry_open {
                        t.carry_edges = vec![0];
                    }
                    run.edges.extend(t.carry_edges.iter().copied());
                    // Where the node cut a piece of words (a text at 16 KiB, a thought in its middle) is a place cut in the stream
                    // too: the next piece may continue the value whose end was dropped (review of #1103, round 5). Kept with the
                    // carry, so a later batch still knows it.
                    let mut cut_edges = Vec::new();
                    for &(_, line) in &words {
                        let at = run.text.len();
                        if let Some(Line::Entry(e, side)) = lines.get(line) {
                            run.text.push_str(&e.text);
                            cut_edges.extend(side.cuts.text.iter().map(|c| at + c));
                        }
                        run.parts.push(RunPart {
                            line: Some(line),
                            start: at,
                            end: run.text.len(),
                        });
                    }
                    let written = run.text.len();
                    let mut ahead = 0usize;
                    for e in t
                        .entries
                        .iter()
                        .filter(|e| in_run(e) && e.entry_id > last_id && mine(e.entry_id))
                    {
                        if ahead >= reach {
                            break;
                        }
                        let at = run.text.len();
                        run.text.push_str(&e.text);
                        ahead += e.text.len();
                        if let Some(c) = t.cuts.get(&e.entry_id) {
                            run.edges.extend(c.text.iter().map(|c| at + c));
                        }
                        run.parts.push(RunPart {
                            line: None,
                            start: at,
                            end: run.text.len(),
                        });
                    }
                    // Written without a value's length of words after it: what comes next may continue a value, so this end counts
                    // as a place cut, whatever ended the hold (a turn's end, a stop's flush, words said outside a turn, words that
                    // left the ring, the earlier session at a fresh start). Even a turn's end: an adapter may say it is idle before
                    // its last words.
                    if ahead < reach {
                        run.edges.push(written);
                    }
                    run.edges.extend(cut_edges.iter().copied());
                    t.carry = tail_of(&run.text[..written], reach);
                    // The earlier node's edge stays while the carry reaches back to it (review of #1103, round 3), and so do the
                    // places the node cut the words written now.
                    let from = written - t.carry.len();
                    t.carry_edges = t
                        .carry_edges
                        .iter()
                        .chain(&cut_edges)
                        .filter_map(|e| e.checked_sub(from))
                        .collect();
                    t.carry_open = false;
                    runs.push(run);
                }
                out.push(Batch {
                    agent: agent.clone(),
                    conversation,
                    high,
                    lines,
                    fresh: mark,
                    runs,
                });
            }
        }
        out
    }

    /// ADR-0089 decision 1: the agent's history could not be written. Said once in its conversation (`chat.history_not_saved`, a
    /// node notice); the agent is not touched and its entries stay in the ring.
    pub fn not_saved(&self, agent: &AgentId, now_ms: u64) {
        let mut g = self.lock();
        let Some(t) = g.get_mut(agent) else {
            return;
        };
        match &mut t.save {
            Some(s) if !s.said => s.said = true,
            _ => return,
        }
        let mut n = entry(ChatRole::Agent, ChatKind::Notice, String::new(), now_ms);
        n.code = crate::transcript::NOT_SAVED.into();
        t.add(n, now_ms);
    }

    pub(super) fn lock(&self) -> Locked<'_> {
        Locked {
            g: self.agents.lock().unwrap_or_else(|e| e.into_inner()),
            store: self.store.as_deref(),
        }
    }

    /// Adds one entry to an agent's transcript and hands it to everyone following it.
    pub fn push(
        &self,
        agent: &AgentId,
        role: ChatRole,
        kind: ChatKind,
        text: String,
        path: String,
        at_ms: u64,
    ) {
        let (text, end) = cut_at(text);
        let mut e = entry(role, kind, text, at_ms);
        e.path = path;
        self.insert_cut(agent, e, end.into_iter().collect());
    }

    /// The user's own prompt as an entry. Returns its id, which [`Self::retract`] names if the prompt did not go out.
    pub fn push_user(&self, agent: &AgentId, text: String, at_ms: u64) -> u64 {
        let (text, end) = cut_at(text);
        self.insert_cut(
            agent,
            entry(ChatRole::User, ChatKind::Text, text, at_ms),
            end.into_iter().collect(),
        )
    }

    /// Takes an entry back out of the transcript (a prompt that could not be sent): a new subscriber never sees it. A follower that
    /// already got it keeps it; the user is told by the error of the command.
    pub fn retract(&self, agent: &AgentId, entry_id: u64) {
        if let Some(t) = self.lock().get_mut(agent) {
            if let Some(i) = t.index(entry_id) {
                t.take_out(i);
            }
        }
    }

    /// ADR-0090: a prompt of the user's that waits behind the agent's turn (`queued`). Returns the id of its entry, which
    /// [`Self::unqueue`] or [`Self::drop_queued`] names later.
    pub fn push_queued(&self, agent: &AgentId, text: String, at_ms: u64) -> u64 {
        self.push_queued_with(agent, text, Vec::new(), at_ms)
    }

    /// [`Self::push_queued`] with the images the prompt carries (ADR-0199 Amendment A): a queued prompt was given (its images are
    /// consumed for good), so its entry names them from the start.
    pub fn push_queued_with(
        &self,
        agent: &AgentId,
        text: String,
        attachments: Vec<ChatAttachment>,
        at_ms: u64,
    ) -> u64 {
        let (text, end) = cut_at(text);
        let mut e = entry(ChatRole::User, ChatKind::Text, text, at_ms);
        e.queued = true;
        let ids = picture_ids(&attachments);
        e.attachments = attachments;
        let entry_id = self.insert_cut(agent, e, end.into_iter().collect());
        // The caller holds the supervisor's lock, so the prompt cannot leave the queue before it is known here.
        if !ids.is_empty() {
            self.pictures()
                .waiting
                .insert((agent.clone(), entry_id), ids);
        }
        entry_id
    }

    /// ADR-0199 Amendment A: the images a prompt carried, set on its entry in place (a new version of it for every follower and the
    /// file) once the prompt was given. Never called for a prompt taken back, so a conversation names an image only after its upload
    /// was consumed for good.
    pub fn attach(
        &self,
        agent: &AgentId,
        entry_id: u64,
        attachments: Vec<ChatAttachment>,
        now_ms: u64,
    ) {
        if attachments.is_empty() {
            return;
        }
        self.settle_pictures(agent, picture_ids(&attachments), true);
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        t.modify(entry_id, now_ms, false, |e| e.attachments = attachments);
    }

    /// Numbers an entry, keeps it within the ring's bounds and hands it to every follower, noting where its text was cut (`cuts`).
    /// Returns its id.
    pub(super) fn insert_cut(&self, agent: &AgentId, e: ChatEntry, cuts: Vec<usize>) -> u64 {
        self.insert_cut_at(agent, e, cuts, None)
    }

    /// [`Self::insert_cut`], numbered `pin` when that is above the last id (ADR-0168).
    fn insert_cut_at(
        &self,
        agent: &AgentId,
        e: ChatEntry,
        cuts: Vec<usize>,
        pin: Option<u64>,
    ) -> u64 {
        let at = e.at_ms;
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        t.pin = pin;
        let id = t.add(e, at);
        if !cuts.is_empty() {
            t.note_cuts(id, |c| c.text = cuts);
        }
        id
    }

    /// What an adapter said. A notice whose code has the wrong shape is dropped (ADR-0058).
    pub fn push_item(&self, agent: &AgentId, item: &ChatItem, at_ms: u64) {
        self.push_item_cut(agent, item, &[], at_ms);
    }

    /// [`Self::push_item`], with the places the adapter reported it cut the item's text (ADR-0111: from an adapter that declared
    /// `chat.cuts`, each checked by the host against the item as sent). Each one is recorded where the node records its own cuts, as
    /// a place a value may have been cut, for the live stream and the file alike.
    pub fn push_item_cut(
        &self,
        agent: &AgentId,
        item: &ChatItem,
        cuts: &[ReportedCut],
        at_ms: u64,
    ) {
        self.push_item_at(agent, item, cuts, at_ms, None);
    }

    /// ADR-0168: what a line of a terminal agent's session file says, numbered by its place in the file
    /// ([`agora_adapters::transcript::position`]): the person's message, or what the agent said, kept as an adapter's item is.
    pub fn push_piece(
        &self,
        agent: &AgentId,
        piece: &agora_adapters::transcript::Piece,
        now_ms: u64,
    ) {
        let at_ms = piece.at_ms.unwrap_or(now_ms);
        match &piece.said {
            agora_adapters::transcript::Said::Person(text) => {
                let (text, end) = cut_at(text.clone());
                self.insert_cut_at(
                    agent,
                    entry(ChatRole::User, ChatKind::Text, text, at_ms),
                    end.into_iter().collect(),
                    Some(piece.id),
                );
            }
            agora_adapters::transcript::Said::Agent(item) => {
                self.push_item_at(agent, item, &[], at_ms, Some(piece.id));
            }
            // A change to Claude Code's task list is folded by the read into a plan before it comes here (t-12009); one that was not
            // shows nothing.
            agora_adapters::transcript::Said::Tasks(_) => {}
        }
    }

    fn push_item_at(
        &self,
        agent: &AgentId,
        item: &ChatItem,
        cuts: &[ReportedCut],
        at_ms: u64,
        pin: Option<u64>,
    ) {
        match item {
            ChatItem::Notice { code, params } => {
                // The node's own notices are not the adapter's to make.
                if NODE_NOTICES.contains(&code.as_str()) {
                    return;
                }
                let Some((code, params, mut cuts_at)) = notice_cuts(code, params) else {
                    return;
                };
                // A parameter is only cut at its end by the node, so a place the adapter reported is where it was, if still kept.
                for c in cuts {
                    let CutField::Param(k) = &c.field else {
                        continue;
                    };
                    if !params.get(k).is_some_and(|v| c.at <= v.len()) {
                        continue;
                    }
                    match cuts_at.iter_mut().find(|(key, _)| key == k) {
                        Some((_, at)) => at.push(c.at),
                        None => cuts_at.push((k.clone(), vec![c.at])),
                    }
                }
                let cuts = cuts_at;
                let mut e = entry(ChatRole::Agent, ChatKind::Notice, String::new(), at_ms);
                e.code = code;
                e.params = params;
                let mut g = self.lock();
                let t = slot(&mut g, agent, self.wake.as_ref());
                t.pin = pin;
                let id = t.add(e, at_ms);
                if !cuts.is_empty() {
                    t.note_cuts(id, |c| c.params = cuts);
                }
            }
            ChatItem::Thought(text) => {
                // The agent's thinking: an entry of its own, cut at 8 KiB, and nothing else (it is never routed anywhere).
                let reported = reported(cuts, &CutField::Text);
                let (text, _, cuts) =
                    tidy_cuts_at(text, MAX_THOUGHT_BYTES, Style::Prose, &reported);
                self.insert_cut_at(
                    agent,
                    entry(ChatRole::Agent, ChatKind::Thought, text, at_ms),
                    cuts,
                    pin,
                );
            }
            ChatItem::Tool(tool) => self.upsert_tool(agent, tool, cuts, at_ms, pin),
            ChatItem::PlanSteps(steps) => self.upsert_plan(agent, steps, cuts, at_ms, pin),
            other => {
                let (kind, mut text, path) = describe(other);
                // Audit F1660: a diff's path is untrusted like a tool call's: cleaned and cut before the entry exists (each place the
                // adapter reported lands where cleaning puts it), and a secret file is known by the cleaned path (ADR-0080).
                let (path, path_at) = match other {
                    ChatItem::Diff { .. } => {
                        let (path, _, at) = tidy_cuts_at(
                            &path,
                            MAX_PATH_BYTES,
                            Style::Label,
                            &reported(cuts, &CutField::DiffPath),
                        );
                        if is_secret_file(&path) {
                            text.clear();
                        }
                        (path, at)
                    }
                    _ => (path, Vec::new()),
                };
                // The places in the entry's text (as `describe` made it) and its path; the node only cuts the text's end.
                let at: Vec<usize> = match other {
                    ChatItem::Text(_) => reported(cuts, &CutField::Text),
                    ChatItem::Diff { .. } if !text.is_empty() => reported(cuts, &CutField::Text),
                    ChatItem::ToolCall { .. } | ChatItem::Plan(_) => {
                        composed_text_cuts(other, cuts)
                    }
                    _ => Vec::new(),
                };
                let (text, end) = cut_at(text);
                let text_at: Vec<usize> = at
                    .into_iter()
                    .filter(|&a| a <= text.len())
                    .chain(end)
                    .collect();
                let mut e = entry(ChatRole::Agent, kind, text, at_ms);
                e.path = path;
                let mut g = self.lock();
                let t = slot(&mut g, agent, self.wake.as_ref());
                t.pin = pin;
                let id = t.add(e, at_ms);
                if !text_at.is_empty() || !path_at.is_empty() {
                    t.note_cuts(id, |c| {
                        c.text = text_at;
                        c.path = path_at;
                    });
                }
            }
        }
    }

    /// ADR-0090: a tool call or an update to one. The first sight of a call id makes the entry; a later one changes it in place: a
    /// field the item carries replaces the field, one it leaves out keeps it. The duration is the node's own: `started_ms` is when
    /// the call was first seen and `ended_ms` when it first reached `completed` or `failed`. Paths are cut to 64; output keeps
    /// its head and tail within 16 KiB; and what a tool printed about a secret file (ADR-0080) is not kept at all.
    pub(super) fn upsert_tool(
        &self,
        agent: &AgentId,
        item: &ToolItem,
        cuts: &[ReportedCut],
        now_ms: u64,
        pin: Option<u64>,
    ) {
        // An id that does not fit would, cut, name another call: such an item is dropped.
        if item.call_id.is_empty() || item.call_id.len() > MAX_CALL_ID {
            return;
        }
        // Everything that costs work in proportion to the text (cleaning, cutting, formatting, cloning) is done here, before the lock.
        let (tool_in, tool_cuts) = match item.tool.as_ref() {
            Some(x) => {
                let (t, _, c) = tidy_cuts_at(
                    x,
                    MAX_PATH_BYTES,
                    Style::Label,
                    &reported(cuts, &CutField::Tool),
                );
                (Some(t), Some(c))
            }
            None => (None, None),
        };
        let (args_in, args_cuts) = match item.arguments_json.as_ref() {
            Some(x) => {
                let (a, _, c) = tidy_cuts_at(
                    x,
                    MAX_ENTRY_BYTES,
                    Style::Code,
                    &reported(cuts, &CutField::Arguments),
                );
                (Some(a), Some(c))
            }
            None => (None, None),
        };
        let kind = tool_kind(&item.kind);
        let status = tool_status(&item.status);
        let mut path_cuts = Vec::new();
        let paths: Option<Vec<ToolLocation>> = item.locations.as_ref().map(|l| {
            l.iter()
                .take(MAX_PATHS)
                .enumerate()
                .map(|(i, (path, line))| {
                    let (path, _, c) = tidy_cuts_at(
                        path,
                        MAX_PATH_BYTES,
                        Style::Label,
                        &reported(cuts, &CutField::Path(i)),
                    );
                    path_cuts.push(c);
                    ToolLocation { path, line: *line }
                })
                .collect()
        });
        let path_cuts = paths.as_ref().map(|_| path_cuts);
        let secret_path = paths
            .as_ref()
            .is_some_and(|p| p.iter().any(|p| is_secret_file(&p.path)));
        let (output, output_cuts) = match item.output.as_ref() {
            Some(o) => {
                let (o, truncated, c) = tidy_cuts_at(
                    o,
                    MAX_OUTPUT_BYTES,
                    Style::Prose,
                    &reported(cuts, &CutField::Output),
                );
                (Some((o, truncated)), Some(c))
            }
            None => (None, None),
        };
        // The text of the entry when this item is the whole story (a new call, or one that names both), and when it is only part.
        let text_new = tool_text(
            tool_in.as_deref().unwrap_or("tool"),
            args_in.as_deref().unwrap_or(""),
        );
        let text_whole = tool_in
            .as_ref()
            .zip(args_in.as_ref())
            .map(|(tool, args)| tool_text(tool, args));
        let call_id = item.call_id.clone();
        let terminal = status == ToolStatus::Completed || status == ToolStatus::Failed;

        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        let known = t
            .calls
            .get(&item.call_id)
            .filter(|c| t.index(c.entry).is_some())
            .map(|c| (c.entry, c.tool.clone(), c.args.clone()));
        let apply = |e: &mut ChatEntry, creating: bool, text: String| {
            e.text = text;
            if kind != ToolKind::Unspecified || creating {
                e.tool_kind = kind as i32;
            }
            if status != ToolStatus::Unspecified {
                e.status = status as i32;
            } else if creating {
                e.status = ToolStatus::Pending as i32;
            }
            if let Some(p) = paths {
                e.paths = p;
            }
            if let Some((o, truncated)) = output {
                e.output = o;
                e.output_truncated = truncated;
            }
            // What a tool printed about a secret file is not shown, whatever order the pieces arrived in.
            if secret_path || e.paths.iter().any(|p| is_secret_file(&p.path)) {
                e.output.clear();
                e.output_truncated = false;
            }
            if finished(e.status) {
                if e.ended_ms == 0 {
                    e.ended_ms = now_ms.max(e.started_ms);
                }
            } else {
                e.ended_ms = 0;
            }
        };
        match known {
            Some((id, old_tool, old_args)) => {
                let tool = tool_in.unwrap_or(old_tool);
                let args = args_in.unwrap_or(old_args);
                let text = text_whole.unwrap_or_else(|| tool_text(&tool, &args));
                // A call that reaches `completed` or `failed` is sent at once, once. The same final status again (a burst of repeats)
                // is held to one per 150 ms like any other change.
                let was_final = t.index(id).is_some_and(|i| finished(t.entries[i].status));
                let ok = t.modify(id, now_ms, !terminal || was_final, |e| {
                    // The time it began is kept from the first sight; `now_ms` only ends it.
                    apply(e, false, text);
                });
                if ok {
                    if let Some(c) = t.calls.get_mut(&call_id) {
                        c.tool = tool;
                        c.args = args;
                    }
                    t.note_cuts(id, |c| {
                        if let Some(a) = args_cuts {
                            c.args = a;
                        }
                        if let Some(o) = output_cuts {
                            c.output = o;
                        }
                        if let Some(x) = tool_cuts {
                            c.tool = x;
                        }
                        if let Some(p) = path_cuts {
                            c.paths = p;
                        }
                    });
                }
            }
            None => {
                let mut e = entry(ChatRole::Agent, ChatKind::ToolCall, String::new(), now_ms);
                e.call_id = call_id.clone();
                e.started_ms = now_ms;
                apply(&mut e, true, text_new);
                t.pin = pin;
                let id = t.add(e, now_ms);
                t.note_cuts(id, |c| {
                    c.args = args_cuts.unwrap_or_default();
                    c.output = output_cuts.unwrap_or_default();
                    c.tool = tool_cuts.unwrap_or_default();
                    c.paths = path_cuts.unwrap_or_default();
                });
                t.calls.insert(
                    call_id,
                    Call {
                        entry: id,
                        tool: tool_in.unwrap_or_else(|| "tool".into()),
                        args: args_in.unwrap_or_default(),
                    },
                );
            }
        }
    }

    /// ADR-0090: the plan with each step's status. A plan replaces the earlier one in the same entry while that is still in the ring;
    /// at most 64 steps of 512 bytes; `text` stays the step lines joined for old clients. A plan from a session file (`pin`, ADR-0168)
    /// is an entry of its own at its place instead, so every read of the file gives the same entries; the window folds earlier ones.
    pub(super) fn upsert_plan(
        &self,
        agent: &AgentId,
        steps: &[PlanItem],
        cuts: &[ReportedCut],
        now_ms: u64,
        pin: Option<u64>,
    ) {
        let mut step_cuts = Vec::new();
        let steps: Vec<PlanStep> = steps
            .iter()
            .take(MAX_PLAN_STEPS)
            .enumerate()
            .map(|(i, s)| {
                let (text, _, cuts) = tidy_cuts_at(
                    &s.text,
                    MAX_PLAN_STEP_BYTES,
                    Style::Step,
                    &reported(cuts, &CutField::Step(i)),
                );
                step_cuts.push(cuts);
                PlanStep {
                    text,
                    status: plan_status(&s.status) as i32,
                    priority: plan_priority(&s.priority) as i32,
                }
            })
            .collect();
        let text = plan_text(&steps);
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        t.plan_turn = Some(t.turns);
        // An agent is either an ACP agent or a terminal one whose file is read, so `t.plan` is only ever the one kind's plan. A plan
        // from the file never replaces one: which list the ring saw first differs with where a read began (t-12000).
        if let Some(id) = t.plan.filter(|id| pin.is_none() && t.index(*id).is_some()) {
            let (text, steps) = (text.clone(), steps.clone());
            if t.modify(id, now_ms, true, move |e| {
                e.text = text;
                e.plan_steps = steps;
            }) {
                t.note_cuts(id, |c| c.steps = step_cuts);
                return;
            }
        }
        let mut e = entry(ChatRole::Agent, ChatKind::Plan, text, now_ms);
        e.plan_steps = steps;
        // t-12000: a plan from a session file is numbered by its place there, as every other piece is (ADR-0168); it is the newest plan,
        // which the activity line reads.
        t.pin = pin;
        let id = t.add(e, now_ms);
        t.note_cuts(id, |c| c.steps = step_cuts);
        t.plan = Some(id);
        // t-12009: only the newest file plans stay in the ring. A window that already holds an older one keeps it (folded); a new
        // subscriber is not sent it.
        if pin.is_some() {
            t.file_plans.retain(|old| *old != id);
            t.file_plans.push_back(id);
            while t.file_plans.len() > MAX_FILE_PLANS {
                // Only a plan is taken out: a replaced file can put another piece at an old plan's place.
                if let Some(i) = t
                    .file_plans
                    .pop_front()
                    .and_then(|old| t.index(old))
                    .filter(|&i| t.entries[i].kind == ChatKind::Plan as i32)
                {
                    t.take_out(i);
                }
            }
        }
    }

    /// ADR-0090: sends the changes of entries that were held back to keep to one version per [`COALESCE_MS`], once that time is
    /// over. Called by the node's tick; an entry whose last change is final was never held back.
    /// Returns whether any entry is still held back (under the same lock, t-16620 v3).
    pub fn flush_due(&self, now_ms: u64) -> bool {
        // Audit of #1157: the values are read again at most once a second here too (the node's tick, before the board's lock), so the
        // live path follows a change even without the writer thread.
        if let Some(store) = &self.store {
            store.refresh_if_older(Duration::from_secs(1));
        }
        let mut g = self.lock();
        for t in g.values_mut() {
            // #1147: words that waited [`LIVE_HOLD_MS`] go now, the part of a value they end in replaced.
            if t.live
                .unsent
                .values()
                .min()
                .is_some_and(|since| now_ms < *since || now_ms - since >= LIVE_HOLD_MS)
            {
                t.live.force = true;
            }
            if t.dirty.is_empty() {
                continue;
            }
            let due: Vec<u64> = t
                .dirty
                .iter()
                .copied()
                .filter(|id| {
                    t.sent_ms
                        .get(id)
                        .is_none_or(|last| now_ms < *last || now_ms - *last >= COALESCE_MS)
                })
                .collect();
            for id in due {
                t.dirty.remove(&id);
                if t.index(id).is_some() {
                    t.sent_ms.insert(id, now_ms);
                    t.out(id, Out::Version);
                }
            }
        }
        g.values()
            .any(|t| !t.dirty.is_empty() || !t.live.unsent.is_empty())
    }

    /// ADR-0090, #908: the queued prompt of this entry became the turn and is being sent at `sent_ms` (wall clock). An entry's
    /// `at_ms` is when its event happened, and a queued prompt's event is its send, so the entry takes that time: a client places
    /// the prompt by it (ties and out-of-order times broken by entry id), before the answer it gets, so the replies of two turns
    /// do not read as one. Nothing is sent to followers here; the new time goes out with [`Self::unqueue`] (or the entry leaves
    /// with [`Self::drop_queued`]).
    pub fn sending(&self, agent: &AgentId, entry_id: u64, sent_ms: u64) {
        if let Some(t) = self.lock().get_mut(agent) {
            if let Some(i) = t.index(entry_id) {
                if t.entries[i].queued {
                    t.entries[i].at_ms = sent_ms;
                    t.changed(entry_id, 0);
                }
            }
        }
    }

    /// ADR-0090: the prompt of this entry was sent (it no longer waits).
    pub fn unqueue(&self, agent: &AgentId, entry_id: u64, now_ms: u64) {
        self.settle_waiting(agent, entry_id, true);
        if let Some(t) = self.lock().get_mut(agent) {
            t.modify(entry_id, now_ms, false, |e| e.queued = false);
        }
    }

    /// ADR-0090: queued prompts the node will not send, though nobody dropped them (their adapter ended, a send failed or was lost, the
    /// agent was stopped). Their entries leave the transcript (a new subscriber never sees them, and no client counts them as waiting)
    /// and a notice with the stable code `adapter.queue_dropped` says so to everyone following: (#908) `count` and `entries`, the ids
    /// of exactly the entries it drops, so a client that holds one of them marks it not sent, and only those. F519067: one notice per
    /// prompt (`count` 1), its text the prompt's words as the ring held them, `cut` when they were cut at the entry's cap and `images`
    /// with how many images it carried (not kept), so a client that opens the conversation later can still give the words back.
    pub fn drop_queued(&self, agent: &AgentId, entry_ids: &[u64], now_ms: u64) {
        if entry_ids.is_empty() {
            return;
        }
        self.taken_back(agent, entry_ids);
        let mut g = self.lock();
        slot(&mut g, agent, self.wake.as_ref()).drop_queued(entry_ids, now_ms, true);
    }

    /// [`Self::drop_queued`] for prompts the node could not send, of which those `given_back` names are dispatch prompts whose tasks go
    /// back to the board (F519067): those keep no words (one notice for them, first), the person's own keep theirs.
    pub fn drop_queued_split(
        &self,
        agent: &AgentId,
        entry_ids: &[u64],
        now_ms: u64,
        given_back: impl Fn(u64) -> bool,
    ) {
        let (tasks, typed): (Vec<u64>, Vec<u64>) =
            entry_ids.iter().partition(|id| given_back(**id));
        self.drop_queued_on_purpose(agent, &tasks, now_ms);
        self.drop_queued(agent, &typed, now_ms);
    }

    /// [`Self::drop_queued`] for prompts dropped on purpose: the person's own "drop the queue" with a cancel, or a dispatch prompt given
    /// back with its task. One notice names them all and keeps no words, as before F519067.
    pub fn drop_queued_on_purpose(&self, agent: &AgentId, entry_ids: &[u64], now_ms: u64) {
        if entry_ids.is_empty() {
            return;
        }
        self.taken_back(agent, entry_ids);
        let mut g = self.lock();
        slot(&mut g, agent, self.wake.as_ref()).drop_queued(entry_ids, now_ms, false);
    }

    /// t-17018: prompts that will not be sent leave the file before anyone is told, so the next node never sends one.
    fn taken_back(&self, agent: &AgentId, entry_ids: &[u64]) {
        for id in entry_ids {
            self.settle_waiting(agent, *id, false);
        }
        if let Some(kept) = &self.kept {
            if !kept.take_out(agent, entry_ids, false) {
                crate::log_line!("prompts: {}: the file could not be removed", agent.as_str());
            }
        }
    }

    /// t-17018: the kept prompts, for the supervisor's sends and the commands that queue one or drop them.
    pub(crate) fn kept(&self) -> Option<Arc<KeptPrompts>> {
        self.kept.clone()
    }

    /// t-17018: whether a prompt of the person's with these words is kept while it waits ([`Store::may_keep`]). Reads the secrets folder:
    /// asked before the supervisor's lock is taken. A task's prompt is not: its card goes back to the board.
    pub(crate) fn may_keep(&self, text: &str) -> bool {
        !is_task_prompt(text) && self.store.as_ref().is_some_and(|s| s.may_keep(text))
    }

    /// t-17018: [`Self::seed_from_disk`] for an agent taken up from the holder, whose process is `run`, with the prompts that waited
    /// behind its turn. Returns those that wait still, in order: the supervisor's to queue. One whose send had begun is not among them:
    /// its entry says that nobody knows whether it arrived. One the conversation's file says was taken out again was taken back.
    pub(crate) fn take_up(
        &self,
        agent: &AgentId,
        run: Option<[u8; 16]>,
        now_ms: u64,
    ) -> Vec<Prompt> {
        let found = match (&self.kept, run) {
            (Some(kept), Some(run)) => kept.take_up(agent, run),
            _ => Found::default(),
        };
        let Some(store) = &self.store else {
            return Vec::new();
        };
        let seed = store.read(agent.as_str());
        // A node may have ended between the successful write and discarding the extra copy.
        if let Some(kept) = &self.kept {
            kept.written(agent, seed.high);
        }
        // Read from the file before the seed: the ring keeps only its newest entries, and a prompt waits longest behind a long turn.
        let settled = Settled::of(&seed);
        // ADR-0199 Amendment C: an entry that does not wait was given; the earlier node may have ended before it kept the pictures.
        for (e, _) in seed.entries.iter().filter(|(e, _)| !e.queued) {
            self.settle_pictures(agent, picture_ids(&e.attachments), true);
        }
        for p in found.prompts.iter().filter(|p| p.going).chain(&found.sent) {
            self.settle_pictures(agent, p.images.iter().map(|i| i.id).collect(), true);
        }
        let high = seed.high;
        let nothing = seed.high == 0 && seed.conversation.is_none();
        if nothing {
            self.mark_taken_up(agent);
            if found == Found::default() {
                return Vec::new();
            }
        }
        let (waiting, done) = {
            let mut g = self.lock();
            let t = slot(&mut g, agent, self.wake.as_ref());
            let filled = !nothing && t.fill(seed, now_ms);
            t.restore(found, &settled, high, filled, now_ms)
        };
        if let Some(kept) = &self.kept {
            if !done.is_empty() && !kept.take_out(agent, &done, false) {
                crate::log_line!("prompts: {}: the file could not be removed", agent.as_str());
            }
        }
        // ADR-0199 Amendment C: the pictures of those that wait still, before the writer's first sweep.
        if let Some(images) = store.images() {
            for p in waiting.iter().filter(|p| !p.images.is_empty()) {
                let ids: Vec<[u8; 16]> = p.images.iter().map(|i| i.id).collect();
                for id in &ids {
                    images.expect(agent.as_str(), id);
                }
                self.pictures().waiting.insert((agent.clone(), p.tag), ids);
            }
        }
        waiting
    }

    /// ADR-0110 decision 6: the prompt of entry `entry_id` went to an adapter of `kind` that did not answer within `waited_ms`, so it
    /// may hold it. The entry stays (a queued one is shown sent), and a notice with the stable code `adapter.no_answer`, `kind`, `call`
    /// `prompt`, `waited_ms` and `entries` (the entry's id, as for `adapter.queue_dropped`) marks it as not confirmed.
    pub fn unconfirmed(
        &self,
        agent: &AgentId,
        entry_id: u64,
        kind: &str,
        waited_ms: u64,
        now_ms: u64,
    ) {
        self.settle_waiting(agent, entry_id, true);
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        t.modify(entry_id, now_ms, false, |e| e.queued = false);
        let mut n = entry(ChatRole::Agent, ChatKind::Notice, String::new(), now_ms);
        n.code = "adapter.no_answer".into();
        n.params = HashMap::from([
            ("kind".to_string(), kind.to_string()),
            ("call".to_string(), "prompt".to_string()),
            ("waited_ms".to_string(), waited_ms.to_string()),
            ("entries".to_string(), entry_id.to_string()),
        ]);
        t.add(n, now_ms);
    }

    /// ADR-0093: the holder kept only the newest of what the agent wrote while no node read it. A notice with the stable code
    /// `adapter.output_dropped` and the count of bytes says so to everyone following.
    /// ADR-0101: an adapter's request was refused with no card: `approval.always_only_forbidden` (it offered only "always" under a
    /// policy that refuses it) or `adapter.permission_unanswerable` (nothing the person could allow). `action` is the request's, as
    /// the agent named it, bounded like a permission entry's.
    pub fn refused_request(&self, agent: &AgentId, code: &'static str, action: &str, now_ms: u64) {
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        let mut n = entry(ChatRole::Agent, ChatKind::Notice, String::new(), now_ms);
        n.code = code.into();
        let (label, _, cuts) = tidy_cuts(action, MAX_PERMISSION_BYTES, Style::Label);
        n.params = HashMap::from([("action".to_string(), label)]);
        let id = t.add(n, now_ms);
        t.note_cuts(id, |c| c.params = vec![("action".to_string(), cuts)]);
    }

    pub fn output_dropped(&self, agent: &AgentId, bytes: u64, now_ms: u64) {
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        let mut n = entry(ChatRole::Agent, ChatKind::Notice, String::new(), now_ms);
        n.code = "adapter.output_dropped".into();
        n.params = HashMap::from([("bytes".to_string(), bytes.to_string())]);
        t.add(n, now_ms);
    }

    /// P2-16 (ADR-0090): the node stopped this agent because its mode (`setting` `mode`) or a config option (`config`) in use makes it
    /// act without asking and the node's policy (`forbid`, `confined_only`) refuses that. The node's own words: fixed values only,
    /// never the agent's names for its modes.
    pub fn skip_refused(&self, agent: &AgentId, policy: &str, setting: &str, now_ms: u64) {
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        let mut n = entry(ChatRole::Agent, ChatKind::Notice, String::new(), now_ms);
        n.code = SKIP_REFUSED.into();
        n.params = HashMap::from([
            ("policy".to_string(), policy.to_string()),
            ("setting".to_string(), setting.to_string()),
        ]);
        t.add(n, now_ms);
    }

    /// #902 (RM-13): what the node did about a chat agent whose adapter ended on its own, said in its conversation: it starts it again
    /// (`adapter.restarting`, with the attempt), or it gave up on it (`adapter.gave_up`, with the exit code it reported). The node's own
    /// words: a fixed code and numbers, never text from the agent.
    pub fn restart_notice(
        &self,
        agent: &AgentId,
        code: &'static str,
        params: &[(&str, String)],
        now_ms: u64,
    ) {
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        let mut n = entry(ChatRole::Agent, ChatKind::Notice, String::new(), now_ms);
        n.code = code.into();
        n.params = params
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        t.add(n, now_ms);
    }

    /// ADR-0089 decision 5 (M3.3): where a resumed conversation goes on (`agent.resumed`: the entries above are the same session's)
    /// or where a fresh start began (`agent.started_again`: the earlier session's conversation is kept apart on the node). The node's
    /// own words, a fixed code; added before the new adapter's first words, so it sits on the boundary.
    pub fn resume_marker(&self, agent: &AgentId, fresh: bool, now_ms: u64) {
        let code = if fresh {
            "agent.started_again"
        } else {
            "agent.resumed"
        };
        self.restart_notice(agent, code, &[], now_ms);
    }

    /// ADR-0167: the node's own fixed notice that it told the agent to read its Inbox (`mesh.inbox_notice`, no parameters), in place
    /// of a prompt entry: the person did not send it. ADR-0060 Amendment A: likewise that it told the agent to carry on
    /// ([`CARRY_ON_NOTICE`]). Returns its id, which [`Self::retract`] names if the notice did not go out.
    pub fn push_told_notice(&self, agent: &AgentId, code: &'static str, at_ms: u64) -> u64 {
        let mut n = entry(ChatRole::Agent, ChatKind::Notice, String::new(), at_ms);
        n.code = code.into();
        self.insert_cut(agent, n, Vec::new())
    }

    /// ADR-0090: a permission entry for an approval the node itself queued. `approval_id` is the id the node minted for it (never the
    /// adapter's own id and never text from the agent); `action` is the label the approvals list shows, cut. The entry holds no
    /// decision: it starts `pending` and only [`Self::set_permission`] changes it, from the node's approval state.
    pub fn push_permission(&self, agent: &AgentId, approval_id: &str, action: &str, now_ms: u64) {
        let (label, _, cuts) = tidy_cuts(action, MAX_PERMISSION_BYTES, Style::Label);
        let mut e = entry(ChatRole::Agent, ChatKind::Permission, label, now_ms);
        e.approval_id = approval_id.to_string();
        e.permission_outcome = PermissionOutcome::Pending as i32;
        self.insert_cut(agent, e, cuts);
    }

    /// ADR-0090: how the approval of a permission entry ended, from the node's own approval state: the user's verified decision, or
    /// `Cancelled` when the turn was cancelled, the agent went away or the request ran out of time. Only a pending entry changes: a
    /// decision, once shown, is not rewritten by what comes after it.
    pub fn set_permission(
        &self,
        agent: &AgentId,
        approval_id: &str,
        outcome: PermissionOutcome,
        now_ms: u64,
    ) {
        self.set_permission_as(agent, approval_id, outcome, false, now_ms);
    }

    /// ADR-0101: [`Self::set_permission`], marking an approved "always" decision (`ChatEntry.permission_always`).
    pub fn set_permission_as(
        &self,
        agent: &AgentId,
        approval_id: &str,
        outcome: PermissionOutcome,
        always: bool,
        now_ms: u64,
    ) {
        if approval_id.is_empty() {
            return;
        }
        let mut g = self.lock();
        let Some(t) = g.get_mut(agent) else {
            return;
        };
        let found = t.entries.iter().find(|e| {
            e.kind == ChatKind::Permission as i32
                && e.approval_id == approval_id
                && e.permission_outcome == PermissionOutcome::Pending as i32
        });
        if let Some(id) = found.map(|e| e.entry_id) {
            t.modify(id, now_ms, false, |e| {
                e.permission_outcome = outcome as i32;
                e.permission_always = always && outcome == PermissionOutcome::Approved;
            });
        }
    }

    /// The transcript so far, as a follower is shown it (#1147: redacted, without the words still held).
    pub fn snapshot(&self, agent: &AgentId) -> Vec<ChatEntry> {
        let sec = self.secrets();
        self.lock()
            .get(agent)
            .map(|t| t.shown_entries(sec.as_deref()))
            .unwrap_or_default()
    }

    /// ADR-0089 decision 4 (M3.3): an older page of `agent`'s conversation from its transcript file (`Store::page`): newest first,
    /// redacted as the live conversation is, and whether older entries remain. A board that keeps memory only has no pages.
    pub fn history(&self, agent: &AgentId, before: u64, limit: u32) -> (Vec<ChatEntry>, bool) {
        self.store.as_ref().map_or_else(
            || (Vec::new(), false),
            |s| s.page(agent.as_str(), before, limit),
        )
    }

    /// [`Self::history`] of an agent that ended before this node started, without what is older than its first start at `started_ms`: an
    /// id is given twice only after the ledger was removed, and then the file can begin with another agent's words. What still waited
    /// as the file was last written waits for nothing now: a question is shown cancelled and a queued prompt is left out, as a seed has it.
    pub fn history_ended(
        &self,
        agent: &AgentId,
        started_ms: u64,
        before: u64,
        limit: u32,
    ) -> (Vec<ChatEntry>, bool) {
        // The start is recorded once the launch is through, so its first words can be a little older.
        let from = started_ms.saturating_sub(60_000);
        let (mut entries, more) = self.history(agent, before, limit);
        let had = entries.len();
        entries.retain(|e| e.at_ms >= from);
        let others = entries.len() < had;
        entries.retain(|e| !e.queued);
        for e in &mut entries {
            if e.kind == ChatKind::Permission as i32
                && e.permission_outcome == PermissionOutcome::Pending as i32
            {
                e.permission_outcome = PermissionOutcome::Cancelled as i32;
            }
        }
        (entries, more && !others)
    }

    pub(crate) fn task_conversation(&self, agent: &AgentId) -> Option<[u8; 16]> {
        let store = self.store.as_ref()?;
        if store.limits().max_bytes < crate::transcript::MIN_ANCHOR_HISTORY_BYTES {
            return None;
        }
        slot(&mut self.lock(), agent, self.wake.as_ref()).conversation
    }

    pub(crate) fn task_history(
        &self,
        agent: &AgentId,
        request: &agora_protocol::v1::TaskAnchorConversationRead,
    ) -> Result<agora_protocol::v1::ChatHistoryResult, agora_protocol::error::ErrorCode> {
        self.store
            .as_ref()
            .ok_or(agora_protocol::error::ErrorCode::ChatHistoryUnavailable)?
            .task_page(agent.as_str(), request)
    }

    /// The single saved predecessor is read independently of the live ring.
    pub fn earlier_history(
        &self,
        agent: &AgentId,
        request: &agora_protocol::v1::ChatEarlierHistory,
    ) -> Result<agora_protocol::v1::ChatHistoryResult, agora_protocol::error::ErrorCode> {
        self.store
            .as_ref()
            .ok_or(agora_protocol::error::ErrorCode::ChatHistoryUnavailable)?
            .earlier_page(agent.as_str(), request)
    }

    /// ADR-0168: a terminal agent's conversation is read from the session file its tool writes, and the node keeps no copy of it on
    /// its own disk (ADR-0089 decision 8 keeps terminal agents out): its transcript saves nothing, made so before anything of it is
    /// kept (the subscription of its Chat view calls this before it follows).
    pub fn keep_off_disk(&self, agent: &AgentId) {
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        t.save = None;
    }

    /// ADR-0168 (t-5520 S2c): an older page of a terminal agent's conversation, made from `pieces` of its session file (oldest
    /// first): built in a ring of their own, so they get the live ring's cleaning, caps and tool results in place, then redacted with
    /// the node's values held now (each entry, and the agent's words again as one stream). Oldest first; a piece the ring of 500
    /// entries or 256 KiB had no room for is left out, the oldest first.
    pub fn entries_of_pieces(
        &self,
        pieces: &[agora_adapters::transcript::Piece],
        now_ms: u64,
    ) -> Vec<ChatEntry> {
        let scratch = ChatBoard::new();
        let page = AgentId::new("page");
        for piece in pieces {
            scratch.push_piece(&page, piece, now_ms);
        }
        let g = scratch.lock();
        let Some(t) = g.get(&page) else {
            return Vec::new();
        };
        let sec = self.secrets().filter(|s| !s.is_empty());
        let Some(sec) = sec else {
            return t.entries.iter().cloned().collect();
        };
        let mut out: Vec<ChatEntry> = t
            .entries
            .iter()
            .map(|e| redact_entry(e, t.side(e), &sec))
            .collect();
        let at: Vec<usize> = (0..out.len()).filter(|&i| in_run(&out[i])).collect();
        let mut words: Vec<ChatEntry> = at.iter().map(|&i| out[i].clone()).collect();
        redact_words_again(&mut words, &sec);
        for (i, w) in at.into_iter().zip(words) {
            out[i] = w;
        }
        out
    }

    /// ADR-0168: whether anyone follows the agent's conversation now (a terminal agent's file is read only while someone does).
    pub fn followed(&self, agent: &AgentId) -> bool {
        self.lock()
            .get(agent)
            .is_some_and(|t| !t.followers.is_empty())
    }

    /// Whether a conversation of `agent` is on this node's disk.
    pub(crate) fn saved(&self, agent: &AgentId) -> bool {
        self.store
            .as_ref()
            .and_then(|s| s.path(agent.as_str()))
            .is_some_and(|p| p.is_file())
    }

    /// t-13780 (ADR-0089): [`Self::follow`] for an agent that ended before this node started: its ring is empty, so the snapshot is the
    /// newest page of its file (as [`Self::history`] gives it, oldest first). Read only: the ring stays empty and no file is written, so a
    /// resume finds what it would have found. One that comes while the file is read fills the ring and sends the same entries with the
    /// same ids, which replace these. Reads a file: never on a connection's reader.
    pub fn follow_ended(
        &self,
        agent: &AgentId,
        started_ms: u64,
    ) -> (Vec<ChatEntry>, ChatSubscription) {
        let (mut entries, mut subscription) = self.follow(agent);
        subscription.ended = true;
        if entries.is_empty() {
            let _one = self.reading_ended.lock().unwrap_or_else(|e| e.into_inner());
            entries = self.history_ended(agent, started_ms, 0, 0).0;
            entries.reverse();
        }
        (entries, subscription)
    }

    /// The transcript so far and a channel with every entry from now on, taken together so none is missed or repeated. A version of
    /// an entry that changed in place arrives as a new `ChatEntry` with the same `entry_id`.
    pub fn follow(&self, agent: &AgentId) -> (Vec<ChatEntry>, ChatSubscription) {
        let follower_id = self.next_follower_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = sync_channel(FOLLOWER_QUEUE);
        let sec = self.secrets();
        let mut g = self.lock();
        let t = slot(&mut g, agent, self.wake.as_ref());
        let snapshot = t.shown_entries(sec.as_deref());
        t.followers.push((follower_id, tx));
        (
            snapshot,
            ChatSubscription {
                rx,
                agents: Arc::downgrade(&self.agents),
                agent: agent.clone(),
                follower_id,
                ended: false,
            },
        )
    }
}

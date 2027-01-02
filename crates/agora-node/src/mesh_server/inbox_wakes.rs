//! t-13368: wakes the connections whose agents wait in `inbox_wait`, so each sleeps until there is something for it instead of looking
//! ten times a second. Whoever changes something says so here after the change; the woken connection then looks again.

use super::*;

/// The longest a waiting connection sleeps without a look, should a wake ever be missing. Long in the crate's tests, so that one which
/// would be saved by it fails.
pub(super) const NET: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 1 });

#[derive(Default)]
pub(super) struct InboxWakes {
    by_agent: Mutex<HashMap<AgentId, Vec<Arc<agora_platform::LocalWake>>>>,
    /// A test's system that has no handle left; how often one was asked for then.
    #[cfg(test)]
    pub(super) none_left: Mutex<Option<usize>>,
}

impl InboxWakes {
    fn all(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<AgentId, Vec<Arc<agora_platform::LocalWake>>>> {
        self.by_agent.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Wakes `agent`'s waiting connections. It never waits for one: a signal is one write that cannot block, and the lock is held only
    /// for that or to add or remove an entry.
    pub(super) fn wake(&self, agent: &AgentId) {
        #[cfg(test)]
        ON_WAKE.with_borrow(|look| {
            if let Some(look) = look {
                look(agent);
            }
        });
        for wake in self.all().get(agent).into_iter().flatten() {
            wake.signal();
        }
    }

    /// A handle for one connection of `agent`, given back when it is dropped; `None` when the system has none left. What came before
    /// this call is not signalled: look once before the first wait.
    pub(super) fn enter(self: &Arc<Self>, agent: &AgentId) -> Option<Entered> {
        #[cfg(test)]
        if let Some(asked) = self
            .none_left
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            *asked += 1;
            return None;
        }
        let wake = Arc::new(agora_platform::LocalWake::new()?);
        self.all()
            .entry(agent.clone())
            .or_default()
            .push(Arc::clone(&wake));
        Some(Entered {
            of: Arc::clone(self),
            agent: agent.clone(),
            wake,
        })
    }

    #[cfg(test)]
    pub(super) fn waiting(&self) -> usize {
        self.all().values().map(Vec::len).sum()
    }
}

#[cfg(test)]
thread_local! {
    /// What a test looks at in the moment of a wake given on its thread.
    #[allow(clippy::type_complexity)]
    pub(super) static ON_WAKE: std::cell::RefCell<Option<Box<dyn Fn(&AgentId)>>> = const { std::cell::RefCell::new(None) };
}

/// One connection's handle.
pub(super) struct Entered {
    of: Arc<InboxWakes>,
    agent: AgentId,
    wake: Arc<agora_platform::LocalWake>,
}

impl Entered {
    pub(super) fn handle(&self) -> &agora_platform::LocalWake {
        &self.wake
    }

    /// Waits for bytes, the end of the stream or a wake, at most `timeout`; whether `stream` is to be read. A wait that fails leaves it
    /// to the read, which says what is wrong or waits its own short time.
    pub(super) fn wait(&self, stream: &LocalStream, timeout: Duration) -> bool {
        stream
            .wait_read(&self.wake, timeout)
            .map_or(true, |w| w == agora_platform::WakeWait::Readable)
    }
}

impl Drop for Entered {
    fn drop(&mut self) {
        let mut all = self.of.all();
        if let Some(wakes) = all.get_mut(&self.agent) {
            wakes.retain(|w| !Arc::ptr_eq(w, &self.wake));
            if wakes.is_empty() {
                all.remove(&self.agent);
            }
        }
    }
}

//! ADR-0190 Amendment A (t-10413 part 2): the provider, model and effort a host-mode run says it runs (host protocol version 2).
//!
//! A version 2 host sends `provider`, `model` and `effort` with `agora/report_state` on `session_start` and whenever one of them
//! changed. The node takes them only from the run's own process, each a plain value ([`plain`]); a value that fails is dropped alone.
//! What the run runs now is sent on as the session events the window already reads (`AgentSessionOptions.current_model`, and the
//! `AgentSessionConfig` options `effort` (`THOUGHT_LEVEL`) and `provider` (`MODEL_CONFIG`)), at most once per [`MIN_GAP`] per agent,
//! the latest values winning. Plain data: no I/O, no clock of its own. The values are never logged, audited or put on a command line.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// The shortest time between two sends for one agent (Amendment A point 3).
pub const MIN_GAP: Duration = Duration::from_secs(1);

/// The most agents followed at once; past it the oldest-sent is forgotten (it sends again on its next change).
pub const MAX_AGENTS: usize = 1024;

/// What one report said: each value it carried (`Some("")`: not known now), `None` for one it did not carry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Said<'a> {
    pub provider: Option<&'a str>,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
}

impl<'a> Said<'a> {
    /// Whether the report carried none of the three.
    pub fn is_empty(&self) -> bool {
        self.provider.is_none() && self.model.is_none() && self.effort.is_none()
    }

    /// The values that pass [`plain`]; one that fails is dropped alone (Amendment A point 2).
    pub fn checked(self) -> Self {
        let keep = |v: Option<&'a str>| v.filter(|v| plain(v));
        Self {
            provider: keep(self.provider),
            model: keep(self.model),
            effort: keep(self.effort),
        }
    }
}

/// Amendment A point 2: a value the node takes: empty (not known now), or a launch setting's plain value
/// (`agora_adapters::manifest::valid_setting_value`) that holds no `://`.
pub fn plain(value: &str) -> bool {
    value.is_empty()
        || (agora_adapters::manifest::valid_setting_value(value) && !value.contains("://"))
}

/// What a run runs now, as last said: empty for a value not said, or said not known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Values {
    pub provider: String,
    pub model: String,
    pub effort: String,
}

impl Values {
    /// These values with what `said` changed.
    fn with(&self, said: Said<'_>) -> Self {
        let pick = |now: &str, said: Option<&str>| said.unwrap_or(now).to_string();
        Self {
            provider: pick(&self.provider, said.provider),
            model: pick(&self.model, said.model),
            effort: pick(&self.effort, said.effort),
        }
    }
}

/// One agent's run: the values last sent, the ones waiting for [`MIN_GAP`] to pass, and when it last sent.
#[derive(Debug, Clone, Default)]
struct Slot {
    run: Option<[u8; 16]>,
    sent: Option<Values>,
    pending: Option<Values>,
    last: Option<Instant>,
}

impl Slot {
    /// The values the run runs now: the waiting ones, else the sent ones.
    fn now(&self) -> Values {
        self.pending
            .clone()
            .or_else(|| self.sent.clone())
            .unwrap_or_default()
    }

    /// Sends `values` now when the gap allows, else keeps them waiting.
    fn offer(&mut self, values: Values, at: Instant) -> Option<Values> {
        if self.sent.as_ref() == Some(&values) {
            self.pending = None;
            return None;
        }
        if self
            .last
            .is_some_and(|last| at.duration_since(last) < MIN_GAP)
        {
            self.pending = Some(values);
            return None;
        }
        self.pending = None;
        self.sent = Some(values.clone());
        self.last = Some(at);
        Some(values)
    }
}

/// The values of every host-mode run that said any, per agent, and what is to be sent of them.
#[derive(Debug, Default)]
pub struct RunValues {
    slots: HashMap<String, Slot>,
}

impl RunValues {
    /// A report of `agent`'s run `run` said `said` (already [`Said::checked`]): the values to send now, if any. A run other than
    /// the one followed starts afresh, so its first values are always sent.
    pub fn said(
        &mut self,
        agent: &str,
        run: Option<[u8; 16]>,
        said: Said<'_>,
        at: Instant,
    ) -> Option<Values> {
        if said.is_empty() {
            return None;
        }
        if !self.slots.contains_key(agent) && self.slots.len() >= MAX_AGENTS {
            let oldest = self
                .slots
                .iter()
                .min_by_key(|(_, s)| s.last)
                .map(|(a, _)| a.clone());
            if let Some(oldest) = oldest {
                self.slots.remove(&oldest);
            }
        }
        let slot = self.slots.entry(agent.to_string()).or_default();
        if slot.run != run {
            *slot = Slot {
                run,
                ..Slot::default()
            };
        }
        let values = slot.now().with(said);
        slot.offer(values, at)
    }

    /// The waiting values whose gap has passed, to send now (called on the node's supervision tick).
    pub fn due(&mut self, at: Instant) -> Vec<(String, Values)> {
        let mut out = Vec::new();
        for (agent, slot) in &mut self.slots {
            // `offer` keeps them waiting again while the gap has not passed.
            if let Some(sent) = slot
                .pending
                .take()
                .and_then(|values| slot.offer(values, at))
            {
                out.push((agent.clone(), sent));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Forgets `agent` (it was removed).
    pub fn forget(&mut self, agent: &str) {
        self.slots.remove(agent);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn said<'a>(p: Option<&'a str>, m: Option<&'a str>, e: Option<&'a str>) -> Said<'a> {
        Said {
            provider: p,
            model: m,
            effort: e,
        }
    }

    fn values(p: &str, m: &str, e: &str) -> Values {
        Values {
            provider: p.into(),
            model: m.into(),
            effort: e.into(),
        }
    }

    #[test]
    fn a_plain_value_passes_and_anything_else_is_dropped_alone() {
        for ok in [
            "",
            "anthropic",
            "claude-opus-4.5",
            "openrouter/qwen3:free",
            "x@y+z",
            "high",
        ] {
            assert!(plain(ok), "{ok}");
        }
        for bad in [
            "-rf",
            "a b",
            "a\"b",
            "a=b",
            "https://evil.example/x",
            "x://y",
            "ünicode",
            &"a".repeat(129),
            "a\nb",
        ] {
            assert!(!plain(bad), "{bad:?}");
        }
        let checked = said(Some("anthropic"), Some("bad model"), Some("high")).checked();
        assert_eq!(checked, said(Some("anthropic"), None, Some("high")));
    }

    #[test]
    fn the_first_values_of_a_run_go_at_once_and_an_unchanged_report_sends_nothing() {
        let t = Instant::now();
        let mut v = RunValues::default();
        let run = Some([1; 16]);
        assert_eq!(
            v.said(
                "a",
                run,
                said(Some("anthropic"), Some("opus"), Some("high")),
                t
            ),
            Some(values("anthropic", "opus", "high"))
        );
        let later = t + Duration::from_secs(5);
        assert_eq!(
            v.said("a", run, said(Some("anthropic"), Some("opus"), None), later),
            None
        );
        assert_eq!(v.said("a", run, Said::default(), later), None);
        assert!(v.due(later).is_empty());
    }

    #[test]
    fn changes_within_a_second_wait_and_the_latest_wins() {
        let t = Instant::now();
        let mut v = RunValues::default();
        let run = Some([1; 16]);
        assert!(v
            .said("a", run, said(None, Some("opus"), Some("high")), t)
            .is_some());
        let soon = t + Duration::from_millis(200);
        assert_eq!(v.said("a", run, said(None, None, Some("low")), soon), None);
        assert_eq!(
            v.said("a", run, said(None, Some("sonnet"), None), soon),
            None
        );
        assert!(v.due(t + Duration::from_millis(900)).is_empty());
        assert_eq!(
            v.due(t + Duration::from_secs(1)),
            vec![("a".to_string(), values("", "sonnet", "low"))]
        );
        assert!(v.due(t + Duration::from_secs(3)).is_empty());
    }

    #[test]
    fn a_change_back_before_the_gap_sends_nothing() {
        let t = Instant::now();
        let mut v = RunValues::default();
        let run = Some([1; 16]);
        assert!(v
            .said("a", run, said(None, Some("opus"), None), t)
            .is_some());
        let soon = t + Duration::from_millis(100);
        assert_eq!(
            v.said("a", run, said(None, Some("sonnet"), None), soon),
            None
        );
        assert_eq!(v.said("a", run, said(None, Some("opus"), None), soon), None);
        assert!(v.due(t + Duration::from_secs(2)).is_empty());
    }

    #[test]
    fn an_empty_value_says_not_known_now() {
        let t = Instant::now();
        let mut v = RunValues::default();
        let run = Some([1; 16]);
        assert!(v
            .said("a", run, said(Some("anthropic"), Some("opus"), None), t)
            .is_some());
        let later = t + Duration::from_secs(2);
        assert_eq!(
            v.said("a", run, said(None, Some(""), None), later),
            Some(values("anthropic", "", ""))
        );
    }

    #[test]
    fn a_new_run_starts_afresh_and_agents_are_apart() {
        let t = Instant::now();
        let mut v = RunValues::default();
        assert!(v
            .said("a", Some([1; 16]), said(None, Some("opus"), None), t)
            .is_some());
        // Another agent at the same moment is not held by the first one's gap.
        assert!(v
            .said("b", Some([2; 16]), said(None, Some("opus"), None), t)
            .is_some());
        // The agent's next run, within the gap: its first values go at once, and nothing of the last run is carried.
        let soon = t + Duration::from_millis(10);
        assert_eq!(
            v.said("a", Some([3; 16]), said(None, None, Some("max")), soon),
            Some(values("", "", "max"))
        );
        v.forget("a");
        assert!(v
            .said("a", Some([3; 16]), said(None, None, Some("max")), soon)
            .is_some());
    }

    #[test]
    fn the_agents_followed_are_bounded() {
        let t = Instant::now();
        let mut v = RunValues::default();
        for i in 0..MAX_AGENTS + 10 {
            let at = t + Duration::from_millis(i as u64);
            assert!(v
                .said(&format!("a{i}"), None, said(None, Some("m"), None), at)
                .is_some());
        }
        assert_eq!(v.slots.len(), MAX_AGENTS);
        assert!(!v.slots.contains_key("a0"));
    }
}

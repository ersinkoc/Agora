//! When a flow holds a card back from an agent because of its plan limit (ADR-0169 decision 7): one rule for a shared board, which the hub
//! judges by the project's plan-limit view, and for a machine's own, which the machine judges by its own readings (t-15855). Pure.

/// The longest a reading stays fresh (ADR-0156 note 6): one hour, or its window's length when that is shorter.
pub const FRESH_CAP_MS: u64 = 3_600_000;

/// A window's length (`five_hour`, `seven_day`, `minutes:<n>` with `n` of 1 to 7 digits and not 0), as the window reads it.
pub fn window_ms(window: &str) -> Option<u64> {
    let minutes = match window {
        "five_hour" => 300,
        "seven_day" => 10_080,
        _ => {
            let n = window.strip_prefix("minutes:")?;
            if n.is_empty() || n.len() > 7 || !n.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            n.parse::<u64>().ok().filter(|n| *n > 0)?
        }
    };
    Some(minutes * 60_000)
}

/// Whether a reading of `window` at `level` (`ok`, `low`, `critical`, `exhausted`), read at `observed_at_ms`, says at `now_ms` that the plan
/// is spent: it has not reset, and it is exhausted, or critical and still fresh. One with no reset time, or of a window that does not read,
/// never does.
pub fn spent(
    window: &str,
    level: &str,
    observed_at_ms: u64,
    resets_at_ms: u64,
    now_ms: u64,
) -> bool {
    let Some(length) = window_ms(window).filter(|_| now_ms < resets_at_ms) else {
        return false;
    };
    match level {
        "exhausted" => true,
        "critical" => now_ms.saturating_sub(observed_at_ms) <= length.min(FRESH_CAP_MS),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_spent_while_exhausted_or_freshly_critical_and_never_past_its_reset() {
        const NOW: u64 = 1_800_000_000_000;
        const HOUR: u64 = 3_600_000;
        let at = |window: &str, level: &str, age: u64, left: u64| {
            spent(window, level, NOW - age, NOW + left, NOW)
        };
        assert!(at("five_hour", "exhausted", 4 * HOUR, 1));
        assert!(at("seven_day", "critical", HOUR, 1));
        assert!(!at("seven_day", "critical", HOUR + 1, 1), "aged");
        assert!(at("minutes:4", "critical", 240_000, 1));
        assert!(
            !at("minutes:4", "critical", 240_001, 1),
            "older than its window"
        );
        assert!(!at("five_hour", "exhausted", 0, 0), "reset");
        assert!(!at("five_hour", "low", 0, HOUR));
        assert!(!at("weekly", "exhausted", 0, HOUR), "no window");
        assert!(
            !spent("five_hour", "exhausted", NOW, 0, NOW),
            "no reset time"
        );
    }
}

//! When a flow holds a card back from an agent because of its plan limit (ADR-0169 decision 7): one rule for a shared board, which the hub
//! judges by the project's plan-limit view, and for a machine's own, which the machine judges by its own readings (t-15855). Pure.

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

/// Whether the newest reading of `window`, at `level` (`ok`, `low`, `critical`, `exhausted`), says at `now_ms` that the plan is spent: it is
/// critical or exhausted and has not reset. However long ago it was read: a plan's use does not fall before its reset, so only the reset or a
/// newer, lower reading ends it (ADR-0156 decision 3). One with no reset time, or of a window that does not read, never says so.
pub fn spent(window: &str, level: &str, resets_at_ms: u64, now_ms: u64) -> bool {
    window_ms(window).is_some()
        && now_ms < resets_at_ms
        && matches!(level, "critical" | "exhausted")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_spent_from_critical_until_its_reset() {
        const NOW: u64 = 1_800_000_000_000;
        for (level, holds) in [
            ("ok", false),
            ("low", false),
            ("critical", true),
            ("exhausted", true),
        ] {
            for window in ["five_hour", "seven_day", "minutes:4"] {
                assert_eq!(
                    spent(window, level, NOW + 1, NOW),
                    holds,
                    "{window} {level}"
                );
            }
            assert!(!spent("five_hour", level, NOW, NOW), "{level}: reset");
            assert!(!spent("five_hour", level, 0, NOW), "{level}: no reset time");
            assert!(!spent("weekly", level, NOW + 1, NOW), "{level}: no window");
        }
    }
}

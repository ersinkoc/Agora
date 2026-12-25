//! ADR-0210 section 5: which start of the machine this is, so that a later node can tell that the machine was restarted since. Only
//! "surely restarted" counts: anything that cannot be read, or that a system may repeat after a restart, answers no.

/// The present start of the machine, as `<system>:<value>`, for [`restarted_since`] alone (compared, never shown): Linux
/// `/proc/sys/kernel/random/boot_id`, macOS `kern.bootsessionuuid`, Windows the number the system gives its boots. `None` when it cannot
/// be read or does not look like one. Setting the clock and sleep do not change it.
pub fn boot_id() -> Option<String> {
    #[cfg(target_os = "linux")]
    let id = crate::linux::boot_uuid().ok().map(|v| format!("linux:{v}"));
    #[cfg(target_os = "macos")]
    let id = crate::macos::boot_uuid().map(|v| format!("macos:{v}"));
    #[cfg(windows)]
    let id = crate::windows::boot_number().map(|n| format!("windows:{n}"));
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    let id: Option<String> = None;
    id.filter(|id| Boot::read(id).is_some())
}

/// Whether the machine was surely restarted between `then` and `now`, two values of [`boot_id`]. An empty, malformed or foreign value is
/// "not known", so `false`. So is Windows' number when it is the same (a shutdown with Fast Startup may not count) or smaller (it was
/// reset): then nobody knows, and a person decides.
pub fn restarted_since(then: &str, now: &str) -> bool {
    match (Boot::read(then), Boot::read(now)) {
        (Some(Boot::Number(then)), Some(Boot::Number(now))) => now > then,
        (Some(Boot::Uuid(a, then)), Some(Boot::Uuid(b, now))) => {
            a == b && !then.eq_ignore_ascii_case(now)
        }
        _ => false,
    }
}

enum Boot<'a> {
    /// The system's name, and an id that says nothing of the order.
    Uuid(&'a str, &'a str),
    /// A count that only grows.
    Number(u32),
}

impl<'a> Boot<'a> {
    fn read(id: &'a str) -> Option<Self> {
        let (system, value) = id.split_once(':')?;
        match system {
            "windows" => value.parse().ok().map(Self::Number),
            "linux" | "macos" => is_uuid(value).then_some(Self::Uuid(system, value)),
            _ => None,
        }
    }
}

fn is_uuid(v: &str) -> bool {
    v.len() == 36
        && v.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
        // A zero one is no id.
        && v.bytes().any(|b| b != b'0' && b != b'-')
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::{boot_id, restarted_since};

    const A: &str = "577ca9a4-6973-4252-ac05-72afa828db62";
    const B: &str = "0b1f3c52-9f0e-4c55-8d2a-3e6f0a7c1d11";

    /// Only two readable values of one system that differ the right way say that the machine was restarted.
    #[test]
    fn only_a_surely_different_boot_is_a_restart() {
        let l = |v: &str| format!("linux:{v}");
        let m = |v: &str| format!("macos:{v}");
        assert!(restarted_since(&l(A), &l(B)));
        assert!(restarted_since(&m(A), &m(B)));
        assert!(restarted_since("windows:41", "windows:42"));
        assert!(
            restarted_since("windows:9", "windows:10"),
            "by number, not by text"
        );
        for (then, now) in [
            (l(A), l(A)),
            (m(A), m(&A.to_uppercase())),
            // Windows: the same or a smaller number is not known.
            ("windows:42".into(), "windows:42".into()),
            ("windows:42".into(), "windows:3".into()),
            // Missing, malformed, of another system.
            (String::new(), l(B)),
            (l(A), String::new()),
            (l(A), l("")),
            (l(A), l("not-an-id")),
            (l("00000000-0000-0000-0000-000000000000"), l(B)),
            (l(A), m(B)),
            ("windows:x".into(), "windows:42".into()),
            ("windows:-1".into(), "windows:42".into()),
            ("windows:42".into(), "windows:99999999999".into()),
            ("other:1".into(), "other:2".into()),
            (A.into(), B.into()),
        ] {
            assert!(!restarted_since(&then, &now), "{then} then {now}");
        }
    }

    /// The machine the test runs on: two readings of one boot are the same, so nothing was restarted. Each supported system says one
    /// (a Windows without the number would say none, and is then asked no more).
    #[test]
    fn this_boot_is_not_a_restart_of_itself() {
        let first = boot_id();
        assert_eq!(first, boot_id());
        if cfg!(any(target_os = "linux", target_os = "macos")) {
            assert!(first.is_some());
        }
        let id = first.unwrap_or_default();
        assert!(!restarted_since(&id, &id));
    }
}

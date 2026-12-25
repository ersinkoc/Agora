//! What confinement really closes on this machine, as each `NodeOnline` says it: `confinement_offline` (t-10728) and
//! `confinement_sockets` (ADR-0083 Amendment B). The words are the machine's, not a run's: an agent that was kept since before an update
//! may be held to less, so a window only ever takes away from an agent's label with them and never adds.
//!
//! They come from the same answers of [`agora_platform`] that a start asks ([`crate::sandbox::SandboxPolicy::enforceable`]), so the label
//! and a refused start cannot disagree. The kernel does not change under a running node, so they are read once.

use std::sync::OnceLock;

use agora_platform::{OfflineConfinement, SocketConfinement};

/// The two words for this machine, `(sockets, offline)`, read at the node's first call.
pub fn now() -> (&'static str, &'static str) {
    static NOW: OnceLock<(&'static str, &'static str)> = OnceLock::new();
    *NOW.get_or_init(|| {
        words(
            std::env::consts::OS,
            agora_platform::sandbox_supported(),
            agora_platform::socket_confinement(),
            agora_platform::offline_confinement(),
        )
    })
}

/// The words of a machine on `os`: both empty (not known) where no agent can be confined at all. Windows says nothing about sockets, also
/// with its confinement switched on: that switch is a trial, and no kind Agora ships is known to work signed in under it.
fn words(
    os: &str,
    confines: bool,
    sockets: SocketConfinement,
    offline: OfflineConfinement,
) -> (&'static str, &'static str) {
    if !confines {
        return ("", "");
    }
    let sockets = match sockets {
        _ if os == "windows" => "",
        SocketConfinement::Full => "full",
        SocketConfinement::AbstractOnly => "abstract_only",
        SocketConfinement::None => "none",
    };
    let offline = match offline {
        OfflineConfinement::Full => "full",
        OfflineConfinement::NoIp => "no_ip",
        OfflineConfinement::None => "none",
    };
    (sockets, offline)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::{Level, SandboxPolicy};
    use OfflineConfinement as O;
    use SocketConfinement as C;

    #[test]
    fn each_kind_of_machine_says_what_it_closes_and_no_more() {
        for (os, confines, sockets, offline, said) in [
            ("macos", true, C::Full, O::Full, ("full", "full")),
            // Linux by its kernel: Landlock ABI 9 or newer, 6 to 8, 4 and 5, and below 4 (an offline start is refused there).
            ("linux", true, C::Full, O::NoIp, ("full", "no_ip")),
            (
                "linux",
                true,
                C::AbstractOnly,
                O::NoIp,
                ("abstract_only", "no_ip"),
            ),
            ("linux", true, C::None, O::NoIp, ("none", "no_ip")),
            ("linux", true, C::None, O::None, ("none", "none")),
            // Without a sandbox nothing is known, whatever the other answers are.
            ("linux", false, C::None, O::None, ("", "")),
            ("macos", false, C::None, O::None, ("", "")),
            ("windows", false, C::None, O::None, ("", "")),
            ("windows", true, C::Full, O::None, ("", "none")),
            ("freebsd", false, C::None, O::None, ("", "")),
        ] {
            assert_eq!(
                words(os, confines, sockets, offline),
                said,
                "{os} {confines} {sockets:?} {offline:?}"
            );
            // What a peer keeps is what was said.
            let (s, o) = agora_protocol::machine_confinement_kept(said.0, said.1);
            assert_eq!((s.as_str(), o.as_str()), said);
        }
    }

    /// The word and a start use the same answers: "no network" is claimed in some form exactly where an offline start is let through, and
    /// a machine that says nothing about it, or `none`, refuses that start.
    #[test]
    fn this_machines_word_agrees_with_what_a_start_does_here() {
        let starts = |level| {
            SandboxPolicy {
                level,
                ..SandboxPolicy::default()
            }
            .enforceable()
        };
        let (sockets, offline) = now();
        assert_eq!(
            matches!(offline, "full" | "no_ip"),
            starts(Level::WorktreeOffline),
            "{offline:?}"
        );
        assert_eq!(!offline.is_empty(), starts(Level::Worktree), "{offline:?}");
        assert_eq!(
            !sockets.is_empty(),
            starts(Level::Worktree) && !cfg!(windows),
            "{sockets:?}"
        );
        assert_eq!(
            sockets == "full",
            !cfg!(windows) && agora_platform::socket_confinement() == C::Full
        );
    }
}

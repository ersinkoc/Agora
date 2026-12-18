//! ADR-0151 (t-10724): what each `NodeOnline` says about this machine's confined agents' namespaces (`agent_namespaces` and
//! `agent_namespaces_fix`): `on`, or why not, and the one command an administrator runs to give them back when the node knows one.
//! The program's start says whether the AppArmor profile names another program than the one the node runs ([`configure`]: the
//! check lives with `agora confinement`, t-5157); the probe's answer is [`agora_platform::agent_namespaces`], taken at the node's
//! start.

use std::path::Path;
use std::sync::OnceLock;

use agora_platform::NamespaceSupport;

static PROFILE_MOVED: OnceLock<String> = OnceLock::new();

/// The program's start: the namespaces profile names another program than the node's, and `fix` is the command that gives confined
/// agents their namespaces again (`ProfileMoved`'s, t-5157). Once; a second call changes nothing.
pub fn configure_profile_moved(fix: String) {
    let _ = PROFILE_MOVED.set(fix);
}

/// The two fields for this machine now: [`word`] of what the start found and the probe said, as a peer keeps them.
pub fn now() -> (String, String) {
    let program = agora_platform::own_program().ok();
    word(
        std::env::consts::OS,
        PROFILE_MOVED.get().map(String::as_str),
        agora_platform::agent_namespaces(),
        program
            .as_deref()
            .map(|p| (p, agora_platform::root_owned_program(p))),
    )
}

/// The word for a machine on `os` whose profile names another program (`moved`: the fix), else whose probe answered `support`, with
/// the node's program and whether root owns it. Off Linux: not known (empty). `userns_restricted` gets
/// `sudo <program> confinement enable-namespaces <program>` only for a root-owned program, which `enable-namespaces` takes (one its
/// user owns it refuses, `program_writable`; `agora doctor` then says what to do). Only what
/// [`agora_protocol::agent_namespaces_kept`] keeps is said.
pub fn word(
    os: &str,
    moved: Option<&str>,
    support: NamespaceSupport,
    program: Option<(&Path, bool)>,
) -> (String, String) {
    if os != "linux" {
        return (String::new(), String::new());
    }
    let (code, fix) = match (moved, support) {
        (Some(fix), _) => ("profile_moved", fix.to_string()),
        (None, NamespaceSupport::Yes) => ("on", String::new()),
        (None, NamespaceSupport::UsernsRestricted) => (
            support.code(),
            program
                .filter(|(_, root_owned)| *root_owned)
                .map(|(p, _)| {
                    let p = p.display();
                    format!("sudo {p}{}{p}", agora_protocol::ENABLE_NAMESPACES)
                })
                .unwrap_or_default(),
        ),
        (None, other) => (other.code(), String::new()),
    };
    agora_protocol::agent_namespaces_kept(code, &fix)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAM: &str = "/usr/libexec/agora-step/agora";

    fn enable(p: &str) -> String {
        format!("sudo {p} confinement enable-namespaces {p}")
    }

    /// Each answer the start and the probe can give, as the window receives it.
    #[test]
    fn each_answer_is_said_with_the_fix_the_node_knows() {
        let root = Some((Path::new(PROGRAM), true));
        let user = Some((Path::new("/home/eda/.local/bin/agora"), false));
        let s = |a: &str, b: &str| (a.to_string(), b.to_string());
        let install =
            "sudo install -o root -g root -m 0755 /home/eda/.local/bin/agora /usr/libexec/agora-step/agora";
        // Off Linux nothing is known.
        for os in ["macos", "windows"] {
            assert_eq!(
                word(os, Some(install), NamespaceSupport::UsernsRestricted, root),
                s("", "")
            );
        }
        // The profile names another program: that comes first, with its own command.
        assert_eq!(
            word(
                "linux",
                Some(install),
                NamespaceSupport::UsernsRestricted,
                user
            ),
            s("profile_moved", install)
        );
        assert_eq!(
            word("linux", Some(&enable(PROGRAM)), NamespaceSupport::Yes, root),
            s("profile_moved", &enable(PROGRAM))
        );
        assert_eq!(
            word("linux", None, NamespaceSupport::Yes, root),
            s("on", "")
        );
        // Ubuntu's restriction: the step for a root-owned program; none for one its user owns.
        assert_eq!(
            word("linux", None, NamespaceSupport::UsernsRestricted, root),
            s("userns_restricted", &enable(PROGRAM))
        );
        assert_eq!(
            word("linux", None, NamespaceSupport::UsernsRestricted, user),
            s("userns_restricted", "")
        );
        assert_eq!(
            word("linux", None, NamespaceSupport::UsernsRestricted, None),
            s("userns_restricted", "")
        );
        for (support, code) in [
            (NamespaceSupport::UsernsDisabled, "userns_disabled"),
            (NamespaceSupport::MaxUserNamespaces, "max_user_namespaces"),
            (NamespaceSupport::MountRefused, "mount_refused"),
            (NamespaceSupport::Unavailable, "unavailable"),
        ] {
            assert_eq!(word("linux", None, support, root), s(code, ""));
        }
        // A program path no administrator should paste is never offered.
        assert_eq!(
            word(
                "linux",
                None,
                NamespaceSupport::UsernsRestricted,
                Some((Path::new("/opt/my agora/agora"), true))
            ),
            s("userns_restricted", "")
        );
        assert_eq!(
            word("linux", Some("sudo rm -rf /"), NamespaceSupport::Yes, root),
            s("profile_moved", "")
        );
    }
}

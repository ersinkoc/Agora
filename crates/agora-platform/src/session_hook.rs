//! ADR-0118 Amendment C: Windows primary terminal hook attribution.

use std::borrow::Cow;

pub(crate) fn command_argument<'a>(name: &str, argv: &'a [String]) -> Option<Cow<'a, str>> {
    let [prefix @ .., switch, command] = argv.get(1..)? else {
        return None;
    };
    match name {
        "bash" | "sh"
            if matches!(switch.as_str(), "-c" | "-lc" | "-cl")
                && prefix
                    .iter()
                    .all(|arg| matches!(arg.as_str(), "--noprofile" | "--norc" | "-l")) =>
        {
            Some(Cow::Borrowed(command))
        }
        "powershell" | "pwsh"
            if ["-command", "-c"]
                .iter()
                .any(|flag| switch.eq_ignore_ascii_case(flag))
                && powershell_options(prefix) =>
        {
            Some(powershell_command(command))
        }
        _ => None,
    }
}

fn powershell_options(prefix: &[String]) -> bool {
    let mut args = prefix.iter();
    while let Some(option) = args.next() {
        if option.eq_ignore_ascii_case("-executionpolicy") {
            if !args
                .next()
                .is_some_and(|value| value.eq_ignore_ascii_case("Bypass"))
            {
                return false;
            }
        } else if !["-noprofile", "-noninteractive", "-nologo"]
            .iter()
            .any(|flag| option.eq_ignore_ascii_case(flag))
        {
            return false;
        }
    }
    true
}

/// Claude's PowerShell wrapper can invoke one literal with `& '…'`.
/// A literal escapes a single quote by doubling it.
/// Claude Code 2.1.348 also appends this measured exit-code handler. Strip
/// only the exact suffix before comparing the installed command. A future
/// unknown suffix remains in the comparison and the session switch is refused.
fn powershell_command(command: &str) -> Cow<'_, str> {
    const EXIT_HANDLER: &str = "\n; if (-not $?) { if ($LASTEXITCODE -eq 2) { exit 2 } }";
    let command = command.strip_suffix(EXIT_HANDLER).unwrap_or(command);
    let Some(literal) = command
        .strip_prefix("& '")
        .and_then(|tail| tail.strip_suffix('\''))
    else {
        return Cow::Borrowed(command);
    };
    if !literal.contains('\'') {
        return Cow::Borrowed(literal);
    }
    let mut decoded = String::with_capacity(literal.len());
    let mut chars = literal.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' && chars.next_if_eq(&'\'').is_none() {
            return Cow::Borrowed(command);
        }
        decoded.push(c);
    }
    Cow::Owned(decoded)
}

/// Find the first shell below the terminal root. An unreadable ancestor or
/// shell fails the whole check, as does a shell running any other command.
pub(crate) fn attributed(
    pid: u32,
    root: u32,
    expected: &[String],
    mut parent: impl FnMut(u32) -> Option<u32>,
    mut wrapper: impl FnMut(u32) -> Option<Option<String>>,
) -> bool {
    if pid == root || expected.is_empty() {
        return false;
    }
    let mut command = None;
    let reached = crate::climbs_to(pid, root, 4, |child| {
        let next = parent(child)?;
        if next != root && command.is_none() {
            command = wrapper(next)?;
        }
        Some(next)
    });
    reached && command.is_some_and(|command| expected.contains(&command))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOOK: &str = "exec 'C:/Program Files/node/agora.exe' 'agent' 'report'";

    fn primary(depth: u32, wrapper: Option<&str>, expected: &[String]) -> bool {
        let reporter = 10;
        attributed(
            reporter,
            reporter - depth,
            expected,
            |child| child.checked_sub(1),
            |pid| {
                if pid == 9 {
                    Some(wrapper.map(str::to_owned))
                } else {
                    Some(None)
                }
            },
        )
    }

    #[test]
    fn windows_primary_hook_depth_is_measured_and_bounded() {
        let expected = [HOOK.to_owned()];
        assert!(primary(3, Some(HOOK), &expected)); // Git Bash on WHITE.
        assert!(primary(2, Some(HOOK), &expected)); // PowerShell on WHITE.
        assert!(primary(4, Some(HOOK), &expected));
        assert!(!primary(5, Some(HOOK), &expected));
        assert!(!primary(8, Some(HOOK), &expected)); // Child and one-shot sessions.
        assert!(!primary(0, Some(HOOK), &expected));
        assert!(!primary(3, None, &expected));
        assert!(!primary(3, Some("source snapshot.sh"), &expected));
        assert!(!primary(
            3,
            Some(&format!("{HOOK} && echo extra")),
            &expected
        ));
        assert!(!primary(3, Some(HOOK), &[]));
    }

    #[test]
    fn nearest_shell_and_readable_ancestry_are_required() {
        let expected = [HOOK.to_owned()];
        assert!(!attributed(
            10,
            7,
            &expected,
            |pid| pid.checked_sub(1),
            |pid| Some(Some(
                if pid == 9 { "source snapshot.sh" } else { HOOK }.to_owned()
            )),
        ));
        assert!(!attributed(
            10,
            7,
            &expected,
            |_| None,
            |_| Some(Some(HOOK.to_owned()))
        ));
        assert!(!attributed(
            10,
            7,
            &expected,
            |pid| pid.checked_sub(1),
            |_| None
        ));
    }

    #[test]
    fn shell_command_is_the_complete_last_argument() {
        let bash = ["bash.exe", "--noprofile", "--norc", "-c", HOOK].map(str::to_owned);
        assert_eq!(command_argument("bash", &bash).as_deref(), Some(HOOK));
        let power = [
            "pwsh.exe",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            HOOK,
        ]
        .map(str::to_owned);
        assert_eq!(command_argument("pwsh", &power).as_deref(), Some(HOOK));
        let with_extra = ["bash.exe", "-c", HOOK, "extra"].map(str::to_owned);
        assert_eq!(command_argument("bash", &with_extra), None);
        let no_command = ["bash.exe", "-C", HOOK].map(str::to_owned);
        assert_eq!(command_argument("bash", &no_command), None);
        let file = ["pwsh.exe", "-File", "script.ps1", "-Command", HOOK].map(str::to_owned);
        assert_eq!(command_argument("pwsh", &file), None);
    }

    #[test]
    fn powershell_decodes_the_measured_hook_wrapper() {
        let hook = "& 'C:/Program Files/node/agora.exe' 'agent' 'report'";
        let wrapped = format!("& '{}'", hook.replace('\'', "''"));
        let mut powershell = [
            "powershell.exe",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &wrapped,
        ]
        .map(str::to_owned);
        assert_eq!(
            command_argument("powershell", &powershell).as_deref(),
            Some(hook)
        );

        powershell[4] = "-File".to_owned();
        assert_eq!(command_argument("powershell", &powershell), None);
        powershell[4] = "Bypass".to_owned();
        powershell[6].push_str("; Write-Output extra");
        let expected = [hook.to_owned()];
        let command = command_argument("powershell", &powershell);
        assert!(!primary(2, command.as_deref(), &expected));
    }

    #[test]
    fn powershell_recognizes_only_the_measured_exit_suffix() {
        let hook =
            "& 'C:/Program Files/node/agora.exe' agent report --state idle --event 'SessionStart' --session-from 'session_id'";
        let suffix = "\n; if (-not $?) { if ($LASTEXITCODE -eq 2) { exit 2 } }";
        let measured = format!("{hook}{suffix}");
        let expected = [hook.to_owned()];
        let accepts = |command: &str| {
            let argv = [
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                command,
            ]
            .map(str::to_owned);
            primary(
                2,
                command_argument("powershell", &argv).as_deref(),
                &expected,
            )
        };
        assert!(accepts(&measured));
        assert!(!accepts(&format!("{measured}; Write-Output extra")));
        assert!(!accepts(&format!("{hook}{}", suffix.trim_start())));
        assert!(!accepts(&format!(
            "{hook}{}",
            suffix.replace("exit 2", "exit 3")
        )));
        assert!(!accepts(&format!("{hook} --extra{suffix}")));
        let bash = ["bash.exe", "-c", &measured].map(str::to_owned);
        assert!(!primary(
            3,
            command_argument("bash", &bash).as_deref(),
            &expected
        ));
    }
}

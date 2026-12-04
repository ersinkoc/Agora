//! `agora confinement enable-namespaces [PROGRAM]` and `agora confinement disable-namespaces` (ADR-0151 decision 4, Linux): the
//! one-time root step on Ubuntu 24.04 and later, which restricts unprivileged user namespaces to programs an AppArmor profile allows.
//! `enable-namespaces` writes one profile, `/etc/apparmor.d/agora`, for this program (or PROGRAM, a build of it elsewhere), with the
//! `userns` rule and nothing else, and loads it; `disable-namespaces` unloads and removes it. Only for a root-owned install: a program
//! its user can replace would hand user namespaces to anything put at that path. Both run only as root (the person runs
//! them with `sudo`); Agora never runs `sudo` and never asks for a password. The node gives confined agents their own namespaces
//! from its next start.

use std::process::ExitCode;

use agora_i18n::key;

use crate::Say;

/// The profile's name and file: the binary's own name, the one place the product name comes from here.
const NAME: &str = env!("CARGO_BIN_NAME");

/// `agora confinement <op> [PROGRAM]`.
pub(crate) fn confinement(say: &Say, op: &str, program: Option<&str>) -> ExitCode {
    let result = match op {
        "enable-namespaces" => enable(say, program),
        _ => disable(say),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(refusal) => {
            say.err(
                key!("cli-confinement-refused"),
                &[("reason", refusal.token().into())],
            );
            ExitCode::from(1)
        }
    }
}

fn enable(say: &Say, program: Option<&str>) -> Result<(), agora_platform::ProfileRefusal> {
    let program = match program {
        Some(p) => {
            std::fs::canonicalize(p).map_err(|_| agora_platform::ProfileRefusal::BadProgram)?
        }
        None => {
            agora_platform::own_program().map_err(|_| agora_platform::ProfileRefusal::BadProgram)?
        }
    };
    let file = agora_platform::enable_agent_namespaces(NAME, &program)?;
    say.out(
        key!("cli-confinement-enabled"),
        &[
            ("file", file.display().to_string().into()),
            ("program", program.display().to_string().into()),
        ],
    );
    Ok(())
}

fn disable(say: &Say) -> Result<(), agora_platform::ProfileRefusal> {
    if agora_platform::disable_agent_namespaces(NAME)? {
        say.out(key!("cli-confinement-disabled"), &[]);
    } else {
        say.out(key!("cli-confinement-none"), &[]);
    }
    Ok(())
}

/// `agora doctor`: the profile `enable-namespaces` wrote names a program others than root can now write
/// (`confined-namespaces-profile-writable`: whoever can write it can put any program there and get user namespaces; detail: that
/// program), or another program than this one (an update moved it), so confined agents lost their namespaces until the step is run
/// again (`confined-namespaces-profile-moved`; detail: the program the profile names, `$program`: this one).
pub(crate) fn doctor() -> Vec<agora_node::doctor::Check> {
    let Some(named) = agora_platform::namespaces_profile_program(NAME) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if !agora_platform::root_owned_program(&named) {
        out.push(agora_node::doctor::Check {
            id: "confined-namespaces-profile-writable",
            status: agora_node::doctor::Status::Warn,
            detail: named.display().to_string(),
            args: Vec::new(),
        });
    }
    let Ok(own) = agora_platform::own_program() else {
        return out;
    };
    let same = std::fs::canonicalize(&named)
        .is_ok_and(|n| std::fs::canonicalize(&own).is_ok_and(|o| n == o));
    if !same {
        out.push(agora_node::doctor::Check {
            id: "confined-namespaces-profile-moved",
            status: agora_node::doctor::Status::Warn,
            detail: named.display().to_string(),
            args: vec![("program", own.display().to_string())],
        });
    }
    out
}

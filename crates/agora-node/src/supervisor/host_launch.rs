//! ADR-0190 decision 5 (t-10434, slice 2): what a host-mode launch gives the tool. The node's half of the host protocol: the report
//! socket, this run's token, the protocol version the node speaks with the tool, and the node's own program, as environment variables
//! the node sets for this process alone (never handed on from the node's own environment: [`HOST_ENV`] is also what a launch removes
//! first). Pure: the launch in `lifecycle.rs` decides *whether* a run is in host mode (the manifest's `[host]`, the probe's answer).

use std::path::Path;

use super::{REPORT_SOCKET_ENV, REPORT_TOKEN_ENV};

/// ADR-0190 decision 5: the highest Agora host protocol version the node speaks that the tool also does (`Choice::Host::protocol`).
pub const HOST_PROTOCOL_ENV: &str = "AGORA_HOST_PROTOCOL";
/// ADR-0190 decision 5: the absolute path of the node's own program, so the tool starts `agora mesh stdio` and `agora agent report`
/// without finding `agora` on a `PATH` a service did not set.
pub const AGENT_BIN_ENV: &str = "AGORA_AGENT_BIN";
/// Every variable of a host-mode launch; a launch takes all of them out of the environment it inherits first (ADR-0118: never handed on).
pub const HOST_ENV: [&str; 4] = [
    REPORT_SOCKET_ENV,
    REPORT_TOKEN_ENV,
    HOST_PROTOCOL_ENV,
    AGENT_BIN_ENV,
];

/// What a launch in host mode adds (ADR-0190 decision 1): the manifest's `[host] args` and the protocol version to speak.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct HostLaunch {
    pub args: Vec<String>,
    pub protocol: u32,
    /// This process's own token and the four variables, made before the flag is added: a launch that cannot make them is not a host
    /// launch at all (no flag, no half-set environment).
    pub token: String,
    pub vars: Vec<(String, String)>,
}

/// The token and variables of a host launch, `None` when this machine cannot make them (no random source, no path of the node's own
/// program): the caller then runs the kind as the screen kinds run.
pub(super) fn prepare(
    socket: &Path,
    protocol: u32,
    new_token: impl FnOnce() -> Option<String>,
    program: impl FnOnce() -> Option<std::path::PathBuf>,
) -> Option<(String, Vec<(String, String)>)> {
    let token = new_token()?;
    let program = program()?;
    let vars = host_variables(socket, &token, protocol, &program);
    Some((token, vars))
}

/// What the launch does about host mode.
pub(super) enum HostPlan {
    /// Host mode, with everything it needs made.
    Host(HostLaunch),
    /// The screen rules and the typed wake.
    Screen,
    /// The program (as the probe sees it) has no probe answer yet: the launch runs as [`Self::Screen`] and the probe starts once the
    /// launch is planned.
    Unasked(std::path::PathBuf),
}

/// What `AGORA_AGENT_SOCKET` holds for a host: where the host connects, as it is. Windows: the ready pipe name (`\\.\pipe\...`) the
/// node serves for `socket`; Linux and macOS: the socket path.
pub fn endpoint_text(socket: &Path) -> String {
    agora_platform::local_endpoint_name(socket).unwrap_or_else(|| socket.display().to_string())
}

/// The four variables of a host-mode run (ADR-0190 decision 5), in the order of [`HOST_ENV`].
pub fn host_variables(
    socket: &Path,
    token: &str,
    protocol: u32,
    program: &Path,
) -> Vec<(String, String)> {
    vec![
        (REPORT_SOCKET_ENV.to_string(), endpoint_text(socket)),
        (REPORT_TOKEN_ENV.to_string(), token.to_string()),
        (HOST_PROTOCOL_ENV.to_string(), protocol.to_string()),
        (AGENT_BIN_ENV.to_string(), program.display().to_string()),
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_host_run_gets_exactly_the_four_variables_in_order() {
        let v = host_variables(
            Path::new("/run/a.sock"),
            "tok",
            1,
            Path::new("/usr/bin/agora"),
        );
        let names: Vec<&str> = v.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, HOST_ENV);
        assert_eq!(v[1].1, "tok");
        assert_eq!(v[2].1, "1");
        assert_eq!(v[3].1, "/usr/bin/agora");
    }

    #[test]
    fn a_launch_that_cannot_make_its_token_or_find_its_program_is_no_host_launch() {
        let socket = Path::new("/run/a.sock");
        let program = || Some(std::path::PathBuf::from("/usr/bin/agora"));
        assert!(prepare(socket, 1, || None, program).is_none());
        assert!(prepare(socket, 1, || Some("t".into()), || None).is_none());
        let (token, vars) = prepare(socket, 1, || Some("t".into()), program).unwrap();
        assert_eq!(token, "t");
        assert_eq!(vars.len(), HOST_ENV.len());
    }

    #[test]
    fn the_socket_is_the_path_where_the_endpoint_is_the_path_and_the_pipe_name_where_it_is_not() {
        let socket = Path::new("/run/a.sock");
        let text = endpoint_text(socket);
        match agora_platform::local_endpoint_name(socket) {
            // Windows: the ready pipe name, never the path to build one from.
            Some(pipe) => {
                assert_eq!(text, pipe);
                assert!(text.starts_with(r"\\.\pipe\"), "{text}");
            }
            None => assert_eq!(text, "/run/a.sock"),
        }
    }
}

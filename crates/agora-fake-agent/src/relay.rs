//! ADR-0158: a node serves an agent's mesh socket only to the agent's own process or one below it, so a test cannot speak on it from
//! the test process. With `--relay` (or `--relay-config`) among its arguments the fake agent opens a socket of its own and carries
//! each connection a test makes there to the agent's mesh socket from inside the agent's process tree: as raw bytes with `--relay`,
//! or through the `agora-mesh` server's own `command` and `args` from the MCP configuration with `--relay-config`, started for each
//! connection as an agent's MCP client starts it (the real `agora mesh stdio` bridge). `--relay-bridge PROGRAM` is `--relay-config`
//! with PROGRAM in place of the configuration's command, for a node run inside a test, whose configuration names the test's binary.
//!
//! The fake adapter's `--relay-session` does the same, raw, for the socket its `session/start` names (ADR-0158 step 2: an adapter
//! agent's MCP servers run below the adapter process).
//!
//! The agent's socket is read from its MCP configuration: the file after `--mcp-config`, else `.mcp.json` or `.agora-mcp.json` in
//! the working folder (the worktree), as the node wrote it. The relay socket has the same file name in the folder `r` beside the
//! socket's folder (`<home>/m/agent-1.sock` gives `<home>/r/agent-1.sock`), so its path is no longer than the agent's own.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use agora_platform::LocalStream;

/// How each connection is carried.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    Raw,
    Config,
}

/// The relay socket for the agent socket `socket`: the same file name in `r` beside its folder.
pub fn relay_path(socket: &Path) -> Option<PathBuf> {
    let name = socket.file_name()?;
    Some(socket.parent()?.parent()?.join("r").join(name))
}

/// The `agora-mesh` server of an MCP configuration's text: its `command` and `args`.
fn mesh_server(text: &str) -> Option<(String, Vec<String>)> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let entry = &v["mcpServers"]["agora-mesh"];
    let command = entry["command"].as_str()?.to_string();
    let args = entry["args"]
        .as_array()?
        .iter()
        .map(|a| a.as_str().map(str::to_string))
        .collect::<Option<Vec<_>>>()?;
    Some((command, args))
}

/// The agent's mesh socket in an MCP configuration's text (`mcpServers.agora-mesh.args`, the value after `--socket`).
pub fn socket_in_config(text: &str) -> Option<PathBuf> {
    let (_, args) = mesh_server(text)?;
    let at = args.iter().position(|a| a == "--socket")?;
    args.get(at + 1).map(PathBuf::from)
}

/// The MCP configuration's text this agent was started with.
fn own_config(args: &[String]) -> Option<String> {
    let config = args
        .iter()
        .position(|a| a == "--mcp-config")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    config
        .into_iter()
        .chain([PathBuf::from(".mcp.json"), PathBuf::from(".agora-mcp.json")])
        .find_map(|f| std::fs::read_to_string(f).ok())
}

/// The mesh socket of the agent started with `args`.
pub fn own_socket(args: &[String]) -> Option<PathBuf> {
    socket_in_config(&own_config(args)?)
}

/// Starts the relay on a thread of its own when `args` ask for one; nothing otherwise. A relay that cannot start says so on standard
/// error (the test that asked for it then times out waiting for its socket, naming it).
pub fn start(args: &[String]) {
    let mode = if args.iter().any(|a| a == "--relay") {
        Mode::Raw
    } else if args
        .iter()
        .any(|a| a == "--relay-config" || a == "--relay-bridge")
    {
        Mode::Config
    } else {
        return;
    };
    let text = own_config(args);
    let program = args
        .iter()
        .position(|a| a == "--relay-bridge")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let (Some(socket), Some(mut server)) = (
        text.as_deref().and_then(socket_in_config),
        text.as_deref().and_then(mesh_server),
    ) else {
        eprintln!("agora-fake-agent: --relay: no agora-mesh socket in the MCP configuration");
        return;
    };
    if let Some(program) = program {
        server.0 = program;
    }
    listen(socket, server, mode);
}

/// ADR-0158 step 2: the fake adapter's `--relay-session`. Carries each connection a test makes to the relay socket, as raw bytes, to
/// the mesh socket of the `agora-mesh` server among the `mcpServers` its `session/start` was given (`{name, command, args}`), from
/// inside the adapter's process tree. Once per process: a later start (a resumed session) keeps the relay it has.
pub fn start_for_session(servers: &serde_json::Value) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    let Some(socket) = socket_in_servers(servers) else {
        eprintln!(
            "agora-fake-agent: --relay-session: no agora-mesh socket in the session's mcpServers"
        );
        return;
    };
    STARTED.call_once(|| {
        // t-15569: `--relay-also=NAME` also carries connections to another agent's socket NAME, made at `NAME.also`, so a test can
        // speak there from inside this agent's tree, which is outside that one's.
        if let Some(other) =
            std::env::args().find_map(|a| a.strip_prefix("--relay-also=").map(str::to_string))
        {
            if let Some(at) = relay_path(&socket.with_file_name(format!("{other}.also"))) {
                let to = socket.with_file_name(&other);
                listen_at(at, to, (String::new(), Vec::new()), Mode::Raw);
            }
        }
        listen(socket, (String::new(), Vec::new()), Mode::Raw);
    });
}

/// The agent's mesh socket in the `mcpServers` of an adapter's `session/start`: the `agora-mesh` entry's value after `--socket`.
pub(crate) fn socket_in_servers(servers: &serde_json::Value) -> Option<PathBuf> {
    let entry = servers
        .as_array()?
        .iter()
        .find(|s| s["name"] == "agora-mesh")?;
    let args = entry["args"].as_array()?;
    let at = args.iter().position(|a| a == "--socket")?;
    args.get(at + 1)?.as_str().map(PathBuf::from)
}

/// Listens on the relay socket for `socket` and carries each connection by `mode`, on a thread of its own.
fn listen(socket: PathBuf, server: (String, Vec<String>), mode: Mode) {
    if let Some(path) = relay_path(&socket) {
        listen_at(path, socket, server, mode);
    }
}

/// [`listen`] at `path` instead of the socket's own relay path.
fn listen_at(path: PathBuf, socket: PathBuf, server: (String, Vec<String>), mode: Mode) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let listener = match agora_platform::local_listen(&path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("agora-fake-agent: --relay: {}: {e}", path.display());
            return;
        }
    };
    std::thread::spawn(move || {
        // The listener lives as long as this thread, which lives as long as the agent's process.
        while let Ok(conn) = listener.accept() {
            let (socket, server, mode) = (socket.clone(), server.clone(), mode.clone());
            std::thread::spawn(move || carry(conn, &socket, &server, &mode));
        }
    });
}

/// Carries one test connection until either side ends it.
fn carry(conn: LocalStream, socket: &Path, server: &(String, Vec<String>), mode: &Mode) {
    match mode {
        Mode::Raw => {
            let Ok(node) = agora_platform::local_connect(socket) else {
                let _ = conn.shutdown();
                return;
            };
            let (Ok(conn_in), Ok(node_in)) = (conn.try_clone(), node.try_clone()) else {
                return;
            };
            let up = std::thread::spawn(move || pump(conn_in, node, |s| s.shutdown()));
            pump(node_in, conn, |s| s.shutdown());
            let _ = up.join();
        }
        Mode::Config => {
            let child = Command::new(&server.0)
                .args(&server.1)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn();
            let Ok(mut child) = child else {
                let _ = conn.shutdown();
                return;
            };
            let (Some(stdin), Some(stdout), Ok(conn_in)) =
                (child.stdin.take(), child.stdout.take(), conn.try_clone())
            else {
                let _ = child.kill();
                let _ = child.wait();
                return;
            };
            // The test's end closing its side closes the bridge's input, so the bridge ends as it does when its client goes.
            let up = std::thread::spawn(move || pump(conn_in, stdin, drop));
            pump(stdout, conn, |s| s.shutdown());
            let _ = up.join();
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Copies `from` into `to` until `from` ends or `to` fails, then ends `to` with `end`.
fn pump<R: Read, W: Write, E>(mut from: R, mut to: W, end: impl FnOnce(W) -> E) {
    let mut buf = [0u8; 8192];
    loop {
        match from.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if to.write_all(&buf[..n]).and_then(|()| to.flush()).is_err() {
                    break;
                }
            }
        }
    }
    let _ = end(to);
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn the_relay_socket_sits_beside_the_agents_and_is_no_longer() {
        let socket = Path::new("/h/m/agent-12.sock");
        let r = relay_path(socket).unwrap();
        assert_eq!(r, Path::new("/h/r/agent-12.sock"));
        assert_eq!(r.as_os_str().len(), socket.as_os_str().len());
    }

    #[test]
    fn the_socket_is_read_from_the_mesh_entry_of_the_configuration() {
        let text = r#"{"mcpServers":{"db":{"command":"x","args":["--socket","/no"]},"agora-mesh":{"command":"/bin/agora","args":["mesh","stdio","--socket","/h/m/agent-1.sock"]}}}"#;
        assert_eq!(
            socket_in_config(text).unwrap(),
            Path::new("/h/m/agent-1.sock")
        );
        assert!(socket_in_config(r#"{"mcpServers":{}}"#).is_none());
        assert!(socket_in_config("not json").is_none());
    }

    #[test]
    fn an_adapters_socket_is_read_from_the_mesh_server_of_its_session() {
        let servers = serde_json::json!([
            {"name": "db", "command": "x", "args": ["--socket", "/no"]},
            {"name": "agora-mesh", "command": "/bin/agora", "args": ["mesh", "stdio", "--socket", "/h/m/agent-2.sock"]}
        ]);
        assert_eq!(
            socket_in_servers(&servers).unwrap(),
            Path::new("/h/m/agent-2.sock")
        );
        assert!(socket_in_servers(&serde_json::json!([])).is_none());
        assert!(socket_in_servers(&serde_json::Value::Null).is_none());
    }
}

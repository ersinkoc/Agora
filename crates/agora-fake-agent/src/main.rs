//! `agora-fake-agent --script x.toml`: plays a scripted screen sequence to the terminal.

use std::io::{self, Write};
use std::process::ExitCode;

use agora_fake_agent::{play, Script};

mod close_input;
mod late_dialog;
mod preview_input;

/// t-11702: starts N `setsid -f sleep 60` for a `--detached-helpers N` among `rest` (each in a session and group of its own, so a kill
/// of the agent's group misses them; at most 16).
fn detached_helpers(rest: &[String]) {
    let Some(n) = rest
        .iter()
        .position(|a| a == "--detached-helpers")
        .and_then(|i| rest.get(i + 1))
        .and_then(|n| n.parse::<u32>().ok())
    else {
        return;
    };
    for _ in 0..n.min(16) {
        let _ = std::process::Command::new("setsid")
            .args(["-f", "sleep", "60"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

fn main() -> ExitCode {
    // ADR-0158: `--relay` / `--relay-config` carry a test's connections to this agent's mesh socket from inside its tree.
    agora_fake_agent::relay::start(&std::env::args().collect::<Vec<_>>());
    // ADR-0122 Amendment B decision 5: `--version` and `... app-server`, as the node's Codex probe asks them.
    let rest: Vec<String> = std::env::args().skip(1).collect();
    // t-11702: `--detached-helpers N` (anywhere among the arguments) first starts N helpers that leave the agent's process group
    // (`setsid -f sleep 60`, as a tool's background daemon does; a minute, so one a red test leaves ends by itself); the scripted
    // run below skips the pair.
    detached_helpers(&rest);
    // t-15740: what is typed is written down; a stand-in for the program of a flow's check.
    agora_fake_agent::record::start(&rest);
    if let Some(code) = agora_fake_agent::record::check(&rest) {
        return ExitCode::from(code);
    }
    // ADR-0166 (t-5518): a stand-in for a tool's own updater.
    if let Some(code) = agora_fake_agent::self_update::run(&rest) {
        return code;
    }
    // ADR-0171 (t-5890): a stand-in for `git clone`.
    if let Some(code) = agora_fake_agent::fake_git::run(&rest) {
        return code;
    }
    // ADR-0190 slice 5: the host protocol's probe, a host run (`--from-agora`), a host's child, and a stand-in mesh bridge.
    // host_updated: the test replaces a copy of this program at the same path.
    // The probe arguments stay fixed across builds, as they do in a real manifest.
    if rest == ["--probe-by-build"] {
        let Ok(exe) = std::env::current_exe() else {
            return ExitCode::from(2);
        };
        let delay = std::fs::read_to_string(exe.with_extension("delay-ms"))
            .ok()
            .and_then(|s| s.parse::<u64>().ok());
        let Some(ms) = delay.filter(|ms| *ms <= 30_000) else {
            return ExitCode::from(2);
        };
        std::thread::sleep(std::time::Duration::from_millis(ms));
        let answer = agora_fake_agent::host::probe();
        // The host_updated fixture waits for actual completion, rather than assuming when this process began running.
        if std::fs::write(exe.with_extension("probe-done"), ms.to_string()).is_err() {
            return ExitCode::from(2);
        }
        return answer;
    }
    if agora_fake_agent::host::probe_asked(&rest) {
        return agora_fake_agent::host::probe();
    }
    if agora_fake_agent::host::child_asked(&rest) {
        return agora_fake_agent::host::child_send(&rest);
    }
    if rest.first().is_some_and(|a| a == "--host-mesh-stand-in") {
        return agora_fake_agent::host::mesh_stand_in(&rest);
    }
    if agora_fake_agent::host::asked(&rest) {
        return agora_fake_agent::host::run(&rest);
    }
    if agora_fake_agent::codex_app_server::asked(&rest) {
        let program = std::env::args().next().unwrap_or_default();
        return match agora_fake_agent::codex_app_server::run(&program, &rest) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::from(1),
        };
    }
    if rest.first().is_some_and(|a| a == "--close-on-key") {
        return match rest
            .get(1)
            .ok_or(io::ErrorKind::InvalidInput)
            .and_then(|path| close_input::run(std::path::Path::new(path)).map_err(|e| e.kind()))
        {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::from(1),
        };
    }
    if std::env::args().nth(1).as_deref() == Some("--preview-input") {
        return match preview_input::run(std::env::args_os().skip(2)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::from(1),
        };
    }
    if std::env::args().nth(1).as_deref() == Some("--late-dialog") {
        return match late_dialog::run(std::env::args_os().skip(2)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::from(1),
        };
    }
    if std::env::args().nth(1).as_deref() == Some("--probe-directory") {
        let report = std::env::args()
            .nth(2)
            .unwrap_or_default()
            .replace("{pid}", &std::process::id().to_string());
        let value = serde_json::json!({"cwd": std::env::current_dir().ok(), "args": std::env::args().collect::<Vec<_>>()});
        // Written whole or not at all: a test reading the folder must never see half a report (it did, on Windows).
        let tmp = format!("{report}.tmp");
        if std::fs::write(&tmp, value.to_string()).is_err()
            || std::fs::rename(&tmp, &report).is_err()
        {
            return ExitCode::from(1);
        }
        // Read as bytes, so any input keeps it up until its end (t-3688): `read_line` failed on a byte that is not UTF-8, and the probe
        // then ended with success, a parent that exits on its own.
        let mut line = Vec::new();
        let mut input = io::stdin().lock();
        while io::BufRead::read_until(&mut input, b'\n', &mut line).is_ok_and(|n| n != 0) {
            line.clear();
            probe_turn();
        }
        return ExitCode::SUCCESS;
    }
    if std::env::args().nth(1).as_deref() == Some("--send-report") {
        // ADR-0118 (T80): `--send-report LINE ANSWER` sends one report line to `$AGORA_AGENT_SOCKET`, `@TOKEN@` replaced by
        // `$AGORA_REPORT_TOKEN`, as a reporter of this process's would, and writes the node's answer line to ANSWER (whole or not at all).
        let line = std::env::args().nth(2).unwrap_or_default();
        let Some(answer_file) = std::env::args().nth(3) else {
            return ExitCode::from(2);
        };
        return match send_report(&line) {
            Some(answer) => {
                let tmp = format!("{answer_file}.tmp");
                if std::fs::write(&tmp, answer).is_ok()
                    && std::fs::rename(&tmp, &answer_file).is_ok()
                {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                }
            }
            None => ExitCode::from(1),
        };
    }
    if std::env::args().nth(1).as_deref() == Some("--write-args") {
        // t-2569: writes the arguments after its file's path to that file, one per line, as this program read them (so a test sees what
        // reached it through the terminal and any `.cmd` shim), then stays as an agent would.
        let mut args = std::env::args().skip(2);
        let Some(file) = args.next() else {
            return ExitCode::from(2);
        };
        let text: String = args.map(|a| a + "\n").collect();
        let tmp = format!("{file}.tmp");
        if std::fs::write(&tmp, text).is_err() || std::fs::rename(&tmp, &file).is_err() {
            return ExitCode::from(1);
        }
        std::thread::sleep(std::time::Duration::from_secs(60));
        return ExitCode::SUCCESS;
    }
    if std::env::args().nth(1).as_deref() == Some("--print-env") {
        // Says which environment variables it was started with, so a test can see what a parent leaked into it.
        let mut lines: Vec<String> = std::env::vars()
            .map(|(k, v)| format!("ENV {k}={v}"))
            .collect();
        lines.sort();
        for l in lines {
            print!("{l}\r\n");
        }
        print!("ENV-END\r\n");
        let _ = io::stdout().flush();
        std::thread::sleep(std::time::Duration::from_secs(120));
        return ExitCode::SUCCESS;
    }
    if std::env::args().nth(1).as_deref() == Some("--write-env") {
        // Writes the values of the named variables it was started with, one a line, into the file, whole at once (`scratch_home`).
        let mut args = std::env::args().skip(2);
        let Some(file) = args.next() else {
            return ExitCode::from(2);
        };
        let said: String = args
            .filter_map(|name| std::env::var(name).ok())
            .map(|value| value + "\n")
            .collect();
        let part = format!("{file}.part");
        if std::fs::write(&part, said).is_err() || std::fs::rename(&part, &file).is_err() {
            return ExitCode::from(1);
        }
        std::thread::sleep(std::time::Duration::from_secs(120));
        return ExitCode::SUCCESS;
    }
    if std::env::args().nth(1).as_deref() == Some("--linger") {
        // F2590: a process an agent started (a tool's command) that runs on by itself, for at most 120 s.
        std::thread::sleep(std::time::Duration::from_secs(120));
        return ExitCode::SUCCESS;
    }
    if std::env::args().nth(1).as_deref() == Some("--list-fds") {
        // Says which descriptors it was started with (Linux), so a test can see what a parent leaked into it.
        let dir = if std::path::Path::new("/proc/self/fd").is_dir() {
            "/proc/self/fd"
        } else {
            "/dev/fd"
        };
        let mut lines: Vec<String> = std::fs::read_dir(dir)
            .map(|d| {
                d.filter_map(Result::ok)
                    .map(|e| {
                        let target = std::fs::read_link(e.path())
                            .map(|t| t.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        format!("FD {} {}", e.file_name().to_string_lossy(), target)
                    })
                    .collect()
            })
            .unwrap_or_default();
        lines.sort();
        for l in lines {
            print!("{l}\r\n");
        }
        print!("FDS-END\r\n");
        let _ = io::stdout().flush();
        std::thread::sleep(std::time::Duration::from_secs(120));
        return ExitCode::SUCCESS;
    }
    let mut args = std::env::args().skip(1);
    let mut path = None;
    let mut settings: Option<String> = None;
    if std::env::args().nth(1).as_deref() == Some("--adapter") {
        // L3 adapter mode: JSON-RPC over stdio (docs/specs/adapter-protocol.md).
        return match agora_fake_agent::adapter::run(
            std::io::stdin().lock(),
            &mut io::stdout().lock(),
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::from(1),
        };
    }
    if std::env::args().nth(1).as_deref() == Some("--acp") {
        // An ACP agent that dies before `initialize`, as one with a broken plugin does.
        if std::env::args().nth(2).as_deref() == Some("--fail-at-start") {
            let code = agora_fake_agent::acp::fail_at_start(&mut io::stderr().lock());
            return ExitCode::from(u8::try_from(code).unwrap_or(1));
        }
        // t-606: the terminal sign-in method's run (the agent's own program with the method's arguments).
        if std::env::args().any(|a| a == "--login") {
            let code = agora_fake_agent::acp::login(&mut io::stdout().lock());
            return ExitCode::from(u8::try_from(code).unwrap_or(1));
        }
        // L2 mode: the Agent Client Protocol over stdio.
        return match agora_fake_agent::acp::run(std::io::stdin().lock(), &mut io::stdout().lock()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::from(1),
        };
    }
    let mut codex_hooks = String::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--script" => path = args.next(),
            // t-11702: started above.
            "--detached-helpers" => {
                args.next();
            }
            // The node gives Codex one TOML assignment per event. Its command groups have the same shape as Claude's.
            "-c" => {
                let Some(entry) = args.next().filter(|s| s.starts_with("hooks.")) else {
                    return ExitCode::from(2);
                };
                codex_hooks.push_str(&entry);
                codex_hooks.push('\n');
            }
            // ADR-0118: a hooks settings file, as Claude Code takes one (`[hooks] flag`); frames with `hook` run its commands.
            "--settings" => settings = args.next(),
            // Reads its terminal all along, as an agent does; without it a long paste stays in the terminal's input.
            "--reads" => {
                std::thread::spawn(|| {
                    let _raw = agora_platform::RawMode::enable();
                    let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
                });
            }
            // ADR-0158: read by the relay (above), which is already running.
            "--relay" | "--relay-config" => {}
            "--mcp-config" | "--relay-bridge" | "--session-id" | "--record-input" => {
                args.next();
            }
            _ => {
                eprintln!("usage: agora-fake-agent --script <file.toml>");
                return ExitCode::from(2);
            }
        }
    }
    let Some(path) = path else {
        eprintln!("usage: agora-fake-agent --script <file.toml>");
        return ExitCode::from(2);
    };
    let script = match std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|s| Script::parse(&s).map_err(|e| e.to_string()))
    {
        Ok(s) => s,
        Err(e) => {
            eprintln!("agora-fake-agent: {path}: {e}");
            return ExitCode::from(1);
        }
    };
    // ADR-0118: a frame's `report` runs `$AGORA_FAKE_REPORTER agent report --state STATE --event fake`, as a hook would (the agent's
    // AGORA_AGENT_SOCKET and AGORA_REPORT_TOKEN pass on to it); without the variable a report is skipped.
    let reporter = std::env::var_os("AGORA_FAKE_REPORTER");
    let hooks: serde_json::Value = settings
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .or_else(|| toml::from_str(&codex_hooks).ok())
        .unwrap_or_default();
    let report = |frame: &agora_fake_agent::Frame| {
        if let (Some(program), Some(state)) = (&reporter, &frame.report) {
            let _ = std::process::Command::new(program)
                .args(["agent", "report", "--state", state, "--event", "fake"])
                .stdin(std::process::Stdio::null())
                .status();
        }
        // ADR-0196 (B): as a program the agent runs opens an address through `BROWSER`.
        if let (Some(program), Some(url)) = (&reporter, &frame.open_url) {
            let mut command = if std::env::var_os("AGORA_FAKE_USE_BROWSER").is_some() {
                // Like a host that keeps reporting credentials out of its tools.
                let mut browser =
                    std::process::Command::new(std::env::var_os("BROWSER").unwrap_or_default());
                browser
                    .env_remove("AGORA_REPORT_TOKEN")
                    .env_remove("AGORA_AGENT_SOCKET");
                browser
            } else {
                let mut command = std::process::Command::new(program);
                command.arg("open-url");
                command
            };
            let log = std::env::var_os("AGORA_FAKE_OPEN_LOG");
            // What it says when it fails, beside the log.
            let said = log.clone().and_then(|mut name| {
                name.push(".err");
                std::fs::File::create(name).ok()
            });
            let code = command
                .arg(url)
                .stdin(std::process::Stdio::null())
                .stderr(said.map_or_else(std::process::Stdio::null, Into::into))
                .status()
                .ok()
                .and_then(|s| s.code())
                .unwrap_or(-1);
            if let Some(log) = log {
                let _ = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(log)
                    .and_then(|mut f| f.write_all(format!("OPEN[{code}]\n").as_bytes()));
            }
        }
        // ADR-0091 step 4: as Claude Code runs its status line: through the shell, the JSON on its standard input; the first line it
        // prints is drawn.
        if let (Some(input), Some(command)) =
            (&frame.statusline, hooks["statusLine"]["command"].as_str())
        {
            let child = std::process::Command::new("sh")
                .args(["-c", command])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .spawn();
            if let Ok(mut child) = child {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(input.as_bytes());
                }
                if let Ok(out) = child.wait_with_output() {
                    let text = String::from_utf8_lossy(&out.stdout);
                    print!(
                        "STATUS[{}]:{}\r\n",
                        out.status.code().unwrap_or(-1),
                        text.lines().next().unwrap_or("")
                    );
                    let _ = io::stdout().flush();
                }
            }
        }
        // As Claude Code runs a command hook: through the shell, the event's JSON on its standard input.
        let Some(event) = &frame.hook else {
            return;
        };
        let entries = hooks["hooks"][event.as_str()]
            .as_array()
            .cloned()
            .unwrap_or_default();
        for entry in entries {
            if entry["matcher"].as_str() != frame.matcher.as_deref() {
                continue;
            }
            for h in entry["hooks"].as_array().cloned().unwrap_or_default() {
                let Some(command) = h["command"].as_str() else {
                    continue;
                };
                // t-6331: as Claude Code runs an `async` hook: in the background, the turn going on at once. With `asyncRewake` an
                // exit 2 wakes the agent with what the hook wrote to its standard error, logged (`AGORA_FAKE_HOOK_LOG`) as
                // `REWAKE[<event>]:<its first line>`; any other end as `ASYNC[<event>]:<exit code>`.
                if h["async"].as_bool() == Some(true) {
                    let (command, event) = (command.to_string(), event.clone());
                    let rewake = h["asyncRewake"].as_bool() == Some(true);
                    let input =
                        serde_json::json!({"session_id": "fake-session", "hook_event_name": event})
                            .to_string();
                    let _ = std::thread::Builder::new()
                        .name("fake-async-hook".into())
                        .spawn(move || {
                            let child = std::process::Command::new("sh")
                                .args(["-c", &command])
                                .stdin(std::process::Stdio::piped())
                                .stdout(std::process::Stdio::piped())
                                .stderr(std::process::Stdio::piped())
                                .spawn();
                            let Ok(mut child) = child else {
                                return;
                            };
                            if let Some(mut stdin) = child.stdin.take() {
                                let _ = stdin.write_all(input.as_bytes());
                            }
                            let Ok(out) = child.wait_with_output() else {
                                return;
                            };
                            let code = out.status.code().unwrap_or(-1);
                            let said = if rewake && code == 2 {
                                let text = String::from_utf8_lossy(&out.stderr);
                                format!("REWAKE[{event}]:{}", text.lines().next().unwrap_or(""))
                            } else {
                                format!("ASYNC[{event}]:{code}")
                            };
                            // Logged only: the screen's writer is held by the frames' player.
                            if let Some(log) = std::env::var_os("AGORA_FAKE_HOOK_LOG") {
                                if let Ok(mut f) = std::fs::OpenOptions::new()
                                    .create(true)
                                    .append(true)
                                    .open(log)
                                {
                                    let _ = writeln!(f, "{said}");
                                }
                            }
                        });
                    continue;
                }
                let mut runner = std::process::Command::new("sh");
                if frame.nested_hook {
                    runner.args(["-c", "sh -c \"$1\"; :", "nested-hook", command]);
                } else {
                    runner.args(["-c", command]);
                }
                let child = runner
                    .stdin(std::process::Stdio::piped())
                    .stdout(std::process::Stdio::piped())
                    .spawn();
                if let Ok(mut child) = child {
                    let mut stdin =
                        serde_json::json!({"session_id": "fake-session", "hook_event_name": event});
                    if event == "SessionStart" {
                        stdin["cwd"] = serde_json::json!(std::env::current_dir().ok());
                    }
                    // ADR-0175 (t-6330): the frame's own fields, such as `stop_hook_active`.
                    if let Some(serde_json::Value::Object(more)) = frame
                        .hook_input
                        .as_deref()
                        .and_then(|t| serde_json::from_str(t).ok())
                    {
                        for (k, v) in more {
                            stdin[k] = v;
                        }
                    }
                    if let Some(mut input) = child.stdin.take() {
                        let _ = input.write_all(stdin.to_string().as_bytes());
                    }
                    // As Claude Code reads a hook's output: drawn, and with `AGORA_FAKE_HOOK_LOG` set added to that file as a line,
                    // so a test sees what the hook said.
                    if let Ok(out) = child.wait_with_output() {
                        let text = String::from_utf8_lossy(&out.stdout);
                        let line = text.lines().next().unwrap_or("");
                        let said = if codex_hooks.is_empty() {
                            format!("HOOK[{event}]:{line}")
                        } else {
                            format!("HOOK[{event}]:{}:{line}", out.status.code().unwrap_or(-1))
                        };
                        print!("{said}\r\n");
                        let _ = io::stdout().flush();
                        if let Some(log) = std::env::var_os("AGORA_FAKE_HOOK_LOG") {
                            if let Ok(mut f) = std::fs::OpenOptions::new()
                                .create(true)
                                .append(true)
                                .open(log)
                            {
                                let _ = writeln!(f, "{said}");
                            }
                        }
                    }
                }
            }
        }
    };
    match play(
        &script,
        &mut io::stdout().lock(),
        std::thread::sleep,
        report,
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("agora-fake-agent: {e}");
            ExitCode::from(1)
        }
    }
}

/// ADR-0118 Amendment D: a line of input is a turn. Like Claude Code, the probe writes its conversation only then, under the id it runs
/// under (`--session-id <id>`: a first launch's, or the new id of a forked resume), in `$FAKE_SESSION_STORE/projects/x/<id>.jsonl`
/// (the account folder a kind's `[accounts] config_dir_env` names). Without the variable or an id it writes nothing.
fn probe_turn() {
    let Some(store) = std::env::var_os("FAKE_SESSION_STORE") else {
        return;
    };
    let args: Vec<String> = std::env::args().collect();
    let Some(id) = args
        .windows(2)
        .rev()
        .find(|w| w[0] == "--session-id")
        .map(|w| w[1].clone())
        .filter(|id| id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
    else {
        return;
    };
    let dir = std::path::Path::new(&store).join("projects").join("x");
    let line =
        serde_json::json!({"type": "user", "sessionId": id, "cwd": std::env::current_dir().ok()});
    let _ = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(dir.join(format!("{id}.jsonl")), format!("{line}\n")));
}

/// The answer line the node gave to one report line (see `--send-report`); `None` when there was no socket, token or answer.
fn send_report(line: &str) -> Option<String> {
    use std::io::{BufRead, BufReader};
    let socket = std::env::var_os("AGORA_AGENT_SOCKET")?;
    let token = std::env::var("AGORA_REPORT_TOKEN").ok()?;
    let mut stream = agora_platform::local_connect(std::path::Path::new(&socket)).ok()?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .ok()?;
    stream
        .write_all(format!("{}\n", line.replace("@TOKEN@", &token)).as_bytes())
        .ok()?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).ok()?;
    (!answer.is_empty()).then_some(answer)
}

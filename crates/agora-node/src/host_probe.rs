//! ADR-0190 decision 1 (slice 1): asking a kind's program whether it can act as a host, and choosing host mode or the screen.
//!
//! The probe runs the kind's own program with its manifest's fixed `[host] probe` arguments: no shell, the node's environment less the
//! agent variables, at most [`PROBE_WAIT`] and [`MAX_PROBE_OUTPUT`] of output, never confined (it is the tool's own `--version`). Its
//! JSON answer must hold an integer at `version_path` and a list of integers at `versions_path`; anything else is "not a host". The
//! answer is kept in memory per program file and asked again when the file changes (path, size, modification time).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use agora_adapters::manifest::HostSpec;

/// The highest host protocol version this node speaks with a kind that does not turn answers on: ADR-0190 is version 1, its
/// Amendment A version 2 (the provider, model and effort a run reports, [`crate::host_values`], and `route_changed`).
pub const HOST_PROTOCOL: u32 = 2;
/// ADR-0190 Amendment C decision 1: the highest version the node speaks with a kind whose manifest sets `[host] answers = true`:
/// version 3, whose approval prompts are answered from the window over the prompt's own connection ([`crate::host_ask`]).
pub const HOST_PROTOCOL_ANSWERS: u32 = 3;

/// ADR-0190 Amendment C decision 1: the highest version the node speaks with the kind of `spec`. Turning version 3 on is a manifest
/// change, never a node upgrade alone.
pub fn ceiling(spec: &HostSpec) -> u32 {
    if spec.answers() {
        HOST_PROTOCOL_ANSWERS
    } else {
        HOST_PROTOCOL
    }
}
/// How long the probe may take.
pub const PROBE_WAIT: Duration = Duration::from_secs(3);
/// The most output the probe may write; more is "not a host".
pub const MAX_PROBE_OUTPUT: usize = 64 * 1024;

/// Why a kind runs on its screen rules and the typed wake instead of in host mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotHost {
    /// The program was not found.
    Missing,
    /// The probe could not start, failed, or did not end in time.
    Failed,
    /// It wrote more than [`MAX_PROBE_OUTPUT`].
    TooLong,
    /// Its answer is not a JSON object.
    NotJson,
    /// The answer has no integer at `version_path` or no list of integers at `versions_path`.
    NoVersion,
    /// None of the tool's versions is from `min` up to the kind's [`ceiling`].
    NoCommonVersion,
}

impl NotHost {
    /// The word `agora doctor` shows.
    pub fn word(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Failed => "failed",
            Self::TooLong => "too_long",
            Self::NotJson => "not_json",
            Self::NoVersion => "no_version",
            Self::NoCommonVersion => "no_common_version",
        }
    }
}

/// What the node does with a kind that has `[host]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Host mode, speaking `protocol` (`AGORA_HOST_PROTOCOL`); `reported` is the tool's own host protocol version.
    Host {
        reported: u64,
        protocol: u32,
        standby: bool,
    },
    /// Screen rules and the typed wake; `reported` when the tool said a version at all.
    Screen { reported: Option<u64>, why: NotHost },
}

/// The value at a dotted path (`hostProtocol.version`) of a JSON object.
fn at<'a>(value: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    path.split('.').try_fold(value, |v, key| v.get(key))
}

/// ADR-0190 decisions 1 and 8: the choice for a probe's output (`Err` when it did not answer). Host mode needs a JSON object with an
/// integer at `version_path` and a list of integers at `versions_path` holding a version from `min` up to the kind's [`ceiling`]
/// ([`HOST_PROTOCOL`], or [`HOST_PROTOCOL_ANSWERS`] with `answers = true`); the highest such version is the one spoken.
pub fn choose(spec: &HostSpec, answer: Result<&[u8], NotHost>) -> Choice {
    let screen = |reported, why| Choice::Screen { reported, why };
    let bytes = match answer {
        Ok(bytes) => bytes,
        Err(why) => return screen(None, why),
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return screen(None, NotHost::NotJson);
    };
    if !value.is_object() {
        return screen(None, NotHost::NotJson);
    }
    let reported = at(&value, &spec.version_path).and_then(serde_json::Value::as_u64);
    let versions: Option<Vec<u64>> = at(&value, &spec.versions_path)
        .and_then(serde_json::Value::as_array)
        .and_then(|list| list.iter().map(serde_json::Value::as_u64).collect());
    let (Some(version), Some(versions)) = (reported, versions) else {
        return screen(reported, NotHost::NoVersion);
    };
    let spoken = versions
        .iter()
        .filter_map(|v| u32::try_from(*v).ok())
        .filter(|v| (spec.min..=ceiling(spec)).contains(v))
        .max();
    match spoken {
        Some(protocol) => Choice::Host {
            reported: version,
            protocol,
            standby: spec
                .features_path
                .as_deref()
                .and_then(|path| at(&value, path))
                .and_then(serde_json::Value::as_array)
                .is_some_and(|words| {
                    words.len() <= 16
                        && words
                            .iter()
                            .all(|word| word.as_str().is_some_and(|s| s.len() <= 32))
                        && words.iter().any(|word| word == "standby")
                }),
        },
        None => screen(Some(version), NotHost::NoCommonVersion),
    }
}

/// Runs the probe: `program` with `spec.probe`, no shell, from the system's temporary folder, the node's environment less every
/// `AGORA_` variable (the agent variables, ADR-0118), within [`PROBE_WAIT`] and [`MAX_PROBE_OUTPUT`].
pub fn probe(program: &Path, spec: &HostSpec) -> Result<Vec<u8>, NotHost> {
    let mut cmd = std::process::Command::new(program);
    cmd.args(&spec.probe)
        .current_dir(std::env::temp_dir())
        .env_clear();
    for (name, value) in std::env::vars_os() {
        let agora = name
            .to_str()
            .and_then(|n| n.get(..6))
            .is_some_and(|p| p.eq_ignore_ascii_case("AGORA_"));
        if !agora {
            cmd.env(name, value);
        }
    }
    let (status, out) = crate::doctor::output_within(cmd, PROBE_WAIT, MAX_PROBE_OUTPUT + 1)
        .map_err(|_| NotHost::Failed)?;
    if !status.success() {
        return Err(NotHost::Failed);
    }
    if out.len() > MAX_PROBE_OUTPUT {
        return Err(NotHost::TooLong);
    }
    Ok(out)
}

/// What a program file is now: its size and modification time (a change of either asks again).
fn stamp(program: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::metadata(program).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

// The same probe can be interpreted through different manifest paths or minimum versions.
type Key = (PathBuf, HostSpec);
type Kept = HashMap<Key, ((u64, SystemTime), Choice)>;

/// The probes' answers, kept per program file and host specification while the file is unchanged, and the probes running now.
#[derive(Default)]
pub struct Probes {
    kept: Mutex<Kept>,
    running: Mutex<HashSet<Key>>,
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Probes {
    /// The kept choice for `program` while its file is unchanged, without waiting: `None` when there is none yet (no probe ran for
    /// this file, or one is still running), so a caller that holds a lock (the supervisor's launch) never runs the probe itself.
    /// A program that is not there is [`NotHost::Missing`].
    pub fn cached(&self, program: &Path, spec: &HostSpec) -> Option<Choice> {
        let Some(now) = stamp(program) else {
            return Some(Choice::Screen {
                reported: None,
                why: NotHost::Missing,
            });
        };
        let key = (program.to_path_buf(), spec.clone());
        locked(&self.kept)
            .get(&key)
            .filter(|(at, _)| *at == now)
            .map(|(_, choice)| *choice)
    }

    /// The choice for `program` under `spec`: the kept one while the file is unchanged, else a new probe's, run on this thread (at
    /// most [`PROBE_WAIT`]). For a caller that may wait, such as `agora doctor`.
    pub fn choice(&self, program: &Path, spec: &HostSpec) -> Choice {
        if let Some(choice) = self.cached(program, spec) {
            return choice;
        }
        self.run(program, spec)
    }

    /// Starts the probe for `program` on a thread of its own when no answer is kept for its file and none is running for it (no
    /// second probe of one program at a time); the answer goes where [`Self::cached`] finds it.
    pub fn warm(self: &std::sync::Arc<Self>, program: &Path, spec: &HostSpec) {
        if self.cached(program, spec).is_some() {
            return;
        }
        let key = (program.to_path_buf(), spec.clone());
        if !locked(&self.running).insert(key.clone()) {
            return;
        }
        let (probes, program, spec, mine) = (
            self.clone(),
            program.to_path_buf(),
            spec.clone(),
            key.clone(),
        );
        let started = std::thread::Builder::new()
            .name("agora-host-probe".into())
            .spawn(move || {
                probes.run(&program, &spec);
                locked(&probes.running).remove(&mine);
            });
        if started.is_err() {
            locked(&self.running).remove(&key);
        }
    }

    /// Runs the probe and keeps its choice under the file's stamp taken before it ran (a file changed meanwhile is asked again).
    fn run(&self, program: &Path, spec: &HostSpec) -> Choice {
        let Some(before) = stamp(program) else {
            return Choice::Screen {
                reported: None,
                why: NotHost::Missing,
            };
        };
        let answer = probe(program, spec);
        let choice = choose(spec, answer.as_deref().map_err(|why| *why));
        locked(&self.kept).insert((program.to_path_buf(), spec.clone()), (before, choice));
        choice
    }
}

/// `agora doctor`'s `host-protocol` line for each kind with `[host]` (detail: the kind; `$mode` `host` or `screen`, `$version` the
/// tool's reported version or empty, `$protocol` the version spoken, `$why` the reason word for the screen). The program is found as
/// the node finds it (installed by Agora, the `PATH`, then the kind's install folders); a kind the owner's registry policy turned off
/// is never probed (ADR-0190, Security).
pub fn doctor_checks(
    manifests_dir: &Path,
    home: &Path,
    registry_policy: &crate::manifests::RegistryPolicy,
    node_paths: &[PathBuf],
) -> Vec<crate::doctor::Check> {
    let (loaded, _) = crate::manifests::load(manifests_dir);
    let probes = Probes::default();
    let mut out = Vec::new();
    for l in loaded {
        let Some(spec) = l.manifest.host.as_ref() else {
            continue;
        };
        if l.source == crate::manifests::Source::Registry
            && registry_policy.refusal(&l.manifest.kind).is_some()
        {
            continue;
        }
        let program = crate::manifests::program(&l.manifest).unwrap_or_default();
        let found = (!program.is_empty())
            .then(|| {
                crate::doctor::locate_with(
                    home,
                    program,
                    &crate::manifests::install_dirs(&l.manifest, node_paths),
                )
            })
            .flatten();
        let choice = match found {
            Some(found) => probes.choice(found.path(), spec),
            None => Choice::Screen {
                reported: None,
                why: NotHost::Missing,
            },
        };
        out.push(check_of(&l.manifest.kind, choice));
    }
    out
}

/// The doctor line for one kind's choice.
fn check_of(kind: &str, choice: Choice) -> crate::doctor::Check {
    let standby = matches!(choice, Choice::Host { standby: true, .. });
    let (mode, version, protocol, why) = match choice {
        Choice::Host {
            reported, protocol, ..
        } => ("host", reported.to_string(), protocol.to_string(), ""),
        Choice::Screen { reported, why } => (
            "screen",
            reported.map(|v| v.to_string()).unwrap_or_default(),
            String::new(),
            why.word(),
        ),
    };
    crate::doctor::Check {
        id: "host-protocol",
        status: crate::doctor::Status::Ok,
        detail: kind.to_string(),
        args: vec![
            ("mode", mode.to_string()),
            ("version", version),
            ("protocol", protocol),
            ("why", why.to_string()),
            ("standby", standby.to_string()),
        ],
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn spec(min: u32) -> HostSpec {
        HostSpec {
            args: vec!["--from-agora".into()],
            probe: vec!["--version".into(), "--json".into()],
            version_path: "hostProtocol.version".into(),
            versions_path: "hostProtocol.agoraVersions".into(),
            features_path: None,
            min,
            answers: None,
        }
    }

    /// ADR-0190 Amendment C decision 1: version 3 only for a kind whose manifest sets `answers = true`; any other kind's ceiling stays
    /// 2, whatever the tool lists. Within the ceiling the highest common version is spoken, as decision 8 says.
    #[test]
    fn version_3_only_for_a_kind_that_turns_answers_on() {
        let host = |reported, protocol| Choice::Host {
            reported,
            protocol,
            standby: false,
        };
        let answering = HostSpec {
            answers: Some(true),
            ..spec(1)
        };
        let off = HostSpec {
            answers: Some(false),
            ..spec(1)
        };
        let all = br#"{"hostProtocol":{"version":1,"agoraVersions":[1,2,3]}}"#;
        assert_eq!(choose(&answering, Ok(all)), host(1, 3));
        assert_eq!(choose(&spec(1), Ok(all)), host(1, 2));
        assert_eq!(choose(&off, Ok(all)), host(1, 2));
        // A tool that lists only [1, 2]: 2, answers or not.
        let old = br#"{"hostProtocol":{"version":1,"agoraVersions":[1,2]}}"#;
        assert_eq!(choose(&answering, Ok(old)), host(1, 2));
        // One that speaks only 3: hosted only by a kind that turns answers on.
        let only3 = br#"{"hostProtocol":{"version":1,"agoraVersions":[3]}}"#;
        assert_eq!(choose(&answering, Ok(only3)), host(1, 3));
        assert_eq!(
            choose(&spec(1), Ok(only3)),
            Choice::Screen {
                reported: Some(1),
                why: NotHost::NoCommonVersion
            }
        );
        // Nothing above 3 is ever spoken.
        let four = br#"{"hostProtocol":{"version":1,"agoraVersions":[1,2,3,4]}}"#;
        assert_eq!(choose(&answering, Ok(four)), host(1, 3));
        assert_eq!((ceiling(&answering), ceiling(&off)), (3, 2));
    }

    #[test]
    fn standby_requires_the_exact_word_in_a_valid_feature_list() {
        use serde_json::json;
        let mut spec = spec(1);
        let probe = |spec: &HostSpec, words| {
            let answer = json!({"hostProtocol":{"version":1,"agoraVersions":[1,2]}, "optional":{"words":words}});
            let Choice::Host { standby, .. } = choose(spec, Ok(answer.to_string().as_bytes()))
            else {
                panic!("optional features must not change host negotiation")
            };
            standby
        };
        assert!(!probe(&spec, json!(["standby"])));
        spec.features_path = Some("optional.words".into());
        assert!(probe(&spec, json!(["unknown", "standby", "a".repeat(32)])));
        assert!(probe(&spec, json!(vec!["standby"; 16])));
        for invalid in [
            json!(null),
            json!("standby"),
            json!(["Standby", "standby ", "standby.turn"]),
            json!(["standby", false]),
            json!(["standby", "é".repeat(17)]),
            json!(vec!["standby"; 17]),
        ] {
            assert!(!probe(&spec, invalid));
        }
    }

    /// ADR-0190 decisions 1 and 8: what each probe answer means.
    #[test]
    fn the_probe_answer_chooses_host_mode_or_the_screen() {
        let choose = |text: &str| choose(&spec(1), Ok(text.as_bytes()));
        let host = |reported, protocol| Choice::Host {
            reported,
            protocol,
            standby: false,
        };
        let screen = |reported, why| Choice::Screen { reported, why };
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":1,"agoraVersions":[1,2]}}"#),
            host(1, 2)
        );
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":3,"agoraVersions":[1]}}"#),
            host(3, 1)
        );
        // Amendment A: version 2 alone is spoken too; a version above this node's is not.
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":2,"agoraVersions":[2]}}"#),
            host(2, 2)
        );
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":2,"agoraVersions":[1,2,3]}}"#),
            host(2, 2)
        );
        // A tool that speaks only versions above this node's: the screen.
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":3,"agoraVersions":[3]}}"#),
            screen(Some(3), NotHost::NoCommonVersion)
        );
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":0,"agoraVersions":[0]}}"#),
            screen(Some(0), NotHost::NoCommonVersion)
        );
        // An older tool, or an answer without the parts.
        assert_eq!(
            choose(r#"{"name":"wstack","version":"0.9"}"#),
            screen(None, NotHost::NoVersion)
        );
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":1}}"#),
            screen(Some(1), NotHost::NoVersion)
        );
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":"1","agoraVersions":[1]}}"#),
            screen(None, NotHost::NoVersion)
        );
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":1,"agoraVersions":[1,"2"]}}"#),
            screen(Some(1), NotHost::NoVersion)
        );
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":1,"agoraVersions":[-1, 1]}}"#),
            screen(Some(1), NotHost::NoVersion)
        );
        // A number past u32 is no version this node speaks; past u64, or a fraction, is no integer at all.
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":1,"agoraVersions":[4294967297]}}"#),
            screen(Some(1), NotHost::NoCommonVersion)
        );
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":1,"agoraVersions":[18446744073709551616]}}"#),
            screen(Some(1), NotHost::NoVersion)
        );
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":18446744073709551616,"agoraVersions":[1]}}"#),
            screen(None, NotHost::NoVersion)
        );
        assert_eq!(
            choose(r#"{"hostProtocol":{"version":1,"agoraVersions":[1.0]}}"#),
            screen(Some(1), NotHost::NoVersion)
        );
        assert_eq!(choose("wstack 1.0"), screen(None, NotHost::NotJson));
        assert_eq!(choose("[1]"), screen(None, NotHost::NotJson));
        assert_eq!(
            super::choose(&spec(1), Err(NotHost::TooLong)),
            screen(None, NotHost::TooLong)
        );
        // `min` above what the node speaks: never host mode.
        assert_eq!(
            super::choose(
                &spec(3),
                Ok(br#"{"hostProtocol":{"version":3,"agoraVersions":[1,2,3]}}"#)
            ),
            screen(Some(3), NotHost::NoCommonVersion)
        );
    }

    /// ADR-0190 decision 1: the probe is bounded (time, output, exit status), runs without the agent variables, and is asked again
    /// only when the program file changes.
    #[cfg(unix)]
    #[test]
    fn the_probe_is_bounded_kept_and_asked_again_when_the_program_changes() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("agora-host-probe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("tool");
        let calls = dir.join("calls");
        let write = |body: &str| {
            // Another file each time, renamed into place: a program being written is never run (ETXTBSY).
            let tmp = dir.join("tool.new");
            std::fs::write(
                &tmp,
                format!("#!/bin/sh\nprintf x >> '{}'\n{body}\n", calls.display()),
            )
            .unwrap();
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o700)).unwrap();
            std::fs::rename(&tmp, &program).unwrap();
        };
        let probes = Probes::default();
        let ran = || std::fs::read_to_string(&calls).unwrap_or_default().len();

        write(r#"printf '{"hostProtocol":{"version":1,"agoraVersions":[1,2]}}\n'"#);
        let host = Choice::Host {
            reported: 1,
            protocol: 2,
            standby: false,
        };
        assert_eq!(probes.choice(&program, &spec(1)), host);
        assert_eq!(probes.choice(&program, &spec(1)), host);
        assert_eq!(ran(), 1, "kept while the file is unchanged");

        let mut other = spec(1);
        other.features_path = Some("hostProtocol.features".into());
        assert_eq!(probes.cached(&program, &other), None);

        // Changed (another size): asked again.
        write(r#"printf '{"name":"older-tool"}\n'"#);
        assert_eq!(
            probes.choice(&program, &spec(1)),
            Choice::Screen {
                reported: None,
                why: NotHost::NoVersion
            }
        );
        assert_eq!(ran(), 2);

        // No agent variable reaches it.
        write(
            r#"if env | grep -q '^AGORA_'; then exit 3; fi; printf '{"hostProtocol":{"version":1,"agoraVersions":[1]}}\n'"#,
        );
        assert!(probe(&program, &spec(1)).is_ok());

        let not_host = |body: &str| {
            write(body);
            probe(&program, &spec(1)).unwrap_err()
        };
        assert_eq!(not_host("exit 1"), NotHost::Failed);
        // A good answer from a run that then fails is no answer; noise on its error output changes nothing.
        assert_eq!(
            not_host(r#"printf '{"hostProtocol":{"version":1,"agoraVersions":[1]}}\n'; exit 2"#),
            NotHost::Failed
        );
        write(r#"echo noise >&2; printf '{"hostProtocol":{"version":1,"agoraVersions":[1]}}\n'"#);
        assert!(probe(&program, &spec(1)).is_ok());
        assert_eq!(
            not_host("head -c 70000 /dev/zero | tr '\\0' x"),
            NotHost::TooLong
        );
        let started = std::time::Instant::now();
        assert_eq!(not_host("sleep 30"), NotHost::Failed);
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(
            Probes::default().choice(&dir.join("missing"), &spec(1)),
            Choice::Screen {
                reported: None,
                why: NotHost::Missing
            }
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// agent-248's launch: `cached` never waits (nothing before a probe ran, the answer after); `warm` runs one probe of a program at a
    /// time on its own thread, and none while an answer is kept.
    #[cfg(unix)]
    #[test]
    fn a_warmed_probe_is_found_without_waiting_and_runs_once() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("agora-host-warm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (program, calls) = (dir.join("tool"), dir.join("calls"));
        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\nprintf x >> '{}'\nsleep 0.3\nprintf '{{\"hostProtocol\":{{\"version\":1,\"agoraVersions\":[1]}}}}\\n'\n",
                calls.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let probes = std::sync::Arc::new(Probes::default());
        assert_eq!(probes.cached(&program, &spec(1)), None);
        probes.warm(&program, &spec(1));
        probes.warm(&program, &spec(1));
        assert_eq!(probes.cached(&program, &spec(1)), None, "still running");
        let start = std::time::Instant::now();
        while probes.cached(&program, &spec(1)).is_none() {
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(20));
        }
        let host = Choice::Host {
            reported: 1,
            protocol: 1,
            standby: false,
        };
        assert_eq!(probes.cached(&program, &spec(1)), Some(host));
        probes.warm(&program, &spec(1));
        assert_eq!(probes.choice(&program, &spec(1)), host);
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(std::fs::read_to_string(&calls).unwrap(), "x", "one probe");
        assert_eq!(
            probes.cached(&dir.join("missing"), &spec(1)),
            Some(Choice::Screen {
                reported: None,
                why: NotHost::Missing
            })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR-0190 slice 6: the shipped WrongStack kind's `[host]` against WrongStack 1.8.16's own answer to the probe (`wstack --version
    /// --json`, saved as it printed it): hosted, speaking version 1 (the tool lists 1 and 2; this node speaks 1).
    #[test]
    fn the_shipped_wrongstack_kind_is_hosted_by_its_1_8_16_answer() {
        let manifest = agora_adapters::manifest::Manifest::parse(include_str!(
            "../../../manifests/agents/wrongstack.toml"
        ))
        .unwrap();
        let spec = manifest.host.unwrap();
        assert_eq!(spec.args, ["--from-agora"]);
        assert_eq!(spec.features_path.as_deref(), Some("hostProtocol.features"));
        let answer =
            include_bytes!("../../../manifests/agents/fixtures/wrongstack/host_probe_1_8_16.json");
        assert_eq!(
            choose(&spec, Ok(answer)),
            Choice::Host {
                reported: 1,
                protocol: 2,
                standby: false,
            }
        );
    }

    /// t-10413: the shipped WrongStack kind's launch settings are the ones WrongStack 1.8.16 itself lists in its probe answer
    /// (`hostProtocol.launch.settings`): the same flag for provider, model and effort, and exactly its effort levels.
    #[test]
    fn the_shipped_wrongstack_settings_are_the_ones_its_1_8_16_answer_lists() {
        let manifest = agora_adapters::manifest::Manifest::parse(include_str!(
            "../../../manifests/agents/wrongstack.toml"
        ))
        .unwrap();
        let answer: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../manifests/agents/fixtures/wrongstack/host_probe_1_8_16.json"
        ))
        .unwrap();
        let listed = &answer["hostProtocol"]["launch"]["settings"];
        for id in ["provider", "model", "effort"] {
            let setting = manifest
                .launch
                .setting
                .iter()
                .find(|s| s.id == id)
                .unwrap_or_else(|| panic!("{id}"));
            assert_eq!(
                setting.args,
                [listed[id]["flag"].as_str().unwrap(), "{value}"],
                "{id}"
            );
            assert_eq!(listed[id]["appliesOnResume"], true, "{id}");
        }
        let effort = manifest
            .launch
            .setting
            .iter()
            .find(|s| s.id == "effort")
            .unwrap();
        let levels: Vec<&str> = listed["effort"]["values"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(effort.values, levels);
        assert!(manifest.sessions.as_ref().is_some_and(|s| s.launch_args));
    }

    #[test]
    fn the_doctor_line_says_the_mode_the_version_and_why() {
        let capable = check_of(
            "fake",
            Choice::Host {
                reported: 2,
                protocol: 2,
                standby: true,
            },
        );
        assert!(capable.args.contains(&("standby", "true".to_string())));
        let c = check_of(
            "wrongstack",
            Choice::Host {
                reported: 1,
                protocol: 1,
                standby: false,
            },
        );
        assert_eq!((c.id, c.detail.as_str()), ("host-protocol", "wrongstack"));
        assert_eq!(
            c.args,
            [
                ("mode", "host".to_string()),
                ("version", "1".to_string()),
                ("protocol", "1".to_string()),
                ("why", String::new()),
                ("standby", "false".to_string()),
            ]
        );
        let c = check_of(
            "wrongstack",
            Choice::Screen {
                reported: None,
                why: NotHost::NoVersion,
            },
        );
        assert_eq!(c.args[0], ("mode", "screen".to_string()));
        assert_eq!(c.args[3], ("why", "no_version".to_string()));
    }
}

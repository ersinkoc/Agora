//! `agora node reset-buffer` (t-10727, decisions.md 2026-12-13 item 16 (a), t-6727): a machine whose update the hub refused as
//! divergent (`agora doctor`'s `hub-event-refused`: the hub holds another update with that number) has no way out by itself; every try
//! is refused again. The owner, on that machine, sets its event buffer aside (kept under the data folder for a support look, never
//! deleted) and the node starts over: on its next link it numbers on from the hub's next number and states what it runs now
//! (ADR-0054, ADR-0055). Only while the local service is stopped, and only in that refused state. Local files only: it talks to no
//! node and no hub.

use std::path::PathBuf;
use std::process::ExitCode;

use agora_i18n::key;
use agora_node::link_state::{LinkState, EVENT_REFUSED};

use crate::{home, Opts, Say};

fn data_dir(o: &Opts) -> PathBuf {
    o.data.clone().unwrap_or_else(|| home().join("data"))
}

pub(crate) fn reset_buffer(say: &Say, o: &Opts) -> ExitCode {
    let data = data_dir(o);
    // The buffer is the running node's open file: never touched while a node holds this data folder.
    let lock =
        match agora_platform::open_lock_private(&data.join(agora_node::daemon::HOME_LOCK_FILE)) {
            Ok(file) => file,
            Err(_) => {
                say.err(
                    key!("cli-reset-buffer-failed"),
                    &[("dir", data.display().to_string().into())],
                );
                return ExitCode::from(1);
            }
        };
    match agora_node::daemon::try_lock_data(&lock) {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            say.err(key!("cli-reset-buffer-node-running"), &[]);
            return ExitCode::from(1);
        }
        Err(std::fs::TryLockError::Error(_)) => {
            say.err(
                key!("cli-reset-buffer-failed"),
                &[("dir", data.display().to_string().into())],
            );
            return ExitCode::from(1);
        }
    }
    // Only the state it is for (decision 16 (a)): what `agora doctor` shows as `hub-event-refused`.
    let refused = match LinkState::read(&data) {
        Some(LinkState::Down { code, param }) if code == EVENT_REFUSED => param,
        _ => {
            say.err(key!("cli-reset-buffer-not-refused"), &[]);
            return ExitCode::from(1);
        }
    };
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let aside = match agora_node::event_buffer::set_aside_refused(&data.join("events"), secs) {
        Ok(path) => path,
        Err(_) => {
            say.err(
                key!("cli-reset-buffer-failed"),
                &[("dir", data.display().to_string().into())],
            );
            return ExitCode::from(1);
        }
    };
    LinkState::clear(&data);
    say.out(
        key!("cli-reset-buffer-done"),
        &[
            ("seq", refused.into()),
            ("path", aside.display().to_string().into()),
        ],
    );
    drop(lock);
    ExitCode::SUCCESS
}

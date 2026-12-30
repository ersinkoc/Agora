//! Node daemon: supervises terminals and agents, serves files and git, enforces leases, buffers events while the hub is unreachable.
#![cfg_attr(not(test), deny(clippy::print_stderr))]

#[cfg(test)]
#[path = "../../agora-fake-agent/support/child_output.rs"]
mod child_output;

/// A stop request or an early operating-system shutdown notice has reached the node.
pub(crate) fn stop_or_shutdown() -> bool {
    agora_platform::stop_requested() || agora_platform::os_shutdown_coming()
}

/// One line for the log (the supervisor points this process's error output at the role's log file). Never panics: `eprintln!` does
/// when the write fails, and a full disk then killed the thread that wrote it (the hub link, 2026-11-27: it stopped redialling for
/// good). A line that cannot be written is dropped.
#[macro_export]
macro_rules! log_line {
    ($($arg:tt)*) => {
        ::agora_platform::log_line(::std::format_args!($($arg)*))
    };
}

pub mod accounts;
pub mod activity;
pub mod agent_installs;
pub mod agent_namespaces;
pub mod agent_resources;
mod agent_socket;
mod agent_versions;
pub mod approvals;
mod attachments;
pub mod browser_notice;
pub mod cert_renew;
pub mod chat;
mod chat_images;
pub mod clones;
pub mod coalesce;
pub mod codex_probe;
pub mod control;
pub mod control_token;
pub mod credentials;
pub mod daemon;
pub mod device_trust;
pub mod doctor;
pub mod event_buffer;
pub mod files;
pub mod flow_checks;
mod folder_asked;
mod folder_look;
mod folder_place;
pub mod git;
pub mod git_rest;
pub mod gitconfig;
mod github;
pub mod grants;
mod handoff_store;
pub mod held_watch;
pub mod history;
pub mod holder;
pub mod holder_link;
pub mod holder_note;
pub mod hook_ask;
pub mod hook_mail;
pub mod host_ask;
pub mod host_events;
pub mod host_notice;
pub mod host_probe;
pub mod host_values;
pub mod hub_find;
pub mod hub_notify;
pub mod hub_record;
mod if_there;
mod inbox_kept;
mod inbox_store;
pub mod job_queue;
pub mod jobs;
pub mod keeper_end;
pub mod kept;
mod kept_prompts;
pub mod last_reply;
pub mod launch_options;
pub mod lease_renewal;
pub mod ledger;
pub mod limits;
pub mod link_renewal;
pub mod link_state;
pub mod login_identity;
pub mod login_service;
mod lost_mail;
pub mod machine;
mod machine_confinement;
pub mod mail_resume;
pub mod manifests;
pub mod mesh_notice;
pub mod mesh_server;
pub mod mesh_standby;
pub mod moved_sessions;
pub mod notice_box;
mod nudge;
pub mod open_url;
pub mod pairing_client;
mod parked_helpers;
pub mod pause;
pub mod pause_run;
pub mod preview;
pub mod preview_notice;
pub mod preview_relay;
pub mod quota_command;
pub mod quota_groups;
pub mod quota_routes;
pub mod reach_feed;
pub mod release;
pub mod remote_access;
pub mod remote_proxy;
pub mod root_step;
pub mod runner_folders;
pub mod sandbox;
pub mod self_updates;
pub mod session_files;
pub(crate) mod session_head;
pub mod session_list;
pub mod shared_items;
pub mod sign_ins;
pub mod spawn;
pub mod spawn_record;
pub mod standby_ready;
pub mod start_grants;
pub mod steady_clock;
pub mod supervisor;
pub mod task_dispatch;
pub mod terminal;
pub mod terminal_chat;
pub mod terminal_modes;
pub mod tool_calls;
pub mod transcript;
pub mod typing;
pub mod unasked;
pub mod unread_feed;
pub mod unread_keys;
mod until;
pub mod updates;
pub mod uplink;
pub mod uplink_client;
mod uplink_disk;
pub mod usage_files;
pub mod usage_merge;
pub mod usage_quota;
pub(crate) mod wake;
pub mod wake_turn;
pub mod workspaces;

pub mod directory;

/// Ask the node's local Git watcher to check early. Returns false when the operator's opt-in is off.
pub fn signal_local_post_commit(data: &std::path::Path) -> std::io::Result<bool> {
    github::post_commit::signal(data)
}

/// ADR-0143 (F2 of agent-113's review): forgets one GitHub action attempt whose outcome this node could not learn, for
/// `agora node github forget` while the node is stopped. `Ok(false)`: no such unknown attempt in `data`.
pub fn forget_github_attempt(
    data: &std::path::Path,
    action: &[u8],
) -> Result<bool, agora_protocol::Error> {
    github::actions::forget_unknown(data, action)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stderr)]
mod log_line_tests {
    /// The maintainer's blackview (2026-11-27): the disk filled, `eprintln!("hub link: …")` failed on the full log file and panicked,
    /// and the hub link's thread died with it, so the node never reconnected after the disk was freed. A log line that cannot be
    /// written is now dropped. Checked in a child process whose error output is `/dev/full` (every write fails with ENOSPC); the same
    /// child with `eprintln!` shows the panic the test guards against.
    #[test]
    fn a_log_line_never_panics_when_the_log_cannot_be_written() {
        const MODE: &str = "AGORA_LOG_LINE_CHILD";
        match std::env::var(MODE).as_deref() {
            Ok("log_line") => {
                let e = "Uplink(Io(\"No space left on device\"))";
                crate::log_line!("hub link: {e}");
                return;
            }
            Ok("eprintln") => {
                let e = "Uplink(Io(\"No space left on device\"))";
                eprintln!("hub link: {e}");
                return;
            }
            _ => {}
        }
        let full = std::path::Path::new("/dev/full");
        if !full.exists() {
            return;
        }
        let run = |mode: &str| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "log_line_tests::a_log_line_never_panics_when_the_log_cannot_be_written",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(MODE, mode)
                .stdout(std::process::Stdio::null())
                .stderr(std::fs::OpenOptions::new().write(true).open(full).unwrap())
                .status()
                .unwrap()
        };
        assert!(
            run("log_line").success(),
            "log_line! panicked on a full log"
        );
        assert!(
            !run("eprintln").success(),
            "the guard no longer sees eprintln!'s panic"
        );
    }
}

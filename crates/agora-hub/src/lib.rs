//! The hub: identity, routing, event store, approvals (docs/architecture.md).
#![cfg_attr(not(test), deny(clippy::print_stderr))]

/// One line for the log (the supervisor points this process's error output at the role's log file). Never panics: `eprintln!` does
/// when the write fails, and a full disk then killed the thread that wrote it (the hub link, 2026-11-27: it stopped redialling for
/// good). A line that cannot be written is dropped.
#[macro_export]
macro_rules! log_line {
    ($($arg:tt)*) => {{
        use ::std::io::Write as _;
        let _ = ::std::writeln!(::std::io::stderr(), $($arg)*);
    }};
}

pub mod audit;
pub mod audit_chain;
pub mod board;
mod board_recover;
pub mod ca;
pub mod deliver;
pub mod devices;
pub mod discovery;
pub mod dispatch;
pub mod dispatch_ref;
pub mod enroll;
pub mod forgets;
mod github;
mod handoff;
pub mod helpers;
pub mod hub;
pub mod hub_record;
pub mod late_decisions;
pub mod leaf;
pub mod metrics;
pub mod metrics_token;
pub mod names;
pub mod notifier;
pub mod notify;
pub mod opening;
pub mod pairing;
pub mod pairing_net;
pub mod passkey;
pub mod password;
pub mod plugin_catalog;
pub mod plugin_package;
pub mod plugins;
pub mod preview_gate;
pub mod preview_net;
pub mod project_names;
pub mod project_notice;
mod project_quota;
pub mod projection;
pub mod proxy;
// ADR-0156 slice 2 (t-2870): read by the project view and the route advice (t-2155), which are not built yet.
#[allow(dead_code)]
mod quota_view;
mod quota_words;
// ADR-0156 slice 2 (t-2155): the hub's tick that sends them comes with the schema step.
#[allow(dead_code)]
mod quota_notices;
pub mod releases;
pub mod replica;
// ADR-0156 slice 2 (t-2155): read by the route advice command and mesh tool, which come with the schema step.
#[allow(dead_code)]
mod route_advice;
pub mod router;
pub mod scope;
pub mod server;
pub mod session;
pub mod shares;
pub mod signin;
pub mod ssh;
pub mod ssh_install;
pub mod standby;
pub mod standby_client;
pub mod standby_copy;
/// ADR-0019 Amendment A: the SSHSIG check moved to `agora-protocol` (the node uses it for releases); the hub keeps its path.
pub use agora_protocol::sshsig;
pub mod store;
mod task_anchor;
mod task_notice;
pub mod task_pickup;
pub mod theme_catalog;
pub mod tls;
pub mod transport;
pub mod usage;
pub mod user_settings;
pub mod users;
pub mod web;

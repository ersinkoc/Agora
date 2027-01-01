//! Secondary terminal client for SSH-only use.

pub mod account;
pub mod activity;
pub mod alerts;
pub mod app;
pub mod backend;
pub mod board;
pub mod board_settings;
pub mod cert_lapse;
pub mod chat;
pub mod client;
pub mod clip;
pub mod device;
pub mod files;
pub mod grants;
pub mod helper;
pub mod input;
pub mod keys;
pub mod launch;
pub mod layout;
pub mod live;
pub mod machine_colour;
/// ADR-0196 (t-11453): an agent's open offered in the footer.
pub mod offered;
pub mod pair;
pub mod pane;
pub mod panels;
pub mod passthrough;
pub mod picker;
pub mod preview;
pub mod render;
pub mod review;
pub mod role;
pub mod sessions;
pub mod split;
pub mod suggested;
pub mod termio;
pub mod theme;
pub mod tool;
pub mod traffic;
pub mod usage;
pub mod workspaces;

/// Only the hub's explicit mark proves the command never left.
pub fn not_relayed(e: &agora_protocol::v1::ErrorInfo) -> bool {
    use agora_protocol::v1::param_value::Value;
    e.code == "node.offline"
        && matches!(e.params.get("relayed").and_then(|v| v.value.as_ref()), Some(Value::Str(s)) if s == "false")
}

/// The reply can be lost after a change took effect. Check not_relayed first when parameters are available.
/// Matches the window's UNCERTAIN plus the terminal client's transport errors.
pub fn outcome_uncertain(code: &str) -> bool {
    matches!(
        code,
        "node.offline"
            | "node.timeout"
            | "hub.unreachable"
            | "client.unreachable"
            | "hub.timeout"
            | "agent.input_unknown"
            | "adapter.no_answer"
            | "adapter.crashed"
            | "mesh.unavailable"
    )
}

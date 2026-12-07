//! Generates Rust types from `schema/agora/v1/*.proto` without `protoc`.

use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Read at run time: `env!` would bake in the folder this script was compiled in, and a build folder shared by two checkouts (or a
    // deleted worktree) would then read, and watch, the wrong `schema/`.
    let schema = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?).join("../../schema");
    let mut protos: Vec<PathBuf> = Vec::new();
    for entry in std::fs::read_dir(schema.join("agora/v1"))? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "proto") {
            protos.push(path);
        }
    }
    protos.sort();
    println!("cargo:rerun-if-changed={}", schema.display());
    let fds = protox::compile(&protos, [&schema])?;
    // Keep the descriptor set so tests (and later tools) can reflect over messages.
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR")?);
    std::fs::write(
        out.join("agora_descriptor.bin"),
        prost::Message::encode_to_vec(&fds),
    )?;
    // A plan result carries the whole install action (ADR-0142, 18 fields): boxed, so it does not make every `CommandOk` (and every
    // value holding one) several hundred bytes bigger. Rust only; the wire is the same.
    // ADR-0156 slice 2 (t-2155): so are a project's quota view and a task's route advice (lists of routes and candidates, the holder's
    // plan inline).
    // ADR-0155 slice 2 supplement (t-2128): so is the leader's grant on a team, a team change and a leader's give (a signed grant of 11
    // fields), so `CommandOk.team` and every `CommandRequest` stay as small as they were.
    // t-3205 S11: so is the leader's hand-on (the same grant), on a dispatch and on a checkpoint probe.
    prost_build::Config::new()
        .boxed(".agora.v1.AgentInstallPlanResult.action")
        .boxed(".agora.v1.CommandOk.result.project_quota_view")
        .boxed(".agora.v1.CommandOk.result.task_route_advice")
        .boxed(".agora.v1.ProjectTeam.grant")
        .boxed(".agora.v1.TeamChanged.grant")
        .boxed(".agora.v1.TaskDispatch.leader_give")
        .boxed(".agora.v1.TaskDispatch.leader_transfer")
        .boxed(".agora.v1.TaskCheckpointProbe.leader_transfer")
        .compile_fds(fds)?;
    Ok(())
}

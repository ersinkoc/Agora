// The shell's commands, each with its own permission (`allow-<command>`), so a capability names exactly the ones a page may call:
// the shell's own screen all of them but the hub page's commands, the hub's page only those commands (`capabilities/`, ADR-0048 Amendments A,
// B and C); `window_frame` is granted at run time, on Windows only, to the current tunnel's page (Amendment E).
const COMMANDS: &[&str] = &[
    "ca_fingerprint",
    "discover_hub_certificate",
    "saved",
    "asked",
    "connect",
    "forget",
    "use_locale",
    "notify_agents",
    "open_hub_in_browser",
    "page_zoom",
    "app_release",
    "window_frame",
    "open_flow_settings",
    "preview_mirror_open",
    "preview_mirror_close",
    "flow_settings_form",
    "save_flow_settings",
];

// A failure is returned, so cargo reports it as the build script's error (t-5869: no `expect`).
fn main() -> Result<(), Box<dyn std::error::Error>> {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )?;
    Ok(())
}

// The shell's commands, each with its own permission (`allow-<command>`), so a capability names exactly the ones a page may call:
// the shell's own screen all of them but the hub page's three, the hub's page those three only (`capabilities/`, ADR-0048 Amendments A,
// B and C); `window_frame` is granted at run time, on Windows only, to the current tunnel's page (Amendment E).
const COMMANDS: &[&str] = &[
    "ca_fingerprint",
    "saved",
    "asked",
    "connect",
    "forget",
    "use_locale",
    "notify_agents",
    "open_hub_in_browser",
    "page_zoom",
    "window_frame",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("the desktop shell's build script failed");
}

// The shell's commands, each with its own permission (`allow-<command>`), so a capability names exactly the ones a page may call:
// the shell's own screen all of them but the hub page's commands, the hub's page only those commands (`capabilities/`, ADR-0048 Amendments A,
// B and C); `window_frame` is granted at run time, on Windows only, to the current tunnel's page (Amendment E).
const COMMANDS: &[&str] = &[
    "ca_fingerprint",
    "discover_hub_certificate",
    "saved",
    "asked",
    "connect_words",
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
    "read_dropped_image",
    "read_clipboard_image",
    "flow_settings_form",
    "save_flow_settings",
];

// A failure is returned, so cargo reports it as the build script's error (t-5869: no `expect`).
fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The connect screen wears the window's font (ADR-0024 Amendment B K1, t-11056): the two Inter subsets and their OFL notice are
    // vendored once, in apps/web/src/design/fonts, and copied into the shell's own screen folder at build time, so the repository
    // carries no second copy (ui/fonts/ is gitignored). A font change re-copies them.
    println!("cargo:rerun-if-changed=../../web/src/design/fonts");
    let fonts = std::path::Path::new("../../web/src/design/fonts");
    let dest = std::path::Path::new("../ui/fonts");
    std::fs::create_dir_all(dest)?;
    for name in ["inter-latin.woff2", "inter-latin-ext.woff2", "OFL.txt"] {
        std::fs::copy(fonts.join(name), dest.join(name))?;
    }
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )?;
    Ok(())
}

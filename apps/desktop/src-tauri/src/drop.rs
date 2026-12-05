//! A file dropped on the window (the maintainer's choice, 2026-12-04: option (a) of `docs/design/file-drop.md`). Pure, so it is tested
//! on every system; `main.rs` takes the native drop and calls into the hub's page.
//!
//! The shell hands the page what it alone knows: the dropped paths, the drop point in the webview's own (logical) pixels with the
//! webview's logical width, and which machine this one is on the window's hub: the node this user runs here, when it is joined to the
//! same hub (its `link/ca.pem` is the CA the window pinned). The page finds the pane under the point and pastes the quoted paths only
//! into a pane of that machine (`apps/web/src/net/desktopDrop.ts`); a pane on another machine gets a note, and nothing is sent.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// Most paths one drop hands the page; a drop of more names only these (a whole folder's contents is still one line to read).
pub const MAX_PATHS: usize = 64;

/// What the page is given for one drop (`window.__agoraDrop`).
#[derive(Serialize, Debug, PartialEq)]
pub struct Dropped<'a> {
    pub paths: Vec<&'a str>,
    /// Paths that are not text (not UTF-8) or over [`MAX_PATHS`]: left out, and the page says so instead of pasting part of the drop.
    pub left_out: usize,
    /// The drop point and the webview's width, in its logical pixels (the page scales them to its CSS pixels, which its zoom changes).
    pub x: f64,
    pub y: f64,
    pub width: f64,
    /// This machine's node id on the window's hub, when the node here is joined to it.
    pub local: Option<String>,
    /// Windows quotes paths its own way (`desktopDrop.ts`).
    pub windows: bool,
}

/// The node's home, by the same rule as `agora` (`crates/agora/src/main.rs`, `home`): `$AGORA_HOME`, else `.agora` in the user's home.
/// An app started from the Dock, the Start menu or a desktop file has no `AGORA_HOME`, so it finds the default one.
pub fn agora_home(var: impl Fn(&str) -> Option<OsString>) -> PathBuf {
    if let Some(h) = var("AGORA_HOME").filter(|h| !h.is_empty()) {
        return PathBuf::from(h);
    }
    var("HOME").or_else(|| var("USERPROFILE")).map_or_else(
        || PathBuf::from(".agora"),
        |h| PathBuf::from(h).join(".agora"),
    )
}

/// This machine's node id on the hub the window pinned: the node's `link/node-id`, when its `link/ca.pem` is that same CA (compared by
/// fingerprint, so line endings and spacing do not matter). A node joined to another hub, or none, gives `None`: then no pane is this
/// machine's, and a drop pastes nothing. Read only; the link's lock is not taken, as nothing is written.
pub fn local_node(home: &Path, pinned_ca: &str) -> Option<String> {
    let link = home.join("link");
    let ca = std::fs::read_to_string(link.join("ca.pem")).ok()?;
    let same = agora_desktop_tunnel::fingerprint(&ca).ok()?
        == agora_desktop_tunnel::fingerprint(pinned_ca).ok()?;
    let id = std::fs::read_to_string(link.join("node-id")).ok()?;
    let id = id.trim();
    (same && !id.is_empty()).then(|| id.to_string())
}

/// The drop point in the webview's logical pixels. The native handler reports it in the webview's logical pixels on macOS (AppKit's
/// points) and Linux (GTK's), and in physical pixels on Windows (client coordinates of a DPI-aware window), though Tauri types it as
/// physical everywhere (wry 0.57 `wkwebview/drag_drop.rs`, `webkitgtk/drag_drop.rs`, `webview2/drag_drop.rs`).
pub fn logical_point(x: f64, y: f64, scale: f64, physical: bool) -> (f64, f64) {
    let s = if physical && scale > 0.0 { scale } else { 1.0 };
    (x / s, y / s)
}

/// Whether the shell keeps Tauri's native drag-and-drop handler on for the window, on the system `platform` names
/// (`agora_platform::platform_key`). Off on Windows (t-2849): there WebView2's native handler stops HTML5 drag and drop in the page, so
/// a pane could not be moved by dragging it (measured on WHITE, 2026-12-05: the page got `dragstart` and `dragend` and nothing between).
/// A file dropped on the Windows app then reaches the page as an HTML5 drop with no path, so the path paste is off there
/// (`docs/design/file-drop.md`). On elsewhere, and when the system is not known.
pub fn native_drop(platform: Option<&str>) -> bool {
    !platform.is_some_and(|p| p.starts_with("windows-"))
}

impl<'a> Dropped<'a> {
    pub fn new(
        paths: &'a [PathBuf],
        (x, y): (f64, f64),
        width: f64,
        local: Option<String>,
        windows: bool,
    ) -> Self {
        let text: Vec<&str> = paths
            .iter()
            .filter_map(|p| p.to_str())
            .take(MAX_PATHS)
            .collect();
        Self {
            left_out: paths.len() - text.len(),
            paths: text,
            x,
            y,
            width,
            local,
            windows,
        }
    }

    /// The call into the page. The value is JSON, which is a JavaScript expression: names with quotes, backslashes or line breaks stay
    /// data. A page without the function (an older hub) ignores the drop.
    pub fn script(&self) -> Option<String> {
        let json = serde_json::to_string(self).ok()?;
        Some(format!(
            "typeof window.__agoraDrop === 'function' && window.__agoraDrop({json});"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // `fingerprint` reads the PEM's bytes only, so two short bodies stand for two hubs' CAs.
    const CA: &str =
        "-----BEGIN CERTIFICATE-----\nAQIDBAUGBwgJCgsMDQ4PEA==\n-----END CERTIFICATE-----\n";
    const OTHER_CA: &str =
        "-----BEGIN CERTIFICATE-----\nEA8ODQwLCgkIBwYFBAMCAQ==\n-----END CERTIFICATE-----\n";

    /// A node home with a `link` folder holding what is given, removed when dropped.
    struct Home(PathBuf);
    impl std::ops::Deref for Home {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn home(ca: Option<&str>, id: Option<&str>) -> Home {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = Home(std::env::temp_dir().join(format!("agora-drop-{}-{n}", std::process::id())));
        std::fs::create_dir_all(dir.join("link")).unwrap();
        if let Some(ca) = ca {
            std::fs::write(dir.join("link").join("ca.pem"), ca).unwrap();
        }
        if let Some(id) = id {
            std::fs::write(dir.join("link").join("node-id"), id).unwrap();
        }
        dir
    }

    /// t-2849: the native handler is off on Windows only, and the window's config leaves the choice to the shell (no `dragDropEnabled`
    /// in `tauri.conf.json`, which would hide the switch in `main.rs`).
    #[test]
    fn the_native_drop_handler_is_off_on_windows_only() {
        assert!(!native_drop(Some("windows-x86_64")));
        assert!(!native_drop(Some("windows-aarch64")));
        assert!(native_drop(Some("linux-x86_64")));
        assert!(native_drop(Some("darwin-aarch64")));
        assert!(native_drop(None));
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let windows = conf["app"]["windows"].as_array().unwrap();
        assert!(!windows.is_empty());
        assert!(windows.iter().all(|w| w.get("dragDropEnabled").is_none()));
    }

    #[test]
    fn the_home_follows_agora_s_own_rule() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| OsString::from(v))
            }
        };
        assert_eq!(
            agora_home(env(&[("AGORA_HOME", "/x/h"), ("HOME", "/u")])),
            PathBuf::from("/x/h")
        );
        assert_eq!(
            agora_home(env(&[("AGORA_HOME", ""), ("HOME", "/u")])),
            PathBuf::from("/u/.agora")
        );
        assert_eq!(
            agora_home(env(&[("USERPROFILE", "C:/Users/p")])),
            PathBuf::from("C:/Users/p/.agora")
        );
        assert_eq!(agora_home(env(&[])), PathBuf::from(".agora"));
    }

    #[test]
    fn this_machine_is_the_node_joined_to_the_pinned_hub_only() {
        let joined = home(Some(&CA.replace('\n', "\r\n")), Some("mac\n"));
        assert_eq!(local_node(&joined, CA).as_deref(), Some("mac"));
        let other = home(Some(OTHER_CA), Some("mac"));
        assert_eq!(local_node(&other, CA), None, "a node joined to another hub");
        assert_eq!(local_node(&joined, "not a certificate"), None);
        assert_eq!(local_node(&home(None, Some("mac")), CA), None);
        assert_eq!(local_node(&home(Some(CA), None), CA), None);
        assert_eq!(local_node(&home(Some(CA), Some("  \n")), CA), None);
        assert_eq!(local_node(&home(Some("garbage"), Some("mac")), CA), None);
    }

    #[test]
    fn the_point_is_scaled_only_where_the_handler_reports_physical_pixels() {
        assert_eq!(logical_point(300.0, 200.0, 2.0, false), (300.0, 200.0));
        assert_eq!(logical_point(300.0, 200.0, 2.0, true), (150.0, 100.0));
        assert_eq!(logical_point(300.0, 200.0, 1.5, true), (200.0, 400.0 / 3.0));
        assert_eq!(logical_point(300.0, 200.0, 0.0, true), (300.0, 200.0));
    }

    #[test]
    fn the_page_gets_the_text_paths_and_is_told_how_many_were_left_out() {
        let mut paths = vec![
            PathBuf::from("/Users/p/My File.txt"),
            PathBuf::from("/tmp/a'b\"c\\d\n"),
        ];
        let d = Dropped::new(&paths, (10.0, 20.0), 1200.0, Some("mac".into()), false);
        assert_eq!(d.paths, ["/Users/p/My File.txt", "/tmp/a'b\"c\\d\n"]);
        assert_eq!(d.left_out, 0);
        let s = d.script().unwrap();
        assert!(s.starts_with("typeof window.__agoraDrop === 'function' && window.__agoraDrop({"));
        assert!(
            s.contains(r#""paths":["/Users/p/My File.txt","/tmp/a'b\"c\\d\n"]"#),
            "{s}"
        );
        assert!(
            s.contains(r#""local":"mac""#)
                && s.contains(r#""windows":false"#)
                && s.contains(r#""width":1200.0"#)
        );
        assert!(
            !s.contains('\n'),
            "a line break in a name stays inside the JSON string"
        );
        paths.extend((0..MAX_PATHS).map(|i| PathBuf::from(format!("/f{i}"))));
        let d = Dropped::new(&paths, (0.0, 0.0), 1.0, None, true);
        assert_eq!((d.paths.len(), d.left_out), (MAX_PATHS, 2));
        assert!(d.script().unwrap().contains(r#""local":null"#));
    }
}

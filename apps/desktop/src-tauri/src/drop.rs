//! A file dropped on the window (`docs/design/file-drop.md` and ADR-0048 Amendment J).
//!
//! The shell hands the page what it alone knows: the dropped paths, the drop point in the webview's own (logical) pixels with the
//! webview's logical width, and which machine this one is on the window's hub: the node this user runs here, when it is joined to the
//! same hub (its `link/ca.pem` is the CA the window pinned). The page finds the pane under the point and pastes the quoted paths only
//! into a pane of that machine (`apps/web/src/net/desktopDrop.ts`). An attachment-capable remote pane can claim the matching native
//! drop slots once and receive the supported image bytes.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

/// Most paths one drop hands the page; a drop of more names only these (a whole folder's contents is still one line to read).
pub const MAX_PATHS: usize = 64;
// Image count and file size follow ADR-0199.
const MAX_IMAGES: usize = 6;
const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
const IMAGE_DROP_TTL: Duration = Duration::from_secs(10);

pub const NOT_DROPPED: &str = "drop.not_dropped";
pub const UNREADABLE: &str = "drop.unreadable";
pub const NOT_IMAGE: &str = "drop.not_image";
pub const TOO_LARGE: &str = "drop.too_large";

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
    /// The latest native drop, for the current page's one-use image claims.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_id: Option<String>,
}

#[derive(Default)]
pub struct ImageDrops(Mutex<DropState>);

#[derive(Default)]
struct DropState {
    generation: u64,
    latest: Option<ImageDrop>,
}

struct ImageDrop {
    port: u16,
    expires: Instant,
    paths: Vec<Option<PathBuf>>,
}

impl DropState {
    fn current(&mut self, port: u16, id: u64, now: Instant) -> Option<&mut ImageDrop> {
        if self.latest.as_ref().is_some_and(|drop| now >= drop.expires) {
            self.latest = None;
        }
        self.latest
            .as_mut()
            .filter(|drop| id == self.generation && port == drop.port)
    }
}

impl ImageDrops {
    /// Only the shell's native drop handler calls this. Store the original paths in page order, and skip image slots entirely if a
    /// path cannot be represented in the page's list.
    pub fn register(&self, port: u16, paths: &[PathBuf], now: Instant) -> Option<String> {
        let mut state = self.0.lock().ok()?;
        state.latest = None;
        if paths.is_empty()
            || paths.len() > MAX_IMAGES
            || paths.iter().any(|p| p.to_str().is_none())
        {
            return None;
        }
        state.generation = state.generation.checked_add(1)?;
        state.latest = Some(ImageDrop {
            port,
            expires: now + IMAGE_DROP_TTL,
            paths: paths.iter().cloned().map(Some).collect(),
        });
        Some(state.generation.to_string())
    }

    pub fn clear(&self) {
        if let Ok(mut state) = self.0.lock() {
            state.latest = None;
        }
    }

    pub fn claim(&self, port: u16, id: u64, index: usize, now: Instant) -> Option<PathBuf> {
        let mut state = self.0.lock().ok()?;
        state.current(port, id, now)?.paths.get_mut(index)?.take()
    }

    pub fn is_current(&self, port: u16, id: u64, now: Instant) -> bool {
        self.0
            .lock()
            .is_ok_and(|mut state| state.current(port, id, now).is_some())
    }
}

/// Open from an absolute local path, rejecting links along the walk with the platform's descriptor-relative open.
fn open_image(path: &Path) -> Result<std::fs::File, &'static str> {
    if !path.is_absolute()
        || matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        )
    {
        return Err(UNREADABLE);
    }
    let root = path.ancestors().last().ok_or(UNREADABLE)?;
    let relative = path.strip_prefix(root).map_err(|_| UNREADABLE)?;
    agora_platform::open_read_beneath_no_follow(root, relative).map_err(|_| UNREADABLE)
}

fn is_image_header(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\xff\xd8\xff")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
}

pub fn read_image(path: &Path) -> Result<Vec<u8>, &'static str> {
    let mut file = open_image(path)?;
    let metadata = file.metadata().map_err(|_| UNREADABLE)?;
    if !metadata.is_file() {
        return Err(UNREADABLE);
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(12)
        .read_to_end(&mut bytes)
        .map_err(|_| UNREADABLE)?;
    if !is_image_header(&bytes) {
        return Err(NOT_IMAGE);
    }
    if metadata.len() > MAX_IMAGE_BYTES {
        return Err(TOO_LARGE);
    }
    file.take(MAX_IMAGE_BYTES + 1 - bytes.len() as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| UNREADABLE)?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err(TOO_LARGE);
    }
    Ok(bytes)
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
            drop_id: None,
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

    /// t-3078: the native drop handler is on for every system, Windows too (panes move by pointer events, which it does not stop; it
    /// stopped the HTML5 dragging they used, t-2849): neither `tauri.conf.json` nor `main.rs` turns it off.
    #[test]
    fn the_native_drop_handler_is_on_everywhere() {
        let main = include_str!("main.rs");
        assert!(
            !main.contains("drag_drop_enabled ="),
            "main.rs must not switch the handler"
        );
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

    #[test]
    fn image_slots_are_single_use_and_belong_to_one_recent_drop_and_tunnel() {
        let slot = ImageDrops::default();
        let now = Instant::now();
        let paths = [PathBuf::from("first"), PathBuf::from("second")];
        assert_eq!(slot.claim(4100, 1, 0, now), None);
        let id = slot.register(4100, &paths, now).unwrap().parse().unwrap();
        assert_eq!(slot.claim(4101, id, 0, now), None);
        assert_eq!(slot.claim(4100, id, 2, now), None);
        assert_eq!(slot.claim(4100, id, 0, now), Some(paths[0].clone()));
        assert_eq!(slot.claim(4100, id, 0, now), None);
        assert!(slot.is_current(4100, id, now));
        let next = slot.register(4100, &paths, now).unwrap().parse().unwrap();
        assert_eq!(slot.claim(4100, id, 1, now), None);
        assert_eq!(slot.claim(4100, next, 1, now), Some(paths[1].clone()));
        assert_eq!(slot.claim(4100, next, 0, now + IMAGE_DROP_TTL), None);
        assert!(!slot.is_current(4100, next, now + IMAGE_DROP_TTL));
    }

    #[test]
    fn a_navigation_or_over_count_drop_clears_the_slots() {
        let slots = ImageDrops::default();
        let now = Instant::now();
        let paths = vec![PathBuf::from("file"); MAX_IMAGES + 1];
        let valid = &paths[..MAX_IMAGES];
        let first = slots.register(4100, valid, now).unwrap().parse().unwrap();
        slots.clear();
        assert_eq!(slots.claim(4100, first, 0, now), None);
        let next = slots.register(4100, valid, now).unwrap().parse().unwrap();
        assert_eq!(slots.register(4100, &paths, now), None);
        assert_eq!(slots.claim(4100, next, 0, now), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_name_the_page_cannot_represent_never_claims_an_image_slot() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        let paths = [PathBuf::from(OsStr::from_bytes(b"image\xff"))];
        let slots = ImageDrops::default();
        let now = Instant::now();
        assert_eq!(slots.register(4100, &paths, now), None);
        assert_eq!(slots.claim(4100, 1, 0, now), None);
    }

    #[test]
    fn only_supported_image_headers_are_returned_regardless_of_name() {
        let home = home(None, None);
        // The system temp folder may itself be aliased (macOS /var).
        let path = home.canonicalize().unwrap().join("extensionless");
        for bytes in [
            &b"\x89PNG\r\n\x1a\n"[..],
            b"\xff\xd8\xff",
            b"GIF87a",
            b"GIF89a",
            b"RIFF\x00\x00\x00\x00WEBP",
        ] {
            std::fs::write(&path, bytes).unwrap();
            assert_eq!(read_image(&path).unwrap(), bytes);
        }
        let text = path.with_extension("png");
        std::fs::write(&text, b"<svg></svg>").unwrap();
        assert_eq!(read_image(&text), Err(NOT_IMAGE));
        assert_eq!(read_image(&home.canonicalize().unwrap()), Err(UNREADABLE));
    }

    #[test]
    fn image_size_cap_includes_the_last_allowed_byte() {
        let home = home(None, None);
        let path = home.canonicalize().unwrap().join("image");
        std::fs::write(&path, b"\x89PNG\r\n\x1a\n").unwrap();
        let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_len(MAX_IMAGE_BYTES).unwrap();
        assert_eq!(read_image(&path).unwrap().len() as u64, MAX_IMAGE_BYTES);
        file.set_len(MAX_IMAGE_BYTES + 1).unwrap();
        assert_eq!(read_image(&path), Err(TOO_LARGE));
    }

    #[cfg(unix)]
    #[test]
    fn special_files_and_links_are_refused() {
        let home = home(None, None);
        let root = home.canonicalize().unwrap();
        let path = root.join("image");
        std::fs::write(&path, b"GIF89a").unwrap();
        let link = root.join("image-link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert_eq!(read_image(&link), Err(UNREADABLE));
        let alias = root.join("alias");
        std::os::unix::fs::symlink(&root, &alias).unwrap();
        assert_eq!(read_image(&alias.join("image")), Err(UNREADABLE));
        let fifo = root.join("fifo");
        assert!(std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());
        assert_eq!(read_image(&fifo), Err(UNREADABLE));
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_on_the_way_to_an_image_is_refused() {
        use std::os::windows::process::CommandExt;

        let home = home(None, None);
        let root = home.canonicalize().unwrap();
        let real = root.join("real");
        std::fs::create_dir(&real).unwrap();
        let image = real.join("image.png");
        std::fs::write(&image, b"\x89PNG\r\n\x1a\n").unwrap();
        assert_eq!(read_image(&image).unwrap(), b"\x89PNG\r\n\x1a\n");

        let junction = root.join("junction");
        // mklink uses normal drive paths. Pass the paths as data inside fixed quotes, with delayed expansion off.
        let plain = |path: &Path| {
            path.to_str()
                .unwrap()
                .trim_start_matches(r"\\?\")
                .to_owned()
        };
        assert!(std::process::Command::new("cmd")
            .args(["/d", "/v:off", "/c"])
            .raw_arg(r#"mklink /J "%AGORA_DROP_TEST_JUNCTION%" "%AGORA_DROP_TEST_TARGET%""#)
            .env("AGORA_DROP_TEST_JUNCTION", plain(&junction))
            .env("AGORA_DROP_TEST_TARGET", plain(&real))
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap()
            .success());
        assert_eq!(std::fs::read(junction.join("image.png")).unwrap().len(), 8);
        assert_eq!(read_image(&junction.join("image.png")), Err(UNREADABLE));
        assert_eq!(read_image(Path::new(r"\\.\NUL")), Err(UNREADABLE));
    }
}

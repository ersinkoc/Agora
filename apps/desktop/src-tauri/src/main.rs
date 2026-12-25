//! The desktop shell (ADR-0048): a window that remembers one hub, carries its connections through a loopback tunnel that trusts only
//! the CA the user confirmed, and shows the hub's own page. The shell's commands are for its own local screen (`capabilities/default.json`);
//! the hub's page, loaded from `http://127.0.0.1:<port>/`, is a remote origin and may call only scoped commands, including `notify_agents`, which asks for a
//! notification the shell words itself (`hub_page_grant`, ADR-0048 Amendment A, `notify.rs`), `open_hub_in_browser`,
//! which opens the remembered hub's own address in the person's browser, where previews open (ADR-0048 Amendment B), and `page_zoom`,
//! one of the View menu's zoom steps for the keys a native accelerator cannot carry (ADR-0048 Amendment C, `zoom.rs`). On a Mac the
//! page may also drag and zoom its own window from its drag area, under the title bar drawn over it (ADR-0048 Amendment D, `titlebar.rs`).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod busy;
mod clip;
mod connectlog;
mod drop;
mod flow_policy;
mod ground;
mod menu;
mod nav;
mod notify;
mod place;
mod saved;
mod titlebar;
mod winframe;
mod zoom;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use agora_desktop_tunnel::{
    check, discover_ca, fingerprint, mirror, open, DiscoveryError, Mirror, MirrorError, Tunnel,
    TunnelError, MAX_MIRRORS,
};
use serde::{Deserialize, Serialize};
use tauri::menu::{
    AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu, HELP_SUBMENU_ID, WINDOW_SUBMENU_ID,
};
use tauri::{Manager, Runtime, State, Url};
use tauri_plugin_notification::NotificationExt;

/// What the shell remembers: the hub, the CA the user confirmed, and the loopback port, which stays the same so the page's storage
/// (its sign-in and device key live per origin, and the port is part of the origin) survives a restart.
#[derive(Serialize, Deserialize, Clone)]
struct Saved {
    hub: String,
    ca_pem: String,
    port: u16,
}

impl Saved {
    /// A fallback port is this run's origin only; the next start must retry the origin holding the original sign-in and device key.
    fn for_connection(
        hub: String,
        ca_pem: String,
        preferred_port: Option<u16>,
        actual_port: u16,
    ) -> Self {
        Self {
            hub,
            ca_pem,
            port: preferred_port
                .filter(|port| *port != 0)
                .unwrap_or(actual_port),
        }
    }
}

#[derive(Default)]
struct Tunnels(Mutex<Option<Tunnel>>);

/// ADR-0194: the loopback mirrors of the previews the window has open, at most [`MAX_MIRRORS`]. They belong to the current tunnel's hub:
/// a new connection or forgetting the hub closes them all, and so does dropping one.
#[derive(Default)]
struct Mirrors(Mutex<Vec<Mirror>>);

impl Mirrors {
    fn clear(&self) {
        if let Ok(mut m) = self.0.lock() {
            m.clear();
        }
    }

    /// The ports the window may show as frames (`nav::mirror_page`).
    fn ports(&self) -> Vec<u16> {
        self.0
            .lock()
            .map(|m| m.iter().map(|m| m.local.port()).collect())
            .unwrap_or_default()
    }
}

/// The language the notification is written in: the shell's own screen reports the system's at start (`use_locale`); before
/// that, the environment's.
struct Locale(Mutex<String>);

/// Whether the hub's page opens in safe mode (ADR-0114 decision 4: no plugins, the built-in theme): set by `--safe` at start or by
/// the menu's "Open in Safe Mode" on the connect screen, and then kept for this run.
struct SafeStart(AtomicBool);

#[derive(Default)]
struct PageZoom(Mutex<zoom::Level>);

/// The tunnels' ports whose page has been granted its commands this run (`hub_page_grant`) and, on a Mac or Windows, its window's
/// (`titlebar::grant`, `winframe::grant`; ADR-0048 Amendments D and E).
#[derive(Default)]
struct FrameGrants(Mutex<Vec<u16>>);

/// The hub page's shell commands: notification, browser, zoom, app release, opening a separate local flow confirmation, and a preview's
/// loopback mirror (ADR-0194), and an image from the latest native drop (ADR-0048 Amendment J).
/// Each command checks the page is the current tunnel's.
const HUB_PAGE_COMMANDS: [&str; 8] = [
    "allow-notify-agents",
    "allow-open-hub-in-browser",
    "allow-page-zoom",
    "allow-app-release",
    "allow-open-flow-settings",
    "allow-preview-mirror-open",
    "allow-preview-mirror-close",
    "allow-read-dropped-image",
];

/// The grant of those commands to the page of the tunnel on `port`, made when the tunnel opens (t-4727; it was a capability file for
/// `http://127.0.0.1:*`): the main window, the tunnel's page only (`nav::page_pattern`), so neither another port nor a plugin's frame
/// from the same origin, never local.
fn hub_page_grant(port: u16) -> tauri::ipc::CapabilityBuilder {
    HUB_PAGE_COMMANDS.iter().fold(
        tauri::ipc::CapabilityBuilder::new(format!("hub-page-{port}"))
            .local(false)
            .window("main")
            .remote(nav::page_pattern(port)),
        |c, p| c.permission(*p),
    )
}

/// ADR-0204: and one image from the clipboard after the person pressed the image key, on Linux only, where the webview gives a page none.
const CLIPBOARD_COMMAND: &str = "allow-read-clipboard-image";

/// The grant of [`CLIPBOARD_COMMAND`], for the same page as [`hub_page_grant`].
fn clipboard_grant(port: u16) -> tauri::ipc::CapabilityBuilder {
    tauri::ipc::CapabilityBuilder::new(format!("hub-page-clipboard-{port}"))
        .local(false)
        .window("main")
        .remote(nav::page_pattern(port))
        .permission(CLIPBOARD_COMMAND)
}

fn on_linux() -> bool {
    agora_platform::platform_key().is_some_and(|p| p.starts_with("linux-"))
}

/// The menu items' ids.
const SAFE_ITEM: &str = "open-safe-mode";
const SETTINGS_ITEM: &str = "open-settings";
const CLOSE_PANE_ITEM: &str = "close-pane";
const REOPEN_TAB_ITEM: &str = "reopen-tab";
const CLOSE_WINDOW_ITEM: &str = "close-window";
const MANUAL_ITEM: &str = "open-manual";
const RELEASE_NOTES_ITEM: &str = "open-release-notes";

/// The hub page's Settings (`apps/web/src/net/paletteExtras.ts`, `isSettingsHash`).
const SETTINGS_ROUTE: &str = "#/device";

/// The app's notifications: what waits for the next one (`notify::Gate`), and the agent each shown one opens when clicked.
#[derive(Default)]
struct Notices {
    gate: Mutex<notify::Gate>,
    clicks: Mutex<notify::Clicks>,
}

/// ADR-0048 Amendment F: what `agora desktop` asked for on the app's command line, `--hub HOST:PORT --ca PATH`: the connect screen
/// shows it filled in when no hub is saved, and the person presses Connect (nothing connects by itself, and a saved hub is never
/// replaced by it). `ca_pem` is the file's text only for a regular file of at most [`ASKED_CA_MAX`] bytes holding a certificate;
/// otherwise `problem` says why it was left out (`ca-file`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Asked {
    hub: String,
    ca_pem: Option<String>,
    problem: Option<&'static str>,
}

/// The largest CA file the app reads for [`Asked`]: a CA certificate is a few kilobytes.
const ASKED_CA_MAX: u64 = 64 * 1024;

/// [`Asked`] from the arguments the app was started with (its own name first, skipped): `None` without a `--hub`, or with one that is
/// not a plain address (empty, too long, or with spaces).
fn asked_from<I, S>(args: I) -> Option<Asked>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut it = args.into_iter().skip(1);
    let (mut hub, mut ca) = (None, None);
    while let Some(a) = it.next() {
        match a.as_ref().to_str() {
            Some("--hub") => hub = it.next().map(|v| v.as_ref().to_owned()),
            Some("--ca") => ca = it.next().map(|v| PathBuf::from(v.as_ref())),
            _ => {}
        }
    }
    let hub = hub?.into_string().ok()?;
    if hub.is_empty() || hub.len() > 255 || hub.chars().any(char::is_whitespace) {
        return None;
    }
    let read = |path: &PathBuf| -> Option<String> {
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() || meta.len() > ASKED_CA_MAX {
            return None;
        }
        // Read no further than the bound whatever the size said (F2042: a file that says 0 bytes, such as /proc/kallsyms, holds
        // megabytes); one byte past it tells a file that is too large.
        let mut pem = String::new();
        std::io::Read::read_to_string(
            &mut std::io::Read::take(std::fs::File::open(path).ok()?, ASKED_CA_MAX + 1),
            &mut pem,
        )
        .ok()?;
        if pem.len() as u64 > ASKED_CA_MAX {
            return None;
        }
        fingerprint(&pem).ok().map(|_| pem)
    };
    let ca_pem = ca.as_ref().and_then(read);
    let problem = ca_pem.is_none().then_some("ca-file");
    Some(Asked {
        hub,
        ca_pem,
        problem,
    })
}

struct AskedStart(Option<Asked>);

/// `--safe` among the arguments the app was started with (the program's own name, first, is skipped). Anything else, such as the
/// `-psn_…` argument an old macOS adds, is ignored.
fn safe_flag<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    args.into_iter().skip(1).any(|a| a.as_ref() == "--safe")
}

/// The same address with `safe` in its query, as the hub's page does it (`apps/web/src/plugins/safe.ts`): the path, the rest of the
/// query and the route after `#` are kept, and an address that already has `safe` is left as it is.
fn safe_url(mut url: Url) -> Url {
    if !url.query_pairs().any(|(k, _)| k == "safe") {
        url.query_pairs_mut().append_key_only("safe");
    }
    url
}

/// The shell's own words in a language: `locales/<lang>/desktop.ftl` on top of the shared catalog, English for anything missing.
fn words(tag: &str) -> agora_i18n::catalog::Catalog {
    let mut c = agora_i18n::catalog::Catalog::for_locale(tag);
    c.add_source(include_str!("../../../../locales/en/desktop.ftl"));
    if agora_i18n::catalog::primary_language(tag) == "tr" {
        c.add_source(include_str!("../../../../locales/tr/desktop.ftl"));
    }
    c
}

/// A menu's word, with the app's name as `$app`.
fn menu_word(tag: &str, id: &str, app: &str) -> String {
    let args = [("app", agora_i18n::catalog::Arg::Str(app.to_string()))];
    words(tag)
        .render(id, &args)
        .unwrap_or_else(|| id.to_string())
}

/// t-4394: the app could not start, most often because its window's web view was refused (`busy`). The person is told in the system's
/// own message box where there is one, rather than by a panic no one sees; the error itself goes to standard error.
///
/// The error's own text goes only to standard error, a diagnostic for whoever started the app from a terminal; the person reads the
/// localized message (t-5869).
fn cannot_start(app: &str, error: &str) -> ! {
    eprintln!("{error}");
    let id = if busy::in_use(error) {
        "desktop-start-busy"
    } else {
        "desktop-start-failed"
    };
    let text = menu_word(&agora_i18n::catalog::locale_from_env(), id, app);
    agora_platform::show_error_message(app, &text);
    std::process::exit(1)
}

/// The arguments to start the app again with: these, with `--safe` added unless it is there.
fn with_safe(mut args: Vec<std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    if !safe_flag(&args) {
        args.push("--safe".into());
    }
    args
}

/// "Open in Safe Mode" in the app's menu. The menu is the system's own, drawn and run by the app's process, while the hub's page
/// runs in the webview's web process; so it still answers when a plugin keeps the page busy for good (in WebKit a plugin's frame
/// runs on the page's own thread, threat model T63), when the page's own safe-mode key and menus cannot.
///
/// The page is not asked to go anywhere: a web process whose thread never comes back never loads another address either
/// (WebKitGTK 2.52: the load is handed to the busy process and nothing happens), and a new window beside it leaves that process
/// running, a core busy, even after the app has quit. So the shell starts itself again with `--safe` and quits: the hub opens
/// again in safe mode (at its start page), and WebKit ends the busy web process about 10 s after the app that owned it is gone. On
/// the connect screen there is no hub page yet: the hub opens in safe mode once connected.
fn open_safe(app: &tauri::AppHandle) {
    app.state::<SafeStart>().0.store(true, Ordering::Relaxed);
    let page = app
        .state::<Tunnels>()
        .0
        .lock()
        .map(|mut t| t.take().is_some())
        .unwrap_or(false);
    if page {
        let mut env = app.env();
        env.args_os = with_safe(env.args_os);
        app.cleanup_before_exit();
        tauri::process::restart(&env);
    }
}

/// The Mac's conventions apply: its menu bar (`menu.rs`), Command shortcuts, and a closed window that hides while the app runs on.
fn on_a_mac() -> bool {
    agora_platform::platform_key().is_some_and(|platform| platform.starts_with("darwin-"))
}

/// The menu bar (`menu.rs`): on a Mac the system's standard menus, with native zoom in View and safe mode in Help. Other systems get
/// none (t-3979): zoom is the page's keys (`page_zoom`), and safe mode is in the window's frame (`add_safe_mode_item`). A language change builds the bar again (`use_locale`): AppKit copies the full-screen item's ⌃⌘F
/// alternate when the bar is set, so renaming the items would leave that copy in the first language (measured).
fn add_app_menu(app: &tauri::AppHandle) -> tauri::Result<()> {
    if !on_a_mac() {
        return Ok(());
    }
    let tag = app
        .state::<Locale>()
        .0
        .lock()
        .map(|l| l.clone())
        .unwrap_or_default();
    let command = on_a_mac();
    let pkg = app.package_info();
    let name = pkg.name.clone();
    let say = |id: &str| menu_word(&tag, id, &name);
    let item = MenuItem::with_id(
        app,
        SAFE_ITEM,
        say("desktop-menu-safe-mode"),
        true,
        menu::safe_mode_accelerator(command),
    )?;
    let settings = MenuItem::with_id(
        app,
        SETTINGS_ITEM,
        say("desktop-menu-settings"),
        true,
        menu::settings_accelerator(command),
    )?;
    let manual = MenuItem::with_id(
        app,
        MANUAL_ITEM,
        say("desktop-menu-manual"),
        true,
        None::<&str>,
    )?;
    let notes = MenuItem::with_id(
        app,
        RELEASE_NOTES_ITEM,
        say("desktop-menu-release-notes"),
        true,
        None::<&str>,
    )?;
    let mut zoom = Vec::new();
    for (id, label) in zoom::ITEMS {
        zoom.push(MenuItem::with_id(
            app,
            id,
            say(label),
            true,
            zoom::accelerator(id, command),
        )?);
    }
    let config = app.config();
    let about = AboutMetadata {
        name: Some(name.clone()),
        version: Some(pkg.version.to_string()),
        copyright: config.bundle.copyright.clone(),
        authors: config.bundle.publisher.clone().map(|p| vec![p]),
        ..Default::default()
    };
    let bar = Menu::new(app)?;
    for (top, entries) in menu::MAC {
        let text = top.word().map_or_else(|| name.clone(), say);
        // The system puts its search field in the menu with `HELP_SUBMENU_ID`, and lists the open windows in the one with
        // `WINDOW_SUBMENU_ID`.
        let sub = match top {
            menu::Top::Window => Submenu::with_id(app, WINDOW_SUBMENU_ID, text, true)?,
            menu::Top::Help => Submenu::with_id(app, HELP_SUBMENU_ID, text, true)?,
            _ => Submenu::new(app, text, true)?,
        };
        for entry in *entries {
            use menu::Entry::*;
            let text = entry.word().map(say);
            let text = text.as_deref();
            let p = match entry {
                Zoom => {
                    for z in &zoom {
                        sub.append(z)?;
                    }
                    continue;
                }
                Manual => {
                    sub.append(&manual)?;
                    continue;
                }
                ReleaseNotes => {
                    sub.append(&notes)?;
                    continue;
                }
                SafeMode => {
                    sub.append(&item)?;
                    continue;
                }
                Settings => {
                    sub.append(&settings)?;
                    continue;
                }
                ClosePane | ReopenTab | CloseWindow => {
                    let id = match entry {
                        ClosePane => CLOSE_PANE_ITEM,
                        ReopenTab => REOPEN_TAB_ITEM,
                        _ => CLOSE_WINDOW_ITEM,
                    };
                    let own = MenuItem::with_id(
                        app,
                        id,
                        text.unwrap_or_default(),
                        true,
                        menu::file_accelerator(*entry),
                    )?;
                    sub.append(&own)?;
                    continue;
                }
                About => PredefinedMenuItem::about(app, text, Some(about.clone()))?,
                Services => PredefinedMenuItem::services(app, text)?,
                Hide => PredefinedMenuItem::hide(app, text)?,
                HideOthers => PredefinedMenuItem::hide_others(app, text)?,
                ShowAll => PredefinedMenuItem::show_all(app, text)?,
                Quit => PredefinedMenuItem::quit(app, text)?,
                Undo => PredefinedMenuItem::undo(app, text)?,
                Redo => PredefinedMenuItem::redo(app, text)?,
                Cut => PredefinedMenuItem::cut(app, text)?,
                Copy => PredefinedMenuItem::copy(app, text)?,
                Paste => PredefinedMenuItem::paste(app, text)?,
                SelectAll => PredefinedMenuItem::select_all(app, text)?,
                FullScreen => PredefinedMenuItem::fullscreen(app, text)?,
                Minimize => PredefinedMenuItem::minimize(app, text)?,
                Maximize => PredefinedMenuItem::maximize(app, text)?,
                BringAllToFront => PredefinedMenuItem::bring_all_to_front(app, text)?,
                Separator => PredefinedMenuItem::separator(app)?,
            };
            sub.append(&p)?;
        }
        bar.append(&sub)?;
    }
    app.set_menu(bar)?;
    Ok(())
}

/// "Settings…" (⌘, on a Mac) brings the window forward and opens the hub page's Settings, the way a notification's click opens its
/// agent (`clicked`): the page's own Settings command (the shell's Settings place where the page draws it, t-3844), or on a page from
/// before that command, its Settings route. The shell reads nothing back. On the connect screen there is no hub page and no Settings
/// yet, so it only brings the window forward.
fn open_settings(app: &tauri::AppHandle) {
    let Some(window) = show_window(app) else {
        return;
    };
    if window.url().is_ok_and(|u| on_hub_page(app, &u)) {
        let route = format!("window.location.hash = '{SETTINGS_ROUTE}';");
        let _ = window.eval(menu::command_script("go.settings", Some(&route)));
    }
}

/// File's items on a Mac (t-3844). Close Pane (⌘W) and Reopen Closed Tab (⇧⌘T) run the page's own commands, which close the pane in
/// focus and open the last closed tab again; with no pane to close, nothing happens and the window stays. Close Window (⇧⌘W) closes the
/// window, which on a Mac hides it. Only for a window on screen: a hidden or minimized one is not acted on. On the connect screen, which
/// has no panes, ⌘W closes the window as a Mac app's would.
fn file_item(app: &tauri::AppHandle, entry: menu::Entry) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if !window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false) {
        return;
    }
    let hub = window.url().is_ok_and(|u| on_hub_page(app, &u));
    match menu::page_command(entry) {
        Some(command) if hub => {
            let _ = window.eval(menu::command_script(command, None));
        }
        Some(_) if entry != menu::Entry::ClosePane => {}
        _ => {
            let _ = window.close();
        }
    }
}

/// A file dropped on the window: send the current hub page the paths, drop point, local node id and, for a small group of files, the
/// id it can use to claim image bytes. The shell itself types nothing.
fn dropped(
    window: &tauri::WebviewWindow,
    paths: &[PathBuf],
    position: tauri::PhysicalPosition<f64>,
) {
    let app = window.app_handle();
    let images = app.state::<drop::ImageDrops>();
    let Some(port) = window
        .url()
        .ok()
        .filter(|url| on_hub_page(app, url))
        .and_then(|url| url.port())
    else {
        images.clear();
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0);
    let windows = agora_platform::platform_key().is_some_and(|p| p.starts_with("windows-"));
    let point = drop::logical_point(position.x, position.y, scale, windows);
    let width = window
        .inner_size()
        .map_or(0.0, |s| f64::from(s.width) / scale.max(f64::MIN_POSITIVE));
    let home = drop::agora_home(|k| std::env::var_os(k));
    let local = saved(app.clone()).and_then(|s| drop::local_node(&home, &s.ca_pem));
    let mut event = drop::Dropped::new(paths, point, width, local, windows);
    event.drop_id = images.register(port, paths, Instant::now());
    if !event.script().is_some_and(|js| window.eval(js).is_ok()) {
        images.clear();
    }
}

/// ADR-0048 Amendment J. The runtime grant is scoped to the tunnel's own page path in the main window (including checks on the
/// calling frame). Also check which tunnel is current at both ends of the asynchronous read.
#[tauri::command]
async fn read_dropped_image<R: Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    images: State<'_, drop::ImageDrops>,
    drop_id: String,
    index: usize,
) -> Result<tauri::ipc::Response, &'static str> {
    let port = |webview: &tauri::Webview<R>| {
        webview
            .url()
            .ok()
            .filter(|url| webview.label() == "main" && on_hub_page(&app, url))
            .and_then(|url| url.port())
    };
    let caller = port(&webview).ok_or(drop::NOT_DROPPED)?;
    let id = drop_id.parse().map_err(|_| drop::NOT_DROPPED)?;
    let path = images
        .claim(caller, id, index, Instant::now())
        .ok_or(drop::NOT_DROPPED)?;
    let bytes = tauri::async_runtime::spawn_blocking(move || drop::read_image(&path))
        .await
        .map_err(|_| drop::UNREADABLE)?;
    if port(&webview) != Some(caller) || !images.is_current(caller, id, Instant::now()) {
        return Err(drop::NOT_DROPPED);
    }
    bytes.map(tauri::ipc::Response::new)
}

/// ADR-0204: one PNG from the clipboard, for one press of the image key that the app saw (`clip::ImageKey`). The page says nothing
/// about the press or the clipboard; which tunnel is current is checked at both ends of the wait, as for a dropped image.
#[tauri::command]
async fn read_clipboard_image<R: Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    key: State<'_, clip::ImageKey>,
) -> Result<tauri::ipc::Response, &'static str> {
    let port = |webview: &tauri::Webview<R>| {
        webview
            .url()
            .ok()
            .filter(|url| webview.label() == "main" && on_hub_page(&app, url))
            .and_then(|url| url.port())
    };
    let caller = port(&webview).ok_or(clip::NOT_PRESSED)?;
    let page = key.take(caller, Instant::now()).ok_or(clip::NOT_PRESSED)?;
    let (told, said) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        // A receiver that no longer waits drops the bytes.
        let done = Box::new(move |found| drop(told.send(found)));
        // SAFETY: Tauri runs this closure on the main thread, GTK's own.
        unsafe { agora_platform::read_clipboard_png(clip::MAX_IMAGE_BYTES, done) }
    })
    .map_err(|_| clip::NO_IMAGE)?;
    let found = tauri::async_runtime::spawn_blocking(move || said.recv_timeout(clip::ANSWER_WAIT))
        .await
        .map_err(|_| clip::NO_IMAGE)?
        .map_err(|_| clip::NO_IMAGE)?;
    if port(&webview) != Some(caller) || !key.still(page) {
        return Err(clip::NOT_PRESSED);
    }
    match found {
        agora_platform::ClipboardPng::Png(bytes) => Ok(tauri::ipc::Response::new(bytes)),
        agora_platform::ClipboardPng::None => Err(clip::NO_IMAGE),
        agora_platform::ClipboardPng::TooLarge => Err(clip::TOO_LARGE),
    }
}

/// The main window, brought forward: out of the Dock, shown and focused.
fn show_window<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<tauri::WebviewWindow<R>> {
    let window = app.get_webview_window("main")?;
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    Some(window)
}

/// The event is `RunEvent::Reopen`: the app's Dock icon was clicked, or the app was opened again while it runs. On a Mac a closed
/// window only hides, and the app's delegate tells AppKit a hidden window is no window, so AppKit shows nothing by itself; the shell
/// shows it here. Tauri declares that variant on macOS only, and naming it would take a `cfg` outside `agora-platform`, so it is told
/// by its name in `Debug`. Only the name is written (the writer stops after it), so no event is formatted in full. A Tauri that renamed
/// it would only bring back the hidden window's old behaviour, a Dock click doing nothing; `⌘Q` and a notification's click still work.
fn reopened(event: &impl std::fmt::Debug) -> bool {
    const NAME: &[u8] = b"Reopen";
    struct Head {
        seen: [u8; 7],
        len: usize,
    }
    impl std::fmt::Write for Head {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            for b in s.bytes() {
                if self.len == self.seen.len() {
                    return Err(std::fmt::Error);
                }
                self.seen[self.len] = b;
                self.len += 1;
            }
            Ok(())
        }
    }
    let mut head = Head {
        seen: [0; 7],
        len: 0,
    };
    let _ = std::fmt::write(&mut head, format_args!("{event:?}"));
    let seen = &head.seen[..head.len];
    seen == NAME || (seen.starts_with(NAME) && matches!(seen.get(NAME.len()), Some(b' ' | b'(')))
}

/// One zoom step (`zoom::ITEMS`' ids) on the main window, from the menu or the page's `page_zoom`; whether the window took it.
fn change_zoom<R: Runtime>(app: &tauri::AppHandle<R>, id: &str) -> bool {
    let Some(window) = app.get_webview_window("main") else {
        return false;
    };
    let Some(state) = app.try_state::<PageZoom>() else {
        return false;
    };
    let Ok(mut level) = state.0.lock() else {
        return false;
    };
    let Some(next) = level.for_menu(id) else {
        return false;
    };
    if window.set_zoom(next.factor()).is_err() {
        return false;
    }
    *level = next;
    drop(level);
    title_bar_values(&window);
    true
}

/// ADR-0048 Amendment D: on a Mac, the page's title bar values for the window's zoom and full screen as they are now (`titlebar`).
fn title_bar_values<R: Runtime>(window: &tauri::WebviewWindow<R>) {
    if !on_a_mac() {
        return;
    }
    let zoom = window
        .app_handle()
        .try_state::<PageZoom>()
        .and_then(|z| z.0.lock().ok().map(|l| l.factor()))
        .unwrap_or(1.0);
    let full = window.is_fullscreen().unwrap_or(false);
    let _ = window.eval(titlebar::update(zoom, full));
}

/// The page of the tunnel on `port` gets its commands (`hub_page_grant`) and, by ADR-0048 Amendments D and E, may drag and zoom the main
/// window on a Mac (`titlebar::grant`), and claim its frame and use its three buttons on Windows (`winframe::grant`), once per port this
/// run. A grant cannot be taken back while the app runs; the window still goes only to the current tunnel's page (`place`).
fn grant_hub_page<R: Runtime>(app: &tauri::AppHandle<R>, port: u16) {
    let Some(state) = app.try_state::<FrameGrants>() else {
        return;
    };
    let Ok(mut granted) = state.0.lock() else {
        return;
    };
    if granted.contains(&port) || app.add_capability(hub_page_grant(port)).is_err() {
        return;
    }
    granted.push(port);
    let frame = if on_a_mac() {
        titlebar::grant(port)
    } else if winframe::here() {
        winframe::grant(port)
    } else if on_linux() {
        clipboard_grant(port)
    } else {
        return;
    };
    let _ = app.add_capability(frame);
}

/// ADR-0048 Amendment E (`winframe`): the page claims the window's frame (`own`), so the system's title bar goes and the page draws
/// the window's buttons, or gives it back. Taken only from the main window's page while it is the current tunnel's (the shell's own
/// screen keeps the system's title bar). The answer is whether the page now has the frame: false on every system but Windows, where nothing changes. A hostile page can
/// only toggle the frame, an annoyance the person sees; it carries nothing else and reaches nothing else.
#[tauri::command]
fn window_frame<R: Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    own: bool,
) -> Result<bool, String> {
    let refused = || "refused".to_string();
    let url = webview.url().map_err(|_| refused())?;
    if webview.label() != "main" || !on_hub_page(&app, &url) {
        return Err(refused());
    }
    if !winframe::here() {
        return Ok(false);
    }
    let window = app.get_webview_window("main").ok_or_else(refused)?;
    set_own_frame(&window, own).map_err(|_| refused())?;
    app.state::<winframe::Claim>().set(own);
    Ok(own)
}

/// Takes the system's title bar away (`own`) or gives it back, keeping the page's area as large as it was, so the window's saved size
/// (its inner size, `place`) never grows by a title bar from one run to the next.
fn set_own_frame<R: Runtime>(window: &tauri::WebviewWindow<R>, own: bool) -> tauri::Result<()> {
    // Already as asked: the page owns the frame exactly when the window has no decorations.
    if window.is_decorated()? == !own {
        return Ok(());
    }
    let before = window.inner_size()?;
    let maximized = window.is_maximized()?;
    window.set_decorations(!own)?;
    if !maximized {
        window.set_size(before)?;
    }
    Ok(())
}

/// ADR-0048 Amendment E: after `wait`, the system's title bar comes back unless page load `load` has claimed the frame by then (or a
/// later load is shown, which has its own wait).
fn frame_back_unless_claimed<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    load: u64,
    wait: std::time::Duration,
) {
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        // The check and the change run together on the main thread, as `window_frame` does, so a claim that lands at the same moment is
        // seen either before (and the title bar stays away) or after (and the page takes it again), never in between.
        let w = window.clone();
        let _ = window.run_on_main_thread(move || {
            if w.app_handle().state::<winframe::Claim>().unclaimed(load) {
                let _ = set_own_frame(&w, false);
            }
        });
    });
}

/// The number of waiting approvals the hub's page shows in its title (`(N) …`, `apps/web/src/net/alert.ts`); 0 without one.
/// The title is the page's own text: the shell reads nothing else from it (ADR-0048 decisions 2 and 5).
fn waiting(title: &str) -> u32 {
    title
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(") "))
        .and_then(|(n, _)| n.parse().ok())
        .unwrap_or(0)
}

/// The window is out of the person's sight: hidden, minimized or not focused.
fn away<R: Runtime>(window: &tauri::WebviewWindow<R>) -> bool {
    !window.is_visible().unwrap_or(true)
        || window.is_minimized().unwrap_or(false)
        || !window.is_focused().unwrap_or(true)
}

/// The current tunnel's loopback port, while one is open.
fn tunnel_port<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<u16> {
    app.state::<Tunnels>()
        .0
        .lock()
        .ok()
        .and_then(|t| t.as_ref().map(|t| t.local.port()))
}

/// The address is the hub's page through the current tunnel: `http://127.0.0.1:<the tunnel's port>/…`.
fn on_hub_page<R: Runtime>(app: &tauri::AppHandle<R>, url: &Url) -> bool {
    let port = tunnel_port(app);
    url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && port.is_some()
        && url.port() == port
}

/// The shell's own screen's address (`nav::decide`'s app origin): only ever an address of the shell's own forms (`nav::app_protocol`),
/// taken from the window's report when it was made (`nav::reported_origin`) or else from the first load of the shell's screen
/// (`nav::place`; WebView2 reports `about:blank` when the window is made).
#[derive(Default)]
struct AppOrigin(Mutex<Option<Url>>);

/// What `url` is for the window now (`nav::place`): the tunnel as it is open now, and the shell's own origin; before the origin is
/// known, only Tauri's own forms of it count as the shell's screen (its first load), and the first of them becomes the origin.
fn place<R: Runtime>(app: &tauri::AppHandle<R>, url: &Url) -> nav::Nav {
    let tunnel = tunnel_port(app);
    let state = app.state::<AppOrigin>();
    // A lock poisoned by a panic elsewhere still holds a plain address.
    let mut origin = state.0.lock().unwrap_or_else(|e| e.into_inner());
    let (nav, next) = nav::place(url, tunnel, origin.as_ref());
    *origin = next;
    // ADR-0194: the loopback mirror of a preview the window has open is a place for its frame (the window's own frame is sandboxed
    // without top navigation, so it is never the window's page).
    if nav != nav::Nav::Allow && nav::mirror_page(url, &app.state::<Mirrors>().ports()) {
        return nav::Nav::Allow;
    }
    nav
}

/// Safe mode for this run (`--safe`, the menu) or for the page (`?safe` in its address, as the page reads it): no notification the
/// page asked for (ADR-0114 decision 4).
fn safe_now<R: Runtime>(app: &tauri::AppHandle<R>, url: Option<&Url>) -> bool {
    app.state::<SafeStart>().0.load(Ordering::Relaxed)
        || url.is_some_and(|u| u.query_pairs().any(|(k, _)| k == "safe"))
}

/// An event for the next notification; when none is due yet, a thread waits until it is (`notify::Gate`: a short wait for what comes
/// with it, then at most one in `notify::GAP`) and shows it. The window's events never wait for it.
fn offer<R: Runtime>(app: &tauri::AppHandle<R>, ev: notify::Event) {
    let now = Instant::now();
    let due = match app.state::<Notices>().gate.lock() {
        Ok(mut g) => g.offer(ev, now),
        Err(_) => return,
    };
    if let Some(due) = due {
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            show_due(&app);
        });
    }
}

/// What waited, as one notification, if the window is still out of sight: the page's requests only outside safe mode, and only while
/// the page is still the hub's (the title's count of approvals is the shell's own, as before).
fn show_due<R: Runtime>(app: &tauri::AppHandle<R>) {
    let Ok(mut evs) = app
        .state::<Notices>()
        .gate
        .lock()
        .map(|mut g| g.take(Instant::now()))
    else {
        return;
    };
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if !away(&window) {
        return;
    }
    let url = window.url().ok();
    if safe_now(app, url.as_ref()) || !url.as_ref().is_some_and(|u| on_hub_page(app, u)) {
        evs.retain(|e| matches!(e, notify::Event::Approvals(_)));
    }
    let Some(notice) = notify::summary(&evs) else {
        return;
    };
    let tag = app
        .state::<Locale>()
        .0
        .lock()
        .map(|l| l.clone())
        .unwrap_or_default();
    let Some((title, body)) = notice_words(&tag, &notice.text) else {
        return;
    };
    let Ok(id) = app
        .state::<Notices>()
        .clicks
        .lock()
        .map(|mut c| c.add(notice.agent))
    else {
        return;
    };
    // `show_due` runs only on the thread `offer` starts, never on the main thread, which `clear_earlier` waits for.
    clear_earlier(app);
    let _ = app
        .notification()
        .builder()
        .id(id)
        .title(title)
        .body(body)
        .show();
}

/// The app's earlier notifications still listed by the system go before the next one is shown, so only the newest waits for its click
/// (t-395 F6, `agora_platform::clear_app_notifications`). Done on the main thread and waited for, at most a second, so it does not remove
/// the one about to be shown; if the main thread does not get to it within that second, the removal may come after the new notification
/// and take it too, which is accepted. Never call this on the main thread: it would wait for the very closure it queued there.
fn clear_earlier<R: Runtime>(app: &tauri::AppHandle<R>) {
    let (done, wait) = std::sync::mpsc::channel();
    let asked = app.run_on_main_thread(move || {
        agora_platform::clear_app_notifications();
        let _ = done.send(());
    });
    if asked.is_ok() {
        let _ = wait.recv_timeout(std::time::Duration::from_secs(1));
    }
}

/// A notification's title and words in a language: the product's name, and a fixed phrase with at most a checked name in it
/// (`notify::plain_name`); never anything else the page sent.
fn notice_words(tag: &str, text: &notify::Text) -> Option<(String, String)> {
    use agora_i18n::catalog::Arg;
    use notify::{Kind, Text};
    let c = words(tag);
    let id = |kind: &Kind, named: bool| match (kind, named) {
        (Kind::Finished, true) => "desktop-notify-finished-named",
        (Kind::NeedsYou, true) => "desktop-notify-needs-you-named",
        (Kind::Finished, false) => "desktop-notify-finished",
        (Kind::NeedsYou, false) => "desktop-notify-needs-you",
    };
    let body = match text {
        Text::Named { kind, name } => c.render(id(kind, true), &[("name", Arg::Str(name.clone()))]),
        Text::Agents { kind, count } => c.render(
            id(kind, false),
            &[("count", Arg::Num(i64::try_from(*count).unwrap_or(i64::MAX)))],
        ),
        Text::Approvals(n) => c.render(
            "notify-desktop-approvals",
            &[("count", Arg::Num(i64::from(*n)))],
        ),
    }?;
    Some((c.render("notify-title", &[])?, body))
}

/// A click on one of the app's notifications: the window comes forward, and when the notification was about one agent, the page opens
/// that agent's view (its own address, `#/agent/<id>`, set only on the hub's page).
fn clicked<R: Runtime>(app: &tauri::AppHandle<R>, id: Option<i32>) {
    let agent = id.and_then(|id| {
        app.state::<Notices>()
            .clicks
            .lock()
            .ok()
            .and_then(|c| c.agent(id))
    });
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    let on_page = window.url().is_ok_and(|u| on_hub_page(app, &u));
    if let (Some(agent), true) = (agent, on_page) {
        if let Ok(route) = serde_json::to_string(&notify::agent_route(&agent)) {
            let _ = window.eval(format!("window.location.hash = {route};"));
        }
    }
}

/// One event as the hub's page sends it (`apps/web/src/net/desktopNotify.ts`); checked by `notify::page_event`.
#[derive(Deserialize)]
struct PageEvent {
    kind: String,
    agent: String,
    #[serde(default)]
    name: Option<String>,
}

/// The first command the hub's page may call (`hub_page_grant`): the page asks for a notification that agents finished or
/// need you. Taken only from the main window's page while it is the current tunnel's, outside safe mode; each event is checked
/// (`notify::page_event`), at most `notify::BATCH_MAX` are read, and the rest is the shell's own (`offer`). Answers nothing either way.
#[tauri::command]
fn notify_agents<R: Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    events: Vec<PageEvent>,
) {
    let Ok(url) = webview.url() else {
        return;
    };
    if webview.label() != "main" || !on_hub_page(&app, &url) || safe_now(&app, Some(&url)) {
        return;
    }
    for e in events.iter().take(notify::BATCH_MAX) {
        if let Some(ev) = notify::page_event(&e.kind, &e.agent, e.name.as_deref()) {
            offer(&app, ev);
        }
    }
}

/// The hub's own address for the person's browser: `https://<hub>/` from the remembered `host:port` (or `[v6]:port`), nothing else
/// (no user, path, query or fragment can come from it). `None` for anything that does not read back as exactly that.
fn browser_address(hub: &str) -> Option<Url> {
    let url = Url::parse(&format!("https://{hub}/")).ok()?;
    let exact = url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.host_str().is_some_and(|h| !h.is_empty())
        && url.port().is_some()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && agora_platform::is_openable_url(url.as_str());
    exact.then_some(url)
}

/// How often the page may have the browser opened: once every 2 s.
const BROWSER_GAP: std::time::Duration = std::time::Duration::from_secs(2);

/// How often the page may take a zoom step: once every 50 ms, which a held key's repeat stays near (ADR-0048 Amendment C).
const ZOOM_GAP: std::time::Duration = std::time::Duration::from_millis(50);

/// When the page's request was last taken, and the least time between two.
struct Spaced {
    gap: std::time::Duration,
    last: Mutex<Option<Instant>>,
}

impl Spaced {
    const fn new(gap: std::time::Duration) -> Self {
        Self {
            gap,
            last: Mutex::new(None),
        }
    }

    /// Whether a request at `now` comes at least the gap after the last one taken; taken if so.
    fn allow(&self, now: Instant) -> bool {
        let Ok(mut last) = self.last.lock() else {
            return false;
        };
        if last.is_some_and(|t| now.saturating_duration_since(t) < self.gap) {
            return false;
        }
        *last = Some(now);
        true
    }
}

static BROWSER_OPENS: Spaced = Spaced::new(BROWSER_GAP);
static ZOOM_STEPS: Spaced = Spaced::new(ZOOM_GAP);

/// t-4696 F1803: how often a page's new window (`window.open`, a `target="_blank"` link) may reach the person's browser. WebKit on macOS
/// lets a page's script open one with no click (measured: five `window.open` in a row all reached the opener), so the shell spaces them as
/// it spaces `open_hub_in_browser`: a burst opens one address, and a person's own clicks on links are seldom closer than this.
const PAGE_OPEN_GAP: std::time::Duration = std::time::Duration::from_secs(1);
static PAGE_OPENS: Spaced = Spaced::new(PAGE_OPEN_GAP);

/// Whether a page's new window at `now` goes to the person's browser: only an address for it (`Nav::Open`), and only spaced by `opens`.
/// An address that is dropped takes no turn.
fn new_window_opens(decision: nav::Nav, opens: &Spaced, now: Instant) -> bool {
    decision == nav::Nav::Open && opens.allow(now)
}

/// The app's releases (ADR-0048 Amendment H): the release notes' page, and the page the hub's About links into. The manual rides
/// among the files of these releases too ([`manual_page`]), so when the repository moves this is the line to change
/// (`apps/web/src/net/manualLink.ts` keeps its own copy).
const RELEASE_PAGE: &str = "https://github.com/ersinkoc/Agora/releases";

/// ADR-0048 Amendment H: the current hub page may compare the app's package version with the releases it already knows.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppRelease {
    version: String,
    release_page: &'static str,
}

#[tauri::command]
fn app_release<R: Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
) -> Result<AppRelease, String> {
    let refused = || "refused".to_string();
    let url = webview.url().map_err(|_| refused())?;
    if webview.label() != "main" || !on_hub_page(&app, &url) {
        return Err(refused());
    }
    Ok(AppRelease {
        version: app.package_info().version.to_string(),
        release_page: RELEASE_PAGE,
    })
}

/// The manual of one release (t-10730, `apps/web/src/net/manualLink.ts`): each release carries its manual as a static site among the
/// files of its release page, so Help opens that page for the version this app was built as; a version that names no release (a
/// development build) opens the newest release's page.
fn manual_page(version: &str) -> String {
    if is_release_version(version) {
        format!("{RELEASE_PAGE}/tag/v{version}")
    } else {
        format!("{RELEASE_PAGE}/latest")
    }
}

/// `1.2.3` or `1.2.3-preview.4`, and nothing else: the versions a release page names.
fn is_release_version(version: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (core, preview) = match version.split_once("-preview.") {
        Some((core, n)) => (core, Some(n)),
        None => (version, None),
    };
    let mut numbers = core.split('.');
    let three = (
        numbers.next().unwrap_or_default(),
        numbers.next().unwrap_or_default(),
        numbers.next().unwrap_or_default(),
    );
    numbers.next().is_none()
        && digits(three.0)
        && digits(three.1)
        && digits(three.2)
        && preview.is_none_or(digits)
}

/// Opens one of the app's own addresses (the manual, the release notes) in the person's browser, as the window's own links go there
/// (`nav::Nav::Open`). The opener may take a few seconds; a menu item never waits for it.
fn open_own_page(url: String) {
    std::thread::spawn(move || {
        let _ = agora_platform::open_url(&url);
    });
}

/// ADR-0048 Amendment B (t-2321): the hub's page asks the shell to open the hub's own address in the person's browser, where a preview
/// can open (the app's tunnel cannot carry one). The page passes nothing: the address is the remembered hub's (`hub.json`), so the page
/// cannot send the browser anywhere else. Taken only from the main window's page while it is the current tunnel's; it works in safe
/// mode too (it opens Agora, no plugin). At most one every 2 s. The answer is nothing, or a stable code: `refused` when there is nothing
/// to open, `busy` within 2 s of the last one.
#[tauri::command]
fn open_hub_in_browser<R: Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
) -> Result<(), String> {
    let refused = || "refused".to_string();
    let url = webview.url().map_err(|_| refused())?;
    if webview.label() != "main" || !on_hub_page(&app, &url) {
        return Err(refused());
    }
    let dir = app.path().app_config_dir().map_err(|_| refused())?;
    let saved: Saved = std::fs::read_to_string(dir.join("hub.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(refused)?;
    let address = browser_address(&saved.hub).ok_or_else(refused)?;
    // At most one every 2 s, so a page cannot fill the screen with browser windows.
    if !BROWSER_OPENS.allow(Instant::now()) {
        return Err("busy".to_string());
    }
    // The opener may take a few seconds to answer; the page never waits for it.
    std::thread::spawn(move || {
        let _ = agora_platform::open_url(address.as_str());
    });
    Ok(())
}

/// ADR-0194: the stable code for a mirror's failure, the words are the page's.
fn mirror_code(e: &MirrorError) -> &'static str {
    match e {
        MirrorError::Port => "port",
        MirrorError::Ticket => "ticket",
        MirrorError::Entry => "entry",
        MirrorError::Listen | MirrorError::Ca => FAILED,
    }
}

/// ADR-0194: the hub's page asks for a loopback mirror of the preview on the hub's pool `port`, entered with the one-use `ticket` the hub
/// gave it (`POST /api/preview/enter`, `mirrored: true`). The shell makes the entry request itself, over the pinned TLS, to the remembered
/// hub, so the preview's credential is never in the webview. The answer is the mirror's loopback port, which the page frames as
/// `http://127.0.0.1:<port>/`; a mirror already open for that `port` is closed first (the window enters again with a new ticket).
/// Taken only from the main window's page while it is the current tunnel's. Stable codes: `refused`, `limit`, `port`, `ticket`, `entry`.
#[tauri::command]
async fn preview_mirror_open<R: Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    mirrors: State<'_, Mirrors>,
    port: u16,
    ticket: String,
) -> Result<u16, String> {
    let refused = || "refused".to_string();
    let url = webview.url().map_err(|_| refused())?;
    if webview.label() != "main" || !on_hub_page(&app, &url) {
        return Err(refused());
    }
    let dir = app.path().app_config_dir().map_err(|_| refused())?;
    let saved: Saved = std::fs::read_to_string(dir.join("hub.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(refused)?;
    {
        let mut open = mirrors.0.lock().map_err(|_| refused())?;
        open.retain(|m| m.preview_port() != port);
        if open.len() >= MAX_MIRRORS {
            return Err("limit".to_string());
        }
    }
    let mut made = mirror(&saved.hub, &saved.ca_pem, port, &ticket)
        .await
        .map_err(|e| mirror_code(&e).to_string())?;
    // ADR-0088: a node on this machine never forwards a preview to a mirror either.
    if let Some(dir) = agora_desktop_tunnel::record_dir() {
        made.record_in(&dir);
    }
    let local = made.local.port();
    let mut open = mirrors.0.lock().map_err(|_| refused())?;
    if open.len() >= MAX_MIRRORS {
        return Err("limit".to_string());
    }
    open.push(made);
    Ok(local)
}

/// ADR-0194: the page is done with the mirror on loopback `port` (the answer of `preview_mirror_open`); it ends at once. Nothing for a
/// port that is no mirror's. Same caller rule as the open.
#[tauri::command]
fn preview_mirror_close<R: Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    mirrors: State<'_, Mirrors>,
    port: u16,
) -> Result<(), String> {
    let refused = || "refused".to_string();
    let url = webview.url().map_err(|_| refused())?;
    if webview.label() != "main" || !on_hub_page(&app, &url) {
        return Err(refused());
    }
    mirrors
        .0
        .lock()
        .map_err(|_| refused())?
        .retain(|m| m.local.port() != port);
    Ok(())
}

/// ADR-0048 Amendment C: the hub's page asks for one of the View menu's zoom steps (`in`, `out` or `reset`) for the keys a native
/// accelerator cannot carry (Ctrl+=, Ctrl+- and Ctrl+0 outside a terminal on Windows and Linux, ⌘+Shift+= on macOS). The page names a
/// step, never a level: the menu's own steps within 50–300 %, on the level the menu uses. Taken only from the main window's page while it
/// is the current tunnel's; it works in safe mode too (zoom is no plugin). At most one step every 50 ms. The answer is nothing, or a
/// stable code: `refused` (not the hub's page, not a step, or the window did not zoom), `busy` within 50 ms of the last step.
#[tauri::command]
fn page_zoom<R: Runtime>(
    app: tauri::AppHandle<R>,
    webview: tauri::Webview<R>,
    step: String,
) -> Result<(), String> {
    let refused = || "refused".to_string();
    let url = webview.url().map_err(|_| refused())?;
    if webview.label() != "main" || !on_hub_page(&app, &url) {
        return Err(refused());
    }
    let id = zoom::for_step(&step).ok_or_else(refused)?;
    if !ZOOM_STEPS.allow(Instant::now()) {
        return Err("busy".to_string());
    }
    if change_zoom(&app, id) {
        Ok(())
    } else {
        Err(refused())
    }
}

/// The shell's own screen reports the system language once (`navigator.language`). A menu in another language is built again rather
/// than renamed item by item: the system copies some items' words when the bar is set (the full-screen item's alternate), and a
/// renamed item would leave that copy in the first language. An app started from the Dock has no `LANG`, so its bar starts in English.
#[tauri::command]
fn use_locale(app: tauri::AppHandle, locale: State<'_, Locale>, tag: String) {
    let Ok(mut l) = locale.0.lock() else {
        return;
    };
    let again =
        agora_i18n::catalog::primary_language(&l) != agora_i18n::catalog::primary_language(&tag);
    *l = tag;
    drop(l);
    if again {
        let _ = add_app_menu(&app);
        let words = frame_words(&app);
        if let Some(window) = app
            .get_webview_window("main")
            .as_ref()
            .and_then(native_window)
        {
            for (command, word) in &words {
                agora_platform::rename_system_menu_item(window, *command, word);
            }
        } else if !on_a_mac() {
            for (command, word) in words {
                let _ = app.run_on_main_thread(move || {
                    // SAFETY: `run_on_main_thread` runs this on the main thread, GTK's (measured: the item is renamed).
                    unsafe { agora_platform::rename_title_bar_menu_item(command, &word) }
                });
            }
        }
    }
}

/// Help's commands in the language the app speaks now (`Locale`), each with its frame id: the words the Mac's Help menu and the
/// frame menus of Windows and Linux hold ([`add_frame_items`]).
fn frame_words(app: &tauri::AppHandle) -> Vec<(usize, String)> {
    let tag = app
        .state::<Locale>()
        .0
        .lock()
        .map(|l| l.clone())
        .unwrap_or_default();
    let name = app.package_info().name.clone();
    [
        (menu::MANUAL_COMMAND, "desktop-menu-manual"),
        (menu::RELEASE_NOTES_COMMAND, "desktop-menu-release-notes"),
        (menu::SAFE_MODE_COMMAND, "desktop-menu-safe-mode"),
    ]
    .into_iter()
    .map(|(command, id)| (command, menu_word(&tag, id, &name)))
    .collect()
}

/// The window's native handle where the system has one an item can be added to (Windows: its `HWND`); nothing elsewhere.
fn native_window<R: Runtime>(window: &tauri::WebviewWindow<R>) -> Option<*mut std::ffi::c_void> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as *mut std::ffi::c_void),
        _ => None,
    }
}

/// What each of Help's commands in the window's frame ([`add_frame_items`]) runs: the manual and the release notes open in the
/// person's browser, Safe Mode starts the app again with `--safe` ([`open_safe`]).
fn frame_items(app: &tauri::AppHandle) -> Vec<agora_platform::MenuItemSpec> {
    let words = frame_words(app).into_iter();
    let runs: Vec<Box<dyn Fn()>> = vec![
        {
            let app = app.clone();
            Box::new(move || open_own_page(manual_page(&app.package_info().version.to_string())))
        },
        Box::new(|| open_own_page(RELEASE_PAGE.to_string())),
        {
            let app = app.clone();
            Box::new(move || open_safe(&app))
        },
    ];
    words
        .zip(runs)
        .map(|((command, word), run)| (command, word, run))
        .collect()
}

/// Windows and Linux have no menu bar (t-3979), so Help's commands go into the window's own frame: on Windows the system menu
/// (Alt+Space, a right-click on the title bar), on Linux the menu at the start of the title bar GTK draws (GNOME on Wayland;
/// ADR-0048 Amendment E item 7). Drawn and run by the app's process, they answer while a plugin keeps the page busy for good, as
/// the Mac's Help menu does (`open_safe`). One group of three, in Help's order; elsewhere nothing is added.
fn add_frame_items(window: &tauri::WebviewWindow) {
    let app = window.app_handle().clone();
    let Some(h) = native_window(window) else {
        let items = frame_items(&app);
        // SAFETY: called from the app's `setup`, which runs on the main thread, GTK's (measured: the items are added and answer).
        unsafe {
            agora_platform::add_title_bar_menu_items(items);
        }
        return;
    };
    agora_platform::add_system_menu_group(h, frame_items(&app));
}

/// The window's saved frame (`place`): beside `hub.json`, so Forget leaves it.
fn window_file<R: Runtime>(app: &tauri::AppHandle<R>) -> Option<PathBuf> {
    Some(app.path().app_config_dir().ok()?.join("window.json"))
}

/// Saves the window's frame, unless it is in full screen, minimized or hidden (then the frame saved before stays). A maximized window
/// keeps the frame it had before, with the flag, so it comes back maximized and goes back to that size. Written to a temporary file
/// and renamed over the old one, so a crash mid-write leaves the old frame; a failure is ignored (the next start opens as by default).
fn save_frame<R: Runtime>(window: &tauri::WebviewWindow<R>) {
    let out_of_sight = window.is_fullscreen().unwrap_or(true)
        || window.is_minimized().unwrap_or(true)
        || !window.is_visible().unwrap_or(false);
    let (Some(path), false) = (window_file(window.app_handle()), out_of_sight) else {
        return;
    };
    let (Ok(at), Ok(size), Ok(outer)) = (
        window.outer_position(),
        window.inner_size(),
        window.outer_size(),
    ) else {
        return;
    };
    let now = place::Frame {
        x: at.x,
        y: at.y,
        width: size.width,
        height: size.height,
        maximized: false,
        outer_width: outer.width,
        outer_height: outer.height,
    };
    let before = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| place::read(&t));
    let frame = match (window.is_maximized().unwrap_or(false), before) {
        (true, Some(before)) => place::Frame {
            maximized: true,
            ..before
        },
        (true, None) => place::Frame {
            maximized: true,
            ..now
        },
        (false, _) => now,
    };
    if before == Some(frame) {
        return;
    }
    if let (Some(dir), Ok(text)) = (path.parent(), serde_json::to_vec(&frame)) {
        let _ =
            std::fs::create_dir_all(dir).and_then(|()| agora_platform::write_private(&path, &text));
    }
}

/// Puts the saved frame back on a window made hidden for it, then shows the window. A missing or unreadable file, or a frame that no
/// display holds now, leaves the window as the config makes it (centred, 1200 × 800).
fn restore_frame<R: Runtime>(window: &tauri::WebviewWindow<R>, saved: Option<place::Frame>) {
    let displays: Vec<place::Area> = window
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let a = m.work_area();
            place::Area {
                x: a.position.x,
                y: a.position.y,
                width: a.size.width,
                height: a.size.height,
                scale: m.scale_factor(),
            }
        })
        .collect();
    if let Some(place::Place { frame: f, scale }) = saved.and_then(|f| place::fit(f, &displays)) {
        // The place first, then the size in the target display's logical units. The window is made on the main display; when the
        // place is on a display of another scale, Windows rescales it by the ratio of the two (WM_DPICHANGED), during the move or
        // after it. A logical size comes out right either way: taken at the old scale and rescaled, or taken at the new one. A
        // physical size would be off by that ratio when the rescale comes after it.
        let _ = window.set_position(tauri::PhysicalPosition::new(f.x, f.y));
        let _ = window.set_size(tauri::LogicalSize::new(
            f64::from(f.width) / scale,
            f64::from(f.height) / scale,
        ));
        if f.maximized {
            let _ = window.maximize();
        }
    }
    let _ = window.show();
}

/// Saves the frame once a move or resize has been still for 500 ms, on a thread of its own: a crash or a forced quit keeps the last
/// frame, and a drag is not a write per step. The thread ends with the app.
fn frame_saver<R: Runtime>(window: tauri::WebviewWindow<R>) -> std::sync::mpsc::Sender<()> {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            loop {
                match rx.recv_timeout(std::time::Duration::from_millis(500)) {
                    Ok(()) => continue,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
            save_frame(&window);
        }
    });
    tx
}

/// The folder of `hub.json`, where the connect log ([`connectlog`]) is kept; `None` when there is none.
fn log_dir(app: &tauri::AppHandle) -> Option<PathBuf> {
    config_file(app).ok()?.parent().map(PathBuf::from)
}

fn config_file(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|_| FAILED.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|_| FAILED.to_string())?;
    Ok(dir.join("hub.json"))
}

/// The SHA-256 of a CA certificate, for the user to compare with `agora hub fingerprint`.
#[tauri::command]
fn ca_fingerprint(ca_pem: String) -> Result<String, String> {
    fingerprint(&ca_pem).map_err(|_| "ca".to_string())
}

#[derive(Serialize)]
struct HubCertificate {
    ca_pem: String,
    fingerprint: String,
}

/// Read public certificate material for the bundled connect form.
#[tauri::command]
async fn discover_hub_certificate(hub: String) -> Result<HubCertificate, String> {
    let ca_pem = discover_ca(hub.trim()).await.map_err(|error| {
        match error {
            DiscoveryError::Address => "address",
            DiscoveryError::Unreachable => "unreachable",
            DiscoveryError::KeptOff => "kept-off",
            DiscoveryError::NoHubCertificate => "certificate-unavailable",
        }
        .to_string()
    })?;
    let fingerprint = ca_fingerprint(ca_pem.clone())?;
    Ok(HubCertificate {
        ca_pem,
        fingerprint,
    })
}

/// What `agora desktop` asked for when it started the app ([`Asked`]), for the connect screen to show filled in.
#[tauri::command]
fn asked(state: State<'_, AskedStart>) -> Option<Asked> {
    state.0.clone()
}

/// The connect screen's words (`ui/shell.js`): the keys the page reads, each with its Fluent id.
const CONNECT_WORDS: &[(&str, &str)] = &[
    ("title", "desktop-connect-title"),
    ("intro", "desktop-connect-intro"),
    ("address", "desktop-connect-address"),
    ("ca", "desktop-connect-ca"),
    ("discover", "desktop-connect-discover"),
    ("discovering", "desktop-connect-discovering"),
    ("caHelp", "desktop-connect-ca-help"),
    ("compareFetched", "desktop-connect-compare-fetched"),
    ("confirmFetched", "desktop-connect-confirm-fetched"),
    ("certificateChanged", "desktop-connect-certificate-changed"),
    ("addressError", "desktop-connect-address-error"),
    (
        "certificateUnavailable",
        "desktop-connect-certificate-unavailable",
    ),
    ("confirm", "desktop-connect-confirm"),
    ("connect", "desktop-connect-connect"),
    ("failed", "desktop-connect-failed"),
    ("badca", "desktop-connect-badca"),
    ("unreachable", "desktop-connect-unreachable"),
    ("keptOff", "desktop-connect-kept-off"),
    ("untrusted", "desktop-connect-untrusted"),
    ("asked", "desktop-connect-asked"),
    ("askedca", "desktop-connect-askedca"),
    ("askedca2", "desktop-connect-askedca2"),
    ("useca", "desktop-connect-useca"),
    ("busyFallback", "desktop-connect-busy-fallback"),
    ("cancel", "desktop-connect-cancel"),
    ("edit", "desktop-connect-edit"),
    ("cut", "desktop-connect-cut"),
    ("copy", "desktop-connect-copy"),
    ("paste", "desktop-connect-paste"),
    ("selectAll", "desktop-connect-select-all"),
];

/// The connect screen's words in a language: `locales/<lang>/desktop.ftl` on the shared catalog, English for anything missing.
/// `hub` fills the two words that name another hub (`askedother`, `useother`); without one they are left out, and the screen asks
/// for the words only when it has one to name.
fn connect_words_in(
    tag: &str,
    hub: Option<&str>,
) -> std::collections::BTreeMap<&'static str, String> {
    let catalog = words(tag);
    let mut out = std::collections::BTreeMap::new();
    for (key, id) in CONNECT_WORDS {
        if let Some(text) = catalog.render(id, &[]) {
            out.insert(*key, text);
        }
    }
    if let Some(hub) = hub {
        for (key, id) in [
            ("askedother", "desktop-connect-askedother"),
            ("useother", "desktop-connect-useother"),
        ] {
            if let Some(text) = catalog.render(
                id,
                &[("hub", agora_i18n::catalog::Arg::Str(hub.to_string()))],
            ) {
                out.insert(key, text);
            }
        }
    }
    out
}

/// The connect screen's words with the language tag they came in (`ui/shell.js`, t-11056): the tag lets the screen announce its
/// language (`document.documentElement.lang`, agent-272's read).
#[derive(serde::Serialize)]
struct ConnectWords {
    tag: String,
    words: std::collections::BTreeMap<&'static str, String>,
}

/// The connect screen's words in the language the app speaks (`Locale`), for `ui/shell.js` (t-11056).
#[tauri::command]
fn connect_words(locale: State<'_, Locale>, hub: Option<String>) -> Result<ConnectWords, String> {
    let tag = locale.0.lock().map_err(|_| FAILED.to_string())?.clone();
    let words = connect_words_in(&tag, hub.as_deref());
    Ok(ConnectWords { tag, words })
}

/// The hub this shell was connected to last time, if any (it is opened again without asking).
#[tauri::command]
fn saved(app: tauri::AppHandle) -> Option<Saved> {
    let text = std::fs::read_to_string(config_file(&app).ok()?).ok()?;
    serde_json::from_str(&text).ok()
}

/// Checks that the hub at `hub` presents a certificate from `ca_pem`, then opens the tunnel, remembers the choice, and returns the
/// address the page loads, with `safe` in it when the shell was asked for safe mode. A hub that does not answer or is not signed by
/// that CA is not remembered; the error is a stable code (`unreachable`, `kept-off`, `untrusted`, otherwise `failed`) the connect screen turns
/// into words. `cause` is why the connect screen called it (`submit`, `saved`); each call, how it ended and the write of `hub.json` go
/// to the connect log (t-4542).
#[tauri::command]
async fn connect(
    app: tauri::AppHandle,
    tunnels: State<'_, Tunnels>,
    safe: State<'_, SafeStart>,
    hub: String,
    ca_pem: String,
    port: Option<u16>,
    cause: Option<String>,
) -> Result<String, String> {
    let dir = log_dir(&app);
    let why = connectlog::cause(cause.as_deref());
    let address = connectlog::clean(&hub);
    let log = |event: &str, more: &[(&str, &str)]| {
        let mut fields = vec![("cause", why), ("hub", address.as_str())];
        fields.extend_from_slice(more);
        connectlog::record(dir.as_deref(), event, &fields);
    };
    log("connect", &[]);
    let result = connect_to(&app, &tunnels, &safe, hub, ca_pem, port).await;
    match &result {
        Ok(_) => log("connected", &[("saved", "hub.json")]),
        Err(code) => log("connect-failed", &[("code", connectlog::code(code))]),
    }
    result
}

/// `connect` answers with one of these stable codes, never an error's text (`ui/shell.js` words them; t-5869).
const FAILED: &str = "failed";

/// The stable code for a tunnel error: `unreachable`, `kept-off`, `untrusted`, or the general `failed`.
fn tunnel_code(e: &TunnelError) -> String {
    match e {
        TunnelError::Unreachable => "unreachable",
        TunnelError::KeptOff => "kept-off",
        TunnelError::Untrusted => "untrusted",
        _ => FAILED,
    }
    .to_string()
}

/// [`connect`] itself: check, open, remember.
async fn connect_to(
    app: &tauri::AppHandle,
    tunnels: &State<'_, Tunnels>,
    safe: &State<'_, SafeStart>,
    hub: String,
    ca_pem: String,
    port: Option<u16>,
) -> Result<String, String> {
    check(&hub, &ca_pem).await.map_err(|e| tunnel_code(&e))?;
    // The remembered port first; if something else holds it now, any free one for this run (the page then signs in again).
    let mut tunnel = match open(&hub, &ca_pem, port.unwrap_or(0)).await {
        Ok(t) => t,
        Err(_) if port.is_some() => open(&hub, &ca_pem, 0).await.map_err(|e| tunnel_code(&e))?,
        Err(e) => return Err(tunnel_code(&e)),
    };
    // ADR-0088: a node on this machine never forwards a preview to the tunnel (the page's requests are addressed to it).
    if let Some(dir) = agora_desktop_tunnel::record_dir() {
        tunnel.record_in(&dir);
    }
    let local = tunnel.local;
    grant_hub_page(app, local.port());
    let saved = Saved::for_connection(hub, ca_pem, port, local.port());
    // The saved hub holds the CA this app trusts for it, so only its owner may write it: 0600, a protected ACL on Windows (it replaces
    // a file an older version wrote with the umask's mode).
    // A file or lock error is the general `failed`: its text is the system's, never shown to the person (t-5869).
    agora_platform::write_private(
        &config_file(app)?,
        &serde_json::to_vec(&saved).map_err(|_| FAILED.to_string())?,
    )
    .map_err(|_| FAILED.to_string())?;
    *tunnels.0.lock().map_err(|_| FAILED.to_string())? = Some(tunnel);
    // A mirror carries a preview of the hub it was opened for.
    app.state::<Mirrors>().clear();
    let page = Url::parse(&format!("http://{local}/")).map_err(|_| FAILED.to_string())?;
    Ok(if safe.0.load(Ordering::Relaxed) {
        safe_url(page)
    } else {
        page
    }
    .to_string())
}

/// Forgets the hub: closes the tunnel and removes the saved choice.
#[tauri::command]
fn forget(
    app: tauri::AppHandle,
    tunnels: State<'_, Tunnels>,
    mirrors: State<'_, Mirrors>,
) -> Result<(), String> {
    if let Ok(mut t) = tunnels.0.lock() {
        *t = None;
    }
    mirrors.clear();
    let _ = std::fs::remove_file(config_file(&app)?);
    Ok(())
}

fn main() {
    let context = tauri::generate_context!();
    let name = context.package_info().name.clone();
    tauri::Builder::default()
        .manage(Tunnels::default())
        .manage(Mirrors::default())
        .manage(flow_policy::FlowSettings::default())
        .manage(Notices::default())
        .manage(AppOrigin::default())
        .manage(drop::ImageDrops::default())
        .manage(clip::ImageKey::default())
        .manage(PageZoom::default())
        .manage(FrameGrants::default())
        .manage(winframe::Claim::default())
        // The app's notifications, from Rust only: the page is granted none of the plugin's commands (`capabilities/`).
        .plugin(tauri_plugin_notification::init())
        .manage(Locale(Mutex::new(agora_i18n::catalog::locale_from_env())))
        // `--safe` at start opens the hub's page in safe mode, before any plugin can run (`agora-desktop --safe`; on a Mac
        // `open -a Agora --args --safe`).
        .manage(SafeStart(AtomicBool::new(safe_flag(std::env::args_os()))))
        // ADR-0048 Amendment F: `agora desktop`'s `--hub` and `--ca`, shown on the connect screen when no hub is saved.
        .manage(AskedStart(asked_from(std::env::args_os())))
        .on_menu_event(|app, event| {
            if event.id() == SAFE_ITEM {
                open_safe(app);
            } else if event.id() == SETTINGS_ITEM {
                open_settings(app);
            } else if event.id() == CLOSE_PANE_ITEM {
                file_item(app, menu::Entry::ClosePane);
            } else if event.id() == REOPEN_TAB_ITEM {
                file_item(app, menu::Entry::ReopenTab);
            } else if event.id() == CLOSE_WINDOW_ITEM {
                file_item(app, menu::Entry::CloseWindow);
            } else if event.id() == MANUAL_ITEM {
                open_own_page(manual_page(&app.package_info().version.to_string()));
            } else if event.id() == RELEASE_NOTES_ITEM {
                open_own_page(RELEASE_PAGE.to_string());
            } else {
                let _ = change_zoom(app, event.id().as_ref());
            }
        })
        // The window is made here rather than from the config alone so its title follows the page's: the hub's page puts the number
        // of approvals waiting in its title, and the taskbar shows the window's. When that number grows while the window is out of
        // sight (hidden, minimized or not focused), one system notification says so (ADR-0048 decision 5).
        .setup(|app| {
            // t-4542: each start of the app, with what `agora desktop` asked for, so two app processes show apart in the log.
            let asked = app
                .state::<AskedStart>()
                .0
                .as_ref()
                .map(|a| connectlog::clean(&a.hub));
            connectlog::record(
                log_dir(app.handle()).as_deref(),
                "start",
                &[("asked", asked.as_deref().unwrap_or("none"))],
            );
            add_app_menu(app.handle())?;
            // Set before any notification is shown, so every click is reported back (the plugin reports only then).
            let handle = app.handle().clone();
            app.notification().on_action(move |performed| {
                if performed.action_id() == "tap" {
                    clicked(&handle, performed.notification().map(|n| n.id()));
                }
            })?;
            let mut config = app
                .config()
                .app
                .windows
                .first()
                .cloned()
                .ok_or("tauri.conf.json has no window")?;
            // t-395: the window opens where and as large as it was left (`place`). It is made hidden and shown once it is there, so it
            // never appears at the default place first.
            let saved_frame = window_file(app.handle())
                .and_then(|p| std::fs::read_to_string(p).ok())
                .and_then(|t| place::read(&t));
            config.visible = false;
            // ADR-0048 Amendment D: on a Mac the title bar is drawn over the page, its buttons in the page's top bar (`titlebar`);
            // the window keeps its title for the Window menu, Mission Control and the Dock. Other systems keep their frames.
            let mac = on_a_mac();
            if mac {
                app.add_capability(titlebar::own_screen_grant())?;
                config.title_bar_style = tauri::TitleBarStyle::Overlay;
                config.hidden_title = true;
                config.traffic_light_position = Some(tauri::utils::config::LogicalPosition {
                    x: titlebar::LIGHTS.0,
                    y: titlebar::LIGHTS.1,
                });
            }
            // Tauri's native drop handler stays on (its default) on every system, Windows too: panes move by pointer events (t-3078),
            // which it does not stop, so a file dropped on the window hands the page its path everywhere.
            // t-832: the window goes only to the hub's page through the tunnel and to the shell's own screen; a link opened in a new
            // window goes to the person's browser when it is a web address, and no window is ever made (`nav`). Nothing here logs an
            // address.
            // t-4394: right after a killed instance, WebView2 may still hold the app's data folder for a few seconds; the window is
            // tried again meanwhile (`busy`), and the person is told if it never comes (`cannot_start`).
            let window = match busy::retry(busy::TRIES, busy::STEP, std::thread::sleep, || {
                let navigating = app.handle().clone();
                let opening = app.handle().clone();
                let mut builder = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?
                    .devtools(cfg!(debug_assertions))
                    .initialization_script(nav::NEW_WINDOW_LINKS)
                    // The window's menu handlers run on the page first. Cancel the WebView menu even while a page is loading.
                    .initialization_script(
                        "window.addEventListener('contextmenu', event => event.preventDefault());",
                    );
                if mac {
                    builder = builder.initialization_script(titlebar::init());
                }
                builder = builder.on_page_load(move |window, payload| {
                    use tauri::webview::PageLoadEvent;
                    if payload.event() == PageLoadEvent::Started {
                        window.app_handle().state::<drop::ImageDrops>().clear();
                        window.app_handle().state::<clip::ImageKey>().clear();
                    }
                    if mac && payload.event() == PageLoadEvent::Finished {
                        title_bar_values(&window);
                    }
                    // ADR-0048 Amendment E (Windows): give the system frame back when a new page does not claim it.
                    if !mac && winframe::here() {
                        let claim = window.app_handle().state::<winframe::Claim>();
                        match payload.event() {
                            // A load that never finishes (it hangs, or its renderer is gone) gets it back too, after a longer wait.
                            PageLoadEvent::Started => {
                                let load = claim.loading();
                                frame_back_unless_claimed(window, load, winframe::LOAD_WAIT);
                            }
                            PageLoadEvent::Finished => {
                                let load = claim.load_now();
                                frame_back_unless_claimed(window, load, winframe::CLAIM_WAIT);
                            }
                        }
                    }
                });
                // t-13191: WebView2 shows its downloads itself, the other two say nothing.
                if !winframe::here() {
                    let saves = saved::Saves::default();
                    builder = builder.on_download(move |webview, event| {
                        use tauri::webview::DownloadEvent;
                        let (begins, tell) = match event {
                            DownloadEvent::Requested { url, destination } => {
                                match saves.began(url.as_str(), destination) {
                                    Ok(()) => (true, None),
                                    Err(told) => (false, told),
                                }
                            }
                            DownloadEvent::Finished { url, success, .. } => {
                                (true, saves.ended(url.as_str(), success))
                            }
                            _ => (true, None),
                        };
                        if let (Some(js), Ok(page)) =
                            (tell.and_then(|saved| saved.script()), webview.url())
                        {
                            if on_hub_page(webview.app_handle(), &page) {
                                let _ = webview.eval(js);
                            }
                        }
                        begins
                    });
                }
                builder
                    .on_navigation(move |url| {
                        place(&navigating, url) == nav::Nav::Allow
                            || nav::page_blob(url, tunnel_port(&navigating), nav::downloads_ask())
                    })
                    .on_new_window(move |url, _features| {
                        if new_window_opens(place(&opening, &url), &PAGE_OPENS, Instant::now()) {
                            // The opener may take a few seconds to answer; the window never waits for it.
                            std::thread::spawn(move || {
                                let _ = agora_platform::open_url(url.as_str());
                            });
                        }
                        tauri::webview::NewWindowResponse::Deny
                    })
                    .on_document_title_changed({
                        let last = Arc::new(AtomicU32::new(0));
                        move |window, title| {
                            let _ = window.set_title(&title);
                            let now = waiting(&title);
                            let before = last.swap(now, Ordering::Relaxed);
                            if now > before && away(&window) {
                                offer(window.app_handle(), notify::Event::Approvals(now));
                            }
                        }
                    })
                    .build()
            }) {
                Ok(window) => window,
                // Tauri runs this hook inside `run` and panics on its error, so the person is told from here.
                Err(e) => cannot_start(&app.package_info().name, &e.to_string()),
            };
            // The shell's own screen is the first page the window loads, so its address now is the app's origin where the window
            // reports it already; WebView2 reports `about:blank` here, and then `place` takes the origin from the first load.
            if let (Ok(url), Ok(mut origin)) = (window.url(), app.state::<AppOrigin>().0.lock()) {
                if let Some(o) = nav::reported_origin(&url) {
                    *origin = Some(o);
                }
            }
            // t-12496: still hidden here; shown, it has its first screen's colour from the start (`ground`).
            let system = window.theme().unwrap_or(tauri::Theme::Dark);
            let _ = window.set_background_color(Some(ground::colour(system)));
            // t-395 F5: on macOS, leaving full screen leaves the window key but not with the page as its first responder, so typing
            // went nowhere until a click. When full screen comes or goes, the page gets the keyboard back (where it already has it,
            // nothing changes).
            restore_frame(&window, saved_frame);
            if !on_a_mac() {
                add_frame_items(&window);
            }
            // ADR-0204: only the main window is there yet, so a press in another window never counts.
            let pressed = app.handle().clone();
            // SAFETY: Tauri runs this hook on the main thread, GTK's own.
            unsafe {
                agora_platform::watch_image_key(Box::new(move |down, time| {
                    let key = pressed.state::<clip::ImageKey>();
                    if down {
                        key.down(tunnel_port(&pressed), time, Instant::now());
                    } else {
                        key.up(time);
                    }
                }));
            }
            let full = AtomicBool::new(window.is_fullscreen().unwrap_or(false));
            let focusing = window.clone();
            let moved = frame_saver(window.clone());
            // On a Mac, closing the window (⌘W, its close button, File → Close Window) hides it and the app runs on, as Mac apps do:
            // its notifications keep coming (`away`), and the Dock icon (`reopened`) or a notification's click shows it again. ⌘Q
            // quits. Other systems close the window and quit, as before.
            let hides = on_a_mac();
            window.on_window_event(move |event| match event {
                tauri::WindowEvent::Resized(_) => {
                    let now = focusing.is_fullscreen().unwrap_or(false);
                    if full.swap(now, Ordering::Relaxed) != now {
                        let _ = AsRef::<tauri::Webview>::as_ref(&focusing).set_focus();
                        title_bar_values(&focusing);
                    }
                    let _ = moved.send(());
                }
                tauri::WindowEvent::ThemeChanged(theme) => {
                    let _ = focusing.set_background_color(Some(ground::colour(*theme)));
                }
                tauri::WindowEvent::Moved(_) => {
                    let _ = moved.send(());
                }
                tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, position }) => {
                    dropped(&focusing, paths, *position);
                }
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    save_frame(&focusing);
                    if hides {
                        api.prevent_close();
                        let _ = focusing.hide();
                    }
                }
                _ => {}
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ca_fingerprint,
            discover_hub_certificate,
            saved,
            asked,
            connect_words,
            connect,
            forget,
            use_locale,
            notify_agents,
            open_hub_in_browser,
            page_zoom,
            app_release,
            window_frame,
            preview_mirror_open,
            preview_mirror_close,
            read_dropped_image,
            read_clipboard_image,
            flow_policy::open_flow_settings,
            flow_policy::flow_settings_form,
            flow_policy::save_flow_settings
        ])
        .build(context)
        .unwrap_or_else(|e| cannot_start(&name, &e.to_string()))
        .run(|app, event| {
            if reopened(&event) {
                show_window(app);
            } else if let tauri::RunEvent::ExitRequested { .. } = event {
                // ⌘Q, or the last window closed elsewhere: the frame as it is now.
                if let Some(window) = app.get_webview_window("main") {
                    save_frame(&window);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    /// t-5869: `connect` answers only codes `ui/shell.js` words, never an error's text.
    #[test]
    fn connect_answers_only_stable_codes() {
        use agora_desktop_tunnel::TunnelError as E;
        for (e, code) in [
            (E::Unreachable, "unreachable"),
            (E::KeptOff, "kept-off"),
            (E::Untrusted, "untrusted"),
            (E::BadCa, "failed"),
            (E::BadAddress, "failed"),
            (E::Listen, "failed"),
        ] {
            assert_eq!(super::tunnel_code(&e), code);
        }
    }

    #[test]
    fn the_browser_is_opened_at_most_once_every_two_seconds() {
        use std::time::{Duration, Instant};
        let spaced = super::Spaced::new(super::BROWSER_GAP);
        let t0 = Instant::now();
        assert!(spaced.allow(t0));
        assert!(!spaced.allow(t0 + Duration::from_millis(1999)));
        assert!(spaced.allow(t0 + Duration::from_secs(2)));
        assert!(!spaced.allow(t0 + Duration::from_secs(3)));
        assert!(spaced.allow(t0 + Duration::from_secs(4)));
    }

    #[test]
    fn the_browser_gets_only_the_remembered_hubs_own_address() {
        let ok = |hub: &str| super::browser_address(hub).map(|u| u.to_string());
        assert_eq!(
            ok("blackview:7443").as_deref(),
            Some("https://blackview:7443/")
        );
        assert_eq!(
            ok("192.168.1.20:7443").as_deref(),
            Some("https://192.168.1.20:7443/")
        );
        assert_eq!(
            ok("[fd00::1]:7443").as_deref(),
            Some("https://[fd00::1]:7443/")
        );
        // Nothing but host and port: a user, a path, a query, a fragment or a missing port is not a hub address.
        for hub in [
            "",
            "blackview",
            "user@blackview:7443",
            "blackview:7443/x",
            "blackview:7443?x",
            "blackview:7443#x",
            "evil.example/@blackview:7443",
            "blackview:7443 x",
        ] {
            assert_eq!(ok(hub), None, "{hub}");
        }
    }

    #[test]
    fn a_reopen_is_told_by_its_name_alone() {
        // The same derive as tauri's `RunEvent`.
        #[derive(Debug)]
        #[allow(dead_code)]
        enum RunEvent {
            Reopen { has_visible_windows: bool },
            Reopened,
            ReopenX(u8),
            Ready,
            WindowEvent { label: String },
        }
        assert!(super::reopened(&RunEvent::Reopen {
            has_visible_windows: false
        }));
        assert!(super::reopened(&RunEvent::Reopen {
            has_visible_windows: true
        }));
        assert!(!super::reopened(&RunEvent::Reopened));
        assert!(!super::reopened(&RunEvent::ReopenX(1)));
        assert!(!super::reopened(&RunEvent::Ready));
        assert!(!super::reopened(&RunEvent::WindowEvent {
            label: "Reopen".into()
        }));
        // A unit or tuple variant of that name counts too; a string with that text does not (`Debug` quotes it).
        #[derive(Debug)]
        enum Unit {
            Reopen,
        }
        #[derive(Debug)]
        #[allow(dead_code)]
        enum Tuple {
            Reopen(bool),
        }
        assert!(super::reopened(&Unit::Reopen));
        assert!(super::reopened(&Tuple::Reopen(false)));
        assert!(!super::reopened(&"Reopen"));
    }

    #[test]
    fn a_temporary_port_does_not_replace_the_origin_kept_for_the_next_start() {
        let saved = super::Saved::for_connection(
            "hub.example:7443".into(),
            "confirmed-ca".into(),
            Some(41001),
            42001,
        );
        let encoded = serde_json::to_vec(&saved).unwrap();
        let restored: super::Saved = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(restored.port, 41001);
        assert_eq!(restored.hub, "hub.example:7443");
        assert_eq!(restored.ca_pem, "confirmed-ca");
    }

    #[test]
    fn the_first_connection_remembers_its_allocated_port() {
        for requested in [None, Some(0)] {
            let saved = super::Saved::for_connection(
                "hub.example:7443".into(),
                "confirmed-ca".into(),
                requested,
                42001,
            );
            assert_eq!(saved.port, 42001);
        }
    }

    #[test]
    fn the_waiting_count_is_read_from_the_title_prefix_only() {
        assert_eq!(super::waiting("(3) Agora"), 3);
        assert_eq!(super::waiting("Agora"), 0);
        assert_eq!(super::waiting("(x) Agora"), 0);
        assert_eq!(super::waiting("Agora (3)"), 0);
        assert_eq!(super::waiting("(12) Agora — Activity"), 12);
        // The name is never read: the same count whatever the page's title says after it (ADR-0188, the name may be longer).
        assert_eq!(super::waiting("(3) Agora Wing"), 3);
        assert_eq!(super::waiting("(2) Agora Wing — Aktivite"), 2);
        assert_eq!(super::waiting("Agora Wing (3)"), 0);
    }

    fn url(s: &str) -> super::Url {
        super::Url::parse(s).unwrap()
    }

    #[test]
    fn safe_is_added_to_the_query_once_and_the_rest_is_kept() {
        let safe = |s: &str| super::safe_url(url(s)).to_string();
        assert_eq!(
            safe("http://127.0.0.1:4100/"),
            "http://127.0.0.1:4100/?safe"
        );
        assert_eq!(
            safe("http://127.0.0.1:4100/?"),
            "http://127.0.0.1:4100/?safe"
        );
        assert_eq!(
            safe("http://127.0.0.1:4100/?a=1&b"),
            "http://127.0.0.1:4100/?a=1&b&safe"
        );
        // The route after `#` stays after the query.
        assert_eq!(
            safe("http://127.0.0.1:4100/x?a=1#/p/q?r"),
            "http://127.0.0.1:4100/x?a=1&safe#/p/q?r"
        );
        assert_eq!(
            safe("http://127.0.0.1:4100/#/route"),
            "http://127.0.0.1:4100/?safe#/route"
        );
        // Already in safe mode, in any spelling `URLSearchParams.has('safe')` accepts: left as it is.
        for done in [
            "http://h/?safe",
            "http://h/?safe=",
            "http://h/?a=1&safe=1#/r",
            "http://h/?safe&safe",
        ] {
            assert_eq!(safe(done), url(done).to_string());
        }
        // A key that only starts with `safe` is another key.
        assert_eq!(safe("http://h/?safely=1"), "http://h/?safely=1&safe");
    }

    #[test]
    fn what_agora_desktop_asked_for_is_read_and_its_ca_file_checked() {
        use super::{asked_from, Asked};
        let dir = std::env::temp_dir().join(format!("agora-asked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A throw-away self-signed certificate, made for this test only (no key is kept).
        let ca = concat!(
            "-----BEGIN CERTIFICATE-----\n",
            "MIIBhjCCAS2gAwIBAgIUDGoikTV3RfKvaOixbLyGmA91o/swCgYIKoZIzj0EAwIw\n",
            "GDEWMBQGA1UEAwwNYWdvcmEgdGVzdCBDQTAgFw0yNjEyMDgwOTA0MTlaGA8yMTI2\n",
            "MTExNDA5MDQxOVowGDEWMBQGA1UEAwwNYWdvcmEgdGVzdCBDQTBZMBMGByqGSM49\n",
            "AgEGCCqGSM49AwEHA0IABDoYKtdgy8GtYXBM6tyhxE/hFLtQJmMHU5x5/X/CeWTu\n",
            "ctpdyPlbhtn2Jw9ne2s2rOYN/q8zmBMvh0ges5mbyPejUzBRMB0GA1UdDgQWBBRe\n",
            "TbDLrhBu3jMK939vBUYgLx5YnzAfBgNVHSMEGDAWgBReTbDLrhBu3jMK939vBUYg\n",
            "Lx5YnzAPBgNVHRMBAf8EBTADAQH/MAoGCCqGSM49BAMCA0cAMEQCIHTmoYgix/9R\n",
            "mGlpmFtf9jKZjeoO78Zv/b7leF/nB3UkAiAOlzWY1JQSIXQxF2drB3JWT/33JN0A\n",
            "Vsf7dBuFCuc6QA==\n",
            "-----END CERTIFICATE-----\n",
        )
        .to_string();
        let good = dir.join("ca.pem");
        std::fs::write(&good, &ca).unwrap();
        let args = |hub: &str, ca: &std::path::Path| {
            vec![
                "agora-desktop".into(),
                "--hub".into(),
                hub.into(),
                "--ca".into(),
                ca.as_os_str().to_owned(),
            ]
        };
        let a: Vec<std::ffi::OsString> = args("localhost:7443", &good);
        assert_eq!(
            asked_from(a),
            Some(Asked {
                hub: "localhost:7443".into(),
                ca_pem: Some(ca.clone()),
                problem: None
            })
        );
        // Not a certificate, too large, a folder, missing: the address stays, the CA is left out and the screen says why.
        let text = dir.join("text.pem");
        std::fs::write(&text, "hello").unwrap();
        let big = dir.join("big.pem");
        std::fs::write(&big, format!("{ca}{}", " ".repeat(64 * 1024))).unwrap();
        for bad in [text, big, dir.clone(), dir.join("missing.pem")] {
            let a: Vec<std::ffi::OsString> = args("localhost:7443", &bad);
            assert_eq!(
                asked_from(a),
                Some(Asked {
                    hub: "localhost:7443".into(),
                    ca_pem: None,
                    problem: Some("ca-file")
                }),
                "{bad:?}"
            );
        }
        // No `--hub`, or one that is not a plain address: nothing asked.
        assert_eq!(asked_from(["agora-desktop", "--safe"]), None);
        let a: Vec<std::ffi::OsString> = args("a b:1", &good);
        assert_eq!(asked_from(a), None);
        let a: Vec<std::ffi::OsString> = args("", &good);
        assert_eq!(asked_from(a), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F2042 (the desktop trust path audit, 2026-12-08): the CA file is read no further than [`super::ASKED_CA_MAX`], even when its
    /// size says less than it holds. Linux's `/proc/kallsyms` says 0 bytes and holds megabytes; the bytes this process read
    /// (`/proc/self/io`'s `rchar`) tell how far the read went. Where either is missing there is nothing to measure.
    #[test]
    fn the_asked_ca_file_is_read_no_further_than_its_bound() {
        let rchar = || {
            std::fs::read_to_string("/proc/self/io")
                .ok()?
                .lines()
                .find_map(|l| l.strip_prefix("rchar:")?.trim().parse::<u64>().ok())
        };
        let big = std::path::Path::new("/proc/kallsyms");
        let Some(holds) = std::fs::read(big).ok().map(|b| b.len() as u64) else {
            return;
        };
        if rchar().is_none() || holds < 4 * 1024 * 1024 {
            return;
        }
        let before = rchar().unwrap();
        let args: Vec<std::ffi::OsString> = vec![
            "agora-desktop".into(),
            "--hub".into(),
            "localhost:7443".into(),
            "--ca".into(),
            big.as_os_str().to_owned(),
        ];
        let asked = super::asked_from(args);
        let read = rchar().unwrap() - before;
        assert_eq!(asked.and_then(|a| a.ca_pem), None);
        // Other tests read beside this one: a margin far above the bound and far below what the file holds.
        assert!(
            read < 2 * 1024 * 1024,
            "{read} bytes read for a CA file that holds {holds}"
        );
    }

    #[test]
    fn the_safe_flag_is_read_from_the_arguments_after_the_program() {
        assert!(super::safe_flag(["agora-desktop", "--safe"]));
        assert!(super::safe_flag(["Agora", "-psn_0_12345", "--safe"]));
        assert!(!super::safe_flag(["agora-desktop"]));
        assert!(!super::safe_flag(Vec::<&str>::new()));
        // The program's own name is not an argument, and nothing but the exact flag counts.
        assert!(!super::safe_flag(["--safe"]));
        assert!(!super::safe_flag([
            "agora-desktop",
            "--safe=1",
            "safe",
            "--SAFE",
            "-safe"
        ]));
    }

    #[test]
    fn starting_again_adds_the_safe_flag_once() {
        let os = |v: &[&str]| v.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
        assert_eq!(
            super::with_safe(os(&["agora-desktop"])),
            os(&["agora-desktop", "--safe"])
        );
        assert_eq!(
            super::with_safe(os(&["agora-desktop", "-psn_0_1"])),
            os(&["agora-desktop", "-psn_0_1", "--safe"])
        );
        assert_eq!(
            super::with_safe(os(&["agora-desktop", "--safe"])),
            os(&["agora-desktop", "--safe"])
        );
    }

    #[test]
    fn a_notification_says_a_fixed_phrase_with_at_most_the_checked_name() {
        use super::notify::{Kind, Text};
        let say = |tag: &str, text: Text| {
            super::notice_words(tag, &text).expect("words for every notice")
        };
        let named = |kind, name: &str| Text::Named {
            kind,
            name: name.into(),
        };
        assert_eq!(
            say("en-US", named(Kind::Finished, "codex · teal")),
            ("Agora".to_string(), "codex · teal finished.".to_string())
        );
        assert_eq!(say("en", named(Kind::NeedsYou, "a")).1, "a needs you.");
        assert_eq!(
            say(
                "en",
                Text::Agents {
                    kind: Kind::Finished,
                    count: 1
                }
            )
            .1,
            "An agent finished."
        );
        assert_eq!(
            say(
                "en",
                Text::Agents {
                    kind: Kind::NeedsYou,
                    count: 3
                }
            )
            .1,
            "3 agents need you."
        );
        assert_eq!(say("en", Text::Approvals(2)).1, "2 requests need your OK.");
        assert_eq!(
            say("tr-TR", named(Kind::NeedsYou, "a")).1,
            "a sizi bekliyor."
        );
        assert_eq!(
            say(
                "tr",
                Text::Agents {
                    kind: Kind::Finished,
                    count: 2
                }
            )
            .1,
            "2 ajan işini bitirdi."
        );
        // Every phrase in both languages, never the message id, and an unsupported language gets English.
        for text in [
            named(Kind::Finished, "x"),
            named(Kind::NeedsYou, "x"),
            Text::Agents {
                kind: Kind::Finished,
                count: 1,
            },
            Text::Agents {
                kind: Kind::NeedsYou,
                count: 1,
            },
            Text::Agents {
                kind: Kind::Finished,
                count: 5,
            },
            Text::Agents {
                kind: Kind::NeedsYou,
                count: 5,
            },
        ] {
            let (en, tr) = (say("en", text.clone()).1, say("tr", text.clone()).1);
            assert!(!en.starts_with("desktop-") && !tr.starts_with("desktop-"));
            assert_ne!(en, tr, "{text:?} is not translated");
            assert_eq!(say("de", text.clone()).1, en);
        }
    }

    /// The page's grants (`hub_page_grant`): its commands, the main window, the tunnel's page only (each command checks the
    /// tunnel's own port too, `on_hub_page`), never local. Its address pattern as Tauri reads it: the page's path with any query and
    /// fragment, never the plugin frame page of the same origin (t-4727 F1804), another path, port, scheme or host.
    #[test]
    fn the_hub_page_may_call_its_commands_from_the_loopback_tunnel_only() {
        use std::str::FromStr;
        assert_eq!(
            super::HUB_PAGE_COMMANDS,
            [
                "allow-notify-agents",
                "allow-open-hub-in-browser",
                "allow-page-zoom",
                "allow-app-release",
                "allow-open-flow-settings",
                "allow-preview-mirror-open",
                "allow-preview-mirror-close",
                "allow-read-dropped-image"
            ]
        );
        let pattern =
            tauri::utils::acl::RemoteUrlPattern::from_str(&super::nav::page_pattern(4100)).unwrap();
        for ok in [
            "http://127.0.0.1:4100/",
            "http://127.0.0.1:4100",
            "http://127.0.0.1:4100/index.html",
            "http://127.0.0.1:4100/?safe#/agent/n%2F1",
            "http://127.0.0.1:4100/#code=AB12-CD34",
        ] {
            assert!(pattern.test(&url(ok)), "{ok} is the tunnel's page");
        }
        for no in [
            "http://127.0.0.1:4100/plugin-frame.html",
            "http://127.0.0.1:4100/plugin-frame.html?x#y",
            "http://127.0.0.1:4100/a/",
            "http://127.0.0.1:4100/index.htm",
            "http://127.0.0.1:4100/assets/index.html",
            "http://127.0.0.1:4101/",
            "http://127.0.0.1:41000/",
            "https://127.0.0.1:4100/",
            "http://localhost:4100/",
            "http://127.0.0.2:4100/",
            "http://evil.example/",
            "http://127.0.0.1.evil.example:4100/",
            "tauri://localhost/",
            "http://tauri.localhost/",
        ] {
            assert!(!pattern.test(&url(no)), "{no} must not reach the command");
        }
        // The shell's own screen keeps its commands and grants the page none of them.
        let own: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/default.json")).unwrap();
        assert!(own.get("remote").is_none());
        assert!(!own["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p == "allow-notify-agents"
                || p == "allow-open-hub-in-browser"
                || p == "allow-page-zoom"
                || p == "allow-app-release"
                || p == "allow-open-flow-settings"
                || p == "allow-preview-mirror-open"
                || p == "allow-preview-mirror-close"
                || p == "allow-read-dropped-image"
                || p == super::CLIPBOARD_COMMAND));
        let flow: serde_json::Value =
            serde_json::from_str(include_str!("../capabilities/flow-policy.json")).unwrap();
        assert_eq!(flow["windows"], serde_json::json!(["flow-policy"]));
        assert_eq!(
            flow["permissions"],
            serde_json::json!(["allow-flow-settings-form", "allow-save-flow-settings"])
        );
        assert!(flow.get("remote").is_none());
    }

    #[test]
    fn desktop_formats_the_fingerprint_as_hub_fingerprint_does() {
        // SHA-256 of the certificate DER bytes in this format vector. The CLI calls the same formatter.
        let pem = "-----BEGIN CERTIFICATE-----\nYWJj\n-----END CERTIFICATE-----\n";
        const EXPECTED: &str =
            "BA:78:16:BF:8F:01:CF:EA:41:41:40:DE:5D:AE:22:23:B0:03:61:A3:96:17:7A:9C:B4:10:FF:61:F2:00:15:AD";
        assert_eq!(super::ca_fingerprint(pem.into()).unwrap(), EXPECTED);
    }

    /// The grants as Tauri applies them, the page's as the shell adds it (`hub_page_grant`): a page at the tunnel's address reaches
    /// `notify_agents` and `open_hub_in_browser` and none of the shell's other commands; the shell's own screen reaches its commands; no
    /// other origin reaches any.
    #[test]
    fn only_the_hub_page_commands_are_open_to_the_hub_page() {
        use std::sync::atomic::AtomicBool;
        use tauri::ipc::{CallbackFn, InvokeBody};
        use tauri::webview::InvokeRequest;
        let app = tauri::test::mock_builder()
            .manage(super::Tunnels::default())
            .manage(super::Mirrors::default())
            .manage(super::drop::ImageDrops::default())
            .manage(super::clip::ImageKey::default())
            .manage(super::Notices::default())
            .manage(super::flow_policy::FlowSettings::default())
            .manage(super::Locale(std::sync::Mutex::new("en".to_string())))
            .manage(super::SafeStart(AtomicBool::new(false)))
            .invoke_handler(tauri::generate_handler![
                super::ca_fingerprint,
                super::discover_hub_certificate,
                super::notify_agents,
                super::open_hub_in_browser,
                super::page_zoom,
                super::app_release,
                super::preview_mirror_open,
                super::preview_mirror_close,
                super::read_dropped_image,
                super::read_clipboard_image,
                super::flow_policy::open_flow_settings,
                super::flow_policy::flow_settings_form,
                super::flow_policy::save_flow_settings
            ])
            .build(tauri::generate_context!(test = true))
            .unwrap();
        let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        // Nothing for the page before its tunnel's grant; the grant as the shell adds it when that tunnel opens.
        assert!(tauri::test::get_ipc_response(
            &main,
            InvokeRequest {
                cmd: "page_zoom".into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url("http://127.0.0.1:4100/"),
                body: InvokeBody::Json(serde_json::json!({ "step": "in" })),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.into(),
            },
        )
        .err()
        .is_some_and(|e| e.to_string().contains("not allowed")));
        {
            use tauri::Manager;
            app.add_capability(super::hub_page_grant(4100)).unwrap();
        }
        let other = tauri::WebviewWindowBuilder::new(&app, "other", Default::default())
            .build()
            .unwrap();
        let call = |w: &tauri::WebviewWindow<tauri::test::MockRuntime>,
                    cmd: &str,
                    from: &str,
                    body: serde_json::Value| {
            tauri::test::get_ipc_response(
                w,
                InvokeRequest {
                    cmd: cmd.into(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: url(from),
                    body: InvokeBody::Json(body),
                    headers: Default::default(),
                    invoke_key: tauri::test::INVOKE_KEY.into(),
                },
            )
        };
        let events =
            serde_json::json!({ "events": [{ "kind": "finished", "agent": "n/1", "name": "a" }] });
        let ca = serde_json::json!({ "caPem": "not a certificate" });
        let refused = |r: Result<tauri::ipc::InvokeResponseBody, serde_json::Value>| {
            r.err()
                .is_some_and(|e| e.to_string().contains("not allowed"))
        };
        let image = serde_json::json!({ "dropId": "1", "index": 0 });
        assert_eq!(
            call(
                &main,
                "read_dropped_image",
                "http://127.0.0.1:4100/",
                image.clone()
            )
            .err(),
            Some(serde_json::json!("drop.not_dropped"))
        );
        for source in [
            "http://127.0.0.1:4100/plugin-frame.html",
            "http://127.0.0.1:4101/",
            main.url().unwrap().as_str(),
        ] {
            assert!(refused(call(
                &main,
                "read_dropped_image",
                source,
                image.clone()
            )));
        }
        assert!(refused(call(
            &other,
            "read_dropped_image",
            "http://127.0.0.1:4100/",
            image
        )));
        // ADR-0204: the image key's command is not among them; where it is granted (Linux), the same page alone reaches it, and
        // without a press it answers that.
        let ask = |w: &_, from: &str| call(w, "read_clipboard_image", from, serde_json::json!({}));
        assert!(refused(ask(&main, "http://127.0.0.1:4100/")));
        {
            use tauri::Manager;
            app.add_capability(super::clipboard_grant(4100)).unwrap();
        }
        assert_eq!(
            ask(&main, "http://127.0.0.1:4100/").err(),
            Some(serde_json::json!("clipboard.not_pressed"))
        );
        for source in [
            "http://127.0.0.1:4100/plugin-frame.html",
            "http://127.0.0.1:4101/",
            main.url().unwrap().as_str(),
        ] {
            assert!(refused(ask(&main, source)), "{source}");
        }
        assert!(refused(ask(&other, "http://127.0.0.1:4100/")));
        // The hub's page: the notification command, nothing else.
        assert!(call(
            &main,
            "notify_agents",
            "http://127.0.0.1:4100/",
            events.clone()
        )
        .is_ok());
        assert!(call(
            &main,
            "notify_agents",
            "http://127.0.0.1:4100/?safe#/agent/x",
            events.clone()
        )
        .is_ok());
        // Reached, and answered by the command itself: with no tunnel open the page is not the hub's, so no zoom step is taken.
        assert_eq!(
            call(
                &main,
                "page_zoom",
                "http://127.0.0.1:4100/",
                serde_json::json!({ "step": "in" })
            )
            .err(),
            Some(serde_json::json!("refused"))
        );
        // The ACL admits the tunnel's page, while the command refuses until that tunnel is current.
        assert_eq!(
            call(
                &main,
                "app_release",
                "http://127.0.0.1:4100/",
                serde_json::json!({})
            )
            .err(),
            Some(serde_json::json!("refused"))
        );
        // Reached, and answered by the command itself: with no tunnel open and no hub remembered there is nothing to open.
        assert_eq!(
            call(
                &main,
                "open_hub_in_browser",
                "http://127.0.0.1:4100/",
                serde_json::json!({})
            )
            .err(),
            Some(serde_json::json!("refused"))
        );
        // ADR-0194: the mirror commands are the page's, reached from the tunnel's page only, and answered by the commands themselves.
        let mirror_args = serde_json::json!({ "port": 7451, "ticket": "a".repeat(64) });
        assert_eq!(
            call(
                &main,
                "preview_mirror_open",
                "http://127.0.0.1:4100/",
                mirror_args.clone()
            )
            .err(),
            Some(serde_json::json!("refused"))
        );
        assert_eq!(
            call(
                &main,
                "preview_mirror_close",
                "http://127.0.0.1:4100/",
                serde_json::json!({ "port": 50000 })
            )
            .err(),
            Some(serde_json::json!("refused"))
        );
        for source in [
            "http://127.0.0.1:4100/plugin-frame.html",
            "http://127.0.0.1:4101/",
            main.url().unwrap().as_str(),
        ] {
            assert!(
                refused(call(
                    &main,
                    "preview_mirror_open",
                    source,
                    mirror_args.clone()
                )),
                "{source}"
            );
            assert!(
                refused(call(
                    &other,
                    "preview_mirror_open",
                    source,
                    mirror_args.clone()
                )),
                "{source}"
            );
            assert!(
                refused(call(
                    &main,
                    "preview_mirror_close",
                    source,
                    serde_json::json!({ "port": 50000 })
                )),
                "{source}"
            );
        }
        let open = serde_json::json!({ "machine": "desk", "open": true });
        assert_eq!(
            call(
                &main,
                "open_flow_settings",
                "http://127.0.0.1:4100/",
                open.clone()
            )
            .err(),
            Some(serde_json::json!("refused"))
        );
        assert!(refused(call(
            &main,
            "open_flow_settings",
            "http://127.0.0.1:4100/plugin-frame.html",
            open
        )));
        for source in ["http://127.0.0.1:4100/", main.url().unwrap().as_str()] {
            assert!(refused(call(
                &main,
                "flow_settings_form",
                source,
                serde_json::json!({})
            )));
            assert!(refused(call(
                &main,
                "save_flow_settings",
                source,
                serde_json::json!({
                    "mode": "give_and_check", "revision": "0".repeat(64)
                })
            )));
        }
        for cmd in [
            "ca_fingerprint",
            "discover_hub_certificate",
            "saved",
            "asked",
            "connect",
            "forget",
            "use_locale",
            "plugin:notification|notify",
        ] {
            assert!(
                refused(call(&main, cmd, "http://127.0.0.1:4100/", ca.clone())),
                "{cmd} is open to the page"
            );
        }
        // Any other page, or the right page in another window: nothing. A plugin's frame is checked by its own address (wry hands
        // Tauri the sending frame's URL; t-4727 F1804), the tunnel's origin with the frame page's path, so the grant is the page's path.
        for from in [
            "http://localhost:4100/",
            "https://127.0.0.1:4100/",
            "http://evil.example/",
            "null",
            "http://127.0.0.1:4100/plugin-frame.html",
            "http://127.0.0.1:4100/plugin-frame.html?x#y",
            "http://127.0.0.1:4100/a/",
            "http://127.0.0.1:4101/",
        ] {
            if let Ok(u) = from.parse::<super::Url>() {
                assert!(
                    refused(call(&main, "notify_agents", u.as_str(), events.clone())),
                    "{from} reached the command"
                );
                assert!(
                    refused(call(
                        &main,
                        "open_hub_in_browser",
                        u.as_str(),
                        serde_json::json!({})
                    )),
                    "{from} reached the browser command"
                );
                assert!(
                    refused(call(
                        &main,
                        "page_zoom",
                        u.as_str(),
                        serde_json::json!({ "step": "in" })
                    )),
                    "{from} reached the zoom command"
                );
                assert!(
                    refused(call(
                        &main,
                        "app_release",
                        u.as_str(),
                        serde_json::json!({})
                    )),
                    "{from} reached the release command"
                );
            }
        }
        assert!(refused(call(
            &other,
            "notify_agents",
            "http://127.0.0.1:4100/",
            events.clone()
        )));
        assert!(refused(call(
            &other,
            "open_hub_in_browser",
            "http://127.0.0.1:4100/",
            serde_json::json!({})
        )));
        assert!(refused(call(
            &other,
            "page_zoom",
            "http://127.0.0.1:4100/",
            serde_json::json!({ "step": "in" })
        )));
        // The shell's own screen keeps its commands (the answer is the command's own error, not a refusal) and cannot ask for a
        // notification as the page does.
        // The shell's own screen is at the platform's app address (`tauri://localhost` on Linux and macOS, `http://tauri.localhost`
        // on Windows): taken from the window rather than written here.
        let local = main.url().unwrap();
        assert!(refused(call(
            &main,
            "app_release",
            local.as_str(),
            serde_json::json!({})
        )));
        assert!(refused(call(
            &other,
            "app_release",
            "http://127.0.0.1:4100/",
            serde_json::json!({})
        )));
        let own = call(&main, "ca_fingerprint", local.as_str(), ca.clone());
        assert_eq!(own.err(), Some(serde_json::json!("ca")));
        let discovery = serde_json::json!({ "hub": "invalid/address:7443" });
        assert!(refused(call(
            &main,
            "discover_hub_certificate",
            "http://127.0.0.1:4100/",
            discovery.clone()
        )));
        assert_eq!(
            call(&main, "discover_hub_certificate", local.as_str(), discovery).err(),
            Some(serde_json::json!("address"))
        );
        assert!(refused(call(
            &main,
            "notify_agents",
            local.as_str(),
            events
        )));
        assert!(refused(call(
            &main,
            "open_hub_in_browser",
            local.as_str(),
            serde_json::json!({})
        )));
        assert!(refused(call(
            &main,
            "page_zoom",
            local.as_str(),
            serde_json::json!({ "step": "in" })
        )));
    }

    /// ADR-0048 Amendment D, as Tauri applies it: before a tunnel opens the hub's page may not drag or zoom the window; once the tunnel
    /// on 4100 has its grant (on a Mac), exactly that origin in the main window reaches `start_dragging` and `internal_toggle_maximize`,
    /// and nothing else of the window plugin. Another port, another host, an opaque origin (a plugin's frame) or another window reaches
    /// neither. Elsewhere than on a Mac the grant applies to nothing. (The shell's own screen has `core:default`, which holds the
    /// window's internal zoom, as before: `capabilities/default.json`.)
    #[test]
    fn the_tunnels_page_may_drag_and_zoom_its_window_on_a_mac_and_nothing_else() {
        use tauri::ipc::{CallbackFn, InvokeBody};
        use tauri::webview::InvokeRequest;
        use tauri::Manager;
        let app = tauri::test::mock_builder()
            .build(tauri::generate_context!(test = true))
            .unwrap();
        let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let other = tauri::WebviewWindowBuilder::new(&app, "other", Default::default())
            .build()
            .unwrap();
        let call =
            |w: &tauri::WebviewWindow<tauri::test::MockRuntime>, cmd: &str, from: super::Url| {
                tauri::test::get_ipc_response(
                    w,
                    InvokeRequest {
                        cmd: format!("plugin:window|{cmd}"),
                        callback: CallbackFn(0),
                        error: CallbackFn(1),
                        url: from,
                        body: InvokeBody::Json(serde_json::json!({})),
                        headers: Default::default(),
                        invoke_key: tauri::test::INVOKE_KEY.into(),
                    },
                )
            };
        let refused = |r: Result<tauri::ipc::InvokeResponseBody, serde_json::Value>| {
            r.err()
                .is_some_and(|e| e.to_string().contains("not allowed"))
        };
        let page = url("http://127.0.0.1:4100/?safe#/agent/n%2F1");
        let granted = ["start_dragging", "internal_toggle_maximize"];
        // What the window plugin also offers and the page never gets.
        let never = [
            "close",
            "destroy",
            "hide",
            "show",
            "minimize",
            "maximize",
            "toggle_maximize",
            "set_fullscreen",
            "set_position",
            "set_size",
            "set_title",
            "set_always_on_top",
            "set_ignore_cursor_events",
            "start_resize_dragging",
            "set_focus",
        ];
        for cmd in granted.iter().chain(never.iter()) {
            assert!(
                refused(call(&main, cmd, page.clone())),
                "{cmd} before the grant"
            );
        }
        app.add_capability(super::titlebar::grant(4100)).unwrap();
        let mac =
            tauri::utils::platform::Target::current() == tauri::utils::platform::Target::MacOS;
        for cmd in granted {
            for from in [
                "http://127.0.0.1:4100/",
                "http://127.0.0.1:4100/?safe#/agent/n%2F1",
            ] {
                assert_eq!(
                    !refused(call(&main, cmd, url(from))),
                    mac,
                    "{cmd} from {from}"
                );
            }
            for from in [
                "http://127.0.0.1:4101/",
                "http://127.0.0.1:41000/",
                "https://127.0.0.1:4100/",
                "http://localhost:4100/",
                "http://127.0.0.2:4100/",
                "http://127.0.0.1.evil.example:4100/",
                "http://evil.example/",
                // A plugin's frame: on a Mac it is checked by its own address (t-4727 F1804), elsewhere it may be sent as `null`.
                "http://127.0.0.1:4100/plugin-frame.html",
                "null:",
            ] {
                if let Ok(u) = from.parse::<super::Url>() {
                    assert!(refused(call(&main, cmd, u)), "{cmd} from {from}");
                }
            }
            assert!(
                refused(call(&other, cmd, page.clone())),
                "{cmd} in another window"
            );
        }
        for cmd in never {
            assert!(
                refused(call(&main, cmd, page.clone())),
                "{cmd} after the grant"
            );
        }
        // The shell's own screen: its strip drags the window once its own grant is there (on a Mac), and that grant gives no remote
        // page anything; the shell's own screen gets nothing else of the window plugin from it.
        let own = main.url().unwrap();
        assert!(refused(call(&main, "start_dragging", own.clone())));
        app.add_capability(super::titlebar::own_screen_grant())
            .unwrap();
        assert_eq!(!refused(call(&main, "start_dragging", own.clone())), mac);
        assert!(refused(call(&other, "start_dragging", own.clone())));
        assert!(refused(call(
            &main,
            "start_dragging",
            url("http://127.0.0.1:4101/")
        )));
        for cmd in never {
            assert!(
                refused(call(&main, cmd, own.clone())),
                "{cmd} on the own screen"
            );
        }
    }

    /// ADR-0048 Amendment E: on Windows the tunnel's page may minimize, maximize or restore and close its own window and claim its frame,
    /// from that tunnel's exact origin in the main window only; nothing else of the window plugin, and on other systems nothing at all.
    #[test]
    fn the_tunnels_page_may_use_its_windows_three_buttons_and_claim_its_frame_on_windows_and_nothing_else(
    ) {
        use tauri::ipc::{CallbackFn, InvokeBody};
        use tauri::webview::InvokeRequest;
        use tauri::Manager;
        // The shell's own command answers too once allowed (here 'refused': no tunnel is open), so its state is there.
        let app = tauri::test::mock_builder()
            .manage(super::Tunnels::default())
            .manage(super::AppOrigin::default())
            .manage(super::winframe::Claim::default())
            .invoke_handler(tauri::generate_handler![super::window_frame])
            .build(tauri::generate_context!(test = true))
            .unwrap();
        let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let other = tauri::WebviewWindowBuilder::new(&app, "other", Default::default())
            .build()
            .unwrap();
        // `plugin:window|<cmd>` for the window plugin's commands, the bare name for the shell's own `window_frame`.
        let call =
            |w: &tauri::WebviewWindow<tauri::test::MockRuntime>, cmd: &str, from: super::Url| {
                let (cmd, body) = if cmd == "window_frame" {
                    (cmd.to_string(), serde_json::json!({ "own": true }))
                } else {
                    (format!("plugin:window|{cmd}"), serde_json::json!({}))
                };
                tauri::test::get_ipc_response(
                    w,
                    InvokeRequest {
                        cmd,
                        callback: CallbackFn(0),
                        error: CallbackFn(1),
                        url: from,
                        body: InvokeBody::Json(body),
                        headers: Default::default(),
                        invoke_key: tauri::test::INVOKE_KEY.into(),
                    },
                )
            };
        let refused = |r: Result<tauri::ipc::InvokeResponseBody, serde_json::Value>| {
            r.err()
                .is_some_and(|e| e.to_string().contains("not allowed"))
        };
        let page = url("http://127.0.0.1:4100/?safe#/agent/n%2F1");
        let granted = ["minimize", "toggle_maximize", "close", "window_frame"];
        // What the window plugin also offers and the page never gets.
        let never = [
            "destroy",
            "hide",
            "show",
            "maximize",
            "unmaximize",
            "set_fullscreen",
            "set_position",
            "set_size",
            "set_title",
            "set_decorations",
            "set_always_on_top",
            "set_ignore_cursor_events",
            "start_dragging",
            "start_resize_dragging",
            "internal_toggle_maximize",
            "set_focus",
        ];
        for cmd in granted.iter().chain(never.iter()) {
            assert!(
                refused(call(&main, cmd, page.clone())),
                "{cmd} before the grant"
            );
        }
        app.add_capability(super::winframe::grant(4100)).unwrap();
        let windows =
            tauri::utils::platform::Target::current() == tauri::utils::platform::Target::Windows;
        for cmd in granted {
            for from in [
                "http://127.0.0.1:4100/",
                "http://127.0.0.1:4100/?safe#/agent/n%2F1",
            ] {
                assert_eq!(
                    !refused(call(&main, cmd, url(from))),
                    windows,
                    "{cmd} from {from}"
                );
            }
            for from in [
                "http://127.0.0.1:4101/",
                "http://127.0.0.1:41000/",
                "https://127.0.0.1:4100/",
                "http://localhost:4100/",
                "http://127.0.0.2:4100/",
                "http://127.0.0.1.evil.example:4100/",
                "http://evil.example/",
                // A plugin's frame: on a Mac it is checked by its own address (t-4727 F1804), elsewhere it may be sent as `null`.
                "http://127.0.0.1:4100/plugin-frame.html",
                "null:",
            ] {
                if let Ok(u) = from.parse::<super::Url>() {
                    assert!(refused(call(&main, cmd, u)), "{cmd} from {from}");
                }
            }
            assert!(
                refused(call(&other, cmd, page.clone())),
                "{cmd} in another window"
            );
        }
        for cmd in never {
            assert!(
                refused(call(&main, cmd, page.clone())),
                "{cmd} after the grant"
            );
        }
        // The shell's own screen gets none of these four from the grant (its own capability, `core:default`, is unchanged).
        let own = main.url().unwrap();
        for cmd in granted {
            assert!(
                refused(call(&main, cmd, own.clone())),
                "{cmd} on the own screen"
            );
        }
    }

    /// ADR-0048 Amendment C: a held key's repeat is spaced, not queued; the browser's gap is its own.
    #[test]
    fn zoom_steps_are_spaced_by_their_own_gap() {
        let steps = super::Spaced::new(super::ZOOM_GAP);
        let t = std::time::Instant::now();
        assert!(steps.allow(t));
        assert!(!steps.allow(t + std::time::Duration::from_millis(20)));
        assert!(steps.allow(t + super::ZOOM_GAP));
        let opens = super::Spaced::new(super::BROWSER_GAP);
        assert!(opens.allow(t));
        assert!(!opens.allow(t + super::ZOOM_GAP));
    }

    /// t-4696 F1803: a page's burst of new windows reaches the person's browser once a second at most; a dropped address takes no turn.
    #[test]
    fn a_pages_new_windows_reach_the_browser_spaced() {
        use super::nav::Nav;
        let opens = super::Spaced::new(super::PAGE_OPEN_GAP);
        let t = std::time::Instant::now();
        assert!(!super::new_window_opens(Nav::Drop, &opens, t));
        assert!(!super::new_window_opens(Nav::Allow, &opens, t));
        assert!(super::new_window_opens(Nav::Open, &opens, t));
        for ms in [0, 1, 100, 999] {
            assert!(
                !super::new_window_opens(
                    Nav::Open,
                    &opens,
                    t + std::time::Duration::from_millis(ms)
                ),
                "{ms} ms after"
            );
        }
        assert!(super::new_window_opens(
            Nav::Open,
            &opens,
            t + super::PAGE_OPEN_GAP
        ));
    }

    /// The window's places as the app keeps them (`place`): before the window reported its origin, only Tauri's own forms of the
    /// shell's screen (its first load); after, that origin only, and with no tunnel open no loopback page.
    #[test]
    fn the_window_learns_its_own_origin_once_and_no_page_without_a_tunnel() {
        use super::nav::Nav;
        use tauri::Manager;
        let app = tauri::test::mock_builder()
            .manage(super::Tunnels::default())
            .manage(super::Mirrors::default())
            .manage(super::AppOrigin::default())
            .build(tauri::generate_context!(test = true))
            .unwrap();
        let h = app.handle();
        let place = |s: &str| super::place(h, &url(s));
        // ADR-0194: a preview's mirror is a place only while it is open (to a browser it would have gone before: now it is the frame's).
        assert_eq!(place("http://127.0.0.1:50001/"), Nav::Open);
        // Before the first load (WebView2 reports `about:blank` when the window is made): no tunnel, no page; nothing else is the origin.
        assert_eq!(place("http://127.0.0.1:4100/"), Nav::Open);
        assert_eq!(place("javascript:alert(1)"), Nav::Drop);
        assert_eq!(*app.state::<super::AppOrigin>().0.lock().unwrap(), None);
        // The first load of the shell's own screen is a place and becomes the origin; the other form is then no place.
        assert_eq!(place("http://tauri.localhost/"), Nav::Allow);
        assert_eq!(
            *app.state::<super::AppOrigin>().0.lock().unwrap(),
            Some(url("http://tauri.localhost/"))
        );
        assert_eq!(place("http://tauri.localhost/index.html"), Nav::Allow);
        assert_eq!(place("tauri://localhost/index.html"), Nav::Drop);
        *app.state::<super::AppOrigin>().0.lock().unwrap() =
            Some(url("tauri://localhost/index.html"));
        assert_eq!(place("tauri://localhost/"), Nav::Allow);
        assert_eq!(place("http://tauri.localhost/"), Nav::Open);
        assert_eq!(place("https://tauri.localhost/"), Nav::Open);
        assert_eq!(place("http://127.0.0.1:4100/"), Nav::Open);
        assert_eq!(place("data:text/html,x"), Nav::Drop);
    }

    #[test]
    fn the_menu_words_are_in_english_and_turkish() {
        for id in super::menu::words()
            .into_iter()
            .chain(super::zoom::ITEMS.iter().map(|(_, label)| *label))
        {
            let en = super::menu_word("en-US", id, "App");
            let tr = super::menu_word("tr-TR", id, "App");
            assert_ne!(en, id, "{id} has no English text");
            assert_ne!(tr, id, "{id} has no Turkish text");
            assert_ne!(en, tr, "{id} is not translated");
            assert_eq!(
                super::menu_word("de", id, "App"),
                en,
                "an unsupported language gets English"
            );
        }
        assert_eq!(
            super::menu_word("en", "desktop-menu-safe-mode", "App"),
            "Open in Safe Mode"
        );
        assert_eq!(
            super::menu_word("en", "desktop-menu-quit", "App"),
            "Quit App"
        );
        assert_eq!(
            super::menu_word("tr", "desktop-menu-hide", "App"),
            "App uygulamasını gizle"
        );
    }
}

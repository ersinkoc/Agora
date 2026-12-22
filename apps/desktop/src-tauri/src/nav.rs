//! Where the window may go (t-832 desktop audit). The window shows no address, so a page it navigated to would look like Agora: it goes
//! only to the hub's page through the current tunnel (`http://127.0.0.1:<the tunnel's port>`) and to the shell's own screen (the app's
//! origin). A link the page opens in a new window (`target="_blank"`, `window.open`) never makes a window here: an `http` or `https`
//! address the system's opener takes (`agora_platform::is_openable_url`) goes to the person's browser, anything else is dropped.
//!
//! On macOS and Linux the webview asks about a frame's navigation too, so the preview's frames ask here as well; they are never opened in
//! the browser from a navigation, only from a new window, so a frame cannot send the person anywhere. A new window needs no click (WebKit
//! on macOS lets a page's script open one; t-4696 F1803), so the shell sends one to the browser once a second at most (`main.rs`,
//! `new_window_opens`).

use tauri::Url;

/// The address a grant for the hub's page names (t-4727): the tunnel's exact origin and the page's own path, `/` (or `/index.html`).
/// Tauri checks a call by the address of the frame that sent it, and a plugin's frame page (`/plugin-frame.html`) comes from the same
/// origin, so the origin alone would let a frame that held the invoke key call what the page may. The path cannot be written as `/`:
/// Tauri's `RemoteUrlPattern` reads an empty or `/` path as any path. Any query and fragment match (the page keeps state in its hash).
pub fn page_pattern(port: u16) -> String {
    format!("http://127.0.0.1:{port}/{{index.html}}?")
}

/// What becomes of an address the window was asked to go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    /// The hub's page through the current tunnel, or the shell's own screen: the window goes there.
    Allow,
    /// A web address for the person's browser (only for a new window; a navigation that is not allowed goes nowhere).
    Open,
    /// Neither: nothing happens.
    Drop,
}

/// Whether `url` is the origin of `origin`: the same scheme, host and port (with a scheme's known default port).
fn same_origin(url: &Url, origin: &Url) -> bool {
    url.scheme() == origin.scheme()
        && url.host_str() == origin.host_str()
        && url.port_or_known_default() == origin.port_or_known_default()
}

/// What becomes of `url`: [`Nav::Allow`] for the tunnel's own origin (`http://127.0.0.1:<tunnel>`, only while a tunnel is open) and the
/// shell's own `app` origin, [`Nav::Open`] for any other `http` or `https` address the system's opener takes, [`Nav::Drop`] for the rest
/// (`javascript:`, `data:`, `file:`, `blob:`, `about:`, an address with credentials or odd bytes).
pub fn decide(url: &Url, tunnel: Option<u16>, app: Option<&Url>) -> Nav {
    let tunnel_page = url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && tunnel.is_some_and(|p| url.port_or_known_default() == Some(p));
    if tunnel_page || app.is_some_and(|a| same_origin(url, a)) {
        return Nav::Allow;
    }
    if matches!(url.scheme(), "http" | "https") && agora_platform::is_openable_url(url.as_str()) {
        return Nav::Open;
    }
    Nav::Drop
}

/// t-13191: whether `url` is a blob the hub's page made itself, `blob:http://127.0.0.1:<tunnel>/…` (its origin read as an address, not
/// as a text's beginning), where the webview asks about a download as a navigation first (`asks`, [`downloads_ask`]). The page saves
/// every file so; refused, the download never begins and nobody is told. A plugin's frame has no origin (`blob:null`) and a preview's
/// has another port, so theirs stay refused. The answer lets a blob link without `download` take the window as well: only the page's own
/// script can make one, and it makes none (`apps/web/src/net/blobLinks.test.ts`).
pub fn page_blob(url: &Url, tunnel: Option<u16>, asks: bool) -> bool {
    asks && url.scheme() == "blob"
        && Url::parse(url.path()).is_ok_and(|page| {
            page.as_str() == url.path()
                && page.scheme() == "http"
                && page.host_str() == Some("127.0.0.1")
                && tunnel.is_some_and(|p| page.port_or_known_default() == Some(p))
                && page.username().is_empty()
                && page.password().is_none()
        })
}

/// Whether this system's webview asks the navigation rule about a download: WebKitGTK (Linux). On macOS wry looks first whether it is
/// a download; Windows is left as it was.
pub fn downloads_ask() -> bool {
    agora_platform::platform_key().is_some_and(|k| k.starts_with("linux-"))
}

/// ADR-0194: whether `url` is a page of the loopback mirror of a preview the window has open: `http://127.0.0.1:<port>` for one of
/// `ports` (the mirrors' ports). The window's frame of a preview goes there. It is a place only for the window's navigation rule, which
/// asks about frames too: the preview's own frame is sandboxed without top navigation, so it never becomes the window's page.
pub fn mirror_page(url: &Url, ports: &[u16]) -> bool {
    url.scheme() == "http"
        && url.host_str() == Some("127.0.0.1")
        && url.port().is_some_and(|p| ports.contains(&p))
        && url.username().is_empty()
        && url.password().is_none()
}

/// The app's own origin before the window has reported it: the forms Tauri serves the shell's screen from (`tauri://localhost`, and
/// `http://tauri.localhost` or `https://tauri.localhost` where the webview cannot take a custom scheme), with no port.
pub fn app_protocol(url: &Url) -> bool {
    url.port().is_none()
        && match url.scheme() {
            "tauri" => url.host_str() == Some("localhost"),
            "http" | "https" => url.host_str() == Some("tauri.localhost"),
            _ => false,
        }
}

/// The app's origin from the address the window reports when it is made: only an address of the shell's own forms
/// ([`app_protocol`]). WebView2 (Windows) reports `about:blank` until its first load; kept as the origin, that would refuse the shell's
/// own screen and leave the window blank (t-939).
pub fn reported_origin(url: &Url) -> Option<Url> {
    app_protocol(url).then(|| url.clone())
}

/// What becomes of `url` ([`decide`]), and the app's origin after it. Before the origin is known, the shell's own screen is a place and
/// becomes the origin; anything else is decided as always, so then only the hub's page through the tunnel is a place. The origin
/// therefore only ever becomes an address of the shell's own forms: the hub's page is a place through `tunnel` alone (the tunnel to
/// the hub the person confirmed), never through the origin.
pub fn place(url: &Url, tunnel: Option<u16>, origin: Option<&Url>) -> (Nav, Option<Url>) {
    if origin.is_none() && app_protocol(url) {
        return (Nav::Allow, Some(url.clone()));
    }
    (decide(url, tunnel, origin), origin.cloned())
}

/// Run in the window's top page before its own scripts (t-395 F4). The webview asks the window's navigation rule about every navigation,
/// a new window's too, with only the address (wry's `navigation_policy`, macOS and Linux): an outside address is refused there, so
/// WebKit drops a click on a `target="_blank"` link before it asks for a new window, and the link opens nothing. A plain click on such a
/// link that the page itself left alone therefore becomes `window.open`, which comes to the new-window rule (`decide`, then the
/// person's browser) as before. It reads nothing of the page, calls nothing of the app, and a frame does not get it.
pub const NEW_WINDOW_LINKS: &str = r#"addEventListener("click", (e) => {
  if (e.defaultPrevented || e.button !== 0 || !(e.target instanceof Element)) return;
  const a = e.target.closest("a[href]");
  if (!a || (a.target || "").toLowerCase() !== "_blank") return;
  e.preventDefault();
  open(a.href, "_blank", "noopener,noreferrer");
});"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn a_mirror_is_a_place_only_while_it_is_open_and_only_on_its_own_origin() {
        let open = [50001, 50002];
        for ok in ["http://127.0.0.1:50001/", "http://127.0.0.1:50002/a/b?c#d"] {
            assert!(mirror_page(&url(ok), &open), "{ok}");
        }
        for no in [
            "http://127.0.0.1:50003/",
            "http://127.0.0.1/",
            "http://localhost:50001/",
            "http://127.0.0.2:50001/",
            "https://127.0.0.1:50001/",
            "http://user@127.0.0.1:50001/",
            "http://127.0.0.1.evil.example:50001/",
            "tauri://localhost/",
        ] {
            assert!(!mirror_page(&url(no), &open), "{no}");
        }
        assert!(!mirror_page(&url("http://127.0.0.1:50001/"), &[]));
    }

    #[test]
    fn the_window_goes_only_to_the_tunnel_and_the_shells_own_screen() {
        let linux = url("tauri://localhost/index.html");
        let windows = url("http://tauri.localhost/index.html");
        for (app, own) in [
            (&linux, "tauri://localhost/"),
            (&linux, "tauri://localhost/index.html?x#y"),
            (&windows, "http://tauri.localhost/"),
        ] {
            assert_eq!(
                decide(&url(own), Some(4100), Some(app)),
                Nav::Allow,
                "{own}"
            );
        }
        for page in [
            "http://127.0.0.1:4100/",
            "http://127.0.0.1:4100/?safe#/agent/n%2F1",
            "http://127.0.0.1:4100/plugin-frame.html",
        ] {
            assert_eq!(
                decide(&url(page), Some(4100), Some(&linux)),
                Nav::Allow,
                "{page}"
            );
        }
        // Another port, another loopback name or address, https on the tunnel's port, the other app form, or no tunnel open: never
        // a place for the window (an http or https address may still go to the browser from a new window).
        for (other, tunnel) in [
            ("http://127.0.0.1:4101/", Some(4100)),
            ("http://127.0.0.1:4100/", None),
            ("http://localhost:4100/", Some(4100)),
            ("http://127.0.0.2:4100/", Some(4100)),
            ("https://127.0.0.1:4100/", Some(4100)),
            ("http://127.0.0.1/", Some(4100)),
            ("http://tauri.localhost/", Some(4100)),
            ("http://tauri.localhost:8080/", Some(4100)),
            ("https://hub.example:7443/", Some(4100)),
        ] {
            assert_ne!(
                decide(&url(other), tunnel, Some(&linux)),
                Nav::Allow,
                "{other}"
            );
        }
        // Before the window reported its origin, only the tunnel is a place.
        assert_eq!(
            decide(&url("tauri://localhost/"), Some(4100), None),
            Nav::Drop
        );
    }

    #[test]
    fn a_web_address_goes_to_the_browser_and_anything_else_is_dropped() {
        let app = url("tauri://localhost/");
        for web in [
            "https://github.com/owner/repo/pull/7",
            "http://localhost:3000/",
            "https://example.org/a?b=c&d=e#f",
            "HTTPS://EXAMPLE.ORG/",
        ] {
            assert_eq!(
                decide(&url(web), Some(4100), Some(&app)),
                Nav::Open,
                "{web}"
            );
        }
        for other in [
            "javascript:alert(1)",
            "data:text/html,<p>x</p>",
            "file:///etc/passwd",
            "blob:http://127.0.0.1:4100/0b6c1c1e-0000-4000-8000-000000000000",
            "about:blank",
            "ftp://example.org/",
            "mailto:a@example.org",
            "https://user:pass@example.org/",
            "https://example.org/%NAME%",
            "tauri://other/",
        ] {
            assert_eq!(
                decide(&url(other), Some(4100), Some(&app)),
                Nav::Drop,
                "{other}"
            );
        }
    }

    #[test]
    fn only_a_blob_of_the_hubs_own_page_is_a_download_to_begin() {
        let own = url("blob:http://127.0.0.1:4100/0b6c1c1e-0000-4000-8000-000000000000");
        assert!(page_blob(&own, Some(4100), true));
        assert!(!page_blob(&own, Some(4100), false), "macOS, Windows");
        assert!(!page_blob(&own, None, true), "no tunnel is open");
        for other in [
            "blob:null/0b6c1c1e-0000-4000-8000-000000000000",
            "blob:http://127.0.0.1:41000/0b6c1c1e",
            "blob:http://127.0.0.1:4101/0b6c1c1e",
            "blob:http://127.0.0.1/0b6c1c1e",
            "blob:https://127.0.0.1:4100/0b6c1c1e",
            "blob:http://localhost:4100/0b6c1c1e",
            "blob:http://127.0.0.1.example.org:4100/0b6c1c1e",
            "blob:http://127.0.0.1:4100@example.org/0b6c1c1e",
            "blob:http://user@127.0.0.1:4100/0b6c1c1e",
            "blob:blob:http://127.0.0.1:4100/0b6c1c1e",
            "blob:tauri://localhost/0b6c1c1e",
            "blob:",
            "http://127.0.0.1:4100/",
            "data:text/html,http://127.0.0.1:4100/",
        ] {
            assert!(!page_blob(&url(other), Some(4100), true), "{other}");
        }
    }

    #[test]
    fn the_app_protocol_is_tauris_own_forms_only() {
        for own in [
            "tauri://localhost/",
            "http://tauri.localhost/x",
            "https://tauri.localhost/",
        ] {
            assert!(app_protocol(&url(own)), "{own}");
        }
        for other in [
            "tauri://localhost:1/",
            "http://tauri.localhost:8080/",
            "http://localhost/",
            "http://127.0.0.1:4100/",
            "tauri://other/",
            "http://x.tauri.localhost/",
        ] {
            assert!(!app_protocol(&url(other)), "{other}");
        }
    }

    #[test]
    fn a_window_that_reports_about_blank_still_loads_the_shells_screen() {
        // Windows: the window reports `about:blank` when it is made, then loads the shell's screen from `http://tauri.localhost`.
        let blank = url("about:blank");
        let origin = reported_origin(&blank);
        assert_eq!(origin, None);
        let shell = url("http://tauri.localhost/");
        let (nav, origin) = place(&shell, None, origin.as_ref());
        assert_eq!(nav, Nav::Allow);
        assert_eq!(origin, Some(shell.clone()));
        // Kept as the origin, `about:blank` would have refused that first load (a navigation goes only where it is `Allow`): the
        // blank window of t-939.
        assert_ne!(place(&shell, None, Some(&blank)).0, Nav::Allow);
        // From then on the origin is fixed: the other form of the shell's screen is no place, the tunnel's page is.
        let (nav, after) = place(&url("tauri://localhost/"), Some(4100), origin.as_ref());
        assert_eq!((nav, after.as_ref()), (Nav::Drop, origin.as_ref()));
        assert_eq!(
            place(&url("http://127.0.0.1:4100/"), Some(4100), origin.as_ref()).0,
            Nav::Allow
        );
        // Where the window reports the shell's screen itself (macOS, Linux), that is the origin.
        assert_eq!(
            reported_origin(&url("tauri://localhost/index.html")),
            Some(url("tauri://localhost/index.html"))
        );
    }

    #[test]
    fn before_the_first_load_only_the_shells_screen_becomes_the_origin() {
        for (other, tunnel) in [
            ("https://example.org/", None),
            ("https://example.org/", Some(4100)),
            ("http://127.0.0.1:4100/", None),
            ("http://127.0.0.1:4101/", Some(4100)),
            ("http://localhost:4100/", Some(4100)),
            ("http://tauri.localhost:8080/", None),
            ("http://x.tauri.localhost/", None),
            ("file:///C:/Windows/win.ini", None),
            ("about:blank", None),
            ("javascript:alert(1)", None),
        ] {
            let (nav, origin) = place(&url(other), tunnel, None);
            assert_ne!(nav, Nav::Allow, "{other}");
            assert_eq!(origin, None, "{other}");
            assert_eq!(reported_origin(&url(other)), None, "{other}");
        }
        // The hub's page through the open tunnel is a place before the first load too, and still not the origin.
        assert_eq!(
            place(&url("http://127.0.0.1:4100/"), Some(4100), None),
            (Nav::Allow, None)
        );
    }

    #[test]
    fn a_new_window_link_becomes_window_open_and_nothing_more() {
        // It only turns the click into `window.open`, whose address the new-window rule decides; no path to the app, no reading.
        for needed in [
            "\"click\"",
            "_blank",
            "open(a.href",
            "noopener",
            "e.defaultPrevented",
            "e.button !== 0",
        ] {
            assert!(NEW_WINDOW_LINKS.contains(needed), "{needed}");
        }
        for never in [
            "__TAURI",
            "invoke",
            "ipc",
            "postMessage",
            "fetch",
            "location",
            "cookie",
            "Storage",
            "innerHTML",
        ] {
            assert!(!NEW_WINDOW_LINKS.contains(never), "{never}");
        }
    }
}

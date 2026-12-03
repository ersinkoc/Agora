//! Where the window may go (t-832 desktop audit). The window shows no address, so a page it navigated to would look like Agora: it goes
//! only to the hub's page through the current tunnel (`http://127.0.0.1:<the tunnel's port>`) and to the shell's own screen (the app's
//! origin). A link the page opens in a new window (`target="_blank"`, `window.open`) never makes a window here: an `http` or `https`
//! address the system's opener takes (`agora_platform::is_openable_url`) goes to the person's browser, anything else is dropped.
//!
//! On macOS and Linux the webview asks about a frame's navigation too, so the preview's frames ask here as well; they are never opened in
//! the browser from a navigation (only from a new window, which needs the person's click), so a frame cannot send the person anywhere.

use tauri::Url;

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

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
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
}

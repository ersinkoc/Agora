//! ADR-0048 Amendment E (t-4082): on Windows the shell's top bar is the window's title bar. The window starts with the system's own title
//! bar and keeps it until the page claims the frame (`window_frame`, the shell's top bar at mount); then the app takes the system's
//! caption away and the page draws the window's three buttons, while its top bar's empty parts are the system's caption (CSS
//! `app-region: drag`, which WebView2 hands to the system: move, double-click, snap, the system menu). A page that loads and does not
//! claim it within `CLAIM_WAIT` (an older hub, an error page, safe mode, the narrow frame) gets the system's title bar back, so no
//! page is ever left without a way to move and close the window. Other systems keep their frames: macOS is Amendment D (`titlebar`),
//! Linux keeps the window manager's.

use std::time::Duration;

/// The three window commands the page's own buttons call, and nothing else of the window plugin.
pub const WINDOW_GRANTS: [&str; 3] = [
    "core:window:allow-minimize",
    "core:window:allow-toggle-maximize",
    "core:window:allow-close",
];

/// The shell's command that claims the frame for the page or gives it back.
pub const FRAME_GRANT: &str = "allow-window-frame";

/// How long after a page has loaded the app waits for its claim before it gives the system's title bar back.
pub const CLAIM_WAIT: Duration = Duration::from_secs(3);

/// How long after a page has started loading the app waits for its claim, so a load that never finishes (it hangs, or its renderer is
/// gone) does not leave the window without its title bar.
pub const LOAD_WAIT: Duration = Duration::from_secs(10);

/// Whether a page's claim takes the frame here: Windows only (the platform key is read at run time, so no code here is per system).
pub fn here() -> bool {
    agora_platform::platform_key().is_some_and(|k| k.starts_with("windows-"))
}

/// The grant for the page of the tunnel on `port`, made when that tunnel opens: the main window, the tunnel's page (`nav::page_pattern`), Windows only
/// (as `titlebar::grant` pins the Mac's).
pub fn grant(port: u16) -> tauri::ipc::CapabilityBuilder {
    WINDOW_GRANTS.iter().chain([&FRAME_GRANT]).fold(
        tauri::ipc::CapabilityBuilder::new(format!("hub-page-frame-{port}"))
            .local(false)
            .window("main")
            .remote(crate::nav::page_pattern(port))
            .platform(tauri::utils::platform::Target::Windows),
        |c, p| c.permission(*p),
    )
}

/// The claim state of the page the window shows: which load it is (each new load counts one up), and whether that load claimed the frame.
#[derive(Default)]
pub struct Claim {
    load: std::sync::atomic::AtomicU64,
    claimed: std::sync::atomic::AtomicBool,
}

impl Claim {
    /// A new page starts loading: it has not claimed the frame. Returns the load's number.
    pub fn loading(&self) -> u64 {
        use std::sync::atomic::Ordering::SeqCst;
        self.claimed.store(false, SeqCst);
        self.load.fetch_add(1, SeqCst) + 1
    }

    /// The load shown now.
    pub fn load_now(&self) -> u64 {
        self.load.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The page claims the frame (`own`) or gives it back.
    pub fn set(&self, own: bool) {
        self.claimed.store(own, std::sync::atomic::Ordering::SeqCst);
    }

    /// Whether the system's title bar should come back now for load `load`: it is still the page shown and it never claimed the frame.
    pub fn unclaimed(&self, load: u64) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.load.load(SeqCst) == load && !self.claimed.load(SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_load_that_never_claims_gets_the_title_bar_back_and_a_later_load_is_left_alone() {
        let c = Claim::default();
        let first = c.loading();
        assert!(c.unclaimed(first));
        c.set(true);
        assert!(!c.unclaimed(first), "claimed in time");
        let second = c.loading();
        assert!(c.unclaimed(second), "a new page starts unclaimed");
        assert!(
            !c.unclaimed(first),
            "an earlier load's timer never acts on a later page"
        );
        c.set(true);
        c.set(false);
        assert!(c.unclaimed(second), "given back");
    }

    #[test]
    fn a_load_that_started_and_never_finished_is_unclaimed_until_it_claims() {
        let c = Claim::default();
        c.set(true);
        // The claimed page navigates; the next load starts and never finishes (no Finished, so only its Started wait runs).
        let hung = c.loading();
        assert!(
            c.unclaimed(hung),
            "the started wait gives the title bar back"
        );
    }

    #[test]
    fn the_grants_are_the_three_window_commands_and_the_claim_only() {
        assert_eq!(
            WINDOW_GRANTS,
            [
                "core:window:allow-minimize",
                "core:window:allow-toggle-maximize",
                "core:window:allow-close"
            ]
        );
        assert_eq!(FRAME_GRANT, "allow-window-frame");
    }

    #[test]
    fn only_windows_takes_the_frame() {
        assert_eq!(
            here(),
            agora_platform::platform_key().is_some_and(|k| k.starts_with("windows-"))
        );
    }
}

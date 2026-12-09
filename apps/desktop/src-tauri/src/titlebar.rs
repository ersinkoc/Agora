//! ADR-0048 Amendment D (t-3844): on a Mac the title bar is drawn over the page. The traffic lights sit in the top-left corner,
//! vertically centred in the shell's 44 px top bar, and the page is told where they are through two CSS variables:
//!
//! - `--agora-title-bar-height`: the band at the top the buttons sit in;
//! - `--agora-traffic-lights-width`: the room they take from the window's left edge.
//!
//! A page that places its own content around them says so by setting `--agora-title-bar-inset: 0px` on its root. Any other page (a
//! hub from before this, the shell's own connect screen) is pushed down by the band's height, so nothing is ever under the buttons. In
//! full screen there is no title bar and all of it is 0.
//!
//! The values are CSS pixels, so they follow the page zoom: the buttons keep their size in points while a CSS pixel grows with the zoom.
//! The scripts set a style sheet of the page's document and nothing else: they read nothing of the page and call nothing of the app.

/// The window's traffic-light inset (Tauri's `traffic_light_position`), in points: the close button's left edge from the window's left
/// edge, and the `y` that centres the buttons in the band. That `y` is not the room above them: the window makes the title bar's
/// container the button's height plus `y` tall, and the button keeps its place 10 pt above that container's bottom edge, so its top is
/// `y - 10` below the window's top (tao's `inset_traffic_lights`; the tests hold the measured sizes).
pub const LIGHTS: (f64, f64) = (16.0, 24.0);

/// The band the buttons are centred in: the shell's top bar (`apps/web/src/shell/shell.css`, `.shell-top`), in points.
pub const BAND: f64 = 44.0;

/// From the window's left edge to past the zoom button, with a gap after it, in points: 16 to the close button, 23 to each of the next
/// two, 16 for the zoom button itself, and 14 of air.
pub const LIGHTS_WIDTH: f64 = 92.0;

/// The two window commands the hub's page may call on a Mac: Tauri's drag script (`data-tauri-drag-region`) turns a press on the
/// page's drag area into the first and a double-click into the second. Nothing else of the window plugin.
pub const WINDOW_GRANTS: [&str; 2] = [
    "core:window:allow-start-dragging",
    "core:window:allow-internal-toggle-maximize",
];

/// The grant for the page of the tunnel on `port`, made when that tunnel opens: the main window, the tunnel's exact origin, macOS only.
/// The commands are Tauri's own and cannot ask which tunnel is current, as the shell's own commands do (`on_hub_page`), so the origin
/// is pinned here to the tunnel's page (`nav::page_pattern`), never a plugin's frame.
pub fn grant(port: u16) -> tauri::ipc::CapabilityBuilder {
    WINDOW_GRANTS.iter().fold(
        tauri::ipc::CapabilityBuilder::new(format!("hub-page-window-{port}"))
            .local(false)
            .window("main")
            .remote(crate::nav::page_pattern(port))
            .platform(tauri::utils::platform::Target::MacOS),
        |c, p| c.permission(*p),
    )
}

/// On a Mac, the shell's own screen (the connect screen) may drag its window from the strip under the title bar (`ui/index.html`): its
/// window has no title bar of its own to drag by any more. Its own screen only (`local`), never a remote page.
pub fn own_screen_grant() -> tauri::ipc::CapabilityBuilder {
    tauri::ipc::CapabilityBuilder::new("own-screen-window")
        .window("main")
        .permission(WINDOW_GRANTS[0])
        .platform(tauri::utils::platform::Target::MacOS)
}

/// The page global holding the shell's style sheet, so the shell can set new values when the zoom or full screen changes.
const SHEET: &str = "__agoraTitleBar";

/// The style sheet's text for a page zoom (1.0 = 100 %) and full screen.
pub fn css(zoom: f64, full: bool) -> String {
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    };
    let (band, width) = if full {
        (0.0, 0.0)
    } else {
        (BAND / zoom, LIGHTS_WIDTH / zoom)
    };
    let inset = "var(--agora-title-bar-inset, var(--agora-title-bar-height))";
    // A window as narrow as a phone shows the phone's top bar, fixed at the window's top (`apps/web/src/phone/phone.css`): it clears
    // the buttons' width itself, and here it is made the band's height so the buttons sit in its middle.
    let phone = if full {
        String::new()
    } else {
        format!(":root .phone__top{{min-height:{band:.2}px;padding-top:0;padding-bottom:0}}")
    };
    format!(
        ":root{{--agora-title-bar-height:{band:.2}px;--agora-traffic-lights-width:{width:.2}px}}\
         :root{{padding-top:{inset}}}\
         :root :is(.shell,.ide){{height:calc(100dvh - {inset})}}{phone}"
    )
}

/// The script the window runs at the start of every page in its main frame: the style sheet at 100 %, out of full screen. The shell
/// sets the real values once the page has loaded (`update`).
pub fn init() -> String {
    format!(
        "(()=>{{const s=new CSSStyleSheet();s.replaceSync({css});\
         document.adoptedStyleSheets=[...document.adoptedStyleSheets,s];\
         Object.defineProperty(window,{SHEET:?},{{value:s}});}})();",
        css = js_string(&css(1.0, false)),
    )
}

/// The script that sets the style sheet's values for the zoom and full screen now.
pub fn update(zoom: f64, full: bool) -> String {
    format!(
        "window.{SHEET}&&window.{SHEET}.replaceSync({});",
        js_string(&css(zoom, full))
    )
}

/// A JavaScript string literal of `s`: the style sheet's text holds no quote or backslash, and this keeps it that way.
fn js_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // A traffic light's size, the step from one to the next, and how far above its container's bottom edge the window keeps it, in
    // points: read from the window's buttons at an unlocked Mac (macOS 27, Accessibility frames), where (16, 15) put the buttons' middle
    // at 13 pt, 9 pt above the band's.
    const BUTTON: f64 = 16.0;
    const BUTTON_STEP: f64 = 23.0;
    const BUTTON_FLOOR: f64 = 10.0;

    #[test]
    fn the_buttons_sit_centred_in_the_band_and_inside_the_room_the_page_leaves() {
        let (x, y) = LIGHTS;
        // The container is BUTTON + y tall, the button BUTTON_FLOOR above its bottom: its middle from the window's top.
        let middle = (BUTTON + y) - BUTTON_FLOOR - BUTTON / 2.0;
        assert_eq!(middle, BAND / 2.0);
        // Close, minimize and zoom, then the 14 pt of air before the page's content.
        assert_eq!(x + 2.0 * BUTTON_STEP + BUTTON + 14.0, LIGHTS_WIDTH);
    }

    #[test]
    fn the_values_follow_the_zoom_and_are_zero_in_full_screen() {
        let at = |zoom, full| css(zoom, full);
        assert!(at(1.0, false).contains("--agora-title-bar-height:44.00px"));
        assert!(at(1.0, false).contains("--agora-traffic-lights-width:92.00px"));
        assert!(at(2.0, false).contains("--agora-title-bar-height:22.00px"));
        assert!(at(0.5, false).contains("--agora-traffic-lights-width:184.00px"));
        for zoom in [1.0, 2.0] {
            assert!(at(zoom, true).contains("--agora-title-bar-height:0.00px"));
            assert!(at(zoom, true).contains("--agora-traffic-lights-width:0.00px"));
        }
        // A zoom that is no number counts as 100 %.
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(at(bad, false), at(1.0, false));
        }
    }

    #[test]
    fn a_page_that_does_not_place_itself_around_the_buttons_is_pushed_below_them() {
        let text = css(1.0, false);
        assert!(text.contains(
            ":root{padding-top:var(--agora-title-bar-inset, var(--agora-title-bar-height))}"
        ));
        // An older page fills the window (100vh or 100dvh): it is shortened by the same inset, so its bottom stays in view.
        assert!(text.contains(":root :is(.shell,.ide){height:calc(100dvh - var(--agora-title-bar-inset, var(--agora-title-bar-height)))}"));
    }

    #[test]
    fn the_phones_top_bar_is_the_bands_height_out_of_full_screen() {
        assert!(css(1.0, false)
            .contains(":root .phone__top{min-height:44.00px;padding-top:0;padding-bottom:0}"));
        assert!(css(2.0, false).contains(":root .phone__top{min-height:22.00px;"));
        assert!(!css(1.0, true).contains(".phone__top"));
    }

    #[test]
    fn the_scripts_set_a_style_sheet_and_nothing_else() {
        for script in [init(), update(1.5, false), update(1.0, true)] {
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
                "getComputedStyle",
                "querySelector",
                "addEventListener",
                "document.title",
            ] {
                assert!(!script.contains(never), "{never} in {script}");
            }
            assert!(!script.contains('\n'));
        }
        assert!(init().contains("adoptedStyleSheets"));
        assert!(init().contains("--agora-title-bar-height:44.00px"));
        assert!(update(2.0, false).starts_with("window.__agoraTitleBar&&"));
        assert!(update(2.0, false).contains("22.00px"));
    }
}

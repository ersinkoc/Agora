//! The window's own colour before its first page is drawn (t-12496). The window is shown as soon as it is in place, about 90 ms before
//! the shell's first screen is painted; meanwhile a webview shows white, a flash on a dark system. The window takes the colour that
//! screen has (`--surface-0` in `ui/shell.css`), which follows the system as the screen does: the choice saved in the hub's window
//! lives in that page's storage, which nothing here can read, and that page comes later.

use tauri::window::Color;
use tauri::Theme;

/// `--surface-0` of `ui/shell.css` for a system in `theme`; dark for one this version does not know, as the stylesheet does.
pub fn colour(theme: Theme) -> Color {
    match theme {
        Theme::Light => Color(0xf5, 0xf6, 0xfb, 0xff),
        _ => Color(0x0b, 0x0d, 0x16, 0xff),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stylesheet's dark values stand first and its light ones after them: the window has exactly those colours.
    #[test]
    fn the_windows_colour_is_the_first_screens() {
        let css = include_str!("../../ui/shell.css");
        let said: Vec<&str> = css
            .split("--surface-0:")
            .skip(1)
            .map(|rest| rest.split(';').next().unwrap().trim())
            .collect();
        let hex = |c: Color| format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2);
        assert_eq!(
            said,
            [hex(colour(Theme::Dark)), hex(colour(Theme::Light))],
            "dark, then light"
        );
        assert!(css.contains("body { margin:0; background:var(--surface-0);"));
    }
}

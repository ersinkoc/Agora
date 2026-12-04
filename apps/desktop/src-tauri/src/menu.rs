//! The Mac's menu bar, as the app builds it (the default Tauri gives a Mac app lacks Show All and Bring All to Front, and lists Close
//! Window twice). The shape is plain data here so it is tested on every system; `main.rs` turns it into native items. Other systems get
//! only the View and Help menus, with no accelerators, so no menu key takes one a terminal needs.

/// One menu of the bar, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Top {
    /// The menu named after the app.
    App,
    File,
    Edit,
    View,
    Window,
    Help,
}

/// One item. `Zoom` stands for the page-zoom items (`zoom::ITEMS`), and `Settings` and `SafeMode` for the shell's own items; the rest are
/// the system's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    About,
    Settings,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    CloseWindow,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Zoom,
    FullScreen,
    Minimize,
    Maximize,
    BringAllToFront,
    SafeMode,
    Separator,
}

use Entry::*;

/// The Mac's menu bar, in the order the Human Interface Guidelines give. Close Window is in File only.
pub const MAC: &[(Top, &[Entry])] = &[
    (
        Top::App,
        &[
            About, Separator, Settings, Separator, Services, Separator, Hide, HideOthers, ShowAll,
            Separator, Quit,
        ],
    ),
    (Top::File, &[CloseWindow]),
    (
        Top::Edit,
        &[Undo, Redo, Separator, Cut, Copy, Paste, SelectAll],
    ),
    (Top::View, &[Zoom, Separator, FullScreen]),
    (
        Top::Window,
        &[Minimize, Maximize, Separator, BringAllToFront],
    ),
    (Top::Help, &[SafeMode]),
];

/// The menus other systems get: no system items, and no accelerators.
pub const OTHER: &[(Top, &[Entry])] = &[(Top::View, &[Zoom]), (Top::Help, &[SafeMode])];

/// "Open in Safe Mode" shows the key the page already reserves for it (ADR-0114 decision 4, `window.safe-mode`); on other systems the
/// menu has no accelerators (Control belongs to terminal programs), and the page's own Ctrl+Alt+Shift+S still works.
pub fn safe_mode_accelerator(command: bool) -> Option<&'static str> {
    command.then_some("Cmd+Alt+Shift+KeyS")
}

/// "Settings…" takes the Mac's ⌘, (only the Mac bar has the item).
pub fn settings_accelerator(command: bool) -> Option<&'static str> {
    command.then_some("Cmd+Comma")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(table: &[(Top, &[Entry])], top: Top) -> Vec<Entry> {
        table
            .iter()
            .find(|(t, _)| *t == top)
            .map(|(_, e)| e.to_vec())
            .unwrap_or_default()
    }

    #[test]
    fn the_mac_bar_has_the_standard_items_once_each() {
        let app = items(MAC, Top::App);
        let at = |e: Entry| app.iter().position(|x| *x == e).unwrap();
        assert_eq!(
            at(ShowAll),
            at(HideOthers) + 1,
            "Show All follows Hide Others"
        );
        assert_eq!(app.last(), Some(&Quit));
        assert_eq!(
            app[..at(Settings) + 2],
            [About, Separator, Settings, Separator],
            "Settings has its own group after About"
        );
        assert!(items(MAC, Top::Window).contains(&BringAllToFront));
        let closes: Vec<Top> = MAC
            .iter()
            .filter(|(_, e)| e.contains(&CloseWindow))
            .map(|(t, _)| *t)
            .collect();
        assert_eq!(closes, [Top::File], "Close Window is in File only");
        for (top, entries) in MAC {
            for e in entries.iter().filter(|e| **e != Separator) {
                assert_eq!(
                    MAC.iter()
                        .flat_map(|(_, x)| x.iter())
                        .filter(|x| *x == e)
                        .count(),
                    1,
                    "{e:?} in {top:?} is listed once"
                );
            }
        }
    }

    #[test]
    fn other_systems_get_view_and_help_only_and_no_accelerator() {
        assert_eq!(
            OTHER.iter().map(|(t, _)| *t).collect::<Vec<_>>(),
            [Top::View, Top::Help]
        );
        assert_eq!(safe_mode_accelerator(false), None);
        assert_eq!(safe_mode_accelerator(true), Some("Cmd+Alt+Shift+KeyS"));
        assert!(!OTHER.iter().any(|(_, e)| e.contains(&Settings)));
        assert_eq!(settings_accelerator(false), None);
        assert_eq!(settings_accelerator(true), Some("Cmd+Comma"));
    }
}

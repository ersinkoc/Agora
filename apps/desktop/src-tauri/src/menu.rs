//! The Mac's menu bar, as the app builds it (the default Tauri gives a Mac app lacks Show All and Bring All to Front, and lists Close
//! Window twice). The shape is plain data here so it is tested on every system; `main.rs` turns it into native items. Other systems get
//! no menu bar (t-3979, the maintainer: the window's title and the shell's own bars take room enough): zoom is the page's keys
//! (ADR-0048 Amendment C), and **Open in Safe Mode** is in the window's system menu on Windows ([`SAFE_MODE_COMMAND`]) and in the menu
//! at the start of the title bar GTK draws on Linux (ADR-0048 Amendment E item 7).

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

/// One item. `Zoom` stands for the page-zoom items (`zoom::ITEMS`); `Settings`, `ClosePane`, `ReopenTab`, `CloseWindow` and `SafeMode`
/// are the app's own items; the rest are the system's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    About,
    Settings,
    Services,
    Hide,
    HideOthers,
    ShowAll,
    Quit,
    ClosePane,
    ReopenTab,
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
    Manual,
    ReleaseNotes,
    SafeMode,
    Separator,
}

use Entry::*;

impl Top {
    /// The menu's word in `locales/<lang>/desktop.ftl`; the app's own menu is named after the app (the system shows its name there).
    pub fn word(self) -> Option<&'static str> {
        match self {
            Top::App => None,
            Top::File => Some("desktop-menu-file"),
            Top::Edit => Some("desktop-menu-edit"),
            Top::View => Some("desktop-menu-view"),
            Top::Window => Some("desktop-menu-window"),
            Top::Help => Some("desktop-menu-help"),
        }
    }
}

impl Entry {
    /// The item's word in `locales/<lang>/desktop.ftl` (`$app` is the app's name). The system's items take it too, so the whole bar
    /// is in one language; `Zoom` stands for items with their own words (`zoom::ITEMS`) and a separator has none.
    pub fn word(self) -> Option<&'static str> {
        Some(match self {
            About => "desktop-menu-about",
            Settings => "desktop-menu-settings",
            Services => "desktop-menu-services",
            Hide => "desktop-menu-hide",
            HideOthers => "desktop-menu-hide-others",
            ShowAll => "desktop-menu-show-all",
            Quit => "desktop-menu-quit",
            ClosePane => "desktop-menu-close-pane",
            ReopenTab => "desktop-menu-reopen-tab",
            CloseWindow => "desktop-menu-close-window",
            Undo => "desktop-menu-undo",
            Redo => "desktop-menu-redo",
            Cut => "desktop-menu-cut",
            Copy => "desktop-menu-copy",
            Paste => "desktop-menu-paste",
            SelectAll => "desktop-menu-select-all",
            FullScreen => "desktop-menu-full-screen",
            Minimize => "desktop-menu-minimize",
            Maximize => "desktop-menu-maximize",
            BringAllToFront => "desktop-menu-bring-all-to-front",
            Manual => "desktop-menu-manual",
            ReleaseNotes => "desktop-menu-release-notes",
            SafeMode => "desktop-menu-safe-mode",
            Zoom | Separator => return None,
        })
    }
}

/// Every word the bars use, each once: the menus' and the items' (the zoom items' are in `zoom::ITEMS`).
#[cfg(test)]
pub fn words() -> Vec<&'static str> {
    let mut all: Vec<&'static str> = Vec::new();
    for (top, entries) in MAC {
        for w in top
            .word()
            .into_iter()
            .chain(entries.iter().filter_map(|e| e.word()))
        {
            if !all.contains(&w) {
                all.push(w);
            }
        }
    }
    all
}

/// The Mac's menu bar, in the order the Human Interface Guidelines give. Close Window is in File only. File is shaped as a browser's
/// with tabs: ⌘W closes the pane in focus and ⇧⌘T opens the last closed one again, as the page's own Ctrl+W and Ctrl+Shift+T do, and
/// Close Window moves to ⇧⌘W (t-3844).
pub const MAC: &[(Top, &[Entry])] = &[
    (
        Top::App,
        &[
            About, Separator, Settings, Separator, Services, Separator, Hide, HideOthers, ShowAll,
            Separator, Quit,
        ],
    ),
    (Top::File, &[ClosePane, ReopenTab, Separator, CloseWindow]),
    (
        Top::Edit,
        &[Undo, Redo, Separator, Cut, Copy, Paste, SelectAll],
    ),
    (Top::View, &[Zoom, Separator, FullScreen]),
    (
        Top::Window,
        &[Minimize, Maximize, Separator, BringAllToFront],
    ),
    // Help (t-11056): the manual and the release notes open in the person's browser; Safe Mode starts the app again with `--safe`.
    (Top::Help, &[Manual, ReleaseNotes, Separator, SafeMode]),
];

/// Windows: the `WM_SYSCOMMAND` id of **Open in Safe Mode** in the window's system menu (Alt+Space, a right-click on the title bar),
/// where the item takes the word of the Mac's Help menu item (`desktop-menu-safe-mode`). The system draws and runs that menu in the
/// app's process, so it answers while a plugin keeps the page busy for good, as the Mac's menu bar does.
pub const SAFE_MODE_COMMAND: usize = 0x0A50;

/// Windows: the `WM_SYSCOMMAND` ids of Help's other commands in the window's system menu (Alt+Space, a right-click on the title
/// bar); on Linux the same numbers key the title bar's items. The system draws and runs that menu in the app's process, so they
/// answer while a plugin keeps the page busy for good, as the Mac's Help menu does. The low four bits stay clear
/// ([`agora_platform::system_menu_command_ok`]).
pub const MANUAL_COMMAND: usize = 0x0A60;
pub const RELEASE_NOTES_COMMAND: usize = 0x0A70;

/// "Open in Safe Mode" shows the key the page already reserves for it (ADR-0114 decision 4, `window.safe-mode`); on other systems the
/// menu has no accelerators (Control belongs to terminal programs), and the page's own Ctrl+Alt+Shift+S still works.
pub fn safe_mode_accelerator(command: bool) -> Option<&'static str> {
    command.then_some("Cmd+Alt+Shift+KeyS")
}

/// "Settings…" takes the Mac's ⌘, (only the Mac bar has the item).
pub fn settings_accelerator(command: bool) -> Option<&'static str> {
    command.then_some("Cmd+Comma")
}

/// The keys of File's items (only the Mac bar has them).
pub fn file_accelerator(entry: Entry) -> Option<&'static str> {
    match entry {
        ClosePane => Some("Cmd+KeyW"),
        ReopenTab => Some("Cmd+Shift+KeyT"),
        CloseWindow => Some("Cmd+Shift+KeyW"),
        _ => None,
    }
}

/// The window's command an item runs on the hub's page (`window.__agoraCommand`, `apps/web/src/net/desktopCommand.ts`), which takes
/// these ids only.
pub fn page_command(entry: Entry) -> Option<&'static str> {
    match entry {
        ClosePane => Some("layout.close-pane"),
        ReopenTab => Some("layout.reopen"),
        Settings => Some("go.settings"),
        _ => None,
    }
}

/// The script that runs `command` on the hub's page; a page without the hook (a hub from before it) runs `otherwise`, when given.
pub fn command_script(command: &str, otherwise: Option<&str>) -> String {
    let run = format!(
        "typeof window.__agoraCommand === 'function' && window.__agoraCommand({})",
        serde_json::Value::from(command)
    );
    match otherwise {
        Some(js) => format!("if (!({run})) {{ {js} }}"),
        None => format!("{run};"),
    }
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
        assert_eq!(
            items(MAC, Top::File),
            [ClosePane, ReopenTab, Separator, CloseWindow],
            "File is a tabbed app's: the pane first, the window last"
        );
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
    fn other_systems_get_no_bar_and_safe_mode_in_the_system_menu() {
        assert!(agora_platform::system_menu_command_ok(SAFE_MODE_COMMAND));
        assert!(agora_platform::system_menu_command_ok(MANUAL_COMMAND));
        assert!(agora_platform::system_menu_command_ok(
            RELEASE_NOTES_COMMAND
        ));
        assert!(
            items(MAC, Top::Help).contains(&SafeMode),
            "the Mac keeps it in Help"
        );
        assert_eq!(safe_mode_accelerator(false), None);
        assert_eq!(safe_mode_accelerator(true), Some("Cmd+Alt+Shift+KeyS"));
        assert_eq!(settings_accelerator(false), None);
        assert_eq!(settings_accelerator(true), Some("Cmd+Comma"));
    }

    #[test]
    fn help_holds_the_manual_the_release_notes_and_safe_mode() {
        assert_eq!(
            items(MAC, Top::Help),
            [Manual, ReleaseNotes, Separator, SafeMode],
            "the manual and the release notes first, Safe Mode last (t-11056)"
        );
    }

    #[test]
    fn file_takes_the_tab_keys_and_close_window_moves_to_shift_cmd_w() {
        assert_eq!(file_accelerator(ClosePane), Some("Cmd+KeyW"));
        assert_eq!(file_accelerator(ReopenTab), Some("Cmd+Shift+KeyT"));
        assert_eq!(file_accelerator(CloseWindow), Some("Cmd+Shift+KeyW"));
        assert_eq!(file_accelerator(Quit), None);
        let keys: Vec<_> = items(MAC, Top::File)
            .into_iter()
            .filter_map(file_accelerator)
            .collect();
        assert_eq!(keys.len(), 3, "each File item has its own key");
        assert!(!keys.contains(&"Cmd+Comma") && !keys.contains(&"Cmd+Alt+Shift+KeyS"));
    }

    #[test]
    fn the_page_commands_are_the_three_the_page_takes() {
        // apps/web/src/net/desktopCommand.ts: DESKTOP_COMMANDS.
        let all: Vec<_> = MAC
            .iter()
            .flat_map(|(_, e)| e.iter())
            .filter_map(|e| page_command(*e))
            .collect();
        assert_eq!(all, ["go.settings", "layout.close-pane", "layout.reopen"]);
        assert_eq!(
            page_command(CloseWindow),
            None,
            "Close Window is the shell's"
        );
    }

    #[test]
    fn the_script_calls_the_hook_and_falls_back_only_when_given() {
        assert_eq!(
            command_script("layout.close-pane", None),
            r#"typeof window.__agoraCommand === 'function' && window.__agoraCommand("layout.close-pane");"#
        );
        assert_eq!(
            command_script("go.settings", Some("window.location.hash = '#/device';")),
            r#"if (!(typeof window.__agoraCommand === 'function' && window.__agoraCommand("go.settings"))) { window.location.hash = '#/device'; }"#
        );
    }

    #[test]
    fn every_menu_and_item_but_the_app_menu_zoom_and_separators_has_a_word() {
        for (top, entries) in MAC {
            assert_eq!(top.word().is_none(), *top == Top::App, "{top:?}");
            for e in *entries {
                assert_eq!(e.word().is_none(), matches!(e, Zoom | Separator), "{e:?}");
            }
        }
        let all = words();
        assert!(all.contains(&"desktop-menu-quit") && all.contains(&"desktop-menu-window"));
    }
}

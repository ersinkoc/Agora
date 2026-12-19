//! [`crate::add_system_menu_item`] and [`crate::rename_system_menu_item`] on Windows: items of the app's own at the end of a window's
//! system menu (Alt+Space, a right-click on the title bar), heard through a subclass of the window.

use std::ffi::c_void;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, DeleteMenu, GetMenuItemCount, GetSystemMenu, ModifyMenuW, MF_BYCOMMAND,
    MF_BYPOSITION, MF_SEPARATOR, MF_STRING, WM_NCDESTROY, WM_SYSCOMMAND,
};

/// What the subclass holds for one window: its item's command and what to do when it is chosen.
struct Item {
    command: usize,
    picked: Box<dyn Fn()>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// A subclass id per command, so two items on one window are two subclasses.
fn subclass_id(command: usize) -> usize {
    0x6167_0000 | command
}

pub(crate) fn add(window: *mut c_void, command: usize, label: &str, picked: Box<dyn Fn()>) -> bool {
    let h = window as HWND;
    if h.is_null() {
        return false;
    }
    let text = wide(label);
    // SAFETY: `h` is the caller's live window and this runs on its thread (the contract of `add_system_menu_item`): the system menu
    // and the subclass belong to that thread. The boxed item lives until the window is destroyed (`WM_NCDESTROY` frees it).
    unsafe {
        let menu = GetSystemMenu(h, 0);
        if menu.is_null()
            || AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null()) == 0
            || AppendMenuW(menu, MF_STRING, command, text.as_ptr()) == 0
        {
            return false;
        }
        let data = Box::into_raw(Box::new(Item { command, picked }));
        if SetWindowSubclass(h, Some(on_message), subclass_id(command), data as usize) == 0 {
            drop(Box::from_raw(data));
            return false;
        }
    }
    true
}

/// The app's own items at the end of a window's system menu, after one separator: the same commands the Mac's Help menu holds, so
/// they stay reachable where the system draws no menu bar (t-3979). Every command is checked
/// ([`crate::system_menu_command_ok`], and no two alike) before anything is added, so a refused command adds nothing; if the system
/// fails partway, what was added is taken away again. Each `picked` runs on the window's thread when its item is chosen. Whether the
/// items were added.
pub(crate) fn add_group(window: *mut c_void, items: Vec<crate::MenuItemSpec>) -> bool {
    let h = window as HWND;
    if h.is_null() || items.is_empty() {
        return false;
    }
    // Two items with one command would share one subclass, and the second would take the first's place.
    let alike = items
        .iter()
        .enumerate()
        .any(|(i, (command, _, _))| items[..i].iter().any(|(c, _, _)| c == command));
    if alike
        || !items
            .iter()
            .all(|(command, _, _)| crate::system_menu_command_ok(*command))
    {
        return false;
    }
    // SAFETY: `h` is the caller's live window and this runs on its thread (the contract of `add_system_menu_group`): the system
    // menu and the subclasses belong to that thread. The boxed items live until the window is destroyed (`WM_NCDESTROY` frees
    // each), or until `undo` below takes them back.
    unsafe {
        let menu = GetSystemMenu(h, 0);
        if menu.is_null() {
            return false;
        }
        let before = GetMenuItemCount(menu);
        if before < 0 {
            return false;
        }
        let mut hooked: Vec<(usize, *mut Item)> = Vec::new();
        // Takes away what this call added: its subclasses (with their boxes), then its menu entries from the end.
        let undo = |hooked: &mut Vec<(usize, *mut Item)>| {
            for (command, data) in hooked.drain(..) {
                RemoveWindowSubclass(h, Some(on_message), subclass_id(command));
                drop(Box::from_raw(data));
            }
            while GetMenuItemCount(menu) > before {
                if DeleteMenu(menu, (GetMenuItemCount(menu) - 1) as u32, MF_BYPOSITION) == 0 {
                    break;
                }
            }
        };
        if AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null()) == 0 {
            undo(&mut hooked);
            return false;
        }
        for (command, label, picked) in items {
            let text = wide(&label);
            if AppendMenuW(menu, MF_STRING, command, text.as_ptr()) == 0 {
                undo(&mut hooked);
                return false;
            }
            let data = Box::into_raw(Box::new(Item { command, picked }));
            if SetWindowSubclass(h, Some(on_message), subclass_id(command), data as usize) == 0 {
                drop(Box::from_raw(data));
                undo(&mut hooked);
                return false;
            }
            hooked.push((command, data));
        }
    }
    true
}

pub(crate) fn rename(window: *mut c_void, command: usize, label: &str) {
    let h = window as HWND;
    if h.is_null() {
        return;
    }
    let text = wide(label);
    // SAFETY: `h` is the caller's live window; an item's words change through its menu handle on any thread.
    unsafe {
        let menu = GetSystemMenu(h, 0);
        if !menu.is_null() {
            ModifyMenuW(
                menu,
                command as u32,
                MF_BYCOMMAND | MF_STRING,
                command,
                text.as_ptr(),
            );
        }
    }
}

unsafe extern "system" fn on_message(
    h: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: `data` is the box `add` made for this subclass, alive until `WM_NCDESTROY` below.
    let item = unsafe { &*(data as *const Item) };
    match msg {
        // The low four bits of a system command are the system's own.
        WM_SYSCOMMAND if wparam & 0xFFF0 == item.command => {
            (item.picked)();
            0
        }
        WM_NCDESTROY => {
            // SAFETY: the window is going and no message comes after this one, so the box is freed once.
            unsafe {
                RemoveWindowSubclass(h, Some(on_message), id);
                drop(Box::from_raw(data as *mut Item));
                DefSubclassProc(h, msg, wparam, lparam)
            }
        }
        // SAFETY: the message passes on to the window's next procedure unchanged.
        _ => unsafe { DefSubclassProc(h, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::wide;
    use std::cell::Cell;
    use std::ptr::{null, null_mut};
    use std::rc::Rc;
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetMenuItemCount, GetMenuItemID,
        GetMenuStringW, GetSystemMenu, RegisterClassW, SendMessageW, MF_BYCOMMAND, WM_SYSCOMMAND,
        WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };

    /// A real top-level window of this thread, never shown: it has a system menu as the app's window does.
    fn window() -> HWND {
        let class = wide("AgoraSystemMenuTest");
        // SAFETY: a class naming the system's own window procedure, registered once per process (a second registration fails and the
        // first stands), and a window of it on this thread.
        unsafe {
            let instance = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(DefWindowProcW),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&wc);
            let h = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                100,
                100,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            assert!(!h.is_null(), "a test window");
            h
        }
    }

    fn words(h: HWND, command: usize) -> String {
        let mut buf = [0u16; 128];
        // SAFETY: `h` is this test's live window and the buffer's length is passed with it.
        let n = unsafe {
            GetMenuStringW(
                GetSystemMenu(h, 0),
                command as u32,
                buf.as_mut_ptr(),
                buf.len() as i32,
                MF_BYCOMMAND,
            )
        };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    #[test]
    fn the_item_is_in_the_system_menu_answers_its_command_and_goes_with_the_window() {
        let h = window();
        // SAFETY: this test's live window.
        let before = unsafe { GetMenuItemCount(GetSystemMenu(h, 0)) };
        let picks = Rc::new(Cell::new(0));
        let counted = picks.clone();
        assert!(crate::add_system_menu_item(
            h as *mut _,
            0x0A50,
            "Open in Safe Mode",
            Box::new(move || counted.set(counted.get() + 1))
        ));
        // SAFETY: as above.
        assert_eq!(
            unsafe { GetMenuItemCount(GetSystemMenu(h, 0)) },
            before + 2,
            "a separator and the item, at the end"
        );
        assert_eq!(words(h, 0x0A50), "Open in Safe Mode");
        crate::rename_system_menu_item(h as *mut _, 0x0A50, "Güvenli modda aç");
        assert_eq!(words(h, 0x0A50), "Güvenli modda aç");
        // The item chosen (the system adds its own low bits to a command chosen with the mouse), and a system command of another item.
        // SAFETY: messages to this test's live window, on its thread.
        unsafe {
            SendMessageW(h, WM_SYSCOMMAND, 0x0A50, 0);
            SendMessageW(h, WM_SYSCOMMAND, 0x0A52, 0);
            SendMessageW(h, WM_SYSCOMMAND, 0x0A60, 0);
        }
        assert_eq!(
            picks.get(),
            2,
            "its own command, with or without the system's low bits, and nothing else"
        );
        assert_eq!(
            Rc::strong_count(&picks),
            2,
            "the subclass holds the callback while the window lives"
        );
        // SAFETY: this test's window, destroyed once.
        unsafe { DestroyWindow(h) };
        assert_eq!(
            Rc::strong_count(&picks),
            1,
            "the callback is freed with the window"
        );
    }

    #[test]
    fn a_command_the_system_keeps_is_refused() {
        let h = window();
        for command in [0, 0x0A51, 0xF000, 0xF060] {
            assert!(
                !crate::add_system_menu_item(h as *mut _, command, "x", Box::new(|| {})),
                "{command:#x}"
            );
        }
        // SAFETY: this test's window, destroyed once.
        unsafe { DestroyWindow(h) };
    }

    /// The three items the desktop app adds, each counting its picks.
    fn three(picks: &[Rc<Cell<u32>>; 3]) -> Vec<crate::MenuItemSpec> {
        [
            (0x0A60, "Manual"),
            (0x0A70, "Release notes"),
            (0x0A50, "Open in Safe Mode"),
        ]
        .into_iter()
        .zip(picks.iter().cloned())
        .map(|((command, label), counted)| {
            let picked: Box<dyn Fn()> = Box::new(move || counted.set(counted.get() + 1));
            (command, label.to_string(), picked)
        })
        .collect()
    }

    #[test]
    fn a_group_is_one_separator_and_its_items_each_answers_and_all_go_with_the_window() {
        let h = window();
        // SAFETY: this test's live window, on its thread.
        let (menu, before) = unsafe {
            let menu = GetSystemMenu(h, 0);
            (menu, GetMenuItemCount(menu))
        };
        let picks: [Rc<Cell<u32>>; 3] = Default::default();
        assert!(crate::add_system_menu_group(h as *mut _, three(&picks)));
        // SAFETY: as above.
        unsafe {
            assert_eq!(
                GetMenuItemCount(menu),
                before + 4,
                "a separator and three items, at the end"
            );
            assert_eq!(GetMenuItemID(menu, before), 0, "the separator first");
            for (at, command) in [0x0A60, 0x0A70, 0x0A50].into_iter().enumerate() {
                assert_eq!(
                    GetMenuItemID(menu, before + 1 + at as i32) as usize,
                    command
                );
            }
        }
        assert_eq!(words(h, 0x0A70), "Release notes");
        crate::rename_system_menu_item(h as *mut _, 0x0A70, "Sürüm notları");
        assert_eq!(words(h, 0x0A70), "Sürüm notları");
        // SAFETY: messages to this test's live window, on its thread.
        unsafe {
            SendMessageW(h, WM_SYSCOMMAND, 0x0A60, 0);
            SendMessageW(h, WM_SYSCOMMAND, 0x0A72, 0);
            SendMessageW(h, WM_SYSCOMMAND, 0x0A50, 0);
            SendMessageW(h, WM_SYSCOMMAND, 0x0A50, 0);
            SendMessageW(h, WM_SYSCOMMAND, 0x0A80, 0);
        }
        assert_eq!(
            picks.each_ref().map(|p| p.get()),
            [1, 1, 2],
            "each item its own command, with or without the system's low bits, and nothing else"
        );
        assert!(
            picks.iter().all(|p| Rc::strong_count(p) == 2),
            "held while the window lives"
        );
        // SAFETY: this test's window, destroyed once.
        unsafe { DestroyWindow(h) };
        assert!(
            picks.iter().all(|p| Rc::strong_count(p) == 1),
            "freed with the window"
        );
    }

    #[test]
    fn a_group_with_a_refused_or_a_repeated_command_adds_nothing() {
        let h = window();
        // SAFETY: this test's live window.
        let count = || unsafe { GetMenuItemCount(GetSystemMenu(h, 0)) };
        let before = count();
        let refused: Vec<crate::MenuItemSpec> = vec![
            (0x0A90, "x".into(), Box::new(|| {})),
            (0xF060, "y".into(), Box::new(|| {})),
        ];
        assert!(!crate::add_system_menu_group(h as *mut _, refused));
        let repeated: Vec<crate::MenuItemSpec> = vec![
            (0x0A90, "x".into(), Box::new(|| {})),
            (0x0A90, "y".into(), Box::new(|| {})),
        ];
        assert!(!crate::add_system_menu_group(h as *mut _, repeated));
        assert!(!crate::add_system_menu_group(h as *mut _, Vec::new()));
        assert_eq!(count(), before);
        // SAFETY: this test's window, destroyed once.
        unsafe { DestroyWindow(h) };
    }

    #[test]
    fn a_group_the_system_refuses_partway_is_taken_away_again() {
        // A window's subclass can be set only on its own thread: from another thread the menu entries go in and the first subclass
        // fails, the failure partway this undoes.
        let h = window();
        // SAFETY: this test's live window.
        let count = || unsafe { GetMenuItemCount(GetSystemMenu(h, 0)) };
        let before = count();
        let raw = h as usize;
        let freed = std::thread::spawn(move || {
            let picks: [Rc<Cell<u32>>; 3] = Default::default();
            let added = crate::add_system_menu_group(raw as *mut _, three(&picks));
            (added, picks.iter().all(|p| Rc::strong_count(p) == 1))
        })
        .join()
        .unwrap_or((true, false));
        assert_eq!(freed, (false, true), "refused, and every callback freed");
        assert_eq!(count(), before, "the separator and the item are gone again");
        // SAFETY: this test's window, destroyed once.
        unsafe { DestroyWindow(h) };
    }
}

//! [`crate::add_system_menu_item`] and [`crate::rename_system_menu_item`] on Windows: items of the app's own at the end of a window's
//! system menu (Alt+Space, a right-click on the title bar), heard through a subclass of the window.

use std::ffi::c_void;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, GetSystemMenu, ModifyMenuW, MF_BYCOMMAND, MF_SEPARATOR, MF_STRING, WM_NCDESTROY,
    WM_SYSCOMMAND,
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
/// ([`crate::system_menu_command_ok`]) before anything is added, so a refused command adds nothing; each `picked` runs on the
/// window's thread when its item is chosen. Whether the items were added.
pub(crate) fn add_group(window: *mut c_void, items: Vec<crate::MenuItemSpec>) -> bool {
    let h = window as HWND;
    if h.is_null() || items.is_empty() {
        return false;
    }
    if !items
        .iter()
        .all(|(command, _, _)| crate::system_menu_command_ok(*command))
    {
        return false;
    }
    // SAFETY: `h` is the caller's live window and this runs on its thread (the contract of `add_system_menu_group`): the system
    // menu and the subclasses belong to that thread. The boxed items live until the window is destroyed (`WM_NCDESTROY` frees
    // each).
    unsafe {
        let menu = GetSystemMenu(h, 0);
        if menu.is_null() || AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null()) == 0 {
            return false;
        }
        for (command, label, picked) in items {
            let text = wide(&label);
            if AppendMenuW(menu, MF_STRING, command, text.as_ptr()) == 0 {
                return false;
            }
            let data = Box::into_raw(Box::new(Item { command, picked }));
            if SetWindowSubclass(h, Some(on_message), subclass_id(command), data as usize) == 0 {
                drop(Box::from_raw(data));
                return false;
            }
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
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetMenuItemCount, GetMenuStringW,
        GetSystemMenu, RegisterClassW, SendMessageW, MF_BYCOMMAND, WM_SYSCOMMAND, WNDCLASSW,
        WS_OVERLAPPEDWINDOW,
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
}

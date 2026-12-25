//! [`crate::add_title_bar_menu_items`] and [`crate::rename_title_bar_menu_item`] on Linux: the app's own items in the menu GTK draws
//! at the start of the window's title bar (ADR-0048 Amendment E item 7, t-4131; several items since t-11056).
//!
//! The items are the app's GTK application menu. Where GTK draws the title bar itself (GNOME on Wayland, the desktop app's case), it
//! shows that menu as a button at the title bar's start, in the slot the desktop's button layout names `appmenu`: the title bar keeps
//! its height (37 px under GNOME 50, measured with and without the menu) and stays GTK's own, so the window manager's keys, its
//! window menu and a double-click work as before. Where the window manager draws the frame (X11, or a desktop that asks for
//! server-side frames), GTK would show the menu as a menu bar inside the window instead; the windows' `show-menubar` is turned off,
//! so there nothing appears.
//!
//! No GTK is linked here: the node and the hub link this crate and never load GTK. The few GLib, GIO and GTK 3 functions are looked
//! up in the running process (`dlsym`), so in a process without GTK 3 (the node, a GTK 4 app) nothing is added and nothing happens.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Mutex;

use crate::MenuItemSpec;

/// The prefix of the action each item runs, in the application's action map (`app.` is its prefix in a menu); the item's id follows.
const ACTION: &str = "agora-title-bar-item";

/// The menu that was set as the application menu, kept for [`rename`]. Only the GTK main thread touches it (the contract of both).
static MENU: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

/// The items the menu holds, in order, each with its id ([`rename`] finds its item by id). Only the GTK main thread touches them (the
/// contract of both functions), and an entry is there exactly when its item was appended to the menu.
static ITEMS: Mutex<Vec<Item>> = Mutex::new(Vec::new());

struct Item {
    id: usize,
    label: CString,
}

type GType = usize;

/// The functions used, as found in the process.
struct Gtk {
    application_get_default: unsafe extern "C" fn() -> *mut c_void,
    gtk_application_get_type: unsafe extern "C" fn() -> GType,
    gtk_application_window_get_type: unsafe extern "C" fn() -> GType,
    type_check_instance_is_a: unsafe extern "C" fn(*mut c_void, GType) -> c_int,
    set_app_menu: unsafe extern "C" fn(*mut c_void, *mut c_void),
    get_windows: unsafe extern "C" fn(*mut c_void) -> *mut GList,
    set_show_menubar: unsafe extern "C" fn(*mut c_void, c_int),
    menu_new: unsafe extern "C" fn() -> *mut c_void,
    menu_append: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char),
    menu_remove_all: unsafe extern "C" fn(*mut c_void),
    simple_action_new: unsafe extern "C" fn(*const c_char, *const c_void) -> *mut c_void,
    action_map_add_action: unsafe extern "C" fn(*mut c_void, *mut c_void),
    signal_connect_data: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const c_void,
        *mut c_void,
        *const c_void,
        c_int,
    ) -> std::ffi::c_ulong,
}

#[repr(C)]
pub(crate) struct GList {
    pub(crate) data: *mut c_void,
    pub(crate) next: *mut GList,
    prev: *mut GList,
}

/// Looks one function up in the process, as the type the caller names.
///
/// # Safety
/// `T` must be the function pointer type of the C function named `name`.
pub(crate) unsafe fn find<T: Copy>(name: &CStr) -> Option<T> {
    // SAFETY: `dlsym` with `RTLD_DEFAULT` only reads the process's loaded symbol tables; `name` is NUL-terminated.
    let p = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    if p.is_null() {
        return None;
    }
    debug_assert_eq!(std::mem::size_of::<T>(), std::mem::size_of::<*mut c_void>());
    // SAFETY: the caller names the function's own type, and a function pointer has the size of a data pointer here (asserted above).
    Some(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&p) })
}

impl Gtk {
    fn load() -> Option<Gtk> {
        // SAFETY: each type below is the C declaration of the function it names (GLib 2, GIO 2, GTK 3).
        unsafe {
            Some(Gtk {
                application_get_default: find(c"g_application_get_default")?,
                gtk_application_get_type: find(c"gtk_application_get_type")?,
                gtk_application_window_get_type: find(c"gtk_application_window_get_type")?,
                type_check_instance_is_a: find(c"g_type_check_instance_is_a")?,
                set_app_menu: find(c"gtk_application_set_app_menu")?,
                get_windows: find(c"gtk_application_get_windows")?,
                set_show_menubar: find(c"gtk_application_window_set_show_menubar")?,
                menu_new: find(c"g_menu_new")?,
                menu_append: find(c"g_menu_append")?,
                menu_remove_all: find(c"g_menu_remove_all")?,
                simple_action_new: find(c"g_simple_action_new")?,
                action_map_add_action: find(c"g_action_map_add_action")?,
                signal_connect_data: find(c"g_signal_connect_data")?,
            })
        }
    }

    /// The process's GTK application, if it has one.
    fn application(&self) -> Option<*mut c_void> {
        // SAFETY: both are plain getters of GLib's type system and GIO's default application, called on the main thread.
        unsafe {
            let app = (self.application_get_default)();
            (!app.is_null()
                && (self.type_check_instance_is_a)(app, (self.gtk_application_get_type)()) != 0)
                .then_some(app)
        }
    }
}

/// The action of item `id`, with the `app.` prefix a menu item names it by. The prefix is fixed ASCII and the id is a number, so the
/// name cannot hold a NUL and the fallback is unreachable; an empty name is refused by GAction at runtime, so a bug shows as a
/// refused item, never as a panic.
fn action_name(id: usize) -> CString {
    // Unreachable fallback: a fixed prefix and a number hold no NUL.
    CString::new(format!("{ACTION}-{id}")).unwrap_or_default()
}

/// The same action, as a menu item names it.
fn detailed_action(id: usize) -> CString {
    // Unreachable fallback: a fixed prefix and a number hold no NUL.
    CString::new(format!("app.{ACTION}-{id}")).unwrap_or_default()
}

/// What an action runs: the caller's closure, kept for the life of the process. A panic in it ends the process here (the
/// `extern "C"` boundary), which the desktop app's `open_safe` accepts.
unsafe extern "C" fn activated(_action: *mut c_void, _parameter: *mut c_void, data: *mut c_void) {
    // SAFETY: `data` is the leaked `Box<Box<dyn Fn()>>` from `add`, never freed, and GTK calls this on its main thread only.
    let picked = unsafe { &*(data as *const Box<dyn Fn()>) };
    picked();
}

/// # Safety
/// On the GTK main thread only (the contract of [`crate::add_title_bar_menu_items`]).
pub(crate) unsafe fn add(items: Vec<MenuItemSpec>) -> bool {
    if items.is_empty() {
        return false;
    }
    // Checked before anything is added: every id is new (against the items already there and within the batch) and every label is
    // a C string.
    {
        let Ok(known) = ITEMS.lock() else {
            return false;
        };
        for (id, label, _) in &items {
            if label.contains('\0')
                || known.iter().any(|k| k.id == *id)
                || items.iter().filter(|(other, _, _)| other == id).count() > 1
            {
                return false;
            }
        }
    }
    let Some(gtk) = Gtk::load() else {
        return false;
    };
    let Some(app) = gtk.application() else {
        return false;
    };
    let is_new = MENU.load(Ordering::Acquire).is_null();
    // SAFETY: on the GTK main thread (the contract of `add_title_bar_menu_items`), with the application found above; every pointer
    // passed is live: the new actions and menu are owned by the application once added and set, and `MENU` keeps a reference of its
    // own. Actions and their closures are left on purpose (the map takes its own reference); a menu that could not be made leaves
    // the actions registered, as the single-item form did.
    unsafe {
        let menu = if is_new {
            let menu = (gtk.menu_new)();
            if menu.is_null() {
                return false;
            }
            // Where the window manager draws the frame, GTK would show the menu as a menu bar inside the window: not wanted.
            let mut w = (gtk.get_windows)(app);
            while !w.is_null() {
                let window = (*w).data;
                if (gtk.type_check_instance_is_a)(window, (gtk.gtk_application_window_get_type)())
                    != 0
                {
                    (gtk.set_show_menubar)(window, 0);
                }
                w = (*w).next;
            }
            (gtk.set_app_menu)(app, menu);
            MENU.store(menu, Ordering::Release);
            menu
        } else {
            MENU.load(Ordering::Acquire)
        };
        let Ok(mut known) = ITEMS.lock() else {
            return false;
        };
        for (id, label, picked) in items {
            let name = action_name(id);
            let action = (gtk.simple_action_new)(name.as_ptr(), std::ptr::null());
            if action.is_null() {
                return false;
            }
            let data = Box::into_raw(Box::new(picked)) as *mut c_void;
            (gtk.signal_connect_data)(
                action,
                c"activate".as_ptr(),
                activated as *const c_void,
                data,
                std::ptr::null(),
                0,
            );
            (gtk.action_map_add_action)(app, action);
            let detailed = detailed_action(id);
            // The label was checked for a NUL above, so this cannot fail; a refusal keeps the item off the menu.
            let Ok(text) = CString::new(label) else {
                return false;
            };
            (gtk.menu_append)(menu, text.as_ptr(), detailed.as_ptr());
            known.push(Item {
                id,
                label: text.clone(),
            });
        }
    }
    true
}

/// # Safety
/// On the GTK main thread only (the contract of [`crate::rename_title_bar_menu_item`]).
pub(crate) unsafe fn rename(id: usize, label: &str) {
    let Ok(text) = CString::new(label) else {
        return;
    };
    let Some(gtk) = Gtk::load() else {
        return;
    };
    let menu = MENU.load(Ordering::Acquire);
    if menu.is_null() {
        return;
    }
    let Ok(mut known) = ITEMS.lock() else {
        return;
    };
    let Some(item) = known.iter_mut().find(|k| k.id == id) else {
        return;
    };
    item.label = text.clone();
    // SAFETY: `menu` is the menu `add` made and set, never freed; on the GTK main thread (the contract of both).
    unsafe {
        (gtk.menu_remove_all)(menu);
        for k in known.iter() {
            (gtk.menu_append)(menu, k.label.as_ptr(), detailed_action(k.id).as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_process_without_gtk_gets_no_items_and_no_rename() {
        // The test binary links no GTK: nothing is found, nothing is added, the closures are dropped unrun, and a rename does
        // nothing.
        let ran = std::rc::Rc::new(std::cell::Cell::new(false));
        let seen = ran.clone();
        // SAFETY: the test's own thread; with no GTK in the process nothing GTK is called.
        assert!(!unsafe {
            super::add(vec![(
                0x0A50,
                "Open in Safe Mode".to_string(),
                Box::new(move || seen.set(true)) as Box<dyn Fn()>,
            )])
        });
        unsafe { super::rename(0x0A50, "Güvenli modda aç") };
        assert!(!ran.get());
        assert!(super::MENU
            .load(std::sync::atomic::Ordering::Acquire)
            .is_null());
    }

    #[test]
    fn a_label_with_a_nul_is_refused_and_so_is_a_repeated_id() {
        // SAFETY: the test's own thread; the labels and ids are refused before anything else is looked up.
        assert!(!unsafe {
            super::add(vec![(
                1,
                "a\0b".to_string(),
                Box::new(|| {}) as Box<dyn Fn()>,
            )])
        });
        assert!(!unsafe {
            super::add(vec![
                (2, "Manual".to_string(), Box::new(|| {}) as Box<dyn Fn()>),
                (2, "Notes".to_string(), Box::new(|| {}) as Box<dyn Fn()>),
            ])
        });
    }

    #[test]
    fn the_action_names_carry_their_ids() {
        assert_eq!(
            super::action_name(0x0A60).to_bytes(),
            b"agora-title-bar-item-2656"
        );
        assert_eq!(
            super::detailed_action(0x0A60).to_bytes(),
            b"app.agora-title-bar-item-2656"
        );
    }
}

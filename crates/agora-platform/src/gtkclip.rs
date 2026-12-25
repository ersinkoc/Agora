//! [`crate::watch_image_key`] and [`crate::read_clipboard_png`] on Linux: the app's own reading of an image on the clipboard, after a press
//! of the image key that GTK itself saw (ADR-0204). WebKitGTK gives its page no clipboard, and the app does not change that.
//!
//! As in [`crate::gtkmenu`], no GTK is linked here: the functions are looked up in the running process, so in a node or a hub nothing is
//! found and nothing happens.

use std::ffi::{c_char, c_int, c_uchar, c_uint, c_ulong, c_void, CStr};

use crate::gtkmenu::{find, GList};
use crate::ClipboardPng;

/// `GdkAtom`: a pointer that is never followed.
type Atom = *mut c_void;

/// What a clipboard answers a request with: the clipboard, the data (never null, a negative length for "nothing"), the caller's own.
type Received = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void);

const PNG: &str = "image/png";

/// Modifiers of a key event (`GdkModifierType`): Shift, Ctrl, Super as X11 says it, AltGr, Super and Hyper as GDK says them.
/// Not Meta: many keyboards say it together with Alt.
const OTHERS: c_uint = 1 | 1 << 2 | 1 << 6 | 1 << 7 | 1 << 26 | 1 << 27;
const ALT: c_uint = 1 << 3;

/// The start of every `GdkEvent`, as GDK 3 declares it.
#[repr(C)]
struct EventAny {
    kind: c_int,
    window: *mut c_void,
    /// Not zero for an event another program sent to the window.
    sent: i8,
}

/// Whether a key of value `key` with the modifiers `state` is the image key: Alt+V, alone.
fn is_image_key(key: c_uint, state: c_uint) -> bool {
    is_v(key) && state & ALT != 0 && state & OTHERS == 0
}

fn is_v(key: c_uint) -> bool {
    key == c_uint::from(b'v') || key == c_uint::from(b'V')
}

/// Whether what the clipboard offers is an image to read: a PNG, and neither plain text in any form nor a password manager's mark.
fn offers_only_an_image<S: AsRef<str>>(formats: &[S]) -> bool {
    let held_back = |f: &str| {
        let f = f.to_ascii_lowercase();
        f.starts_with("text/plain")
            || ["utf8_string", "string", "text", "compound_text"].contains(&f.as_str())
            || f.contains("passwordmanager")
    };
    formats.iter().any(|f| f.as_ref() == PNG) && !formats.iter().any(|f| held_back(f.as_ref()))
}

/// The bytes of a clipboard as an answer: a PNG by its first bytes, of at most `max`.
fn png(bytes: &[u8], max: usize) -> ClipboardPng {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        ClipboardPng::None
    } else if bytes.len() > max {
        ClipboardPng::TooLarge
    } else {
        ClipboardPng::Png(bytes.to_vec())
    }
}

/// The functions used, as found in the process.
#[derive(Clone, Copy)]
struct Gtk {
    application_get_default: unsafe extern "C" fn() -> *mut c_void,
    gtk_application_get_type: unsafe extern "C" fn() -> usize,
    type_check_instance_is_a: unsafe extern "C" fn(*mut c_void, usize) -> c_int,
    get_windows: unsafe extern "C" fn(*mut c_void) -> *mut GList,
    signal_connect_data: unsafe extern "C" fn(
        *mut c_void,
        *const c_char,
        *const c_void,
        *mut c_void,
        *const c_void,
        c_int,
    ) -> c_ulong,
    event_keyval: unsafe extern "C" fn(*const c_void, *mut c_uint) -> c_int,
    event_state: unsafe extern "C" fn(*const c_void, *mut c_uint) -> c_int,
    event_time: unsafe extern "C" fn(*const c_void) -> u32,
    display: unsafe extern "C" fn() -> *mut c_void,
    clipboard: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    request: unsafe extern "C" fn(*mut c_void, Atom, Received, *mut c_void),
    atom: unsafe extern "C" fn(*const c_char, c_int) -> Atom,
    atom_name: unsafe extern "C" fn(Atom) -> *mut c_char,
    formats: unsafe extern "C" fn(*const c_void, *mut *mut Atom, *mut c_int) -> c_int,
    data: unsafe extern "C" fn(*const c_void, *mut c_int) -> *const c_uchar,
    free: unsafe extern "C" fn(*mut c_void),
}

impl Gtk {
    fn load() -> Option<Gtk> {
        // SAFETY: each type above is the C declaration of the function it names (GLib 2, GIO 2, GDK 3, GTK 3).
        unsafe {
            Some(Gtk {
                application_get_default: find(c"g_application_get_default")?,
                gtk_application_get_type: find(c"gtk_application_get_type")?,
                type_check_instance_is_a: find(c"g_type_check_instance_is_a")?,
                get_windows: find(c"gtk_application_get_windows")?,
                signal_connect_data: find(c"g_signal_connect_data")?,
                event_keyval: find(c"gdk_event_get_keyval")?,
                event_state: find(c"gdk_event_get_state")?,
                event_time: find(c"gdk_event_get_time")?,
                display: find(c"gdk_display_get_default")?,
                clipboard: find(c"gtk_clipboard_get_default")?,
                request: find(c"gtk_clipboard_request_contents")?,
                atom: find(c"gdk_atom_intern")?,
                atom_name: find(c"gdk_atom_name")?,
                formats: find(c"gtk_selection_data_get_targets")?,
                data: find(c"gtk_selection_data_get_data_with_length")?,
                free: find(c"g_free")?,
            })
        }
    }

    /// The formats in a clipboard's answer to `TARGETS`; none when it gave none.
    ///
    /// # Safety
    /// `answer` is the `GtkSelectionData` GTK handed to a [`Received`], during that call.
    unsafe fn names(&self, answer: *const c_void) -> Vec<String> {
        let mut atoms: *mut Atom = std::ptr::null_mut();
        let mut n: c_int = 0;
        // SAFETY: GTK fills both on success; the list and each name are then ours to free, once.
        unsafe {
            if (self.formats)(answer, &mut atoms, &mut n) == 0 || atoms.is_null() {
                return Vec::new();
            }
            let count = usize::try_from(n).unwrap_or(0);
            let names = std::slice::from_raw_parts(atoms, count)
                .iter()
                .filter_map(|a| {
                    let name = (self.atom_name)(*a);
                    (!name.is_null()).then(|| {
                        let text = CStr::from_ptr(name).to_string_lossy().into_owned();
                        (self.free)(name.cast());
                        text
                    })
                })
                .collect();
            (self.free)(atoms.cast());
            names
        }
    }
}

/// The watcher of one window: what it tells, and the functions it reads an event with.
struct Watch {
    gtk: Gtk,
    told: std::rc::Rc<dyn Fn(bool, u32)>,
}

/// Every key pressed and released in a window. Always answers 0, "go on": the page gets the key as before.
unsafe extern "C" fn key(_window: *mut c_void, event: *mut c_void, data: *mut c_void) -> c_int {
    /// `GDK_KEY_PRESS`; the other signal is the release.
    const PRESS: c_int = 8;
    if event.is_null() {
        return 0;
    }
    // SAFETY: `data` is the leaked `Watch` from `watch`, and `event` GTK's own live key event, both on the GTK main thread.
    unsafe {
        let watch = &*(data as *const Watch);
        let any = &*(event as *const EventAny);
        let (mut value, mut state) = (0, 0);
        if any.sent != 0 || (watch.gtk.event_keyval)(event, &mut value) == 0 {
            return 0;
        }
        let _ = (watch.gtk.event_state)(event, &mut state);
        if any.kind == PRESS {
            if is_image_key(value, state) {
                (watch.told)(true, (watch.gtk.event_time)(event));
            }
        } else if is_v(value) {
            (watch.told)(false, (watch.gtk.event_time)(event));
        }
    }
    0
}

/// # Safety
/// On the GTK main thread only (the contract of [`crate::watch_image_key`]).
pub(crate) unsafe fn watch(told: Box<dyn Fn(bool, u32)>) -> bool {
    let Some(gtk) = Gtk::load() else {
        return false;
    };
    let told: std::rc::Rc<dyn Fn(bool, u32)> = told.into();
    let mut any = false;
    // SAFETY: on the GTK main thread; the list is GTK's own and only read, and each `Watch` is left on purpose, for the process's life.
    unsafe {
        let app = (gtk.application_get_default)();
        if app.is_null()
            || (gtk.type_check_instance_is_a)(app, (gtk.gtk_application_get_type)()) == 0
        {
            return false;
        }
        let mut w = (gtk.get_windows)(app);
        while !w.is_null() {
            for signal in [c"key-press-event", c"key-release-event"] {
                let watch = Box::into_raw(Box::new(Watch {
                    gtk,
                    told: std::rc::Rc::clone(&told),
                }));
                any |= (gtk.signal_connect_data)(
                    (*w).data,
                    signal.as_ptr(),
                    key as *const c_void,
                    watch.cast(),
                    std::ptr::null(),
                    0,
                ) != 0;
            }
            w = (*w).next;
        }
    }
    any
}

/// One reading under way: handed from the first request to the second, and dropped with the answer.
struct Reading {
    gtk: Gtk,
    max: usize,
    done: Box<dyn FnOnce(ClipboardPng) + Send>,
}

/// # Safety
/// On the GTK main thread only (the contract of [`crate::read_clipboard_png`]).
pub(crate) unsafe fn read(max: usize, done: Box<dyn FnOnce(ClipboardPng) + Send>) {
    let Some(gtk) = Gtk::load() else {
        return done(ClipboardPng::None);
    };
    // SAFETY: on the GTK main thread; the reading is owned by the callback, which GTK runs exactly once per request.
    unsafe {
        let display = (gtk.display)();
        if display.is_null() {
            return done(ClipboardPng::None);
        }
        let clipboard = (gtk.clipboard)(display);
        if clipboard.is_null() {
            return done(ClipboardPng::None);
        }
        let reading = Box::into_raw(Box::new(Reading { gtk, max, done }));
        let formats = (gtk.atom)(c"TARGETS".as_ptr(), 0);
        (gtk.request)(clipboard, formats, offered, reading.cast());
    }
}

/// The clipboard said what it offers: only an image is asked for, anything else is not read.
unsafe extern "C" fn offered(clipboard: *mut c_void, answer: *mut c_void, data: *mut c_void) {
    // SAFETY: `data` is the `Reading` this request owns; `answer` is live during this call; on the GTK main thread.
    unsafe {
        let reading = Box::from_raw(data as *mut Reading);
        let gtk = reading.gtk;
        if answer.is_null() || !offers_only_an_image(&gtk.names(answer)) {
            return (reading.done)(ClipboardPng::None);
        }
        let format = (gtk.atom)(c"image/png".as_ptr(), 0);
        (gtk.request)(clipboard, format, read_it, Box::into_raw(reading).cast());
    }
}

/// The image's bytes, copied out of GTK's own.
unsafe extern "C" fn read_it(_clipboard: *mut c_void, answer: *mut c_void, data: *mut c_void) {
    // SAFETY: as in `offered`; the bytes are GTK's for this call, `n` of them, and a negative length means none.
    unsafe {
        let reading = Box::from_raw(data as *mut Reading);
        let mut n: c_int = 0;
        let bytes = if answer.is_null() {
            std::ptr::null()
        } else {
            (reading.gtk.data)(answer, &mut n)
        };
        let said = match usize::try_from(n) {
            Ok(n) if !bytes.is_null() => png(std::slice::from_raw_parts(bytes, n), reading.max),
            _ => ClipboardPng::None,
        };
        (reading.done)(said);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_alt_and_v_alone_is_the_image_key() {
        let (v, upper) = (u32::from(b'v'), u32::from(b'V'));
        const LOCK: u32 = 1 << 1;
        const NUM: u32 = 1 << 4;
        const META: u32 = 1 << 28;
        for (key, state) in [(v, ALT), (upper, ALT | LOCK), (v, ALT | NUM | META)] {
            assert!(is_image_key(key, state), "{key} {state:x}");
        }
        for (key, state) in [
            (v, 0),
            (v, 1 << 2),
            (upper, ALT | 1),
            (v, ALT | 1 << 2),
            (v, ALT | 1 << 6),
            (v, ALT | 1 << 7),
            (v, ALT | 1 << 26),
            (u32::from(b'c'), ALT),
        ] {
            assert!(!is_image_key(key, state), "{key} {state:x}");
        }
    }

    #[test]
    fn a_clipboard_with_any_plain_text_offers_no_image() {
        assert!(offers_only_an_image(&["TARGETS", "image/png", "image/bmp"]));
        // A browser's "copy image" says where it came from in HTML; that is no text to paste.
        assert!(offers_only_an_image(&["text/html", "image/png"]));
        for text in [
            "text/plain",
            "text/plain;charset=utf-8",
            "UTF8_STRING",
            "STRING",
            "TEXT",
            "COMPOUND_TEXT",
            "x-kde-passwordManagerHint",
        ] {
            assert!(!offers_only_an_image(&[text, "image/png"]), "{text}");
        }
        assert!(!offers_only_an_image(&["image/jpeg"]));
        assert!(!offers_only_an_image::<&str>(&[]));
    }

    #[test]
    fn only_a_png_within_the_limit_is_an_answer() {
        let mut image = b"\x89PNG\r\n\x1a\n".to_vec();
        image.resize(20, 7);
        assert_eq!(png(&image, 20), ClipboardPng::Png(image.clone()));
        assert_eq!(png(&image, 19), ClipboardPng::TooLarge);
        assert_eq!(png(b"my password", 20), ClipboardPng::None);
        assert_eq!(png(b"", 20), ClipboardPng::None);
    }

    #[test]
    fn a_process_without_gtk_watches_nothing_and_reads_nothing() {
        let (tx, rx) = std::sync::mpsc::channel();
        // SAFETY: the test's own thread; with no GTK in the process nothing GTK is called.
        unsafe {
            assert!(!watch(Box::new(|_, _| {})));
            read(10, Box::new(move |said| drop(tx.send(said))));
        }
        assert_eq!(rx.recv(), Ok(ClipboardPng::None));
    }
}

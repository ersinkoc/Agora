//! t-13191: what became of a file the window saved. A browser shows a download itself; WKWebView and WebKitGTK put the file into the
//! Downloads folder, or fail, without a word. The shell tells the page (`__agoraSaved`), which says it in the window's notice. WebView2
//! shows its own list of downloads, so Windows is left as it is.
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;

/// Downloads begun and not ended yet, by address: on macOS the end of one names no file. The oldest is forgotten past the limit.
const OPEN: usize = 32;

#[derive(Default)]
pub struct Saves(Mutex<Vec<(String, PathBuf)>>);

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Saved {
    /// The file's name as it was saved (a second `a.txt` is `a (1).txt`).
    name: String,
    /// The folder's own name, not its path.
    folder: String,
    ok: bool,
}

impl Saves {
    /// A download begins, into `file`. WKWebView never reports the end of one whose folder is not there (measured on macOS 27.2.1), so
    /// the folder is made first; when it cannot be, the download is not begun and the answer says what to tell.
    pub fn began(&self, url: &str, file: &Path) -> Result<(), Option<Saved>> {
        // Only a full path says where it goes; anything else is the webview's own business, as before.
        let folder = file.parent().filter(|_| file.is_absolute());
        // One level only: `~/Downloads` in a home that is there, never a whole path of folders.
        if folder.is_some_and(|d| !d.is_dir() && std::fs::create_dir(d).is_err()) {
            return Err(Saved::of(file, false));
        }
        let mut open = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if open.len() >= OPEN {
            open.remove(0);
        }
        open.push((url.to_string(), file.to_path_buf()));
        Ok(())
    }

    /// `None` for one that was not seen to begin: there is no name to say.
    pub fn ended(&self, url: &str, ok: bool) -> Option<Saved> {
        let mut open = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let at = open.iter().position(|(u, _)| u == url)?;
        let (_, file) = open.remove(at);
        Saved::of(&file, ok)
    }
}

impl Saved {
    /// `None` when the path names no file or no folder: there is nothing to say then.
    fn of(file: &Path, ok: bool) -> Option<Self> {
        let word = |p: Option<&std::ffi::OsStr>| p.map(|s| s.to_string_lossy().into_owned());
        Some(Saved {
            name: word(file.file_name())?,
            folder: word(file.parent().and_then(Path::file_name))?,
            ok,
        })
    }

    /// The call into the page, as a drop's: the value is JSON, so a file's name stays data. A page of an older hub ignores it.
    pub fn script(&self) -> Option<String> {
        let json = serde_json::to_string(self).ok()?;
        Some(format!(
            "typeof window.__agoraSaved === 'function' && window.__agoraSaved({json});"
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// A folder named `Downloads` of this test's own, removed when dropped.
    struct Downloads(PathBuf);
    impl Drop for Downloads {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }
    fn downloads(test: &str) -> Downloads {
        let d = std::env::temp_dir()
            .join(format!("agora-saved-{test}-{}", std::process::id()))
            .join("Downloads");
        std::fs::create_dir_all(&d).unwrap();
        Downloads(d)
    }

    #[test]
    fn the_end_of_a_download_is_told_with_the_name_it_was_saved_under() {
        let (d, saves) = (downloads("end"), Saves::default());
        assert_eq!(saves.began("blob:1", &d.0.join("theme (1).json")), Ok(()));
        assert_eq!(saves.began("blob:2", &d.0.join("it's \"b\".md")), Ok(()));
        let bad = saves.ended("blob:2", false).unwrap();
        assert_eq!(
            bad.script().unwrap(),
            "typeof window.__agoraSaved === 'function' && window.__agoraSaved({\"name\":\"it's \\\"b\\\".md\",\"folder\":\"Downloads\",\"ok\":false});"
        );
        let good = saves.ended("blob:1", true).unwrap();
        assert_eq!((good.name.as_str(), good.ok), ("theme (1).json", true));
        // Told once, and only for one that began here.
        assert_eq!(saves.ended("blob:1", true), None);
        assert_eq!(saves.ended("blob:3", true), None);
    }

    #[test]
    fn a_missing_folder_is_made_and_one_that_cannot_be_is_told_at_once() {
        let (d, saves) = (downloads("missing"), Saves::default());
        std::fs::remove_dir(&d.0).unwrap();
        assert_eq!(saves.began("blob:1", &d.0.join("a.md")), Ok(()));
        assert!(d.0.is_dir());
        // A file in the folder's place.
        std::fs::remove_dir(&d.0).unwrap();
        std::fs::write(&d.0, "").unwrap();
        let told = saves
            .began("blob:2", &d.0.join("b.md"))
            .unwrap_err()
            .unwrap();
        assert_eq!(
            (told.name.as_str(), told.folder.as_str(), told.ok),
            ("b.md", "Downloads", false)
        );
        assert_eq!(saves.ended("blob:2", false), None, "not told twice");
    }

    #[test]
    fn a_path_that_names_no_folder_is_neither_refused_nor_told() {
        let saves = Saves::default();
        for (url, file) in [("blob:1", "a.txt"), ("blob:2", "")] {
            assert_eq!(saves.began(url, Path::new(file)), Ok(()), "{file:?}");
            assert_eq!(saves.ended(url, true), None, "{file:?}");
        }
    }

    #[test]
    fn downloads_that_never_end_do_not_pile_up() {
        let (d, saves) = (downloads("pile"), Saves::default());
        for i in 0..OPEN + 5 {
            assert_eq!(saves.began(&format!("blob:{i}"), &d.0.join("x")), Ok(()));
        }
        assert_eq!(saves.0.lock().unwrap().len(), OPEN);
        assert_eq!(saves.ended("blob:4", true), None);
        assert!(saves.ended("blob:5", true).is_some());
    }
}

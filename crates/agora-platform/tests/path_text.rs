//! `same_path_text` (t-2808): two paths as written, compared as this system compares names, with no lookup.

use std::path::Path;

use agora_platform::same_path_text;

#[test]
fn the_same_spelling_is_the_same_path_everywhere() {
    assert!(same_path_text(
        Path::new("/srv/work"),
        Path::new("/srv/work")
    ));
    assert!(!same_path_text(
        Path::new("/srv/work"),
        Path::new("/srv/other")
    ));
}

#[test]
fn case_folds_only_where_the_system_folds_it() {
    let lower = Path::new(r"d:\work\Repo");
    let upper = Path::new(r"D:\Work\repo");
    if cfg!(windows) {
        // As NTFS and the shell compare names by default.
        assert!(same_path_text(lower, upper));
        // Simple case folding only: `ß` is not `SS`.
        assert!(!same_path_text(
            Path::new(r"C:\Ä\Straße"),
            Path::new(r"c:\ä\STRASSE")
        ));
        assert!(same_path_text(Path::new(r"C:\Ä\x"), Path::new(r"c:\ä\X")));
        // A verbatim prefix is another spelling of the prefix, not another case: the caller lists both spellings.
        assert!(!same_path_text(
            Path::new(r"\\?\C:\work"),
            Path::new(r"C:\work")
        ));
        assert!(!same_path_text(lower, Path::new(r"D:\Work\repo2")));
    } else {
        assert!(!same_path_text(lower, upper));
        assert!(!same_path_text(
            Path::new("/srv/Work"),
            Path::new("/srv/work")
        ));
    }
}

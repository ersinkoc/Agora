//! The node's own small files, read so that "there is none" and "it cannot be read now" (rights changed, too many open files, a disk or a
//! share that went away) are never the same answer: a caller that decides something, or writes the file again, must not take the second
//! for the first (t-13053).

use std::io;
use std::path::Path;

/// What the file at `path` holds; `None` only when there is no such file.
pub(crate) fn bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    none_if_missing(std::fs::read(path))
}

/// [`bytes`] as text. Bytes that are no text are replaced, not an error: the file was read, and its reader judges what it says.
pub(crate) fn text(path: &Path) -> io::Result<Option<String>> {
    Ok(bytes(path)?.map(|b| String::from_utf8_lossy(&b).into_owned()))
}

/// `Ok(None)` for a file that is not there; every other error stays one.
pub(crate) fn none_if_missing<T>(read: io::Result<T>) -> io::Result<Option<T>> {
    match read {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

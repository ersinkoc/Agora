//! Scratch space for release tests. The copied programs can be hundreds of MB each.
//! Keep them on the build disk and never scan a shared system temporary folder.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        let root = std::env::current_exe()
            .unwrap()
            .with_file_name("update-test-work");
        agora_platform::ensure_private_dir(&root).unwrap();
        sweep(&root, std::time::SystemTime::now());
        let mut bytes = [0u8; 12];
        getrandom::getrandom(&mut bytes).unwrap();
        let nonce: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let path = root.join(format!("{}-{nonce}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl std::ops::Deref for Folder {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for Folder {
    fn as_ref(&self) -> &Path {
        self
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn sweep(root: &Path, now: std::time::SystemTime) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some((pid, nonce)) = name.to_str().and_then(|s| s.split_once('-')) else {
            continue;
        };
        let Ok(owner) = pid.parse::<u32>() else {
            continue;
        };
        if owner == 0
            || pid != owner.to_string()
            || nonce.len() != 24
            || !nonce.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
        {
            continue;
        }
        let path = entry.path();
        if agora_platform::directory_identity(&path).is_ok()
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .is_some_and(|age| age >= Duration::from_secs(86_400))
            && !agora_platform::process_exists(owner)
        {
            let _ = fs::remove_dir_all(path);
        }
    }
}

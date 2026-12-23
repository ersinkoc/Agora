//! Used only in single-test binaries, before the node starts. A version probe on a
//! developer's PATH can unpack an installed agent into HOME after the test has ended.
use std::path::PathBuf;

pub struct Session(pub PathBuf);

impl Session {
    pub fn new() -> Self {
        let mut bytes = [0u8; 4];
        getrandom::getrandom(&mut bytes).unwrap();
        let dir = std::env::temp_dir().join(format!("ses-{:08x}", u32::from_ne_bytes(bytes)));
        agora_platform::create_private_dir_new(&dir).unwrap();
        let session = Self(dir);
        let path = std::env::var_os("PATH").unwrap_or_default();
        let folder = |program: &str| {
            std::env::split_paths(&path)
                .find(|dir| agora_platform::runnable_program_in(dir, program))
                .unwrap_or_else(|| panic!("{program} not found"))
        };
        #[cfg(unix)]
        {
            let bin = session.0.join("tools");
            std::fs::create_dir(&bin).unwrap();
            for name in ["git", "sh", "sleep"] {
                agora_platform::symlink(&folder(name).join(name), &bin.join(name)).unwrap();
            }
            std::env::set_var("PATH", bin);
        }
        #[cfg(not(unix))]
        std::env::set_var("PATH", folder("git"));
        std::env::set_var("GIT_CONFIG_GLOBAL", session.0.join("no-gitconfig"));
        session
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

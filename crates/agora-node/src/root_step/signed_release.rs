//! ADR-0151 Amendment B. Verification of a release already copied to protected staging.

use std::io;
use std::path::Path;

use agora_protocol::sshsig::{PublicKey, MAX_KEY_TEXT, MAX_SIGNATURE_TEXT};
use agora_protocol::{Error, ErrorCode};

use crate::release::{self, MANIFEST_FILE, MAX_MANIFEST_BYTES};

/// Authenticated by the pinned release key and bound to the staged program.
#[derive(Debug, PartialEq, Eq)]
pub struct VerifiedRelease {
    pub(super) version: String,
    pub(super) sha256: String,
}

impl VerifiedRelease {
    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}

fn bad_signature(what: &'static str) -> Error {
    Error::new(ErrorCode::UpdateSignature).with("what", what)
}

fn bad_manifest(field: &'static str) -> Error {
    Error::new(ErrorCode::UpdateManifest).with("field", field)
}

fn read(path: &Path, max: usize, error: impl FnOnce() -> Error) -> Result<Vec<u8>, Error> {
    agora_platform::read_small_regular_file_no_follow(path, max as u64).map_err(|_| error())
}

pub(super) fn asset_name(target: &str) -> Result<String, Error> {
    if matches!(
        target,
        "x86_64-unknown-linux-gnu" | "aarch64-unknown-linux-gnu"
    ) {
        Ok(format!("agora-{target}"))
    } else {
        Err(bad_manifest("target"))
    }
}

pub(super) const MAX_CHECKSUM_BYTES: usize = 1024;

/// Verify a bundle in a directory exclusively controlled by the updater. `key_path` is the
/// administrator's pin. The caller must keep these paths protected throughout verification and
/// replacement.
pub fn verify_staged(
    staging: &Path,
    key_path: &Path,
    target: &str,
    channel: &str,
) -> Result<VerifiedRelease, Error> {
    agora_platform::require_root_update_pin(key_path).map_err(|_| bad_signature("key"))?;
    verify_staged_with(
        staging,
        key_path,
        target,
        channel,
        agora_platform::verify_root_release_signature,
    )
}

fn verify_staged_with(
    staging: &Path,
    key_path: &Path,
    target: &str,
    channel: &str,
    verify_file_signature: impl FnOnce(&Path, &Path, &Path) -> io::Result<bool>,
) -> Result<VerifiedRelease, Error> {
    let asset = asset_name(target)?;
    let key = read(key_path, MAX_KEY_TEXT, || bad_signature("key"))?;
    let key = std::str::from_utf8(&key).map_err(|_| bad_signature("key"))?;
    let mut fields = key.split_ascii_whitespace();
    if fields.next() != Some("agora-release")
        || fields.next() != Some(agora_protocol::sshsig::KEY_TYPE)
    {
        return Err(bad_signature("key"));
    }
    let key = PublicKey::parse(key).map_err(|_| bad_signature("key"))?;

    let manifest = read(&staging.join(MANIFEST_FILE), MAX_MANIFEST_BYTES, || {
        bad_manifest("file")
    })?;
    let signature = read(
        &staging.join(format!("{MANIFEST_FILE}.sig")),
        MAX_SIGNATURE_TEXT,
        || bad_signature("manifest"),
    )?;
    let signature = std::str::from_utf8(&signature).map_err(|_| bad_signature("manifest"))?;
    let manifest = release::verify_manifest(&manifest, signature, &key)?;
    let entry = release::entry(&manifest, &manifest.version, channel, target)?;
    if entry.file != asset {
        return Err(bad_manifest("target"));
    }

    let checksum = read(
        &staging.join(format!("{asset}.sha256")),
        MAX_CHECKSUM_BYTES,
        || bad_signature("binary"),
    )?;
    let checksum = std::str::from_utf8(&checksum).map_err(|_| bad_signature("binary"))?;
    if checksum.split_ascii_whitespace().next() != Some(entry.sha256.as_str()) {
        return Err(bad_signature("binary"));
    }
    let program = staging.join(&asset);
    release::check_program(&program, entry)?;
    let signature = staging.join(format!("{asset}.sig"));
    read(&signature, MAX_SIGNATURE_TEXT, || bad_signature("binary"))?;
    if !verify_file_signature(key_path, &signature, &program).unwrap_or(false) {
        return Err(bad_signature("binary"));
    }
    let sha256 = entry.sha256.clone();
    Ok(VerifiedRelease {
        version: manifest.version,
        sha256,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::release::tests::{manifest, sha_hex, Key};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const TARGET: &str = "x86_64-unknown-linux-gnu";
    const ASSET: &str = "agora-x86_64-unknown-linux-gnu";
    const PROGRAM: &[u8] = b"test release bytes";

    struct Bundle(PathBuf);

    impl Bundle {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "agora-signed-root-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            let key = Key::new();
            let manifest = manifest("0.3.78", "stable", PROGRAM);
            fs::write(dir.join("pin"), key.public_text()).unwrap();
            fs::write(dir.join(MANIFEST_FILE), &manifest).unwrap();
            fs::write(
                dir.join(format!("{MANIFEST_FILE}.sig")),
                key.sign(release::MANIFEST_NAMESPACE, manifest.as_bytes()),
            )
            .unwrap();
            fs::write(dir.join(ASSET), PROGRAM).unwrap();
            fs::write(dir.join(format!("{ASSET}.sig")), key.sign("file", PROGRAM)).unwrap();
            fs::write(
                dir.join(format!("{ASSET}.sha256")),
                format!("{}  {ASSET}\n", sha_hex(PROGRAM)),
            )
            .unwrap();
            Self(dir)
        }

        fn verify_for(&self, target: &str, channel: &str) -> Result<VerifiedRelease, Error> {
            verify_staged_with(
                &self.0,
                &self.0.join("pin"),
                target,
                channel,
                |key, signature, program| {
                    let key = PublicKey::parse(&fs::read_to_string(key)?).unwrap();
                    Ok(agora_protocol::sshsig::verify(
                        &key,
                        "file",
                        &fs::read(program)?,
                        &fs::read_to_string(signature)?,
                    )
                    .is_ok())
                },
            )
        }
    }

    impl Drop for Bundle {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn both_signatures_and_the_digest_agree() {
        let bundle = Bundle::new();
        let verified = bundle.verify_for(TARGET, "stable").unwrap();
        assert_eq!(verified.version(), "0.3.78");
        assert_eq!(verified.sha256(), sha_hex(PROGRAM));
        fs::write(bundle.0.join(ASSET), b"different bytes").unwrap();
        assert_eq!(
            bundle.verify_for(TARGET, "stable").unwrap_err().code,
            ErrorCode::UpdateSignature
        );
    }

    #[test]
    fn linux_openssh_verifies_the_staged_file_in_the_file_namespace() {
        if std::env::consts::OS != "linux" || !Path::new("/usr/bin/ssh-keygen").is_file() {
            return;
        }
        let bundle = Bundle::new();
        assert_eq!(
            verify_staged_with(
                &bundle.0,
                &bundle.0.join("pin"),
                TARGET,
                "stable",
                agora_platform::verify_root_release_signature
            )
            .unwrap()
            .version(),
            "0.3.78"
        );
    }

    #[test]
    fn valid_signatures_do_not_authorize_another_channel_or_target() {
        let bundle = Bundle::new();
        for (target, channel) in [(TARGET, "preview"), ("aarch64-unknown-linux-gnu", "stable")] {
            assert_eq!(
                bundle.verify_for(target, channel).unwrap_err().code,
                ErrorCode::UpdateManifest
            );
        }
    }

    #[test]
    fn missing_signature_wrong_key_and_changed_checksum_are_refused() {
        let bundle = Bundle::new();
        fs::remove_file(bundle.0.join(format!("{ASSET}.sig"))).unwrap();
        assert_eq!(
            bundle.verify_for(TARGET, "stable").unwrap_err().code,
            ErrorCode::UpdateSignature
        );
        let bundle = Bundle::new();
        fs::write(bundle.0.join("pin"), Key::new().public().line()).unwrap();
        assert_eq!(
            bundle.verify_for(TARGET, "stable").unwrap_err().code,
            ErrorCode::UpdateSignature
        );
        let bundle = Bundle::new();
        fs::write(
            bundle.0.join(format!("{ASSET}.sha256")),
            sha_hex(b"different bytes"),
        )
        .unwrap();
        assert_eq!(
            bundle.verify_for(TARGET, "stable").unwrap_err().code,
            ErrorCode::UpdateSignature
        );
    }
}

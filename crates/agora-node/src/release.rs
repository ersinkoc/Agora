//! ADR-0019 Amendment A (t-601): what a release's program is checked against before `agora update` (and, in a later step, a node
//! updating from the hub) uses it. One place, so the two can never check differently.
//!
//! A release publishes `agora-manifest.json` (version, channel, each target's file, size and SHA-256), signed with the release key
//! under its own namespace, `agora-release-manifest`, so a manifest signature never passes for a file's (`file`) or the other way round.
//! A program is taken only when the manifest's signature verifies under the pinned key, the manifest is exactly what the release
//! workflow writes (`scripts/release-manifest.mjs`), it names the version, channel and target asked for, and the program's size and
//! SHA-256 are that target's. The pinned key is the one every program carries (`docs/security/release-key.pub`) unless the owner put
//! another in `<AGORA_HOME>/release-key` (decision 2). Errors are the `update.*` codes.

use std::io::Read;
use std::path::Path;

use agora_protocol::sshsig::{self, PublicKey};
use agora_protocol::{Error, ErrorCode};

/// The manifest's file name in a release.
pub const MANIFEST_FILE: &str = "agora-manifest.json";
/// The namespace its signature is made under (`ssh-keygen -Y sign -n agora-release-manifest`).
pub const MANIFEST_NAMESPACE: &str = "agora-release-manifest";
/// The most of a manifest that is read.
pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
/// The largest program an update takes (`update.too_large`).
pub const MAX_PROGRAM_BYTES: u64 = 200 * 1024 * 1024;
/// The release key every program carries as its pin (ADR-0019 Amendment A decision 2).
pub const BUILT_IN_KEY: &str = include_str!("../../../docs/security/release-key.pub");

/// One target of a release.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub target: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

/// A release's manifest, as signed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub version: String,
    pub channel: String,
    pub published_ms: u64,
    pub targets: Vec<Target>,
}

fn manifest_error(field: &str) -> Error {
    Error::new(ErrorCode::UpdateManifest).with("field", field)
}

fn signature_error(what: &str) -> Error {
    Error::new(ErrorCode::UpdateSignature).with("what", what)
}

/// The key a release is checked with: `key_file` when given or present (the owner's pin), else the one this program carries. A key
/// file that is there but cannot be read as one public Ed25519 key refuses (never falls back to the built-in one).
pub fn pinned_key(key_file: &Path) -> Result<PublicKey, Error> {
    let text = match std::fs::read_to_string(key_file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BUILT_IN_KEY.to_string(),
        Err(_) => return Err(signature_error("key")),
    };
    PublicKey::parse(&text).map_err(|_| signature_error("key"))
}

/// A version as a release tag names it: `X.Y.Z` or `X.Y.Z-preview.N`, digits only.
pub fn version_shape(v: &str) -> bool {
    let (core, pre) = match v.split_once("-preview.") {
        Some((c, n)) => (c, Some(n)),
        None => (v, None),
    };
    let digits = |s: &str| !s.is_empty() && s.len() <= 9 && s.bytes().all(|b| b.is_ascii_digit());
    core.split('.').count() == 3 && core.split('.').all(digits) && pre.is_none_or(digits)
}

/// The manifest's bytes exactly as the release workflow writes them for `m`: compact JSON, keys in this order, one line end.
fn canonical(m: &Manifest) -> String {
    let s = |x: &str| serde_json::Value::from(x).to_string();
    let targets: Vec<String> = m
        .targets
        .iter()
        .map(|t| {
            format!(
                "{{\"target\":{},\"file\":{},\"size\":{},\"sha256\":{}}}",
                s(&t.target),
                s(&t.file),
                t.size,
                s(&t.sha256)
            )
        })
        .collect();
    format!(
        "{{\"format\":{},\"version\":{},\"channel\":{},\"published_ms\":{},\"targets\":[{}]}}\n",
        m.format,
        s(&m.version),
        s(&m.channel),
        m.published_ms,
        targets.join(",")
    )
}

/// The manifest in `bytes`, when its signature (`armoured`) verifies under `key` and it is a well-formed format-1 manifest in exactly
/// the workflow's form: a known version shape and channel, targets sorted and named `agora-<target>[.exe]`, each SHA-256 64 lowercase
/// hex digits. The signature is checked before a byte is read as JSON.
pub fn verify_manifest(bytes: &[u8], armoured: &str, key: &PublicKey) -> Result<Manifest, Error> {
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(manifest_error("size"));
    }
    sshsig::verify(key, MANIFEST_NAMESPACE, bytes, armoured)
        .map_err(|_| signature_error("manifest"))?;
    read_manifest(bytes)
}

/// [`verify_manifest`] without the signature: for `agora update --unsigned` only (a release published without the release key), where
/// the person typed that they accept a checksum alone. Every other check holds.
pub fn read_manifest(bytes: &[u8]) -> Result<Manifest, Error> {
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(manifest_error("size"));
    }
    let m: Manifest = serde_json::from_slice(bytes).map_err(|_| manifest_error("json"))?;
    if m.format != 1 {
        return Err(manifest_error("format"));
    }
    if !version_shape(&m.version) {
        return Err(manifest_error("version"));
    }
    let preview = m.version.contains("-preview.");
    if m.channel != if preview { "preview" } else { "stable" } {
        return Err(manifest_error("channel"));
    }
    if m.targets.is_empty() || !m.targets.windows(2).all(|w| w[0].target < w[1].target) {
        return Err(manifest_error("targets"));
    }
    for t in &m.targets {
        let named =
            t.file == format!("agora-{}", t.target) || t.file == format!("agora-{}.exe", t.target);
        let hex = t.sha256.len() == 64
            && t.sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !named
            || !hex
            || t.target.is_empty()
            || !t
                .target
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(manifest_error("targets"));
        }
    }
    if canonical(&m).as_bytes() != bytes {
        return Err(manifest_error("form"));
    }
    Ok(m)
}

/// The entry of `m` for `target`, when `m` names exactly `version` and `channel` (`update.manifest` with the field that differs).
pub fn entry<'a>(
    m: &'a Manifest,
    version: &str,
    channel: &str,
    target: &str,
) -> Result<&'a Target, Error> {
    if m.version != version {
        return Err(manifest_error("version"));
    }
    if m.channel != channel {
        return Err(manifest_error("channel"));
    }
    m.targets
        .iter()
        .find(|t| t.target == target)
        .ok_or_else(|| manifest_error("target"))
}

/// The SHA-256 of `path`, read once, refused past [`MAX_PROGRAM_BYTES`].
fn file_sha256(path: &Path) -> Result<(u64, String), Error> {
    let file = std::fs::File::open(path).map_err(|_| signature_error("binary"))?;
    let mut reader = file.take(MAX_PROGRAM_BYTES + 1);
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|_| signature_error("binary"))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_PROGRAM_BYTES {
            return Err(Error::new(ErrorCode::UpdateTooLarge));
        }
        ctx.update(&buf[..n]);
    }
    let hex: String = ctx
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((total, hex))
}

/// Whether the program at `path` is exactly `t`'s: its size and SHA-256 (`update.signature`, `what: binary`, otherwise).
pub fn check_program(path: &Path, t: &Target) -> Result<(), Error> {
    if t.size > MAX_PROGRAM_BYTES {
        return Err(Error::new(ErrorCode::UpdateTooLarge));
    }
    let (size, sha) = file_sha256(path)?;
    if size != t.size || sha != t.sha256 {
        return Err(signature_error("binary"));
    }
    Ok(())
}

/// The channel a release version belongs to.
pub fn channel_of(version: &str) -> &'static str {
    if version.contains("-preview.") {
        "preview"
    } else {
        "stable"
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    struct Key(Ed25519KeyPair);

    impl Key {
        fn new() -> Self {
            let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
            Self(Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap())
        }
        fn public(&self) -> PublicKey {
            let raw = self.0.public_key().as_ref();
            let mut blob = Vec::new();
            for part in [sshsig::KEY_TYPE.as_bytes(), raw] {
                blob.extend_from_slice(&(part.len() as u32).to_be_bytes());
                blob.extend_from_slice(part);
            }
            PublicKey::parse(&format!(
                "agora-release {} {}",
                sshsig::KEY_TYPE,
                sshsig::base64_encode(&blob)
            ))
            .unwrap()
        }
        /// An SSHSIG of `message` under `namespace`, as `ssh-keygen -Y sign` makes it.
        fn sign(&self, namespace: &str, message: &[u8]) -> String {
            let data = sshsig::signed_data(namespace, b"", b"sha512", &sshsig::sha512(message));
            let sig = self.0.sign(&data);
            sshsig::armour(&self.public().blob(), namespace, sig.as_ref())
        }
    }

    fn sha_hex(b: &[u8]) -> String {
        ring::digest::digest(&ring::digest::SHA256, b)
            .as_ref()
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect()
    }

    fn manifest(version: &str, channel: &str, program: &[u8]) -> String {
        format!(
            "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"{channel}\",\"published_ms\":5,\"targets\":[{{\"target\":\"aarch64-apple-darwin\",\"file\":\"agora-aarch64-apple-darwin\",\"size\":3,\"sha256\":\"{}\"}},{{\"target\":\"x86_64-unknown-linux-gnu\",\"file\":\"agora-x86_64-unknown-linux-gnu\",\"size\":{},\"sha256\":\"{}\"}}]}}\n",
            sha_hex(b"mac"),
            program.len(),
            sha_hex(program)
        )
    }

    #[test]
    fn the_built_in_key_is_the_published_release_key() {
        let k = PublicKey::parse(BUILT_IN_KEY).unwrap();
        assert!(BUILT_IN_KEY.contains(&k.line()));
        // A key file that is not there: the built-in one; one that is there but no key: refused, never the built-in one.
        let dir = std::env::temp_dir().join(format!("agora-release-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(pinned_key(&dir.join("release-key")).unwrap(), k);
        std::fs::write(dir.join("release-key"), "not a key").unwrap();
        assert_eq!(
            pinned_key(&dir.join("release-key")).err().map(|e| e.code),
            Some(ErrorCode::UpdateSignature)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_manifest_is_taken_only_signed_under_its_namespace_and_exact() {
        let key = Key::new();
        let text = manifest("0.3.50", "stable", b"linux");
        let m = verify_manifest(
            text.as_bytes(),
            &key.sign(MANIFEST_NAMESPACE, text.as_bytes()),
            &key.public(),
        )
        .unwrap();
        assert_eq!(m.version, "0.3.50");
        let code = |r: Result<Manifest, Error>| {
            r.err().map(|e| {
                (
                    e.code,
                    e.params.get("what").or(e.params.get("field")).cloned(),
                )
            })
        };
        // A file signature (namespace `file`), another key, one changed byte: the signature.
        let what = |w: &str| Some(agora_protocol::ParamValue::Str(w.into()));
        assert_eq!(
            code(verify_manifest(
                text.as_bytes(),
                &key.sign("file", text.as_bytes()),
                &key.public()
            )),
            Some((ErrorCode::UpdateSignature, what("manifest")))
        );
        assert_eq!(
            code(verify_manifest(
                text.as_bytes(),
                &Key::new().sign(MANIFEST_NAMESPACE, text.as_bytes()),
                &key.public()
            )),
            Some((ErrorCode::UpdateSignature, what("manifest")))
        );
        let mut changed = text.clone().into_bytes();
        changed[20] ^= 1;
        assert_eq!(
            code(verify_manifest(
                &changed,
                &key.sign(MANIFEST_NAMESPACE, text.as_bytes()),
                &key.public()
            )),
            Some((ErrorCode::UpdateSignature, what("manifest")))
        );
        // Signed, but not the workflow's manifest: another key, another order, spaces, a wrong channel, unsorted targets.
        for (bad, field) in [
            (
                text.replace("\"format\":1,", "\"format\":1,\"extra\":2,"),
                "json",
            ),
            (
                text.replace(
                    "{\"format\":1,\"version\":\"0.3.50\",",
                    "{\"version\":\"0.3.50\",\"format\":1,",
                ),
                "form",
            ),
            (text.replace("\"format\":1,", "\"format\": 1,"), "form"),
            (text.replace("\"stable\"", "\"preview\""), "channel"),
            (text.replace("0.3.50", "0.3.50-rc.1"), "version"),
            (text.replace("\"format\":1", "\"format\":2"), "format"),
            (
                text.replace("aarch64-apple-darwin", "zzz-apple-darwin"),
                "targets",
            ),
        ] {
            let sig = key.sign(MANIFEST_NAMESPACE, bad.as_bytes());
            assert_eq!(
                code(verify_manifest(bad.as_bytes(), &sig, &key.public())),
                Some((ErrorCode::UpdateManifest, what(field))),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_program_is_taken_only_as_the_manifest_names_it() {
        let key = Key::new();
        let text = manifest("0.3.50-preview.2", "preview", b"linux");
        let m = verify_manifest(
            text.as_bytes(),
            &key.sign(MANIFEST_NAMESPACE, text.as_bytes()),
            &key.public(),
        )
        .unwrap();
        let field =
            |r: Result<&Target, Error>| r.err().and_then(|e| e.params.get("field").cloned());
        let f = |w: &str| Some(agora_protocol::ParamValue::Str(w.into()));
        assert_eq!(
            field(entry(&m, "0.3.49", "preview", "x86_64-unknown-linux-gnu")),
            f("version")
        );
        assert_eq!(
            field(entry(
                &m,
                "0.3.50-preview.2",
                "stable",
                "x86_64-unknown-linux-gnu"
            )),
            f("channel")
        );
        assert_eq!(
            field(entry(
                &m,
                "0.3.50-preview.2",
                "preview",
                "x86_64-pc-windows-msvc"
            )),
            f("target")
        );
        let t = entry(
            &m,
            "0.3.50-preview.2",
            "preview",
            "x86_64-unknown-linux-gnu",
        )
        .unwrap();
        let dir = std::env::temp_dir().join(format!("agora-release-prog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("agora");
        std::fs::write(&p, b"linux").unwrap();
        check_program(&p, t).unwrap();
        for other in [&b"linuX"[..], b"linux!", b""] {
            std::fs::write(&p, other).unwrap();
            assert_eq!(
                check_program(&p, t).err().map(|e| e.code),
                Some(ErrorCode::UpdateSignature)
            );
        }
        let big = Target {
            size: MAX_PROGRAM_BYTES + 1,
            ..t.clone()
        };
        assert_eq!(
            check_program(&p, &big).err().map(|e| e.code),
            Some(ErrorCode::UpdateTooLarge)
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            (channel_of("0.3.50"), channel_of("0.3.50-preview.1")),
            ("stable", "preview")
        );
    }
}

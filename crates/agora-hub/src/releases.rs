//! ADR-0019 Amendment A decision 3 (t-601): the releases a hub keeps for its nodes, in `<hub dir>/releases/<version>/` as
//! `agora hub releases add` left them (the published manifest, its signature, every binary it lists, and `added-ms`), the newest
//! [`KEEP_PER_CHANNEL`] of each channel. The owner's command checked each against the release key before keeping it; what is read here
//! is only shown and handed on: every node checks the manifest under its own pin and each binary against its own copy of the entry,
//! whatever the hub says. A folder whose manifest does not name its own version and channel is left out.

use std::io::Read;
use std::path::{Path, PathBuf};

use agora_protocol::release::{
    channel_of, order, version_shape, MANIFEST_FILE, MAX_MANIFEST_BYTES,
};
use agora_protocol::v1;

/// The folder of the releases, in the hub's folder.
pub const DIR: &str = "releases";
/// How many releases of each channel are kept.
pub const KEEP_PER_CHANNEL: usize = 3;
/// The file that says when a release was added (milliseconds), beside its manifest.
pub const ADDED_FILE: &str = "added-ms";

/// `<hub dir>/releases`.
pub fn dir_in(hub: &Path) -> PathBuf {
    hub.join(DIR)
}

/// The versions kept in `dir`, older first: folders (never a link) named as a release version.
pub fn kept(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|v| version_shape(v))
        .collect();
    out.sort_by(|a, b| order(a, b));
    out
}

/// Keeps the newest [`KEEP_PER_CHANNEL`] of each channel in `dir`; the older ones are removed.
pub fn prune(dir: &Path) {
    for channel in ["stable", "preview"] {
        let of: Vec<String> = kept(dir)
            .into_iter()
            .filter(|v| channel_of(v) == channel)
            .collect();
        for old in of.iter().take(of.len().saturating_sub(KEEP_PER_CHANNEL)) {
            let _ = std::fs::remove_dir_all(dir.join(old));
        }
    }
}

/// At most `max` bytes of `path`; `None` when it is longer or cannot be read.
fn read_bounded(path: &Path, max: usize) -> Option<Vec<u8>> {
    let file = std::fs::File::open(path).ok()?;
    let mut out = Vec::new();
    file.take(u64::try_from(max).ok()?.saturating_add(1))
        .read_to_end(&mut out)
        .ok()?;
    (out.len() <= max).then_some(out)
}

/// The targets a manifest lists, when it names `version` and its channel; read only to show and hand on (the node checks it whole).
fn targets_of(manifest: &[u8], version: &str) -> Option<Vec<v1::ReleaseTarget>> {
    let m: serde_json::Value = serde_json::from_slice(manifest).ok()?;
    if m.get("version")?.as_str()? != version || m.get("channel")?.as_str()? != channel_of(version)
    {
        return None;
    }
    m.get("targets")?
        .as_array()?
        .iter()
        .map(|t| {
            Some(v1::ReleaseTarget {
                target: t.get("target")?.as_str()?.to_string(),
                file: t.get("file")?.as_str()?.to_string(),
                size: t.get("size")?.as_u64()?,
                sha256: t.get("sha256")?.as_str()?.to_string(),
            })
        })
        .collect()
}

/// The kept release `version`, as `ReleaseList` hands it on; `None` when it is not kept whole.
pub fn entry(dir: &Path, version: &str) -> Option<v1::ReleaseEntry> {
    if !version_shape(version) {
        return None;
    }
    let at = dir.join(version);
    let manifest = read_bounded(&at.join(MANIFEST_FILE), MAX_MANIFEST_BYTES)?;
    let sig = read_bounded(
        &at.join(format!("{MANIFEST_FILE}.sig")),
        agora_protocol::sshsig::MAX_SIGNATURE_TEXT,
    )?;
    let manifest_sig = String::from_utf8(sig).ok()?;
    let targets = targets_of(&manifest, version)?;
    let published_ms = serde_json::from_slice::<serde_json::Value>(&manifest)
        .ok()?
        .get("published_ms")?
        .as_u64()?;
    let added_ms = read_bounded(&at.join(ADDED_FILE), 32)
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0);
    Some(v1::ReleaseEntry {
        version: version.to_string(),
        channel: channel_of(version).to_string(),
        published_ms,
        added_ms,
        targets,
        manifest,
        manifest_sig,
    })
}

/// The releases kept in `dir`, newest first, of `channel` (`""`: every channel).
pub fn list(dir: &Path, channel: &str) -> Vec<v1::ReleaseEntry> {
    kept(dir)
        .iter()
        .rev()
        .filter(|v| channel.is_empty() || channel_of(v) == channel)
        .filter_map(|v| entry(dir, v))
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn manifest(version: &str, channel: &str) -> String {
        format!(
            "{{\"format\":1,\"version\":\"{version}\",\"channel\":\"{channel}\",\"published_ms\":7,\"targets\":[{{\"target\":\"x86_64-unknown-linux-gnu\",\"file\":\"agora-x86_64-unknown-linux-gnu\",\"size\":3,\"sha256\":\"{}\"}}]}}\n",
            "a".repeat(64)
        )
    }

    fn keep(dir: &Path, version: &str, text: &str) {
        let at = dir.join(version);
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join(MANIFEST_FILE), text).unwrap();
        std::fs::write(
            at.join(format!("{MANIFEST_FILE}.sig")),
            "-----BEGIN SSH SIGNATURE-----\n",
        )
        .unwrap();
        std::fs::write(at.join(ADDED_FILE), "42").unwrap();
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("agora-hub-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_kept_releases_are_listed_newest_first_by_channel() {
        let dir = temp("releases-list");
        for v in ["0.3.50", "0.3.51", "0.3.52-preview.1"] {
            keep(&dir, v, &manifest(v, channel_of(v)));
        }
        // Left out: a manifest of another version, one of the wrong channel, a folder without a signature, a staging folder.
        keep(&dir, "0.3.49", &manifest("0.3.48", "stable"));
        keep(&dir, "0.3.47", &manifest("0.3.47", "preview"));
        std::fs::create_dir_all(dir.join("0.3.46")).unwrap();
        std::fs::write(
            dir.join("0.3.46").join(MANIFEST_FILE),
            manifest("0.3.46", "stable"),
        )
        .unwrap();
        keep(&dir, "agora-update-0123", &manifest("0.3.53", "stable"));
        let all: Vec<String> = list(&dir, "").into_iter().map(|e| e.version).collect();
        assert_eq!(all, ["0.3.52-preview.1", "0.3.51", "0.3.50"]);
        let stable = list(&dir, "stable");
        assert_eq!(stable.len(), 2);
        let e = &stable[0];
        assert_eq!(
            (
                e.version.as_str(),
                e.channel.as_str(),
                e.published_ms,
                e.added_ms
            ),
            ("0.3.51", "stable", 7, 42)
        );
        assert_eq!(e.targets.len(), 1);
        assert_eq!(e.targets[0].size, 3);
        assert_eq!(e.manifest, manifest("0.3.51", "stable").into_bytes());
        assert!(e.manifest_sig.starts_with("-----BEGIN SSH SIGNATURE-----"));
        assert_eq!(list(&dir, "preview").len(), 1);
        // No folder at all: nothing kept.
        assert!(list(&dir.join("none"), "").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_manifest_over_the_limit_is_left_out() {
        let dir = temp("releases-large");
        let mut big = manifest("0.3.50", "stable");
        big.push_str(&" ".repeat(MAX_MANIFEST_BYTES));
        keep(&dir, "0.3.50", &big);
        assert!(list(&dir, "").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_newest_three_of_each_channel_are_kept() {
        let dir = temp("releases-prune");
        for v in [
            "0.3.47",
            "0.3.48",
            "0.3.49",
            "0.3.50",
            "0.3.51-preview.1",
            "0.3.51-preview.2",
            "not-a-version",
        ] {
            std::fs::create_dir_all(dir.join(v)).unwrap();
        }
        prune(&dir);
        assert_eq!(
            kept(&dir),
            [
                "0.3.48",
                "0.3.49",
                "0.3.50",
                "0.3.51-preview.1",
                "0.3.51-preview.2"
            ]
        );
        assert!(dir.join("not-a-version").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

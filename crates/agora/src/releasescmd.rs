//! `agora hub releases add VERSION | list | remove VERSION` (ADR-0019 Amendment A decision 3, t-601): the releases this hub keeps, so
//! its nodes can update from it. Only by its owner on the hub's machine; the hub never fetches on its own. `add` downloads the release's
//! manifest and its signature, checks them as a node will (`agora_node::release`, under `<hub dir>/release-key` or the release key this
//! program carries), downloads every binary the manifest lists and checks each against its entry, and keeps them in
//! `<hub dir>/releases/<version>/`, the newest three of each channel. The hub's check is a convenience only: every node checks the
//! manifest under its own pin and the binary against its own copy of the entry again, whatever the hub says.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agora_i18n::key;
use agora_node::release;

use crate::hubcli::hub_dir;
use crate::update::{create_staging_dir, curl, fetch_small, RELEASE_BASE};
use crate::{Opts, Say};

/// The folder of the releases a hub keeps.
pub fn releases_dir(hub: &Path) -> PathBuf {
    hub.join("releases")
}

/// How many releases of each channel are kept.
pub const KEEP_PER_CHANNEL: usize = 3;
/// The file that says when a release was added (milliseconds), beside its manifest.
pub const ADDED_FILE: &str = "added-ms";

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The versions kept, each with its channel (read from its folder's name: the manifest was checked when it was added).
fn kept(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|v| release::version_shape(v))
        .collect();
    out.sort_by(|a, b| order(a, b));
    out
}

/// Older first: by the version's numbers, a preview before the release it leads to, and by its preview number.
fn order(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |v: &str| {
        let (core, pre) = v
            .split_once("-preview.")
            .map_or((v, None), |(c, n)| (c, Some(n)));
        let nums: Vec<u64> = core.split('.').filter_map(|p| p.parse().ok()).collect();
        let pre: u64 = pre.and_then(|n| n.parse().ok()).unwrap_or(u64::MAX);
        (nums, pre)
    };
    key(a).cmp(&key(b))
}

/// Keeps the newest [`KEEP_PER_CHANNEL`] of each channel; the older ones are removed.
fn prune(dir: &Path) {
    for channel in ["stable", "preview"] {
        let of: Vec<String> = kept(dir)
            .into_iter()
            .filter(|v| release::channel_of(v) == channel)
            .collect();
        for old in of.iter().take(of.len().saturating_sub(KEEP_PER_CHANNEL)) {
            let _ = std::fs::remove_dir_all(dir.join(old));
        }
    }
}

/// `add`: everything checked in a private folder of its own, then put in place in one rename.
fn add(o: &Opts, hub: &Path, version: &str) -> Result<release::Manifest, (&'static str, String)> {
    let fail = |e: String| (key!("cli-hub-releases-failed"), e);
    let refused = |e: agora_protocol::Error| {
        let detail = e
            .params
            .values()
            .find_map(|v| match v {
                agora_protocol::ParamValue::Str(s) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_default();
        (
            key!("cli-hub-releases-refused"),
            format!("{} {detail}", e.code.as_str()),
        )
    };
    let base = o
        .release_url
        .clone()
        .unwrap_or_else(|| RELEASE_BASE.to_string());
    let root = format!("{}/v{version}", base.trim_end_matches('/'));
    let manifest_url = format!("{root}/{}", release::MANIFEST_FILE);
    let bytes = fetch_small(&manifest_url, release::MAX_MANIFEST_BYTES).map_err(fail)?;
    let sig = fetch_small(
        &format!("{manifest_url}.sig"),
        agora_protocol::sshsig::MAX_SIGNATURE_TEXT,
    )
    .map_err(fail)?;
    let sig = String::from_utf8(sig).map_err(|_| fail("the signature is not text".into()))?;
    let key_file = o
        .release_key
        .clone()
        .unwrap_or_else(|| hub.join("release-key"));
    let key = release::pinned_key(&key_file).map_err(refused)?;
    let manifest = release::verify_manifest(&bytes, &sig, &key).map_err(refused)?;
    let channel = release::channel_of(version);
    // The version and channel it was asked for; every target is checked below.
    if manifest.version != version || manifest.channel != channel {
        return Err(refused(
            agora_protocol::Error::new(agora_protocol::ErrorCode::UpdateManifest)
                .with("field", "version"),
        ));
    }
    let releases = releases_dir(hub);
    // Private to the hub's user, like the hub's other data: the folder, its staging folder and every file kept in them.
    agora_platform::ensure_private_dir(&releases).map_err(|e| fail(e.to_string()))?;
    let staging = create_staging_dir(&releases).map_err(|e| fail(e.to_string()))?;
    let result = (|| {
        for t in &manifest.targets {
            let file = staging.join(&t.file);
            let max = release::MAX_PROGRAM_BYTES.to_string();
            curl(&[
                "--max-filesize",
                &max,
                "-o",
                &file.to_string_lossy(),
                &format!("{root}/{}", t.file),
            ])
            .map_err(fail)?;
            agora_platform::close_to_others(&file).map_err(|e| fail(e.to_string()))?;
            release::check_program(&file, t).map_err(refused)?;
        }
        agora_platform::write_private(&staging.join(release::MANIFEST_FILE), &bytes)
            .map_err(|e| fail(e.to_string()))?;
        agora_platform::write_private(
            &staging.join(format!("{}.sig", release::MANIFEST_FILE)),
            sig.as_bytes(),
        )
        .map_err(|e| fail(e.to_string()))?;
        agora_platform::write_private(&staging.join(ADDED_FILE), now_ms().to_string().as_bytes())
            .map_err(|e| fail(e.to_string()))?;
        std::fs::rename(&staging, releases.join(version)).map_err(|e| fail(e.to_string()))
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result?;
    prune(&releases);
    Ok(manifest)
}

pub fn hub_releases(say: &Say, o: &Opts) -> ExitCode {
    let words: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    let hub = hub_dir(o);
    let releases = releases_dir(&hub);
    match words.as_slice() {
        ["add", version] => {
            let version = version.trim_start_matches('v');
            // `--channel` (ADR-0019 Amendment A decision 3) only confirms the channel the version names (`X.Y.Z-preview.N` is preview).
            if !release::version_shape(version)
                || o.channel
                    .as_deref()
                    .is_some_and(|c| c != release::channel_of(version))
            {
                say.err(key!("cli-bad-arguments"), &[]);
                return ExitCode::from(2);
            }
            if releases.join(version).exists() {
                say.out(
                    key!("cli-hub-releases-kept-already"),
                    &[("version", version.into())],
                );
                return ExitCode::SUCCESS;
            }
            if !hub.is_dir() {
                return crate::hubcli::not_here(say, o);
            }
            if let Some(code) = crate::update::typed_key_missing(say, o) {
                return code;
            }
            match add(o, &hub, version) {
                Ok(m) => {
                    say.out(
                        key!("cli-hub-releases-added"),
                        &[
                            ("version", m.version.clone().into()),
                            ("channel", m.channel.clone().into()),
                            ("count", i64::try_from(m.targets.len()).unwrap_or(0).into()),
                        ],
                    );
                    ExitCode::SUCCESS
                }
                Err((id, reason)) => {
                    say.err(id, &[("reason", reason.into())]);
                    ExitCode::from(1)
                }
            }
        }
        ["list"] => {
            let all = kept(&releases);
            if all.is_empty() {
                say.out(key!("cli-hub-releases-none"), &[]);
            }
            for v in all.iter().rev() {
                say.out(
                    key!("cli-hub-releases-line"),
                    &[
                        ("version", v.clone().into()),
                        ("channel", release::channel_of(v).into()),
                    ],
                );
            }
            ExitCode::SUCCESS
        }
        ["remove", version] => {
            let version = version.trim_start_matches('v');
            if !release::version_shape(version) || !releases.join(version).is_dir() {
                say.err(
                    key!("cli-hub-releases-unknown"),
                    &[("version", version.into())],
                );
                return ExitCode::from(1);
            }
            match std::fs::remove_dir_all(releases.join(version)) {
                Ok(()) => {
                    say.out(
                        key!("cli-hub-releases-removed"),
                        &[("version", version.into())],
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    say.err(
                        key!("cli-hub-releases-failed"),
                        &[("reason", e.to_string().into())],
                    );
                    ExitCode::from(1)
                }
            }
        }
        _ => {
            say.err(key!("cli-bad-arguments"), &[]);
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_are_ordered_by_version_and_a_preview_before_its_release() {
        let mut v = vec![
            "0.3.50",
            "0.3.9",
            "0.3.50-preview.2",
            "0.3.50-preview.10",
            "0.4.0",
            "0.3.49",
        ];
        v.sort_by(|a, b| order(a, b));
        assert_eq!(
            v,
            [
                "0.3.9",
                "0.3.49",
                "0.3.50-preview.2",
                "0.3.50-preview.10",
                "0.3.50",
                "0.4.0"
            ]
        );
    }

    #[test]
    #[allow(clippy::unwrap_used)]
    fn only_the_newest_three_of_each_channel_are_kept() {
        let dir = std::env::temp_dir().join(format!("agora-releases-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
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
        let _ = std::fs::remove_dir_all(&dir);
    }
}

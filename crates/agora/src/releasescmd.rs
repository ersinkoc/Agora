//! `agora hub releases add VERSION | list | remove VERSION` (ADR-0019 Amendment A decision 3, t-601): the releases this hub keeps, so
//! its nodes can update from it. Only by its owner on the hub's machine; the hub never fetches a program on its own (its own check,
//! `crate::releasecheck`, reads a newer release's manifest and signature only, ADR-0019 Amendment C). `add` downloads the release's
//! manifest and its signature, checks them as a node will (`agora_node::release`, under `<hub dir>/release-key` or the release key this
//! program carries), downloads every binary the manifest lists and checks each against its entry, and keeps them in
//! `<hub dir>/releases/<version>/`, the newest three of each channel. The hub's check is a convenience only: every node checks the
//! manifest under its own pin and the binary against its own copy of the entry again, whatever the hub says.

use std::path::Path;
use std::process::ExitCode;

use agora_hub::releases::{kept, prune, ADDED_FILE};
use agora_i18n::key;
use agora_node::release;

use crate::hubcli::hub_dir;
use crate::update::{
    create_staging_dir, curl, fetch_small, release_agent_list, release_rules_list,
    small_fetch_error, FetchError,
};
use crate::{Opts, Say};

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Why a release was not kept, typed for the hub's own `ReleaseKeep` (ADR-0019 Amendment C, C3 step 1), which answers with codes only;
/// [`add`] words it for the command line as before.
#[derive(Debug)]
pub(crate) enum KeepError {
    /// A file could not be fetched from the release host (why: worded for the command line only).
    Unreachable(FetchError),
    /// It could not be written to the hub's folder (the system's words, likewise).
    Unwritable(String),
    /// The release was refused: a signature, a manifest or a program that does not check out.
    Refused(agora_protocol::Error),
}

impl KeepError {
    /// The hub's answer to `ReleaseKeep`: a code and its parameters only.
    pub(crate) fn protocol(self) -> agora_protocol::Error {
        use agora_protocol::{Error, ErrorCode};
        match self {
            Self::Unreachable(_) => {
                Error::new(ErrorCode::UpdateFeedUnreachable).with("status", "unreachable")
            }
            Self::Unwritable(_) => {
                Error::new(ErrorCode::Internal).with("incident_id", "release-keep-write")
            }
            Self::Refused(e) => e,
        }
    }

    /// The command line's sentence and reason.
    fn words(self, say: &Say) -> (&'static str, String) {
        match self {
            Self::Unreachable(e) => (key!("cli-hub-releases-failed"), e.text(say)),
            Self::Unwritable(e) => (key!("cli-hub-releases-failed"), e),
            Self::Refused(e) => {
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
            }
        }
    }
}

/// `add`: everything checked in a private folder of its own, then put in place in one rename. `key_file` is the pin: for `releases
/// add`, `--release-key` or `<hub dir>/release-key`; for `agora update` on the hub's machine (ADR-0019 Amendment C, C0), the key that
/// update checked the release with. Either falls back to the release key this program carries when it is absent.
pub(crate) fn add(
    say: &Say,
    o: &Opts,
    hub: &Path,
    version: &str,
    key_file: &Path,
) -> Result<release::Manifest, (&'static str, String)> {
    let hosts = crate::releasehost::Hosts::in_dir(o.release_url.as_deref(), hub);
    keep_any(&hosts, hub, version, key_file).map_err(|e| e.words(say))
}

/// [`keep`] from the first of `hosts` that has the release and that the key accepts: a host that cannot be reached, lacks a file or
/// serves what does not check out hands over to the next (every host's files are checked under the same pin, so asking a host trusts
/// nothing); when none does, the first host's error is the answer.
pub(crate) fn keep_any(
    hosts: &crate::releasehost::Hosts,
    hub: &Path,
    version: &str,
    key_file: &Path,
) -> Result<release::Manifest, KeepError> {
    let mut first = None;
    for base in &hosts.bases {
        match keep(base, hub, version, key_file) {
            Ok(m) => return Ok(m),
            // A folder that cannot be written is not the host's doing: the next host would meet the same.
            Err(e @ KeepError::Unwritable(_)) => return Err(e),
            Err(e) => {
                first.get_or_insert(e);
            }
        }
    }
    Err(first.unwrap_or_else(|| KeepError::Unreachable(FetchError::Said(String::new()))))
}

/// The first of `hosts` whose signed manifest for `version` checks out under the pin `key_file` and names it (nothing is kept); `None`
/// when none does.
pub(crate) fn verified_base(
    hosts: &crate::releasehost::Hosts,
    version: &str,
    key_file: &Path,
) -> Option<String> {
    let key = release::pinned_key(key_file).ok()?;
    hosts.bases.iter().find_map(|base| {
        let url = format!(
            "{}/v{version}/{}",
            base.trim_end_matches('/'),
            release::MANIFEST_FILE
        );
        let bytes = fetch_small(&url, release::MAX_MANIFEST_BYTES).ok()?;
        let sig = fetch_small(
            &format!("{url}.sig"),
            agora_protocol::sshsig::MAX_SIGNATURE_TEXT,
        )
        .ok()?;
        let sig = String::from_utf8(sig).ok()?;
        let m = release::verify_manifest(&bytes, &sig, &key).ok()?;
        (m.version == version).then(|| base.clone())
    })
}

/// [`add`] from the release host at `base` (`…/releases/download`), with a typed error.
pub(crate) fn keep(
    base: &str,
    hub: &Path,
    version: &str,
    key_file: &Path,
) -> Result<release::Manifest, KeepError> {
    let fail = KeepError::Unwritable;
    let unreachable = KeepError::Unreachable;
    let refused = KeepError::Refused;
    let root = format!("{}/v{version}", base.trim_end_matches('/'));
    let manifest_url = format!("{root}/{}", release::MANIFEST_FILE);
    let bytes = fetch_small(&manifest_url, release::MAX_MANIFEST_BYTES).map_err(unreachable)?;
    let sig = fetch_small(
        &format!("{manifest_url}.sig"),
        agora_protocol::sshsig::MAX_SIGNATURE_TEXT,
    )
    .map_err(unreachable)?;
    let sig = String::from_utf8(sig).map_err(|_| unreachable(FetchError::SignatureNotText))?;
    let key = release::pinned_key(key_file).map_err(refused)?;
    let manifest = release::verify_manifest(&bytes, &sig, &key).map_err(refused)?;
    let channel = release::channel_of(version);
    // The version and channel it was asked for; every target is checked below.
    if manifest.version != version || manifest.channel != channel {
        return Err(refused(
            agora_protocol::Error::new(agora_protocol::ErrorCode::UpdateManifest)
                .with("field", "version"),
        ));
    }
    let releases = agora_hub::releases::dir_in(hub);
    // Private to the hub's user, like the hub's other data: the folder, its staging folder and every file kept in them.
    agora_platform::ensure_private_dir(&releases).map_err(|e| fail(e.to_string()))?;
    // A keep that stopped or crashed earlier left a staging folder; only one older than KEEP_WAIT is swept, so this keep is safe.
    prune(&releases);
    let staging = create_staging_dir(&releases).map_err(|e| fail(e.to_string()))?;
    let result = (|| {
        for t in &manifest.targets {
            let file = staging.join(&t.file);
            let max = release::MAX_PROGRAM_BYTES.to_string();
            curl(
                &format!("{root}/{}", t.file),
                &["--max-filesize", &max, "-o", &file.to_string_lossy()],
            )
            .map_err(unreachable)?;
            agora_platform::close_to_others(&file).map_err(|e| fail(e.to_string()))?;
            release::check_program(&file, t).map_err(refused)?;
        }
        // ADR-0142 Amendment B: the release's first-party agent list, kept beside the manifest for this hub's nodes when the release
        // has one (an older release has none). Checked under the same key; one that is there but does not open refuses the release,
        // as a bad manifest does. Each node checks it again under its own pin and its own record, whatever the hub keeps.
        let bad_list = || {
            refused(
                agora_protocol::Error::new(agora_protocol::ErrorCode::UpdateSignature)
                    .with("what", "agent_list"),
            )
        };
        // A list that is there without its signature refuses the release too, never counting as no list.
        let list = release_agent_list(&root).map_err(|reason| match reason {
            "fetch_failed" => unreachable(small_fetch_error(&format!(
                "{root}/{}",
                agora_protocol::release::AGENT_LIST_FILE
            ))),
            _ => bad_list(),
        })?;
        if let Some((payload, list_sig)) = list {
            agora_adapters::agent_packages::verify_first_party_list(
                &payload,
                &list_sig,
                &key,
                now_ms(),
                0,
            )
            .map_err(|_| bad_list())?;
            agora_platform::write_private(
                &staging.join(agora_protocol::release::AGENT_LIST_FILE),
                payload.as_bytes(),
            )
            .map_err(|e| fail(e.to_string()))?;
            agora_platform::write_private(
                &staging.join(format!("{}.sig", agora_protocol::release::AGENT_LIST_FILE)),
                list_sig.as_bytes(),
            )
            .map_err(|e| fail(e.to_string()))?;
        }
        // ADR-0142 Amendment C: the release's second agent list (format 2, which may hold trees), under the same rules: a clean 404
        // is no second list (a release before it), and one that is there but does not open refuses the release.
        let bad_list_2 = || {
            refused(
                agora_protocol::Error::new(agora_protocol::ErrorCode::UpdateSignature)
                    .with("what", "agent_list_2"),
            )
        };
        let list_2 = crate::update::release_agent_list_of(
            agora_adapters::agent_install::FirstParty::Two,
            &root,
        )
        .map_err(|reason| match reason {
            "fetch_failed" => unreachable(small_fetch_error(&format!(
                "{root}/{}",
                agora_protocol::release::AGENT_LIST_2_FILE
            ))),
            _ => bad_list_2(),
        })?;
        if let Some((payload, list_sig)) = list_2 {
            agora_adapters::agent_packages::verify_first_party_list_2(
                &payload,
                &list_sig,
                &key,
                now_ms(),
                0,
            )
            .map_err(|_| bad_list_2())?;
            agora_platform::write_private(
                &staging.join(agora_protocol::release::AGENT_LIST_2_FILE),
                payload.as_bytes(),
            )
            .map_err(|e| fail(e.to_string()))?;
            agora_platform::write_private(
                &staging.join(format!(
                    "{}.sig",
                    agora_protocol::release::AGENT_LIST_2_FILE
                )),
                list_sig.as_bytes(),
            )
            .map_err(|e| fail(e.to_string()))?;
        }
        // ADR-0117 Amendment A: the release's detection-rule list, kept beside the agent list under the same rules: a clean 404 is
        // no list, and one that is there but does not open under the release key refuses the release. The hub keeps it whatever its
        // own policy; each node checks it again under its own pin and record, and takes it only under its own `manifests.updates`.
        let bad_rules = || {
            refused(
                agora_protocol::Error::new(agora_protocol::ErrorCode::UpdateSignature)
                    .with("what", "rules_list"),
            )
        };
        let rules = release_rules_list(&root).map_err(|reason| match reason {
            "fetch_failed" => unreachable(small_fetch_error(&format!(
                "{root}/{}",
                agora_protocol::release::RULES_LIST_FILE
            ))),
            _ => bad_rules(),
        })?;
        if let Some((payload, rules_sig)) = rules {
            agora_adapters::rules_update::verify_rules_list(
                &payload,
                &rules_sig,
                &key,
                now_ms(),
                0,
            )
            .map_err(|_| bad_rules())?;
            agora_platform::write_private(
                &staging.join(agora_protocol::release::RULES_LIST_FILE),
                payload.as_bytes(),
            )
            .map_err(|e| fail(e.to_string()))?;
            agora_platform::write_private(
                &staging.join(format!("{}.sig", agora_protocol::release::RULES_LIST_FILE)),
                rules_sig.as_bytes(),
            )
            .map_err(|e| fail(e.to_string()))?;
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
        let kept = releases.join(version);
        match std::fs::rename(&staging, &kept) {
            Ok(()) => Ok(()),
            // Another `releases add` or `ReleaseKeep` of this version put its own checked folder in place meanwhile (one rename, so
            // a manifest there means the whole folder): kept all the same.
            Err(_) if kept.join(release::MANIFEST_FILE).is_file() => Ok(()),
            Err(e) => Err(fail(e.to_string())),
        }
    })();
    // Gone after the rename; left after a failure or when another one kept the version first.
    let _ = std::fs::remove_dir_all(&staging);
    result?;
    prune(&releases);
    Ok(manifest)
}

pub fn hub_releases(say: &Say, o: &Opts) -> ExitCode {
    let words: Vec<&str> = o.positional.iter().map(String::as_str).collect();
    let hub = hub_dir(o);
    let releases = agora_hub::releases::dir_in(&hub);
    match words.as_slice() {
        ["add", version] => {
            let version = version.trim_start_matches('v');
            // `--channel` (ADR-0019 Amendment A decision 3) only confirms the channel the version names (`X.Y.Z-preview.N` is preview).
            if !release::version_shape(version)
                || o.channel
                    .as_deref()
                    .is_some_and(|c| c != release::channel_of(version))
            {
                say.bad_arguments();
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
            let key_file = o
                .release_key
                .clone()
                .unwrap_or_else(|| hub.join("release-key"));
            match add(say, o, &hub, version, &key_file) {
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
            say.bad_arguments();
            ExitCode::from(2)
        }
    }
}

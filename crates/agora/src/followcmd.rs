//! `agora node follow FILE [--yes --fingerprint FP]` (ADR-0086 step 3, `docs/design/hub-takeover.md`): a machine that cannot find its
//! hub on the LAN after a takeover is handed the new hub's record (the file `agora hub takeover` wrote) and follows it. The record is
//! checked as an offered one is (one of the owner's own devices trusted here signed it); the person at the machine then confirms the
//! new hub and its certificate fingerprint (or names that fingerprint with `--yes`), and the record is kept, then its CA pinned in the
//! link folder (the one before kept as `ca.pem.before-<epoch>`, never read for trust). A running node dials it on its next try.

use std::io::IsTerminal;
use std::process::ExitCode;

use agora_i18n::key;
use agora_node::hub_record::{self, Taken};

use crate::{home, Opts, Say};

/// A SHA-256 in lowercase hex as `agora hub fingerprint` prints it: uppercase pairs joined by `:`.
pub(crate) fn fingerprint_text(hex: &str) -> String {
    hex.as_bytes()
        .chunks(2)
        .map(|p| String::from_utf8_lossy(p).to_uppercase())
        .collect::<Vec<_>>()
        .join(":")
}

/// A fingerprint as typed (any case, with or without `:` or spaces), as lowercase hex.
fn normalized(given: &str) -> String {
    given
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn bad(say: &Say) -> ExitCode {
    say.err(key!("cli-bad-arguments"), &[]);
    say.err(key!("cli-usage"), &[]);
    ExitCode::from(2)
}

pub fn node_follow(say: &Say, o: &Opts) -> ExitCode {
    let [path] = o.positional.as_slice() else {
        return bad(say);
    };
    // `--yes` names what it covers: exactly one fingerprint, and `--fingerprint` only with it.
    if o.yes != !o.fingerprints.is_empty() || o.fingerprints.len() > 1 {
        return bad(say);
    }
    let path = std::path::Path::new(path);
    let Some(r) = hub_record::read_file(path) else {
        say.err(
            key!("cli-follow-not-a-record"),
            &[("path", path.display().to_string().into())],
        );
        return ExitCode::from(1);
    };
    let data = o.data.clone().unwrap_or_else(|| home().join("data"));
    let link = crate::hubcli::link_dir();
    let held = match crate::hubcli::hold_link(&link) {
        Ok(h) => h,
        Err(_) => {
            say.err(key!("cli-follow-not-joined"), &[]);
            return ExitCode::from(1);
        }
    };
    let read = |name: &str| std::fs::read_to_string(held.dir().join(name)).ok();
    let (Some(pinned), Some(node_id)) = (read("ca.pem"), read("node-id")) else {
        say.err(key!("cli-follow-not-joined"), &[]);
        return ExitCode::from(1);
    };
    let devices = agora_node::device_trust::DeviceTrust::new(
        node_id.trim(),
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
    );
    let kept = hub_record::read(&data);
    let taken = hub_record::check_follow(
        &r,
        kept.as_ref(),
        &pinned,
        &devices,
        agora_node::grants::now_ms(),
    );
    let new_ca = match taken {
        Err(e) => {
            say.remote_error(&e.to_info());
            return ExitCode::from(1);
        }
        Ok(Taken::Same) => {
            say.out(
                key!("cli-follow-already"),
                &[("epoch", (r.epoch as i64).into())],
            );
            return ExitCode::SUCCESS;
        }
        Ok(Taken::New { new_ca, .. }) => new_ca,
    };
    let shown = |s: &str| agora_node::device_trust::shown(s, 64);
    let old = kept
        .as_ref()
        .map(|k| shown(&k.hub_name))
        .or_else(|| read("url").map(|u| shown(u.trim())))
        .unwrap_or_default();
    let fp = fingerprint_text(&r.ca_fingerprint);
    say.out(
        key!("cli-follow-offer"),
        &[
            ("old", old.into()),
            ("name", shown(&r.hub_name).into()),
            ("epoch", (r.epoch as i64).into()),
        ],
    );
    for a in &r.addresses {
        say.out(key!("cli-follow-address"), &[("address", shown(a).into())]);
    }
    say.out(
        key!("cli-follow-fingerprint"),
        &[("fingerprint", fp.clone().into())],
    );
    if o.yes {
        if normalized(&o.fingerprints[0]) != r.ca_fingerprint {
            say.err(
                key!("cli-follow-unmatched"),
                &[("fingerprint", shown(&o.fingerprints[0]).into())],
            );
            return ExitCode::from(1);
        }
    } else if std::io::stdin().is_terminal() {
        let question = say.text(key!("cli-follow-question"), &[]);
        if !matches!(
            crate::paircmd::ask(say, &question),
            crate::paircmd::Answer::Yes
        ) {
            say.out(key!("cli-follow-declined"), &[]);
            return ExitCode::SUCCESS;
        }
    } else {
        // Nobody to ask: the command that follows exactly this record, once the person compared the fingerprint.
        say.out(
            key!("cli-follow-not-asked"),
            &[(
                "command",
                format!(
                    "agora node follow {} --yes --fingerprint {}",
                    path.display(),
                    r.ca_fingerprint
                )
                .into(),
            )],
        );
        return ExitCode::from(2);
    }
    // The order an offered record follows: kept first (durable), then the CA pinned, under the link folder's guard.
    if hub_record::keep(&data, &r).is_err() {
        say.err(key!("cli-follow-failed"), &[]);
        return ExitCode::from(1);
    }
    if new_ca {
        let before = held.dir().join(format!("ca.pem.before-{}", r.epoch));
        // The folder's own address first (the old one kept beside the CA before, once per epoch), then the CA, as `Renewer::pin_ca`
        // does (t-832): `reconcile` finishes a follow only while the CA is not pinned, so a stop between two writes is finished at the
        // node's next dial, and a renewal and a later start reach the new hub.
        let pinned_ok = hub_record::first_url(&r).is_none_or(|url| {
            let kept = held.dir().join(format!("url.before-{}", r.epoch));
            (kept.exists()
                || read("url")
                    .is_none_or(|old| agora_platform::write_private(&kept, old.as_bytes()).is_ok()))
                && agora_platform::write_private(&held.dir().join("url"), url.as_bytes()).is_ok()
        }) && agora_platform::write_private(&before, pinned.as_bytes()).is_ok()
            && agora_platform::write_private(&held.dir().join("ca.pem"), r.ca_cert_pem.as_bytes())
                .is_ok();
        if !pinned_ok {
            // The kept record pins its CA at the node's next dial (`hub_record::reconcile`).
            say.err(key!("cli-follow-failed"), &[]);
            return ExitCode::from(1);
        }
    }
    say.out(
        key!("cli-follow-done"),
        &[
            ("epoch", (r.epoch as i64).into()),
            ("name", shown(&r.hub_name).into()),
        ],
    );
    ExitCode::SUCCESS
}

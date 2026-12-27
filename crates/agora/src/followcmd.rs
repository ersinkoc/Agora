//! `agora node follow FILE [--yes --fingerprint FP]` (ADR-0086 step 3, `docs/design/hub-takeover.md`): a machine that cannot find its
//! hub on the LAN after a takeover is handed the new hub's record (the file `agora hub takeover` wrote) and follows it. The record is
//! checked as an offered one is (one of the owner's own devices trusted here signed it); the person at the machine then confirms the
//! new hub and its certificate fingerprint (or names that fingerprint with `--yes`), and the record is kept, then its CA pinned in the
//! link folder (the one before kept as `ca.pem.before-<epoch>`, never read for trust). A running node dials it on its next try.

use std::io::IsTerminal;
use std::process::ExitCode;

use agora_i18n::key;
use agora_node::hub_record::{self, Taken};
use agora_protocol::hub_record::is_newer;
use agora_protocol::{Error, ErrorCode};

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
    say.bad_arguments();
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
    // Let go while the person reads: this machine's node may take a newer record meanwhile and pin its CA, which asks for the same guard.
    // All of it is looked at again before anything is written.
    let old_url = read("url");
    drop(held);
    let devices = agora_node::device_trust::DeviceTrust::new(
        node_id.trim(),
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
    );
    let kept = hub_record::read(&data);
    let check = |kept: Option<&agora_protocol::v1::HubRecord>, pinned: &str| {
        let taken =
            hub_record::check_follow(&r, kept, pinned, &devices, agora_node::grants::now_ms());
        // An older takeover's record names a CA this machine no longer pins, which the check reads as another Agora's: the person is
        // told what it is, a record older than the one kept.
        match (taken, kept) {
            (Err(e), Some(k))
                if e.code == ErrorCode::HubRecordOtherGroup
                    && k.group_id == r.group_id
                    && is_newer(k, &r) =>
            {
                Err(Error::new(ErrorCode::HubRecordStale)
                    .with("epoch", k.epoch.to_string().as_str())
                    .with("serial", k.serial.to_string().as_str()))
            }
            (taken, _) => taken,
        }
    };
    let new_ca = match check(kept.as_ref(), &pinned) {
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
        .or_else(|| old_url.map(|u| shown(u.trim())))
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
    // Checked again on what is kept and pinned now: while the person read the question, this machine's node may have taken a newer record
    // from its hub, which is never replaced by an older one (t-12881). The record's lock first, then the link folder's guard, as the node
    // takes them; both held until the last write (t-15663).
    let _locked = match hub_record::hold(&data, hub_record::LOCK_WAIT) {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
            say.err(key!("cli-follow-busy"), &[]);
            return ExitCode::from(1);
        }
        Err(_) => {
            say.err(key!("cli-follow-failed"), &[]);
            return ExitCode::from(1);
        }
    };
    let Ok(held) = crate::hubcli::hold_link(&link) else {
        say.err(key!("cli-follow-failed"), &[]);
        return ExitCode::from(1);
    };
    let read = |name: &str| std::fs::read_to_string(held.dir().join(name)).ok();
    // Joined to another hub or under another name meanwhile: another machine to the record than the one the person was asked about.
    let Some(pinned) = read("ca.pem").filter(|_| read("node-id").as_ref() == Some(&node_id)) else {
        say.err(key!("cli-follow-failed"), &[]);
        return ExitCode::from(1);
    };
    let new_ca = match check(hub_record::read(&data).as_ref(), &pinned) {
        Err(e) => {
            say.remote_error(&e.to_info());
            return ExitCode::from(1);
        }
        Ok(Taken::Same) => new_ca,
        Ok(Taken::New { new_ca, .. }) => new_ca,
    };
    // The order an offered record follows: kept first (durable), then the CA pinned, under the link folder's guard.
    let (link, write) = (held.dir(), &agora_platform::write_private_durable);
    if save(link, &data, &r, new_ca, &pinned, write).is_err() {
        // Once the record is kept, it pins its CA at the node's next dial (`hub_record::reconcile`).
        say.err(key!("cli-follow-failed"), &[]);
        return ExitCode::from(1);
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

/// Every write of a follow, in order: the record with what is noted beside it ([`hub_record::keep_with`]), then, when `new_ca`, the link
/// folder `link` (whose guard the caller holds; `pinned` is its CA until now): the folder's own address first (the old one kept beside
/// the CA before, once per epoch), then the CA, as `Renewer::pin_ca` does (t-832). `reconcile` finishes a follow only while the CA is not
/// pinned, so a stop between two writes is finished at the node's next dial, and a renewal and a later start reach the new hub.
fn save(
    link: &std::path::Path,
    data: &std::path::Path,
    r: &agora_protocol::v1::HubRecord,
    new_ca: bool,
    pinned: &str,
    write: &dyn Fn(&std::path::Path, &[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    hub_record::keep_with(data, r, pinned, write)?;
    if !new_ca {
        return Ok(());
    }
    if let Some(url) = hub_record::first_url(r) {
        let kept = link.join(format!("url.before-{}", r.epoch));
        if !kept.exists() {
            if let Ok(old) = std::fs::read_to_string(link.join("url")) {
                write(&kept, old.as_bytes())?;
            }
        }
        write(&link.join("url"), url.as_bytes())?;
    }
    write(
        &link.join(format!("ca.pem.before-{}", r.epoch)),
        pinned.as_bytes(),
    )?;
    write(&link.join("ca.pem"), r.ca_cert_pem.as_bytes())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use agora_node::uplink_client::CertSource;

    /// The link folder as the node pins in it.
    struct Folder(std::path::PathBuf);
    impl CertSource for Folder {
        fn current(&self) -> Option<(String, String)> {
            None
        }
        fn welcomed(&self, _capabilities: &[String]) {}
        fn accepted(&self, _cert_pem: &str) {}
        fn current_ca(&self) -> Option<String> {
            std::fs::read_to_string(self.0.join("ca.pem")).ok()
        }
        fn pin_ca(&self, ca_pem: &str, _epoch: u64, _url: Option<&str>) -> std::io::Result<()> {
            std::fs::write(self.0.join("ca.pem"), ca_pem)
        }
    }

    /// t-15485: `agora node follow` stopped between any two of its writes, on a machine that kept no record: before the record is kept
    /// nothing changed, and from then on the next dial finishes it. Never does the machine lose the record or end on no hub.
    #[test]
    fn a_follow_that_stops_anywhere_is_finished_at_the_next_dial() {
        let cert = |n: &str| {
            agora_hub::ca::Ca::generate(n)
                .unwrap()
                .cert_pem()
                .to_string()
        };
        let (old_ca, new_ca) = (cert("old"), cert("new"));
        let (owner, _) = agora_tui::device::Device::generate().unwrap();
        let now = agora_node::grants::now_ms();
        let mut r = agora_protocol::v1::HubRecord {
            group_id: "0123456789abcdef0123456789abcdef".into(),
            epoch: 2,
            serial: 1,
            hub_name: "new".into(),
            addresses: vec!["new.local:7443".into()],
            ca_fingerprint: hub_record::fingerprints(&new_ca)[0].clone(),
            ca_cert_pem: new_ca.clone(),
            issued_at_ms: now,
            signer_device_id: owner.id.clone(),
            ..Default::default()
        };
        r.signature = owner
            .sign(&agora_protocol::hub_record::signed_message(&r))
            .unwrap();
        let base = std::env::temp_dir().join(format!("agora-follow-stop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut whole = false;
        for stop in 0.. {
            let (link, data) = (
                base.join(format!("{stop}/link")),
                base.join(format!("{stop}/data")),
            );
            std::fs::create_dir_all(&link).unwrap();
            std::fs::create_dir_all(&data).unwrap();
            std::fs::write(link.join("ca.pem"), &old_ca).unwrap();
            std::fs::write(link.join("url"), "wss://old.local:7443").unwrap();
            let trusted = data.join(agora_node::approvals::TRUSTED_DEVICES_FILE);
            agora_node::device_trust::confirm(&trusted, &owner.id, &owner.public_key(), true)
                .unwrap();
            let devices = agora_node::device_trust::DeviceTrust::new("laptop", &trusted);
            let left = std::cell::Cell::new(stop);
            let write = |p: &std::path::Path, b: &[u8]| {
                if left.get() == 0 {
                    return Err(std::io::Error::other("stopped"));
                }
                left.set(left.get() - 1);
                std::fs::write(p, b)
            };
            whole = save(&link, &data, &r, true, &old_ca, &write).is_ok();
            // The next dial, as the uplink does it.
            let folder = Folder(link.clone());
            let ca = folder.current_ca().unwrap();
            let moved = hub_record::reconcile(&data, &ca, &devices, &folder, now);
            hub_record::leave_strange(&data, &folder.current_ca().unwrap(), 1);
            let kept = hub_record::read(&data).is_some();
            assert_eq!(kept, stop >= 2, "stop {stop}");
            assert_eq!(moved.is_some(), kept && !whole, "stop {stop}");
            let pinned = if kept { &new_ca } else { &old_ca };
            assert_eq!(&folder.current_ca().unwrap(), pinned, "stop {stop}");
            assert!(hub_record::left(&data).is_empty(), "stop {stop}");
            if whole {
                break;
            }
        }
        assert!(whole);
        let _ = std::fs::remove_dir_all(&base);
    }
}

//! `agora hub takeover --from EXPORT [--listen ADDR] [--name N]... [--replace] [--yes]` (ADR-0086 step 3, `docs/design/hub-takeover.md`
//! section 1): this machine becomes the hub of its Agora, from the last `agora hub export` of the old one, with its own new CA. The
//! next epoch's record is signed with this machine's terminal key (`tui-device.p8`), which must be one of the hub owner's own devices
//! (trusted and marked as the owner's on this machine's node, and the owner's in the export). Everything that can be checked is checked
//! before anything changes; the person at the terminal then confirms by typing the old hub's name. The record is also written to
//! `<hub dir>/hub-record-epoch<E>.bin` for `agora node follow` on machines that cannot find the new hub.

use std::io::IsTerminal;
use std::path::Path;
use std::process::ExitCode;

use agora_hub::hub::Hub;
use agora_hub::store::SqliteStore;
use agora_i18n::key;
use agora_protocol::{Error, ErrorCode};

use crate::{home, Opts, Say};

fn bad(say: &Say) -> ExitCode {
    say.err(key!("cli-bad-arguments"), &[]);
    say.err(key!("cli-usage"), &[]);
    ExitCode::from(2)
}

fn refused(say: &Say, e: Error) -> ExitCode {
    say.remote_error(&e.to_info());
    ExitCode::from(1)
}

/// A copy of the export in the hub folder, opened as a hub to look at (never the one put in place), removed when dropped.
struct Look {
    path: std::path::PathBuf,
}

impl Drop for Look {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path.display()));
        }
    }
}

pub fn hub_takeover(say: &Say, o: &Opts) -> ExitCode {
    let Some(src) = o.from.as_deref().map(Path::new) else {
        return bad(say);
    };
    let interactive = std::io::stdin().is_terminal();
    // `--yes` stands for the typed name only where nobody can type it, and names what it takes over (`--old-hub`), as the person types
    // it.
    if (o.yes && interactive) || o.yes != o.old_hub.is_some() {
        return bad(say);
    }
    let dir = crate::hubcli::hub_dir(o);
    // A hub already serving from this folder: refused before anything.
    if let Some(addr) = crate::hubcli::own_hub_addr(&dir) {
        let answers = addr.parse::<std::net::SocketAddr>().is_ok_and(|a| {
            std::net::TcpStream::connect_timeout(&a, std::time::Duration::from_millis(500)).is_ok()
        });
        if answers {
            return refused(say, Error::new(ErrorCode::HubTakeoverServing));
        }
    }
    if !matches!(agora_hub::store::check_import(src), Ok(())) {
        say.err(
            key!("cli-hub-import-invalid"),
            &[("path", src.display().to_string().into())],
        );
        return ExitCode::from(1);
    }
    let db = dir.join("hub.db");
    if db.exists() && agora_hub::store::has_state(&db) && !o.replace {
        say.err(
            key!("cli-hub-import-has-state"),
            &[("path", db.display().to_string().into())],
        );
        return ExitCode::from(1);
    }
    let listen = o
        .listen
        .clone()
        .unwrap_or_else(|| crate::hubcli::DEFAULT_LISTEN.to_string());
    let Ok(listen_addr) = listen.parse::<std::net::SocketAddr>() else {
        return bad(say);
    };
    // This machine's terminal key, never made here: it must already be one of the owner's devices.
    let Some(device) = std::fs::read(home().join("tui-device.p8"))
        .ok()
        .and_then(|b| agora_tui::device::Device::from_pkcs8(&b))
    else {
        return refused(
            say,
            Error::new(ErrorCode::HubTakeoverNotOwner).with("device_id", "tui-device.p8"),
        );
    };
    let not_owner =
        || Error::new(ErrorCode::HubTakeoverNotOwner).with("device_id", device.id.as_str());
    // This machine's node: it joined this Agora, and trusts the terminal key as the owner's.
    let data = o.data.clone().unwrap_or_else(|| home().join("data"));
    let link = crate::hubcli::link_dir();
    let read = |name: &str| std::fs::read_to_string(link.join(name)).ok();
    let (Some(pinned), Some(node_id)) = (read("ca.pem"), read("node-id")) else {
        return refused(say, Error::new(ErrorCode::HubTakeoverOtherGroup));
    };
    let devices = agora_node::device_trust::DeviceTrust::new(
        node_id.trim(),
        &data.join(agora_node::approvals::TRUSTED_DEVICES_FILE),
    );
    let now = agora_hub::server::now_ms();
    match devices.owner_signer(&device.id, now) {
        Ok(key) if key == device.public_key() => {}
        _ => return refused(say, not_owner()),
    }
    if let Err(e) = crate::hubcli::private_hub_dir(&dir) {
        say.err(key!("cli-hub-failed"), &[("reason", e.into())]);
        return ExitCode::from(1);
    }
    // The export, looked at as a hub: its record, its owner's devices, the machines whose keys were never recorded.
    let look = Look {
        path: dir.join("hub.db.takeover-look"),
    };
    let looked = std::fs::copy(src, &look.path)
        .map_err(|e| e.to_string())
        .and_then(|_| SqliteStore::open(&look.path).map_err(|e| e.to_string()))
        .and_then(|store| Hub::open(store).map_err(|e| e.to_string()));
    let old = match looked {
        Ok(h) => h,
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            return ExitCode::from(1);
        }
    };
    let Some(before) = old.hub_record() else {
        return refused(say, Error::new(ErrorCode::HubTakeoverNoRecord));
    };
    if old.owner_device_key(&device.id) != Some(device.public_key()) {
        return refused(say, not_owner());
    }
    // Bound to this machine's own joining: its kept record's group, or the CA it pinned, is the export's.
    let kept_group = agora_node::hub_record::read(&data).map(|r| r.group_id);
    let pinned_ok = agora_node::hub_record::fingerprints(&pinned).contains(&before.ca_fingerprint);
    if kept_group.as_deref() != Some(before.group_id.as_str()) && !pinned_ok {
        return refused(say, Error::new(ErrorCode::HubTakeoverOtherGroup));
    }
    let keyless = agora_hub::enroll::Enrollment::new(old.store())
        .keyless_nodes()
        .unwrap_or_default();
    drop(old);
    // This machine's own CA (made now if it has none), never the old hub's, and the names its certificate will carry.
    let ca = match crate::hubcli::load_or_create_ca(&dir) {
        Ok(ca) => ca,
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            return ExitCode::from(1);
        }
    };
    let ca_pem = ca.cert_pem().to_string();
    if agora_hub::hub_record::ca_fingerprint(&ca_pem).as_deref()
        == Some(before.ca_fingerprint.as_str())
    {
        return refused(
            say,
            Error::new(ErrorCode::HubRecordInvalid).with("field", "ca_fingerprint"),
        );
    }
    let names = match crate::hubcli::new_leaf(ca, &dir, listen_addr.ip(), &o.names, false) {
        Ok((leaf, _)) => leaf.names(),
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            return ExitCode::from(1);
        }
    };
    let addresses = crate::hubcli::record_addresses(&names, listen_addr.port());
    if addresses.is_empty() {
        say.err(
            key!("cli-takeover-no-address"),
            &[("listen", listen.clone().into())],
        );
        return ExitCode::from(1);
    }
    let name = agora_platform::hostname().unwrap_or_else(|| "agora".to_string());
    let facts = agora_hub::hub_record::Facts {
        name: name.chars().take(agora_hub::hub_record::MAX_NAME).collect(),
        addresses: addresses.clone(),
        ca_pem: ca_pem.clone(),
    };
    let mut record = agora_protocol::v1::HubRecord {
        group_id: before.group_id.clone(),
        epoch: before.epoch.saturating_add(1),
        serial: 1,
        hub_name: facts.name.clone(),
        addresses: addresses.clone(),
        ca_fingerprint: agora_hub::hub_record::ca_fingerprint(&ca_pem).unwrap_or_default(),
        ca_cert_pem: ca_pem.clone(),
        previous_record_hash: agora_hub::hub_record::record_hash(&before),
        issued_at_ms: now,
        signer_device_id: device.id.clone(),
        signature: Vec::new(),
    };
    // What the person confirms: the old hub, how old the state is, the new addresses and the new CA's fingerprint.
    let shown = |s: &str| agora_node::device_trust::shown(s, 64);
    let exported = std::fs::metadata(src)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    say.out(
        key!("cli-takeover-offer"),
        &[
            ("old", shown(&before.hub_name).into()),
            ("epoch", (record.epoch as i64).into()),
            ("when", crate::hubcli::utc(exported).into()),
        ],
    );
    for a in &addresses {
        say.out(key!("cli-follow-address"), &[("address", shown(a).into())]);
    }
    say.out(
        key!("cli-follow-fingerprint"),
        &[(
            "fingerprint",
            crate::followcmd::fingerprint_text(&record.ca_fingerprint).into(),
        )],
    );
    for n in &keyless {
        say.out(key!("cli-takeover-keyless"), &[("name", shown(n).into())]);
    }
    if interactive {
        let question = say.text(
            key!("cli-takeover-question"),
            &[("old", shown(&before.hub_name).into())],
        );
        let typed = crate::paircmd::ask_line(say, &question);
        if typed.as_deref().map(str::trim) != Some(before.hub_name.as_str()) {
            say.out(key!("cli-follow-declined"), &[]);
            return ExitCode::SUCCESS;
        }
    } else if !o.yes {
        say.out(key!("cli-takeover-not-asked"), &[]);
        return ExitCode::from(2);
    } else if o.old_hub.as_deref() != Some(before.hub_name.as_str()) {
        say.err(
            key!("cli-takeover-old-hub-mismatch"),
            &[
                (
                    "given",
                    shown(o.old_hub.as_deref().unwrap_or_default()).into(),
                ),
                ("old", shown(&before.hub_name).into()),
            ],
        );
        return ExitCode::from(1);
    }
    let Some(signature) = device.sign(&agora_protocol::hub_record::signed_message(&record)) else {
        say.err(key!("cli-follow-failed"), &[]);
        return ExitCode::from(1);
    };
    record.signature = signature;
    // The state put in place, then the record made the one in force on it.
    let kept = match crate::hubcli::import_db(&dir, src) {
        Ok(kept) => kept,
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            return ExitCode::from(1);
        }
    };
    let hub = match SqliteStore::open(&db)
        .map_err(|e| e.to_string())
        .and_then(|s| Hub::open(s).map_err(|e| e.to_string()))
    {
        Ok(h) => h,
        Err(reason) => {
            say.err(key!("cli-hub-failed"), &[("reason", reason.into())]);
            return ExitCode::from(1);
        }
    };
    hub.set_record_facts(Box::new(move || Some(facts.clone())));
    if let Err(e) = hub.take_over(&record, now) {
        return refused(say, e);
    }
    let file = dir.join(format!("hub-record-epoch{}.bin", record.epoch));
    if agora_hub::hub_record::encode(&record)
        .map(|bytes| agora_platform::write_private(&file, &bytes))
        .is_none_or(|r| r.is_err())
    {
        say.err(key!("cli-follow-failed"), &[]);
        return ExitCode::from(1);
    }
    if let Some(name) = kept {
        say.out(key!("cli-hub-import-kept"), &[("name", name.into())]);
    }
    say.out(
        key!("cli-takeover-done"),
        &[
            ("epoch", (record.epoch as i64).into()),
            ("file", file.display().to_string().into()),
            ("listen", listen.into()),
        ],
    );
    ExitCode::SUCCESS
}

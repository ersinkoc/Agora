//! ADR-0086 Amendment E, the plan's S4b (t-3558): the owner turns automatic takeover off from the hub's own machine, also while the hub
//! is paused (its lease lapsed, so it serves no window and no machine).
//!
//! `agora hub record --takeover-off` signs the next record without the takeover part with this machine's owner device and writes it
//! to [`FILE`] in the hub folder. The hub picks it up within [`TICK`] and takes it only when the file is a regular file no other user
//! can write (read through the caller's platform code), the record removes the takeover part and changes nothing else, and it passes
//! the publish checks a window's record passes (signed by one of the owner's devices, not revoked; the next serial of this hub's
//! chain). Taken or refused, the file is removed, the outcome is written to [`RESULT_FILE`] for the command and `agora status`, and
//! both are audit rows. No socket is opened for it: the paused hub's serve paths stay closed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agora_protocol::v1::HubRecord;
use agora_protocol::{Error, ErrorCode};
use prost::Message;

use crate::hub::Hub;
use crate::hub_record::has_takeover_part;

/// The offer, in the hub folder.
pub const FILE: &str = "record-offer";
/// What became of the last offer, in the hub folder.
pub const RESULT_FILE: &str = "record-offer-result";
/// The largest offer read (a record with its CA certificate is a few KiB).
pub const MAX_BYTES: u64 = 64 * 1024;
/// How often the hub looks for an offer.
pub const TICK: Duration = Duration::from_secs(1);
/// The `field` of a refusal for the file itself: a link, not a regular file, writable by another user, or too long.
pub const FILE_FIELD: &str = "offer_file";
/// The `field` of a refusal for a record that does more than remove the takeover part (or there was none to remove).
pub const PART_FIELD: &str = "takeover_part";
/// The result file's format.
const VERSION: &str = "1";

/// How the offer is read: `Ok(None)` when there is none; `Err(())` for a file refused as a file. The caller's platform code (this
/// crate has none): opened without following a link, a regular file no other user can write, at most [`MAX_BYTES`].
pub type Read = fn(&Path) -> Result<Option<Vec<u8>>, ()>;
/// How the offer is removed.
pub type Remove = fn(&Path) -> std::io::Result<()>;

/// The record `agora hub record --takeover-off` signs: the one in force (`current`) without its takeover part, as the next serial of
/// its chain, issued at `now_ms` by `signer_device_id`; unsigned.
pub fn takeover_off(current: &HubRecord, signer_device_id: &str, now_ms: u64) -> HubRecord {
    HubRecord {
        serial: current.serial.saturating_add(1),
        previous_record_hash: crate::hub_record::record_hash(current),
        issued_at_ms: now_ms,
        signer_device_id: signer_device_id.to_string(),
        signature: Vec::new(),
        takeover_members: Vec::new(),
        auto_takeover_until_ms: 0,
        takeover_signature: Vec::new(),
        takeover_hub_node_id: String::new(),
        ..current.clone()
    }
}

/// The offer's bytes, as [`FILE`] holds them and [`look`] reads them.
pub fn encode(offer: &HubRecord) -> Vec<u8> {
    offer.encode_to_vec()
}

/// Whether `offer` only removes the takeover part of `current`: it has none, `current` has one, and the record's own words (group,
/// epoch, name, addresses, CA) are the same. Its order, chain and signature are the publish checks'.
pub fn removes_only_the_part(offer: &HubRecord, current: &HubRecord) -> bool {
    has_takeover_part(current)
        && !has_takeover_part(offer)
        && offer.group_id == current.group_id
        && offer.epoch == current.epoch
        && offer.hub_name == current.hub_name
        && offer.addresses == current.addresses
        && offer.ca_fingerprint == current.ca_fingerprint
        && offer.ca_cert_pem == current.ca_cert_pem
}

/// What became of an offer, as [`RESULT_FILE`] holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outcome {
    /// When the hub took or refused it (wall ms).
    pub at_ms: u64,
    pub taken: bool,
    /// The record's serial, 0 for one that could not be read.
    pub serial: u64,
    /// For a refusal: its error code and, when it has one, its `field`.
    pub code: String,
    pub field: String,
}

impl Outcome {
    /// The file's text: one `key=value` per line.
    pub fn render(&self) -> String {
        format!(
            "version={VERSION}\nat_ms={}\ntaken={}\nserial={}\ncode={}\nfield={}\n",
            self.at_ms,
            u8::from(self.taken),
            self.serial,
            self.code,
            self.field
        )
    }

    /// The file read back; `None` for another version or a file that is not one. A code or field is kept only as the short ASCII
    /// word the hub writes.
    pub fn parse(text: &str) -> Option<Self> {
        let mut values: HashMap<&str, &str> = HashMap::new();
        for line in text.lines() {
            let (k, v) = line.split_once('=')?;
            values.insert(k, v);
        }
        if values.get("version") != Some(&VERSION) {
            return None;
        }
        let n = |k: &str| {
            values
                .get(k)
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0)
        };
        let word = |k: &str| {
            values
                .get(k)
                .filter(|v| {
                    v.len() <= 64
                        && v.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
                })
                .map_or_else(String::new, |v| (*v).to_string())
        };
        Some(Self {
            at_ms: n("at_ms"),
            taken: n("taken") == 1,
            serial: n("serial"),
            code: word("code"),
            field: word("field"),
        })
    }
}

/// One look for an offer in `dir`: `None` when there is none. Reads the store and writes it: off the runtime (the caller's blocking
/// thread, where the record is offered to the machines connected on the runtime). `stuck` is the watch's own: set when an offer could
/// not be removed (a folder by that name), so it is refused and audited once, not every second, until it is gone.
pub fn look(
    dir: &Path,
    hub: &Hub,
    read: Read,
    remove: Remove,
    write: crate::lease_watch::Write,
    now_ms: u64,
    stuck: &mut bool,
) -> Option<Outcome> {
    let path = dir.join(FILE);
    if *stuck {
        if path.symlink_metadata().is_ok() {
            return None;
        }
        *stuck = false;
    }
    let read = read(&path);
    let bytes = match read {
        Ok(None) => return None,
        Ok(Some(b)) => Ok(b),
        Err(()) => Err(Error::new(ErrorCode::HubRecordInvalid).with("field", FILE_FIELD)),
    };
    let record = bytes.and_then(|b| {
        HubRecord::decode(b.as_slice())
            .map_err(|_| Error::new(ErrorCode::HubRecordInvalid).with("field", "record"))
    });
    let serial = record.as_ref().map_or(0, |r| r.serial);
    let taken = record.and_then(|r| crate::server::take_record_offer(hub, &r));
    // Taken or refused, it is not looked at again: a refusal is written once, not every second.
    *stuck = remove(&path).is_err() && path.symlink_metadata().is_ok();
    let (code, field) = match &taken {
        Ok(()) => (String::new(), String::new()),
        Err(e) => (
            e.code.as_str().to_string(),
            match e.params.get("field") {
                Some(agora_protocol::error::ParamValue::Str(f)) => f.clone(),
                _ => String::new(),
            },
        ),
    };
    let outcome = Outcome {
        at_ms: now_ms,
        taken: taken.is_ok(),
        serial,
        code,
        field,
    };
    let (action, said) = if outcome.taken {
        (
            format!("hub.record_offer_taken[serial={serial}]"),
            "taken".to_string(),
        )
    } else if outcome.field.is_empty() {
        ("hub.record_offer_refused".to_string(), outcome.code.clone())
    } else {
        (
            "hub.record_offer_refused".to_string(),
            format!("{}:{}", outcome.code, outcome.field),
        )
    };
    if crate::audit::Audit::new(hub.store())
        .record(now_ms, "hub", &action, "", &said)
        .is_err()
    {
        hub.note_lost_audit("hub.record_offer", "row_missing");
    }
    crate::log_line!(
        "hub: the owner's request to turn automatic takeover off from this machine was {}",
        if outcome.taken { "taken" } else { "refused" }
    );
    let _ = write(&dir.join(RESULT_FILE), outcome.render().as_bytes());
    Some(outcome)
}

/// Looks for an offer in `dir` every [`TICK`] for as long as the runtime runs. Spawned by the program that runs the hub, once the
/// hub's record facts are set (the publish checks need them).
pub async fn watch(
    dir: PathBuf,
    hub: Arc<Hub>,
    read: Read,
    remove: Remove,
    write: crate::lease_watch::Write,
) {
    let mut stuck = false;
    loop {
        tokio::time::sleep(TICK).await;
        let (dir, hub) = (dir.clone(), Arc::clone(&hub));
        let looked = tokio::task::spawn_blocking(move || {
            let seen = look(
                &dir,
                &hub,
                read,
                remove,
                write,
                crate::server::now_ms(),
                &mut stuck,
            );
            (seen, stuck)
        })
        .await;
        if let Ok((_, now_stuck)) = looked {
            stuck = now_stuck;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::TakeoverMember;

    fn with_part() -> HubRecord {
        HubRecord {
            group_id: "g".into(),
            epoch: 1,
            serial: 4,
            hub_name: "blackview".into(),
            addresses: vec!["blackview.local:7443".into()],
            ca_fingerprint: "f".into(),
            ca_cert_pem: "pem".into(),
            takeover_hub_node_id: "node-blackview".into(),
            takeover_members: vec![TakeoverMember {
                node_id: "node-mac".into(),
                candidate: true,
            }],
            auto_takeover_until_ms: 9,
            takeover_signature: vec![1; 64],
            ..Default::default()
        }
    }

    fn off(current: &HubRecord) -> HubRecord {
        takeover_off(current, "browser-1", 1)
    }

    /// Only the takeover part goes: anything else changed, a part left in, or nothing to remove is refused.
    #[test]
    fn an_offer_may_only_remove_the_takeover_part() {
        let current = with_part();
        assert!(removes_only_the_part(&off(&current), &current));
        let other_address = HubRecord {
            addresses: vec!["evil.example:7443".into()],
            ..off(&current)
        };
        assert!(!removes_only_the_part(&other_address, &current));
        let other_name = HubRecord {
            hub_name: "other".into(),
            ..off(&current)
        };
        assert!(!removes_only_the_part(&other_name, &current));
        let other_epoch = HubRecord {
            epoch: 2,
            ..off(&current)
        };
        assert!(!removes_only_the_part(&other_epoch, &current));
        let part_left = HubRecord {
            auto_takeover_until_ms: 5,
            ..off(&current)
        };
        assert!(!removes_only_the_part(&part_left, &current));
        // Nothing to remove.
        let plain = off(&current);
        assert!(!removes_only_the_part(&off(&plain), &plain));
    }

    fn read(path: &Path) -> Result<Option<Vec<u8>>, ()> {
        match std::fs::read(path) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(()),
        }
    }

    /// The platform refused the file (a link, writable by another user).
    fn refused(_: &Path) -> Result<Option<Vec<u8>>, ()> {
        Err(())
    }

    fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::write(path, bytes)
    }

    fn remove(path: &Path) -> std::io::Result<()> {
        std::fs::remove_file(path)
    }

    /// ADR-0086 Amendment E (S4b, agent-224's gate for S5): a hub paused by its lease (automatic takeover on, its two other machines
    /// silent) takes the owner's record that only turns automatic takeover off from its own folder, and serves again; an offer that
    /// changes more, one signed by someone else's device, and a file the platform refused are each refused, removed and audited, and
    /// change nothing.
    #[test]
    fn a_paused_hub_takes_the_owners_takeover_off_from_its_folder_and_serves_again() {
        use crate::devices::tests::Key;
        use crate::lease_watch::{look as lease_look, Observer};
        use crate::server::now_ms;
        let dir = std::env::temp_dir().join(format!("agora-offer-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hub = Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap();
        let devices = crate::devices::Devices::new(hub.store());
        let (mine, theirs) = (Key::new(), Key::new());
        devices
            .register("owner", &mine.register("browser-1", "Laptop", 1), 1)
            .unwrap();
        devices
            .register("eda", &theirs.register("browser-9", "Eda", 1), 1)
            .unwrap();
        // This hub's own machine, `home`, by its id and certificate; `desk` and `laptop` are the other two listed.
        let ca = crate::ca::Ca::generate("hub ca").unwrap();
        let issue = |node: &str| {
            let mut e = crate::enroll::Enrollment::new(hub.store());
            let code = e.create_code(now_ms()).unwrap();
            let (_, csr) = crate::ca::new_device_request().unwrap();
            e.redeem(&ca, &code, node, &csr, now_ms()).unwrap().cert_pem
        };
        let home = issue("home");
        issue("desk");
        issue("laptop");
        hub.set_local_node_source(Box::new(move || {
            Some((b"home".to_vec(), home.clone().into_bytes()))
        }));
        let pem = ca.cert_pem().to_string();
        let facts_pem = pem.clone();
        hub.set_record_facts(Box::new(move || {
            Some(crate::hub_record::Facts {
                name: "blackview".into(),
                addresses: vec!["blackview.local:7443".into()],
                ca_pem: facts_pem.clone(),
            })
        }));
        let sign = |key: &Key, device: &str, mut r: HubRecord| {
            r.signer_device_id = device.into();
            r.signature = key.sign(&agora_protocol::hub_record::signed_message(&r));
            r
        };
        let mut on = sign(
            &mine,
            "browser-1",
            HubRecord {
                group_id: hub.group_id().unwrap(),
                epoch: 1,
                serial: 1,
                hub_name: "blackview".into(),
                addresses: vec!["blackview.local:7443".into()],
                ca_fingerprint: crate::hub_record::ca_fingerprint(&pem).unwrap(),
                ca_cert_pem: pem,
                issued_at_ms: now_ms(),
                takeover_hub_node_id: "home".into(),
                takeover_members: vec![
                    TakeoverMember {
                        node_id: "desk".into(),
                        candidate: true,
                    },
                    TakeoverMember {
                        node_id: "laptop".into(),
                        candidate: true,
                    },
                ],
                auto_takeover_until_ms: now_ms() + 86_400_000,
                ..Default::default()
            },
        );
        on.takeover_signature =
            mine.sign(&agora_protocol::hub_record::takeover_signed_message(&on));
        hub.publish_hub_record(on.clone(), now_ms()).unwrap();
        // Paused: it hears one of its three machines.
        let base = std::time::Instant::now();
        let mut observer = Observer::new(now_ms());
        lease_look(&hub, &mut observer, base, now_ms());
        assert!(observer.observed().enforced);
        assert!(hub.lease_lapsed());

        let offer = |r: &HubRecord| std::fs::write(dir.join(FILE), encode(r)).unwrap();
        let result = || Outcome::parse(&std::fs::read_to_string(dir.join(RESULT_FILE)).unwrap());
        // What `agora hub record --takeover-off` signs.
        let off_record = |key: &Key, device: &str| {
            let mut r = takeover_off(&on, device, now_ms());
            r.signature = key.sign(&agora_protocol::hub_record::signed_message(&r));
            r
        };
        let mut stuck = false;
        // Nothing offered: nothing done.
        assert_eq!(
            look(&dir, &hub, read, remove, write, now_ms(), &mut stuck),
            None
        );
        // More than the part: refused, removed, audited; the record in force is the same.
        let moved = sign(
            &mine,
            "browser-1",
            HubRecord {
                addresses: vec!["elsewhere.example:7443".into()],
                ..off_record(&mine, "browser-1")
            },
        );
        offer(&moved);
        let o = look(&dir, &hub, read, remove, write, now_ms(), &mut stuck).unwrap();
        assert!(!o.taken);
        assert_eq!((o.serial, o.field.as_str()), (2, PART_FIELD));
        assert_eq!(result(), Some(o));
        assert!(!dir.join(FILE).exists());
        // Someone else's device.
        offer(&off_record(&theirs, "browser-9"));
        let o = look(&dir, &hub, read, remove, write, now_ms(), &mut stuck).unwrap();
        assert_eq!((o.taken, o.code.as_str()), (false, "hub.record_untrusted"));
        // A file the platform refused.
        offer(&off_record(&mine, "browser-1"));
        let o = look(&dir, &hub, refused, remove, write, now_ms(), &mut stuck).unwrap();
        assert_eq!((o.taken, o.field.as_str()), (false, FILE_FIELD));
        assert!(!dir.join(FILE).exists());
        // One that cannot be removed (a folder by that name): refused and audited once, not every second, until it is gone.
        std::fs::create_dir(dir.join(FILE)).unwrap();
        let o = look(&dir, &hub, read, remove, write, now_ms(), &mut stuck).unwrap();
        assert_eq!((o.taken, o.field.as_str()), (false, FILE_FIELD));
        assert!(stuck);
        assert_eq!(
            look(&dir, &hub, read, remove, write, now_ms(), &mut stuck),
            None
        );
        std::fs::remove_dir(dir.join(FILE)).unwrap();
        assert_eq!(
            look(&dir, &hub, read, remove, write, now_ms(), &mut stuck),
            None
        );
        assert!(!stuck);
        assert_eq!(hub.hub_record(), Some(on.clone()));
        assert!(hub.lease_lapsed());

        // The owner's own: taken while paused, and the hub serves again at its next look.
        offer(&off_record(&mine, "browser-1"));
        let o = look(&dir, &hub, read, remove, write, now_ms(), &mut stuck).unwrap();
        assert!(o.taken, "{o:?}");
        assert_eq!(result(), Some(o));
        let now = hub.hub_record().unwrap();
        assert_eq!(now.serial, 2);
        assert!(!has_takeover_part(&now));
        lease_look(&hub, &mut observer, base, now_ms());
        assert!(!observer.observed().enforced);
        assert!(!hub.lease_lapsed());
        let rows = crate::audit::Audit::new(hub.store())
            .list(0, None, 100)
            .unwrap();
        let said = |action: &str, outcome: &str| {
            rows.iter()
                .any(|r| r.action == action && r.outcome == outcome)
        };
        assert!(said(
            "hub.record_offer_refused",
            "hub.record_invalid:takeover_part"
        ));
        assert!(said("hub.record_offer_refused", "hub.record_untrusted"));
        assert!(said(
            "hub.record_offer_refused",
            "hub.record_invalid:offer_file"
        ));
        assert!(said("hub.record_offer_taken[serial=2]", "taken"));
        assert!(said("hub.lease_regained", "regained"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The result file reads back, and only short ASCII words are kept from it.
    #[test]
    fn the_result_reads_back_and_keeps_only_short_words() {
        let o = Outcome {
            at_ms: 1_800_000_000_000,
            taken: false,
            serial: 5,
            code: "hub.record_untrusted".into(),
            field: String::new(),
        };
        assert_eq!(Outcome::parse(&o.render()), Some(o.clone()));
        let odd = o.render().replace("hub.record_untrusted", "\u{202e}x y");
        assert_eq!(Outcome::parse(&odd).unwrap().code, "");
        assert_eq!(Outcome::parse("version=2\n"), None);
        assert_eq!(Outcome::parse("garbage"), None);
    }
}

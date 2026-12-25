//! What the node knows about its own link to the hub, written where `agora status` and `agora doctor` can read it.
//!
//! `agora status` used to print the hub the machine was *configured* for as "connected", also while every dial failed (macOS answers
//! `No route to host` until the program is allowed onto the local network). The node is the only one that knows, so it writes one
//! small file in its data directory on every change. This is node-local state, not a protocol message: nothing about it goes to the hub.
//! No user-facing text here: the reader renders a stable code and one parameter from `locales/`.

use std::path::Path;

/// File name inside the node's data directory.
pub const FILE: &str = "hub-link";

/// Longest `param` kept (the reason text is only a parameter, never matched by a reader).
const PARAM_MAX: usize = 200;

/// Link codes (stable; the suffix of the reader's locale keys). Unknown errors are [`OTHER`] with the raw text as the parameter.
pub const UNREACHABLE: &str = "link.unreachable";
pub const NOT_PERMITTED: &str = "link.not_permitted";
pub const REFUSED: &str = "link.refused";
pub const CERTIFICATE: &str = "link.certificate";
pub const HUB_REFUSED: &str = "link.hub_refused";
/// t-12911: the hub answered and refused this machine's own certificate in the TLS handshake ([`CERTIFICATE`] is this machine not
/// trusting the hub's); the machine has to join again.
pub const MACHINE_CERTIFICATE: &str = "link.machine_certificate";
pub const CLOSED: &str = "link.closed";
/// t-6238: the hub refused one of this node's events (it holds another at that number); the parameter is the number. The node holds
/// off before sending it again.
pub const EVENT_REFUSED: &str = "link.event_refused";
/// The hub record this machine keeps cannot be read (the parameter is the system's text), so it cannot tell whether a hub is the one it
/// follows: no link is opened until it can.
pub const RECORD_UNREADABLE: &str = "link.record_unreadable";
/// ADR-0212: this machine belongs to another Agora now and its earlier activity record could not be set aside (the parameter is the
/// system's text): no link is opened until it can be.
pub const RECORD_NOT_SET_ASIDE: &str = "link.record_not_set_aside";
pub const OTHER: &str = "link.other";

const KNOWN: [&str; 11] = [
    UNREACHABLE,
    NOT_PERMITTED,
    REFUSED,
    CERTIFICATE,
    HUB_REFUSED,
    MACHINE_CERTIFICATE,
    CLOSED,
    EVENT_REFUSED,
    RECORD_UNREADABLE,
    RECORD_NOT_SET_ASIDE,
    OTHER,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkState {
    /// The node started and has not yet reached the hub.
    Connecting,
    /// The hub accepted the connection and it is open now.
    Up,
    /// The last attempt failed (or the link was lost): a stable code and the detail as a parameter.
    Down { code: &'static str, param: String },
}

/// Whether an [`UNREACHABLE`] detail is what macOS answers a program it keeps off the local network (`EHOSTUNREACH`, at once). A machine
/// that is off is "timed out" or "host is down" there, and no network at all "network is unreachable" (F517956).
pub fn no_route(detail: &str) -> bool {
    let t = detail.to_lowercase();
    t.contains("no route to host") || t.contains("os error 65)")
}

/// Maps a transport error text to a code. Matches the OS error number and the text, for the three systems Agora runs on.
pub fn code_for_transport(text: &str) -> &'static str {
    let t = text.to_lowercase();
    let has = |s: &str| t.contains(s);
    // An alert is the other side's word, so one about a certificate is about this machine's.
    if t.split_once("received fatal alert: ")
        .is_some_and(|(_, a)| {
            a.contains("certificate") || a.starts_with("unknownca") || a.starts_with("accessdenied")
        })
    {
        return MACHINE_CERTIFICATE;
    }
    if has("certificate") || has("unknownissuer") || has("invalid peer") || has("badsignature") {
        CERTIFICATE
    } else if has("no route to host")
        || has("network is unreachable")
        || has("host is unreachable")
        || has("host is down")
        || has("timed out")
        || has("os error 65)")
        || has("os error 51)")
        || has("os error 101)")
        || has("os error 113)")
        || has("os error 10065)")
        || has("os error 10051)")
    {
        UNREACHABLE
    } else if has("operation not permitted")
        || has("permission denied")
        || has("os error 1)")
        || has("os error 13)")
        || has("os error 10013)")
    {
        NOT_PERMITTED
    } else if has("connection refused")
        || has("os error 61)")
        || has("os error 111)")
        || has("os error 10061)")
    {
        REFUSED
    } else {
        OTHER
    }
}

impl LinkState {
    /// The state for a failed attempt: the transport's own text.
    pub fn down_transport(text: &str) -> Self {
        Self::Down {
            code: code_for_transport(text),
            param: clip(text),
        }
    }

    /// The hub closed the connection saying why: its stable error code is the parameter.
    pub fn down_hub_refused(code: &str) -> Self {
        Self::Down {
            code: HUB_REFUSED,
            param: clip(code),
        }
    }

    pub fn down(code: &'static str, param: &str) -> Self {
        Self::Down {
            code,
            param: clip(param),
        }
    }

    fn encode(&self) -> String {
        match self {
            Self::Connecting => "connecting\n".into(),
            Self::Up => "up\n".into(),
            Self::Down { code, param } => format!("down\n{code}\n{param}\n"),
        }
    }

    /// Reads what [`Self::write`] wrote; `None` for a missing or unreadable file (an older node, or none running).
    pub fn read(dir: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(dir.join(FILE)).ok()?;
        let mut lines = text.lines();
        match lines.next()? {
            "connecting" => Some(Self::Connecting),
            "up" => Some(Self::Up),
            "down" => {
                let code = lines.next()?;
                let code = KNOWN.iter().find(|k| **k == code).copied().unwrap_or(OTHER);
                Some(Self::Down {
                    code,
                    param: lines.next().unwrap_or("").to_string(),
                })
            }
            _ => None,
        }
    }

    /// The address of the hub the node is connected to now and this machine's name there, as [`Self::write_connected`] noted them. `None`
    /// while the link is not up, and for a note without them (an older node).
    pub fn connected(dir: &Path) -> Option<(String, String)> {
        let text = std::fs::read_to_string(dir.join(FILE)).ok()?;
        let mut lines = text.lines();
        if lines.next()? != "up" {
            return None;
        }
        // The process comes first.
        let (machine, url) = (lines.nth(1)?, lines.next()?);
        (!machine.is_empty() && url.starts_with("wss://"))
            .then(|| (url.to_string(), machine.to_string()))
    }

    /// Whether the node is connected to another hub than the one whose CA is `ca_pem` (the link folder's own): this machine was enrolled
    /// elsewhere since the link opened. By the CA, never by the address: one hub has several, and a node that follows a takeover dials
    /// the new one by itself. `false` while the link is not up, and when either side cannot be told.
    pub fn connected_elsewhere(dir: &Path, ca_pem: &str) -> bool {
        if Self::connected(dir).is_none() {
            return false;
        }
        let noted = std::fs::read_to_string(dir.join(FILE))
            .ok()
            .and_then(|t| t.lines().nth(4).map(|l| l.replace(':', "").to_lowercase()));
        match (noted, crate::pairing_client::ca_fingerprint(ca_pem)) {
            (Some(noted), Some(own)) => noted != own,
            _ => false,
        }
    }

    /// Writes the state for `agora status`, and says whether it was kept (the link itself never depends on it).
    pub fn write(&self, dir: &Path) -> bool {
        write_note(dir, &self.encode())
    }

    /// The local desktop also needs the identity of the connection the node took.
    /// Older readers still see `up` on its first line.
    pub(crate) fn write_connected(dir: &Path, machine: &str, url: &str, ca_pem: &str) -> bool {
        use rustls::pki_types::{pem::PemObject, CertificateDer};

        if !url.starts_with("wss://")
            || [machine, url]
                .iter()
                .any(|text| text.chars().any(char::is_control))
        {
            return Self::Up.write(dir);
        }
        let Some(Ok(ca)) = CertificateDer::pem_slice_iter(ca_pem.as_bytes()).next() else {
            return Self::Up.write(dir);
        };
        let digest = ring::digest::digest(&ring::digest::SHA256, ca.as_ref());
        let fingerprint = digest
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":");
        if agora_platform::close_to_others(dir).is_err() {
            return Self::Up.write(dir);
        }
        let text = format!(
            "up\n{}\n{machine}\n{url}\n{fingerprint}\n",
            std::process::id()
        );
        agora_platform::write_private(&dir.join(FILE), text.as_bytes()).is_ok()
            || Self::Up.write(dir)
    }

    /// Removes the file (a node that starts, so an earlier run's state is never read as this one's).
    pub fn clear(dir: &Path) {
        let _ = std::fs::remove_file(dir.join(FILE));
    }
}

/// When the new state cannot be written (a full disk), the old one goes: it would be read as true ("connected" while the link is down).
fn write_note(dir: &Path, text: &str) -> bool {
    let tmp = dir.join(format!("{FILE}.tmp"));
    let kept = std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, dir.join(FILE)))
        .is_ok();
    if !kept {
        let _ = std::fs::remove_file(&tmp);
        LinkState::clear(dir);
    }
    kept
}

fn clip(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(PARAM_MAX)
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// t-13343: a state that cannot be written leaves none, never the one before it.
    #[test]
    fn a_state_that_cannot_be_written_does_not_leave_the_old_one() {
        let dir = std::env::temp_dir().join(format!("agora-link-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        LinkState::Up.write(&dir);
        assert_eq!(LinkState::read(&dir), Some(LinkState::Up), "control");
        // A folder in the way of the file it writes first: the write fails as on a full disk.
        std::fs::create_dir(dir.join(format!("{FILE}.tmp"))).unwrap();
        assert!(!LinkState::Connecting.write(&dir));
        assert_eq!(LinkState::read(&dir), None);
        // Room again, and the link does not change any more: the state it has is there.
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let every = std::time::Duration::from_millis(5);
            let room = async {
                tokio::time::sleep(every * 4).await;
                assert_eq!(LinkState::read(&dir), None, "control: no room yet");
                std::fs::remove_dir(dir.join(format!("{FILE}.tmp"))).unwrap();
            };
            let notes = crate::uplink_disk::Notes::start();
            let at = dir.clone();
            notes.write(Some(every), move || LinkState::Up.write(&at));
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                room.await;
                while LinkState::read(&dir).is_none() {
                    tokio::time::sleep(every).await;
                }
            })
            .await
            .unwrap();
        });
        assert_eq!(LinkState::read(&dir), Some(LinkState::Up));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn os_errors_map_to_a_small_set_of_codes() {
        for (text, code) in [
            ("No route to host (os error 65)", UNREACHABLE),
            ("No route to host (os error 113)", UNREACHABLE),
            ("Network is unreachable (os error 101)", UNREACHABLE),
            ("Operation not permitted (os error 1)", NOT_PERMITTED),
            ("Permission denied (os error 13)", NOT_PERMITTED),
            ("timed out", UNREACHABLE),
            ("Host is down (os error 64)", UNREACHABLE),
            ("Connection refused (os error 111)", REFUSED),
            ("Connection refused (os error 61)", REFUSED),
            ("invalid peer certificate: UnknownIssuer", CERTIFICATE),
            (
                "websocket: IO error: received fatal alert: UnknownCA",
                MACHINE_CERTIFICATE,
            ),
            (
                "received fatal alert: CertificateExpired",
                MACHINE_CERTIFICATE,
            ),
            ("received fatal alert: BadCertificate", MACHINE_CERTIFICATE),
            ("received fatal alert: AccessDenied", MACHINE_CERTIFICATE),
            ("received fatal alert: HandshakeFailure", OTHER),
            ("something nobody has seen (os error 999)", OTHER),
            ("a different error (os error 1111)", OTHER),
            ("", OTHER),
        ] {
            assert_eq!(code_for_transport(text), code, "{text}");
        }
    }

    #[test]
    fn a_state_survives_the_file_and_an_unknown_code_reads_as_other() {
        let d = std::env::temp_dir().join(format!("agora-linkstate-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(LinkState::read(&d), None);
        for s in [
            LinkState::Connecting,
            LinkState::Up,
            LinkState::down_transport("No route to host (os error 65)"),
            LinkState::down_hub_refused("protocol.producer_mismatch"),
            LinkState::down_transport("received fatal alert: UnknownCA"),
        ] {
            s.write(&d);
            assert_eq!(LinkState::read(&d), Some(s));
        }
        std::fs::write(d.join(FILE), "down\nlink.from_the_future\nx\n").unwrap();
        assert_eq!(
            LinkState::read(&d),
            Some(LinkState::Down {
                code: OTHER,
                param: "x".into()
            })
        );
        std::fs::write(d.join(FILE), "garbage\n").unwrap();
        assert_eq!(LinkState::read(&d), None);
        LinkState::clear(&d);
        assert_eq!(LinkState::read(&d), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The address of the connection the node has now is read only while the link is up; a note without one (an older node) has none.
    #[test]
    fn the_connected_address_is_read_only_while_the_link_is_up() {
        let d = std::env::temp_dir().join(format!("agora-linkurl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(LinkState::connected(&d), None);
        let ca = rcgen::generate_simple_self_signed(vec!["hub".into()])
            .unwrap()
            .cert
            .pem();
        assert!(LinkState::write_connected(
            &d,
            "mac",
            "wss://old.example:7443",
            &ca
        ));
        assert_eq!(LinkState::read(&d), Some(LinkState::Up));
        assert_eq!(
            LinkState::connected(&d),
            Some(("wss://old.example:7443".into(), "mac".into()))
        );
        // Another hub is told by its CA.
        let other = rcgen::generate_simple_self_signed(vec!["other".into()])
            .unwrap()
            .cert
            .pem();
        assert!(!LinkState::connected_elsewhere(&d, &ca));
        assert!(LinkState::connected_elsewhere(&d, &other));
        assert!(!LinkState::connected_elsewhere(&d, "not a certificate"));
        std::fs::write(d.join(FILE), "up\n12\nmac\nwss://old.example:7443\n").unwrap();
        assert!(
            !LinkState::connected_elsewhere(&d, &other),
            "a note without a CA says nothing"
        );
        for other in [
            "up\n",
            "connecting\n",
            "down\nlink.closed\nmac\nwss://old.example:7443\n",
            "up\n12\nmac\nnot an address\n",
        ] {
            std::fs::write(d.join(FILE), other).unwrap();
            assert_eq!(LinkState::connected(&d), None, "{other}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_parameter_is_one_bounded_line() {
        let s = LinkState::down_transport(&format!("a\nb{}", "x".repeat(500)));
        let LinkState::Down { param, .. } = s else {
            panic!("down expected")
        };
        assert!(!param.contains('\n') && param.chars().count() == PARAM_MAX);
    }
}

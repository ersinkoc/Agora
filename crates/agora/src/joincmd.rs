//! `agora join [ADDRESS]` (ADR-0065, `docs/specs/pairing.md` section 5): this machine asks a hub to let it in, shows the person a number
//! to compare with the one on the hub's screen, and, once the owner approved, keeps the certificate in the link folder exactly as
//! `agora node enroll` does.
//!
//! The protocol and every check of what the hub delivers are in `agora_node::pairing_client`; this file is the person's side: the key
//! this machine generates (it never leaves it), the one line that shows the number, the sentences, and what is stored.

use std::io::Write;
use std::process::ExitCode;

use agora_hub::ca::{csr_der, new_device_request};
use agora_i18n::key;
use agora_node::pairing_client::{pair, split_address, PairError, Timeouts, Wanted};

use crate::hubcli::{hold_to_join, link_dir, EnrollmentStart, LINK_GUARD_WAIT};
use crate::{Opts, Say};

/// A machine that joined: the id the hub knows it by, and the devices the hub listed with its approval (ADR-0065 decision 5).
pub(crate) struct Joined {
    pub id: String,
    pub devices: Vec<agora_protocol::v1::DeviceInfo>,
}

/// ADR-0065 decision 5 (M7.5): the owner is at this machine now; the devices the hub listed can be trusted here in the same step, as
/// after `agora node enroll` (`trustcli::offer`: fingerprints shown, asked on this terminal, `--yes --fingerprint` for a script, other
/// people's only with `--include-others`). `--replace` here means the link; it never replaces a device's key, which takes
/// `agora node trust --from-hub --replace`. Nothing is asked when the hub listed none (an older hub).
pub(crate) fn offer_devices(
    say: &Say,
    o: &Opts,
    devices: &[agora_protocol::v1::DeviceInfo],
) -> ExitCode {
    if devices.is_empty() {
        return ExitCode::SUCCESS;
    }
    let t = Opts {
        yes: o.yes,
        fingerprints: o.fingerprints.clone(),
        include_others: o.include_others,
        data: o.data.clone(),
        ..Opts::default()
    };
    crate::trustcli::offer(say, &t, devices)
}

/// How a join ended without joining. The sentence was already printed.
pub(crate) enum Stop {
    /// The person gave nothing usable (an address that is not one, a node that is already linked).
    Usage,
    Failed,
}

impl Stop {
    pub(crate) fn code(&self) -> ExitCode {
        match self {
            Self::Usage => ExitCode::from(2),
            Self::Failed => ExitCode::from(1),
        }
    }
}

/// How long `agora join` listens for hubs that are open for new machines.
const SEARCH: std::time::Duration = std::time::Duration::from_secs(3);

/// ADR-0086 step 3: where the hubs of `group_id` answer `AGORA-FIND1` on this machine's LAN, as `host:port` of each: IPv4 broadcast (as
/// `agora join` asks; the address the answer came from) and IPv6 multicast on each interface with a link-local address (the address the
/// hub announced on the link its answer came in on), at once, each with its own random nonce (a hub answers a nonce once), each hub
/// address once, the IPv4 ones first. The port is that of its `wss://` listener.
pub(crate) fn find_group_hubs(group_id: &str, _epoch: u64) -> Vec<String> {
    let (mut nonce4, mut nonce6) = ([0u8; 16], [0u8; 16]);
    if getrandom::getrandom(&mut nonce4).is_err() || getrandom::getrandom(&mut nonce6).is_err() {
        return Vec::new();
    }
    let wait = std::time::Duration::from_secs(3);
    let ifaces6 = agora_platform::interface_addresses()
        .map(|l| ipv6_interfaces(&l))
        .unwrap_or_default();
    let group = group_id.to_string();
    let six = std::thread::Builder::new()
        .name("agora-find6".into())
        .spawn(move || {
            agora_hub::discovery::find_group6(
                &ifaces6,
                agora_hub::discovery::DISCOVERY_PORT,
                wait,
                &group,
                nonce6,
            )
        });
    let mut found = agora_hub::discovery::find_group(&queries(), wait, group_id, nonce4);
    for f in six.ok().and_then(|t| t.join().ok()).unwrap_or_default() {
        if !found.iter().any(|g| g.addr == f.addr && g.port == f.port) {
            found.push(f);
        }
    }
    found
        .into_iter()
        .map(|f| match f.addr {
            std::net::IpAddr::V4(a) => format!("{a}:{}", f.port),
            std::net::IpAddr::V6(a) => format!("[{a}]:{}", f.port),
        })
        .collect()
}

/// The queries this machine sends: from each IPv4 address of each interface that is up (not loopback, not link-local), to that
/// network's broadcast address and to the limited broadcast address, on the discovery port.
pub(crate) fn queries() -> Vec<(std::net::Ipv4Addr, Vec<std::net::SocketAddr>)> {
    use agora_hub::discovery::{directed_broadcast, DISCOVERY_PORT};
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    let Ok(list) = agora_platform::interface_addresses() else {
        return Vec::new();
    };
    let mut out: Vec<(Ipv4Addr, Vec<SocketAddr>)> = Vec::new();
    for a in list.iter().filter(|a| a.up && !a.loopback) {
        let IpAddr::V4(ip) = a.ip else { continue };
        if ip.is_link_local() || ip.is_unspecified() || out.iter().any(|(i, _)| *i == ip) {
            continue;
        }
        let mut targets = vec![SocketAddr::from((Ipv4Addr::BROADCAST, DISCOVERY_PORT))];
        if let Some(b) = directed_broadcast(ip, a.prefix_len) {
            targets.push(SocketAddr::from((b, DISCOVERY_PORT)));
        }
        out.push((ip, targets));
    }
    out
}

/// ADR-0065 decision 4 (M7.5): the interfaces to ask over IPv6 (and the hub's responder listens on): up, not loopback, with an IPv6
/// address and an index, each once, with their link-local address (the finder asks from it) and their other addresses (what an
/// announced address must share a prefix with).
pub(crate) fn ipv6_interfaces(
    list: &[agora_platform::InterfaceAddr],
) -> Vec<agora_hub::discovery::Iface6> {
    use std::net::IpAddr;
    let mut out: Vec<agora_hub::discovery::Iface6> = Vec::new();
    for a in list.iter().filter(|a| a.up && !a.loopback && a.index > 0) {
        let IpAddr::V6(ip) = a.ip else { continue };
        let i = match out.iter().position(|i| i.index == a.index) {
            Some(i) => i,
            None => {
                out.push(agora_hub::discovery::Iface6 {
                    index: a.index,
                    link_local: None,
                    prefixes: Vec::new(),
                });
                out.len() - 1
            }
        };
        if (ip.segments()[0] & 0xffc0) == 0xfe80 {
            // The query leaves from it (the first one the system lists).
            out[i].link_local.get_or_insert(ip);
        } else if !ip.is_multicast() {
            out[i].prefixes.push((ip, a.prefix_len));
        }
    }
    out
}

/// What the person decided from the list of hubs found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// This one (an index into the list).
    One(usize),
    /// Nothing found, or nothing chosen.
    None,
    /// No terminal to confirm on: a hub found by discovery is never chosen for the person, not even a single one.
    NeedsTerminal,
}

/// Discovery is never silently trusted: every hub found, one or several, is confirmed by a person at a terminal who compares its
/// fingerprint with the one `agora pair open` shows on the hub. `ask(n)` shows the `n` hubs and returns what was typed (for one hub,
/// `Some` of any text only when the person confirmed it); only a number from 1 to `n` chooses.
pub(crate) fn pick(
    count: usize,
    terminal: bool,
    ask: impl FnOnce(usize) -> Option<String>,
) -> Pick {
    if count == 0 {
        return Pick::None;
    }
    if !terminal {
        return Pick::NeedsTerminal;
    }
    match ask(count).and_then(|t| {
        let s = t.trim();
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse::<usize>().ok())
            .flatten()
    }) {
        Some(i) if (1..=count).contains(&i) => Pick::One(i - 1),
        _ => Pick::None,
    }
}

/// Listens for hubs that are open for new machines, has the person confirm one, and returns its address and the SHA-256 of its CA
/// (the machine will then refuse any other CA), or says why there is none.
fn find_hub(say: &Say) -> Result<(String, [u8; 32]), Stop> {
    use agora_hub::discovery::short_fingerprint;
    use std::io::IsTerminal;
    say.out(key!("join-looking"), &[]);
    let _ = std::io::stdout().flush();
    let mut random = [0u8; 16];
    let _ = getrandom::getrandom(&mut random);
    // IPv4 broadcast and IPv6 multicast at once (M7.5), each hub listed once.
    let ifaces6 = agora_platform::interface_addresses()
        .map(|l| ipv6_interfaces(&l))
        .unwrap_or_default();
    let privacy = |e: &std::io::Error| agora_platform::send_refused_by_privacy(e);
    let six = std::thread::spawn(move || {
        agora_hub::discovery::find6(
            &ifaces6,
            agora_hub::discovery::DISCOVERY_PORT,
            SEARCH,
            random,
            &|e: &std::io::Error| agora_platform::send_refused_by_privacy(e),
        )
    });
    let four = agora_hub::discovery::find(
        &queries(),
        SEARCH,
        random,
        &privacy,
        agora_platform::NETWORK_SEND_NEEDS_PERMISSION,
    );
    let search = agora_hub::discovery::merge(four, six.join().unwrap_or_default());
    // The system refused every query (macOS's Local Network privacy, a firewall): finding nothing says nothing about the network.
    if search.refused {
        let key = if agora_platform::NETWORK_SEND_NEEDS_PERMISSION {
            key!("join-search-refused-macos")
        } else {
            key!("join-search-refused")
        };
        say.err(key, &[]);
        return Err(Stop::Failed);
    }
    let mut found = search.found;
    found.sort_by(|a, b| (&a.name, a.addr).cmp(&(&b.name, b.addr)));
    if found.is_empty() {
        say.err(key!("join-none-found"), &[]);
        return Err(Stop::Failed);
    }
    let terminal = std::io::stdin().is_terminal();
    let choice = pick(found.len(), terminal, |n| {
        if n == 1 {
            let f = &found[0];
            let question = say.text(
                key!("join-found-ask"),
                &[
                    ("name", f.name.as_str().into()),
                    ("address", f.addr.to_string().into()),
                    ("fingerprint", short_fingerprint(&f.ca_fingerprint).into()),
                ],
            );
            return matches!(
                crate::paircmd::ask(say, &question),
                crate::paircmd::Answer::Yes
            )
            .then(|| "1".to_string());
        }
        say.out(key!("join-found-list-head"), &[]);
        for (i, f) in found.iter().enumerate() {
            say.out(
                key!("join-found-item"),
                &[
                    ("n", ((i + 1) as i64).into()),
                    ("name", f.name.as_str().into()),
                    ("address", f.addr.to_string().into()),
                    ("fingerprint", short_fingerprint(&f.ca_fingerprint).into()),
                ],
            );
        }
        // The same terminal-only reader as the single-hub question and the owner's approval: typed-ahead input is discarded and a
        // number that arrives too fast is ignored.
        let question = say.text(key!("join-which"), &[("count", (n as i64).into())]);
        crate::paircmd::ask_line(say, &question)
    });
    match choice {
        Pick::One(i) => {
            say.out(key!("join-found-note"), &[]);
            Ok((found[i].addr.to_string(), found[i].ca_fingerprint))
        }
        Pick::NeedsTerminal => {
            say.err(key!("pair-discovery_unconfirmed"), &[]);
            Err(Stop::Usage)
        }
        Pick::None => {
            say.err(key!("join-nothing-chosen"), &[]);
            Err(Stop::Usage)
        }
    }
}

/// `agora join [ADDRESS] [--id NAME] [--yes --fingerprint FP]... [--include-others] [--replace]`. Without an address, hubs that are open for new machines are looked for on the local
/// network (docs/specs/pairing.md section 3): what is found is only an address to try, and the whole pairing exchange follows.
pub fn join(say: &Say, o: &Opts, address: Option<&str>) -> ExitCode {
    // The device options (`--yes` with the fingerprints it covers, `--include-others` only with them), checked before anything is
    // asked of the hub, as `agora node enroll` does: a join must not end with its devices refused after the owner approved it.
    if o.yes != !o.fingerprints.is_empty() || (o.include_others && !o.yes) {
        say.bad_arguments();
        return ExitCode::from(2);
    }
    let found;
    let mut expected_ca = None;
    let address = match address {
        Some(a) => a,
        None => {
            // Nothing is searched for when this machine could not join anyway.
            if link_dir().join("node-id").exists() && !o.replace {
                say.err(
                    key!("join-already"),
                    &[("dir", link_dir().display().to_string().into())],
                );
                return ExitCode::from(2);
            }
            found = match find_hub(say) {
                Ok((a, fp)) => {
                    expected_ca = Some(fp);
                    a
                }
                Err(stop) => return stop.code(),
            };
            &found
        }
    };
    let before = EnrollmentStart::capture(o);
    match run(
        say,
        address,
        o.id.as_deref(),
        o.replace,
        expected_ca,
        &Timeouts::default(),
    ) {
        Ok(joined) => {
            // A machine that has no settings yet gets the ones a joined machine needs, so that `agora` starts its node.
            if let Some(m) = node_only_settings(&crate::home()) {
                if crate::frontdoor::save_if_absent(&crate::home(), &m).is_err() {
                    say.err(key!("join-settings-unsaved"), &[]);
                }
            }
            // The question is promised only where the next `agora` asks it.
            let notice = if before.needs_restart() {
                key!("join-restart")
            } else if crate::frontdoor::asks_at_login(&crate::home()) {
                key!("join-start-asks")
            } else {
                key!("join-start")
            };
            say.out(notice, &[("id", joined.id.into())]);
            offer_devices(say, o, &joined.devices)
        }
        Err(stop) => stop.code(),
    }
}

/// The settings of a machine that only runs a node and joined a hub elsewhere, when the machine has none yet.
fn node_only_settings(home: &std::path::Path) -> Option<crate::frontdoor::Machine> {
    crate::frontdoor::load(home)
        .is_none()
        .then(|| crate::frontdoor::Machine::joined(home))
}

/// Pairs with the hub at `address`, shows the number, and on approval keeps the result in the link folder. Prints every sentence
/// itself (the front door calls this too).
pub(crate) fn run(
    say: &Say,
    address: &str,
    id: Option<&str>,
    replace: bool,
    expected_ca: Option<[u8; 32]>,
    timeouts: &Timeouts,
) -> Result<Joined, Stop> {
    let link = link_dir();
    if link.join("node-id").exists() && !replace {
        say.err(
            key!("join-already"),
            &[("dir", link.display().to_string().into())],
        );
        return Err(Stop::Usage);
    }
    let Some((host, dial)) = split_address(address) else {
        say.err(key!("join-bad-address"), &[]);
        return Err(Stop::Usage);
    };
    let id = id.map_or_else(
        || crate::frontdoor::node_id_from(agora_platform::hostname()),
        str::to_string,
    );
    // The key is made here and stays here: the module that talks to the hub is given the request to sign, never the key.
    let Ok((key_pem, csr_pem)) = new_device_request() else {
        say.err(key!("join-no-key"), &[]);
        return Err(Stop::Failed);
    };
    let Ok(csr) = csr_der(&csr_pem) else {
        say.err(key!("join-no-key"), &[]);
        return Err(Stop::Failed);
    };
    say.out(
        key!("join-connecting"),
        &[("address", dial.as_str().into())],
    );
    let _ = std::io::stdout().flush();
    let wanted = Wanted {
        address,
        node_name: &id,
        os: std::env::consts::OS,
        version: env!("CARGO_PKG_VERSION"),
        csr_pem: &csr_pem,
        csr_der: &csr,
        expected_ca,
    };
    // The one place the number is written: this line, on standard output, for the person in front of this screen. It is never
    // logged and never saved.
    let mut show = |n: &agora_node::pairing_client::Number| {
        crate::out_line(&say.text(key!("join-number"), &[("number", n.grouped().into())]));
    };
    match pair(&wanted, timeouts, &mut show) {
        Ok(v) => {
            // Looked at again: the owner may have taken minutes, and this machine may have joined meanwhile (`agora` enrolling with
            // its own hub, `agora node enroll`, another join). Without `--replace` that link is kept, never overwritten (audit F890),
            // unless it is this same hub under this same name: the hub issues a taken name only by replacing it, and the certificate
            // it replaced is revoked, so keeping that link would keep one that no longer works (Codex review of F890). The look and
            // the save hold the folder's guard together (audit F1032): a save that was under way when the join came here is over
            // before the look, so its link is seen and kept. The guard is let go before anything is printed (Codex review of F1032).
            // The kept hub record's lock is taken before it (t-15663).
            let url = format!("wss://{dial}");
            // ADR-0212: asked before the save, since a running node sets the record aside at its next dial.
            let data = crate::home().join("data");
            let stays = agora_node::daemon::record_of_another_hub(&data, &v.ca_pem);
            let saved = hold_to_join(&link, &data, LINK_GUARD_WAIT).and_then(|held| {
                let d = decide(held.dir(), &id, &v.ca_pem, &v.cert_pem, replace);
                if d == Decision::Store {
                    held.leave_other(&data, &v.ca_pem)?;
                    held.store(&url, &id, &v.ca_pem, &v.cert_pem, &key_pem)?;
                }
                Ok(d)
            });
            match saved {
                Ok(Decision::Store) => {}
                Ok(Decision::Already) => {
                    say.err(
                        key!("join-already"),
                        &[("dir", link.display().to_string().into())],
                    );
                    return Err(Stop::Usage);
                }
                Ok(Decision::KeepNewer) => {
                    say.err(key!("join-kept-newer"), &[("id", id.as_str().into())]);
                    return Err(Stop::Usage);
                }
                Ok(Decision::Unsure) => {
                    say.err(key!("join-kept-unsure"), &[("id", id.as_str().into())]);
                    return Err(Stop::Failed);
                }
                Err(e) => {
                    say.err(
                        key!("join-store-failed"),
                        &[("reason", e.to_string().into())],
                    );
                    return Err(Stop::Failed);
                }
            }
            let fingerprint = agora_desktop_tunnel::fingerprint(&v.ca_pem).unwrap_or_default();
            say.out(
                key!("join-done"),
                &[
                    ("id", id.as_str().into()),
                    ("fingerprint", fingerprint.into()),
                ],
            );
            crate::hubcli::say_record_stays(say, stays);
            Ok(Joined {
                id,
                devices: v.devices,
            })
        }
        Err(e) => {
            say_failure(say, &e, &dial, &host);
            Err(Stop::Failed)
        }
    }
}

/// What a dial the system refused is told as: on macOS the Local Network permission to give, elsewhere the firewall or policy (review of
/// b3580ada9; the search's own refusal is `join-search-refused*`).
fn dial_refused_key(needs_permission: bool) -> &'static str {
    if needs_permission {
        key!("join-dial-refused-macos")
    } else {
        key!("join-dial-refused")
    }
}

fn say_failure(say: &Say, e: &PairError, dial: &str, host: &str) {
    let address = ("address", dial.into());
    match e {
        PairError::BadAddress => say.err(key!("join-bad-address"), &[]),
        PairError::Unreachable(reason) => say.err(
            key!("join-unreachable"),
            &[address, ("reason", reason.as_str().into())],
        ),
        PairError::RefusedBySystem(reason) => say.err(
            dial_refused_key(agora_platform::NETWORK_SEND_NEEDS_PERMISSION),
            &[address, ("reason", reason.as_str().into())],
        ),
        PairError::Tls13Required => say.err(key!("join-tls13-required"), &[address]),
        PairError::TlsFailed(reason) => say.err(
            key!("join-tls-failed"),
            &[address, ("reason", reason.as_str().into())],
        ),
        PairError::Timeout { waiting_for } if *waiting_for == "decision" => {
            say.err(key!("join-timeout-decision"), &[]);
        }
        PairError::Timeout { .. } => say.err(key!("join-timeout-answer"), &[]),
        PairError::Hub {
            code,
            state,
            seconds,
        } => {
            let (code, sentence, state) = refusal(code, state.as_deref());
            let mut args: Vec<(&str, agora_i18n::Arg)> = Vec::new();
            if let Some(s) = state {
                args.push(("state", s.into()));
            }
            if let Some(s) = seconds {
                args.push(("seconds", (*s).into()));
            }
            let message = match sentence {
                Some(k) => say.text(&k, &args),
                None => say.text(key!("join-unexpected"), &[]),
            };
            say.err(
                key!("cli-error"),
                &[("code", code.into()), ("message", message.into())],
            );
        }
        PairError::CaMismatch => say.err(key!("pair-ca_mismatch"), &[]),
        PairError::Denied => say.err(key!("join-denied"), &[]),
        PairError::Closed => say.err(key!("join-closed"), &[]),
        PairError::Unexpected => say.err(key!("join-unexpected"), &[]),
        PairError::NameUnverified { name } => {
            say.err(
                key!("pair-name_unverified"),
                &[("name", name.as_str().into())],
            );
            say.err(key!("join-name-hint"), &[("name", host.into())]);
        }
        PairError::CertificateInvalid(what) => {
            say.err(
                key!("join-certificate-invalid"),
                &[("what", (*what).into())],
            );
        }
    }
}

/// How a refusal from the hub is shown: its code and `state` with every control, escape, bidi and hidden character removed and at most
/// 64 characters each, and the key of its sentence only for a code this machine knows. Until the owner approved, the other end is
/// whoever answered at the address (the pairing check accepts any leaf until then), so neither may repaint the terminal nor pick
/// another sentence of the catalogue, such as the one that says the machine joined (audit F1400).
fn refusal(code: &str, state: Option<&str>) -> (String, Option<String>, Option<String>) {
    use agora_node::device_trust::shown;
    let known = !matches!(
        agora_protocol::ErrorCode::parse(code),
        agora_protocol::ErrorCode::Unknown(_)
    );
    (
        shown(code, 64),
        known.then(|| match code {
            "pair.expired" => key!("join-pair-expired").to_string(),
            _ => code.replace('.', "-"),
        }),
        state.map(|s| shown(s, 64)),
    )
}

/// What an approved join does with the link folder `link`, whose guard it holds, given what the hub delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    /// Saves the delivered certificate.
    Store,
    /// Keeps the link there: another hub or another name, and no `--replace` (audit F890).
    Already,
    /// Keeps the link there: this same hub under this same name, with a certificate issued no earlier than the delivered one. The hub
    /// keeps one live certificate per name and revokes the earlier ones when it issues one, so the delivered certificate is the revoked
    /// one, also with `--replace` (Codex review of F1030: an `agora` or `agora node enroll` that enrolled while the owner decided).
    KeepNewer,
    /// Keeps the link there, saying so: this same hub under this same name, and a certificate that ends in the same second as the
    /// delivered one. Which of the two the hub issued last, and so kept, cannot be told (Codex re-review of F1030), with or without
    /// `--replace`: whether the hub replaces a name that is in use is the owner's choice when approving, not this machine's.
    Unsure,
}

/// See [`Decision`].
fn decide(
    link: &std::path::Path,
    id: &str,
    ca_pem: &str,
    cert_pem: &str,
    replace: bool,
) -> Decision {
    if !link.join("node-id").exists() {
        Decision::Store
    } else if superseded(link, id, ca_pem) {
        match issued_order(link, cert_pem) {
            Some(std::cmp::Ordering::Greater) => Decision::KeepNewer,
            Some(std::cmp::Ordering::Equal) => Decision::Unsure,
            _ => Decision::Store,
        }
    } else if replace {
        Decision::Store
    } else {
        Decision::Already
    }
}

/// How the certificate in `link` was issued against `cert_pem`, both by one hub: `Greater` when later. Told by when each ends: a hub
/// gives every certificate it issues to a node the same lifetime, so the one issued later ends later. Certificates issued within the
/// same second end in the same second and are not told apart (`Equal`). `None` when either cannot be read.
fn issued_order(link: &std::path::Path, cert_pem: &str) -> Option<std::cmp::Ordering> {
    let ends = |pem: &str| agora_hub::ca::cert_not_after_secs(pem).ok();
    let kept = std::fs::read_to_string(link.join("cert.pem"))
        .ok()
        .and_then(|pem| ends(&pem))?;
    Some(kept.cmp(&ends(cert_pem)?))
}

/// Whether the link in `link` is this machine under `id` at the hub whose CA is `ca_pem`: the one the certificate just delivered
/// supersedes, unless that link's certificate is the newer one ([`issued_order`]). Anything unreadable is not.
fn superseded(link: &std::path::Path, id: &str, ca_pem: &str) -> bool {
    let read = |f: &str| std::fs::read_to_string(link.join(f)).ok();
    read("node-id").is_some_and(|n| n.trim() == id)
        && read("ca.pem").is_some_and(|c| c.trim() == ca_pem.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hub_found_by_discovery_is_never_chosen_without_a_person_at_a_terminal() {
        let never = |_| panic!("nobody is asked");
        assert_eq!(pick(0, true, never), Pick::None);
        // One hub or several, no terminal: nothing is chosen and nobody is asked.
        assert_eq!(pick(1, false, never), Pick::NeedsTerminal);
        assert_eq!(pick(3, false, never), Pick::NeedsTerminal);
        // One hub with a terminal: only a person's confirmation chooses it.
        assert_eq!(pick(1, true, |_| Some("1".into())), Pick::One(0));
        assert_eq!(pick(1, true, |_| None), Pick::None);
        // Several: the person's number (one-based), and anything else chooses nothing.
        assert_eq!(
            pick(3, true, |n| (n == 3).then(|| "2\n".into())),
            Pick::One(1)
        );
        for typed in ["", "\n", "0", "4", "-1", "x", "1 2", "99999999999999999999"] {
            assert_eq!(
                pick(3, true, |_| Some(typed.to_string())),
                Pick::None,
                "{typed:?}"
            );
        }
        assert_eq!(pick(3, true, |_| None), Pick::None);
    }

    /// Review of b3580ada9: a dial the system refused says what to allow (on macOS the Local Network permission), in the source
    /// locale and Turkish, with the address and the system's words; never "is it running?".
    #[test]
    fn a_dial_the_system_refused_says_what_to_allow() {
        assert_eq!(dial_refused_key(true), "join-dial-refused-macos");
        assert_eq!(dial_refused_key(false), "join-dial-refused");
        for lang in ["en", "tr"] {
            let ftl = std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("../../locales/{lang}/cli.ftl")),
            )
            .unwrap_or_default();
            for (key, says) in [
                ("join-dial-refused-macos", "Local Network"),
                ("join-dial-refused", "agora"),
            ] {
                let line = ftl
                    .lines()
                    .find(|l| l.starts_with(&format!("{key} =")))
                    .unwrap_or_else(|| panic!("{lang}: {key} missing"));
                assert!(
                    line.contains("{ $address }") && line.contains("{ $reason }"),
                    "{lang}: {line}"
                );
                if lang == "en" {
                    assert!(line.contains(says), "{line}");
                }
            }
        }
    }

    /// Audit F1400: a refusal comes from whoever answered at the address, before anything is trusted. Its code and state reached the
    /// terminal byte for byte (escapes, carriage returns, bells), and its code chose any sentence of the catalogue, the success one too.
    #[test]
    fn cli_guidance_for_expiry_is_only_for_the_joining_command() {
        let (code, sentence, _) = refusal("pair.expired", None);
        assert_eq!(code, "pair.expired");
        assert_eq!(sentence.as_deref(), Some("join-pair-expired"));
    }

    #[test]
    fn a_refusal_from_the_hub_can_neither_repaint_the_terminal_nor_choose_a_sentence() {
        let hostile = "\u{1b}[2J\u{1b}[H\u{1b}]0;owned\u{7}\r\u{202e}x";
        let (code, sentence, state) = refusal(&format!("pair.state{hostile}"), Some(hostile));
        assert!(!code.chars().any(char::is_control), "{code:?}");
        assert!(!state
            .as_deref()
            .unwrap_or_default()
            .chars()
            .any(char::is_control));
        assert!(!state.unwrap_or_default().contains('\u{202e}'));
        assert_eq!(sentence, None);
        // Another sentence of the catalogue is not the hub's to choose.
        assert_eq!(refusal("join.done", None).1, None);
        // Oversized: bounded.
        let (code, _, state) = refusal(&"a".repeat(100_000), Some(&"b".repeat(100_000)));
        assert!(code.chars().count() <= 65 && state.unwrap_or_default().chars().count() <= 65);
        // A real code keeps its sentence and a plain state.
        assert_eq!(
            refusal("pair.state", Some("reveal")),
            (
                "pair.state".to_string(),
                Some("pair-state".to_string()),
                Some("reveal".to_string())
            )
        );
        assert_eq!(refusal("pair.limit", None).1.as_deref(), Some("pair-limit"));
    }

    /// Codex review of F1030: an approved join got its certificate when the owner approved, then waited for the link folder; if `agora`
    /// or `agora node enroll` enrolled this machine with the same hub under the same name meanwhile, the hub revoked the join's
    /// certificate, and the join (a matching CA and name let it, even without `--replace`) saved the revoked one over the newer one.
    /// Certificates of one hub: the newer one ends later.
    #[test]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    fn a_join_keeps_a_newer_certificate_of_the_same_hub_and_name_and_replaces_an_older_one() {
        let ca = agora_hub::ca::Ca::generate("test hub").unwrap();
        let (_, csr) = new_device_request().unwrap();
        let newer = ca.issue_node("racer", &csr).unwrap().cert_pem;
        let ca = ca.with_lifetime_for_tests(std::time::Duration::from_secs(3600));
        let older = ca.issue_node("racer", &csr).unwrap().cert_pem;
        let ca_pem = ca.cert_pem().to_string();
        let dir = std::env::temp_dir().join(format!("agora-join-decide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let put = |id: &str, ca: &str, cert: &str| {
            for (f, c) in [("node-id", id), ("ca.pem", ca), ("cert.pem", cert)] {
                std::fs::write(dir.join(f), c).unwrap();
            }
        };
        // Nothing there: stored.
        assert_eq!(
            decide(&dir, "racer", &ca_pem, &older, false),
            Decision::Store
        );
        for replace in [false, true] {
            // Saved meanwhile, newer: kept, with or without --replace.
            put("racer", &ca_pem, &newer);
            assert_eq!(
                decide(&dir, "racer", &ca_pem, &older, replace),
                Decision::KeepNewer
            );
            // An older one of the same hub and name: the delivered one supersedes it.
            put("racer", &ca_pem, &older);
            assert_eq!(
                decide(&dir, "racer", &ca_pem, &newer, replace),
                Decision::Store
            );
            // One that cannot be read as a certificate: superseded as before.
            put("racer", &ca_pem, "NOT A CERTIFICATE");
            assert_eq!(
                decide(&dir, "racer", &ca_pem, &newer, replace),
                Decision::Store
            );
        }
        // The same second (here: the same certificate): which one the hub kept cannot be told, with or without --replace (the owner
        // chooses whether a name in use is replaced); the folder is kept and it is said.
        put("racer", &ca_pem, &newer);
        for replace in [false, true] {
            assert_eq!(
                decide(&dir, "racer", &ca_pem, &newer, replace),
                Decision::Unsure
            );
        }
        // Another hub or another name: kept unless --replace (audit F890).
        put("first", "OTHERCA", &newer);
        assert_eq!(
            decide(&dir, "racer", &ca_pem, &older, false),
            Decision::Already
        );
        assert_eq!(
            decide(&dir, "racer", &ca_pem, &older, true),
            Decision::Store
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

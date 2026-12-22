//! ADR-0196 (C, step 5, t-11453): an address a program of an agent asked its machine to open, said in the terminal client's footer.
//! The machine offers it instead of opening it where nobody sees it (`OpenUrlOffered`). The line names the agent and the address's host
//! and path, never its query, and how to open it here: Shift+O asks the machine for the full address (`OpenUrlTake`) and opens it on the
//! computer the client runs on, which is the person's. An address on the machine's own loopback is its port, not this computer's: the
//! line sends the person to Preview in the window instead, and no key opens it.
//!
//! The client is often run over SSH on a server, where "here" is not the person's computer either (ADR-0196 D1). There, or with no
//! graphical session, the line sends the person to the window and Shift+O takes nothing, so the full address never reaches that shell
//! ([`opens_here`]).
//!
//! While the footer is busy, the newest offer waits. An expired offer is never announced.
//!
//! Pure: the offer as the session kept it ([`Offered`]), the line ([`line`]), whether this terminal opens addresses ([`opens_here`]),
//! and the check of a take's answer ([`taken`]). The caller owns the clock, the footer, the environment and the opener.

use agora_i18n::{key, Arg};
use agora_protocol::v1::{OpenUrlOffered, Snapshot};

use crate::render::Text;

/// One offer as its machine sent it after the snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    /// The machine that sent it (the event's producer).
    pub node: String,
    /// The machine's own agent id (`agent-7`).
    pub agent_id: String,
    pub offer_id: String,
    /// `http` or `https`.
    pub scheme: String,
    pub host: String,
    pub port: u32,
    /// At most 120 characters, never the query.
    pub path: String,
    pub loopback: bool,
    /// When the machine forgets it, on its own clock.
    pub expires_at_ms: u64,
}

/// At most this many offers wait for the console (a machine keeps 5 waiting per agent; this bounds the client's memory).
pub const MAX_WAITING: usize = 16;

/// Keep the queue intact until the footer can actually show the newest offer (ADR-0196).
/// An older address must not reappear after its replacement expires.
pub(crate) fn for_footer(
    waiting: &mut std::collections::VecDeque<Offered>,
    free: bool,
    now_ms: u64,
) -> Option<Offered> {
    if !free {
        return None;
    }
    let newest = waiting.pop_back()?;
    waiting.clear();
    (newest.expires_at_ms > now_ms).then_some(newest)
}

/// The longest host and path the line names (the machine sends at most 255 and 120).
const MAX_HOST: usize = 255;
const MAX_PATH: usize = 120;

impl Offered {
    /// The offer a machine sent, when it is one: an `http(s)` scheme, a host, a port, a machine's own agent id and an offer id. Its words
    /// are a machine's: control and other invisible characters are dropped, and the host and path are cut to their bounds.
    pub fn from_event(producer: &str, e: &OpenUrlOffered) -> Option<Self> {
        let scheme = match e.scheme.as_str() {
            "http" | "https" => e.scheme.clone(),
            _ => return None,
        };
        let host: String = plain(&e.host).chars().take(MAX_HOST).collect();
        let ok_id = |s: &str| !s.is_empty() && s.len() <= 64 && !s.contains('/');
        if host.is_empty()
            || !(1..=65535).contains(&e.port)
            || !ok_id(&e.agent_id)
            || !ok_id(&e.offer_id)
        {
            return None;
        }
        let path: String = plain(&e.path).chars().take(MAX_PATH).collect();
        Some(Self {
            node: producer.to_string(),
            agent_id: e.agent_id.clone(),
            offer_id: e.offer_id.clone(),
            scheme,
            host,
            port: e.port,
            path: if path.is_empty() { "/".into() } else { path },
            loopback: e.loopback,
            expires_at_ms: e.expires_at_ms,
        })
    }

    /// The host (an IPv6 one in brackets), its port when not the scheme's own, and the path, as the window names it.
    pub fn address(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let own = (self.scheme == "https" && self.port == 443)
            || (self.scheme == "http" && self.port == 80);
        let port = if own {
            String::new()
        } else {
            format!(":{}", self.port)
        };
        let path = if self.path == "/" {
            ""
        } else {
            self.path.as_str()
        };
        format!("{host}{port}{path}")
    }
}

/// Text a machine sent, as the client draws untrusted text ([`crate::render::plain`]: controls and direction overrides dropped, other
/// hidden characters shown as escapes). The node reads a host and path strictly, so a plain address passes unchanged.
fn plain(s: &str) -> String {
    crate::render::plain(s)
}

/// Whether Shift+O opens an offer on the computer this client runs on: not in an SSH session (`ssh`: `SSH_CONNECTION` or `SSH_TTY` is
/// set), and only with a graphical session for a browser.
pub fn opens_here(ssh: bool, graphical: bool) -> bool {
    !ssh && graphical
}

/// The footer line for an offer: the agent by the name the tree shows, the address, and how to open it (Shift+O when `here`, the
/// window otherwise, or Preview in the window for the machine's own loopback).
pub fn line(s: &Snapshot, x: &Offered, here: bool, t: Text<'_>) -> String {
    let agent = crate::split::agent_label(s, &format!("{}/{}", x.node, x.agent_id));
    let args = [
        ("agent", Arg::Str(agent)),
        ("address", Arg::Str(x.address())),
    ];
    if x.loopback {
        t(key!("tui-open-url-offered-loopback"), &args)
    } else if here {
        t(key!("tui-open-url-offered"), &args)
    } else {
        t(key!("tui-open-url-offered-elsewhere"), &args)
    }
}

/// The address a take answered, when it is one this client opens: a web address on the offer's own scheme, host and port, with no
/// user or password, space or control character. A machine cannot send the person anywhere but the address the line named. The caller
/// still asks the opener whether it opens it (`agora_platform::is_openable_url`).
pub fn taken(x: &Offered, url: &str) -> Option<String> {
    if x.loopback || url.len() > 2048 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let rest = url.strip_prefix(&format!("{}://", x.scheme))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') {
        return None;
    }
    let (host, port) = match authority.strip_prefix('[') {
        Some(v6) => {
            let (h, after) = v6.split_once(']')?;
            (h.to_string(), after.strip_prefix(':'))
        }
        None => match authority.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), Some(p)),
            None => (authority.to_string(), None),
        },
    };
    let port = match port {
        Some(p) => p.parse::<u32>().ok()?,
        None if x.scheme == "https" => 443,
        None => 80,
    };
    (host.eq_ignore_ascii_case(&x.host) && port == x.port).then(|| url.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{AgentSnapshot, NodeSnapshot};

    fn t(id: &str, args: &[(&str, Arg)]) -> String {
        let a: Vec<String> = args
            .iter()
            .map(|(k, v)| match v {
                Arg::Str(s) => format!("{k}={s}"),
                Arg::Num(n) => format!("{k}={n}"),
            })
            .collect();
        format!("{id}[{}]", a.join(","))
    }

    fn event(extra: impl FnOnce(&mut OpenUrlOffered)) -> OpenUrlOffered {
        let mut e = OpenUrlOffered {
            agent_id: "agent-3".into(),
            offer_id: "o-1".into(),
            scheme: "https".into(),
            host: "auth.example.com".into(),
            port: 443,
            path: "/authorize".into(),
            loopback: false,
            callback_port: 0,
            expires_at_ms: 600_000,
        };
        extra(&mut e);
        e
    }

    #[test]
    fn a_notice_keeps_the_footer_then_only_the_newest_live_offer_is_said() {
        let first = Offered::from_event("n1", &event(|_| {})).unwrap();
        let mut next = first.clone();
        next.offer_id = "o-2".into();
        let mut waiting = std::collections::VecDeque::from([first.clone()]);
        assert_eq!(for_footer(&mut waiting, false, 10), None);
        assert_eq!(waiting.len(), 1);
        waiting.push_back(next.clone());
        assert_eq!(for_footer(&mut waiting, true, 11), Some(next.clone()));
        assert!(waiting.is_empty());
        next.expires_at_ms = 20;
        waiting.extend([first, next]);
        assert_eq!(for_footer(&mut waiting, false, 19), None);
        assert_eq!(for_footer(&mut waiting, true, 20), None);
        assert!(waiting.is_empty());
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            nodes: vec![NodeSnapshot {
                node_id: "n1".into(),
                hostname: "laptop".into(),
                ..Default::default()
            }],
            agents: vec![AgentSnapshot {
                agent_id: "n1/agent-3".into(),
                kind: "claude".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn an_offer_is_kept_only_in_its_shape_and_its_words_are_plain() {
        let o = Offered::from_event("n1", &event(|_| {})).unwrap();
        assert_eq!(o.address(), "auth.example.com/authorize");
        for bad in [
            event(|e| e.scheme = "javascript".into()),
            event(|e| e.host.clear()),
            event(|e| e.port = 0),
            event(|e| e.port = 70_000),
            event(|e| e.agent_id = "n2/agent-3".into()),
            event(|e| e.offer_id.clear()),
        ] {
            assert_eq!(Offered::from_event("n1", &bad), None, "{bad:?}");
        }
        let o = Offered::from_event(
            "n1",
            &event(|e| e.path = format!("/a\u{202e}\u{1b}[2J{}", "b".repeat(300))),
        )
        .unwrap();
        assert_eq!(o.path.chars().count(), MAX_PATH);
        assert!(
            !o.path.contains('\u{202e}') && !o.path.contains('\u{1b}'),
            "{}",
            o.path
        );
        let local = Offered::from_event(
            "n1",
            &event(|e| {
                e.scheme = "http".into();
                e.host = "::1".into();
                e.port = 5173;
                e.path = "/".into();
                e.loopback = true;
            }),
        )
        .unwrap();
        assert_eq!(local.address(), "[::1]:5173");
    }

    #[test]
    fn the_line_names_the_agent_and_the_address_and_where_to_open_it() {
        let o = Offered::from_event("n1", &event(|_| {})).unwrap();
        let said = line(&snapshot(), &o, true, &t);
        assert!(said.starts_with("tui-open-url-offered["), "{said}");
        assert!(
            said.contains("address=auth.example.com/authorize"),
            "{said}"
        );
        // Over SSH or with no graphical session, the window opens it.
        assert!(line(&snapshot(), &o, false, &t).starts_with("tui-open-url-offered-elsewhere["));
        let local = Offered {
            loopback: true,
            ..o
        };
        for here in [true, false] {
            assert!(
                line(&snapshot(), &local, here, &t).starts_with("tui-open-url-offered-loopback[")
            );
        }
    }

    #[test]
    fn only_a_local_graphical_terminal_opens_here() {
        assert!(opens_here(false, true));
        assert!(!opens_here(true, true), "over SSH, here is the server");
        assert!(
            !opens_here(false, false),
            "no browser without a graphical session"
        );
        assert!(!opens_here(true, false));
    }

    #[test]
    fn a_take_is_opened_only_on_the_offers_own_scheme_host_and_port() {
        let o = Offered::from_event("n1", &event(|_| {})).unwrap();
        let full = "https://auth.example.com/authorize?state=QSECRET7";
        assert_eq!(taken(&o, full).as_deref(), Some(full));
        assert!(taken(&o, "https://auth.example.com:443/x").is_some());
        for other in [
            "http://auth.example.com/authorize",
            "https://files.example.com/authorize",
            "https://auth.example.com:8443/authorize",
            "https://user:pw@auth.example.com/authorize",
            "https://auth.example.com.evil.test/",
            "javascript:alert(1)",
            "https://auth.example.com/a b",
            "https://auth.example.com/\u{1b}[2J",
            "",
        ] {
            assert_eq!(taken(&o, other), None, "{other}");
        }
        let local = Offered {
            loopback: true,
            ..o
        };
        assert_eq!(
            taken(&local, full),
            None,
            "a loopback offer is never opened here"
        );
    }
}

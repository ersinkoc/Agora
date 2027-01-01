//! Turns what happens in the hub into notifications on the owner's delivery targets (`deliver`): an approval is waiting, an
//! agent is blocked or done, a machine went offline. It watches the hub's live events from the moment it starts (history is
//! never replayed as news), routes each through the rules in `notify` (dedupe), renders the text from `locales/` and sends it
//! from a short-lived thread so a slow target never holds up anything else; what a target was not told waits in its own list
//! (`notify_again`). Requests to join (ADR-0065, M7.5) are not events: a second
//! thread asks the pairing state every few seconds for what arrived ([`crate::pairing::Pairing::take_push`], at most one notice a
//! minute for the whole hub, the requests in between counted into it).

use std::sync::Arc;

use agora_i18n::{Arg, Catalog};
use agora_protocol::v1::{event::Body, AgentState, Event};

use crate::deliver::Target;
use crate::hub::Hub;
use crate::notify::{Channel, Context, Notice, Outcome, Prefs, Router, Trigger};
use crate::notify_again::{About, Line, News, WAITS};

/// The notice an event is worth, with the name to show in its text. `decided(producer, approval_id)`: whether that approval was
/// already decided, so a request stated after its decision (a late re-announcement, #1150) is worth none.
pub fn notice_for(e: &Event, decided: impl Fn(&str, &str) -> bool) -> Option<(Notice, String)> {
    let (trigger, subject, name) = match e.body.as_ref()? {
        Body::ApprovalRequested(a) if decided(&e.producer_id, &a.approval_id) => return None,
        Body::ApprovalRequested(a) => (
            Trigger::ApprovalRequested,
            format!("{}/{}", e.producer_id, a.approval_id),
            format!("{}/{}", e.producer_id, a.agent_id),
        ),
        Body::AgentStateChanged(s) => {
            let trigger = match AgentState::try_from(s.state) {
                Ok(AgentState::Blocked) => Trigger::AgentBlocked,
                Ok(AgentState::Done) => Trigger::AgentDone,
                _ => return None,
            };
            let who = format!("{}/{}", e.producer_id, s.agent_id);
            (trigger, who.clone(), who)
        }
        Body::NodeOffline(n) => (Trigger::NodeOffline, n.node_id.clone(), n.node_id.clone()),
        _ => return None,
    };
    Some((
        Notice {
            trigger,
            subject,
            at_ms: e.at_ms,
        },
        name,
    ))
}

/// The text of a notice in `catalog`'s language.
pub fn render(catalog: &Catalog, n: &Notice, name: &str) -> String {
    let arg = match n.trigger {
        Trigger::NodeOffline => "machine",
        _ => "agent",
    };
    catalog
        .render(n.trigger.key(), &[(arg, Arg::from(name))])
        .unwrap_or_else(|| n.trigger.key().to_string())
}

/// Where the owner opens a waiting approval (ADR-0046): the hub's public address and the approval's place in the page. A
/// notification only points at it; allowing still takes the device key.
pub fn approval_link(public_url: &str, subject: &str) -> String {
    page_link(public_url, "approvals", subject)
}

/// Where the owner opens an agent that waits or finished (ADR-0067 rung 2): its own view in the page, on a phone too.
pub fn agent_link(public_url: &str, subject: &str) -> String {
    page_link(public_url, "agent", subject)
}

/// `<public_url>/#/<route>/<subject>`, the subject percent-encoded as one path part.
fn page_link(public_url: &str, route: &str, subject: &str) -> String {
    let encoded: String = subject
        .chars()
        .map(|c| match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' | '.' => c.to_string(),
            other => other
                .to_string()
                .bytes()
                .map(|b| format!("%{b:02X}"))
                .collect(),
        })
        .collect();
    format!("{}/#/{route}/{encoded}", public_url.trim_end_matches('/'))
}

/// How often the pairing state is asked for requests to announce (the notices themselves are at most one a minute).
const PAIR_POLL: std::time::Duration = std::time::Duration::from_secs(2);
/// A request to join waits for the owner and expires within minutes: as urgent as a waiting approval.
const PAIR_PRIORITY: crate::notify::Priority = crate::notify::Priority::High;

/// ADR-0065 decision 1 (M7.5): the text of a notice that `count` requests to join wait for the owner. Never the number, the address
/// or the name a machine gave itself: a push provider is a third party, the number is for the owner's window only, and a name is
/// whatever anyone on the network typed. With the hub's page (`/#/machines`, where the cards are) when its address is known.
pub fn pair_notice(catalog: &Catalog, count: u32, public_url: Option<&str>) -> String {
    let text = catalog
        .render(
            "notify-pair-requested",
            &[("count", Arg::from(i64::from(count)))],
        )
        .unwrap_or_else(|| "notify-pair-requested".to_string());
    match public_url {
        Some(base) => format!("{text}\n{}/#/machines", base.trim_end_matches('/')),
        None => text,
    }
}

/// Watches `hub` and delivers to `targets` until the hub is gone. Returns at once when there is nothing to deliver to.
pub fn spawn(hub: Arc<Hub>, targets: Vec<Target>, catalog: Catalog, public_url: Option<String>) {
    spawn_with(hub, targets, catalog, public_url, &WAITS);
}

/// [`spawn`] with the waits between tries given.
pub(crate) fn spawn_with(
    hub: Arc<Hub>,
    targets: Vec<Target>,
    catalog: Catalog,
    public_url: Option<String>,
    waits: &[std::time::Duration],
) {
    if targets.is_empty() {
        return;
    }
    let title = catalog.render("notify-title", &[]).unwrap_or_default();
    let lines: Vec<Arc<Line>> = targets
        .into_iter()
        .map(|target| {
            let (catalog, public_url) = (catalog.clone(), public_url.clone());
            let join_text = move |count| pair_notice(&catalog, count, public_url.as_deref());
            Line::new(target, title.clone(), waits, join_text, &hub)
        })
        .collect();
    // Requests to join: whatever the pairing state says is due, sent like the notices below (high priority).
    {
        let (hub, lines, catalog, public_url) = (
            Arc::clone(&hub),
            lines.clone(),
            catalog.clone(),
            public_url.clone(),
        );
        std::thread::spawn(move || loop {
            std::thread::sleep(PAIR_POLL);
            let Some(count) = hub
                .pairing()
                .with(|p| p.take_push(crate::pairing_net::mono()))
            else {
                continue;
            };
            let text = pair_notice(&catalog, count, public_url.as_deref());
            for line in &lines {
                line.send(News {
                    about: About::Join,
                    text: text.clone(),
                    priority: PAIR_PRIORITY,
                });
            }
        });
    }
    std::thread::spawn(move || {
        let (_, pos) = hub.view();
        let Ok(sub) = hub.subscribe(Some(pos)) else {
            return;
        };
        let (prefs, ctx) = (Prefs::webhooks_only(), Context::default());
        let mut router = Router::new();
        while let Ok(d) = sub.live.recv() {
            // Asked of the hub's view now, which may be past this event: a request decided before its notice went out needs none.
            let Some((notice, name)) = notice_for(&d.event, |p, id| hub.approval_decided(p, id))
            else {
                continue;
            };
            router.prune(notice.at_ms);
            let Outcome::Deliver(channels) = router.route(&prefs, &ctx, &notice) else {
                continue;
            };
            if !channels.contains(&Channel::Webhook) {
                continue;
            }
            let mut text = render(&catalog, &notice, &name);
            match (notice.trigger, public_url.as_deref()) {
                (Trigger::ApprovalRequested, Some(base)) => {
                    text = format!("{text}\n{}", approval_link(base, &notice.subject));
                }
                (Trigger::AgentBlocked | Trigger::AgentDone, Some(base)) => {
                    text = format!("{text}\n{}", agent_link(base, &notice.subject));
                }
                _ => {}
            }
            let expires_at_ms = match &d.event.body {
                Some(Body::ApprovalRequested(a)) => a.expires_at_ms,
                _ => 0,
            };
            for line in &lines {
                line.send(News {
                    about: About::Event {
                        trigger: notice.trigger,
                        subject: notice.subject.clone(),
                        expires_at_ms,
                    },
                    text: text.clone(),
                    priority: notice.trigger.priority(),
                });
            }
        }
    });
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_protocol::v1::{AgentStateChanged, ApprovalRequested, NodeOffline};

    fn ev(body: Body) -> Event {
        Event {
            producer_id: "laptop".into(),
            seq: 1,
            at_ms: 5,
            body: Some(body),
        }
    }

    #[test]
    fn an_approval_link_points_into_the_page_and_keeps_the_address_safe() {
        assert_eq!(
            approval_link("https://hub.example/", "laptop/p 1"),
            "https://hub.example/#/approvals/laptop%2Fp%201"
        );
        assert_eq!(
            agent_link("https://hub.example", "laptop/agent-1"),
            "https://hub.example/#/agent/laptop%2Fagent-1"
        );
    }

    /// No approval was decided.
    fn never(_: &str, _: &str) -> bool {
        false
    }

    /// #1150 (review of #1234, F2): a request its machine states after its decision (a late re-announcement) sends no notice; the
    /// same id of another machine, or one not decided, still does.
    #[test]
    fn a_request_stated_after_its_decision_is_no_notice() {
        let approval = ev(Body::ApprovalRequested(ApprovalRequested {
            approval_id: "p1".into(),
            agent_id: "a1".into(),
            ..Default::default()
        }));
        let decided = |node: &str, id: &str| node == "laptop" && id == "p1";
        assert!(notice_for(&approval, decided).is_none());
        let mut other = approval.clone();
        other.producer_id = "desktop".into();
        assert!(notice_for(&other, decided).is_some());
        assert!(notice_for(&approval, never).is_some());
    }

    #[test]
    fn only_events_that_need_a_person_become_notices() {
        let blocked = ev(Body::AgentStateChanged(AgentStateChanged {
            agent_id: "a1".into(),
            state: AgentState::Blocked as i32,
            reported: true,
        }));
        let (n, name) = notice_for(&blocked, never).unwrap();
        assert_eq!(
            (n.trigger, name.as_str()),
            (Trigger::AgentBlocked, "laptop/a1")
        );
        let working = ev(Body::AgentStateChanged(AgentStateChanged {
            agent_id: "a1".into(),
            state: AgentState::Working as i32,
            reported: true,
        }));
        assert!(notice_for(&working, never).is_none());
        let approval = ev(Body::ApprovalRequested(ApprovalRequested {
            approval_id: "p1".into(),
            agent_id: "a1".into(),
            ..Default::default()
        }));
        assert_eq!(
            notice_for(&approval, never).unwrap().0.trigger,
            Trigger::ApprovalRequested
        );
        let off = ev(Body::NodeOffline(NodeOffline {
            node_id: "laptop".into(),
        }));
        assert_eq!(
            notice_for(&off, never).unwrap().0.trigger,
            Trigger::NodeOffline
        );
    }

    #[test]
    fn text_comes_from_the_catalog_in_the_chosen_language() {
        let off = notice_for(
            &ev(Body::NodeOffline(NodeOffline {
                node_id: "laptop".into(),
            })),
            never,
        )
        .unwrap();
        assert_eq!(
            render(&Catalog::english(), &off.0, &off.1),
            "laptop went offline."
        );
        assert!(render(&Catalog::turkish(), &off.0, &off.1).contains("laptop"));
    }

    /// What one connection to the test's webhook asked: its head and as much body as it says it has, read for at most 300 ms (the
    /// notifier writes its request at once), and answered 200 when it is a post to the hook.
    fn hook_request(mut s: std::net::TcpStream) -> String {
        use std::io::{Read, Write};
        use std::time::{Duration, Instant};
        s.set_nonblocking(false).unwrap();
        let end = Instant::now() + Duration::from_millis(300);
        let mut got = Vec::new();
        let mut buf = [0u8; 2048];
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            s.set_read_timeout(Some(left.max(Duration::from_millis(1))))
                .unwrap();
            match s.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => got.extend_from_slice(&buf[..n]),
            }
            let text = String::from_utf8_lossy(&got);
            if let Some(at) = text.find("\r\n\r\n") {
                let length = text[..at]
                    .lines()
                    .find_map(|l| l.strip_prefix("Content-Length: "))
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if got.len() >= at + 4 + length {
                    break;
                }
            }
        }
        let text = String::from_utf8_lossy(&got).to_string();
        if text.starts_with("POST /hook") {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
        }
        text
    }

    /// t-12058: the webhook listens on an ephemeral port, and the node's port notice (ADR-0088 Amendment B) connects once, with a
    /// TLS ClientHello and a bare connect, to a port a process in a running agent's tree listens on: `cargo test` started by a coding
    /// agent is one. Counted as a connection, that failed this test now and then with "a repeat was delivered". So every connection is
    /// read on a thread of its own (a silent one cannot hold up the others) and only posts to the hook are counted: exactly one,
    /// carrying the notice. A second post, of any text, still fails it; so does one already waiting when the window closes.
    #[test]
    fn a_machine_going_offline_reaches_the_target_once() {
        use std::time::{Duration, Instant};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let hub =
            Arc::new(Hub::open(crate::store::SqliteStore::open_in_memory().unwrap()).unwrap());
        let (targets, _) =
            crate::deliver::parse_targets(&format!("webhook http://127.0.0.1:{port}/hook"));
        spawn(Arc::clone(&hub), targets, Catalog::english(), None);
        let t0 = Instant::now();
        while hub.subscriber_count() == 0 {
            assert!(
                t0.elapsed() < Duration::from_secs(5),
                "the notifier never subscribed"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        // The same news twice inside the dedupe window is sent once.
        hub.node_disconnected("laptop", 1_000).unwrap();
        hub.node_disconnected("laptop", 1_001).unwrap();
        l.set_nonblocking(true).unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let mut readers = Vec::new();
        let accept = |readers: &mut Vec<std::thread::JoinHandle<()>>| -> bool {
            match l.accept() {
                Ok((s, _)) => {
                    let tx = tx.clone();
                    readers.push(std::thread::spawn(move || {
                        let _ = tx.send(hook_request(s));
                    }));
                    true
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => false,
                Err(e) => panic!("{e}"),
            }
        };
        let (mut posts, mut others) = (Vec::new(), Vec::new());
        let mut sort = |text: String, posts: &mut Vec<String>| {
            if text.starts_with("POST /hook") {
                posts.push(text);
            } else {
                others.push(text);
            }
        };
        // Until the first post is read (10 s at most), then half a second more for a repeat.
        let mut until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            if !accept(&mut readers) {
                std::thread::sleep(Duration::from_millis(5));
            }
            for text in rx.try_iter() {
                if posts.is_empty() && text.starts_with("POST /hook") {
                    until = Instant::now() + Duration::from_millis(500);
                }
                sort(text, &mut posts);
            }
        }
        // Whatever is already waiting is judged too.
        while accept(&mut readers) {}
        drop(tx);
        for r in readers {
            r.join().unwrap();
        }
        for text in rx.try_iter() {
            sort(text, &mut posts);
        }
        // Ends `sort`'s borrow of `others`, which the message below reads.
        drop(sort);
        assert!(
            posts.len() == 1 && posts[0].contains("laptop went offline."),
            "the notice reached the target {} times: {posts:?} (other connections: {others:?})",
            posts.len()
        );
    }

    /// ADR-0065 decision 1 (M7.5): the notice says how many requests arrived and where to answer them, never a request's number,
    /// address or name.
    #[test]
    fn a_notice_of_requests_to_join_says_how_many_and_where_never_what_they_said() {
        let catalog = Catalog::for_locale("en");
        let one = pair_notice(&catalog, 1, None);
        assert_eq!(one, "A request to join your Agora arrived. Open Agora and compare the number before you answer it.");
        let many = pair_notice(&catalog, 3, Some("https://hub.example/"));
        assert_eq!(
            many,
            "3 requests to join your Agora arrived. Open Agora and compare the numbers before you answer them.\nhttps://hub.example/#/machines"
        );
    }
}

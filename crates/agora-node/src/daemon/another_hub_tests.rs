//! ADR-0212: whose the event log is, and what becomes of it when this machine is another hub's.

use super::*;
use crate::hub_record::fingerprints;
use agora_protocol::v1::{
    local_task_board_changed::Task, LocalTaskBoardChanged, LocalTaskBoardRow,
};

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tmp(name: &str) -> Tmp {
    let d = std::env::temp_dir().join(format!("agora-other-hub-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    Tmp(d)
}

fn ca() -> String {
    crate::hub_notify::tests::test_ca("hub").pem
}

fn mark_of(ca_pem: &str) -> String {
    fingerprints(ca_pem).remove(0)
}

/// Nobody signed anything.
fn no(_: &str) -> bool {
    false
}

fn kept(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with("events.hub-") && n.ends_with(".log"))
        .collect();
    names.sort();
    names
}

fn bodies(s: &EventSink) -> Vec<Body> {
    s.events_after(0)
        .into_iter()
        .filter_map(|e| e.body)
        .collect()
}

fn agents_running(s: &EventSink) -> Vec<u32> {
    let one = |b| match b {
        Body::NodeResources(r) => Some(r.agents_running),
        _ => None,
    };
    bodies(s).into_iter().filter_map(one).collect()
}

/// A sink that says it is online when it announces itself, as the node's does.
fn sink(dir: &Path) -> EventSink {
    let s = EventSink::open(dir, "n1").unwrap();
    s.set_announcer(Box::new(|ev, how| {
        if how == Announce::Restart {
            ev.node_online("n1");
        }
    }));
    s
}

fn card(id: &str, done: bool) -> Body {
    Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
        project_id: "p".into(),
        revision: 1,
        task: Some(Task::Upsert(LocalTaskBoardRow {
            task_id: id.into(),
            title: format!("card {id}"),
            done,
            ..Default::default()
        })),
        ..Default::default()
    })
}

fn cards(s: &EventSink) -> Vec<(String, bool)> {
    let one = |b| match b {
        Body::LocalTaskBoardChanged(LocalTaskBoardChanged {
            task: Some(Task::Upsert(row)),
            ..
        }) => Some((row.task_id, row.done)),
        _ => None,
    };
    bodies(s).into_iter().filter_map(one).collect()
}

/// Decision 5: an update must hide nobody's history. The first start of this version finds no fingerprint and only writes one; the same
/// hub stays the same over restarts, redials and another layout of the same certificate.
#[test]
fn the_first_start_and_the_same_hub_set_nothing_aside() {
    let d = tmp("same");
    let a = ca();
    {
        let s = EventSink::open(&d.0, "n1").unwrap();
        s.node_resources("n1", 1, 1, 0);
        s.node_resources("n1", 2, 2, 0);
        s.ack(1);
    }
    assert!(!d.0.join(HUB_FILE).exists());
    for round in 0..3 {
        let s = sink(&d.0);
        for pem in [a.clone(), a.replace('\n', "\r\n"), format!("\n{a}\n")] {
            s.belong_to(&pem, |_| panic!("nothing to ask")).unwrap();
        }
        // No CA (a test hub without TLS) says nothing about whose the log is.
        s.belong_to("", no).unwrap();
        assert_eq!(agents_running(&s), [1, 2], "round {round}");
        assert_eq!((s.acked(), s.next_seq()), (1, 3));
        assert_eq!(fs::read_to_string(d.0.join(HUB_FILE)).unwrap(), mark_of(&a));
    }
    assert!(kept(&d.0).is_empty());
}

/// Decisions 1 to 3: another CA sets the log aside under the old hub's fingerprint, while the node runs and over a restart, and the new
/// one begins with an announcement led by `NodeOnline`. Coming back takes nothing up again.
#[test]
fn another_hub_gets_a_new_log_and_the_old_one_stays() {
    let d = tmp("other");
    let (a, b) = (ca(), ca());
    let s = sink(&d.0);
    s.belong_to(&a, no).unwrap();
    s.node_resources("n1", 41, 0, 0);
    s.belong_to(&b, |from| {
        assert_eq!(from, mark_of(&a));
        false
    })
    .unwrap();
    assert!(matches!(bodies(&s)[..], [Body::NodeOnline(_)]));
    assert_eq!((s.last_online(), s.acked(), s.next_seq()), (1, 0, 2));
    assert_eq!(kept(&d.0).len(), 1);
    assert!(kept(&d.0)[0].starts_with(&format!("events.hub-{}.", mark_of(&a))));
    s.node_resources("n1", 42, 0, 0);
    drop(s);
    // Over a restart, back at the first one.
    let s = sink(&d.0);
    s.node_online("n1");
    s.belong_to(&a, no).unwrap();
    assert_eq!(agents_running(&s), [] as [u32; 0]);
    assert_eq!(kept(&d.0).len(), 2);
    // Nothing more at the next dials.
    s.belong_to(&a, no).unwrap();
    assert_eq!(kept(&d.0).len(), 2);
}

/// What `agora join` and `agora node enroll` ask: only a record known to be another hub's is announced as staying behind.
#[test]
fn a_join_knows_whether_a_record_stays_behind() {
    let d = tmp("ask");
    let (a, b) = (ca(), ca());
    let events = d.0.join("events");
    assert_eq!(record_of_another_hub(&d.0, &a), None, "no node ever ran");
    let s = EventSink::open(&events, "n1").unwrap();
    assert_eq!(record_of_another_hub(&d.0, &a), None, "nobody knows whose");
    s.belong_to(&a, no).unwrap();
    assert_eq!(record_of_another_hub(&d.0, &a), None);
    assert_eq!(record_of_another_hub(&d.0, &b), Some(events.clone()));
    // A damaged file: the log will be set aside, but the question itself moves nothing.
    let file = events.join(HUB_FILE);
    fs::remove_file(&file).unwrap();
    fs::create_dir_all(&file).unwrap();
    assert_eq!(record_of_another_hub(&d.0, &a), Some(events));
    assert!(file.is_dir());
}

/// Decision 2's one exception: a takeover the owner signed.
#[test]
fn a_signed_takeover_keeps_the_log() {
    let d = tmp("takeover");
    let (a, b) = (ca(), ca());
    let s = sink(&d.0);
    s.belong_to(&a, no).unwrap();
    s.node_resources("n1", 7, 0, 0);
    s.belong_to(&b, |from| from == mark_of(&a)).unwrap();
    assert_eq!(agents_running(&s), [7]);
    assert!(kept(&d.0).is_empty());
    assert_eq!(fs::read_to_string(d.0.join(HUB_FILE)).unwrap(), mark_of(&b));
    // From now on it is the new hub's: the takeover is not asked for again.
    s.belong_to(&b, |_| panic!("asked again")).unwrap();
}

/// Decision 4: a stop between any two steps is finished by the next start, and the old hub's events are in none of the new log.
#[test]
fn a_stop_between_two_steps_is_finished_by_the_next_start() {
    let (a, b) = (ca(), ca());
    // What the disk holds when it stops: the ack aside; the log aside as well; and a new log in its place, begun by a start.
    for step in 0..3 {
        let d = tmp(&format!("stop-{step}"));
        let s = sink(&d.0);
        s.belong_to(&a, no).unwrap();
        s.node_resources("n1", 41, 0, 0);
        s.ack(1);
        drop(s);
        let aside = |ext: &str| d.0.join(format!("events.hub-{}.5.{ext}", mark_of(&a)));
        fs::rename(d.0.join("ack"), aside("ack")).unwrap();
        if step > 0 {
            fs::rename(d.0.join("events.log"), aside("log")).unwrap();
        }
        if step > 1 {
            sink(&d.0).node_online("n1");
        }
        let s = sink(&d.0);
        s.node_online("n1");
        s.belong_to(&b, no).unwrap();
        assert_eq!(agents_running(&s), [] as [u32; 0], "step {step}");
        assert!(matches!(bodies(&s)[..], [Body::NodeOnline(_)]));
        assert_eq!(fs::read_to_string(d.0.join(HUB_FILE)).unwrap(), mark_of(&b));
        assert!(!kept(&d.0).is_empty(), "step {step}");
    }
}

/// Decision 2: without room to set the old log aside there is no dial, however often it is tried; the old log goes on, and it is done
/// once there is room. The same while events wait in memory for room: they are the old hub's.
#[test]
fn without_room_there_is_no_dial_and_the_old_log_goes_on() {
    let d = tmp("full");
    let (a, b) = (ca(), ca());
    let s = sink(&d.0);
    s.belong_to(&a, no).unwrap();
    s.node_resources("n1", 1, 0, 0);
    let blocked = d.0.join("events.next");
    fs::create_dir_all(blocked.join("full")).unwrap();
    for n in 2..5 {
        s.belong_to(&b, no).unwrap_err();
        s.node_resources("n1", n, 0, 0);
    }
    assert_eq!(agents_running(&s), [1, 2, 3, 4]);
    assert_eq!(fs::read_to_string(d.0.join(HUB_FILE)).unwrap(), mark_of(&a));
    fs::remove_dir_all(&blocked).unwrap();
    s.log.lock().unwrap().room = Some(0);
    s.node_resources("n1", 5, 0, 0);
    assert_eq!(
        s.belong_to(&b, no).unwrap_err().kind(),
        io::ErrorKind::StorageFull
    );
    assert!(kept(&d.0).is_empty());
    s.log.lock().unwrap().room = None;
    s.belong_to(&b, no).unwrap();
    assert_eq!(agents_running(&s), [] as [u32; 0]);
    let old = DiskEventLog::open(&d.0, 1 << 20).unwrap();
    assert_eq!(old.next_seq(), 2);
    let whole = fs::read(d.0.join(&kept(&d.0)[0])).unwrap();
    let look = tmp("full-look");
    fs::write(look.0.join("events.log"), whole).unwrap();
    let old = EventSink::open(&look.0, "n1").unwrap();
    assert_eq!(agents_running(&old), [1, 2, 3, 4, 5]);
}

/// Decision 4: the new log is not sent before the file says whose it is, or a later start could take it for the old hub's; and trying
/// again sets no second log aside.
#[test]
fn a_new_log_is_not_sent_before_it_is_written_down_whose_it_is() {
    let d = tmp("unwritten");
    let (a, b) = (ca(), ca());
    let s = sink(&d.0);
    s.belong_to(&a, no).unwrap();
    s.node_resources("n1", 1, 0, 0);
    let file = d.0.join(HUB_FILE);
    fs::remove_file(&file).unwrap();
    fs::create_dir_all(file.join("blocked")).unwrap();
    for _ in 0..3 {
        s.belong_to(&b, no).unwrap_err();
    }
    assert_eq!(kept(&d.0).len(), 1);
    fs::remove_dir_all(&file).unwrap();
    s.belong_to(&b, no).unwrap();
    assert_eq!(kept(&d.0).len(), 1);
    assert_eq!(fs::read_to_string(&file).unwrap(), mark_of(&b));
}

/// A file that cannot be read now (its rights) says nothing, so nothing is dialled until it can be. One that is damaged for good (a
/// folder, far too long, no fingerprint in it) names no hub: the log is set aside as an unknown one's, the machine dials, and what the
/// file held is in no file name.
#[test]
fn a_damaged_fingerprint_starts_a_new_log_and_one_unreadable_now_waits() {
    let a = ca();
    type Damage = fn(&Path);
    let damages: [(&str, Damage); 3] = [
        ("folder", |f| fs::create_dir_all(f.join("inside")).unwrap()),
        ("long", |f| {
            let made = fs::File::create(f).unwrap();
            made.set_len(super::HUB_FILE_MAX + 1).unwrap();
        }),
        ("text", |f| fs::write(f, "../../elsewhere").unwrap()),
    ];
    #[cfg(unix)]
    let link: (&str, Damage) = ("link", |f| {
        std::os::unix::fs::symlink("elsewhere", f).unwrap();
    });
    #[cfg(not(unix))]
    let link = damages[0];
    for (name, damage) in damages.into_iter().chain([link]) {
        let d = tmp(name);
        let file = d.0.join(HUB_FILE);
        damage(&file);
        let s = sink(&d.0);
        s.node_resources("n1", 1, 0, 0);
        s.belong_to(&a, no).unwrap();
        assert_eq!(agents_running(&s), [] as [u32; 0], "{name}");
        assert!(kept(&d.0)[0].starts_with("events.hub-unknown."), "{name}");
        assert_eq!(fs::read_to_string(&file).unwrap(), mark_of(&a), "{name}");
        // The next start knows it again.
        let s = sink(&d.0);
        s.belong_to(&a, no).unwrap();
        assert_eq!(kept(&d.0).len(), 1, "{name}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let d = tmp("unread");
        let file = d.0.join(HUB_FILE);
        fs::write(&file, mark_of(&a)).unwrap();
        let rights = |mode| fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
        rights(0o000);
        // The administrator reads every file.
        if fs::read(&file).is_err() {
            let s = sink(&d.0);
            s.node_resources("n1", 1, 0, 0);
            s.belong_to(&a, no).unwrap_err();
            assert_eq!(agents_running(&s), [1]);
            rights(0o600);
            s.belong_to(&a, no).unwrap();
            assert_eq!(agents_running(&s), [1]);
            assert!(kept(&d.0).is_empty());
        }
    }
}

/// An acknowledgement still on its way from the hub before says nothing about the new log: its events would never be sent.
#[test]
fn a_late_acknowledgement_of_the_old_log_is_not_the_new_ones() {
    let d = tmp("late-ack");
    let s = sink(&d.0);
    s.belong_to(&ca(), no).unwrap();
    for n in 0..9 {
        s.node_resources("n1", n, 0, 0);
    }
    let before = s.life();
    s.belong_to(&ca(), no).unwrap();
    s.ack_of(before, 9);
    assert_eq!(s.acked(), 0);
    s.ack(1);
    assert_eq!(s.acked(), 1);
}

/// Decision 3: what ended before the change is said neither at once nor by a later announcement; an agent that ends afterwards is.
#[test]
fn agents_and_approvals_from_before_are_never_said() {
    use super::tests::announce_tests::view;
    let d = tmp("ended");
    let views = Arc::new(Mutex::new(vec![
        view("old", false, true),
        view("runs", true, true),
    ]));
    let s = EventSink::open(&d.0, "n1").unwrap();
    let v = Arc::clone(&views);
    s.set_announcer(Box::new(move |ev, how| {
        let views = v.lock().unwrap().clone();
        if how == Announce::Restart {
            ev.node_online("n1");
        }
        ev.announce_present(&views, &[], how);
    }));
    s.belong_to(&ca(), no).unwrap();
    s.approval_resolved("ap-old", true, "dev");
    s.belong_to(&ca(), no).unwrap();
    let about = |s: &EventSink| -> Vec<String> {
        let one = |b| match b {
            Body::AgentStarted(e) => Some(format!("started {}", e.agent_id)),
            Body::AgentExited(e) => Some(format!("exited {}", e.agent_id)),
            Body::ApprovalResolved(e) => Some(format!("resolved {}", e.approval_id)),
            _ => None,
        };
        bodies(s).into_iter().filter_map(one).collect()
    };
    assert_eq!(about(&s), ["started runs"]);
    s.approval_resolved("ap-new", true, "dev");
    views.lock().unwrap()[1].running = false;
    let from = s.next_seq();
    s.announce_as(Announce::Present);
    let later: Vec<String> = about(&s)[2..].to_vec();
    assert!(from > 1);
    assert_eq!(later, ["exited runs", "resolved ap-new"]);
}

/// Decision 3: a card finished before the change is never stated to the new hub, also not by the full statement every later start makes,
/// until somebody opens it again. One finished afterwards is a card like the others.
#[test]
fn cards_finished_before_are_never_said_over_restarts_too() {
    let d = tmp("cards");
    let board = Arc::new(Mutex::new(vec![("old", true), ("open", false)]));
    let start = || {
        let s = EventSink::open(&d.0, "n1").unwrap();
        let b = Arc::clone(&board);
        s.set_finished_cards(Box::new(move || {
            let b = b.lock().unwrap();
            b.iter().filter(|c| c.1).map(|c| c.0.to_string()).collect()
        }));
        let b = Arc::clone(&board);
        s.set_announcer(Box::new(move |ev, _| {
            let all = b.lock().unwrap().iter().map(|c| card(c.0, c.1)).collect();
            ev.record_local_board_bodies(all).unwrap();
        }));
        s
    };
    let since = |s: &EventSink, n: usize| cards(s)[n..].to_vec();
    let is = |id: &str, done| (id.to_string(), done);
    let (a, b) = (ca(), ca());
    let s = start();
    s.belong_to(&a, no).unwrap();
    s.announce();
    assert_eq!(cards(&s), [is("old", true), is("open", false)]);
    s.belong_to(&b, no).unwrap();
    assert_eq!(cards(&s), [is("open", false)]);
    // Finished at the new hub: said, now and by the next start.
    board.lock().unwrap()[1].1 = true;
    s.announce();
    assert_eq!(since(&s, 1), [is("open", true)]);
    drop(s);
    let s = start();
    s.announce();
    assert_eq!(since(&s, 2), [is("open", true)]);
    s.belong_to(&b, no).unwrap();
    // Opened again, then finished again, and stated by yet another start.
    s.record_local_board_bodies(vec![card("old", false), card("old", true)])
        .unwrap();
    assert_eq!(since(&s, 3), [is("old", false), is("old", true)]);
    drop(s);
    let s = start();
    s.announce();
    assert_eq!(since(&s, 5), [is("old", true), is("open", true)]);
}

/// The flows no longer in force stay behind as the finished cards do, over restarts too; those in force go along, and one ended at the
/// new hub, or enabled there again, is said.
#[test]
fn flows_ended_before_are_never_said_over_restarts_too() {
    use agora_protocol::v1::{FlowChanged, FlowState};
    let d = tmp("flows");
    let flow = |sha: u8, state: FlowState| {
        Body::FlowChanged(FlowChanged {
            project_id: "p".into(),
            flow_sha256: vec![sha; 32],
            state: state as i32,
            ..Default::default()
        })
    };
    let all = [
        (1, FlowState::Stopped),
        (2, FlowState::Enabled),
        (3, FlowState::BudgetSpent),
        (4, FlowState::Replaced),
    ];
    let start = || {
        let s = EventSink::open(&d.0, "n1").unwrap();
        s.set_finished_cards(Box::new(|| {
            [1u8, 4]
                .map(|n| crate::mesh_server::flow_id(&[n; 32]))
                .into()
        }));
        s.set_announcer(Box::new(move |ev, _| {
            ev.record_local_board_bodies(all.map(|(n, state)| flow(n, state)).into())
                .unwrap();
        }));
        s
    };
    let flows = |s: &EventSink| -> Vec<(u8, FlowState)> {
        let one = |b| match b {
            Body::FlowChanged(c) => Some((c.flow_sha256[0], c.state())),
            _ => None,
        };
        bodies(s).into_iter().filter_map(one).collect()
    };
    let (a, b) = (ca(), ca());
    let s = start();
    s.belong_to(&a, no).unwrap();
    s.announce();
    assert_eq!(flows(&s), all);
    s.belong_to(&b, no).unwrap();
    assert_eq!(flows(&s), all[1..3]);
    drop(s);
    let s = start();
    s.announce();
    assert_eq!(flows(&s)[2..], all[1..3], "the next start");
    s.record_local_board_bodies(vec![
        flow(2, FlowState::Stopped),
        flow(1, FlowState::Enabled),
        flow(1, FlowState::Stopped),
    ])
    .unwrap();
    let said = [
        (2, FlowState::Stopped),
        (1, FlowState::Enabled),
        (1, FlowState::Stopped),
    ];
    assert_eq!(flows(&s)[4..], said);
}

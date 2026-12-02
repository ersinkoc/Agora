#![allow(clippy::unwrap_used, clippy::expect_used)]
//! G020 (M1.5 audit, t-798): a window's snapshot carries every live lease and every task title whole, and it has to fit one frame
//! (`DEFAULT_MAX_PAYLOAD`) or no window can connect. An agent's mesh calls therefore cannot make those rows long: a lease path is at
//! most `max_lease_path_bytes`, the paths one agent holds at most `max_lease_bytes_held` together, a task title at most
//! `max_title_bytes`. Before G020 two lease paths of 600 KiB, or 70 tasks with 16 KiB titles, made the snapshot unsendable.

use agora_core::AgentId;
use agora_mesh::broker::{AgentInfo, Limits, Mesh, MeshError};
use agora_protocol::frame::{Frame, DEFAULT_MAX_PAYLOAD};
use agora_protocol::v1::Event;
use agora_protocol::ParamValue;
use prost::Message as _;

const HOUR_MS: u64 = 3_600_000;

fn mesh(agents: usize) -> Mesh {
    let mut m = Mesh::new(Limits::default());
    for i in 0..agents {
        m.register(AgentInfo {
            id: AgentId::new(format!("agent-{i}")),
            kind: "claude-code".into(),
            node: "laptop".into(),
            project: "p".into(),
            label: format!("agent-{i}"),
            worktree: "/wt".into(),
            state: "idle".into(),
        });
    }
    m
}

/// The bytes of the snapshot a window gets once the hub saw what `m` did, and whether that fits one frame.
fn snapshot(m: &mut Mesh) -> (usize, bool) {
    let mut view = agora_hub::projection::View::default();
    for (seq, body) in m.take_events().into_iter().enumerate() {
        view.apply(&Event {
            producer_id: "laptop".into(),
            seq: seq as u64 + 1,
            at_ms: 1,
            body: Some(body),
        });
    }
    let payload = agora_hub::server::snapshot_of(&view, 1).encode_to_vec();
    let len = payload.len();
    let frame = Frame {
        stream_id: 0,
        kind: 0,
        seq: None,
        payload,
    };
    (len, frame.encode(DEFAULT_MAX_PAYLOAD).is_ok())
}

#[test]
fn a_long_lease_path_is_refused_and_the_snapshot_still_fits() {
    let limits = Limits::default();
    let mut m = mesh(1);
    let me = AgentId::new("agent-0");
    // The proof's two 600 KiB paths, and one a byte over the limit: refused, nothing granted.
    for len in [600 * 1024, limits.max_lease_path_bytes + 1] {
        let long = format!("src/{}", "a".repeat(len - 4));
        let err = m.lease_acquire(&me, &[long], HOUR_MS, 1).unwrap_err();
        assert!(
            matches!(err, MeshError::LeasePathTooLong(ref start) if start.len() == limits.max_lease_path_bytes)
        );
        let e = err.to_error(&limits);
        assert_eq!(e.code.as_str(), "lease.invalid_path");
        assert_eq!(
            e.params["limit"],
            ParamValue::Int(limits.max_lease_path_bytes as i64)
        );
    }
    assert!(m.take_events().is_empty());
    // A path of exactly the limit is granted; one cut on a character boundary is not split.
    let exact = format!("src/{}", "b".repeat(limits.max_lease_path_bytes - 4));
    m.lease_acquire(&me, &[exact], HOUR_MS, 1).unwrap();
    let wide = format!("src/{}", "é".repeat(limits.max_lease_path_bytes));
    let Err(MeshError::LeasePathTooLong(start)) = m.lease_acquire(&me, &[wide], HOUR_MS, 1) else {
        panic!("a long path of two-byte characters is refused");
    };
    assert!(start.len() <= limits.max_lease_path_bytes);
    let (len, fits) = snapshot(&mut m);
    assert!(fits, "snapshot of {len} bytes");
}

#[test]
fn the_paths_one_agent_holds_have_one_byte_budget() {
    let limits = Limits::default();
    let mut m = mesh(1);
    let me = AgentId::new("agent-0");
    let path = |i: usize| format!("{i:04}/{}", "c".repeat(limits.max_lease_path_bytes - 5));
    let fit = limits.max_lease_bytes_held / limits.max_lease_path_bytes;
    for i in 0..fit {
        m.lease_acquire(&me, &[path(i)], HOUR_MS, 1).unwrap();
    }
    // One more path is over the budget; renewing one held is not.
    let err = m.lease_acquire(&me, &[path(fit)], HOUR_MS, 2).unwrap_err();
    assert_eq!(err, MeshError::TooManyItems(limits.max_lease_bytes_held));
    m.lease_acquire(&me, &[path(0)], HOUR_MS, 2).unwrap();
    // An ended lease no longer counts.
    m.lease_acquire(&me, &[path(fit)], HOUR_MS, HOUR_MS + 2)
        .unwrap();
}

#[test]
fn a_long_task_title_is_refused_and_a_full_board_still_fits() {
    let limits = Limits::default();
    let mut m = mesh(1);
    let me = AgentId::new("agent-0");
    // The proof's 16 KiB title, and one a byte over the limit: refused, with the title limit.
    for len in [16 * 1024, limits.max_title_bytes + 1] {
        let err = m.task_create(&me, &"t".repeat(len), "", &[]).unwrap_err();
        assert_eq!(err, MeshError::TitleTooLarge);
        let e = err.to_error(&limits);
        assert_eq!(e.code.as_str(), "mesh.body_too_large");
        assert_eq!(
            e.params["limit"],
            ParamValue::Int(limits.max_title_bytes as i64)
        );
    }
    // The detail keeps the body's limit.
    m.task_create(&me, "short", &"d".repeat(limits.max_body_bytes), &[])
        .unwrap();
    // The proof's 70 tasks, each with the longest title allowed, and every agent holding its whole lease budget: the snapshot fits.
    for i in 0..70 {
        let title = format!("{i:02}{}", "t".repeat(limits.max_title_bytes - 2));
        m.task_create(&me, &title, "", &[]).unwrap();
    }
    let (len, fits) = snapshot(&mut m);
    assert!(fits, "snapshot of {len} bytes");
    let mut m = mesh(8);
    for a in 0..8 {
        let me = AgentId::new(format!("agent-{a}"));
        for i in 0..limits.max_lease_bytes_held / limits.max_lease_path_bytes {
            let path = format!("{a}/{i:04}/{}", "c".repeat(limits.max_lease_path_bytes - 7));
            m.lease_acquire(&me, &[path], HOUR_MS, 1).unwrap();
        }
    }
    let (len, fits) = snapshot(&mut m);
    assert!(
        fits,
        "8 agents at their lease budget: snapshot of {len} bytes"
    );
}

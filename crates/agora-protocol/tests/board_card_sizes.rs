//! What one board card costs on the wire, from the real messages (ADR on board scale, 2026-12-13). A measurement, not a check: run it with
//! `cargo test -p agora-protocol --test board_card_sizes -- --ignored --nocapture`. The cards are invented but shaped as the hub builds them:
//! typical text lengths, and the documented maxima (title 512 bytes, 8 labels of 32 bytes, release reason 512 bytes).

use agora_protocol::v1;
use prost::Message;

fn fields(labels: &[&str], reason: &str) -> v1::TaskFields {
    v1::TaskFields {
        priority: v1::TaskPriority::High as i32,
        labels: labels.iter().map(|s| (*s).to_string()).collect(),
        rank: 3 << 20,
        created_by: "eda".into(),
        release_reason: reason.into(),
        released_by: if reason.is_empty() {
            String::new()
        } else {
            "laptop/agent-12".into()
        },
        ..Default::default()
    }
}

fn anchor() -> v1::TaskAnchor {
    v1::TaskAnchor {
        agent_id: "laptop/agent-12".into(),
        captured_at_ms: 1_797_000_000_000,
        context: Some(v1::TaskOwnerContext {
            run_id: vec![1; 16],
            conversation_id: vec![2; 16],
            workspace_id: "a".repeat(64),
            branch: "topic/fix-the-login-redirect".into(),
            head: "b".repeat(40),
        }),
    }
}

fn card(title: &str, claimed: bool, labels: &[&str]) -> v1::TaskSnapshot {
    v1::TaskSnapshot {
        task_id: "t-1234".into(),
        project_id: "github.com/acme/shop".into(),
        title: title.into(),
        claimed_by_agent_id: if claimed {
            "laptop/agent-12".into()
        } else {
            String::new()
        },
        fields: Some(fields(labels, "")),
        anchor: claimed.then(anchor),
        ..Default::default()
    }
}

fn heavy() -> v1::TaskSnapshot {
    let labels: Vec<String> = (0..8).map(|i| format!("{i}{}", "l".repeat(31))).collect();
    let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
    v1::TaskSnapshot {
        task_id: "t-123456".into(),
        project_id: "github.com/acme/shop".into(),
        title: "T".repeat(512),
        claimed_by_agent_id: "laptop/agent-12".into(),
        fields: Some(fields(&labels, &"r".repeat(512))),
        anchor: Some(anchor()),
        review: Some(v1::TaskReview {
            report_revision: 3,
            reporting_agent_id: "laptop/agent-12".into(),
            reported_at_ms: 1_797_000_000_000,
            state: v1::TaskReviewState::Returned as i32,
            reviewer_id: "eda".into(),
            decided_at_ms: 1_797_000_100_000,
            reported_by_user_id: "eda".into(),
            return_note: "n".repeat(1024),
        }),
        checkpoint: Some(v1::TaskCheckpoint {
            summary: "s".repeat(1024),
            commits: (0..5).map(|_| "c".repeat(40)).collect(),
            branch: "topic/fix-the-login-redirect".into(),
            paths: (0..8)
                .map(|i| format!("crates/agora-hub/src/server/some/long/path/{i}.rs"))
                .collect(),
            claim_revision: 7,
            written_at_ms: 1_797_000_000_000,
            holder_agent_id: "laptop/agent-12".into(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
#[ignore = "a measurement: run with --ignored --nocapture"]
fn one_card_and_a_whole_snapshot_of_cards() {
    let open = card(
        "Fix the login redirect on the shop's sign-in page",
        false,
        &["bug", "ui"],
    );
    let claimed = card(
        "Fix the login redirect on the shop's sign-in page",
        true,
        &["bug", "ui"],
    );
    let heavy = heavy();
    let enc =
        |c: &v1::TaskSnapshot| c.encoded_len() + 1 + prost::length_delimiter_len(c.encoded_len());
    println!("one card in a snapshot (bytes, with its field tag and length):");
    println!("  open, 50-char title, 2 labels: {}", enc(&open));
    println!("  claimed, with the assignment anchor: {}", enc(&claimed));
    println!("  heaviest the limits allow (512-byte title, 8 labels, release reason, anchor, review, checkpoint): {}", enc(&heavy));
    let live = v1::TaskChanged {
        task_id: "t-1234".into(),
        project_id: "github.com/acme/shop".into(),
        title: open.title.clone(),
        claimed_by_agent_id: "laptop/agent-12".into(),
        ..Default::default()
    };
    println!(
        "  one live TaskChanged event body (title, holder): {}",
        live.encoded_len()
    );
    for n in [100usize, 1_000, 4_000] {
        let mix: Vec<v1::TaskSnapshot> = (0..n)
            .map(|i| {
                if i % 3 == 0 {
                    claimed.clone()
                } else {
                    open.clone()
                }
            })
            .collect();
        let s = v1::Snapshot {
            tasks: mix,
            ..Default::default()
        };
        let worst = v1::Snapshot {
            tasks: (0..n).map(|_| heavy.clone()).collect(),
            ..Default::default()
        };
        println!("{n} cards: snapshot {} B typical (1 in 3 claimed), {} B if every card were the heaviest", s.encoded_len(), worst.encoded_len());
    }
}

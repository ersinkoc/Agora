//! The follow-up "A late `ReleaseFetch` answer keeps the node's fetch slot on the hub" (t-633 O2): the hub waits for a node's first
//! credit on a release stream no longer than the node waits for the hub's answer to its `ReleaseFetch`. A node that gave up has no
//! stream to grant on, so a longer wait only holds its place (`update.busy` for a retry). Before the fix the first wait was the
//! stream's idle wait (`IDLE`, 60 s), and this failed.
#![allow(clippy::unwrap_used)]

#[test]
fn the_hub_waits_for_a_first_credit_no_longer_than_the_node_waits_for_its_answer() {
    let first_credit = agora_hub::releases::FIRST_CREDIT;
    let answer_wait = agora_node::updates::ANSWER_WAIT;
    assert!(
        first_credit <= answer_wait,
        "the hub waits {first_credit:?} for a first credit, the node {answer_wait:?} for its answer"
    );
}

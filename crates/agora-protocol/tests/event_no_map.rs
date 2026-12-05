//! ADR-0086 Amendment D (agent-192's review): the replication's last-event hash covers an event re-encoded by prost on both the hub and
//! the standby (`agora_hub::replica::last_event_hash`). prost encodes a `map` field in no fixed order (a `HashMap`), so one reachable
//! from `Event` would make the two sides' bytes differ at random and every standby copy be refused at each connection. This keeps every
//! message reachable from `Event` free of maps; a field that needs one gets `btree_map` in `build.rs` first, and this list says so.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::collections::BTreeSet;

use prost_reflect::{DescriptorPool, Kind, MessageDescriptor};

#[test]
fn no_map_field_is_reachable_from_an_event() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let event = pool
        .get_message_by_name("agora.v1.Event")
        .expect("agora.v1.Event");
    let mut seen = BTreeSet::new();
    let mut todo: Vec<MessageDescriptor> = vec![event];
    let mut maps = Vec::new();
    while let Some(m) = todo.pop() {
        if !seen.insert(m.full_name().to_string()) {
            continue;
        }
        for f in m.fields() {
            if f.is_map() {
                maps.push(format!("{}.{}", m.full_name(), f.name()));
            }
            if let Kind::Message(inner) = f.kind() {
                todo.push(inner);
            }
        }
    }
    assert!(seen.len() > 50, "walked only {} messages", seen.len());
    assert!(
        maps.is_empty(),
        "map fields reachable from Event (encoded in no fixed order): {maps:?}"
    );
}

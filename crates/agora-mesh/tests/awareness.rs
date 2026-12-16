//! Boundaries shared by the public agent list and workspace status views.
use agora_mesh::awareness::{clean, merge_shared, merge_shared_list};
use serde_json::json;

#[test]
fn three_bytes_fit_either_the_whole_text_or_only_the_ellipsis() {
    assert_eq!(clean("  éx  ", 3), "éx");
    assert_eq!(clean("éxy", 3), "…");
    assert_eq!(clean("éxy", 2), "é");
}

#[test]
fn a_shared_task_updates_only_the_matching_agent_in_the_matching_project() {
    let mut rows = vec![
        json!({"agent_id":"b","project":"p","holds":1,"partial":true}),
        json!({"agent_id":"a","project":"q","holds":2,"partial":true}),
        json!({"agent_id":"a","project":"p","holds":3,"partial":true}),
    ];
    let hub = json!({"agents":[{"id":"local/a","task":"ship","holds":0}]});
    merge_shared_list(&mut rows, &hub, "p", "local");
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        json!({"agent_id":"b","project":"p","holds":1,"partial":false})
    );
    assert_eq!(
        rows[1],
        json!({"agent_id":"a","project":"q","holds":2,"partial":true})
    );
    assert_eq!(rows[2]["doing"], "working on task: ship");
    assert_eq!(rows[2]["holds"], 3);
    assert_eq!(rows[2]["partial"], false);
}

#[test]
fn zero_shared_leases_do_not_clear_a_local_count_in_workspace_status() {
    let mut local = json!({"agents":[{"id":"a","holds":2,"you":true,"machine":"local","workspace":"w","state":"working"}]});
    let hub = json!({"agents":[{"id":"local/a","holds":0,"task":"ship"}]});
    merge_shared(&mut local, &hub, "local");
    assert_eq!(local["agents"][0]["holds"], 2);
    assert_eq!(local["agents"][0]["doing"], "working on task: ship");
}

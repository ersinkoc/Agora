//! t-11010: the flows Set up a flow offers to start from (`manifests/flows/`, docs/specs/flows.md "The templates"). The window shows
//! these files byte for byte, so each one must be a flow the writer and every node take: the shared reading
//! (`agora_core::flow::parse`) accepts it, it can run on a board with Review, on the hub's and on a machine's own, and its name is its
//! file's. A check's metric is read from the output of the tool the template names.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_core::flow::{parse, Kind};
use agora_core::flow_run::{runnable, runnable_on_node_board};
use agora_node::flow_checks::read_metric;
use std::fs;
use std::path::PathBuf;

fn templates() -> Vec<(String, Vec<u8>)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../manifests/flows");
    let mut out: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .map(|p| {
            let stem = p.file_stem().unwrap().to_str().unwrap().to_string();
            (stem, fs::read(&p).unwrap())
        })
        .collect();
    out.sort();
    out
}

#[test]
fn every_template_is_a_flow_the_writer_and_the_nodes_take() {
    let all = templates();
    assert!(
        (5..=7).contains(&all.len()),
        "Set up a flow offers 5 to 7 templates, found {}",
        all.len()
    );
    for (stem, bytes) in &all {
        let flow = parse(bytes).unwrap_or_else(|e| panic!("{stem}: refused {e:?}"));
        assert_eq!(&flow.name, stem, "{stem}: the name is the file's");
        runnable(&flow, true).unwrap_or_else(|e| panic!("{stem}: the hub would refuse it: {e:?}"));
        runnable_on_node_board(&flow, true)
            .unwrap_or_else(|e| panic!("{stem}: a machine's board would refuse it: {e:?}"));
        // The window warns about a take with no label (it takes any card); a template takes only the cards labelled `flow`.
        for step in &flow.steps {
            if let Kind::Take { label, .. } = &step.kind {
                assert_eq!(label.as_deref(), Some("flow"), "{stem}: step {}", step.id);
            }
        }
    }
    assert!(
        all.iter().any(|(stem, _)| stem == "lead-dev-review"),
        "the release's first template stays"
    );
}

/// The flow in the signed statement of the published fixture is still one a board enables (t-17325).
#[test]
fn the_flow_of_the_signed_fixture_can_be_enabled() {
    use agora_protocol::v1::{command_request::Command, CommandRequest};
    use prost::Message as _;
    let bytes = include_bytes!("../../../schema/fixtures/flow/agora.v1.CommandRequest.enable.bin");
    let request = CommandRequest::decode(bytes.as_slice()).unwrap();
    let Some(Command::FlowEnable(enable)) = request.command else {
        panic!("no flow in the fixture");
    };
    let flow = parse(&enable.statement.unwrap().flow).unwrap();
    assert_eq!(runnable_on_node_board(&flow, true), Ok(()));
}

/// The coverage template's marker reads Vitest's (Istanbul's) text summary, which pads each label to 12 characters.
#[test]
fn the_coverage_templates_metric_reads_the_text_summary() {
    let (_, bytes) = templates()
        .into_iter()
        .find(|(stem, _)| stem == "coverage-review")
        .unwrap();
    let flow = parse(&bytes).unwrap();
    let metric = flow
        .steps
        .iter()
        .find_map(|s| match &s.kind {
            Kind::Check(c) => c.metric.clone(),
            _ => None,
        })
        .unwrap();
    let summary = b"=============================== Coverage summary ===============================\n\
Statements   : 91.3% ( 21/23 )\nBranches     : 75% ( 6/8 )\nFunctions    : 100% ( 4/4 )\nLines        : 85.71% ( 18/21 )\n\
================================================================================\n";
    assert_eq!(read_metric(summary, &metric.after), Some(85.71));
}

//! ADR-0142 Amendment A: `AgentPackage.kept_versions` is additive. The published fixture (written before the field existed, never
//! edited) still decodes with it empty, and the field round-trips.
#![allow(clippy::unwrap_used)]

use agora_protocol::v1;
use prost::Message;

#[test]
fn an_old_package_decodes_with_no_kept_versions_and_the_new_field_round_trips() {
    let bytes = std::fs::read(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../schema/fixtures/v1/agora.v1.AgentPackage.bin"),
    )
    .unwrap();
    let old = v1::AgentPackage::decode(bytes.as_slice()).unwrap();
    assert_eq!(old.name, "x");
    assert!(old.kept_versions.is_empty());
    let p = v1::AgentPackage {
        name: "fake-agent".into(),
        kept_versions: vec!["1.0.0".into()],
        ..Default::default()
    };
    let back = v1::AgentPackage::decode(p.encode_to_vec().as_slice()).unwrap();
    assert_eq!(back.kept_versions, ["1.0.0"]);
}

//! ADR-0086 Amendment B (t-947): a standby grant signed by WebCrypto, as the window signs it (`schema/fixtures/standby-grant/
//! web-signature-v1.json`), verifies with the hub's own check over the hub's own signed bytes: the window and the hub agree on the bytes and
//! the signature format (ES256, 64 bytes r||s, a raw P-256 public key).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_protocol::v1::StandbyGrant;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn a_grant_the_window_signed_verifies_on_the_hub() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/standby-grant/web-signature-v1.json");
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut g = StandbyGrant {
        group_id: v["group_id"].as_str().unwrap().into(),
        node_id: v["node_id"].as_str().unwrap().into(),
        allowed: v["allowed"].as_bool().unwrap(),
        serial: v["serial"].as_u64().unwrap(),
        issued_at_ms: v["issued_at_ms"].as_u64().unwrap(),
        signer_device_id: v["signer_device_id"].as_str().unwrap().into(),
        signature: hex(v["signature_hex"].as_str().unwrap()),
    };
    let bytes = agora_protocol::standby_grant::signed_message(&g);
    assert_eq!(bytes, hex(v["signed_hex"].as_str().unwrap()));
    let key = hex(v["public_key_hex"].as_str().unwrap());
    assert_eq!((key.len(), g.signature.len()), (65, 64));
    assert!(agora_hub::devices::verifies(&key, &bytes, &g.signature));
    // The same signature over anything else does not.
    g.allowed = !g.allowed;
    assert!(!agora_hub::devices::verifies(
        &key,
        &agora_protocol::standby_grant::signed_message(&g),
        &g.signature
    ));
}

//! ADR-0086 step 3 (M3.9): the layout of an `AGORA-FIND1` request and of the gated record fetch's path, against
//! `schema/fixtures/signing/hub-find-v1.json`, which a separate implementation wrote (Python's `hmac`). The tags themselves are
//! HMAC-SHA256 and are checked by the hub and the node, which hold the HMAC.
#![allow(clippy::expect_used)] // expect is allowed in tests

use agora_protocol::hub_record::{
    find_request, find_tag_message, group_key, parse_find_request, parse_record_path, record_path,
    record_tag_message, FIND_REQUEST_LEN, NONCE_LEN, TAG_LEN,
};
use std::path::PathBuf;

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn the_request_and_the_path_are_laid_out_as_the_vectors_say() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schema/fixtures/signing/hub-find-v1.json");
    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("vectors")).expect("json");
    let cases = doc["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 4);
    for c in cases {
        let s = |k: &str| c[k].as_str().expect(k);
        let key = group_key(s("group_id")).expect("group key");
        assert_eq!(key.to_vec(), unhex(s("group_id")));
        let nonce: [u8; NONCE_LEN] = unhex(s("nonce")).try_into().expect("nonce");
        let find: [u8; TAG_LEN] = unhex(s("find_tag")).try_into().expect("find tag");
        let rec: [u8; TAG_LEN] = unhex(s("record_tag")).try_into().expect("record tag");
        let req = find_request(&nonce, &find);
        assert_eq!(req.len(), FIND_REQUEST_LEN);
        assert_eq!(
            req.len() as u64,
            c["find_request_len"].as_u64().expect("len")
        );
        assert_eq!(req[..59].to_vec(), unhex(s("find_request_head_hex")));
        assert!(req[59..].iter().all(|b| *b == 0));
        assert_eq!(parse_find_request(&req), Some((nonce, find)));
        assert_eq!(record_path(&nonce, &rec), s("record_path"));
        assert_eq!(parse_record_path(s("record_path")), Some((nonce, rec)));
        assert_eq!(&find_tag_message(&nonce)[..11], b"agora-find1");
        assert_eq!(&record_tag_message(&nonce)[..12], b"agora-record");
        // Shorter, or another prefix, is not a find request.
        assert_eq!(parse_find_request(&req[..FIND_REQUEST_LEN - 1]), None);
        // Longer is not one either: the reply budget is the datagram's own length.
        let mut long = req.clone();
        long.push(0);
        assert_eq!(parse_find_request(&long), None);
        let mut other = req.clone();
        other[10] = b'2';
        assert_eq!(parse_find_request(&other), None);
        // Any other path is not the record's: upper case, a short tag, one part more.
        let p = s("record_path");
        assert_eq!(parse_record_path(&p.to_uppercase()), None);
        assert_eq!(parse_record_path(&p[..p.len() - 2]), None);
        assert_eq!(parse_record_path(&format!("{p}/x")), None);
    }
    assert_eq!(group_key("0123456789ABCDEF0123456789abcdef"), None);
    assert_eq!(group_key("0123456789abcdef"), None);
}

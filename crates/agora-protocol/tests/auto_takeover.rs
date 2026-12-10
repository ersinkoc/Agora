//! ADR-0086 Amendment E (t-3558): the signed bytes of a hub record's takeover part, of a vote request and of a vote build exactly the
//! bytes of `schema/fixtures/signing/{hub-record-takeover-v1,takeover-vote-request-v1,takeover-vote-v1}.json`, which a separate
//! implementation wrote from the documented layout; the `AGORA-VOTE1` datagrams frame as documented; and the four `HubRecord` fields are
//! additive. The record hashes and the tag in the files are checked where a hash is at hand (the hub and the node). Case fixtures are
//! in `schema/fixtures/auto-takeover/` as `agora.v1.<Message>.<case>.json` plus `.bin`; a fixture is never edited, only added. To
//! create the `.bin` of a new JSON fixture: `AGORA_WRITE_FIXTURES=1 cargo test -p agora-protocol --test auto_takeover`.
#![allow(clippy::expect_used)] // expect is allowed in tests

use std::collections::HashSet;
use std::path::PathBuf;

use agora_protocol::hub_record::{
    parse_vote_answer, parse_vote_request, signed_message, takeover_signed_message, vote_answer,
    vote_request, vote_request_signed_message, vote_signed_message, vote_tag_message, NONCE_LEN,
    TAG_LEN, VOTE_ANSWER_MAX_BODY, VOTE_REQUEST_LEN, VOTE_REQUEST_MAX_BODY,
};
use agora_protocol::v1::{HubRecord, TakeoverMember, TakeoverVote, TakeoverVoteRequest};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage};
use serde_json::Value;

fn repo(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn vectors(name: &str) -> Value {
    let path = repo(&format!("schema/fixtures/signing/{name}"));
    serde_json::from_str(&std::fs::read_to_string(path).expect("vectors")).expect("JSON")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2).expect("pair"), 16).expect("hex"))
        .collect()
}

fn s(c: &Value, k: &str) -> String {
    c[k].as_str().expect(k).to_string()
}

fn n(c: &Value, k: &str) -> u64 {
    c[k].as_u64().expect(k)
}

fn nonce_of(c: &Value) -> [u8; NONCE_LEN] {
    unhex(&s(c, "nonce")).try_into().expect("16 bytes")
}

fn record_of(c: &Value) -> HubRecord {
    HubRecord {
        group_id: s(c, "group_id"),
        epoch: n(c, "epoch"),
        serial: n(c, "serial"),
        hub_name: s(c, "hub_name"),
        addresses: c["addresses"]
            .as_array()
            .expect("addresses")
            .iter()
            .map(|a| a.as_str().expect("address").to_string())
            .collect(),
        ca_fingerprint: s(c, "ca_fingerprint"),
        previous_record_hash: s(c, "previous_record_hash"),
        issued_at_ms: n(c, "issued_at_ms"),
        signer_device_id: s(c, "signer_device_id"),
        takeover_members: c["takeover_members"]
            .as_array()
            .expect("members")
            .iter()
            .map(|m| TakeoverMember {
                node_id: s(m, "node_id"),
                candidate: m["candidate"].as_bool().expect("candidate"),
            })
            .collect(),
        auto_takeover_until_ms: n(c, "auto_takeover_until_ms"),
        takeover_hub_node_id: s(c, "takeover_hub_node_id"),
        ..Default::default()
    }
}

#[test]
fn the_takeover_part_signs_the_documented_bytes_and_every_change_signs_other_bytes() {
    let doc = vectors("hub-record-takeover-v1.json");
    let cases = doc["cases"].as_array().expect("cases");
    assert!(cases.len() >= 8);
    let mut seen = HashSet::new();
    for c in cases {
        let name = s(c, "name");
        let r = record_of(c);
        assert_eq!(hex(&signed_message(&r)), s(c, "v1_signed_hex"), "{name}");
        let bytes = hex(&takeover_signed_message(&r));
        assert_eq!(bytes, s(c, "signed_hex"), "{name}");
        assert!(seen.insert(bytes), "two cases sign the same bytes: {name}");
        // The takeover fields never change the v1 bytes: an older machine follows the record as before.
        let v1_only = HubRecord {
            takeover_members: Vec::new(),
            auto_takeover_until_ms: 0,
            takeover_hub_node_id: String::new(),
            ..r.clone()
        };
        assert_eq!(signed_message(&v1_only), signed_message(&r), "{name}");
        // The PEM and both signatures are not signed.
        let mut other = r.clone();
        other.ca_cert_pem = "-----BEGIN CERTIFICATE-----".into();
        other.signature = vec![1; 64];
        other.takeover_signature = vec![2; 64];
        assert_eq!(
            takeover_signed_message(&other),
            takeover_signed_message(&r),
            "{name}"
        );
        assert_eq!(s(c, "record_hash").len(), 64, "{name}");
    }
}

#[test]
fn a_vote_request_signs_the_documented_bytes() {
    let doc = vectors("takeover-vote-request-v1.json");
    let cases = doc["cases"].as_array().expect("cases");
    let mut seen = HashSet::new();
    for c in cases {
        let name = s(c, "name");
        let q = TakeoverVoteRequest {
            epoch: n(c, "epoch"),
            candidate_node_id: s(c, "candidate_node_id"),
            record_hash: s(c, "record_hash"),
            // The certificate and the signature are not signed.
            candidate_cert_der: vec![0x30, 0x82],
            signature: vec![1; 64],
        };
        let bytes = hex(&vote_request_signed_message(
            &s(c, "group_id"),
            &nonce_of(c),
            &q,
        ));
        assert_eq!(bytes, s(c, "signed_hex"), "{name}");
        assert!(seen.insert(bytes), "two cases sign the same bytes: {name}");
    }
}

#[test]
fn a_vote_signs_the_documented_bytes_and_only_with_a_whole_nonce() {
    let doc = vectors("takeover-vote-v1.json");
    let cases = doc["cases"].as_array().expect("cases");
    let mut seen = HashSet::new();
    for c in cases {
        let name = s(c, "name");
        let v = TakeoverVote {
            epoch: n(c, "epoch"),
            candidate_node_id: s(c, "candidate_node_id"),
            voter_node_id: s(c, "voter_node_id"),
            granted: c["granted"].as_bool().expect("granted"),
            refusal: s(c, "refusal"),
            nonce: nonce_of(c).to_vec(),
            voter_cert_der: vec![0x30, 0x82],
            signature: vec![1; 64],
        };
        let bytes =
            hex(&vote_signed_message(&s(c, "group_id"), &s(c, "record_hash"), &v).expect("signed"));
        assert_eq!(bytes, s(c, "signed_hex"), "{name}");
        assert!(seen.insert(bytes), "two cases sign the same bytes: {name}");
        for len in [0, NONCE_LEN - 1, NONCE_LEN + 1] {
            let short = TakeoverVote {
                nonce: vec![7; len],
                ..v.clone()
            };
            assert_eq!(
                vote_signed_message(&s(c, "group_id"), &s(c, "record_hash"), &short),
                None,
                "{name}: a nonce of {len} bytes"
            );
        }
    }
}

#[test]
fn the_vote_datagrams_frame_as_documented() {
    let doc = vectors("takeover-vote-request-v1.json");
    let d = &doc["datagram"];
    let nonce = nonce_of(d);
    let body = unhex(&s(d, "body_hex"));
    let tag: [u8; TAG_LEN] = unhex(&s(d, "tag_hex")).try_into().expect("32 bytes");

    // The tag covers the prefix, the nonce, the length and the body.
    let len = u16::try_from(body.len()).expect("short").to_be_bytes();
    assert_eq!(
        vote_tag_message(&nonce, &body).expect("fits"),
        [b"AGORA-VOTE1".as_slice(), &nonce, &len, &body].concat()
    );

    let request = vote_request(&nonce, &tag, &body).expect("fits");
    assert_eq!(request.len(), VOTE_REQUEST_LEN);
    assert_eq!(n(d, "request_len"), VOTE_REQUEST_LEN as u64);
    let head = unhex(&s(d, "request_head_hex"));
    assert_eq!(request.get(..head.len()), Some(head.as_slice()));
    assert!(request
        .get(head.len()..)
        .expect("padding")
        .iter()
        .all(|b| *b == 0));

    let (got_nonce, got_tag, got_body) = parse_vote_request(&request).expect("a request");
    assert_eq!(
        (got_nonce, got_tag, got_body),
        (nonce, tag, body.as_slice())
    );
    let q = TakeoverVoteRequest::decode(got_body).expect("the body");
    assert_eq!((q.epoch, q.candidate_node_id.as_str()), (1, "node-gmktec"));
    let first = &vectors("hub-record-takeover-v1.json")["cases"][0];
    assert_eq!(q.record_hash, s(first, "record_hash"));

    // Not a request: another length, an answer, a body length past the end, another prefix.
    assert_eq!(parse_vote_request(&request[..VOTE_REQUEST_LEN - 1]), None);
    let mut longer = request.clone();
    longer.push(0);
    assert_eq!(parse_vote_request(&longer), None);
    let mut past = request.clone();
    let at = 11 + NONCE_LEN + TAG_LEN;
    past[at..at + 2].copy_from_slice(&u16::MAX.to_be_bytes());
    assert_eq!(parse_vote_request(&past), None);
    let mut find = request.clone();
    find[..11].copy_from_slice(b"AGORA-FIND1");
    assert_eq!(parse_vote_request(&find), None);

    // The answer.
    let answer_body = unhex(&s(d, "answer_body_hex"));
    let answer = vote_answer(&answer_body).expect("fits");
    assert_eq!(hex(&answer), s(d, "answer_hex"));
    assert_eq!(parse_vote_answer(&answer), Some(answer_body.as_slice()));
    let v = TakeoverVote::decode(answer_body.as_slice()).expect("the body");
    assert!(v.granted);
    let mut padded = answer.clone();
    padded.extend_from_slice(&[0; 4]);
    assert_eq!(parse_vote_answer(&padded), None, "the length is the rest");
    let mut as_answer = answer.clone();
    as_answer.resize(VOTE_REQUEST_LEN, 0);
    assert_eq!(
        parse_vote_request(&as_answer),
        None,
        "an answer is never a request"
    );
    assert_eq!(
        parse_vote_answer(&request),
        None,
        "a request is never an answer"
    );

    // Bodies that would not fit are refused: the request is padded to 1200 bytes and the answer is never larger.
    let big = vec![0; VOTE_REQUEST_MAX_BODY + 1];
    assert_eq!(vote_tag_message(&nonce, &big), None);
    assert_eq!(vote_request(&nonce, &tag, &big), None);
    let fits = vec![0; VOTE_REQUEST_MAX_BODY];
    assert_eq!(
        vote_request(&nonce, &tag, &fits).map(|r| r.len()),
        Some(VOTE_REQUEST_LEN)
    );
    assert_eq!(vote_answer(&vec![0; VOTE_ANSWER_MAX_BODY + 1]), None);
    assert_eq!(
        vote_answer(&vec![0; VOTE_ANSWER_MAX_BODY]).map(|a| a.len()),
        Some(VOTE_REQUEST_LEN)
    );
}

fn dir() -> PathBuf {
    repo("schema/fixtures/auto-takeover")
}

fn typed_reencode(message: &str, bin: &[u8]) -> Vec<u8> {
    fn re<M: Message + Default>(bin: &[u8]) -> Vec<u8> {
        M::decode(bin).expect("typed decode").encode_to_vec()
    }
    match message {
        "agora.v1.HubRecord" => re::<HubRecord>(bin),
        "agora.v1.TakeoverVoteRequest" => re::<TakeoverVoteRequest>(bin),
        "agora.v1.TakeoverVote" => re::<TakeoverVote>(bin),
        other => panic!("no typed decoder for {other}"),
    }
}

#[test]
fn the_case_fixtures_round_trip_and_decode_in_the_typed_message() {
    let pool = DescriptorPool::decode(agora_protocol::FILE_DESCRIPTOR_SET).expect("descriptor set");
    let write = std::env::var_os("AGORA_WRITE_FIXTURES").is_some();
    let mut seen = 0;
    for entry in std::fs::read_dir(dir()).expect("read dir") {
        let path = entry.expect("entry").path();
        let file = path
            .file_name()
            .expect("name")
            .to_string_lossy()
            .into_owned();
        if !file.starts_with("agora.v1.") || !file.ends_with(".json") {
            continue;
        }
        seen += 1;
        let message = file.split('.').take(3).collect::<Vec<_>>().join(".");
        let desc = pool.get_message_by_name(&message).expect("message");
        let json = std::fs::read_to_string(&path).expect("read json");
        let mut de = serde_json::Deserializer::from_str(&json);
        let from_json = DynamicMessage::deserialize(desc.clone(), &mut de).expect("parse json");
        let bin_path = path.with_extension("bin");
        if write && !bin_path.exists() {
            std::fs::write(&bin_path, from_json.encode_to_vec()).expect("write bin");
        }
        let bin = std::fs::read(&bin_path).expect("read bin (run with AGORA_WRITE_FIXTURES=1)");
        assert_eq!(
            from_json.encode_to_vec(),
            bin,
            "{path:?}: JSON differs from binary"
        );
        let decoded = DynamicMessage::decode(desc.clone(), bin.as_slice()).expect("decode bin");
        assert_eq!(decoded.encode_to_vec(), bin, "{path:?}: re-encode differs");
        assert_eq!(
            typed_reencode(&message, &bin),
            bin,
            "{path:?}: typed re-encode differs"
        );
    }
    assert_eq!(seen, 4, "one fixture per case");
}

fn bin(path: &str) -> Vec<u8> {
    std::fs::read(repo(path)).expect("read bin")
}

#[test]
fn the_takeover_fields_are_additive() {
    // Records published before the fields decode with the takeover part empty: automatic takeover is off.
    for path in [
        "schema/fixtures/v1/agora.v1.HubRecord.bin",
        "schema/fixtures/hub-takeover/agora.v1.Hello.record.bin",
    ] {
        let b = bin(path);
        let r = if path.contains("Hello") {
            agora_protocol::v1::Hello::decode(b.as_slice())
                .expect("hello")
                .hub_record
                .expect("a record")
        } else {
            HubRecord::decode(b.as_slice()).expect("record")
        };
        assert!(r.takeover_members.is_empty(), "{path}");
        assert_eq!(r.auto_takeover_until_ms, 0, "{path}");
        assert!(r.takeover_signature.is_empty(), "{path}");
        assert!(r.takeover_hub_node_id.is_empty(), "{path}");
    }

    // The new case: the v1 part is the vectors' first record, and its takeover part signs the vectors' bytes.
    let r = HubRecord::decode(
        bin("schema/fixtures/auto-takeover/agora.v1.HubRecord.takeover.bin").as_slice(),
    )
    .expect("record");
    let first = &vectors("hub-record-takeover-v1.json")["cases"][0];
    assert_eq!(hex(&takeover_signed_message(&r)), s(first, "signed_hex"));
    assert_eq!(r.takeover_members.len(), 3);
    assert!(r.takeover_members[0].candidate && !r.takeover_members[2].candidate);
    assert_eq!(r.takeover_hub_node_id, "node-blackview");

    // Stripping the takeover part leaves a record an older machine reads and checks the same.
    let v1_only = HubRecord {
        takeover_members: Vec::new(),
        auto_takeover_until_ms: 0,
        takeover_signature: Vec::new(),
        takeover_hub_node_id: String::new(),
        ..r.clone()
    };
    assert_eq!(signed_message(&v1_only), signed_message(&r));

    let refused = TakeoverVote::decode(
        bin("schema/fixtures/auto-takeover/agora.v1.TakeoverVote.refused.bin").as_slice(),
    )
    .expect("vote");
    assert!(!refused.granted);
    assert_eq!(refused.refusal, "hub_heard");
}

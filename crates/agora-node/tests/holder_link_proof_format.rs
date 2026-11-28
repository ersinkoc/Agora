//! Golden fixtures of the holder link's proof of possession (ADR-0137, link version 3, `docs/specs/holder-link.md`). As for the first
//! fixtures (`holder_link_format.rs`): a fixture is the hex of one frame's payload, a published one is never edited, only added. Set
//! `AGORA_NEW_FIXTURES=1` to write the files that are missing (it never overwrites one).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agora_node::holder_link::{
    holder_proof, proof_matches, Reply, Request, LINK_VERSION_PROOF, PROOF_KEY_LEN,
};

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/holder-link")
        .join(format!("{name}.hex"))
}

fn hex(bytes: &[u8]) -> String {
    let mut s: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    s.push('\n');
    s
}

fn unhex(text: &str) -> Vec<u8> {
    let t: Vec<char> = text.trim().chars().collect();
    t.chunks(2)
        .map(|c| u8::from_str_radix(&c.iter().collect::<String>(), 16).expect("hex"))
        .collect()
}

fn stored(name: &str, now: &[u8]) -> Vec<u8> {
    let path = fixture(name);
    if !path.exists() && std::env::var_os("AGORA_NEW_FIXTURES").is_some() {
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        std::fs::write(&path, hex(now)).expect("write fixture");
    }
    unhex(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("fixture {name}: {e}")))
}

/// Fixed bytes, so the fixtures stay the same: a key and a nonce of 32 bytes each.
fn key() -> [u8; PROOF_KEY_LEN] {
    std::array::from_fn(|i| i as u8)
}

fn nonce() -> [u8; PROOF_KEY_LEN] {
    std::array::from_fn(|i| 0xa0 + i as u8)
}

#[test]
fn the_challenge_and_the_proof_keep_their_published_form() {
    let challenge = Request::Challenge { nonce: nonce() };
    let now = challenge.encode();
    assert_eq!(stored("challenge", &now), now, "challenge");
    assert_eq!(Request::decode(&now).unwrap(), challenge);

    let proof = holder_proof(&key(), &nonce(), 4242, 133_000_000_000_000_000);
    let answer = Reply::HelloOkProof {
        version: LINK_VERSION_PROOF,
        holder_pid: 4242,
        holder_start: 133_000_000_000_000_000,
        proof,
    };
    let now = answer.encode();
    assert_eq!(stored("hello-ok-proof", &now), now, "hello-ok-proof");
    assert_eq!(Reply::decode(&now).unwrap(), answer);
}

#[test]
fn a_proof_holds_only_for_its_key_nonce_pid_and_start() {
    let (k, n) = (key(), nonce());
    let p = holder_proof(&k, &n, 4242, 77);
    assert!(proof_matches(&k, &n, 4242, 77, &p));
    let mut other_key = k;
    other_key[0] ^= 1;
    let mut other_nonce = n;
    other_nonce[31] ^= 1;
    let mut other_proof = p;
    other_proof[5] ^= 1;
    assert!(!proof_matches(&other_key, &n, 4242, 77, &p), "another key");
    assert!(
        !proof_matches(&k, &other_nonce, 4242, 77, &p),
        "another nonce"
    );
    assert!(!proof_matches(&k, &n, 4243, 77, &p), "another pid");
    assert!(!proof_matches(&k, &n, 4242, 78, &p), "another start");
    assert!(
        !proof_matches(&k, &n, 4242, 77, &other_proof),
        "another proof"
    );
}

#[test]
fn a_challenge_or_a_proof_of_the_wrong_length_is_malformed() {
    let mut short = Request::Challenge { nonce: nonce() }.encode();
    short.pop();
    assert!(Request::decode(&short).is_err());
    let mut long = Request::Challenge { nonce: nonce() }.encode();
    long.push(0);
    assert!(Request::decode(&long).is_err());
    let mut short = Reply::HelloOkProof {
        version: LINK_VERSION_PROOF,
        holder_pid: 1,
        holder_start: 2,
        proof: [0; PROOF_KEY_LEN],
    }
    .encode();
    short.pop();
    assert!(Reply::decode(&short).is_err());
}

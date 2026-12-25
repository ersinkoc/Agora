//! ADR-0086 Amendment E, the plan's S6a (t-3558): a candidate's round of `AGORA-VOTE1` requests (docs/specs/pairing.md) and its count of
//! the answers. The standby run (`agora hub standby run`) runs a round only when Amendment E lets its machine ask (`may_ask`: listed as
//! a candidate of a part in force, its copy not fenced, its standby silent for 90 s plus 30 s for each candidate before it) and every
//! refusal of the takeover it would then run has been checked, since the votes of an epoch are given once.
//!
//! A round: this machine's own vote first, kept in the same book as the votes it gives others ([`crate::vote_answer::Listener::
//! vote_for_self`]); then one request, signed with its node key, to the LAN as `AGORA-FIND1` reaches it (IPv4 limited and directed
//! broadcast from each interface, the IPv6 group on each interface, a nonce of its own for each socket), each sent once; then the
//! answers for [`ANSWER_WAIT`]. An answer counts only when it echoes a nonce of this round, comes from a listed member whose
//! certificate the record's CA signed and whose serial and key the copy holds (not revoked), verifies with that key, and names this
//! epoch, this candidate and this record hash; one per member. A new round counts from nothing.
//!
//! A member on another network (a VPS, a VPN) is asked too, at the address the hub last saw it replicate from
//! ([`crate::standby_copy::members`]); an address is a hint, and its answer counts by the same rules as any other.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6, UdpSocket};
use std::time::{Duration, Instant};

use agora_core::auto_takeover::{CountedVote, Tally};
use agora_core::ids::NodeId;
use agora_protocol::hub_record::{
    group_key, parse_vote_answer, vote_request, vote_request_signed_message, vote_signed_message,
    vote_tag_message, NONCE_LEN, VOTE_ANSWER_PREFIX, VOTE_PREFIX,
};
use agora_protocol::v1::{TakeoverVote, TakeoverVoteRequest};
use prost::Message;

use crate::vote_answer::{verify_certificate, Facts, Listener};

/// How long a round waits for answers after its requests. Datagrams that are not an answer to one of its nonces are read and dropped
/// without taking a place among the [`MAX_ANSWERS`] it reads.
pub const ANSWER_WAIT: Duration = Duration::from_secs(3);
/// How often a candidate asks again while it may. Longer than the voters' rate window (FIND's 3 per 10 s per source), since a round
/// reaches a voter up to three times from one address (the limited and the directed broadcast, and its own address).
pub const ROUND_EVERY: Duration = Duration::from_secs(11);
/// The most answers a round reads, whatever comes.
const MAX_ANSWERS: usize = 256;

/// Where a round's requests go: from each IPv4 address of this machine to its targets (`(source, targets)`, as the join's search
/// makes them), and to the IPv6 group on each interface (`(index, link-local source)`), all on `port`.
#[derive(Debug, Clone, Default)]
pub struct Targets {
    pub v4: Vec<(Ipv4Addr, Vec<SocketAddr>)>,
    pub v6: Vec<(u32, Ipv6Addr)>,
    pub port: u16,
    /// Where the hub last saw other machines, by their names: only the listed members among them are asked.
    pub direct: Vec<(String, SocketAddr)>,
}

/// The `AGORA-VOTE1` request of this machine (`facts`) for itself at its epoch over `nonce`, signed with `sign` (its node key) and
/// tagged under the group key; `None` when it cannot be made (a group id that is not one, a key that does not sign, a body too large).
pub fn request(
    facts: &Facts,
    nonce: &[u8; NONCE_LEN],
    sign: &dyn Fn(&[u8]) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let mut q = TakeoverVoteRequest {
        epoch: facts.epoch,
        candidate_node_id: facts.node_id.clone(),
        record_hash: facts.record_hash.clone(),
        candidate_cert_der: facts.cert_der.clone(),
        signature: Vec::new(),
    };
    q.signature = sign(&vote_request_signed_message(&facts.group_id, nonce, &q))?;
    let body = q.encode_to_vec();
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &group_key(&facts.group_id)?);
    let tag = ring::hmac::sign(&key, &vote_tag_message(nonce, &body)?);
    vote_request(nonce, tag.as_ref().try_into().ok()?, &body)
}

/// What an answer says once checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub vote: CountedVote,
    /// The refusal's code (empty for a granted vote).
    pub refusal: String,
}

/// Reads one answer for this round: `nonces` are the round's, `enrolled(serial, node, key_hash)` whether the copy holds that
/// machine's active enrollment. `None` for anything that does not count: not an answer, another nonce, epoch, candidate or record,
/// a certificate the record's CA did not sign for the voter it names, a machine the copy does not hold, a signature that does not
/// verify. Whether the voter is listed is the tally's to say.
pub fn read_answer(
    datagram: &[u8],
    facts: &Facts,
    nonces: &[[u8; NONCE_LEN]],
    enrolled: &dyn Fn(&str, &str, &[u8; 32]) -> bool,
    now_ms: u64,
) -> Option<Heard> {
    let vote = TakeoverVote::decode(parse_vote_answer(datagram)?).ok()?;
    if !nonces.iter().any(|n| n.as_slice() == vote.nonce.as_slice())
        || vote.epoch != facts.epoch
        || vote.candidate_node_id != facts.node_id
        || vote.voter_node_id == facts.node_id
    {
        return None;
    }
    let now_secs = i64::try_from(now_ms / 1000).unwrap_or(i64::MAX);
    let voter = verify_certificate(&vote.voter_cert_der, &facts.ca_pem, now_secs)
        .filter(|c| c.node_id == vote.voter_node_id)?;
    if !enrolled(&voter.serial_hex, &voter.node_id, &voter.key_hash) {
        return None;
    }
    let signed = vote_signed_message(&facts.group_id, &facts.record_hash, &vote)?;
    ring::signature::UnparsedPublicKey::new(
        &ring::signature::ECDSA_P256_SHA256_FIXED,
        &voter.public_key,
    )
    .verify(&signed, &vote.signature)
    .ok()?;
    Some(Heard {
        vote: CountedVote {
            epoch: vote.epoch,
            candidate: NodeId::new(&vote.candidate_node_id),
            voter: NodeId::new(&vote.voter_node_id),
            granted: vote.granted,
        },
        refusal: vote.refusal,
    })
}

/// The nonce a round sends on its `i`-th socket: SHA-256 of the round's random nonce and `i`, cut to 16 bytes, so a voter reached
/// on two links answers on each (a voter answers a nonce once); never beginning with `A`, the answer prefix's last byte.
fn nonce_on(nonce: [u8; NONCE_LEN], i: usize) -> [u8; NONCE_LEN] {
    let d = ring::digest::digest(
        &ring::digest::SHA256,
        &[
            nonce.as_slice(),
            &u64::try_from(i).unwrap_or(u64::MAX).to_be_bytes(),
        ]
        .concat(),
    );
    let mut out = [0u8; NONCE_LEN];
    out.copy_from_slice(&d.as_ref()[..NONCE_LEN]);
    // A request is `AGORA-VOTE1` and then the nonce, and an answer begins `AGORA-VOTE1A`: a nonce that began with that byte would make
    // the request read as an answer, which every voter (S5a's `parse_vote_request`) leaves without one, so it becomes another byte.
    let answer_byte = VOTE_ANSWER_PREFIX.get(VOTE_PREFIX.len()).copied();
    if Some(out[0]) == answer_byte {
        out[0] ^= 0x80;
    }
    out
}

/// Whether `datagram` is a vote answer that echoes one of `nonces` (its other checks are [`read_answer`]'s).
fn echoes(datagram: &[u8], nonces: &[[u8; NONCE_LEN]]) -> bool {
    parse_vote_answer(datagram)
        .and_then(|body| TakeoverVote::decode(body).ok())
        .is_some_and(|v| nonces.iter().any(|n| n.as_slice() == v.nonce.as_slice()))
}

/// The sockets of a round, each with where it sends.
fn sockets(targets: &Targets, facts: &Facts) -> Vec<(UdpSocket, Vec<SocketAddr>)> {
    let mut out = Vec::new();
    for (ip, to) in &targets.v4 {
        let Ok(s) = UdpSocket::bind(SocketAddr::from((*ip, 0))) else {
            continue;
        };
        if s.set_broadcast(true).is_ok() && s.set_nonblocking(true).is_ok() {
            out.push((s, to.clone()));
        }
    }
    for (index, ll) in &targets.v6 {
        let Ok(s) = UdpSocket::bind(SocketAddr::V6(SocketAddrV6::new(*ll, 0, 0, *index))) else {
            continue;
        };
        if s.set_nonblocking(true).is_ok() {
            let to = SocketAddrV6::new(crate::discovery::GROUP6, targets.port, 0, *index);
            out.push((s, vec![SocketAddr::V6(to)]));
        }
    }
    // One socket of each family, from whichever address the system routes by.
    let any = [
        IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    ];
    for from in any {
        let listed = |node: &str| node != facts.node_id && facts.part.is_member(&NodeId::new(node));
        let to: Vec<SocketAddr> = targets
            .direct
            .iter()
            .filter(|(node, at)| at.is_ipv4() == from.is_ipv4() && listed(node))
            .map(|(_, at)| *at)
            .collect();
        if to.is_empty() {
            continue;
        }
        if let Ok(s) = UdpSocket::bind(SocketAddr::from((from, 0))) {
            if s.set_nonblocking(true).is_ok() {
                out.push((s, to));
            }
        }
    }
    out
}

/// One round's sends and the answers that came within `wait`, with the nonces it sent.
fn ask(
    targets: &Targets,
    facts: &Facts,
    sign: &dyn Fn(&[u8]) -> Option<Vec<u8>>,
    wait: Duration,
) -> (Vec<[u8; NONCE_LEN]>, Vec<Vec<u8>>) {
    let mut seed = [0u8; NONCE_LEN];
    if getrandom::getrandom(&mut seed).is_err() {
        return (Vec::new(), Vec::new());
    }
    let mut nonces = Vec::new();
    let mut open = Vec::new();
    for (i, (s, to)) in sockets(targets, facts).into_iter().enumerate() {
        let nonce = nonce_on(seed, i);
        let Some(q) = request(facts, &nonce, sign) else {
            continue;
        };
        for t in &to {
            let _ = s.send_to(&q, t);
        }
        nonces.push(nonce);
        open.push(s);
    }
    let start = Instant::now();
    let mut answers = Vec::new();
    let mut buf = [0u8; 2048];
    while !open.is_empty() && start.elapsed() < wait && answers.len() < MAX_ANSWERS {
        let mut got = false;
        for s in &open {
            if let Ok((n, _)) = s.recv_from(&mut buf) {
                got = true;
                // Only an answer that echoes one of this round's nonces takes a place: what else the LAN sends cannot fill the round.
                if echoes(&buf[..n], &nonces) {
                    answers.push(buf[..n].to_vec());
                }
            }
        }
        if !got {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    (nonces, answers)
}

/// What a round came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    pub epoch: u64,
    /// Granted votes counted, this machine's own included, and how many make a majority.
    pub granted: usize,
    pub needed: usize,
    /// The members whose votes counted.
    pub voters: Vec<String>,
    /// The members that refused, with their codes.
    pub refused: Vec<(String, String)>,
}

impl Round {
    pub fn reached(&self) -> bool {
        self.granted >= self.needed
    }
}

/// Why a round was not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotRun {
    /// This machine is not listed in a takeover part in force, or not as a candidate.
    NotCandidate,
    /// Its own vote is not for itself at this epoch (it voted for another candidate, it hears the hub, or its book cannot be kept).
    OwnVote,
}

/// One round for this machine as the candidate, on the facts `listener` keeps: its own vote, the requests to `targets`, and the count
/// of the answers within `wait`. The caller checked first that it may ask and could take over.
pub fn round(
    listener: &Listener,
    targets: &Targets,
    enrolled: &dyn Fn(&str, &str, &[u8; 32]) -> bool,
    sign: &dyn Fn(&[u8]) -> Option<Vec<u8>>,
    wait: Duration,
) -> Result<Round, NotRun> {
    let facts = listener.facts().ok_or(NotRun::NotCandidate)?;
    let me = NodeId::new(&facts.node_id);
    let mut tally = Tally::new(&facts.part, &me, facts.epoch).ok_or(NotRun::NotCandidate)?;
    if !listener.vote_for_self(&facts) {
        return Err(NotRun::OwnVote);
    }
    tally.add(&CountedVote {
        epoch: facts.epoch,
        candidate: me.clone(),
        voter: me,
        granted: true,
    });
    let (nonces, answers) = ask(targets, &facts, sign, wait);
    let now = crate::server::now_ms();
    let mut refused: Vec<(String, String)> = Vec::new();
    for a in &answers {
        let Some(heard) = read_answer(a, &facts, &nonces, enrolled, now) else {
            continue;
        };
        if !heard.vote.granted
            && facts.part.is_member(&heard.vote.voter)
            && !refused.iter().any(|(v, _)| v == heard.vote.voter.as_str())
        {
            refused.push((heard.vote.voter.as_str().to_string(), heard.refusal.clone()));
        }
        tally.add(&heard.vote);
    }
    Ok(Round {
        epoch: facts.epoch,
        granted: tally.granted(),
        needed: tally.needed(),
        voters: tally.voters().map(|v| v.as_str().to_string()).collect(),
        refused,
    })
}

/// Targets on this machine only (tests, and a drill on one machine): each port on loopback, from one socket.
pub fn loopback(ports: &[u16]) -> Targets {
    Targets {
        v4: vec![(
            Ipv4Addr::LOCALHOST,
            ports
                .iter()
                .map(|p| SocketAddr::from((IpAddr::V4(Ipv4Addr::LOCALHOST), *p)))
                .collect(),
        )],
        v6: Vec::new(),
        port: 0,
        direct: Vec::new(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::vote_answer::Config;
    use agora_core::auto_takeover::{TakeoverMember, TakeoverPart, HUB_SILENCE_MS};
    use ring::signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    const GROUP: &str = "0123456789abcdef0123456789abcdef";
    const HASH: &str = "0b748ee73d2b9c1243c4445830ea15859d5b5b5ce038d8fc1c8cf710aef69a1a";

    struct Machine {
        node: String,
        key: Arc<EcdsaKeyPair>,
        der: Vec<u8>,
        serial: String,
    }

    fn machine(ca: &crate::ca::Ca, node: &str) -> Machine {
        let (key_pem, csr) = crate::ca::new_device_request().unwrap();
        let issued = ca.issue_node(node, &csr).unwrap();
        let der = |p: &str| crate::vote_answer::pem_der(p).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &der(&key_pem),
            &ring::rand::SystemRandom::new(),
        )
        .unwrap();
        Machine {
            node: node.into(),
            key: Arc::new(key),
            der: der(&issued.cert_pem),
            serial: issued.serial_hex,
        }
    }

    fn signer(m: &Machine) -> impl Fn(&[u8]) -> Option<Vec<u8>> + Send + Sync + 'static {
        let key = Arc::clone(&m.key);
        move |bytes: &[u8]| {
            Some(
                key.sign(&ring::rand::SystemRandom::new(), bytes)
                    .ok()?
                    .as_ref()
                    .to_vec(),
            )
        }
    }

    /// mac and gmktec may take over, in that order; white only votes.
    fn part() -> TakeoverPart {
        let m = |n: &str, candidate| TakeoverMember {
            node_id: NodeId::new(n),
            candidate,
        };
        TakeoverPart {
            members: vec![m("mac", true), m("gmktec", true), m("white", false)],
            until_ms: u64::MAX,
            signature_verified: true,
        }
    }

    fn facts(ca_pem: &str, m: &Machine) -> Facts {
        Facts {
            group_id: GROUP.into(),
            ca_pem: ca_pem.into(),
            node_id: m.node.clone(),
            cert_der: m.der.clone(),
            hub: NodeId::new("hub"),
            epoch: 1,
            record_hash: HASH.into(),
            part: part(),
        }
    }

    fn no_log(_: &str) {}

    fn book_write(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::write(path, bytes)
    }

    struct Group {
        dir: std::path::PathBuf,
        ca: crate::ca::Ca,
        machines: Vec<Machine>,
        /// How long each machine's standby has not heard the hub.
        silent: Vec<Arc<AtomicU64>>,
    }

    impl Group {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("agora-vote-ask-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let ca = crate::ca::Ca::generate("hub ca").unwrap();
            let machines = ["mac", "gmktec", "white"]
                .iter()
                .map(|n| machine(&ca, n))
                .collect();
            let silent = (0..3)
                .map(|_| Arc::new(AtomicU64::new(HUB_SILENCE_MS + 60_000)))
                .collect();
            Group {
                dir,
                ca,
                machines,
                silent,
            }
        }

        fn enrolled(&self) -> impl Fn(&str, &str, &[u8; 32]) -> bool + Send + Sync + 'static {
            let serials: Vec<(String, String)> = self
                .machines
                .iter()
                .map(|m| (m.serial.clone(), m.node.clone()))
                .collect();
            move |serial: &str, node: &str, _: &[u8; 32]| {
                serials.iter().any(|(s, n)| s == serial && n == node)
            }
        }

        /// The listener of machine `i`, on a port of its own on loopback, listening.
        fn listener(&self, i: usize) -> Arc<Listener> {
            let (f, silent) = (
                facts(self.ca.cert_pem(), &self.machines[i]),
                Arc::clone(&self.silent[i]),
            );
            let f = Arc::new(f);
            let l = Listener::new(Config {
                port: 0,
                bind: Ipv4Addr::LOCALHOST,
                ipv6: None,
                facts: Box::new(move || {
                    Some(Facts {
                        group_id: f.group_id.clone(),
                        ca_pem: f.ca_pem.clone(),
                        node_id: f.node_id.clone(),
                        cert_der: f.cert_der.clone(),
                        hub: f.hub.clone(),
                        epoch: f.epoch,
                        record_hash: f.record_hash.clone(),
                        part: f.part.clone(),
                    })
                }),
                silent_for_ms: Box::new(move || silent.load(Ordering::SeqCst)),
                enrolled: Box::new(self.enrolled()),
                sign: Box::new(signer(&self.machines[i])),
                book: self.dir.join(format!("votes-{}", self.machines[i].node)),
                write: book_write,
                log: no_log,
            });
            l.sync().unwrap();
            l
        }
    }

    impl Drop for Group {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// t-3558: a member the local network does not reach is asked where the hub last saw it, and its vote counts as any other; a machine
    /// that is no member is never asked, whatever the list says.
    #[test]
    fn a_member_elsewhere_is_asked_where_the_hub_saw_it() {
        let g = Group::new("direct");
        let (mac, gmktec, white) = (g.listener(0), g.listener(1), g.listener(2));
        let at = |l: &Listener| SocketAddr::from((Ipv4Addr::LOCALHOST, l.bound().unwrap().port()));
        let stranger = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        stranger.set_nonblocking(true).unwrap();
        let targets = Targets {
            direct: vec![
                ("gmktec".to_string(), at(&gmktec)),
                ("white".to_string(), at(&white)),
                ("vps".to_string(), stranger.local_addr().unwrap()),
                ("mac".to_string(), stranger.local_addr().unwrap()),
            ],
            ..Targets::default()
        };
        let sign = signer(&g.machines[0]);
        let r = round(&mac, &targets, &g.enrolled(), &sign, ANSWER_WAIT).unwrap();
        assert_eq!(r.voters, vec!["gmktec", "mac", "white"]);
        assert!(r.reached());
        assert!(stranger.recv_from(&mut [0u8; 2048]).is_err());
    }

    /// Over real loopback sockets: mac asks, white and gmktec vote for it, and the count is a majority (of the three members and the
    /// hub: three); each
    /// vote is in its voter's book, mac's own in mac's.
    #[test]
    fn a_candidate_counts_its_own_vote_and_each_members_once() {
        let g = Group::new("majority");
        let (mac, gmktec, white) = (g.listener(0), g.listener(1), g.listener(2));
        let targets = loopback(&[
            gmktec.bound().unwrap().port(),
            white.bound().unwrap().port(),
        ]);
        let r = round(
            &mac,
            &targets,
            &g.enrolled(),
            &signer(&g.machines[0]),
            ANSWER_WAIT,
        )
        .unwrap();
        assert_eq!((r.granted, r.needed, r.epoch), (3, 3, 1));
        assert!(r.reached());
        assert_eq!(r.voters, vec!["gmktec", "mac", "white"]);
        assert!(r.refused.is_empty());
        for n in ["mac", "gmktec", "white"] {
            assert_eq!(
                std::fs::read_to_string(g.dir.join(format!("votes-{n}"))).unwrap(),
                "1 mac\n",
                "{n}"
            );
        }
        // Asked again (a new round): the same votes, counted again from nothing.
        let again = round(
            &mac,
            &targets,
            &g.enrolled(),
            &signer(&g.machines[0]),
            ANSWER_WAIT,
        )
        .unwrap();
        assert_eq!(again.granted, 3);
    }

    /// A request whose nonce begins with the answer prefix's last byte reads as an answer to every voter (`AGORA-VOTE1` + `A…` is
    /// `AGORA-VOTE1A…`), which says nothing to it: a round never sends one, on any socket, or 1 round in 256 would get no vote.
    #[test]
    fn a_rounds_nonce_never_makes_its_request_read_as_an_answer() {
        use crate::vote_answer::{answer, Limits, Member, Outcome, Silent};
        use agora_core::auto_takeover::{VoteBook, VoterView};
        let answer_byte = VOTE_ANSWER_PREFIX[VOTE_PREFIX.len()];
        for seed in 0..4096u32 {
            let mut s = [0u8; NONCE_LEN];
            s[..4].copy_from_slice(&seed.to_be_bytes());
            for i in 0..4 {
                assert_ne!(nonce_on(s, i)[0], answer_byte, "seed {seed}, socket {i}");
            }
        }
        // Why: such a request gets no answer from a voter.
        let g = Group::new("answer-byte");
        let (cand, voter) = (
            facts(g.ca.cert_pem(), &g.machines[0]),
            facts(g.ca.cert_pem(), &g.machines[1]),
        );
        let mut nonce = [7u8; NONCE_LEN];
        nonce[0] = answer_byte;
        let q = request(&cand, &nonce, &signer(&g.machines[0])).unwrap();
        let now = crate::server::now_ms();
        let member = Member {
            group_id: &voter.group_id,
            ca_pem: &voter.ca_pem,
            node_id: &voter.node_id,
            cert_der: &voter.cert_der,
            view: VoterView {
                hub: &voter.hub,
                epoch: voter.epoch,
                record_hash: &voter.record_hash,
                part: Some(&voter.part),
                now_wall_ms: now,
                silent_for_ms: HUB_SILENCE_MS + 60_000,
            },
        };
        let ask = |q: &[u8]| {
            answer(
                q,
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                &member,
                &mut Limits::new(),
                &mut VoteBook::new(),
                &g.enrolled(),
                &mut |_| true,
                &signer(&g.machines[1]),
                now,
            )
        };
        assert_eq!(ask(&q), Outcome::Silent(Silent::NotARequest));
        nonce[0] = !answer_byte;
        let q = request(&cand, &nonce, &signer(&g.machines[0])).unwrap();
        assert!(matches!(ask(&q), Outcome::Answer { .. }));
    }

    /// A member that hears its hub refuses, and the refusal is said, never counted; one member short of a majority is not one.
    #[test]
    fn a_member_that_hears_the_hub_refuses_and_is_not_counted() {
        let g = Group::new("heard");
        g.silent[1].store(1_000, Ordering::SeqCst);
        g.silent[2].store(1_000, Ordering::SeqCst);
        let (mac, gmktec, white) = (g.listener(0), g.listener(1), g.listener(2));
        let targets = loopback(&[
            gmktec.bound().unwrap().port(),
            white.bound().unwrap().port(),
        ]);
        let r = round(
            &mac,
            &targets,
            &g.enrolled(),
            &signer(&g.machines[0]),
            ANSWER_WAIT,
        )
        .unwrap();
        assert_eq!(r.granted, 1);
        assert!(!r.reached());
        let mut refused = r.refused.clone();
        refused.sort();
        assert_eq!(
            refused,
            vec![
                ("gmktec".to_string(), "hub_heard".to_string()),
                ("white".to_string(), "hub_heard".to_string())
            ]
        );
    }

    /// A machine that voted for another candidate at this epoch never asks for itself there; one that is no candidate never asks.
    #[test]
    fn only_a_candidate_whose_own_vote_is_free_asks() {
        let g = Group::new("own");
        let (mac, gmktec, white) = (g.listener(0), g.listener(1), g.listener(2));
        // gmktec asks first (as if mac were away): mac votes for it, then mac's own vote at epoch 1 is spent.
        let targets = loopback(&[mac.bound().unwrap().port()]);
        let r = round(
            &gmktec,
            &targets,
            &g.enrolled(),
            &signer(&g.machines[1]),
            ANSWER_WAIT,
        )
        .unwrap();
        assert_eq!(r.granted, 2);
        assert!(!r.reached(), "two of the three a majority of four needs");
        let back = loopback(&[gmktec.bound().unwrap().port()]);
        assert_eq!(
            round(
                &mac,
                &back,
                &g.enrolled(),
                &signer(&g.machines[0]),
                ANSWER_WAIT
            ),
            Err(NotRun::OwnVote)
        );
        assert_eq!(
            round(
                &white,
                &back,
                &g.enrolled(),
                &signer(&g.machines[2]),
                ANSWER_WAIT
            ),
            Err(NotRun::NotCandidate)
        );
        // A machine whose standby hears the hub does not vote for itself either.
        let g2 = Group::new("own-heard");
        g2.silent[0].store(1_000, Ordering::SeqCst);
        let mac2 = g2.listener(0);
        assert_eq!(
            round(
                &mac2,
                &loopback(&[]),
                &g2.enrolled(),
                &signer(&g2.machines[0]),
                ANSWER_WAIT
            ),
            Err(NotRun::OwnVote)
        );
        assert!(!g2.dir.join("votes-mac").exists());
    }

    /// An answer counts only when it echoes this round's nonce, names this epoch, candidate and record, comes from a machine the CA
    /// signed and the copy holds, and verifies.
    #[test]
    fn an_answer_counts_only_from_a_held_machine_for_this_round() {
        let g = Group::new("read");
        let other_ca = crate::ca::Ca::generate("hub ca").unwrap();
        let mac = facts(g.ca.cert_pem(), &g.machines[0]);
        let nonce = [7u8; NONCE_LEN];
        let answer = |from: &Machine, edit: &dyn Fn(&mut TakeoverVote)| {
            let mut v = TakeoverVote {
                epoch: 1,
                candidate_node_id: "mac".into(),
                voter_node_id: from.node.clone(),
                granted: true,
                refusal: String::new(),
                nonce: nonce.to_vec(),
                voter_cert_der: from.der.clone(),
                signature: Vec::new(),
            };
            edit(&mut v);
            v.signature = signer(from)(&vote_signed_message(GROUP, HASH, &v).unwrap()).unwrap();
            agora_protocol::hub_record::vote_answer(&v.encode_to_vec()).unwrap()
        };
        let read =
            |a: &[u8]| read_answer(a, &mac, &[nonce], &g.enrolled(), crate::server::now_ms());
        let white = &g.machines[2];
        let heard = read(&answer(white, &|_| {})).unwrap();
        assert_eq!(heard.vote.voter, NodeId::new("white"));
        assert!(heard.vote.granted);
        assert!(
            read(&answer(white, &|v| v.nonce = vec![8; NONCE_LEN])).is_none(),
            "another round"
        );
        assert!(
            read(&answer(white, &|v| v.epoch = 2)).is_none(),
            "another epoch"
        );
        assert!(read(&answer(white, &|v| v.candidate_node_id = "gmktec".into())).is_none());
        assert!(
            read(&answer(white, &|v| v.voter_node_id = "gmktec".into())).is_none(),
            "names another"
        );
        assert!(read(&answer(&g.machines[0], &|_| {})).is_none(), "itself");
        let stranger = machine(&other_ca, "white");
        assert!(read(&answer(&stranger, &|_| {})).is_none(), "another CA");
        let unheld = machine(&g.ca, "white");
        assert!(
            read(&answer(&unheld, &|_| {})).is_none(),
            "a serial the copy does not hold"
        );
        let mut forged = answer(white, &|_| {});
        let last = forged.len() - 1;
        forged[last] ^= 1;
        assert!(read(&forged).is_none(), "altered after signing");
        // Signed over another record: it does not verify against this one.
        let mut v =
            TakeoverVote::decode(parse_vote_answer(&answer(white, &|_| {})).unwrap()).unwrap();
        v.signature =
            signer(white)(&vote_signed_message(GROUP, &"ab".repeat(32), &v).unwrap()).unwrap();
        let other_record = agora_protocol::hub_record::vote_answer(&v.encode_to_vec()).unwrap();
        assert!(read(&other_record).is_none(), "another record");
    }

    /// A request this module makes is one a member answers ([`crate::vote_answer::answer`] reads it), with each socket's own nonce.
    #[test]
    fn the_request_is_tagged_signed_and_padded_and_each_socket_has_its_nonce() {
        let g = Group::new("request");
        let mac = facts(g.ca.cert_pem(), &g.machines[0]);
        let q = request(&mac, &[1; NONCE_LEN], &signer(&g.machines[0])).unwrap();
        assert_eq!(q.len(), agora_protocol::hub_record::VOTE_REQUEST_LEN);
        let (nonce, _, body) = agora_protocol::hub_record::parse_vote_request(&q).unwrap();
        assert_eq!(nonce, [1; NONCE_LEN]);
        let asked = TakeoverVoteRequest::decode(body).unwrap();
        assert_eq!((asked.epoch, asked.candidate_node_id.as_str()), (1, "mac"));
        assert_ne!(nonce_on([1; NONCE_LEN], 0), nonce_on([1; NONCE_LEN], 1));
        let mut bad = facts(g.ca.cert_pem(), &g.machines[0]);
        bad.group_id = "not a group".into();
        assert!(request(&bad, &[1; NONCE_LEN], &signer(&g.machines[0])).is_none());
        assert!(request(&mac, &[1; NONCE_LEN], &|_: &[u8]| None).is_none());
    }
}

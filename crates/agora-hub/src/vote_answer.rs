//! ADR-0086 Amendment E, the plan's S5a (t-3558): a member's answer to a candidate's `AGORA-VOTE1` request (docs/specs/pairing.md),
//! one datagram in, one answer or silence out. The standby run (`agora hub standby run`) listens for these while its machine is listed
//! in a takeover part in force, and gives this what it knows: the record its node follows, its own certificate and key, the machines
//! its copy enrolled, its vote book and how long its standby has not heard the hub.
//!
//! In order: the datagram's shape and its tag under the group key (a wrong tag, as anything not a request, gets no answer); the
//! rate limits of FIND (per source and overall); the body; never a request for this machine itself; the candidate's certificate
//! (signed by the record's CA, in its validity, not a CA, its serial and key one the copy holds for that machine, not revoked) and the
//! request's signature with it; a nonce answered before gets nothing; then Amendment E's rules ([`VoteBook::decide`]). A first vote
//! at an epoch is kept (`keep`, durable) before it is signed and sent: a vote that could not be kept is not sent. Refusals are signed
//! votes with their code. An answer larger than the request is not sent.

use std::net::IpAddr;

use agora_core::auto_takeover::{NonceWindow, VoteAnswer, VoteBook, VoteRequest, VoterView};
use agora_core::ids::NodeId;
use agora_protocol::hub_record::{
    group_key, parse_vote_request, vote_answer, vote_request_signed_message, vote_signed_message,
    vote_tag_message,
};
use agora_protocol::v1::{TakeoverVote, TakeoverVoteRequest};
use prost::Message;

/// What this member knows when it answers.
pub struct Member<'a> {
    /// The group of the record its node follows.
    pub group_id: &'a str,
    /// That record's CA (PEM): a candidate's certificate must be one it signed.
    pub ca_pem: &'a str,
    /// This machine, as its node certificate names it.
    pub node_id: &'a str,
    /// This machine's node certificate (DER), sent with each vote.
    pub cert_der: &'a [u8],
    /// Its record and its standby's standing, for [`VoteBook::decide`].
    pub view: VoterView<'a>,
}

/// Why a datagram got no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Silent {
    /// Not an `AGORA-VOTE1` request.
    NotARequest,
    /// Its tag is not one under this group's key.
    Tag,
    /// Past the rate limits.
    Limited,
    /// Its body is not a `TakeoverVoteRequest`.
    Body,
    /// It asks this machine to vote for itself.
    Itself,
    /// Its certificate is not one of this group's CA for the machine it names, in its validity.
    Certificate,
    /// The copy holds no active enrollment with that serial and key for that machine.
    NotEnrolled,
    /// Its signature does not verify.
    Signature,
    /// Its nonce was answered before.
    Replay,
    /// A first vote could not be kept on disk, so it is not given.
    NotKept,
    /// The vote could not be signed.
    Unsigned,
    /// The answer would be larger than the request.
    TooLarge,
}

/// What became of a datagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Silent(Silent),
    /// The answer to send back to the request's source, and what it says.
    Answer {
        datagram: Vec<u8>,
        epoch: u64,
        candidate: String,
        answer: VoteAnswer,
    },
}

/// The rate limits (FIND's) and the nonces answered, kept by the listener across datagrams.
#[derive(Default)]
pub struct Limits {
    replies: crate::discovery::ReplyLimits,
    nonces: NonceWindow,
}

impl Limits {
    pub fn new() -> Self {
        Self::default()
    }
}

/// A candidate's node certificate, checked against the group's CA.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub node_id: String,
    /// Its serial, lowercase hex without separators (as the enrollment table keeps it).
    pub serial_hex: String,
    /// SHA-256 of its public key (as the enrollment table keeps it).
    pub key_hash: [u8; 32],
    /// Its public key, an uncompressed P-256 point.
    pub public_key: Vec<u8>,
}

/// `der` as a node certificate `ca_pem` signed: in its validity at `now_secs`, not a CA, naming a node (its common name). `None` for
/// anything else.
pub fn verify_certificate(der: &[u8], ca_pem: &str, now_secs: i64) -> Option<Candidate> {
    use sha2::{Digest, Sha256};
    let (_, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    let (_, ca) = x509_parser::pem::parse_x509_pem(ca_pem.as_bytes()).ok()?;
    let ca = ca.parse_x509().ok()?;
    cert.verify_signature(Some(ca.public_key())).ok()?;
    let validity = cert.validity();
    if now_secs < validity.not_before.timestamp() || now_secs > validity.not_after.timestamp() {
        return None;
    }
    if cert.is_ca() {
        return None;
    }
    let node_id = cert
        .subject()
        .iter_common_name()
        .next()?
        .as_str()
        .ok()?
        .to_string();
    let public_key = cert.public_key().subject_public_key.data.to_vec();
    Some(Candidate {
        node_id,
        serial_hex: cert.raw_serial_as_string().replace(':', ""),
        key_hash: Sha256::digest(&public_key).into(),
        public_key,
    })
}

/// How this member answers `datagram` from `source` at `now_ms` (wall). `enrolled(serial, node, key_hash)`: whether the copy holds
/// that machine's active enrollment with that serial and key. `keep(book)`: the book written durably, before a first vote leaves.
/// `sign(bytes)`: this machine's node key's ES256 signature (64 bytes).
#[allow(clippy::too_many_arguments)]
pub fn answer(
    datagram: &[u8],
    source: IpAddr,
    member: &Member<'_>,
    limits: &mut Limits,
    book: &mut VoteBook,
    enrolled: &dyn Fn(&str, &str, &[u8; 32]) -> bool,
    keep: &mut dyn FnMut(&VoteBook) -> bool,
    sign: &dyn Fn(&[u8]) -> Option<Vec<u8>>,
    now_ms: u64,
) -> Outcome {
    let silent = Outcome::Silent;
    let Some((nonce, tag, body)) = parse_vote_request(datagram) else {
        return silent(Silent::NotARequest);
    };
    let tagged = group_key(member.group_id).zip(vote_tag_message(&nonce, body));
    let Some((key, message)) = tagged else {
        return silent(Silent::Tag);
    };
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &key);
    if ring::hmac::verify(&key, &message, &tag).is_err() {
        return silent(Silent::Tag);
    }
    if !limits.replies.allow(source, now_ms) {
        return silent(Silent::Limited);
    }
    let Ok(request) = TakeoverVoteRequest::decode(body) else {
        return silent(Silent::Body);
    };
    if request.candidate_node_id == member.node_id {
        return silent(Silent::Itself);
    }
    let now_secs = i64::try_from(now_ms / 1000).unwrap_or(i64::MAX);
    let candidate = verify_certificate(&request.candidate_cert_der, member.ca_pem, now_secs)
        .filter(|c| c.node_id == request.candidate_node_id);
    let Some(candidate) = candidate else {
        return silent(Silent::Certificate);
    };
    if !enrolled(
        &candidate.serial_hex,
        &candidate.node_id,
        &candidate.key_hash,
    ) {
        return silent(Silent::NotEnrolled);
    }
    let signed = vote_request_signed_message(member.group_id, &nonce, &request);
    let verifies = ring::signature::UnparsedPublicKey::new(
        &ring::signature::ECDSA_P256_SHA256_FIXED,
        &candidate.public_key,
    )
    .verify(&signed, &request.signature)
    .is_ok();
    if !verifies {
        return silent(Silent::Signature);
    }
    if !limits.nonces.first_time(nonce) {
        return silent(Silent::Replay);
    }
    let asked = VoteRequest {
        epoch: request.epoch,
        candidate: NodeId::new(&request.candidate_node_id),
        record_hash: request.record_hash.clone(),
    };
    let decided = book.decide(&member.view, &asked);
    if decided == VoteAnswer::Grant {
        let next = book.with_vote(asked.epoch, &asked.candidate);
        if !keep(&next) {
            return silent(Silent::NotKept);
        }
        *book = next;
    }
    let mut vote = TakeoverVote {
        epoch: request.epoch,
        candidate_node_id: request.candidate_node_id.clone(),
        voter_node_id: member.node_id.to_string(),
        granted: matches!(decided, VoteAnswer::Grant | VoteAnswer::Regrant),
        refusal: match decided {
            VoteAnswer::Refuse(r) => r.code().to_string(),
            _ => String::new(),
        },
        nonce: nonce.to_vec(),
        voter_cert_der: member.cert_der.to_vec(),
        signature: Vec::new(),
    };
    let Some(signature) = vote_signed_message(member.group_id, &request.record_hash, &vote)
        .and_then(|bytes| sign(&bytes))
    else {
        return silent(Silent::Unsigned);
    };
    vote.signature = signature;
    let Some(datagram) = vote_answer(&vote.encode_to_vec()) else {
        return silent(Silent::TooLarge);
    };
    Outcome::Answer {
        datagram,
        epoch: request.epoch,
        candidate: request.candidate_node_id,
        answer: decided,
    }
}

/// The bytes of the first PEM block of `pem` (a node's certificate or its PKCS#8 key).
pub fn pem_der(pem: &str) -> Option<Vec<u8>> {
    x509_parser::pem::parse_x509_pem(pem.as_bytes())
        .ok()
        .map(|(_, p)| p.contents)
}

/// Whether the standby copy at `copy_db` holds `node`'s enrollment with `serial` and `key_hash`, not revoked (as the hub's
/// [`crate::enroll::Enrollment::is_active_with_key`] checks a previous CA's certificate). Read-only; any error is `false`.
pub fn copy_holds(
    copy_db: &std::path::Path,
    serial: &str,
    node: &str,
    key_hash: &[u8; 32],
) -> bool {
    let Ok(conn) = crate::store::open_reader(copy_db) else {
        return false;
    };
    let row = conn.query_row(
        "SELECT revoked_ms, csr_key_hash FROM devices WHERE serial = ?1 AND node_id = ?2",
        [serial, node],
        |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<Vec<u8>>>(1)?)),
    );
    matches!(row, Ok((None, Some(k))) if k.as_slice() == key_hash.as_slice())
}

/// The vote book as a file: one `<epoch> <candidate>` line per vote, oldest first.
pub fn render_book(book: &VoteBook) -> String {
    book.votes()
        .map(|(epoch, node)| format!("{epoch} {}\n", node.as_str()))
        .collect()
}

/// [`render_book`] read back; `None` when any line that is not empty is not one, so a damaged book is never read as one that forgot a
/// vote (the listener then stays closed: it must not vote twice at an epoch).
pub fn parse_book(text: &str) -> Option<VoteBook> {
    let mut votes = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let (epoch, node) = line.split_once(' ')?;
        let node = node.trim();
        if node.is_empty() || node.len() > 128 || !node.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        votes.push((epoch.parse::<u64>().ok()?, NodeId::new(node)));
    }
    Some(VoteBook::from_votes(votes))
}

/// The refused-vote log is said at most once a minute per source (agent-224's S5 answer), so a noisy candidate cannot fill the log.
#[derive(Default)]
pub struct LogLimit {
    last: std::collections::HashMap<IpAddr, u64>,
}

/// How often a source's refusals are logged.
pub const LOG_EVERY_MS: u64 = 60_000;
/// The most sources remembered (the oldest is forgotten past it).
const LOG_SOURCES: usize = 256;

impl LogLimit {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether a refusal for `source` at `now_ms` is logged; counted when so.
    pub fn allow(&mut self, source: IpAddr, now_ms: u64) -> bool {
        if self
            .last
            .get(&source)
            .is_some_and(|at| now_ms.saturating_sub(*at) < LOG_EVERY_MS)
        {
            return false;
        }
        if self.last.len() >= LOG_SOURCES && !self.last.contains_key(&source) {
            if let Some(oldest) = self.last.iter().min_by_key(|(_, at)| **at).map(|(s, _)| *s) {
                self.last.remove(&oldest);
            }
        }
        self.last.insert(source, now_ms);
        true
    }
}

/// What the listener needs to know now, read again at each [`Listener::sync`]: `None` while this machine is not listed in a takeover
/// part in force (the socket is then closed).
pub struct Facts {
    pub group_id: String,
    pub ca_pem: String,
    pub node_id: String,
    pub cert_der: Vec<u8>,
    /// The hub of the record its node follows, and that record's epoch and takeover hash.
    pub hub: NodeId,
    pub epoch: u64,
    pub record_hash: String,
    pub part: agora_core::auto_takeover::TakeoverPart,
}

/// Whether the copy holds an enrollment active: serial, node, key hash.
pub type Enrolled = dyn Fn(&str, &str, &[u8; 32]) -> bool + Send + Sync;
/// This machine's node key's ES256 signature of the bytes given.
pub type Sign = dyn Fn(&[u8]) -> Option<Vec<u8>> + Send + Sync;

/// What the program that runs the standby gives the listener.
pub struct Config {
    /// The port (7446) and the IPv4 address it binds (any).
    pub port: u16,
    pub bind: std::net::Ipv4Addr,
    /// IPv6 too, as discovery's responder gets it.
    pub ipv6: Option<crate::discovery::Ipv6>,
    pub facts: Box<dyn Fn() -> Option<Facts> + Send + Sync>,
    /// How long its own standby has not heard the hub (monotonic ms).
    pub silent_for_ms: Box<dyn Fn() -> u64 + Send + Sync>,
    /// Whether its copy holds this enrollment active: serial, node, key hash.
    pub enrolled: Box<Enrolled>,
    /// This machine's node key's ES256 signature.
    pub sign: Box<Sign>,
    /// The vote book's file; written with `write` (durably) before a first vote leaves.
    pub book: std::path::PathBuf,
    pub write: fn(&std::path::Path, &[u8]) -> std::io::Result<()>,
    /// A log line for a vote given or refused (refusals at most once a minute per source).
    pub log: fn(&str),
}

struct State {
    limits: Limits,
    book: VoteBook,
    logged: LogLimit,
}

struct Running {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    threads: Vec<std::thread::JoinHandle<()>>,
    local: std::net::SocketAddr,
    /// Where each of the threads' sockets is bound.
    sockets: Vec<std::net::SocketAddr>,
}

/// The member's listener: a socket on 7446 (and IPv6's, with the group joined) exactly while [`Config::facts`] says this machine is
/// listed in a takeover part in force, answering with [`answer`].
pub struct Listener {
    cfg: Config,
    /// The facts as the last [`Self::sync`] read them: a datagram never reads files or checks the record's signatures.
    facts: std::sync::Mutex<Option<std::sync::Arc<Facts>>>,
    state: std::sync::Mutex<Option<State>>,
    running: std::sync::Mutex<Option<Running>>,
}

impl Listener {
    pub fn new(cfg: Config) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self {
            cfg,
            facts: std::sync::Mutex::new(None),
            state: std::sync::Mutex::new(None),
            running: std::sync::Mutex::new(None),
        })
    }

    /// Where the IPv4 socket is bound while it listens.
    pub fn bound(&self) -> Option<std::net::SocketAddr> {
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|r| r.local)
    }

    /// Opens or closes the sockets as the facts say now, and keeps those facts for the datagrams until the next call (the caller calls
    /// it every few seconds). The vote book is read when they open: a book that exists but cannot be read keeps them closed (a vote
    /// given before must never be forgotten). An error to bind is returned for the caller to say once.
    pub fn sync(self: &std::sync::Arc<Self>) -> std::io::Result<()> {
        use std::sync::atomic::AtomicBool;
        let facts = (self.cfg.facts)().filter(|f| {
            f.part.is_member(&NodeId::new(&f.node_id))
                && f.part.in_force(&f.hub, crate::server::now_ms())
        });
        let listed = facts.is_some();
        *self
            .facts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = facts.map(std::sync::Arc::new);
        let mut running = self
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !listed {
            if let Some(r) = running.take() {
                crate::discovery::end_answerers(&r.stop, &r.sockets, r.threads);
            }
            return Ok(());
        }
        if running.is_some() {
            return Ok(());
        }
        let book = match std::fs::read_to_string(&self.cfg.book) {
            Ok(text) => parse_book(&text)
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "vote book"))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => VoteBook::new(),
            Err(e) => return Err(e),
        };
        // The book as the file holds it now. The limits, the nonces answered and the log's limit are kept across a close and a reopen.
        {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match state.as_mut() {
                Some(s) => s.book = book,
                None => {
                    *state = Some(State {
                        limits: Limits::new(),
                        book,
                        logged: LogLimit::new(),
                    });
                }
            }
        }
        let socket = std::net::UdpSocket::bind((self.cfg.bind, self.cfg.port))?;
        socket.set_read_timeout(Some(crate::discovery::ANSWER_WAIT))?;
        let local = socket.local_addr()?;
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        let (me, flag) = (std::sync::Arc::clone(self), std::sync::Arc::clone(&stop));
        threads.push(std::thread::spawn(move || me.serve(&socket, &flag)));
        let mut sockets = vec![local];
        if let Some(v6) = &self.cfg.ipv6 {
            if let Ok(socket6) = (v6.bind)(local.port()) {
                let joined = (v6.interfaces)()
                    .into_iter()
                    .filter(|i| {
                        socket6
                            .join_multicast_v6(&crate::discovery::GROUP6, *i)
                            .is_ok()
                    })
                    .count();
                if joined > 0
                    && socket6
                        .set_read_timeout(Some(crate::discovery::ANSWER_WAIT))
                        .is_ok()
                {
                    sockets.extend(socket6.local_addr());
                    let (me, flag) = (std::sync::Arc::clone(self), std::sync::Arc::clone(&stop));
                    threads.push(std::thread::spawn(move || me.serve(&socket6, &flag)));
                }
            }
        }
        *running = Some(Running {
            stop,
            threads,
            local,
            sockets,
        });
        Ok(())
    }

    fn serve(&self, socket: &std::net::UdpSocket, stop: &std::sync::atomic::AtomicBool) {
        let mut buf = vec![0u8; crate::discovery::ANY_DATAGRAM];
        while !stop.load(std::sync::atomic::Ordering::SeqCst) {
            match socket.recv_from(&mut buf) {
                Ok((n, src)) => {
                    if stop.load(std::sync::atomic::Ordering::SeqCst) {
                        break; // Most likely the empty one that ends the wait.
                    }
                    if let Some(reply) = self.datagram(&buf[..n], src.ip()) {
                        let _ = socket.send_to(&reply, src);
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock
                            | std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::Interrupted
                            | std::io::ErrorKind::ConnectionReset
                    ) => {}
                // A socket that only fails must not fill a core.
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
            }
        }
    }

    /// ADR-0086 Amendment E (t-3558 S6a): the facts as the last [`Self::sync`] kept them, `None` while this machine is not listed in a
    /// takeover part in force. The candidate asks on these, never on a record of its own reading.
    pub fn facts(&self) -> Option<std::sync::Arc<Facts>> {
        self.facts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// ADR-0086 Amendment E (t-3558 S6a): this machine's own vote, for itself as the candidate at the epoch of `facts` (the ones the
    /// round counts on, as [`Self::facts`] gave them), decided by the same rules and kept in the same book as the votes it gives others
    /// (one vote per epoch: a machine that voted for another candidate there never votes for itself), written durably before it
    /// counts. `false` while it does not listen (a book that could not be read keeps it closed), or when the rules refuse.
    pub fn vote_for_self(&self, facts: &Facts) -> bool {
        // `running` before `state`, never both held: `sync` takes them in that order.
        if self.bound().is_none() {
            return false;
        }
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(state) = state.as_mut() else {
            return false;
        };
        let view = VoterView {
            hub: &facts.hub,
            epoch: facts.epoch,
            record_hash: &facts.record_hash,
            part: Some(&facts.part),
            now_wall_ms: crate::server::now_ms(),
            silent_for_ms: (self.cfg.silent_for_ms)(),
        };
        let asked = VoteRequest {
            epoch: facts.epoch,
            candidate: NodeId::new(&facts.node_id),
            record_hash: facts.record_hash.clone(),
        };
        match state.book.decide(&view, &asked) {
            VoteAnswer::Regrant => true,
            VoteAnswer::Grant => {
                let next = state.book.with_vote(asked.epoch, &asked.candidate);
                if (self.cfg.write)(&self.cfg.book, render_book(&next).as_bytes()).is_err() {
                    return false;
                }
                state.book = next;
                true
            }
            VoteAnswer::Refuse(_) => false,
        }
    }

    /// One datagram from `source`: the answer to send, if any.
    fn datagram(&self, datagram: &[u8], source: IpAddr) -> Option<Vec<u8>> {
        let facts = self
            .facts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()?;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let state = state.as_mut()?;
        let now = crate::server::now_ms();
        let member = Member {
            group_id: &facts.group_id,
            ca_pem: &facts.ca_pem,
            node_id: &facts.node_id,
            cert_der: &facts.cert_der,
            view: VoterView {
                hub: &facts.hub,
                epoch: facts.epoch,
                record_hash: &facts.record_hash,
                part: Some(&facts.part),
                now_wall_ms: now,
                silent_for_ms: (self.cfg.silent_for_ms)(),
            },
        };
        let (path, write) = (&self.cfg.book, self.cfg.write);
        let mut keep = |b: &VoteBook| write(path, render_book(b).as_bytes()).is_ok();
        let outcome = answer(
            datagram,
            source,
            &member,
            &mut state.limits,
            &mut state.book,
            &*self.cfg.enrolled,
            &mut keep,
            &*self.cfg.sign,
            now,
        );
        match outcome {
            Outcome::Answer {
                datagram,
                epoch,
                candidate,
                answer,
            } => {
                let said = match answer {
                    // Once an epoch: the first vote is always logged.
                    VoteAnswer::Grant => {
                        format!("standby: voted for {candidate} to take over epoch {epoch}")
                    }
                    // A candidate asks again each round: logged as a refusal is, at most once a minute per source.
                    VoteAnswer::Regrant => {
                        if !state.logged.allow(source, now) {
                            return Some(datagram);
                        }
                        format!("standby: voted for {candidate} to take over epoch {epoch} again")
                    }
                    VoteAnswer::Refuse(r) => {
                        if !state.logged.allow(source, now) {
                            return Some(datagram);
                        }
                        format!(
                            "standby: did not vote for {candidate} to take over epoch {epoch} ({})",
                            r.code()
                        )
                    }
                };
                (self.cfg.log)(&said);
                Some(datagram)
            }
            Outcome::Silent(why) => {
                // Only what a group member could have sent is worth a line: a wrong tag or a stranger's datagram is not, nor this
                // machine's own request as a candidate (S6a), which its broadcast brings back here.
                let worth = !matches!(
                    why,
                    Silent::NotARequest | Silent::Tag | Silent::Limited | Silent::Itself
                );
                if worth && state.logged.allow(source, now) {
                    (self.cfg.log)(&format!(
                        "standby: a vote request from {source} got no answer ({why:?})"
                    ));
                }
                None
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use agora_core::auto_takeover::{Refusal, TakeoverMember, TakeoverPart, HUB_SILENCE_MS};
    use agora_protocol::hub_record::{parse_vote_answer, vote_request, NONCE_LEN, TAG_LEN};
    use ring::signature::{EcdsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
    use std::cell::RefCell;

    const GROUP: &str = "0123456789abcdef0123456789abcdef";
    const HASH: &str = "0b748ee73d2b9c1243c4445830ea15859d5b5b5ce038d8fc1c8cf710aef69a1a";

    struct Machine {
        key: EcdsaKeyPair,
        der: Vec<u8>,
        serial: String,
    }

    fn machine(ca: &crate::ca::Ca, node: &str) -> Machine {
        let (key_pem, csr) = crate::ca::new_device_request().unwrap();
        let issued = ca.issue_node(node, &csr).unwrap();
        let pem = |p: &str| {
            x509_parser::pem::parse_x509_pem(p.as_bytes())
                .unwrap()
                .1
                .contents
        };
        let key = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &pem(&key_pem),
            &ring::rand::SystemRandom::new(),
        )
        .unwrap();
        Machine {
            key,
            der: pem(&issued.cert_pem),
            serial: issued.serial_hex,
        }
    }

    fn sign(key: &EcdsaKeyPair, bytes: &[u8]) -> Vec<u8> {
        key.sign(&ring::rand::SystemRandom::new(), bytes)
            .unwrap()
            .as_ref()
            .to_vec()
    }

    /// `from`'s request at `epoch` for `candidate`, with nonce `n`, signed with `from`'s key, tagged under `group`.
    fn request(from: &Machine, candidate: &str, epoch: u64, n: u8, group: &str) -> Vec<u8> {
        let nonce = [n; NONCE_LEN];
        let mut q = TakeoverVoteRequest {
            epoch,
            candidate_node_id: candidate.into(),
            record_hash: HASH.into(),
            candidate_cert_der: from.der.clone(),
            signature: Vec::new(),
        };
        q.signature = sign(&from.key, &vote_request_signed_message(GROUP, &nonce, &q));
        let body = q.encode_to_vec();
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &group_key(group).unwrap());
        let tag: [u8; TAG_LEN] = ring::hmac::sign(&key, &vote_tag_message(&nonce, &body).unwrap())
            .as_ref()
            .try_into()
            .unwrap();
        vote_request(&nonce, &tag, &body).unwrap()
    }

    fn part() -> TakeoverPart {
        TakeoverPart {
            members: vec![
                TakeoverMember {
                    node_id: NodeId::new("mac"),
                    candidate: true,
                },
                TakeoverMember {
                    node_id: NodeId::new("white"),
                    candidate: false,
                },
            ],
            until_ms: u64::MAX,
            signature_verified: true,
        }
    }

    fn now() -> u64 {
        crate::server::now_ms()
    }

    /// One voter `white` of a group whose CA issued `mac` (a candidate) and `white`, with the hub silent for `silent_for_ms`.
    struct Fixture {
        ca_pem: String,
        mac: Machine,
        white: Machine,
        stranger: Machine,
        limits: Limits,
        book: VoteBook,
        kept: RefCell<Vec<String>>,
        keeps: bool,
        revoked: Vec<String>,
        /// Each ask comes from another address unless one is pinned (FIND's per-source limit is its own test).
        asks: u8,
        one_source: bool,
    }

    impl Fixture {
        fn new() -> Self {
            let ca = crate::ca::Ca::generate("hub ca").unwrap();
            let other = crate::ca::Ca::generate("hub ca").unwrap();
            Fixture {
                ca_pem: ca.cert_pem().to_string(),
                mac: machine(&ca, "mac"),
                white: machine(&ca, "white"),
                stranger: machine(&other, "mac"),
                limits: Limits::new(),
                book: VoteBook::new(),
                kept: RefCell::new(Vec::new()),
                keeps: true,
                revoked: Vec::new(),
                asks: 0,
                one_source: false,
            }
        }

        fn ask(&mut self, datagram: &[u8], silent_for_ms: u64) -> Outcome {
            let hub = NodeId::new("hub");
            let part = part();
            let member = Member {
                group_id: GROUP,
                ca_pem: &self.ca_pem,
                node_id: "white",
                cert_der: &self.white.der,
                view: VoterView {
                    hub: &hub,
                    epoch: 1,
                    record_hash: HASH,
                    part: Some(&part),
                    now_wall_ms: now(),
                    silent_for_ms,
                },
            };
            let serials = [self.mac.serial.clone(), self.white.serial.clone()];
            let revoked = self.revoked.clone();
            let enrolled = move |serial: &str, _node: &str, _key: &[u8; 32]| {
                serials.iter().any(|s| s == serial) && !revoked.iter().any(|s| s == serial)
            };
            let (kept, keeps) = (&self.kept, self.keeps);
            let mut keep = |b: &VoteBook| {
                if keeps {
                    kept.borrow_mut().push(render_book(b));
                }
                keeps
            };
            let white = &self.white.key;
            let signer = |bytes: &[u8]| Some(sign(white, bytes));
            self.asks = self.asks.wrapping_add(1);
            let source = IpAddr::from([192, 0, 2, if self.one_source { 7 } else { self.asks }]);
            answer(
                datagram,
                source,
                &member,
                &mut self.limits,
                &mut self.book,
                &enrolled,
                &mut keep,
                &signer,
                now(),
            )
        }
    }

    /// The vote in an answer, checked as a candidate checks it: the voter's certificate and its signature.
    fn vote_of(o: &Outcome, ca_pem: &str) -> TakeoverVote {
        let Outcome::Answer { datagram, .. } = o else {
            panic!("no answer: {o:?}");
        };
        let vote = TakeoverVote::decode(parse_vote_answer(datagram).unwrap()).unwrap();
        let voter = verify_certificate(
            &vote.voter_cert_der,
            ca_pem,
            i64::try_from(now() / 1000).unwrap(),
        )
        .unwrap();
        assert_eq!(voter.node_id, vote.voter_node_id);
        ring::signature::UnparsedPublicKey::new(
            &ring::signature::ECDSA_P256_SHA256_FIXED,
            &voter.public_key,
        )
        .verify(
            &vote_signed_message(GROUP, HASH, &vote).unwrap(),
            &vote.signature,
        )
        .unwrap();
        vote
    }

    /// A first vote is kept before it leaves, signed by the voter; the same candidate again while the hub is silent gets it again; a
    /// second candidate at that epoch, a heard hub and an unlisted machine are refused with their codes; a replayed nonce gets nothing.
    #[test]
    fn a_member_votes_once_per_epoch_and_keeps_its_vote_before_sending_it() {
        let mut f = Fixture::new();
        let ask = request(&f.mac, "mac", 1, 1, GROUP);
        let o = f.ask(&ask, HUB_SILENCE_MS);
        let vote = vote_of(&o, &f.ca_pem);
        assert!(vote.granted && vote.refusal.is_empty());
        assert_eq!(
            (vote.voter_node_id.as_str(), vote.nonce.as_slice()),
            ("white", &[1u8; 16][..])
        );
        assert_eq!(*f.kept.borrow(), vec!["1 mac\n".to_string()]);
        assert_eq!(f.ask(&ask, HUB_SILENCE_MS), Outcome::Silent(Silent::Replay));
        let o = f.ask(&request(&f.mac, "mac", 1, 2, GROUP), HUB_SILENCE_MS);
        assert!(matches!(
            o,
            Outcome::Answer {
                answer: VoteAnswer::Regrant,
                ..
            }
        ));
        assert!(vote_of(&o, &f.ca_pem).granted);
        assert_eq!(f.kept.borrow().len(), 1, "a regrant is not written again");
        // The hub heard again: refused, though this machine voted.
        let o = f.ask(&request(&f.mac, "mac", 1, 3, GROUP), HUB_SILENCE_MS - 1);
        assert_eq!(vote_of(&o, &f.ca_pem).refusal, Refusal::HubHeard.code());
        // Another epoch the voter does not follow.
        let o = f.ask(&request(&f.mac, "mac", 2, 4, GROUP), HUB_SILENCE_MS);
        assert_eq!(vote_of(&o, &f.ca_pem).refusal, Refusal::EpochDiffers.code());
        assert!(!vote_of(&o, &f.ca_pem).granted);
    }

    /// No answer for a wrong group's tag, a certificate of another CA, a revoked or unknown enrollment, a request for this machine
    /// itself, or a vote that could not be kept; past FIND's per-source limit, nothing either.
    #[test]
    fn a_member_answers_only_a_tagged_signed_request_of_its_group() {
        let mut f = Fixture::new();
        let other_group = "fedcba9876543210fedcba9876543210";
        assert_eq!(
            f.ask(&request(&f.mac, "mac", 1, 1, other_group), HUB_SILENCE_MS),
            Outcome::Silent(Silent::Tag)
        );
        assert_eq!(
            f.ask(b"AGORA-FIND1", HUB_SILENCE_MS),
            Outcome::Silent(Silent::NotARequest)
        );
        assert_eq!(
            f.ask(&request(&f.stranger, "mac", 1, 2, GROUP), HUB_SILENCE_MS),
            Outcome::Silent(Silent::Certificate)
        );
        // A certificate naming another machine than the request.
        assert_eq!(
            f.ask(&request(&f.mac, "gmktec", 1, 3, GROUP), HUB_SILENCE_MS),
            Outcome::Silent(Silent::Certificate)
        );
        // Never a vote for itself.
        let mut f = Fixture::new();
        assert_eq!(
            f.ask(&request(&f.white, "white", 1, 4, GROUP), HUB_SILENCE_MS),
            Outcome::Silent(Silent::Itself)
        );
        let mut f = Fixture::new();
        f.revoked = vec![f.mac.serial.clone()];
        assert_eq!(
            f.ask(&request(&f.mac, "mac", 1, 5, GROUP), HUB_SILENCE_MS),
            Outcome::Silent(Silent::NotEnrolled)
        );
        // A signature over other bytes.
        let mut f = Fixture::new();
        let mut forged = request(&f.mac, "mac", 1, 6, GROUP);
        let (nonce, _, body) = parse_vote_request(&forged).unwrap();
        let mut q = TakeoverVoteRequest::decode(body).unwrap();
        q.signature = sign(&f.mac.key, b"other bytes");
        let body = q.encode_to_vec();
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &group_key(GROUP).unwrap());
        let tag: [u8; TAG_LEN] = ring::hmac::sign(&key, &vote_tag_message(&nonce, &body).unwrap())
            .as_ref()
            .try_into()
            .unwrap();
        forged = vote_request(&nonce, &tag, &body).unwrap();
        assert_eq!(
            f.ask(&forged, HUB_SILENCE_MS),
            Outcome::Silent(Silent::Signature)
        );
        // A first vote that could not be kept is not given, and the book is unchanged.
        let mut f = Fixture::new();
        f.keeps = false;
        assert_eq!(
            f.ask(&request(&f.mac, "mac", 1, 7, GROUP), HUB_SILENCE_MS),
            Outcome::Silent(Silent::NotKept)
        );
        assert_eq!(f.book.vote_at(1), None);
        // FIND's per-source limit.
        let mut f = Fixture::new();
        f.one_source = true;
        let asks: Vec<Vec<u8>> = (10u8..30)
            .map(|n| request(&f.mac, "mac", 1, n, GROUP))
            .collect();
        let limited = asks
            .iter()
            .map(|a| f.ask(a, HUB_SILENCE_MS))
            .filter(|o| *o == Outcome::Silent(Silent::Limited))
            .count();
        assert!(limited > 0);
    }

    /// A restart reads the book back, so the vote at an epoch stands: another candidate is refused after it.
    #[test]
    fn the_book_survives_a_restart() {
        let book = VoteBook::new()
            .with_vote(1, &NodeId::new("mac"))
            .with_vote(3, &NodeId::new("gmktec"));
        let text = render_book(&book);
        assert_eq!(text, "1 mac\n3 gmktec\n");
        assert_eq!(parse_book(&text), Some(book));
        assert_eq!(
            parse_book("\n5 ok\n\n").unwrap().vote_at(5),
            Some(&NodeId::new("ok"))
        );
        // A damaged line is never skipped: the whole book is refused.
        for damaged in ["x y\n", "1 \n", "2 a b\n", "1 mac\nnot a vote\n"] {
            assert_eq!(parse_book(damaged), None, "{damaged:?}");
        }
        let mut f = Fixture::new();
        f.book = parse_book("1 gmktec\n").unwrap();
        let o = f.ask(&request(&f.mac, "mac", 1, 1, GROUP), HUB_SILENCE_MS);
        assert_eq!(
            vote_of(&o, &f.ca_pem).refusal,
            Refusal::OtherCandidate.code()
        );
    }

    fn book_write(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::write(path, bytes)
    }

    fn no_log(_: &str) {}

    /// The listener test's log: counts the lines for a vote given again.
    static AGAIN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    fn count_again(line: &str) {
        if line.ends_with(" again") {
            AGAIN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Over a real loopback socket: the listener answers only while its machine is listed in a part in force, keeps its vote in its
    /// book file before the answer leaves, closes when the part goes, and stays closed on a book it cannot read.
    #[test]
    fn the_listener_answers_on_its_socket_only_while_listed() {
        let ca = crate::ca::Ca::generate("hub ca").unwrap();
        let (mac, white) = (machine(&ca, "mac"), machine(&ca, "white"));
        let dir = std::env::temp_dir().join(format!("agora-vote-listen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let listed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (ca_pem, white_der, white_serials) = (
            ca.cert_pem().to_string(),
            white.der.clone(),
            vec![mac.serial.clone(), white.serial.clone()],
        );
        let facts_listed = std::sync::Arc::clone(&listed);
        let white_key = std::sync::Arc::new(white.key);
        let signer = std::sync::Arc::clone(&white_key);
        let cfg = |book: std::path::PathBuf| Config {
            port: 0,
            bind: std::net::Ipv4Addr::LOCALHOST,
            ipv6: None,
            facts: {
                let (ca_pem, der, listed) = (
                    ca_pem.clone(),
                    white_der.clone(),
                    std::sync::Arc::clone(&facts_listed),
                );
                Box::new(move || {
                    listed
                        .load(std::sync::atomic::Ordering::SeqCst)
                        .then(|| Facts {
                            group_id: GROUP.into(),
                            ca_pem: ca_pem.clone(),
                            node_id: "white".into(),
                            cert_der: der.clone(),
                            hub: NodeId::new("hub"),
                            epoch: 1,
                            record_hash: HASH.into(),
                            part: part(),
                        })
                })
            },
            silent_for_ms: Box::new(|| HUB_SILENCE_MS),
            enrolled: {
                let serials = white_serials.clone();
                Box::new(move |serial: &str, _: &str, _: &[u8; 32]| {
                    serials.iter().any(|s| s == serial)
                })
            },
            sign: {
                let key = std::sync::Arc::clone(&signer);
                Box::new(move |bytes: &[u8]| Some(sign(&key, bytes)))
            },
            book,
            write: book_write,
            log: no_log,
        };
        let book = dir.join("votes");
        let l = Listener::new(Config {
            log: count_again,
            ..cfg(book.clone())
        });
        l.sync().unwrap();
        let at = l.bound().unwrap();
        let client = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        client
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        // Datagrams far larger than any request do not hold up the next true one (t-19500; on Windows they were an error each).
        for _ in 0..20 {
            client.send_to(&[7u8; 4000], at).unwrap();
        }
        let from = std::time::Instant::now();
        client
            .send_to(&request(&mac, "mac", 1, 1, GROUP), at)
            .unwrap();
        let mut buf = [0u8; 2048];
        let (n, _) = client.recv_from(&mut buf).unwrap();
        assert!(
            from.elapsed() < std::time::Duration::from_millis(500),
            "{:?}",
            from.elapsed()
        );
        let vote = TakeoverVote::decode(parse_vote_answer(&buf[..n]).unwrap()).unwrap();
        assert!(vote.granted);
        assert_eq!(std::fs::read_to_string(&book).unwrap(), "1 mac\n");
        // Asked again each round (here straight in, from another address): answered each time, logged at most once a minute.
        let other: IpAddr = "10.0.0.9".parse().unwrap();
        for seq in [3, 4] {
            let reply = l
                .datagram(&request(&mac, "mac", 1, seq, GROUP), other)
                .unwrap();
            assert!(
                TakeoverVote::decode(parse_vote_answer(&reply).unwrap())
                    .unwrap()
                    .granted
            );
        }
        assert_eq!(AGAIN.load(std::sync::atomic::Ordering::SeqCst), 1);
        // The part goes: the socket closes, long before its wait for a datagram ends (t-19500).
        listed.store(false, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let from = std::time::Instant::now();
        l.sync().unwrap();
        assert!(
            from.elapsed() < crate::discovery::ANSWER_WAIT / 5,
            "{:?}",
            from.elapsed()
        );
        assert_eq!(l.bound(), None);
        // A book that exists but cannot be read (a folder): it does not listen.
        listed.store(true, std::sync::atomic::Ordering::SeqCst);
        let folder = dir.join("votes-folder");
        std::fs::create_dir_all(&folder).unwrap();
        let unreadable = Listener::new(cfg(folder));
        assert!(unreadable.sync().is_err());
        assert_eq!(unreadable.bound(), None);
        // A damaged book keeps it closed too.
        let damaged = dir.join("votes-damaged");
        std::fs::write(&damaged, "1 mac\ngarbage\n").unwrap();
        let closed = Listener::new(cfg(damaged));
        assert!(closed.sync().is_err());
        assert_eq!(closed.bound(), None);
        // Listed again, the book read back: the vote at epoch 1 stands.
        l.sync().unwrap();
        let at = l.bound().unwrap();
        client
            .send_to(&request(&mac, "mac", 1, 2, GROUP), at)
            .unwrap();
        let (n, _) = client.recv_from(&mut buf).unwrap();
        assert!(
            TakeoverVote::decode(parse_vote_answer(&buf[..n]).unwrap())
                .unwrap()
                .granted
        );
        listed.store(false, std::sync::atomic::Ordering::SeqCst);
        l.sync().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The copy's enrollment of the candidate counts only with its serial, its key and not revoked.
    #[test]
    fn the_copy_holds_an_enrollment_only_with_its_key_and_not_revoked() {
        let dir = std::env::temp_dir().join(format!("agora-vote-copy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("copy.db");
        let hub = crate::hub::Hub::open(crate::store::SqliteStore::open(&db).unwrap()).unwrap();
        let ca = crate::ca::Ca::generate("hub ca").unwrap();
        let mut e = crate::enroll::Enrollment::new(hub.store());
        let code = e.create_code(now()).unwrap();
        let (_, csr) = crate::ca::new_device_request().unwrap();
        let issued = e.redeem(&ca, &code, "mac", &csr, now()).unwrap();
        let der = x509_parser::pem::parse_x509_pem(issued.cert_pem.as_bytes())
            .unwrap()
            .1
            .contents;
        let c =
            verify_certificate(&der, ca.cert_pem(), i64::try_from(now() / 1000).unwrap()).unwrap();
        assert_eq!(c.serial_hex, issued.serial_hex);
        assert!(copy_holds(&db, &c.serial_hex, "mac", &c.key_hash));
        // As a standby's copy holds it: the hub's snapshot (`export_to`), the file a standby installs.
        let copy = dir.join("standby.db");
        let _ = std::fs::remove_file(&copy);
        hub.store().export_to(&copy).unwrap();
        assert!(copy_holds(&copy, &c.serial_hex, "mac", &c.key_hash));
        assert!(!copy_holds(&db, &c.serial_hex, "white", &c.key_hash));
        assert!(!copy_holds(&db, &c.serial_hex, "mac", &[0; 32]));
        e.revoke("mac", now()).unwrap();
        assert!(!copy_holds(&db, &c.serial_hex, "mac", &c.key_hash));
        assert!(!copy_holds(
            &dir.join("missing.db"),
            &c.serial_hex,
            "mac",
            &c.key_hash
        ));
        drop(hub);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A source's refusals are logged at most once a minute.
    #[test]
    fn refusals_are_logged_once_a_minute_per_source() {
        let mut l = LogLimit::new();
        let (a, b): (IpAddr, IpAddr) = ("192.0.2.1".parse().unwrap(), "192.0.2.2".parse().unwrap());
        assert!(l.allow(a, 0));
        assert!(!l.allow(a, LOG_EVERY_MS - 1));
        assert!(l.allow(b, 1));
        assert!(l.allow(a, LOG_EVERY_MS));
    }
}

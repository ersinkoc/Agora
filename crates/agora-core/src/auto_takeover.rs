//! Automatic hub takeover with three or more machines (ADR-0086 Amendment E): the pure rules.
//!
//! What a majority is, when the serving hub's lease holds, when a candidate may ask for votes, how a member answers a vote, and how
//! a candidate counts the answers. Plain data and plain functions. The caller does the rest:
//! - it passes the time in: its monotonic clock for silence and the lease, its wall clock for the part's end;
//! - it has already checked the record's takeover signature, each datagram's group tag and each vote's signature;
//! - it keeps the vote book on disk, and writes it before a vote leaves the machine;
//! - it sends and receives the datagrams.
//!
//! Nothing here reads a clock, a file or a socket.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use crate::ids::NodeId;

/// A member counts toward the hub's lease while its replication connection sent a frame within this window (monotonic).
pub const LEASE_WINDOW_MS: u64 = 60_000;
/// A standby that heard nothing from its hub for this long may ask for votes (the first candidate), and votes for a candidate.
pub const HUB_SILENCE_MS: u64 = 90_000;
/// Each candidate waits this much longer for every candidate before it in the owner's list.
pub const CANDIDATE_STEP_MS: u64 = 30_000;
/// The fewest members a takeover part lists: with the hub, three machines. Two machines never take over automatically.
pub const MIN_MEMBERS: usize = 2;
/// How many request nonces a member remembers; an older one may be answered again.
pub const NONCES_KEPT: usize = 4096;
/// How many epochs' votes the book keeps; the oldest goes first. A machine only ever answers for the epoch it follows.
pub const BOOK_EPOCHS: usize = 16;

/// The majority of `machines`: more than half.
pub fn majority(machines: usize) -> usize {
    machines / 2 + 1
}

/// A machine in the owner's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeoverMember {
    pub node_id: NodeId,
    /// true: it may take over, in list order. false: it only votes and counts toward the hub's lease.
    pub candidate: bool,
}

/// A record's takeover part, as one machine read it from its kept record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeoverPart {
    /// The hub-capable machines other than the hub, in the owner's order.
    pub members: Vec<TakeoverMember>,
    /// When the owner's permission ends (ms since the Unix epoch, on this machine's wall clock).
    pub until_ms: u64,
    /// Whether `takeover_signature` verified for the record's signer. The caller checks it; an unverified part is off.
    pub signature_verified: bool,
}

impl TakeoverPart {
    /// Whether automatic takeover is on under this part, for the record of hub `hub`.
    ///
    /// Off, and never an error, unless: the signature verified, the record names its hub's machine (`takeover_hub_node_id`, never
    /// empty), at least [`MIN_MEMBERS`] are listed, none twice and not the hub itself, and the end is still ahead on the wall clock.
    pub fn in_force(&self, hub: &NodeId, now_wall_ms: u64) -> bool {
        if !self.signature_verified
            || hub.as_str().is_empty()
            || self.members.len() < MIN_MEMBERS
            || now_wall_ms >= self.until_ms
        {
            return false;
        }
        let mut seen = BTreeSet::new();
        self.members
            .iter()
            .all(|m| &m.node_id != hub && seen.insert(&m.node_id))
    }

    /// The machines a majority is counted of: the members and the hub.
    pub fn machines(&self) -> usize {
        self.members.len() + 1
    }

    /// How many machines make a majority of this part.
    pub fn majority(&self) -> usize {
        majority(self.machines())
    }

    pub fn is_member(&self, node: &NodeId) -> bool {
        self.members.iter().any(|m| &m.node_id == node)
    }

    /// The node's place among the candidates (0 = first), or `None` when it is no candidate.
    pub fn candidate_rank(&self, node: &NodeId) -> Option<usize> {
        self.members
            .iter()
            .filter(|m| m.candidate)
            .position(|m| &m.node_id == node)
    }

    /// How long the node's standby waits without its hub before it asks for votes: the silence, and one step more for each
    /// candidate before it. `None` when it is no candidate.
    pub fn candidate_wait_ms(&self, node: &NodeId) -> Option<u64> {
        let rank = u64::try_from(self.candidate_rank(node)?).ok()?;
        CANDIDATE_STEP_MS
            .checked_mul(rank)
            .and_then(|extra| HUB_SILENCE_MS.checked_add(extra))
    }
}

/// What a standby knows of its own hub when it considers asking or answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    /// Monotonic milliseconds since its replication connection last got a frame from the hub.
    pub silent_for_ms: u64,
    /// Whether its copy is fenced (a newer epoch's proof came): a fenced copy never takes over.
    pub fenced: bool,
}

/// Whether the standby of `me` may ask for votes now, under the part of its kept record of hub `hub`.
pub fn may_ask(
    part: &TakeoverPart,
    hub: &NodeId,
    me: &NodeId,
    now_wall_ms: u64,
    standing: Standing,
) -> bool {
    if standing.fenced || !part.in_force(hub, now_wall_ms) {
        return false;
    }
    part.candidate_wait_ms(me)
        .is_some_and(|wait| standing.silent_for_ms >= wait)
}

/// A change of the hub's lease, for its audit (`hub.lease_lapsed[heard=K,of=N]`, `hub.lease_regained`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaseChange {
    /// It heard fewer than a majority: it stops serving windows and machines.
    Lapsed { heard: usize, of: usize },
    /// It serves again: a majority is back, or automatic takeover is off.
    Regained,
}

/// The answer of [`HubLease::check`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeaseCheck {
    /// Whether the hub serves windows and machines now.
    pub serves: bool,
    /// Set only when `serves` changed with this check.
    pub change: Option<LeaseChange>,
}

/// The serving hub's lease (answer 6): while its record's takeover part is in force, it serves only while it hears a majority.
#[derive(Debug, Clone, Default)]
pub struct HubLease {
    heard: BTreeMap<NodeId, u64>,
    lapsed: bool,
}

impl HubLease {
    pub fn new() -> Self {
        Self::default()
    }

    /// A frame came from `member`'s replication connection at monotonic `now_mono_ms`.
    pub fn heard(&mut self, member: &NodeId, now_mono_ms: u64) {
        let at = self.heard.entry(member.clone()).or_insert(now_mono_ms);
        *at = (*at).max(now_mono_ms);
    }

    /// The process was suspended (the monotonic clock jumped, ADR-0070): nothing heard before counts, so the hub counts again
    /// before it serves anything.
    pub fn resumed(&mut self) {
        self.heard.clear();
    }

    /// The machines heard within [`LEASE_WINDOW_MS`]: the hub itself and every listed member that sent a frame.
    pub fn count(&self, part: &TakeoverPart, now_mono_ms: u64) -> usize {
        let members = part
            .members
            .iter()
            .filter(|m| {
                self.heard
                    .get(&m.node_id)
                    .is_some_and(|&at| at <= now_mono_ms && now_mono_ms - at < LEASE_WINDOW_MS)
            })
            .count();
        members + 1
    }

    /// Whether the hub serves now. `part` is its record's takeover part when that is in force, `None` otherwise (then the lease
    /// does not apply and the hub serves).
    pub fn check(&mut self, part: Option<&TakeoverPart>, now_mono_ms: u64) -> LeaseCheck {
        let (serves, lapsed_change) = match part {
            None => (true, None),
            Some(part) => {
                let heard = self.count(part, now_mono_ms);
                let of = part.machines();
                let serves = heard >= majority(of);
                (serves, Some(LeaseChange::Lapsed { heard, of }))
            }
        };
        let change = match (self.lapsed, serves) {
            (false, false) => lapsed_change,
            (true, true) => Some(LeaseChange::Regained),
            _ => None,
        };
        self.lapsed = !serves;
        LeaseCheck { serves, change }
    }
}

/// A candidate's request, as the tag-checked datagram carried it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoteRequest {
    /// The epoch the candidate follows: the hub that went silent.
    pub epoch: u64,
    pub candidate: NodeId,
    /// SHA-256, lowercase hex, of the v1 signed bytes of the record whose takeover part the candidate acts on.
    pub record_hash: String,
}

/// Why a member does not vote for a candidate; `code` is the `TakeoverVote.refusal` text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// This machine heard the hub within [`HUB_SILENCE_MS`].
    HubHeard,
    /// It voted for another candidate at this epoch.
    OtherCandidate,
    /// The candidate is not a candidate of its record.
    NotListed,
    /// Its record's takeover part is off or ended.
    NotInForce,
    /// The request names another record.
    RecordDiffers,
    /// The request names another epoch than the one this machine follows.
    EpochDiffers,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::HubHeard => "hub_heard",
            Self::OtherCandidate => "other_candidate",
            Self::NotListed => "not_listed",
            Self::NotInForce => "not_in_force",
            Self::RecordDiffers => "record_differs",
            Self::EpochDiffers => "epoch_differs",
        }
    }
}

/// A member's answer to a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoteAnswer {
    /// A first vote at this epoch: write [`VoteBook::with_vote`] to disk, keep it, and only then send the vote.
    Grant,
    /// The same candidate again, and this machine still has not heard the hub: the book already holds this vote; send it again.
    Regrant,
    Refuse(Refusal),
}

/// What a member knows when it answers: its kept record and its own standby's standing.
#[derive(Debug, Clone, Copy)]
pub struct VoterView<'a> {
    /// The hub of the record it follows.
    pub hub: &'a NodeId,
    /// The epoch it follows.
    pub epoch: u64,
    /// The hash of its record's v1 signed bytes.
    pub record_hash: &'a str,
    /// Its record's takeover part, if the record has one.
    pub part: Option<&'a TakeoverPart>,
    pub now_wall_ms: u64,
    /// Monotonic milliseconds since its own standby last got a frame from the hub.
    pub silent_for_ms: u64,
}

/// The votes a machine gave, one per epoch, kept on disk so a restart cannot vote twice. A candidate puts its own vote here too
/// before it asks, so it cannot vote for another one at that epoch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoteBook {
    votes: BTreeMap<u64, NodeId>,
}

impl VoteBook {
    pub fn new() -> Self {
        Self::default()
    }

    /// The vote given at `epoch`, if any.
    pub fn vote_at(&self, epoch: u64) -> Option<&NodeId> {
        self.votes.get(&epoch)
    }

    /// The votes, oldest epoch first, for the caller to store.
    pub fn votes(&self) -> impl Iterator<Item = (u64, &NodeId)> {
        self.votes.iter().map(|(epoch, node)| (*epoch, node))
    }

    /// A book read back from disk. Of epochs given twice the last one stands; only the newest [`BOOK_EPOCHS`] are kept.
    pub fn from_votes(votes: impl IntoIterator<Item = (u64, NodeId)>) -> Self {
        let mut book = Self {
            votes: votes.into_iter().collect(),
        };
        book.trim();
        book
    }

    /// This book with a vote for `candidate` at `epoch` added (a vote already given at that epoch is never replaced).
    pub fn with_vote(&self, epoch: u64, candidate: &NodeId) -> Self {
        let mut next = self.clone();
        next.votes.entry(epoch).or_insert_with(|| candidate.clone());
        next.trim();
        next
    }

    fn trim(&mut self) {
        while self.votes.len() > BOOK_EPOCHS {
            self.votes.pop_first();
        }
    }

    /// How this machine answers `request`. Checked in this order: the epoch, the part in force, the record, the listing, the vote
    /// already given at this epoch (never a second candidate), and the silence. The same candidate gets its vote again only while this
    /// machine still has not heard the hub: a member that hears the hub again counts toward the hub's lease, and must not count toward
    /// a candidate's majority at the same time.
    pub fn decide(&self, view: &VoterView<'_>, request: &VoteRequest) -> VoteAnswer {
        if request.epoch != view.epoch {
            return VoteAnswer::Refuse(Refusal::EpochDiffers);
        }
        let Some(part) = view.part.filter(|p| p.in_force(view.hub, view.now_wall_ms)) else {
            return VoteAnswer::Refuse(Refusal::NotInForce);
        };
        if request.record_hash != view.record_hash {
            return VoteAnswer::Refuse(Refusal::RecordDiffers);
        }
        if part.candidate_rank(&request.candidate).is_none() {
            return VoteAnswer::Refuse(Refusal::NotListed);
        }
        let given = self.vote_at(request.epoch);
        if given.is_some_and(|given| given != &request.candidate) {
            return VoteAnswer::Refuse(Refusal::OtherCandidate);
        }
        if view.silent_for_ms < HUB_SILENCE_MS {
            return VoteAnswer::Refuse(Refusal::HubHeard);
        }
        if given.is_some() {
            VoteAnswer::Regrant
        } else {
            VoteAnswer::Grant
        }
    }
}

/// A vote as the candidate counts it, once its signature checked against the voter's certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountedVote {
    pub epoch: u64,
    pub candidate: NodeId,
    pub voter: NodeId,
    pub granted: bool,
}

/// A candidate's count of the votes for it at one epoch, its own included. One count per round of requests: a vote from an earlier
/// round may come from a member that has heard the hub since, so it is never carried over.
#[derive(Debug, Clone)]
pub struct Tally {
    epoch: u64,
    candidate: NodeId,
    needed: usize,
    members: BTreeSet<NodeId>,
    granted: BTreeSet<NodeId>,
}

impl Tally {
    /// A count for `candidate` at `epoch`; `None` when it is no candidate of the part.
    pub fn new(part: &TakeoverPart, candidate: &NodeId, epoch: u64) -> Option<Self> {
        part.candidate_rank(candidate)?;
        Some(Self {
            epoch,
            candidate: candidate.clone(),
            needed: part.majority(),
            members: part.members.iter().map(|m| m.node_id.clone()).collect(),
            granted: BTreeSet::new(),
        })
    }

    /// Counts a vote, and says whether it counted: only a granted vote, for this candidate at this epoch, from a listed member,
    /// once per member. The hub is no member, so it never votes.
    pub fn add(&mut self, vote: &CountedVote) -> bool {
        vote.granted
            && vote.epoch == self.epoch
            && vote.candidate == self.candidate
            && self.members.contains(&vote.voter)
            && self.granted.insert(vote.voter.clone())
    }

    pub fn granted(&self) -> usize {
        self.granted.len()
    }

    pub fn needed(&self) -> usize {
        self.needed
    }

    pub fn reached(&self) -> bool {
        self.granted.len() >= self.needed
    }

    /// The members whose votes counted, for the takeover's audit.
    pub fn voters(&self) -> impl Iterator<Item = &NodeId> {
        self.granted.iter()
    }
}

/// The request nonces a member answered, so a replayed request gets nothing; the newest [`NONCES_KEPT`] are kept.
#[derive(Debug, Clone, Default)]
pub struct NonceWindow {
    seen: HashSet<[u8; 16]>,
    order: VecDeque<[u8; 16]>,
}

impl NonceWindow {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `nonce` is new; it is remembered from now on.
    pub fn first_time(&mut self, nonce: [u8; 16]) -> bool {
        if !self.seen.insert(nonce) {
            return false;
        }
        self.order.push_back(nonce);
        if self.order.len() > NONCES_KEPT {
            if let Some(old) = self.order.pop_front() {
                self.seen.remove(&old);
            }
        }
        true
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn n(id: &str) -> NodeId {
        NodeId::new(id)
    }

    fn member(id: &str, candidate: bool) -> TakeoverMember {
        TakeoverMember {
            node_id: n(id),
            candidate,
        }
    }

    /// The hub `hub`, candidates `mac` then `gmk`, and `white` voter only: four machines.
    fn part() -> TakeoverPart {
        TakeoverPart {
            members: vec![
                member("mac", true),
                member("white", false),
                member("gmk", true),
            ],
            until_ms: NOW + 86_400_000,
            signature_verified: true,
        }
    }

    fn silent(ms: u64) -> Standing {
        Standing {
            silent_for_ms: ms,
            fenced: false,
        }
    }

    #[test]
    fn a_majority_is_more_than_half_of_the_members_and_the_hub() {
        assert_eq!([1, 2, 3, 4, 5, 6, 7].map(majority), [1, 2, 2, 3, 3, 4, 4]);
        assert_eq!(part().machines(), 4);
        assert_eq!(part().majority(), 3);
    }

    #[test]
    fn the_part_is_off_unless_signed_listed_distinct_and_unexpired() {
        let hub = n("hub");
        assert!(part().in_force(&hub, NOW));

        let mut p = part();
        p.signature_verified = false;
        assert!(!p.in_force(&hub, NOW), "unverified");

        let mut p = part();
        p.members.truncate(1);
        assert!(
            !p.in_force(&hub, NOW),
            "two machines never take over automatically"
        );

        let mut p = part();
        p.members.push(member("mac", false));
        assert!(!p.in_force(&hub, NOW), "a machine listed twice");

        let mut p = part();
        p.members.push(member("hub", true));
        assert!(!p.in_force(&hub, NOW), "the hub listed");

        // A record that names no hub machine: off, since no member could be checked against it (agora-ac, t-3558 re-read).
        assert!(!part().in_force(&n(""), NOW), "no hub named");

        let p = part();
        assert!(p.in_force(&hub, p.until_ms - 1));
        assert!(!p.in_force(&hub, p.until_ms), "ended");
    }

    #[test]
    fn membership_includes_candidates_and_voters_but_excludes_the_hub_and_outsiders() {
        let p = part();
        for id in ["mac", "white", "gmk"] {
            assert!(p.is_member(&n(id)), "{id}");
        }
        // The hub counts toward the majority but is not in the member list.
        for id in ["hub", "stranger", "mac2"] {
            assert!(!p.is_member(&n(id)), "{id}");
        }
    }

    #[test]
    fn each_candidate_waits_a_step_more_for_every_candidate_before_it() {
        let p = part();
        assert_eq!(p.candidate_wait_ms(&n("mac")), Some(90_000));
        assert_eq!(p.candidate_wait_ms(&n("gmk")), Some(120_000));
        assert_eq!(p.candidate_wait_ms(&n("white")), None, "voter only");
        assert_eq!(p.candidate_wait_ms(&n("hub")), None);
        assert_eq!(p.candidate_wait_ms(&n("stranger")), None);
    }

    #[test]
    fn a_candidate_asks_only_after_its_wait_unfenced_and_in_force() {
        let (p, hub) = (part(), n("hub"));
        assert!(!may_ask(&p, &hub, &n("mac"), NOW, silent(89_999)));
        assert!(may_ask(&p, &hub, &n("mac"), NOW, silent(90_000)));
        assert!(!may_ask(&p, &hub, &n("gmk"), NOW, silent(119_999)));
        assert!(may_ask(&p, &hub, &n("gmk"), NOW, silent(120_000)));
        assert!(!may_ask(&p, &hub, &n("white"), NOW, silent(u64::MAX)));
        let fenced = Standing {
            silent_for_ms: 200_000,
            fenced: true,
        };
        assert!(!may_ask(&p, &hub, &n("mac"), NOW, fenced));
        assert!(!may_ask(&p, &hub, &n("mac"), p.until_ms, silent(200_000)));
    }

    #[test]
    fn the_hub_serves_while_it_hears_a_majority_and_says_when_that_changes() {
        let p = part();
        let mut lease = HubLease::new();
        // Nothing heard yet: the hub alone is 1 of 4.
        assert_eq!(
            lease.check(Some(&p), 1_000),
            LeaseCheck {
                serves: false,
                change: Some(LeaseChange::Lapsed { heard: 1, of: 4 })
            }
        );
        lease.heard(&n("mac"), 1_000);
        assert_eq!(
            lease.check(Some(&p), 1_000),
            LeaseCheck {
                serves: false,
                change: None
            }
        );
        lease.heard(&n("white"), 2_000);
        assert_eq!(
            lease.check(Some(&p), 2_000),
            LeaseCheck {
                serves: true,
                change: Some(LeaseChange::Regained)
            }
        );
        // A stranger's frames never count.
        lease.heard(&n("stranger"), 2_000);
        assert_eq!(lease.count(&p, 2_000), 3);
        // mac's last frame ages out of the window.
        assert!(lease.check(Some(&p), 1_000 + LEASE_WINDOW_MS - 1).serves);
        assert_eq!(
            lease.check(Some(&p), 1_000 + LEASE_WINDOW_MS),
            LeaseCheck {
                serves: false,
                change: Some(LeaseChange::Lapsed { heard: 2, of: 4 })
            }
        );
        // With the part off, the lease does not apply.
        assert_eq!(
            lease.check(None, 1_000 + LEASE_WINDOW_MS),
            LeaseCheck {
                serves: true,
                change: Some(LeaseChange::Regained)
            }
        );
        assert_eq!(
            lease.check(None, 1_000 + LEASE_WINDOW_MS),
            LeaseCheck {
                serves: true,
                change: None
            }
        );
    }

    #[test]
    fn after_a_suspend_the_hub_counts_again_before_it_serves() {
        let p = part();
        let mut lease = HubLease::new();
        for m in ["mac", "white", "gmk"] {
            lease.heard(&n(m), 10_000);
        }
        assert!(lease.check(Some(&p), 10_000).serves);
        lease.resumed();
        assert!(!lease.check(Some(&p), 10_001).serves);
        lease.heard(&n("gmk"), 10_002);
        lease.heard(&n("mac"), 10_002);
        assert!(lease.check(Some(&p), 10_002).serves);
    }

    #[test]
    fn a_frame_ahead_of_the_clock_or_an_older_one_never_stretches_the_lease() {
        let p = part();
        let mut lease = HubLease::new();
        lease.heard(&n("mac"), 50_000);
        lease.heard(&n("mac"), 10_000);
        lease.heard(&n("white"), 50_000);
        assert_eq!(lease.count(&p, 50_000 + LEASE_WINDOW_MS - 1), 3);
        assert_eq!(lease.count(&p, 40_000), 1, "frames after now do not count");
    }

    struct Voter {
        hub: NodeId,
        part: TakeoverPart,
        hash: String,
    }

    impl Voter {
        fn new() -> Self {
            Self {
                hub: n("hub"),
                part: part(),
                hash: "ab".repeat(32),
            }
        }
        fn view(&self, silent_for_ms: u64) -> VoterView<'_> {
            VoterView {
                hub: &self.hub,
                epoch: 4,
                record_hash: &self.hash,
                part: Some(&self.part),
                now_wall_ms: NOW,
                silent_for_ms,
            }
        }
    }

    fn ask(candidate: &str) -> VoteRequest {
        VoteRequest {
            epoch: 4,
            candidate: n(candidate),
            record_hash: "ab".repeat(32),
        }
    }

    #[test]
    fn a_member_votes_once_per_epoch_and_gives_the_same_vote_again_only_while_silent() {
        let v = Voter::new();
        let book = VoteBook::new();
        assert_eq!(book.decide(&v.view(90_000), &ask("mac")), VoteAnswer::Grant);
        // The caller writes the next book before the vote leaves.
        let book = book.with_vote(4, &n("mac"));
        assert_eq!(
            book.decide(&v.view(90_000), &ask("mac")),
            VoteAnswer::Regrant
        );
        assert_eq!(
            book.decide(&v.view(HUB_SILENCE_MS - 1), &ask("mac")),
            VoteAnswer::Refuse(Refusal::HubHeard),
            "a member that hears the hub again counts toward its lease, never toward a candidate too"
        );
        assert_eq!(
            book.decide(&v.view(0), &ask("gmk")),
            VoteAnswer::Refuse(Refusal::OtherCandidate),
            "never a second candidate, heard or not"
        );
        assert_eq!(
            book.decide(&v.view(500_000), &ask("gmk")),
            VoteAnswer::Refuse(Refusal::OtherCandidate)
        );
        // A restart reads the book back: still one vote.
        let read_back = VoteBook::from_votes(book.votes().map(|(e, c)| (e, c.clone())));
        assert_eq!(read_back, book);
        assert_eq!(
            read_back.decide(&v.view(500_000), &ask("gmk")),
            VoteAnswer::Refuse(Refusal::OtherCandidate)
        );
        // A vote given is never replaced.
        assert_eq!(book.with_vote(4, &n("gmk")).vote_at(4), Some(&n("mac")));
    }

    #[test]
    fn a_member_refuses_for_each_reason() {
        let book = VoteBook::new();
        let mut v = Voter::new();
        let refuse = |r| VoteAnswer::Refuse(r);

        assert_eq!(
            book.decide(&v.view(89_999), &ask("mac")),
            refuse(Refusal::HubHeard)
        );
        assert_eq!(
            book.decide(&v.view(90_000), &ask("white")),
            refuse(Refusal::NotListed),
            "voter only"
        );
        assert_eq!(
            book.decide(&v.view(90_000), &ask("stranger")),
            refuse(Refusal::NotListed)
        );
        let mut other_epoch = ask("mac");
        other_epoch.epoch = 5;
        assert_eq!(
            book.decide(&v.view(90_000), &other_epoch),
            refuse(Refusal::EpochDiffers)
        );
        let mut other_record = ask("mac");
        other_record.record_hash = "cd".repeat(32);
        assert_eq!(
            book.decide(&v.view(90_000), &other_record),
            refuse(Refusal::RecordDiffers)
        );
        let mut view = v.view(90_000);
        view.part = None;
        assert_eq!(book.decide(&view, &ask("mac")), refuse(Refusal::NotInForce));
        let mut view = v.view(90_000);
        view.now_wall_ms = v.part.until_ms;
        assert_eq!(book.decide(&view, &ask("mac")), refuse(Refusal::NotInForce));
        v.part.signature_verified = false;
        assert_eq!(
            book.decide(&v.view(90_000), &ask("mac")),
            refuse(Refusal::NotInForce)
        );

        let codes = [
            Refusal::HubHeard,
            Refusal::OtherCandidate,
            Refusal::NotListed,
            Refusal::NotInForce,
            Refusal::RecordDiffers,
            Refusal::EpochDiffers,
        ]
        .map(Refusal::code);
        assert_eq!(
            codes,
            [
                "hub_heard",
                "other_candidate",
                "not_listed",
                "not_in_force",
                "record_differs",
                "epoch_differs"
            ]
        );
    }

    /// Three machines: the hub, `mac` (candidate) and `m2` (voter only). m2 voted for mac in an earlier round at this epoch, then
    /// heard the hub again. Now the hub keeps its lease with m2, so mac must not reach a majority with m2's old vote.
    #[test]
    fn a_member_the_hub_hears_again_never_also_counts_for_a_candidate() {
        let hub = n("hub");
        let p = TakeoverPart {
            members: vec![member("mac", true), member("m2", false)],
            until_ms: NOW + 1,
            signature_verified: true,
        };
        let hash = "ab".repeat(32);
        let m2_book = VoteBook::new().with_vote(4, &n("mac"));

        let mut lease = HubLease::new();
        lease.heard(&n("m2"), 500_000);
        assert!(
            lease.check(Some(&p), 500_000).serves,
            "the hub and m2: 2 of 3"
        );

        let m2_view = VoterView {
            hub: &hub,
            epoch: 4,
            record_hash: &hash,
            part: Some(&p),
            now_wall_ms: NOW,
            silent_for_ms: 0,
        };
        let request = VoteRequest {
            epoch: 4,
            candidate: n("mac"),
            record_hash: hash.clone(),
        };
        let answer = m2_book.decide(&m2_view, &request);
        assert_eq!(answer, VoteAnswer::Refuse(Refusal::HubHeard));

        let mut tally = Tally::new(&p, &n("mac"), 4).expect("a candidate");
        assert!(tally.add(&vote("mac", "mac", true)));
        assert!(!tally.add(&CountedVote {
            epoch: 4,
            candidate: n("mac"),
            voter: n("m2"),
            granted: matches!(answer, VoteAnswer::Grant | VoteAnswer::Regrant),
        }));
        assert!(!tally.reached(), "only one side holds a majority");
    }

    #[test]
    fn restoring_votes_keeps_the_last_value_per_epoch_and_writes_oldest_first() {
        let high = (1_u64 << 32) + 7;
        let book = VoteBook::from_votes([(high, n("mac")), (7, n("white")), (high, n("gmk"))]);
        assert_eq!(book.vote_at(7), Some(&n("white")));
        assert_eq!(book.vote_at(high), Some(&n("gmk")));
        let saved: Vec<_> = book.votes().map(|(e, c)| (e, c.clone())).collect();
        assert_eq!(saved, [(7, n("white")), (high, n("gmk"))]);
        assert_eq!(VoteBook::from_votes(saved), book);
    }

    #[test]
    fn the_book_keeps_the_newest_epochs_only() {
        let mut book = VoteBook::new();
        for epoch in 1..=(BOOK_EPOCHS as u64 + 3) {
            book = book.with_vote(epoch, &n("mac"));
        }
        assert_eq!(book.votes().count(), BOOK_EPOCHS);
        assert_eq!(book.vote_at(3), None);
        assert_eq!(book.vote_at(4), Some(&n("mac")));
        let restored = VoteBook::from_votes((1..=40).map(|e| (e, n("gmk"))));
        let epochs: Vec<_> = restored.votes().map(|(epoch, _)| epoch).collect();
        assert_eq!(epochs, (25..=40).collect::<Vec<_>>());
    }

    fn vote(voter: &str, candidate: &str, granted: bool) -> CountedVote {
        CountedVote {
            epoch: 4,
            candidate: n(candidate),
            voter: n(voter),
            granted,
        }
    }

    #[test]
    fn a_candidate_counts_each_listed_granted_vote_once() {
        let p = part();
        assert!(Tally::new(&p, &n("white"), 4).is_none(), "voter only");
        let mut t = Tally::new(&p, &n("gmk"), 4).expect("a candidate");
        assert_eq!(t.needed(), 3);
        assert!(t.add(&vote("gmk", "gmk", true)), "its own vote");
        assert!(!t.add(&vote("gmk", "gmk", true)), "once");
        assert!(!t.add(&vote("hub", "gmk", true)), "the hub never votes");
        assert!(!t.add(&vote("stranger", "gmk", true)));
        assert!(!t.add(&vote("mac", "mac", true)), "for another candidate");
        assert!(!t.add(&vote("mac", "gmk", false)), "a refusal");
        let mut other_epoch = vote("mac", "gmk", true);
        other_epoch.epoch = 3;
        assert!(!t.add(&other_epoch));
        assert!(!t.reached());
        assert!(t.add(&vote("white", "gmk", true)));
        assert_eq!(t.granted(), 2);
        assert!(!t.reached());
        assert!(t.add(&vote("mac", "gmk", true)));
        assert!(t.reached());
        assert_eq!(
            t.voters().cloned().collect::<Vec<_>>(),
            [n("gmk"), n("mac"), n("white")]
        );
    }

    /// Every way the members of lists of 2 to 6 can each give their one vote (or none) at an epoch: never do two candidates both
    /// reach a majority.
    #[test]
    fn two_candidates_never_both_reach_a_majority_at_one_epoch() {
        for size in MIN_MEMBERS..=6 {
            let p = TakeoverPart {
                members: (0..size).map(|i| member(&format!("m{i}"), true)).collect(),
                until_ms: NOW + 1,
                signature_verified: true,
            };
            // Each member votes for one of the candidates, or for none: (size + 1) ^ size ways.
            let choices = size + 1;
            let ways = choices.pow(u32::try_from(size).expect("small"));
            for way in 0..ways {
                let mut tallies: Vec<Tally> = p
                    .members
                    .iter()
                    .map(|m| Tally::new(&p, &m.node_id, 7).expect("a candidate"))
                    .collect();
                let mut rest = way;
                for voter in &p.members {
                    let pick = rest % choices;
                    rest /= choices;
                    if pick < size {
                        let v = CountedVote {
                            epoch: 7,
                            candidate: p.members[pick].node_id.clone(),
                            voter: voter.node_id.clone(),
                            granted: true,
                        };
                        for t in &mut tallies {
                            t.add(&v);
                        }
                    }
                }
                let winners = tallies.iter().filter(|t| t.reached()).count();
                assert!(winners <= 1, "size {size} way {way}: {winners} winners");
            }
        }
    }

    #[test]
    fn a_nonce_is_answered_once_within_the_window() {
        let mut w = NonceWindow::new();
        assert!(w.first_time([1; 16]));
        assert!(!w.first_time([1; 16]));
        for i in 0..NONCES_KEPT {
            let mut nonce = [0u8; 16];
            nonce[..8].copy_from_slice(&(i as u64 + 10).to_be_bytes());
            assert!(w.first_time(nonce));
        }
        assert!(
            w.first_time([1; 16]),
            "forgotten after NONCES_KEPT newer ones"
        );
        assert_eq!(w.order.len(), NONCES_KEPT);
        assert_eq!(w.seen.len(), NONCES_KEPT);
    }
}

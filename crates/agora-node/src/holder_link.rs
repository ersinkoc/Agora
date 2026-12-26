//! ADR-0079 decision 5: the private link between a node and its terminal holder (`agora hold`), and the node's client for it.
//!
//! Not a protocol message (`schema/` is for the wire between nodes, hubs and windows): a small versioned format private to Agora, over
//! a local socket. `docs/specs/holder-link.md` is its specification; `tests/fixtures/holder-link/` holds golden fixtures, added and
//! never edited.
//!
//! Every message is one frame: `length: u32 BE` (of what follows), `tag: u8`, the body. The frame, `Hello` (tag 1) and `Refused`
//! (tag 65) are frozen for good, so a node and a holder of different versions can always tell each other that they differ. A terminal
//! (Unix: its PTY master, by `SCM_RIGHTS`) travels with the frame that names it.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agora_platform::{HeldSignal, LocalStream, ProcessWatch, ReadTimeout, TerminalHandle};

/// The version of the holder link this build speaks. A holder and a node that differ do nothing together (decision 5).
pub const LINK_VERSION: u16 = 1;

/// ADR-0093: the version that adds the pipe agents (tags 9 to 12 and 71, 72). A holder speaks both; a node speaks the newest the holder
/// does, so a holder built before this version (which closes the link on a tag it does not know) is never sent one, and a node built
/// before it keeps working with this holder (it speaks version 1, and the holder sends it none of the new tags).
pub const LINK_VERSION_PIPES: u16 = 2;

/// ADR-0137: the version in which the holder proves it is this home's own holder. The node sends `Hello` with this version and at once
/// a `Challenge` with a fresh nonce; the holder answers `HelloOkProof`, an HMAC of the nonce, its pid and its start time under the key
/// it keeps in the owner-only `run` folder ([`key_path`]), which only a process of this user that is not confined can read. A holder of
/// an older version refuses `Hello` with `VersionMismatch` and never reads the `Challenge`.
pub const LINK_VERSION_PROOF: u16 = 3;

/// ADR-0162 (b) step 1b: version 3 plus `StartPassing` (14) and `StartPipePassing` (15), a start whose agent reads a login from a pipe
/// descriptor that travels beside the frame (`SCM_RIGHTS`, Unix) instead of from its environment. Nothing of version 3 changes; the
/// proof (ADR-0137) is asked as for 3.
pub const LINK_VERSION_PASS: u16 = 4;

/// Version 5 adds `StartAgent`, so the holder can apply the session cleanup only to terminal agents.
pub const LINK_VERSION_TERMINAL_AGENT: u16 = 5;
/// ADR-0183: a drained terminal's VT snapshot, only in memory on this link.
pub const LINK_VERSION_VT: u16 = 6;
/// ADR-0160 Amendment A: version 6 plus the confined start through the holder: `StartStep` (Linux) and `StartConfined` (macOS),
/// answered `Spawned`, then `Keep` once the node checked the agent (`docs/specs/holder-link.md`, "Confined start"). Spoken on every
/// system; a holder that cannot do a start answers it [`Refusal::NotHere`], which promises that nothing ran.
pub const LINK_VERSION_CONFINED: u16 = 7;
/// ADR-0160 Amendment D: version 7 plus the kept confined start on Windows: `StartKept` (21), answered `SpawnedKept` (78), then `Keep`.
/// Every handle a frame names was put in the receiver's table by the sender (`docs/specs/holder-link.md`, "Kept confined start").
/// Spoken on every system from slice 3 of t-11636, when the Windows holder makes the start: a holder anywhere else answers
/// `StartKept` [`Refusal::NotHere`]. (Slice 2 added the frames without speaking the version, so no holder that agreed 8 ever answered
/// `NotHere` to a start whose token the node had already pushed into it.)
pub const LINK_VERSION_KEPT: u16 = 8;
/// ADR-0118 Amendment E (t-12359): version 8 plus `RunToken` (22), the node giving the holder a run's report token after a start the
/// holder made, and `TerminalToken` (79), the holder handing it back right before that agent's terminal in its answer to `Attach`.
/// Nothing of version 8 changes.
pub const LINK_VERSION_TOKEN: u16 = 9;
/// The newest version this build speaks. A holder below it is an older one (t-15499).
pub const LINK_VERSION_NEWEST: u16 = LINK_VERSION_TOKEN;

/// The start of every kept job's name; 32 lowercase hex digits follow (`agora_platform`'s `new_kept_job`).
pub const KEPT_JOB_PREFIX: &str = "Local\\agora-keep-";

/// The length of a kept job's name: [`KEPT_JOB_PREFIX`] and 32 hex digits.
pub const KEPT_JOB_NAME_LEN: usize = KEPT_JOB_PREFIX.len() + 32;

/// Whether `name` is a kept job's name as the holder makes them: [`KEPT_JOB_PREFIX`] and exactly 32 lowercase hex digits, so a name
/// that opens any other object is refused before anything uses it.
pub fn kept_job_name_fits(name: &str) -> bool {
    name.len() == KEPT_JOB_NAME_LEN
        && name
            .strip_prefix(KEPT_JOB_PREFIX)
            .is_some_and(|hex| hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// A job name as `Reply::SpawnedKept` carries it, whatever it holds (the decode checks it with [`kept_job_name_fits`]). Its `Debug`
/// never shows it, so a `{reply:?}` in a log names no kept job (agent-249's S1 of the slice 4b read).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct LinkJobName(String);

impl LinkJobName {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

impl From<String> for LinkJobName {
    fn from(name: String) -> Self {
        Self(name)
    }
}

impl From<&str> for LinkJobName {
    fn from(name: &str) -> Self {
        Self(name.to_owned())
    }
}

impl std::fmt::Debug for LinkJobName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LinkJobName(..)")
    }
}

/// Whether this build speaks link version `v`.
pub fn version_spoken(v: u16) -> bool {
    v == LINK_VERSION
        || v == LINK_VERSION_PIPES
        || v == LINK_VERSION_PROOF
        || v == LINK_VERSION_PASS
        || v == LINK_VERSION_TERMINAL_AGENT
        || v == LINK_VERSION_VT
        || v == LINK_VERSION_CONFINED
        || v == LINK_VERSION_KEPT
        || v == LINK_VERSION_TOKEN
}

/// Whether a link of version `v` asks the holder's proof (ADR-0137): 3 and every later version.
pub fn proof_asked(v: u16) -> bool {
    v >= LINK_VERSION_PROOF
}

/// ADR-0137: the length of the holder's key and of the node's nonce.
pub const PROOF_KEY_LEN: usize = 32;

/// ADR-0137: where the holder of the endpoint `socket` keeps its key: `hold.key` beside the socket, in the home's owner-only `run`
/// folder.
pub fn key_path(socket: &Path) -> PathBuf {
    socket.with_file_name("hold.key")
}

/// ADR-0137: the holder's proof that it holds `key`: HMAC-SHA256 over a fixed label, the node's `nonce`, and the holder's pid and start
/// time, so a proof made for one connection, or for another process, is no proof for this one.
pub fn holder_proof(
    key: &[u8],
    nonce: &[u8; PROOF_KEY_LEN],
    holder_pid: u32,
    holder_start: u64,
) -> [u8; PROOF_KEY_LEN] {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
    let tag = ring::hmac::sign(&key, &proof_message(nonce, holder_pid, holder_start));
    let mut out = [0u8; PROOF_KEY_LEN];
    out.copy_from_slice(&tag.as_ref()[..PROOF_KEY_LEN]);
    out
}

/// ADR-0137: whether `proof` is [`holder_proof`] of these values under `key`, compared in constant time.
pub fn proof_matches(
    key: &[u8],
    nonce: &[u8; PROOF_KEY_LEN],
    holder_pid: u32,
    holder_start: u64,
    proof: &[u8; PROOF_KEY_LEN],
) -> bool {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
    ring::hmac::verify(&key, &proof_message(nonce, holder_pid, holder_start), proof).is_ok()
}

/// ADR-0137: the key at `path`, when it is a regular file of exactly [`PROOF_KEY_LEN`] bytes. Refuse a link at the key path and
/// check the file type on the open handle. A FIFO cannot block the open, and the read is bounded.
fn read_key(path: &Path) -> Option<[u8; PROOF_KEY_LEN]> {
    agora_platform::read_small_regular_file_no_follow(path, PROOF_KEY_LEN as u64)
        .ok()?
        .try_into()
        .ok()
}

fn proof_message(nonce: &[u8; PROOF_KEY_LEN], holder_pid: u32, holder_start: u64) -> Vec<u8> {
    let mut m = b"agora-holder-v1\0".to_vec();
    m.extend_from_slice(nonce);
    m.extend_from_slice(&holder_pid.to_be_bytes());
    m.extend_from_slice(&holder_start.to_be_bytes());
    m
}

/// The largest frame either side accepts: a terminal's whole buffer (1 MiB, [`agora_platform::HELD_BUFFER`]) and generous room for the rest.
pub const MAX_FRAME: usize = 4 << 20;

/// The longest agent id (in bytes) the holder takes in `Start` and `StartPipe` (#929); a longer or empty one is `Refused(BadRequest)`.
/// The node's ids are `agent-<n>` (at most 26 bytes), so this is room to spare, and it keeps every reply that names an agent within
/// [`MAX_FRAME`]: a `Terminal` or `PipeData` frame is one id and at most one buffer, and a `List` entry costs at most
/// [`MAX_LIST_ENTRY`] bytes. A node never sends a longer id: it runs such an agent itself ([`agent_id_fits`]).
pub const MAX_AGENT_ID: usize = 256;

/// The most one agent costs in a `List` (`Agents`) reply: its id (length and bytes), pid, and state (a tag and two optional `i32`s).
pub const MAX_LIST_ENTRY: usize = 4 + MAX_AGENT_ID + 4 + 1 + 5 + 5;

/// The most agents one holder keeps, terminal and pipe agents together, ended ones not yet released included (#983): every one is an
/// entry of the one `List` (`Agents`) reply, so this is as many as fit a frame (15,251). A `Start` or `StartPipe` past it is
/// `Refused(Failed)` and nothing starts; the node then runs the agent itself, as for any start the holder cannot make.
pub const MAX_HELD_AGENTS: usize = (MAX_FRAME - 1 - 4) / MAX_LIST_ENTRY;

// A `List` reply (tag, count, and every entry at its longest) for a full holder fits a frame.
const _: () = assert!(1 + 4 + MAX_HELD_AGENTS * MAX_LIST_ENTRY <= MAX_FRAME);

// A `SpawnedKept` frame (tag, the longest id, pid, two handles, the longest job name and reference) fits a frame.
const _: () = assert!(
    1 + 4 + MAX_AGENT_ID + 4 + 8 + 8 + 4 + KEPT_JOB_NAME_LEN + 4 + agora_platform::TERMINAL_REF_MAX
        <= MAX_FRAME
);

// A `Terminal` frame (tag, entry, buffer-dropped flag, buffer length and the whole buffer) and a `PipeData` frame (tag, entry, dropped,
// eof, two line counts, and everything kept, whose bound is on its encoded size) fit a frame with any id the holder takes.
const _: () = assert!(1 + MAX_LIST_ENTRY + 1 + 4 + agora_platform::HELD_BUFFER <= MAX_FRAME);
const _: () =
    assert!(1 + MAX_LIST_ENTRY + 8 + 1 + 4 + 4 + agora_platform::HELD_BUFFER <= MAX_FRAME);

/// Whether `id` may be sent to the holder as an agent's id: not empty and at most [`MAX_AGENT_ID`] bytes.
pub fn agent_id_fits(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_AGENT_ID
}

/// How long a peer may take to finish a frame it began.
pub const FRAME_TIMEOUT: Duration = Duration::from_secs(5);

/// The write timeout to set on a link's stream: each blocked send waits this long, and [`write_frame`] gives up for good once
/// [`FRAME_TIMEOUT`] has passed since the frame began (a send that moved some bytes returns early, so the timeout alone would restart).
pub const WRITE_SLICE: Duration = Duration::from_secs(1);

/// Where the holder of the Agora home `home` listens (a `0700` folder, a `0600` socket).
pub fn socket_path(home: &Path) -> PathBuf {
    socket_in(home, crate::holder_note::Place::First)
}

/// [`socket_path`] of the holder in `place` (ADR-0079 Amendment B).
pub fn socket_in(home: &Path, place: crate::holder_note::Place) -> PathBuf {
    place.dir(home).join("hold.sock")
}

/// What went wrong on the link.
#[derive(Debug)]
pub enum LinkError {
    Io(io::Error),
    /// The holder said no, and why; `holder_version` is its own link version.
    Refused(Refusal, u16),
    /// The peer sent something this version does not understand.
    Malformed(&'static str),
    /// The peer closed the link.
    Closed,
    /// What answered is not this user's holder (M2.6): the process serving the endpoint is not the one its `HelloOk` named, or runs as
    /// someone else.
    NotHolder,
    /// ADR-0162 (b): a passing start that provably never reached the holder whole: its descriptor could not be copied, or its frame
    /// was not all written (a frame cut short is never served). Nothing can have started, so the caller may try again with the same
    /// login. The link itself may be left with a part of a frame: it is not used again.
    NotSent(io::Error),
    /// ADR-0202 decision 1: the holder has not answered in time. The link is whole and stays open. `true`: this request went out and
    /// its answer is owed ([`Client::read_owed`]), so the holder may still carry it out; `false`: another request's answer is owed and
    /// this one was not sent.
    Late(bool),
    /// t-6783 (Unix): this home's holder speaks only link version 1 or 2 (the version it said), below the proof of ADR-0137. It is
    /// not taken; it and the agents it keeps run on until `agora down --agents` or a reboot ends them.
    TooOld(u16),
}

impl From<io::Error> for LinkError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "holder link: {e}"),
            Self::Refused(r, v) => write!(f, "holder link: refused ({r:?}, holder version {v})"),
            Self::Malformed(w) => write!(f, "holder link: malformed {w}"),
            Self::Closed => write!(f, "holder link: closed"),
            Self::NotHolder => write!(f, "holder link: not this user's holder"),
            Self::NotSent(e) => write!(f, "holder link: not sent: {e}"),
            Self::Late(asked) => write!(f, "holder link: late (asked: {asked})"),
            Self::TooOld(v) => write!(
                f,
                "holder link: holder speaks only link version {v}, refused"
            ),
        }
    }
}

impl std::error::Error for LinkError {}

/// Why the holder refused a request. Stable numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    VersionMismatch = 1,
    /// Another node is attached.
    Busy = 2,
    /// The request needs `Attach` first.
    NotAttached = 3,
    UnknownAgent = 4,
    AgentExists = 5,
    BadRequest = 6,
    /// The system refused (the program did not start, the signal was not sent), or the holder already keeps [`MAX_HELD_AGENTS`].
    Failed = 7,
    /// ADR-0160 Amendment A, link version 7 only: this holder cannot do that confined start here (another system's start, or one not
    /// built yet). Nothing ran, so the node may start the agent itself.
    NotHere = 8,
}

impl Refusal {
    fn from_u8(n: u8) -> Option<Self> {
        Some(match n {
            1 => Self::VersionMismatch,
            2 => Self::Busy,
            3 => Self::NotAttached,
            4 => Self::UnknownAgent,
            5 => Self::AgentExists,
            6 => Self::BadRequest,
            7 => Self::Failed,
            8 => Self::NotHere,
            _ => return None,
        })
    }
}

/// The launch the node already decided (decision 5): the holder adds and widens nothing. The confinement a node builds (`Sandbox`,
/// the agent identity) is not carried yet: step 2 adds it with a new message, never by changing this one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StartRequest {
    /// The node's own name for the agent (its ledger id); the holder never interprets it.
    pub agent: String,
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
    pub env_remove: Vec<String>,
    pub cols: u16,
    pub rows: u16,
    pub cpu_seconds: Option<u64>,
    pub memory_bytes: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentState {
    Running,
    /// The agent ended: its exit code, or the signal that ended it.
    Exited {
        code: Option<i32>,
        signal: Option<i32>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInfo {
    pub agent: String,
    pub pid: u32,
    pub state: AgentState,
}

/// One held terminal as `Attach` reports it: what it is and the output kept while no node was attached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalInfo {
    pub info: AgentInfo,
    /// Older output was dropped to stay within the bound (the buffer may start inside an escape sequence).
    pub buffer_dropped: bool,
    pub buffer: Vec<u8>,
}

/// ADR-0093: a program the node wants run on pipes (a structured agent: an adapter or an ACP bridge). Like [`StartRequest`] the launch
/// is the node's, complete: the holder adds nothing, and passes on exactly this environment.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StartPipeRequest {
    pub agent: String,
    pub argv: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
}

/// ADR-0093: what a pipe agent wrote that the node has to take: lines (the holder never reads their content), what was lost, and
/// whether more can come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipeData {
    pub info: AgentInfo,
    /// Bytes dropped before any node saw them since the last hand-over (the oldest were pushed out of the bounded buffer).
    pub dropped: u64,
    /// The agent's output ended: every process that held it closed it. With no lines left, nothing more will come.
    pub eof: bool,
    /// Lines an earlier node was given, oldest first (only in a replay at attach): what that node may have been waiting on.
    pub seen: Vec<Vec<u8>>,
    /// Lines no node had, oldest first.
    pub fresh: Vec<Vec<u8>>,
}

/// One pipe agent as `AttachPipes` reports it.
pub type HeldPipe = PipeData;

const VT_CHUNK: usize = 128 * 1024;
const VT_LIMIT: usize = 1 << 20;

/// ADR-0183. The PID belongs to the live agent on this exclusive holder link.
/// The final byte of the recording is the drain boundary. A prefix is never restored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VtPart {
    pub agent: String,
    pub pid: u32,
    pub total: u32,
    pub offset: u32,
    pub digest: [u8; 32],
    pub data: Vec<u8>,
}

fn vt_digest(data: &[u8]) -> [u8; 32] {
    let mut digest = [0; 32];
    digest.copy_from_slice(ring::digest::digest(&ring::digest::SHA256, data).as_ref());
    digest
}

impl VtPart {
    pub fn split<'a>(agent: &'a str, pid: u32, data: &'a [u8]) -> impl Iterator<Item = Self> + 'a {
        let digest = vt_digest(data);
        data.chunks(VT_CHUNK)
            .enumerate()
            .map(move |(i, part)| Self {
                agent: agent.to_owned(),
                pid,
                total: data.len() as u32,
                offset: (i * VT_CHUNK) as u32,
                digest,
                data: part.to_vec(),
            })
    }

    fn put(&self, e: &mut Enc) {
        e.str(&self.agent);
        e.u32(self.pid);
        e.u32(self.total);
        e.u32(self.offset);
        e.0.extend_from_slice(&self.digest);
        e.bytes(&self.data);
    }

    fn get(d: &mut Dec<'_>) -> Result<Self, LinkError> {
        let part = Self {
            agent: d.str()?,
            pid: d.u32()?,
            total: d.u32()?,
            offset: d.u32()?,
            digest: d.key()?,
            data: d.bytes()?.to_vec(),
        };
        if !part.valid() {
            return Err(LinkError::Malformed("vt part"));
        }
        Ok(part)
    }

    fn valid(&self) -> bool {
        agent_id_fits(&self.agent)
            && self.pid != 0
            && self.total as usize <= VT_LIMIT
            && self.offset < self.total
            && (self.offset as usize).is_multiple_of(VT_CHUNK)
            && self.data.len() == VT_CHUNK.min((self.total - self.offset) as usize)
    }

    /// Reject a gap, overlap, different run or failed digest. A completed part owns the whole snapshot.
    pub fn receive(slot: &mut Option<Self>, mut part: Self) -> Result<bool, LinkError> {
        let mut next = slot.take();
        if !part.valid() {
            return Err(LinkError::Malformed("vt size"));
        }
        if part.offset == 0 {
            next = Some(part);
        } else if let Some(prefix) = next.as_mut().filter(|p| {
            p.agent == part.agent
                && p.pid == part.pid
                && p.total == part.total
                && p.digest == part.digest
                && p.data.len() == part.offset as usize
        }) {
            prefix.data.append(&mut part.data);
        } else {
            return Err(LinkError::Malformed("vt offset"));
        }
        let complete = next
            .as_ref()
            .is_some_and(|p| p.data.len() == p.total as usize);
        if complete
            && next
                .as_ref()
                .is_some_and(|p| vt_digest(&p.data) != p.digest)
        {
            return Err(LinkError::Malformed("vt digest"));
        }
        *slot = next;
        Ok(complete)
    }

    pub fn complete_for(&self, agent: &str, pid: u32) -> bool {
        self.agent == agent && self.pid == pid && self.data.len() == self.total as usize
    }
}

/// ADR-0160 Amendment A: what a confined start through the holder runs the agent on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepMode {
    /// A terminal: the image, the step's socket and the master travel beside `StartStep`.
    Terminal = 0,
    /// Pipes (an adapter or an ACP bridge): the image, the step's socket and the agent's stdin, stdout and stderr.
    Pipes = 1,
}

impl StepMode {
    fn from_u8(n: u8) -> Option<Self> {
        match n {
            0 => Some(Self::Terminal),
            1 => Some(Self::Pipes),
            _ => None,
        }
    }

    /// How many descriptors travel beside a `StartStep` of this mode: exactly these, or the start is refused.
    pub fn beside(self) -> usize {
        match self {
            Self::Terminal => 3,
            Self::Pipes => 5,
        }
    }
}

/// ADR-0160 Amendment D: the start a `StartKept` asks for, with the body of the start it mirrors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptStart {
    /// Mode 0: a terminal agent, the body of `StartAgent`.
    Terminal {
        start: StartRequest,
        pass_env: Option<String>,
    },
    /// Mode 1: an agent on pipes, the body of `StartPipe`.
    Pipes(StartPipeRequest),
}

impl KeptStart {
    /// The agent the start is for.
    pub fn agent(&self) -> &str {
        match self {
            Self::Terminal { start, .. } => &start.agent,
            Self::Pipes(start) => &start.agent,
        }
    }
}

/// ADR-0118 Amendment E: a run's report token as it travels on the link, the 32 bytes the node's hex token names. Never printed (its
/// `Debug` names no byte) and overwritten when dropped (best effort), so it reaches no log line through a frame's `Debug`.
///
/// Its `PartialEq` is not constant-time: tests compare tokens, production code never does (the node checks a report's token with
/// its own constant-time comparison, and `attach` matches a token to its terminal by agent and pid only).
#[derive(Clone, PartialEq, Eq)]
pub struct ReportToken([u8; PROOF_KEY_LEN]);

impl ReportToken {
    /// The token whose hex (64 digits, as the node makes them) is `hex`; `None` for anything else.
    pub fn from_hex(hex: &str) -> Option<Self> {
        let raw = hex.as_bytes();
        if raw.len() != PROOF_KEY_LEN * 2 {
            return None;
        }
        let digit = |c: u8| (c as char).to_digit(16).and_then(|d| u8::try_from(d).ok());
        let mut b = [0u8; PROOF_KEY_LEN];
        for (out, [hi, lo]) in b.iter_mut().zip(raw.as_chunks::<2>().0) {
            *out = digit(*hi)? << 4 | digit(*lo)?;
        }
        Some(Self(b))
    }

    /// The token as the node's hex (lowercase), what the agent's environment holds.
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|x| format!("{x:02x}")).collect()
    }

    pub fn from_bytes(b: [u8; PROOF_KEY_LEN]) -> Self {
        Self(b)
    }

    fn bytes(&self) -> &[u8; PROOF_KEY_LEN] {
        &self.0
    }
}

impl std::fmt::Debug for ReportToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ReportToken(..)")
    }
}

impl Drop for ReportToken {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

/// What a node sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    SaveVt(VtPart),
    Hello {
        version: u16,
    },
    /// Hand me the terminals: the holder ends its own reads, then sends each terminal and its buffer.
    Attach,
    Start(StartRequest),
    Resize {
        agent: String,
        cols: u16,
        rows: u16,
    },
    Signal {
        agent: String,
        signal: HeldSignal,
    },
    /// End the agent's process group (`SIGTERM`, or `SIGKILL` when `force`).
    Stop {
        agent: String,
        force: bool,
    },
    List,
    /// The node has taken an ended agent's status and output: the holder forgets it.
    Release {
        agent: String,
    },
    /// ADR-0093: start a program on pipes. Answered `PipeStarted`.
    StartPipe(StartPipeRequest),
    /// ADR-0162 (b), link version 4: `Start`, with the pipe descriptor beside the frame and the variable that names it in the agent.
    StartPassing {
        start: StartRequest,
        pass_env: String,
    },
    /// ADR-0162 (b), link version 4: `StartPipe`, with the pipe descriptor beside the frame and the variable that names it.
    StartPipePassing {
        start: StartPipeRequest,
        pass_env: String,
    },
    /// Version 5: starts a terminal agent, with a login descriptor if `pass_env` is present.
    StartAgent {
        start: StartRequest,
        pass_env: Option<String>,
    },
    /// ADR-0093: hand over every pipe agent with everything kept of its output (a replay); one `PipeData` each, then `AttachDone`.
    AttachPipes,
    /// ADR-0093: the pipe agent's output no node had yet. Answered `PipeData`.
    PipeRead {
        agent: String,
    },
    /// ADR-0093: one line (without its newline) for the pipe agent's input.
    PipeWrite {
        agent: String,
        line: Vec<u8>,
    },
    /// ADR-0137: sent right after `Hello` of [`LINK_VERSION_PROOF`]: the nonce the holder's proof must cover.
    Challenge {
        nonce: [u8; PROOF_KEY_LEN],
    },
    /// ADR-0160 Amendment A, link version 7 (Linux): run the node's own image as the confining step. No plan, argv or environment
    /// travels: the plan goes on the step's socket. Beside the frame: [`StepMode::beside`] descriptors. Answered `Spawned`.
    StartStep {
        agent: String,
        mode: StepMode,
        cols: u16,
        rows: u16,
    },
    /// ADR-0160 Amendment A, link version 7 (macOS): `StartAgent` whose argv already holds the Seatbelt profile, with the held
    /// folder, the master and the slave beside the frame (and the login's pipe when `pass_env` is present). Answered `Spawned`.
    StartConfined {
        start: StartRequest,
        pass_env: Option<String>,
    },
    /// ADR-0160 Amendment A, link version 7: the node checked the starting agent; the holder keeps it from now on. A terminal agent's
    /// final master travels beside the frame. Answered `Ok`.
    Keep {
        agent: String,
    },
    /// ADR-0160 Amendment D, link version 8 (Windows): start the agent suspended in a new kept job under `token`, a primary token the
    /// node put in the holder's table. Nothing travels beside the frame. Answered `SpawnedKept`.
    StartKept {
        start: KeptStart,
        token: u64,
    },
    /// ADR-0118 Amendment E, link version 9: the report token of the run the holder started on this link for `agent`, process `pid`.
    /// Answered `Ok`, or `Refused(BadRequest)` with nothing kept.
    RunToken {
        agent: String,
        pid: u32,
        token: ReportToken,
    },
}

impl Request {
    /// ADR-0160 Amendment A: how many descriptors must come beside a confined start, or `None` for a request that keeps the rule of
    /// every older one (at most one, the rest closed). `Keep`'s count depends on the start it keeps, so the holder checks it there.
    pub fn beside_expected(&self) -> Option<usize> {
        match self {
            Self::StartStep { mode, .. } => Some(mode.beside()),
            Self::StartConfined { pass_env, .. } => Some(3 + usize::from(pass_env.is_some())),
            Self::StartKept { .. } => Some(0),
            _ => None,
        }
    }

    /// Whether this request is one of the confined-start requests (link version 7, and `StartKept` of 8).
    pub fn confined(&self) -> bool {
        matches!(
            self,
            Self::StartStep { .. }
                | Self::StartConfined { .. }
                | Self::Keep { .. }
                | Self::StartKept { .. }
        )
    }

    /// The link version a request needs: 8 for `StartKept`, 7 for the other confined starts, and 1 for the rest (the holder refuses
    /// a tag of a later version than the link's `BadRequest`).
    pub fn version_needed(&self) -> u16 {
        match self {
            Self::RunToken { .. } => LINK_VERSION_TOKEN,
            Self::StartKept { .. } => LINK_VERSION_KEPT,
            r if r.confined() => LINK_VERSION_CONFINED,
            _ => LINK_VERSION,
        }
    }
}

/// What the holder answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    LoadVt(VtPart),
    HelloOk {
        version: u16,
        holder_pid: u32,
        holder_start: u64,
    },
    /// ADR-0137: `HelloOk` of [`LINK_VERSION_PROOF`], with the holder's proof ([`holder_proof`]) over the `Challenge`'s nonce.
    HelloOkProof {
        version: u16,
        holder_pid: u32,
        holder_start: u64,
        proof: [u8; PROOF_KEY_LEN],
    },
    Refused {
        code: Refusal,
        holder_version: u16,
    },
    Ok,
    /// An agent started; its terminal travels with this frame.
    Started {
        agent: String,
        pid: u32,
    },
    Agents(Vec<AgentInfo>),
    /// One held terminal; a running agent's terminal travels with this frame.
    Terminal(TerminalInfo),
    AttachDone {
        count: u32,
    },
    /// ADR-0093: a pipe agent started.
    PipeStarted {
        agent: String,
        pid: u32,
    },
    /// ADR-0093: a pipe agent's output.
    PipeData(PipeData),
    /// M2.6 (Windows, [`agora_platform::TERMINAL_IN_BAND`]): `Started` with the agent's terminal as a reference inside the frame
    /// ([`agora_platform::TerminalHandle::export_to`]). Never sent where a terminal travels beside the frame; there it is refused as
    /// an unknown tag would be.
    StartedRef {
        agent: String,
        pid: u32,
        terminal: Vec<u8>,
    },
    /// M2.6 (Windows): `Terminal` with a running agent's terminal as a reference inside the frame, as [`Self::StartedRef`].
    TerminalRef {
        info: TerminalInfo,
        terminal: Vec<u8>,
    },
    /// ADR-0160 Amendment A, link version 7: a confined start's step (or sandboxed program) runs as the holder's child; the agent is
    /// "starting" until `Keep`, in no list, and ended if the link closes first.
    Spawned {
        agent: String,
        pid: u32,
    },
    /// ADR-0160 Amendment D, link version 8 (Windows): a kept start's agent is created suspended in its job. `process` and `job` name
    /// handles the holder put in the node's table; `terminal` is a terminal reference as `StartedRef`'s (mode 0) or empty (mode 1).
    /// The agent is "starting" until `Keep`, in no list, and the holder ends it with its job if the link closes first.
    SpawnedKept {
        agent: String,
        pid: u32,
        process: u64,
        job: u64,
        job_name: LinkJobName,
        terminal: Vec<u8>,
    },
    /// ADR-0118 Amendment E, link version 9: in the answer to `Attach`, right before `agent`'s `Terminal` or `TerminalRef`, the report
    /// token the node gave for its running process `pid`.
    TerminalToken {
        agent: String,
        pid: u32,
        token: ReportToken,
    },
}

// ----- encoding -----

const T_HELLO: u8 = 1;
const T_ATTACH: u8 = 2;
const T_START: u8 = 3;
const T_RESIZE: u8 = 4;
const T_SIGNAL: u8 = 5;
const T_STOP: u8 = 6;
const T_LIST: u8 = 7;
const T_RELEASE: u8 = 8;
const T_START_PIPE: u8 = 9;
const T_ATTACH_PIPES: u8 = 10;
const T_PIPE_READ: u8 = 11;
const T_PIPE_WRITE: u8 = 12;
const T_CHALLENGE: u8 = 13;
const T_START_PASSING: u8 = 14;
const T_START_PIPE_PASSING: u8 = 15;
const T_START_AGENT: u8 = 16;
const T_SAVE_VT: u8 = 17;
const T_START_STEP: u8 = 18;
const T_START_CONFINED: u8 = 19;
const T_KEEP: u8 = 20;
const T_START_KEPT: u8 = 21;
const T_RUN_TOKEN: u8 = 22;
const T_TERMINAL_TOKEN: u8 = 79;
const T_LOAD_VT: u8 = 76;
const T_HELLO_OK: u8 = 64;
const T_REFUSED: u8 = 65;
const T_OK: u8 = 66;
const T_STARTED: u8 = 67;
const T_AGENTS: u8 = 68;
const T_TERMINAL: u8 = 69;
const T_ATTACH_DONE: u8 = 70;
const T_STARTED_REF: u8 = 73;
const T_TERMINAL_REF: u8 = 74;
const T_PIPE_STARTED: u8 = 71;
const T_PIPE_DATA: u8 = 72;
const T_HELLO_OK_PROOF: u8 = 75;
const T_SPAWNED: u8 = 77;
const T_SPAWNED_KEPT: u8 = 78;

#[derive(Default)]
struct Enc(Vec<u8>);

impl Enc {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn bool(&mut self, v: bool) {
        self.u8(u8::from(v));
    }
    fn bytes(&mut self, v: &[u8]) {
        // A length that does not fit is refused by `MAX_FRAME` at the frame; saturate rather than wrap.
        self.u32(u32::try_from(v.len()).unwrap_or(u32::MAX));
        self.0.extend_from_slice(v);
    }
    fn str(&mut self, v: &str) {
        self.bytes(v.as_bytes());
    }
    fn opt_str(&mut self, v: &Option<String>) {
        match v {
            Some(s) => {
                self.u8(1);
                self.str(s);
            }
            None => self.u8(0),
        }
    }
    fn opt_u64(&mut self, v: Option<u64>) {
        match v {
            Some(n) => {
                self.u8(1);
                self.u64(n);
            }
            None => self.u8(0),
        }
    }
    fn opt_i32(&mut self, v: Option<i32>) {
        match v {
            Some(n) => {
                self.u8(1);
                self.i32(n);
            }
            None => self.u8(0),
        }
    }
    fn state(&mut self, s: AgentState) {
        match s {
            AgentState::Running => self.u8(0),
            AgentState::Exited { code, signal } => {
                self.u8(1);
                self.opt_i32(code);
                self.opt_i32(signal);
            }
        }
    }
    fn info(&mut self, i: &AgentInfo) {
        self.str(&i.agent);
        self.u32(i.pid);
        self.state(i.state);
    }
    fn lines(&mut self, lines: &[Vec<u8>]) {
        self.u32(u32::try_from(lines.len()).unwrap_or(u32::MAX));
        for l in lines {
            self.bytes(l);
        }
    }
}

struct Dec<'a>(&'a [u8]);

impl<'a> Dec<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], LinkError> {
        if self.0.len() < n {
            return Err(LinkError::Malformed("frame (too short)"));
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Ok(head)
    }
    fn u8(&mut self) -> Result<u8, LinkError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, LinkError> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Result<u32, LinkError> {
        let b = self.take(4)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// A key or nonce of ADR-0137: exactly [`PROOF_KEY_LEN`] bytes, no length before them.
    fn key(&mut self) -> Result<[u8; PROOF_KEY_LEN], LinkError> {
        let mut k = [0u8; PROOF_KEY_LEN];
        k.copy_from_slice(self.take(PROOF_KEY_LEN)?);
        Ok(k)
    }

    fn u64(&mut self) -> Result<u64, LinkError> {
        let b = self.take(8)?;
        let mut a = [0u8; 8];
        a.copy_from_slice(b);
        Ok(u64::from_be_bytes(a))
    }
    fn i32(&mut self) -> Result<i32, LinkError> {
        let b = self.take(4)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn bool(&mut self) -> Result<bool, LinkError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(LinkError::Malformed("flag")),
        }
    }
    fn bytes(&mut self) -> Result<&'a [u8], LinkError> {
        let n = self.u32()? as usize;
        self.take(n)
    }
    fn str(&mut self) -> Result<String, LinkError> {
        String::from_utf8(self.bytes()?.to_vec()).map_err(|_| LinkError::Malformed("text"))
    }
    fn opt_str(&mut self) -> Result<Option<String>, LinkError> {
        if self.bool()? {
            Ok(Some(self.str()?))
        } else {
            Ok(None)
        }
    }
    fn opt_u64(&mut self) -> Result<Option<u64>, LinkError> {
        if self.bool()? {
            Ok(Some(self.u64()?))
        } else {
            Ok(None)
        }
    }
    fn opt_i32(&mut self) -> Result<Option<i32>, LinkError> {
        if self.bool()? {
            Ok(Some(self.i32()?))
        } else {
            Ok(None)
        }
    }
    /// A count that cannot be larger than what is left (every item takes at least one byte), so a lie cannot make a huge list.
    fn count(&mut self) -> Result<usize, LinkError> {
        let n = self.u32()? as usize;
        if n > self.0.len() {
            return Err(LinkError::Malformed("count"));
        }
        Ok(n)
    }
    fn state(&mut self) -> Result<AgentState, LinkError> {
        match self.u8()? {
            0 => Ok(AgentState::Running),
            1 => Ok(AgentState::Exited {
                code: self.opt_i32()?,
                signal: self.opt_i32()?,
            }),
            _ => Err(LinkError::Malformed("state")),
        }
    }
    fn info(&mut self) -> Result<AgentInfo, LinkError> {
        Ok(AgentInfo {
            agent: self.str()?,
            pid: self.u32()?,
            state: self.state()?,
        })
    }
    fn lines(&mut self) -> Result<Vec<Vec<u8>>, LinkError> {
        let mut v = Vec::new();
        for _ in 0..self.count()? {
            v.push(self.bytes()?.to_vec());
        }
        Ok(v)
    }
    fn done(&self) -> Result<(), LinkError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(LinkError::Malformed("frame (trailing bytes)"))
        }
    }
}

fn signal_code(s: HeldSignal) -> u8 {
    match s {
        HeldSignal::Interrupt => 1,
        HeldSignal::Terminate => 2,
        HeldSignal::Kill => 3,
        HeldSignal::Hangup => 4,
    }
}

fn signal_from(n: u8) -> Result<HeldSignal, LinkError> {
    Ok(match n {
        1 => HeldSignal::Interrupt,
        2 => HeldSignal::Terminate,
        3 => HeldSignal::Kill,
        4 => HeldSignal::Hangup,
        _ => return Err(LinkError::Malformed("signal")),
    })
}

impl Request {
    /// The frame's payload: its tag and body (no length).
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::default();
        match self {
            Self::Hello { version } => {
                e.u8(T_HELLO);
                e.u16(*version);
            }
            Self::SaveVt(part) => {
                e.u8(T_SAVE_VT);
                part.put(&mut e);
            }
            Self::Attach => e.u8(T_ATTACH),
            Self::Start(s) => {
                e.u8(T_START);
                encode_start(&mut e, s);
            }
            Self::StartPassing { start, pass_env } => {
                e.u8(T_START_PASSING);
                encode_start(&mut e, start);
                e.str(pass_env);
            }
            Self::StartPipePassing { start, pass_env } => {
                e.u8(T_START_PIPE_PASSING);
                encode_start_pipe(&mut e, start);
                e.str(pass_env);
            }
            Self::StartAgent { start, pass_env } => {
                e.u8(T_START_AGENT);
                encode_start(&mut e, start);
                e.opt_str(pass_env);
            }
            Self::Resize { agent, cols, rows } => {
                e.u8(T_RESIZE);
                e.str(agent);
                e.u16(*cols);
                e.u16(*rows);
            }
            Self::Signal { agent, signal } => {
                e.u8(T_SIGNAL);
                e.str(agent);
                e.u8(signal_code(*signal));
            }
            Self::Stop { agent, force } => {
                e.u8(T_STOP);
                e.str(agent);
                e.bool(*force);
            }
            Self::List => e.u8(T_LIST),
            Self::Release { agent } => {
                e.u8(T_RELEASE);
                e.str(agent);
            }
            Self::StartPipe(s) => {
                e.u8(T_START_PIPE);
                encode_start_pipe(&mut e, s);
            }
            Self::AttachPipes => e.u8(T_ATTACH_PIPES),
            Self::PipeRead { agent } => {
                e.u8(T_PIPE_READ);
                e.str(agent);
            }
            Self::PipeWrite { agent, line } => {
                e.u8(T_PIPE_WRITE);
                e.str(agent);
                e.bytes(line);
            }
            Self::Challenge { nonce } => {
                e.u8(T_CHALLENGE);
                e.0.extend_from_slice(nonce);
            }
            Self::StartStep {
                agent,
                mode,
                cols,
                rows,
            } => {
                e.u8(T_START_STEP);
                e.str(agent);
                e.u8(*mode as u8);
                e.u16(*cols);
                e.u16(*rows);
            }
            Self::StartConfined { start, pass_env } => {
                e.u8(T_START_CONFINED);
                encode_start(&mut e, start);
                e.opt_str(pass_env);
            }
            Self::Keep { agent } => {
                e.u8(T_KEEP);
                e.str(agent);
            }
            Self::StartKept { start, token } => {
                e.u8(T_START_KEPT);
                match start {
                    KeptStart::Terminal { start, pass_env } => {
                        e.u8(0);
                        encode_start(&mut e, start);
                        e.opt_str(pass_env);
                    }
                    KeptStart::Pipes(start) => {
                        e.u8(1);
                        encode_start_pipe(&mut e, start);
                    }
                }
                e.u64(*token);
            }
            Self::RunToken { agent, pid, token } => {
                e.u8(T_RUN_TOKEN);
                e.str(agent);
                e.u32(*pid);
                e.0.extend_from_slice(token.bytes());
            }
        }
        e.0
    }

    pub fn decode(payload: &[u8]) -> Result<Self, LinkError> {
        let mut d = Dec(payload);
        let r = match d.u8()? {
            T_HELLO => Self::Hello { version: d.u16()? },
            T_SAVE_VT => Self::SaveVt(VtPart::get(&mut d)?),
            T_ATTACH => Self::Attach,
            T_START => Self::Start(decode_start(&mut d)?),
            T_START_PASSING => Self::StartPassing {
                start: decode_start(&mut d)?,
                pass_env: d.str()?,
            },
            T_START_PIPE_PASSING => Self::StartPipePassing {
                start: decode_start_pipe(&mut d)?,
                pass_env: d.str()?,
            },
            T_START_AGENT => Self::StartAgent {
                start: decode_start(&mut d)?,
                pass_env: d.opt_str()?,
            },
            T_RESIZE => Self::Resize {
                agent: d.str()?,
                cols: d.u16()?,
                rows: d.u16()?,
            },
            T_SIGNAL => Self::Signal {
                agent: d.str()?,
                signal: signal_from(d.u8()?)?,
            },
            T_STOP => Self::Stop {
                agent: d.str()?,
                force: d.bool()?,
            },
            T_LIST => Self::List,
            T_RELEASE => Self::Release { agent: d.str()? },
            T_START_PIPE => Self::StartPipe(decode_start_pipe(&mut d)?),
            T_ATTACH_PIPES => Self::AttachPipes,
            T_PIPE_READ => Self::PipeRead { agent: d.str()? },
            T_PIPE_WRITE => Self::PipeWrite {
                agent: d.str()?,
                line: d.bytes()?.to_vec(),
            },
            T_CHALLENGE => Self::Challenge { nonce: d.key()? },
            T_START_STEP => {
                let agent = d.str()?;
                if !agent_id_fits(&agent) {
                    return Err(LinkError::Malformed("agent id"));
                }
                Self::StartStep {
                    agent,
                    mode: StepMode::from_u8(d.u8()?).ok_or(LinkError::Malformed("step mode"))?,
                    cols: d.u16()?,
                    rows: d.u16()?,
                }
            }
            T_START_CONFINED => Self::StartConfined {
                start: decode_start(&mut d)?,
                pass_env: d.opt_str()?,
            },
            T_KEEP => {
                let agent = d.str()?;
                if !agent_id_fits(&agent) {
                    return Err(LinkError::Malformed("agent id"));
                }
                Self::Keep { agent }
            }
            T_START_KEPT => {
                let start = match d.u8()? {
                    0 => KeptStart::Terminal {
                        start: decode_start(&mut d)?,
                        pass_env: d.opt_str()?,
                    },
                    1 => KeptStart::Pipes(decode_start_pipe(&mut d)?),
                    _ => return Err(LinkError::Malformed("kept mode")),
                };
                if !agent_id_fits(start.agent()) {
                    return Err(LinkError::Malformed("agent id"));
                }
                Self::StartKept {
                    start,
                    token: d.u64()?,
                }
            }
            T_RUN_TOKEN => {
                let agent = d.str()?;
                if !agent_id_fits(&agent) {
                    return Err(LinkError::Malformed("agent id"));
                }
                Self::RunToken {
                    agent,
                    pid: d.u32()?,
                    token: ReportToken(d.key()?),
                }
            }
            _ => return Err(LinkError::Malformed("request (unknown tag)")),
        };
        d.done()?;
        Ok(r)
    }
}

fn encode_start(e: &mut Enc, s: &StartRequest) {
    e.str(&s.agent);
    e.u32(u32::try_from(s.argv.len()).unwrap_or(u32::MAX));
    for a in &s.argv {
        e.str(a);
    }
    e.opt_str(&s.cwd);
    e.u32(u32::try_from(s.env.len()).unwrap_or(u32::MAX));
    for (k, v) in &s.env {
        e.str(k);
        e.str(v);
    }
    e.u32(u32::try_from(s.env_remove.len()).unwrap_or(u32::MAX));
    for r in &s.env_remove {
        e.str(r);
    }
    e.u16(s.cols);
    e.u16(s.rows);
    e.opt_u64(s.cpu_seconds);
    e.opt_u64(s.memory_bytes);
}

fn encode_start_pipe(e: &mut Enc, s: &StartPipeRequest) {
    e.str(&s.agent);
    e.u32(u32::try_from(s.argv.len()).unwrap_or(u32::MAX));
    for a in &s.argv {
        e.str(a);
    }
    e.opt_str(&s.cwd);
    e.u32(u32::try_from(s.env.len()).unwrap_or(u32::MAX));
    for (k, v) in &s.env {
        e.str(k);
        e.str(v);
    }
}

fn decode_start(d: &mut Dec<'_>) -> Result<StartRequest, LinkError> {
    let agent = d.str()?;
    let mut argv = Vec::new();
    for _ in 0..d.count()? {
        argv.push(d.str()?);
    }
    let cwd = d.opt_str()?;
    let mut env = Vec::new();
    for _ in 0..d.count()? {
        env.push((d.str()?, d.str()?));
    }
    let mut env_remove = Vec::new();
    for _ in 0..d.count()? {
        env_remove.push(d.str()?);
    }
    Ok(StartRequest {
        agent,
        argv,
        cwd,
        env,
        env_remove,
        cols: d.u16()?,
        rows: d.u16()?,
        cpu_seconds: d.opt_u64()?,
        memory_bytes: d.opt_u64()?,
    })
}

fn decode_start_pipe(d: &mut Dec<'_>) -> Result<StartPipeRequest, LinkError> {
    let agent = d.str()?;
    let mut argv = Vec::new();
    for _ in 0..d.count()? {
        argv.push(d.str()?);
    }
    let cwd = d.opt_str()?;
    let mut env = Vec::new();
    for _ in 0..d.count()? {
        env.push((d.str()?, d.str()?));
    }
    Ok(StartPipeRequest {
        agent,
        argv,
        cwd,
        env,
    })
}

impl Reply {
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Enc::default();
        match self {
            Self::HelloOk {
                version,
                holder_pid,
                holder_start,
            } => {
                e.u8(T_HELLO_OK);
                e.u16(*version);
                e.u32(*holder_pid);
                e.u64(*holder_start);
            }
            Self::HelloOkProof {
                version,
                holder_pid,
                holder_start,
                proof,
            } => {
                e.u8(T_HELLO_OK_PROOF);
                e.u16(*version);
                e.u32(*holder_pid);
                e.u64(*holder_start);
                e.0.extend_from_slice(proof);
            }
            Self::Refused {
                code,
                holder_version,
            } => {
                e.u8(T_REFUSED);
                e.u8(*code as u8);
                e.u16(*holder_version);
            }
            Self::LoadVt(part) => {
                e.u8(T_LOAD_VT);
                part.put(&mut e);
            }
            Self::Ok => e.u8(T_OK),
            Self::Started { agent, pid } => {
                e.u8(T_STARTED);
                e.str(agent);
                e.u32(*pid);
            }
            Self::Agents(list) => {
                e.u8(T_AGENTS);
                e.u32(u32::try_from(list.len()).unwrap_or(u32::MAX));
                for i in list {
                    e.info(i);
                }
            }
            Self::Terminal(t) => {
                e.u8(T_TERMINAL);
                e.info(&t.info);
                e.bool(t.buffer_dropped);
                e.bytes(&t.buffer);
            }
            Self::AttachDone { count } => {
                e.u8(T_ATTACH_DONE);
                e.u32(*count);
            }
            Self::PipeStarted { agent, pid } => {
                e.u8(T_PIPE_STARTED);
                e.str(agent);
                e.u32(*pid);
            }
            Self::PipeData(p) => {
                e.u8(T_PIPE_DATA);
                e.info(&p.info);
                e.u64(p.dropped);
                e.bool(p.eof);
                e.lines(&p.seen);
                e.lines(&p.fresh);
            }
            Self::StartedRef {
                agent,
                pid,
                terminal,
            } => {
                e.u8(T_STARTED_REF);
                e.str(agent);
                e.u32(*pid);
                e.bytes(terminal);
            }
            Self::TerminalRef { info, terminal } => {
                e.u8(T_TERMINAL_REF);
                e.info(&info.info);
                e.bool(info.buffer_dropped);
                e.bytes(&info.buffer);
                e.bytes(terminal);
            }
            Self::Spawned { agent, pid } => {
                e.u8(T_SPAWNED);
                e.str(agent);
                e.u32(*pid);
            }
            Self::SpawnedKept {
                agent,
                pid,
                process,
                job,
                job_name,
                terminal,
            } => {
                e.u8(T_SPAWNED_KEPT);
                e.str(agent);
                e.u32(*pid);
                e.u64(*process);
                e.u64(*job);
                e.str(job_name.as_str());
                e.bytes(terminal);
            }
            Self::TerminalToken { agent, pid, token } => {
                e.u8(T_TERMINAL_TOKEN);
                e.str(agent);
                e.u32(*pid);
                e.0.extend_from_slice(token.bytes());
            }
        }
        e.0
    }

    pub fn decode(payload: &[u8]) -> Result<Self, LinkError> {
        let mut d = Dec(payload);
        let r = match d.u8()? {
            T_HELLO_OK => Self::HelloOk {
                version: d.u16()?,
                holder_pid: d.u32()?,
                holder_start: d.u64()?,
            },
            T_HELLO_OK_PROOF => Self::HelloOkProof {
                version: d.u16()?,
                holder_pid: d.u32()?,
                holder_start: d.u64()?,
                proof: d.key()?,
            },
            T_REFUSED => Self::Refused {
                code: Refusal::from_u8(d.u8()?).ok_or(LinkError::Malformed("refusal"))?,
                holder_version: d.u16()?,
            },
            T_LOAD_VT => Self::LoadVt(VtPart::get(&mut d)?),
            T_OK => Self::Ok,
            T_STARTED => Self::Started {
                agent: d.str()?,
                pid: d.u32()?,
            },
            T_AGENTS => {
                let mut list = Vec::new();
                for _ in 0..d.count()? {
                    list.push(d.info()?);
                }
                Self::Agents(list)
            }
            T_TERMINAL => Self::Terminal(TerminalInfo {
                info: d.info()?,
                buffer_dropped: d.bool()?,
                buffer: d.bytes()?.to_vec(),
            }),
            T_ATTACH_DONE => Self::AttachDone { count: d.u32()? },
            T_PIPE_STARTED => Self::PipeStarted {
                agent: d.str()?,
                pid: d.u32()?,
            },
            T_PIPE_DATA => Self::PipeData(PipeData {
                info: d.info()?,
                dropped: d.u64()?,
                eof: d.bool()?,
                seen: d.lines()?,
                fresh: d.lines()?,
            }),
            // Where a terminal travels beside the frame, these are refused as an unknown tag is (spec: "Terminals inside the frame").
            T_STARTED_REF if agora_platform::TERMINAL_IN_BAND => Self::StartedRef {
                agent: d.str()?,
                pid: d.u32()?,
                terminal: terminal_ref(&mut d)?,
            },
            T_TERMINAL_REF if agora_platform::TERMINAL_IN_BAND => Self::TerminalRef {
                info: TerminalInfo {
                    info: d.info()?,
                    buffer_dropped: d.bool()?,
                    buffer: d.bytes()?.to_vec(),
                },
                terminal: terminal_ref(&mut d)?,
            },
            T_SPAWNED => Self::Spawned {
                agent: d.str()?,
                pid: d.u32()?,
            },
            // As `StartedRef`: its handles and reference mean something only where terminals travel inside the frame (Windows).
            T_SPAWNED_KEPT if agora_platform::TERMINAL_IN_BAND => {
                let agent = d.str()?;
                if !agent_id_fits(&agent) {
                    return Err(LinkError::Malformed("agent id"));
                }
                let pid = d.u32()?;
                let process = d.u64()?;
                let job = d.u64()?;
                let job_name = d.str()?;
                if !kept_job_name_fits(&job_name) {
                    return Err(LinkError::Malformed("job name"));
                }
                // Empty for a start on pipes; otherwise a terminal reference within its bound.
                let terminal = d.bytes()?;
                if terminal.len() > agora_platform::TERMINAL_REF_MAX {
                    return Err(LinkError::Malformed("terminal reference (size)"));
                }
                Self::SpawnedKept {
                    agent,
                    pid,
                    process,
                    job,
                    job_name: job_name.into(),
                    terminal: terminal.to_vec(),
                }
            }
            T_TERMINAL_TOKEN => {
                let agent = d.str()?;
                if !agent_id_fits(&agent) {
                    return Err(LinkError::Malformed("agent id"));
                }
                Self::TerminalToken {
                    agent,
                    pid: d.u32()?,
                    token: ReportToken(d.key()?),
                }
            }
            _ => return Err(LinkError::Malformed("reply (unknown tag)")),
        };
        d.done()?;
        Ok(r)
    }
}

/// A terminal reference (M2.6): opaque bytes, at most [`agora_platform::TERMINAL_REF_MAX`], refused before anything reads them when
/// longer.
fn terminal_ref(d: &mut Dec<'_>) -> Result<Vec<u8>, LinkError> {
    let t = d.bytes()?;
    if t.is_empty() || t.len() > agora_platform::TERMINAL_REF_MAX {
        return Err(LinkError::Malformed("terminal reference (size)"));
    }
    Ok(t.to_vec())
}

// ----- frames -----

/// Sends one frame (`payload` is a tag and body), with `terminal` attached to its first bytes when given. It ends within
/// [`FRAME_TIMEOUT`] whatever the stream's write timeout was, and leaves that at [`WRITE_SLICE`].
pub fn write_frame(
    stream: &mut LocalStream,
    payload: &[u8],
    terminal: Option<&TerminalHandle>,
) -> Result<(), LinkError> {
    write_frame_beside(stream, payload, terminal.as_slice())
}

/// [`write_frame`] with several descriptors attached to the frame's first bytes (ADR-0160 Amendment A: a confined start's image,
/// step socket and terminal or pipes), at most [`agora_platform::MAX_BESIDE`].
pub fn write_frame_beside(
    stream: &mut LocalStream,
    payload: &[u8],
    beside: &[&TerminalHandle],
) -> Result<(), LinkError> {
    if beside.len() > agora_platform::MAX_BESIDE {
        return Err(LinkError::Malformed("frame (descriptors)"));
    }
    if payload.is_empty() || payload.len() > MAX_FRAME {
        return Err(LinkError::Malformed("frame (size)"));
    }
    let mut frame = Vec::with_capacity(4 + payload.len());
    frame.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    frame.extend_from_slice(payload);
    let began = Instant::now();
    // Each blocked send waits at most a slice, whatever the stream's own write timeout was: with none, or a longer one, a send begun
    // before the frame's last slices could block past its deadline. Not failed for this, as below.
    let _ = stream.set_write_timeout(Some(WRITE_SLICE));
    // In the frame's last slice each send waits only for what is left of its time (and the slice is put back after).
    let mut capped = false;
    let result = send_frame(stream, &frame, beside, began, &mut capped);
    if capped {
        // A frame that went whole is not failed for this: the peer may have closed right after taking it (macOS then refuses the
        // option, EINVAL). A timeout left short only makes the next frame's sends wake more often; each still waits for its frame's
        // time (`budget`).
        let _ = stream.set_write_timeout(Some(WRITE_SLICE));
    }
    result
}

/// [`write_frame`]'s sends, each started only while the frame has time left and allowed to wait no longer than that time.
fn send_frame(
    stream: &mut LocalStream,
    frame: &[u8],
    beside: &[&TerminalHandle],
    began: Instant,
    capped: &mut bool,
) -> Result<(), LinkError> {
    let mut sent = 0;
    if !beside.is_empty() {
        // The descriptors go with the first byte that goes; the rest follows plainly. A send that timed out sent nothing (nor the
        // descriptors): it is tried again until the frame's time is up, as a plain send is. One descriptor goes as it always went.
        loop {
            if !budget(stream, began, capped)? {
                continue;
            }
            let went = match beside {
                [one] => stream.send_with_terminal(piece(frame), Some(one)),
                many => stream.send_with_descriptors(piece(frame), many),
            };
            match went {
                Ok(0) => return Err(LinkError::Closed),
                Ok(n) => {
                    sent = n;
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if timed_out(&e) => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
    while sent < frame.len() {
        if !budget(stream, began, capped)? {
            continue;
        }
        match stream.write(piece(&frame[sent..])) {
            Ok(0) => return Err(LinkError::Closed),
            Ok(n) => sent += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) if timed_out(&e) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Most bytes one send is given, so that each send waits at most once and the frame's deadline holds whatever the socket's buffer.
/// A blocking send waits its write timeout afresh for each kernel buffer it allocates (measured: a whole-frame send ran to 5.4 s
/// against a 5 s limit). On Linux a Unix stream send splits into buffers of at most `SO_SNDBUF / 2 - 64` bytes, and `SO_SNDBUF` is
/// never below `SOCK_MIN_SNDBUF` (2 * (2048 + sizeof(sk_buff)), about 4.5 KiB: buffers of at least about 2.2 KiB), so 2 KiB is one
/// buffer even at the smallest size. A 4 MiB frame, the largest, is 2048 sends.
const SEND_PIECE: usize = 2 << 10;

fn piece(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.len().min(SEND_PIECE)]
}

/// Before a send: a timeout error when the frame's [`FRAME_TIMEOUT`] is spent. In the frame's last two [`WRITE_SLICE`]s the stream
/// is first waited on for writability (`LocalStream::wait_writable`, `poll` on Unix) for at most a slice and what is left: a timed
/// `poll` ends on time, where a socket's own write timeout fires late (a 1 s one by 24-27 ms, measured on Linux, so a send begun with just
/// over a slice left could end past the deadline), and a send of one [`SEND_PIECE`] into room does not wait. In the last slice the stream's
/// write timeout is also cut to what is left after the wait, as a bound where a send waits still (room for less than a piece, or
/// Windows, where the pipe is not polled). Earlier sends are not polled: `poll` reports room only once three quarters of a Unix
/// socket's buffer are free, which halves the rate of a large frame to a reader that keeps up (measured). `Ok(false)`: not writable
/// yet, so no send now (the caller asks again, which ends the frame when its time is spent).
fn budget(stream: &LocalStream, began: Instant, capped: &mut bool) -> Result<bool, LinkError> {
    let left = frame_left(began)?;
    if left >= 2 * WRITE_SLICE {
        return Ok(true);
    }
    if !stream.wait_writable(left.min(WRITE_SLICE))? {
        return Ok(false);
    }
    // What is left after the wait: the send's own bound is that, not what was left before it.
    let left = frame_left(began)?;
    if left < WRITE_SLICE {
        stream.set_write_timeout(Some(left))?;
        *capped = true;
    }
    Ok(true)
}

/// What is left of the [`FRAME_TIMEOUT`] of a frame that began at `began`; a timeout error when nothing is.
fn frame_left(began: Instant) -> Result<Duration, LinkError> {
    let left = FRAME_TIMEOUT.saturating_sub(began.elapsed());
    if left.is_zero() {
        return Err(LinkError::Io(io::Error::from(io::ErrorKind::TimedOut)));
    }
    Ok(left)
}

fn timed_out(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// A frame's payload (tag and body) and the terminal that came with it.
pub type Frame = (Vec<u8>, Option<TerminalHandle>);

/// ADR-0160 Amendment A: a frame's payload and every descriptor that came with it, in the order sent.
pub type FrameBeside = (Vec<u8>, Vec<TerminalHandle>);

/// Reads one frame: its payload and the terminal that came with it. `Ok(None)` when no frame began within `wait` (not zero). A frame
/// begun must end within [`FRAME_TIMEOUT`]: each later receive waits at most what is left of that time and at most a
/// [`WRITE_SLICE`] (and never more than `wait`), and a frame whose last bytes came after it is refused too. The read timeout is set here, so the stream's own is not
/// used. Reads are in exact sizes (the 4-byte length, then the payload), so a terminal sent with one frame is never taken for the
/// next one's.
pub fn read_frame(stream: &mut LocalStream, wait: Duration) -> Result<Option<Frame>, LinkError> {
    // The first descriptor is kept, as it always was; any others are closed as they are dropped here.
    Ok(read_frame_at(stream, wait, &Instant::now)?
        .map(|(payload, beside)| (payload, beside.into_iter().next())))
}

/// [`read_frame`] keeping every descriptor that came with the frame (ADR-0160 Amendment A). The caller counts them against what the
/// request says ([`Request::beside_expected`]) and closes (drops) them all on any other number.
pub fn read_frame_beside(
    stream: &mut LocalStream,
    wait: Duration,
) -> Result<Option<FrameBeside>, LinkError> {
    read_frame_at(stream, wait, &Instant::now)
}

/// [`read_frame`] with its clock given, so a test can say when the frame's time ran out (#1089).
fn read_frame_at(
    stream: &mut LocalStream,
    wait: Duration,
    now: &dyn Fn() -> Instant,
) -> Result<Option<FrameBeside>, LinkError> {
    let mut beside: Vec<TerminalHandle> = Vec::new();
    let mut set = None;
    let mut head = [0u8; 4];
    let mut have = 0;
    let mut began: Option<Instant> = None;
    while have < head.len() {
        receive_budget(stream, wait, began, now, &mut set)?;
        match stream.recv_with_descriptors(&mut head[have..]) {
            Ok((0, _)) => return Err(LinkError::Closed),
            Ok((n, t)) => {
                have += n;
                let b = *began.get_or_insert_with(now);
                keep_beside(&mut beside, t);
                past_deadline(b, now())?;
            }
            // Before the frame: nothing came. Within it: the next receive's budget says whether there is time left.
            Err(e) if timed_out(&e) && began.is_none() => return Ok(None),
            Err(e) if timed_out(&e) => {}
            Err(e) => return Err(e.into()),
        }
    }
    let len = u32::from_be_bytes(head) as usize;
    if len == 0 || len > MAX_FRAME {
        return Err(LinkError::Malformed("frame (size)"));
    }
    let began = began.unwrap_or_else(now);
    let mut payload = vec![0u8; len];
    let mut have = 0;
    while have < len {
        receive_budget(stream, wait, Some(began), now, &mut set)?;
        match stream.recv_with_descriptors(&mut payload[have..]) {
            Ok((0, _)) => return Err(LinkError::Closed),
            Ok((n, t)) => {
                have += n;
                keep_beside(&mut beside, t);
                // Also after the receive that completes the frame: its last bytes must have come in time.
                past_deadline(began, now())?;
            }
            Err(e) if timed_out(&e) => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(Some((payload, beside)))
}

/// Adds what came with one receive to a frame's descriptors, keeping at most one more than [`agora_platform::MAX_BESIDE`] (so a
/// count above it is still seen as wrong) and closing the rest at once: a peer that sends descriptors with every piece of a large
/// frame never makes this process hold more than that many (ADR-0160 Amendment A, agent-224's descriptor guard).
fn keep_beside(beside: &mut Vec<TerminalHandle>, came: Vec<TerminalHandle>) {
    for t in came {
        if beside.len() <= agora_platform::MAX_BESIDE {
            beside.push(t);
        }
    }
}

/// Before a receive: its read timeout is `wait` until the frame began, then what is left of the frame's time, at most a
/// [`WRITE_SLICE`] as for a send (a long kernel timeout fires late: on Linux one of about 5 s ran up to 0.3 s past it) and at most
/// `wait`; a timeout error once that time is spent. `set` is the timeout last set, so an unchanged one is not set again.
fn receive_budget(
    stream: &LocalStream,
    wait: Duration,
    began: Option<Instant>,
    now: &dyn Fn() -> Instant,
    set: &mut Option<Duration>,
) -> Result<(), LinkError> {
    let timeout = receive_timeout(wait, began, now)?;
    receive_budget_with(timeout, set, |t| stream.set_read_timeout_or_closed(Some(t)))
}

/// [`receive_budget`]'s last step, with the call that sets the stream's read timeout given (so a test can answer as macOS does).
fn receive_budget_with(
    timeout: Duration,
    set: &mut Option<Duration>,
    set_timeout: impl FnOnce(Duration) -> io::Result<ReadTimeout>,
) -> Result<(), LinkError> {
    if *set != Some(timeout) {
        // A peer that has shut the connection (macOS refuses a new timeout then) is not an error here: a receive returns what is
        // buffered or the end at once, so it cannot wait, and the frame's time is still checked. Any other failure is one.
        if set_timeout(timeout)? == ReadTimeout::Set {
            *set = Some(timeout);
        }
    }
    Ok(())
}

/// The read timeout for the next receive (see [`receive_budget`]), or a timeout error when the frame's time is spent.
fn receive_timeout(
    wait: Duration,
    began: Option<Instant>,
    now: &dyn Fn() -> Instant,
) -> Result<Duration, LinkError> {
    let timeout = match began {
        None => wait,
        Some(b) => {
            let left = FRAME_TIMEOUT.saturating_sub(now().saturating_duration_since(b));
            if left.is_zero() {
                return Err(LinkError::Io(io::Error::from(io::ErrorKind::TimedOut)));
            }
            left.min(WRITE_SLICE).min(wait)
        }
    };
    if timeout.is_zero() {
        return Err(LinkError::Io(io::Error::from(io::ErrorKind::TimedOut)));
    }
    Ok(timeout)
}

/// A timeout error when the frame that began at `began` is past its [`FRAME_TIMEOUT`] at `now`.
fn past_deadline(began: Instant, now: Instant) -> Result<(), LinkError> {
    if now.saturating_duration_since(began) > FRAME_TIMEOUT {
        return Err(LinkError::Io(io::Error::from(io::ErrorKind::TimedOut)));
    }
    Ok(())
}

/// M2.6: a reply whose terminal came inside the frame becomes the reply it stands for and the terminal, imported into this process,
/// so the rest of the node sees what a terminal sent beside the frame gives. A reference that does not import closes the link
/// (`Malformed`); nothing of it is closed (`TerminalHandle::import`).
fn in_band(
    reply: Reply,
    beside: Option<TerminalHandle>,
) -> Result<(Reply, Option<TerminalHandle>), LinkError> {
    let import = |t: &[u8]| {
        TerminalHandle::import(t).map_err(|_| LinkError::Malformed("terminal reference"))
    };
    match reply {
        Reply::StartedRef {
            agent,
            pid,
            terminal,
        } => Ok((Reply::Started { agent, pid }, Some(import(&terminal)?))),
        Reply::TerminalRef { info, terminal } => {
            Ok((Reply::Terminal(info), Some(import(&terminal)?)))
        }
        other => Ok((other, beside)),
    }
}

/// ADR-0118 Amendment E: the report token the node keeps for the terminal of `info`: the one the frame right before announced
/// (`waiting`), only for the same agent and process, and only when the terminal itself came.
fn token_for(
    waiting: Option<(String, u32, ReportToken)>,
    info: &AgentInfo,
    terminal: bool,
) -> Option<ReportToken> {
    waiting
        .filter(|(agent, pid, _)| terminal && *agent == info.agent && *pid == info.pid)
        .map(|(_, _, t)| t)
}

// ----- the node's client -----

/// One terminal `Attach` handed over: what it is, what was buffered, and (for a running agent) the terminal itself.
#[derive(Debug)]
pub struct Held {
    pub snapshot: Option<Vec<u8>>,
    pub info: TerminalInfo,
    pub terminal: Option<TerminalHandle>,
    /// ADR-0118 Amendment E: the report token the holder handed back for this running process (link version 9), right before its
    /// terminal and for the same agent and pid; `None` otherwise.
    pub token: Option<ReportToken>,
}

/// ADR-0160 Amendment D (t-11636 slice 4a): a kept start the holder made and the node has not kept yet: the suspended agent's pid, its
/// process and job (checked by kind, for decision 2's check, and closed when this is dropped), the kept job's name, and its terminal.
pub struct KeptSpawn {
    pub pid: u32,
    pub copies: agora_platform::KeptCopies,
    pub job_name: String,
    pub terminal: TerminalHandle,
}

impl std::fmt::Debug for KeptSpawn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the kept job's name (agent-249's M3 of the 4b B+C read).
        f.debug_struct("KeptSpawn")
            .field("pid", &self.pid)
            .finish_non_exhaustive()
    }
}

/// How long the node waits for the holder's answer to begin.
const REPLY_WAIT: Duration = Duration::from_secs(10);
/// How often a hello that waits on ([`Client::connect_while`]) is asked whether it still should.
const LOOK_WAIT: Duration = Duration::from_millis(200);

/// Room asked for on the node's side of the link. A holder that reads nothing for a while must still take a whole start (its command and
/// environment), so that the node waits for the answer ([`LinkError::Late`], ADR-0202); a frame that does not go out within
/// [`FRAME_TIMEOUT`] costs the link and its agents. Measured with [`SEND_PIECE`] pieces to a peer that reads nothing: Linux takes about
/// 98 KiB by default and 964 KiB with this.
const REQUEST_ROOM: usize = 1 << 20;

/// ADR-0202 decision 1: what the answer the holder still owes is about, and so what must be done with it when it comes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Owed {
    /// Its answer changes nothing the node keeps.
    #[default]
    Nothing,
    /// A start of this agent, or its `Keep`: already reported as failed, so an agent that did start is ended.
    Start(String),
    /// This pipe agent's output: the holder counts the lines as given, so they go to its reader.
    PipeRead(String),
    /// One line of this pipe agent's input.
    PipeWrite(String),
}

impl Owed {
    fn of(request: &Request) -> Self {
        match request {
            Request::Start(s) => Self::Start(s.agent.clone()),
            Request::StartPassing { start, .. }
            | Request::StartAgent { start, .. }
            | Request::StartConfined { start, .. } => Self::Start(start.agent.clone()),
            Request::StartPipe(s) | Request::StartPipePassing { start: s, .. } => {
                Self::Start(s.agent.clone())
            }
            Request::StartKept {
                start: KeptStart::Terminal { start, .. },
                ..
            } => Self::Start(start.agent.clone()),
            Request::StartStep { agent, .. } | Request::Keep { agent } => {
                Self::Start(agent.clone())
            }
            Request::PipeRead { agent } => Self::PipeRead(agent.clone()),
            Request::PipeWrite { agent, .. } => Self::PipeWrite(agent.clone()),
            _ => Self::Nothing,
        }
    }
}

/// ADR-0202 decision 1: the owed answer, once it came.
pub enum Late {
    /// Nothing to do: a refusal, or an answer about nothing the node keeps.
    Nothing,
    /// This agent was started or kept by a request the node reported as failed.
    Started(String),
    Lines(String, PipeData),
    /// Whether the holder took the line.
    Written(String, bool),
}

/// A node's connection to its holder.
pub struct Client {
    stream: LocalStream,
    /// What the last request was about; after [`LinkError::Late`], what the holder's next answer is about.
    owed: Owed,
    /// The holder's own process (pid and start time): what the ledger records (decision 9) and the node watches (decision 8).
    pub holder_pid: u32,
    pub holder_start: u64,
    /// The version spoken on this link: [`LINK_VERSION_PIPES`] when the holder keeps pipe agents too, else [`LINK_VERSION`].
    pub version: u16,
}

impl Client {
    /// Connects and says hello with the newest version this build speaks; a holder that answers `VersionMismatch` with an older
    /// version of its own (one built before ADR-0093) is greeted again with that one.
    pub fn connect(socket: &Path) -> Result<Self, LinkError> {
        Self::connect_while(socket, &mut || false)
    }

    /// [`Self::connect`]; while no byte of an answer to a hello came, `more` says after [`REPLY_WAIT`], and then every [`LOOK_WAIT`],
    /// whether to wait on. It is the same connection all the time, so a holder that wakes finds one node, asked once.
    pub(crate) fn connect_while(
        socket: &Path,
        more: &mut dyn FnMut() -> bool,
    ) -> Result<Self, LinkError> {
        // ADR-0118 Amendment E: version 9 first; a holder of 8 or older refuses it and is greeted down the same chain as before.
        match Self::hello(socket, LINK_VERSION_TOKEN, more) {
            Err(LinkError::Refused(Refusal::VersionMismatch, v)) if v < LINK_VERSION_TOKEN => {}
            other => return other,
        }
        // ADR-0160 Amendment D: version 8 next; a holder of 7 or older refuses it and is greeted down the same chain as before.
        match Self::hello(socket, LINK_VERSION_KEPT, more) {
            Err(LinkError::Refused(Refusal::VersionMismatch, v)) if v < LINK_VERSION_KEPT => {}
            other => return other,
        }
        // ADR-0160 Amendment A: version 7 next; a holder of 6 or older refuses it and is greeted down the same chain as before.
        match Self::hello(socket, LINK_VERSION_CONFINED, more) {
            Err(LinkError::Refused(Refusal::VersionMismatch, v)) if v < LINK_VERSION_CONFINED => {}
            other => return other,
        }
        match Self::hello(socket, LINK_VERSION_VT, more) {
            Err(LinkError::Refused(Refusal::VersionMismatch, v)) if v < LINK_VERSION_VT => {}
            other => return other,
        }
        match Self::hello(socket, LINK_VERSION_TERMINAL_AGENT, more) {
            Err(LinkError::Refused(Refusal::VersionMismatch, v))
                if v < LINK_VERSION_TERMINAL_AGENT => {}
            other => return other,
        }
        // ADR-0162 (b): a holder of version 3 answers `Hello(4)` with `VersionMismatch` and is greeted again as before.
        match Self::hello(socket, LINK_VERSION_PASS, more) {
            Err(LinkError::Refused(Refusal::VersionMismatch, v)) if v < LINK_VERSION_PASS => {
                Self::connect_below_passing_while(socket, more)
            }
            other => other,
        }
    }

    /// [`Self::connect`] at link version 3 at most: what a node meets at a holder from before ADR-0162 (b) (tests).
    #[doc(hidden)]
    pub fn connect_below_passing(socket: &Path) -> Result<Self, LinkError> {
        Self::connect_below_passing_while(socket, &mut || false)
    }

    pub(crate) fn connect_below_passing_while(
        socket: &Path,
        more: &mut dyn FnMut() -> bool,
    ) -> Result<Self, LinkError> {
        match Self::hello(socket, LINK_VERSION_PROOF, more) {
            // ADR-0137: a holder of an older version cannot prove it holds the key, so it is never taken. Where nothing else proves
            // who serves the endpoint (Windows) it is not this user's holder as far as the node can tell. On Unix the endpoint lies in
            // the owner-only `run` folder, so it is this home's holder, only too old: it was taken for one release, and since
            // t-6783 (decisions.md 2026-12-13 item 18 (a)) it is refused, and the caller names it for `agora doctor`.
            Err(LinkError::Refused(Refusal::VersionMismatch, v)) if v < LINK_VERSION_PROOF => {
                if agora_platform::HOLDER_PROOF_REQUIRED {
                    Err(LinkError::NotHolder)
                } else {
                    Err(LinkError::TooOld(v))
                }
            }
            other => other,
        }
    }

    /// As [`Self::connect`] with another version (tests of the mismatch rule). `Refused(VersionMismatch, v)` carries the holder's.
    pub fn connect_with_version(socket: &Path, version: u16) -> Result<Self, LinkError> {
        Self::hello(socket, version, &mut || false)
    }

    fn hello(
        socket: &Path,
        version: u16,
        more: &mut dyn FnMut() -> bool,
    ) -> Result<Self, LinkError> {
        let mut stream = agora_platform::local_connect(socket)?;
        stream.grow_send_buffer(REQUEST_ROOM);
        stream.set_read_timeout(Some(REPLY_WAIT))?;
        stream.set_write_timeout(Some(WRITE_SLICE))?;
        write_frame(&mut stream, &Request::Hello { version }.encode(), None)?;
        // ADR-0137: the nonce the holder's proof must cover, sent at once. An older holder refuses the `Hello` and never reads it, and
        // may have closed the link by now: the write may then fail, and the answer is read all the same (its refusal is what tells the
        // node to say an older hello).
        let nonce = if proof_asked(version) {
            let mut nonce = [0u8; PROOF_KEY_LEN];
            getrandom::getrandom(&mut nonce).map_err(|e| LinkError::Io(io::Error::other(e)))?;
            let _ = write_frame(&mut stream, &Request::Challenge { nonce }.encode(), None);
            Some(nonce)
        } else {
            None
        };
        // The answer to `Hello` comes before the node knows who serves the endpoint: it is decoded without taking anything it names. A
        // terminal reference here (`StartedRef`/`TerminalRef`) is never imported: it is `Malformed` below, and the handles it names,
        // which may be the node's own for something else, are neither taken nor closed (review of M2.6, finding 1). A terminal that
        // came beside the frame (Unix) is this process's own new descriptor, closed as it is dropped.
        let mut first = read_frame(&mut stream, REPLY_WAIT)?;
        while first.is_none() && more() {
            first = read_frame(&mut stream, LOOK_WAIT)?;
        }
        let answer = match first {
            Some((payload, _beside)) => Reply::decode(&payload)?,
            None => return Err(LinkError::Io(io::Error::from(io::ErrorKind::TimedOut))),
        };
        // ADR-0137: version 3 is answered with a proof, checked against the key in the run folder before anything it says is used.
        let answer = match (answer, nonce) {
            (
                Reply::HelloOkProof {
                    version: spoken,
                    holder_pid,
                    holder_start,
                    proof,
                },
                Some(nonce),
            ) => {
                let key = read_key(&key_path(socket)).ok_or(LinkError::NotHolder)?;
                if !proof_matches(&key, &nonce, holder_pid, holder_start, &proof) {
                    return Err(LinkError::NotHolder);
                }
                Reply::HelloOk {
                    version: spoken,
                    holder_pid,
                    holder_start,
                }
            }
            // A proof that was not asked for, or a plain answer to a hello that asked for one, is not an answer.
            (Reply::HelloOkProof { .. }, None) | (Reply::HelloOk { .. }, Some(_)) => {
                return Err(LinkError::Malformed("answer to hello"))
            }
            (other, _) => other,
        };
        match answer {
            Reply::HelloOk {
                version: spoken,
                holder_pid,
                holder_start,
            } if spoken == version => {
                // M2.6: before anything else is trusted, the endpoint must be served by the holder `HelloOk` names and by this user. A
                // Windows pipe name is global: another user could have created it first and claim anyone's process. The node then pins
                // that process by its start time (`ProcessWatch::open(holder_pid, holder_start)`) on the handle it keeps.
                let server = stream.server()?;
                if server.pid != holder_pid || !server.same_user {
                    return Err(LinkError::NotHolder);
                }
                // The token check that decides runs on the handle that pins the process by its start time, never on a second open of
                // the pid, which could name another process by then (review of M2.6, finding 3a).
                let watch = ProcessWatch::open(holder_pid, holder_start)
                    .map_err(|_| LinkError::NotHolder)?;
                if !watch.runs_as_this_user() {
                    return Err(LinkError::NotHolder);
                }
                Ok(Self {
                    stream,
                    owed: Owed::Nothing,
                    holder_pid,
                    holder_start,
                    version: spoken,
                })
            }
            Reply::Refused {
                code,
                holder_version,
            } => Err(LinkError::Refused(code, holder_version)),
            _ => Err(LinkError::Malformed("answer to hello")),
        }
    }

    /// The answer to `request`, which went out whole. No byte of it within the wait is [`LinkError::Late`]: it is owed from then on.
    fn read_reply(
        &mut self,
        request: &Request,
    ) -> Result<(Reply, Option<TerminalHandle>), LinkError> {
        match read_frame(&mut self.stream, REPLY_WAIT)? {
            Some((payload, t)) => in_band(Reply::decode(&payload)?, t),
            None => {
                self.owed = Owed::of(request);
                Err(LinkError::Late(true))
            }
        }
    }

    /// ADR-0202 decision 1: waits up to `wait` for the answer owed since [`LinkError::Late`]; `None` when no byte of it came. Whatever
    /// came with it (a terminal, Windows handles) is taken in and closed here.
    pub fn read_owed(&mut self, wait: Duration) -> Result<Option<Late>, LinkError> {
        let Some((payload, beside)) = read_frame(&mut self.stream, wait)? else {
            return Ok(None);
        };
        let (reply, _terminal) = in_band(Reply::decode(&payload)?, beside)?;
        let refused = matches!(reply, Reply::Refused { .. });
        if let Reply::SpawnedKept {
            pid,
            process,
            job,
            terminal,
            ..
        } = &reply
        {
            let _ = agora_platform::KeptCopies::import(self.holder_pid, *pid, *process, *job);
            if !terminal.is_empty() {
                let _ = TerminalHandle::import(terminal);
            }
        }
        Ok(Some(match (std::mem::take(&mut self.owed), reply) {
            (Owed::Start(agent), _) if !refused => Late::Started(agent),
            (Owed::PipeRead(agent), Reply::PipeData(lines)) => Late::Lines(agent, lines),
            (Owed::PipeWrite(agent), _) => Late::Written(agent, !refused),
            _ => Late::Nothing,
        }))
    }

    /// ADR-0160 Amendment A (t-6584 step 4): asks the holder to run a confined terminal start's step, with the node's image, the step's
    /// end of its socket and a copy of the master beside the request. The step's process id on `Spawned`; a refusal as
    /// `LinkError::Refused` (`NotHere`: nothing ran). Never sent on a link below version 7.
    pub fn start_step(
        &mut self,
        agent: &str,
        cols: u16,
        rows: u16,
        beside: &[&TerminalHandle],
    ) -> Result<u32, LinkError> {
        self.start_step_as(agent, StepMode::Terminal, cols, rows, beside)
    }

    /// ADR-0160 Amendment A (t-6584 step 6): [`Self::start_step`] of a confined pipe agent, with the node's image, the step's end of its
    /// socket and the holder's ends of the agent's standard input, output and error beside the request.
    pub fn start_step_pipes(
        &mut self,
        agent: &str,
        beside: &[&TerminalHandle],
    ) -> Result<u32, LinkError> {
        self.start_step_as(agent, StepMode::Pipes, 0, 0, beside)
    }

    fn start_step_as(
        &mut self,
        agent: &str,
        mode: StepMode,
        cols: u16,
        rows: u16,
        beside: &[&TerminalHandle],
    ) -> Result<u32, LinkError> {
        if self.version < LINK_VERSION_CONFINED {
            return Err(LinkError::Refused(Refusal::NotHere, self.version));
        }
        // What the mode needs beside it, checked before anything is sent: a start the holder would refuse never leaves the node.
        let needed = match mode {
            StepMode::Terminal => 3,
            StepMode::Pipes => 5,
        };
        if beside.len() != needed {
            return Err(LinkError::Io(io::Error::from(io::ErrorKind::InvalidInput)));
        }
        let request = Request::StartStep {
            agent: agent.to_string(),
            mode,
            cols,
            rows,
        };
        write_frame_beside(&mut self.stream, &request.encode(), beside)?;
        match self.read_reply(&request)?.0 {
            Reply::Spawned { agent: a, pid } if a == agent && pid != 0 => Ok(pid),
            Reply::Refused {
                code,
                holder_version,
            } => Err(LinkError::Refused(code, holder_version)),
            _ => Err(LinkError::Malformed("answer to start-step")),
        }
    }

    /// ADR-0160 Amendment A decision 3 (t-6584 step 7, macOS): asks the holder to run a confined terminal agent from the node's own
    /// argv (the Seatbelt profile is in it) and environment, with the held folder, the master, the slave and the login's pipe (when
    /// `plan.pass_env` is set) beside the request, in that order. The agent's process id on `Spawned`; a refusal as
    /// `LinkError::Refused` (`NotHere`: nothing ran). Never sent on a link below version 7, or a request that would not fit a frame
    /// (`NotHere` as well: the node starts the agent itself).
    pub fn start_confined(
        &mut self,
        agent: &str,
        plan: &agora_platform::HeldStartPlan,
        beside: &[&TerminalHandle],
    ) -> Result<u32, LinkError> {
        if self.version < LINK_VERSION_CONFINED {
            return Err(LinkError::Refused(Refusal::NotHere, self.version));
        }
        if beside.len() != 3 + usize::from(plan.pass_env.is_some()) {
            return Err(LinkError::Io(io::Error::from(io::ErrorKind::InvalidInput)));
        }
        let request = Request::StartConfined {
            start: StartRequest {
                agent: agent.to_string(),
                argv: plan.argv.clone(),
                cwd: None,
                env: plan.env.clone(),
                env_remove: Vec::new(),
                cols: plan.cols,
                rows: plan.rows,
                cpu_seconds: plan.cpu_seconds,
                memory_bytes: plan.memory_bytes,
            },
            pass_env: plan.pass_env.clone(),
        };
        let payload = request.encode();
        // A request the frame cannot carry is the node's own start, never a broken link.
        if payload.len() > MAX_FRAME {
            return Err(LinkError::Refused(Refusal::NotHere, self.version));
        }
        write_frame_beside(&mut self.stream, &payload, beside)?;
        match self.read_reply(&request)?.0 {
            Reply::Spawned { agent: a, pid } if a == agent && pid != 0 => Ok(pid),
            Reply::Refused {
                code,
                holder_version,
            } => Err(LinkError::Refused(code, holder_version)),
            _ => Err(LinkError::Malformed("answer to start-confined")),
        }
    }

    /// ADR-0160 Amendment A (t-6584 step 7, review by agent-246): whether the holder runs `StartConfined` at all. A holder from before
    /// step 7 negotiates link version 7 and answers every `StartConfined` `NotHere`; one that runs it checks the request first and
    /// answers this one (an empty agent id, three descriptors of no use) `BadRequest`, so nothing ever runs. `false` on any other
    /// answer, on a link below version 7 and on a system that has no such start (the descriptors cannot be made).
    pub fn runs_confined_start(&mut self) -> Result<bool, LinkError> {
        if self.version < LINK_VERSION_CONFINED {
            return Ok(false);
        }
        let Ok(handles) = agora_platform::confined_probe_descriptors() else {
            return Ok(false);
        };
        let request = Request::StartConfined {
            start: StartRequest::default(),
            pass_env: None,
        };
        write_frame_beside(
            &mut self.stream,
            &request.encode(),
            &handles.iter().collect::<Vec<_>>(),
        )?;
        match self.read_reply(&request)?.0 {
            Reply::Refused { code, .. } => Ok(code == Refusal::BadRequest),
            _ => Err(LinkError::Malformed("answer to the confined-start probe")),
        }
    }

    /// Closes the link both ways: the holder sees this node gone at once (a broken session is never used again).
    pub fn shutdown(&self) -> io::Result<()> {
        self.stream.shutdown()
    }

    /// ADR-0160 Amendment A (t-6584 step 4): the node checked the starting agent; the holder keeps it, with its final `master`.
    pub fn keep(&mut self, agent: &str, master: &TerminalHandle) -> Result<(), LinkError> {
        self.keep_with(agent, &[master])
    }

    /// ADR-0160 Amendment A (t-6584 step 6): [`Self::keep`] of a starting pipe agent, which carries no descriptor.
    pub fn keep_pipes(&mut self, agent: &str) -> Result<(), LinkError> {
        self.keep_with(agent, &[])
    }

    /// ADR-0160 Amendment D (t-11636 slice 4a): `Keep` of a kept start ([`Self::start_kept`]): nothing travels beside it, since the
    /// holder made the console itself and keeps it; the node keeps the terminal `SpawnedKept` referred to.
    pub fn keep_kept(&mut self, agent: &str) -> Result<(), LinkError> {
        self.keep_with(agent, &[])
    }

    fn keep_with(&mut self, agent: &str, beside: &[&TerminalHandle]) -> Result<(), LinkError> {
        let request = Request::Keep {
            agent: agent.to_string(),
        };
        write_frame_beside(&mut self.stream, &request.encode(), beside)?;
        match self.read_reply(&request)?.0 {
            Reply::Ok => Ok(()),
            Reply::Refused {
                code,
                holder_version,
            } => Err(LinkError::Refused(code, holder_version)),
            _ => Err(LinkError::Malformed("answer to keep")),
        }
    }

    /// Test only (ADR-0160 Amendment A, t-6584 step 2): sends `request` with `beside` and returns the holder's answer as it came,
    /// a refusal included, so a test can drive a confined start before the node's own half (step 4) exists.
    #[doc(hidden)]
    pub fn exchange_beside(
        &mut self,
        request: &Request,
        beside: &[&TerminalHandle],
    ) -> Result<Reply, LinkError> {
        write_frame_beside(&mut self.stream, &request.encode(), beside)?;
        Ok(self.read_reply(request)?.0)
    }

    fn call(&mut self, request: &Request) -> Result<(Reply, Option<TerminalHandle>), LinkError> {
        write_frame(&mut self.stream, &request.encode(), None)?;
        let (reply, terminal) = self.read_reply(request)?;
        if let Reply::Refused {
            code,
            holder_version,
        } = reply
        {
            return Err(LinkError::Refused(code, holder_version));
        }
        Ok((reply, terminal))
    }

    fn expect_ok(&mut self, request: &Request) -> Result<(), LinkError> {
        match self.call(request)?.0 {
            Reply::Ok => Ok(()),
            _ => Err(LinkError::Malformed("answer")),
        }
    }

    /// Every agent the holder has, running or ended, without taking anything.
    pub fn list(&mut self) -> Result<Vec<AgentInfo>, LinkError> {
        match self.call(&Request::List)?.0 {
            Reply::Agents(a) => Ok(a),
            _ => Err(LinkError::Malformed("answer to list")),
        }
    }

    pub(crate) fn save_vt(&mut self, agent: &str, pid: u32, data: &[u8]) -> Result<(), LinkError> {
        if self.version < LINK_VERSION_VT || data.is_empty() || data.len() > VT_LIMIT {
            return Ok(());
        }
        for part in VtPart::split(agent, pid, data) {
            write_frame(&mut self.stream, &Request::SaveVt(part).encode(), None)?;
        }
        match self.read_reply(&Request::List)?.0 {
            Reply::Ok => Ok(()),
            Reply::Refused {
                code,
                holder_version,
            } => Err(LinkError::Refused(code, holder_version)),
            _ => Err(LinkError::Malformed("answer to save vt")),
        }
    }

    /// Takes over the terminals (decision 4): the holder ends its own reads first, then hands each terminal and its buffer over.
    pub fn attach(&mut self) -> Result<Vec<Held>, LinkError> {
        write_frame(&mut self.stream, &Request::Attach.encode(), None)?;
        let mut held = Vec::new();
        let mut snapshot = None;
        // ADR-0118 Amendment E: a token waits only for the very next frame, which must be its agent's terminal; anything else drops it.
        let mut token: Option<(String, u32, ReportToken)> = None;
        loop {
            let (payload, terminal) = read_frame(&mut self.stream, REPLY_WAIT)?
                .ok_or_else(|| LinkError::Io(io::Error::from(io::ErrorKind::TimedOut)))?;
            let reply = match Reply::decode(&payload) {
                Err(_)
                    if self.version >= LINK_VERSION_VT
                        && payload.first() == Some(&T_LOAD_VT)
                        && terminal.is_none() =>
                {
                    snapshot = None;
                    continue;
                }
                other => other?,
            };
            let (reply, terminal) = in_band(reply, terminal)?;
            let waiting = token.take();
            match reply {
                Reply::TerminalToken {
                    agent,
                    pid,
                    token: t,
                } if self.version >= LINK_VERSION_TOKEN && terminal.is_none() => {
                    token = Some((agent, pid, t));
                }
                Reply::LoadVt(part) if self.version >= LINK_VERSION_VT && terminal.is_none() => {
                    let _ = VtPart::receive(&mut snapshot, part);
                }
                Reply::Terminal(info) => {
                    let token = token_for(waiting, &info.info, terminal.is_some());
                    let snapshot = snapshot
                        .take()
                        .filter(|p| {
                            terminal.is_some()
                                && !info.buffer_dropped
                                && p.complete_for(&info.info.agent, info.info.pid)
                        })
                        .map(|p| p.data);
                    held.push(Held {
                        info,
                        terminal,
                        snapshot,
                        token,
                    });
                }
                Reply::AttachDone { count } if count as usize == held.len() => return Ok(held),
                Reply::Refused {
                    code,
                    holder_version,
                } => return Err(LinkError::Refused(code, holder_version)),
                _ => return Err(LinkError::Malformed("answer to attach")),
            }
        }
    }

    /// ADR-0118 Amendment E: gives the holder the report token of the run it started on this link for `agent`, process `pid`. Sent
    /// only on a link of version 9 or later; on an older one it does nothing (`Ok(false)`), and the run is read from its screen after a
    /// take-up, as before. `Ok(true)` once the holder keeps it; a refusal is `Refused` and nothing is kept.
    pub fn run_token(
        &mut self,
        agent: &str,
        pid: u32,
        token: &ReportToken,
    ) -> Result<bool, LinkError> {
        if self.version < LINK_VERSION_TOKEN {
            return Ok(false);
        }
        let request = Request::RunToken {
            agent: agent.to_string(),
            pid,
            token: token.clone(),
        };
        match self.call(&request)? {
            (Reply::Ok, None) => Ok(true),
            _ => Err(LinkError::Malformed("answer to run token")),
        }
    }

    /// Starts an agent; returns its pid and its terminal.
    pub fn start(&mut self, request: &StartRequest) -> Result<(u32, TerminalHandle), LinkError> {
        self.start_terminal(request, false, None)
    }

    /// Starts a terminal, choosing the lifecycle request supported by the negotiated holder.
    pub(crate) fn start_terminal(
        &mut self,
        request: &StartRequest,
        terminal_agent: bool,
        pass: Option<&agora_platform::PassedFd>,
    ) -> Result<(u32, TerminalHandle), LinkError> {
        let start = request.clone();
        let pass_env = pass.map(|pass| pass.env().to_owned());
        let frame = if terminal_agent && self.version >= LINK_VERSION_TERMINAL_AGENT {
            Request::StartAgent { start, pass_env }
        } else if let Some(pass_env) = pass_env {
            Request::StartPassing { start, pass_env }
        } else {
            Request::Start(start)
        };
        let reply = match pass {
            Some(pass) => self.call_passing(&frame, pass),
            None => self.call(&frame),
        }?;
        match reply {
            (Reply::Started { pid, .. }, Some(t)) => Ok((pid, t)),
            _ => Err(LinkError::Malformed("answer to start")),
        }
    }

    /// ADR-0160 Amendments C and D (t-11636 slice 4a, Windows): asks the holder for a kept confined start of a terminal agent under
    /// `token`, a copy the node pushed into the holder's table ([`agora_platform::HolderToken::push`]). Nothing runs until the node's
    /// check passed and it sends `Keep` ([`Self::keep_kept`]).
    ///
    /// - A link below version 8 is never sent one (`Refused(BadRequest)`); the token copy is closed in the holder again.
    /// - Once the whole frame is written, the copy is the holder's ([`agora_platform::PushedToken::sent`]).
    /// - The answer's process and job are checked by kind ([`agora_platform::KeptCopies::import`]); a value that fails, or a `pid` that
    ///   is the holder's or this node's own, is `Malformed`, and the link is closed (the holder then ends the start).
    /// - A `SpawnedKept` for another agent, without a terminal reference (mode 0 has one), or whose reference does not import, is
    ///   `Malformed` too: the verified copies are closed and the start is ended with `Stop` before the link closes. One whose job name
    ///   is not a kept job's does not decode (`Malformed` before any value is read, so nothing is closed).
    ///
    /// Called by the kept start (slice 4b: it records the start and grants the hook settings; slice 5 takes it up after a restart).
    pub fn start_kept(
        &mut self,
        request: &StartRequest,
        pass_env: Option<String>,
        token: agora_platform::PushedToken<'_>,
    ) -> Result<KeptSpawn, LinkError> {
        if self.version < LINK_VERSION_KEPT {
            return Err(LinkError::Refused(Refusal::BadRequest, self.version));
        }
        let frame = Request::StartKept {
            start: KeptStart::Terminal {
                start: request.clone(),
                pass_env,
            },
            token: token.value(),
        };
        // A frame not all written was never served (it cannot decode): the copy is still the node's to close, which dropping it does.
        write_frame(&mut self.stream, &frame.encode(), None).map_err(|e| {
            LinkError::NotSent(match e {
                LinkError::Io(e) => e,
                other => io::Error::other(other.to_string()),
            })
        })?;
        token.sent();
        let (reply, _) = self.read_reply(&frame)?;
        let (agent, pid, process, job, job_name, terminal) = match reply {
            Reply::SpawnedKept {
                agent,
                pid,
                process,
                job,
                job_name,
                terminal,
            } => (agent, pid, process, job, job_name, terminal),
            Reply::Refused {
                code,
                holder_version,
            } => return Err(LinkError::Refused(code, holder_version)),
            _ => return Err(LinkError::Malformed("answer to start (kept)")),
        };
        let copies = agora_platform::KeptCopies::import(self.holder_pid, pid, process, job)
            .map_err(|_| LinkError::Malformed("kept handles"))?;
        let terminal = (agent == request.agent)
            .then_some(terminal)
            .filter(|t| !t.is_empty())
            .and_then(|t| TerminalHandle::import(&t).ok());
        let Some(terminal) = terminal else {
            drop(copies);
            // The start the node asked for is the one to end; an answer for another agent names nothing this node started.
            let _ = self.stop(&request.agent, true);
            return Err(LinkError::Malformed("answer to start (kept)"));
        };
        Ok(KeptSpawn {
            pid,
            copies,
            job_name: job_name.into_string(),
            terminal,
        })
    }

    pub fn resize(&mut self, agent: &str, cols: u16, rows: u16) -> Result<(), LinkError> {
        self.expect_ok(&Request::Resize {
            agent: agent.into(),
            cols,
            rows,
        })
    }

    pub fn signal(&mut self, agent: &str, signal: HeldSignal) -> Result<(), LinkError> {
        self.expect_ok(&Request::Signal {
            agent: agent.into(),
            signal,
        })
    }

    pub fn stop(&mut self, agent: &str, force: bool) -> Result<(), LinkError> {
        self.expect_ok(&Request::Stop {
            agent: agent.into(),
            force,
        })
    }

    /// ADR-0162 (b), link version 4: [`Self::start`] whose agent reads `pass` from a descriptor. What goes beside the frame is a copy
    /// ([`agora_platform::PassedFd::share`]), closed here once sent; the caller's own stays open, for its own start should the holder
    /// refuse, until it closes it. A link below version 4 is never sent one (`Refused(BadRequest)` without a frame).
    pub fn start_passing(
        &mut self,
        request: &StartRequest,
        pass: &agora_platform::PassedFd,
    ) -> Result<(u32, TerminalHandle), LinkError> {
        self.start_terminal(request, false, Some(pass))
    }

    /// ADR-0162 (b), link version 4: [`Self::start_pipe`] whose program reads `pass` from a descriptor, as [`Self::start_passing`].
    pub fn start_pipe_passing(
        &mut self,
        request: &StartPipeRequest,
        pass: &agora_platform::PassedFd,
    ) -> Result<u32, LinkError> {
        let frame = Request::StartPipePassing {
            start: request.clone(),
            pass_env: pass.env().to_string(),
        };
        match self.call_passing(&frame, pass)?.0 {
            Reply::PipeStarted { pid, .. } => Ok(pid),
            _ => Err(LinkError::Malformed("answer to start (pipe)")),
        }
    }

    fn call_passing(
        &mut self,
        request: &Request,
        pass: &agora_platform::PassedFd,
    ) -> Result<(Reply, Option<TerminalHandle>), LinkError> {
        if self.version < LINK_VERSION_PASS {
            return Err(LinkError::Refused(Refusal::BadRequest, self.version));
        }
        // Until the whole frame is written nothing can have started: such a failure is `NotSent`, never an ambiguous start.
        let copy = pass.share().map_err(LinkError::NotSent)?;
        let sent = write_frame(&mut self.stream, &request.encode(), Some(&copy));
        drop(copy);
        sent.map_err(|e| {
            LinkError::NotSent(match e {
                LinkError::Io(e) => e,
                other => io::Error::other(other.to_string()),
            })
        })?;
        let (reply, terminal) = self.read_reply(request)?;
        if let Reply::Refused {
            code,
            holder_version,
        } = reply
        {
            return Err(LinkError::Refused(code, holder_version));
        }
        Ok((reply, terminal))
    }

    /// ADR-0093: starts a program on pipes; returns its pid.
    pub fn start_pipe(&mut self, request: &StartPipeRequest) -> Result<u32, LinkError> {
        match self.call(&Request::StartPipe(request.clone()))?.0 {
            Reply::PipeStarted { pid, .. } => Ok(pid),
            _ => Err(LinkError::Malformed("answer to start (pipe)")),
        }
    }

    /// ADR-0093: takes over the pipe agents: each with everything the holder kept of its output.
    pub fn attach_pipes(&mut self) -> Result<Vec<HeldPipe>, LinkError> {
        write_frame(&mut self.stream, &Request::AttachPipes.encode(), None)?;
        let mut held = Vec::new();
        loop {
            match self.read_reply(&Request::AttachPipes)?.0 {
                Reply::PipeData(p) => held.push(p),
                Reply::AttachDone { count } if count as usize == held.len() => return Ok(held),
                Reply::Refused {
                    code,
                    holder_version,
                } => return Err(LinkError::Refused(code, holder_version)),
                _ => return Err(LinkError::Malformed("answer to attach (pipes)")),
            }
        }
    }

    /// ADR-0093: the lines a pipe agent wrote that no node had.
    pub fn pipe_read(&mut self, agent: &str) -> Result<PipeData, LinkError> {
        match self
            .call(&Request::PipeRead {
                agent: agent.into(),
            })?
            .0
        {
            Reply::PipeData(p) => Ok(p),
            _ => Err(LinkError::Malformed("answer to read (pipe)")),
        }
    }

    /// ADR-0093: one line (without its newline) for a pipe agent's input.
    pub fn pipe_write(&mut self, agent: &str, line: &[u8]) -> Result<(), LinkError> {
        self.expect_ok(&Request::PipeWrite {
            agent: agent.into(),
            line: line.to_vec(),
        })
    }

    /// Tells the holder the node has taken an ended agent's status and output. A holder left with nothing ends.
    pub fn release(&mut self, agent: &str) -> Result<(), LinkError> {
        self.expect_ok(&Request::Release {
            agent: agent.into(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod budget_tests {
    use super::*;

    /// #983: a `List` reply for a holder that keeps `MAX_HELD_AGENTS`, every one at its longest, fits a frame (and decodes); one more
    /// would not, which is why the holder refuses to keep it.
    #[test]
    fn a_full_holder_list_fits_a_frame_and_one_more_agent_would_not() {
        let longest = |n: usize| AgentInfo {
            agent: format!("{n:0>width$}", width = MAX_AGENT_ID),
            pid: u32::MAX,
            state: AgentState::Exited {
                code: Some(i32::MIN),
                signal: Some(i32::MAX),
            },
        };
        assert_eq!(MAX_HELD_AGENTS, 15_251);
        let mut list: Vec<AgentInfo> = (0..MAX_HELD_AGENTS).map(longest).collect();
        let full = Reply::Agents(list.clone()).encode();
        assert_eq!(full.len(), 1 + 4 + MAX_HELD_AGENTS * MAX_LIST_ENTRY);
        assert!(full.len() <= MAX_FRAME);
        assert_eq!(Reply::decode(&full).unwrap(), Reply::Agents(list.clone()));
        list.push(longest(MAX_HELD_AGENTS));
        assert!(Reply::Agents(list).encode().len() > MAX_FRAME);
    }

    #[test]
    fn a_frame_past_its_time_gets_no_receive() {
        let long_ago = Instant::now() - FRAME_TIMEOUT - Duration::from_secs(1);
        let r = receive_timeout(Duration::from_secs(10), Some(long_ago), &Instant::now);
        assert!(matches!(r, Err(LinkError::Io(e)) if e.kind() == io::ErrorKind::TimedOut));
        let r =
            receive_timeout(Duration::from_secs(10), Some(Instant::now()), &Instant::now).unwrap();
        assert!(r <= WRITE_SLICE && !r.is_zero());
        assert_eq!(
            receive_timeout(Duration::from_secs(10), None, &Instant::now).unwrap(),
            Duration::from_secs(10)
        );
    }

    /// #1089 (Codex review of #789): the receive that completes a frame can itself return after the frame's deadline (a kernel
    /// timer that fires late, a thread that was not run in time), and the frame is refused then too. The clock here says the time
    /// ran out from its fourth reading on, the one just after the frame's last receive: the first two readings are taken when the
    /// 4-byte length arrives, the third before the payload's receive. The whole frame is buffered first, so each receive returns
    /// at once and only the clock decides. Without the check after the completing receive, the late read would give the frame.
    #[cfg(unix)]
    #[test]
    fn a_frame_whose_last_receive_ends_after_its_deadline_is_refused() {
        let payload = vec![7u8; 100];
        let read = |late_from: usize| {
            let dir = std::env::temp_dir()
                .join(format!("agora-hl-late-{}-{late_from}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("s.sock");
            let listener = agora_platform::local_listen(&path).unwrap();
            let mut w = agora_platform::local_connect(&path).unwrap();
            let mut r = listener.accept().unwrap();
            let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
            frame.extend_from_slice(&payload);
            io::Write::write_all(&mut w, &frame).unwrap();
            let base = Instant::now();
            let readings = std::cell::Cell::new(0usize);
            let now = || {
                readings.set(readings.get() + 1);
                if readings.get() >= late_from {
                    base + FRAME_TIMEOUT + Duration::from_millis(1)
                } else {
                    base
                }
            };
            let got = read_frame_at(&mut r, Duration::from_secs(10), &now);
            let _ = std::fs::remove_dir_all(&dir);
            (got, readings.get())
        };
        // Out of time only after the last receive: refused.
        let (got, _) = read(4);
        assert!(
            matches!(&got, Err(LinkError::Io(e)) if e.kind() == io::ErrorKind::TimedOut),
            "a frame completed after its deadline was accepted: {got:?}"
        );
        // A clock that never runs out: the frame is read whole, with the four readings counted on above.
        let (got, readings) = read(usize::MAX);
        assert!(
            matches!(&got, Ok(Some((p, b))) if *p == payload && b.is_empty()),
            "{got:?}"
        );
        assert_eq!(readings, 4, "the clock readings this test counts on");
    }

    #[test]
    fn a_peer_closed_answer_goes_on_without_setting_the_timeout() {
        let mut set = None;
        let r = receive_budget_with(Duration::from_secs(1), &mut set, |_| {
            Ok(ReadTimeout::PeerClosed)
        });
        assert!(r.is_ok());
        assert_eq!(
            set, None,
            "not recorded as set, so the next receive asks again"
        );
    }

    #[test]
    fn any_other_failure_fails_the_receive_and_a_set_one_is_not_asked_twice() {
        let mut set = None;
        let r = receive_budget_with(Duration::from_secs(1), &mut set, |_| {
            Err(io::Error::from(io::ErrorKind::PermissionDenied))
        });
        assert!(matches!(r, Err(LinkError::Io(e)) if e.kind() == io::ErrorKind::PermissionDenied));
        let mut set = Some(Duration::from_secs(1));
        let r = receive_budget_with(Duration::from_secs(1), &mut set, |_| {
            panic!("an unchanged timeout is not set again")
        });
        assert!(r.is_ok());
    }
}

/// M2.6 (review finding 1): the node trusts nothing from an endpoint that is not served by the holder its `HelloOk` names and by this
/// user. The "holder" here is this test process, answering on a thread; it claims a pid in `HelloOk`.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod holder_identity_tests {
    use super::*;

    /// Serves one connection at a fresh endpoint: reads the `Hello`, answers `HelloOk` naming `claimed`. Returns the endpoint.
    fn fake_holder(name: &str, claimed: u32) -> (std::path::PathBuf, std::thread::JoinHandle<()>) {
        let dir = std::env::temp_dir().join(format!("agora-hl-id-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hold.sock");
        let listener = agora_platform::local_listen(&path).unwrap();
        let serve = std::thread::spawn(move || {
            let mut s = listener.accept().unwrap();
            let (payload, _) = read_frame(&mut s, Duration::from_secs(10))
                .unwrap()
                .unwrap();
            let Request::Hello { version } = Request::decode(&payload).unwrap() else {
                panic!("not a hello");
            };
            let ok = Reply::HelloOk {
                version,
                holder_pid: claimed,
                holder_start: agora_platform::process_start_time(claimed).unwrap_or(1),
            };
            write_frame(&mut s, &ok.encode(), None).unwrap();
            // Keep the connection until the client is done with it.
            let _ = read_frame(&mut s, Duration::from_secs(2));
        });
        (path, serve)
    }

    /// A version 4 holder that proves it holds the key and records requests after the hello.
    #[cfg(unix)]
    fn proving_holder(
        name: &str,
        refuse_v5: bool,
    ) -> (std::path::PathBuf, std::thread::JoinHandle<Vec<Request>>) {
        let me = std::process::id();
        let dir = std::env::temp_dir().join(format!("agora-hl-pf-{me}-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        agora_platform::ensure_private_dir(&dir).unwrap();
        let path = dir.join("hold.sock");
        let key = [9u8; PROOF_KEY_LEN];
        agora_platform::write_private(&key_path(&path), &key).unwrap();
        let listener = agora_platform::local_listen(&path).unwrap();
        let serve = std::thread::spawn(move || {
            let next = |s: &mut LocalStream| {
                read_frame(s, Duration::from_secs(10))
                    .ok()
                    .flatten()
                    .map(|(p, _)| Request::decode(&p).unwrap())
            };
            for version in [
                LINK_VERSION_TOKEN,
                LINK_VERSION_KEPT,
                LINK_VERSION_CONFINED,
                LINK_VERSION_VT,
                LINK_VERSION_TERMINAL_AGENT,
            ]
            .into_iter()
            .filter(|_| refuse_v5)
            {
                let mut newer = listener.accept().unwrap();
                assert_eq!(next(&mut newer), Some(Request::Hello { version }));
                let refusal = Reply::Refused {
                    code: Refusal::VersionMismatch,
                    holder_version: LINK_VERSION,
                };
                write_frame(&mut newer, &refusal.encode(), None).unwrap();
            }
            let mut s = listener.accept().unwrap();
            assert_eq!(
                next(&mut s),
                Some(Request::Hello {
                    version: LINK_VERSION_PASS
                })
            );
            let Some(Request::Challenge { nonce }) = next(&mut s) else {
                panic!("no challenge");
            };
            let start = agora_platform::process_start_time(me).unwrap_or(1);
            let ok = Reply::HelloOkProof {
                version: LINK_VERSION_PASS,
                holder_pid: me,
                holder_start: start,
                proof: holder_proof(&key, &nonce, me, start),
            };
            write_frame(&mut s, &ok.encode(), None).unwrap();
            let refusal = Reply::Refused {
                code: Refusal::Failed,
                holder_version: LINK_VERSION,
            };
            let mut requests = Vec::new();
            while let Some(request) = next(&mut s) {
                requests.push(request);
                write_frame(&mut s, &refusal.encode(), None).unwrap();
            }
            requests
        });
        (path, serve)
    }

    #[cfg(unix)]
    #[test]
    fn v5_node_uses_legacy_start_requests_after_downgrading_to_v4() {
        let (path, serve) = proving_holder("v4-downgrade", true);
        let mut client = Client::connect(&path).unwrap();
        assert_eq!(client.version, LINK_VERSION_PASS);

        let request = StartRequest {
            agent: "a".into(),
            argv: vec!["true".into()],
            ..StartRequest::default()
        };
        let pass = agora_platform::pass_bytes("LOGIN_FD", b"x".to_vec()).unwrap();
        for descriptor in [None, Some(&pass)] {
            let got = client.start_terminal(&request, true, descriptor);
            assert!(matches!(got, Err(LinkError::Refused(Refusal::Failed, _))));
        }
        drop(client);
        assert_eq!(
            serve.join().unwrap(),
            [
                Request::Start(request.clone()),
                Request::StartPassing {
                    start: request,
                    pass_env: "LOGIN_FD".into(),
                },
            ]
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// agent-204's review of t-5136 1b: a passing start that provably never reached the holder whole is `NotSent` (the caller may try
    /// again with the same login), whether its descriptor could not be copied or its frame could not be written, and the caller's
    /// pipe is left as it was.
    #[cfg(unix)]
    #[test]
    fn a_passing_start_that_never_reached_the_holder_is_not_sent() {
        let request = StartRequest {
            agent: "a".into(),
            argv: vec!["true".into()],
            ..StartRequest::default()
        };
        // A login already spent: nothing goes out.
        let (path, serve) = proving_holder("spent", false);
        let mut c = Client::connect_with_version(&path, LINK_VERSION_PASS).unwrap();
        let spent = agora_platform::pass_bytes("LOGIN_FD", b"x".to_vec()).unwrap();
        spent.close();
        let got = c.start_passing(&request, &spent);
        assert!(matches!(got, Err(LinkError::NotSent(_))), "{:?}", got.err());
        drop(c);
        assert!(serve.join().unwrap().is_empty(), "a frame went out");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());

        // A link that can no longer send (shut down on the node's own side, so the outcome does not hang on when the peer's end goes:
        // a child forked by another test can hold a copy of it for a moment): the frame cannot be written, and the login stays whole.
        let (path, serve) = proving_holder("broken", false);
        let mut c = Client::connect_with_version(&path, LINK_VERSION_PASS).unwrap();
        c.stream.shutdown().unwrap();
        let pass = agora_platform::pass_bytes("LOGIN_FD", b"x".to_vec()).unwrap();
        let got = c.start_passing(&request, &pass);
        assert!(matches!(got, Err(LinkError::NotSent(_))), "{:?}", got.err());
        assert!(pass.share().is_ok(), "the caller's pipe was taken");
        pass.close();
        drop(c);
        assert!(serve.join().unwrap().is_empty(), "a frame went out");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn an_endpoint_whose_server_is_not_the_holder_it_names_is_refused() {
        let me = std::process::id();
        let (path, serve) = fake_holder("other", me.wrapping_add(1));
        let got = Client::connect_with_version(&path, LINK_VERSION);
        assert!(matches!(got, Err(LinkError::NotHolder)), "{:?}", got.err());
        drop(got);
        let _ = serve.join();
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn an_endpoint_served_by_the_holder_it_names_is_taken() {
        let me = std::process::id();
        let (path, serve) = fake_holder("same", me);
        let c = Client::connect_with_version(&path, LINK_VERSION).unwrap();
        assert_eq!(c.holder_pid, me);
        drop(c);
        let _ = serve.join();
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// ADR-0137: only a regular file of exactly the key's length is a key; a longer one is read no further than one byte past it.
    #[test]
    fn a_key_is_a_regular_file_of_exactly_its_length() {
        let dir = std::env::temp_dir().join(format!("agora-hl-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hold.key");
        std::fs::write(&path, [7u8; PROOF_KEY_LEN]).unwrap();
        assert_eq!(read_key(&path), Some([7u8; PROOF_KEY_LEN]));
        std::fs::write(&path, [7u8; PROOF_KEY_LEN - 1]).unwrap();
        assert_eq!(read_key(&path), None);
        std::fs::write(&path, vec![7u8; 1 << 20]).unwrap();
        assert_eq!(read_key(&path), None);
        assert_eq!(read_key(&dir), None, "a folder");
        assert_eq!(read_key(&dir.join("none")), None, "missing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_key_path_does_not_follow_a_symbolic_link() {
        let dir = std::env::temp_dir().join(format!("agora-hl-key-link-{}", std::process::id()));
        agora_platform::ensure_private_dir(&dir).unwrap();
        let key = [7u8; PROOF_KEY_LEN];
        let regular = dir.join("regular");
        let linked = dir.join("hold.key");
        agora_platform::write_private(&regular, &key).unwrap();
        std::os::unix::fs::symlink(&regular, &linked).unwrap();

        let control = read_key(&regular);
        let actual = read_key(&linked);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(control, Some(key), "a plain key file must work");
        assert!(actual.is_none(), "a symbolic link was read as a holder key");
    }

    /// ADR-0137 and t-6783: a holder of version 2 refuses `Hello` of version 3 as the released holder does (`VersionMismatch` with its
    /// own version, then it closes the connection without reading the `Challenge`). The node greets no lower version: where the proof
    /// is required (Windows) it is not this user's holder as far as the node can tell; on Unix it is this home's holder, too old.
    #[test]
    fn a_holder_that_speaks_no_proof_is_never_taken() {
        let me = std::process::id();
        let dir = std::env::temp_dir().join(format!("agora-hl-id-{me}-old"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hold.sock");
        let listener = agora_platform::local_listen(&path).unwrap();
        // The node offers versions 9, 8, 7, 6, 5, 4 and 3, and stops there.
        let serve = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..7 {
                let mut s = listener.accept().unwrap();
                let (payload, _) = read_frame(&mut s, Duration::from_secs(10))
                    .unwrap()
                    .unwrap();
                let Request::Hello { version } = Request::decode(&payload).unwrap() else {
                    panic!("not a hello");
                };
                seen.push(version);
                let answer = Reply::Refused {
                    code: Refusal::VersionMismatch,
                    holder_version: LINK_VERSION_PIPES,
                };
                write_frame(&mut s, &answer.encode(), None).unwrap();
            }
            seen
        });
        let got = Client::connect(&path);
        if agora_platform::HOLDER_PROOF_REQUIRED {
            assert!(
                matches!(got, Err(LinkError::NotHolder)),
                "{:?}",
                got.as_ref().err()
            );
        } else {
            assert!(
                matches!(got, Err(LinkError::TooOld(LINK_VERSION_PIPES))),
                "{:?}",
                got.as_ref().err()
            );
        }
        drop(got);
        let seen = serve.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            seen,
            [
                LINK_VERSION_TOKEN,
                LINK_VERSION_KEPT,
                LINK_VERSION_CONFINED,
                LINK_VERSION_VT,
                LINK_VERSION_TERMINAL_AGENT,
                LINK_VERSION_PASS,
                LINK_VERSION_PROOF,
            ]
        );
    }
}

/// ADR-0160 Amendment A, link version 7 (t-6584 step 1): the confined-start frames, their descriptor counts and the frames that carry
/// several descriptors.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod confined_tests {
    use super::*;

    fn step(mode: StepMode) -> Request {
        Request::StartStep {
            agent: "a1".into(),
            mode,
            cols: 120,
            rows: 40,
        }
    }

    fn confined(pass_env: Option<&str>) -> Request {
        Request::StartConfined {
            start: StartRequest {
                agent: "a1".into(),
                argv: vec![
                    "sandbox-exec".into(),
                    "-p".into(),
                    "(version 1)".into(),
                    "--".into(),
                    "claude".into(),
                ],
                cols: 120,
                rows: 40,
                ..StartRequest::default()
            },
            pass_env: pass_env.map(str::to_owned),
        }
    }

    #[test]
    fn version_7_is_spoken_and_its_frames_round_trip() {
        assert!(version_spoken(LINK_VERSION_CONFINED));
        assert!(!version_spoken(LINK_VERSION_TOKEN + 1));
        assert!(proof_asked(LINK_VERSION_CONFINED));
        for r in [
            step(StepMode::Terminal),
            step(StepMode::Pipes),
            confined(None),
            confined(Some("LOGIN_FD")),
            Request::Keep { agent: "a1".into() },
        ] {
            assert!(r.confined());
            assert_eq!(Request::decode(&r.encode()).unwrap(), r);
        }
        let spawned = Reply::Spawned {
            agent: "a1".into(),
            pid: 4242,
        };
        assert_eq!(Reply::decode(&spawned.encode()).unwrap(), spawned);
        let not_here = Reply::Refused {
            code: Refusal::NotHere,
            holder_version: LINK_VERSION,
        };
        assert_eq!(Reply::decode(&not_here.encode()).unwrap(), not_here);
        assert!(!Request::List.confined());
        assert!(!Request::StartAgent {
            start: StartRequest::default(),
            pass_env: None
        }
        .confined());
    }

    #[test]
    fn a_confined_start_says_how_many_descriptors_come_with_it() {
        assert_eq!(step(StepMode::Terminal).beside_expected(), Some(3));
        assert_eq!(step(StepMode::Pipes).beside_expected(), Some(5));
        assert_eq!(confined(None).beside_expected(), Some(3));
        assert_eq!(confined(Some("LOGIN_FD")).beside_expected(), Some(4));
        // `Keep`'s count belongs to the start it keeps; every older request keeps the old rule.
        assert_eq!(Request::Keep { agent: "a1".into() }.beside_expected(), None);
        assert_eq!(Request::List.beside_expected(), None);
        assert!(StepMode::Pipes.beside() <= agora_platform::MAX_BESIDE);
    }

    #[test]
    fn a_damaged_confined_frame_is_malformed() {
        // A mode that is neither terminal nor pipes.
        let mut bad = step(StepMode::Terminal).encode();
        let mode_at = 1 + 4 + 2; // tag, the id's length, "a1"
        bad[mode_at] = 2;
        assert!(matches!(
            Request::decode(&bad),
            Err(LinkError::Malformed(_))
        ));
        // An id the holder would never take.
        let long = Request::StartStep {
            agent: "x".repeat(MAX_AGENT_ID + 1),
            mode: StepMode::Terminal,
            cols: 1,
            rows: 1,
        };
        assert!(matches!(
            Request::decode(&long.encode()),
            Err(LinkError::Malformed(_))
        ));
        let long = Request::Keep {
            agent: "x".repeat(MAX_AGENT_ID + 1),
        };
        assert!(matches!(
            Request::decode(&long.encode()),
            Err(LinkError::Malformed(_))
        ));
        // Cut short, or with a byte too many.
        for r in [
            step(StepMode::Pipes),
            confined(Some("LOGIN_FD")),
            Request::Keep { agent: "a1".into() },
        ] {
            let whole = r.encode();
            assert!(Request::decode(&whole[..whole.len() - 1]).is_err());
            let mut more = whole.clone();
            more.push(0);
            assert!(Request::decode(&more).is_err());
        }
        let whole = Reply::Spawned {
            agent: "a1".into(),
            pid: 1,
        }
        .encode();
        assert!(Reply::decode(&whole[..whole.len() - 1]).is_err());
    }

    #[cfg(unix)]
    fn pair(name: &str) -> (LocalStream, LocalStream, PathBuf) {
        let dir = std::env::temp_dir().join(format!("agora-hl-fds-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.sock");
        let listener = agora_platform::local_listen(&path).unwrap();
        let w = agora_platform::local_connect(&path).unwrap();
        let r = listener.accept().unwrap();
        (w, r, dir)
    }

    #[cfg(unix)]
    fn handles(n: usize) -> Vec<TerminalHandle> {
        (0..n)
            .map(|i| {
                agora_platform::pass_bytes("X", vec![b'a' + i as u8])
                    .unwrap()
                    .share()
                    .unwrap()
            })
            .collect()
    }

    /// A confined start's descriptors travel with its frame and come back in order; the old reader keeps the first of them, as it
    /// always did.
    #[cfg(unix)]
    #[test]
    fn a_frame_carries_several_descriptors_and_the_old_reader_keeps_the_first() {
        let (mut w, mut r, dir) = pair("many");
        let wait = Duration::from_secs(5);
        let payload = step(StepMode::Pipes).encode();
        let sent = handles(5);
        let refs: Vec<&TerminalHandle> = sent.iter().collect();
        write_frame_beside(&mut w, &payload, &refs).unwrap();
        let (got, beside) = read_frame_beside(&mut r, wait).unwrap().unwrap();
        assert_eq!(got, payload);
        assert_eq!(beside.len(), 5);
        // In the order sent: each pipe still holds its own marker byte.
        for (i, t) in beside.into_iter().enumerate() {
            let mut f = t.into_file().unwrap();
            let mut b = [0u8; 1];
            io::Read::read_exact(&mut f, &mut b).unwrap();
            assert_eq!(b[0], b'a' + i as u8, "descriptor {i}");
        }
        // The old reader: the first descriptor only.
        write_frame_beside(&mut w, &payload, &refs[..2]).unwrap();
        let (_, first) = read_frame(&mut r, wait).unwrap().unwrap();
        assert!(first.is_some());
        // More than one message can carry is refused before anything goes.
        let six = handles(agora_platform::MAX_BESIDE + 1);
        let six: Vec<&TerminalHandle> = six.iter().collect();
        assert!(matches!(
            write_frame_beside(&mut w, &payload, &six),
            Err(LinkError::Malformed(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// agent-224's descriptor guard: a peer that sends descriptors with every piece of a frame never makes the reader hold more than
    /// MAX_BESIDE + 1 of them (the rest are closed as they come), and the count above MAX_BESIDE is still seen.
    #[cfg(unix)]
    #[test]
    fn descriptors_sent_with_every_piece_of_a_frame_are_held_to_one_more_than_the_most() {
        let (mut w, mut r, dir) = pair("flood");
        let payload = step(StepMode::Terminal).encode();
        let mut frame = (payload.len() as u32).to_be_bytes().to_vec();
        frame.extend_from_slice(&payload);
        let five = handles(agora_platform::MAX_BESIDE);
        let five: Vec<&TerminalHandle> = five.iter().collect();
        // Byte by byte, five descriptors with each.
        for b in frame.chunks(1) {
            assert_eq!(w.send_with_descriptors(b, &five).unwrap(), 1);
        }
        let (got, beside) = read_frame_beside(&mut r, Duration::from_secs(5))
            .unwrap()
            .unwrap();
        assert_eq!(got, payload);
        assert_eq!(beside.len(), agora_platform::MAX_BESIDE + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// ADR-0118 Amendment E: what the node's `attach` keeps of a `TerminalToken`.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod token_attach_tests {
    use super::*;

    fn info(agent: &str, pid: u32) -> AgentInfo {
        AgentInfo {
            agent: agent.into(),
            pid,
            state: AgentState::Running,
        }
    }

    #[test]
    fn a_token_is_kept_only_for_the_same_agent_and_process_with_its_terminal() {
        let t = ReportToken::from_bytes([5; PROOF_KEY_LEN]);
        let waiting = || Some(("a-1".to_string(), 7, t.clone()));
        assert_eq!(token_for(waiting(), &info("a-1", 7), true), Some(t.clone()));
        assert_eq!(
            token_for(waiting(), &info("a-2", 7), true),
            None,
            "another agent"
        );
        assert_eq!(
            token_for(waiting(), &info("a-1", 8), true),
            None,
            "another process"
        );
        assert_eq!(
            token_for(waiting(), &info("a-1", 7), false),
            None,
            "no terminal came"
        );
        assert_eq!(
            token_for(None, &info("a-1", 7), true),
            None,
            "none announced"
        );
    }

    /// A holder answering `Attach` on a link below version 9 with a `TerminalToken` is not one the node can trust: the attach fails.
    #[cfg(unix)]
    #[test]
    fn a_terminal_token_on_a_link_below_version_9_fails_the_attach() {
        let dir = std::env::temp_dir().join(format!("agora-hl-tok-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hold.sock");
        let listener = agora_platform::local_listen(&path).unwrap();
        let serve = std::thread::spawn(move || {
            let mut s = listener.accept().unwrap();
            let me = std::process::id();
            let _ = read_frame(&mut s, Duration::from_secs(10))
                .unwrap()
                .unwrap();
            let ok = Reply::HelloOk {
                version: LINK_VERSION,
                holder_pid: me,
                holder_start: agora_platform::process_start_time(me).unwrap_or(1),
            };
            write_frame(&mut s, &ok.encode(), None).unwrap();
            let (attach, _) = read_frame(&mut s, Duration::from_secs(10))
                .unwrap()
                .unwrap();
            assert_eq!(Request::decode(&attach).unwrap(), Request::Attach);
            let token = Reply::TerminalToken {
                agent: "a-1".into(),
                pid: 7,
                token: ReportToken::from_bytes([5; PROOF_KEY_LEN]),
            };
            write_frame(&mut s, &token.encode(), None).unwrap();
            // The node may have refused the token and closed the link by now.
            let _ = write_frame(&mut s, &Reply::AttachDone { count: 0 }.encode(), None);
            let _ = read_frame(&mut s, Duration::from_secs(2));
        });
        let mut c = Client::connect_with_version(&path, LINK_VERSION).unwrap();
        assert!(matches!(c.attach(), Err(LinkError::Malformed(_))));
        drop(c);
        serve.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}

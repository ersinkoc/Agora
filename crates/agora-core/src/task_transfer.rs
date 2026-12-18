//! A task handed on at a checkpoint (ADR-0156 decision 9): what the holder records, and the exact-retry rule of a transfer.
//!
//! Plain data for the board's writer. The checkpoint is the holder's own word: what stands (a summary), the commits or branch it is in,
//! the paths it touched, and the claim revision it was written at. It is untrusted text and refs only; whether the refs are reachable is
//! the target machine's check, kept beside it by the writer, never by the holder. A transfer is named by its transfer id: the same id
//! with the same request gives the first result, the same id with another request is refused, and nothing is half moved (the writer's
//! transaction). Signatures, the grant, leases, git and storage belong to the writer, not here.

use crate::ids::{AgentId, RunId};
use crate::lease::normalize_acquire_path;
use crate::team::AgentIdentity;

/// The most bytes of a checkpoint's summary, as a task report.
pub const MAX_SUMMARY_BYTES: usize = 2048;
/// The most commits one checkpoint names.
pub const MAX_COMMITS: usize = 16;
/// The most bytes of a checkpoint's branch name.
pub const MAX_BRANCH_BYTES: usize = 200;
/// The most paths one checkpoint names.
pub const MAX_PATHS: usize = 64;
/// The most transfer receipts a task keeps; the oldest goes first.
pub const MAX_RECEIPTS: usize = 16;

/// What the holder recorded on its task, at one claim revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskCheckpoint {
    pub summary: String,
    /// Full object names, 40 (SHA-1) or 64 (SHA-256) lowercase hex.
    pub commits: Vec<String>,
    /// A branch name as git spells it under `refs/heads/`, or empty.
    pub branch: String,
    /// Project-relative paths, in the spelling a lease stores.
    pub paths: Vec<String>,
    pub claim_revision: u64,
    pub written_at_ms: u64,
    pub holder: AgentId,
}

/// Which field of a checkpoint is out of bounds; the writer answers it as `protocol.invalid_message` with this field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckpointError {
    Summary,
    Commits,
    Branch,
    Paths,
    ClaimRevision,
}

impl CheckpointError {
    /// The wire field the refusal names.
    pub fn field(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Commits => "commits",
            Self::Branch => "branch",
            Self::Paths => "paths",
            Self::ClaimRevision => "claim_revision",
        }
    }
}

impl TaskCheckpoint {
    /// Builds a checkpoint from the holder's words: the paths take a lease's spelling, and repeats of a commit or path are dropped.
    /// Refused as a whole on any out-of-bounds field; a checkpoint names at least one commit or a branch, or it hands nothing on.
    pub fn new(
        summary: &str,
        commits: &[String],
        branch: &str,
        paths: &[String],
        claim_revision: u64,
        written_at_ms: u64,
        holder: AgentId,
    ) -> Result<Self, CheckpointError> {
        if summary.len() > MAX_SUMMARY_BYTES || summary.contains('\0') {
            return Err(CheckpointError::Summary);
        }
        if commits.len() > MAX_COMMITS || !commits.iter().all(|c| object_name_ok(c)) {
            return Err(CheckpointError::Commits);
        }
        if !branch.is_empty() && !branch_ok(branch) {
            return Err(CheckpointError::Branch);
        }
        if commits.is_empty() && branch.is_empty() {
            return Err(CheckpointError::Commits);
        }
        if paths.len() > MAX_PATHS {
            return Err(CheckpointError::Paths);
        }
        let mut kept_paths: Vec<String> = Vec::with_capacity(paths.len());
        for path in paths {
            let path = normalize_acquire_path(path).map_err(|_| CheckpointError::Paths)?;
            if !kept_paths.contains(&path) {
                kept_paths.push(path);
            }
        }
        if claim_revision == 0 {
            return Err(CheckpointError::ClaimRevision);
        }
        let mut kept_commits: Vec<String> = Vec::with_capacity(commits.len());
        for commit in commits {
            if !kept_commits.contains(commit) {
                kept_commits.push(commit.clone());
            }
        }
        Ok(Self {
            summary: summary.to_owned(),
            commits: kept_commits,
            branch: branch.to_owned(),
            paths: kept_paths,
            claim_revision,
            written_at_ms,
            holder,
        })
    }

    /// Whether this checkpoint speaks for the claim as it stands: written at the current claim revision by the current holder.
    pub fn is_current(&self, claim_revision: u64, holder: &AgentId) -> bool {
        self.claim_revision == claim_revision && &self.holder == holder
    }
}

/// A full object name: 40 or 64 lowercase hex. An abbreviation is refused, as the target checks exactly the object named.
pub fn object_name_ok(name: &str) -> bool {
    (name.len() == 40 || name.len() == 64)
        && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A branch name git would accept under `refs/heads/` (`git check-ref-format --branch`, narrowed): printable ASCII with no space, none of
/// `~ ^ : ? * [ \`, no `..`, `@{` or `//`, no component that starts with `.` or ends with `.lock`, not starting with `-` or `/`, not ending
/// with `/` or `.`, and not `@` or `HEAD` alone. The target passes it after `--end-of-options`; this keeps an option or a revision
/// expression out.
pub fn branch_ok(name: &str) -> bool {
    if name.is_empty() || name.len() > MAX_BRANCH_BYTES || matches!(name, "@" | "HEAD") {
        return false;
    }
    if name.starts_with('-') || name.starts_with('/') || name.ends_with('/') || name.ends_with('.')
    {
        return false;
    }
    if name.contains("..") || name.contains("@{") || name.contains("//") {
        return false;
    }
    if !name.bytes().all(|b| {
        b.is_ascii_graphic() && !matches!(b, b'~' | b'^' | b':' | b'?' | b'*' | b'[' | b'\\')
    }) {
        return false;
    }
    name.split('/')
        .all(|part| !part.starts_with('.') && !part.ends_with(".lock"))
}

/// What a transfer asks, as its caller sent it: the content its transfer id stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferRequest {
    pub task_id: String,
    pub claim_revision: u64,
    pub target: AgentIdentity,
    pub target_run: RunId,
}

/// What a transfer did: the claim revision the target holds the task at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TransferOutcome {
    pub claim_revision: u64,
}

/// What a transfer id means for a task's receipts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Receipt {
    /// Never seen: the writer runs the transfer and records it.
    New,
    /// Seen with this same request: its first result, unchanged, whatever the task has done since.
    Replay(TransferOutcome),
    /// Seen with another request: refused (`task.transfer_reused`), nothing changes.
    Reused,
}

/// A task's transfer receipts, newest last, at most [`MAX_RECEIPTS`]. The writer keeps them with the task, durable before its answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Receipts {
    entries: Vec<([u8; 16], TransferRequest, TransferOutcome)>,
}

impl Receipts {
    pub fn from_entries(mut entries: Vec<([u8; 16], TransferRequest, TransferOutcome)>) -> Self {
        let excess = entries.len().saturating_sub(MAX_RECEIPTS);
        entries.drain(..excess);
        Self { entries }
    }

    pub fn entries(&self) -> &[([u8; 16], TransferRequest, TransferOutcome)] {
        &self.entries
    }

    /// What `id` means for `request`. An all-zero id names no transfer and is never recorded: the writer refuses it before this.
    pub fn lookup(&self, id: &[u8; 16], request: &TransferRequest) -> Receipt {
        match self.entries.iter().find(|(seen, _, _)| seen == id) {
            None => Receipt::New,
            Some((_, seen, outcome)) if seen == request => Receipt::Replay(*outcome),
            Some(_) => Receipt::Reused,
        }
    }

    /// Records a transfer the writer ran. The oldest receipt goes when the task already keeps [`MAX_RECEIPTS`].
    pub fn record(&mut self, id: [u8; 16], request: TransferRequest, outcome: TransferOutcome) {
        if self.entries.len() >= MAX_RECEIPTS {
            self.entries.remove(0);
        }
        self.entries.push((id, request, outcome));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::NodeId;

    fn agent(id: &str) -> AgentId {
        AgentId::new(id)
    }

    fn sha1(byte: char) -> String {
        byte.to_string().repeat(40)
    }

    fn checkpoint(
        commits: &[String],
        branch: &str,
        paths: &[String],
    ) -> Result<TaskCheckpoint, CheckpointError> {
        TaskCheckpoint::new(
            "tests pass, docs left",
            commits,
            branch,
            paths,
            7,
            1_700_000_000_123,
            agent("agent-1"),
        )
    }

    fn request(revision: u64, target: &str) -> TransferRequest {
        TransferRequest {
            task_id: "t-1".into(),
            claim_revision: revision,
            target: AgentIdentity {
                node: NodeId::new("laptop"),
                agent: agent(target),
                first_run: RunId::new([2; 16]),
            },
            target_run: RunId::new([3; 16]),
        }
    }

    #[test]
    fn a_checkpoint_keeps_full_commits_a_branch_and_lease_spelled_paths_once_each() {
        let made = checkpoint(
            &[sha1('c'), "b".repeat(64), sha1('c')],
            "feature/quota-move",
            &["./src//z.rs".into(), "src/a.rs".into(), "src/z.rs".into()],
        );
        let Ok(made) = made else {
            panic!("refused: {made:?}")
        };
        assert_eq!(made.commits, vec![sha1('c'), "b".repeat(64)]);
        assert_eq!(made.paths, ["src/z.rs", "src/a.rs"]);
        assert_eq!(made.written_at_ms, 1_700_000_000_123);
        assert!(made.is_current(7, &agent("agent-1")));
        assert!(
            !made.is_current(8, &agent("agent-1")),
            "pinned to the revision it was written at"
        );
        assert!(!made.is_current(7, &agent("agent-2")), "and to its holder");
        assert!(
            checkpoint(&[sha1('a')], "feature/HEAD", &[]).is_ok(),
            "HEAD is reserved only as the whole branch name"
        );
    }

    #[test]
    fn every_out_of_bounds_field_refuses_the_whole_checkpoint_and_names_it() {
        // One past the task_checkpoint limits in mesh-tools.md, independent of the implementation.
        for long in ["x".repeat(2049), format!("{}x", "ü".repeat(1024))] {
            assert_eq!(
                TaskCheckpoint::new(&long, &[sha1('a')], "", &[], 7, 0, agent("a")),
                Err(CheckpointError::Summary)
            );
        }
        for bad in [
            "abc".to_string(),
            sha1('A'),
            sha1('g'),
            "a".repeat(41),
            format!("{}G", "a".repeat(39)),
            format!("g{}", "b".repeat(63)),
        ] {
            assert_eq!(
                checkpoint(std::slice::from_ref(&bad), "", &[]),
                Err(CheckpointError::Commits),
                "{bad}"
            );
        }
        let many: Vec<String> = (0..17).map(|i| format!("{:040x}", i)).collect();
        assert_eq!(checkpoint(&many, "", &[]), Err(CheckpointError::Commits));
        assert_eq!(
            checkpoint(&[], "", &[]),
            Err(CheckpointError::Commits),
            "nothing to hand on"
        );
        for bad in [
            "-x", "/x", "x/", "x.", "a..b", "a@{1}", "a//b", ".hidden", "a/.b", "x.lock", "a b",
            "a~1", "a^", "a:b", "a?", "a*", "a[", "a\\b", "@", "HEAD", "é",
        ] {
            assert_eq!(
                checkpoint(&[], bad, &[]),
                Err(CheckpointError::Branch),
                "{bad}"
            );
        }
        assert_eq!(
            checkpoint(&[], &"b".repeat(201), &[]),
            Err(CheckpointError::Branch)
        );
        for bad in ["/etc/passwd", "../up", "C:/x", "a/*", "a\0b", "."] {
            assert_eq!(
                checkpoint(&[sha1('a')], "", &[bad.into()]),
                Err(CheckpointError::Paths),
                "{bad:?}"
            );
        }
        let paths: Vec<String> = (0..65).map(|i| format!("p{i}")).collect();
        assert_eq!(
            checkpoint(&[sha1('a')], "", &paths),
            Err(CheckpointError::Paths)
        );
        assert_eq!(
            TaskCheckpoint::new("", &[sha1('a')], "", &[], 0, 0, agent("a")),
            Err(CheckpointError::ClaimRevision)
        );
        assert_eq!(CheckpointError::Paths.field(), "paths");
    }

    #[test]
    fn a_transfer_id_replays_its_first_result_and_refuses_other_content() {
        let mut receipts = Receipts::default();
        let id = [9; 16];
        let original = request(7, "agent-2");
        let outcome = TransferOutcome { claim_revision: 8 };
        assert_eq!(receipts.lookup(&id, &original), Receipt::New);
        receipts.record(id, original.clone(), outcome);
        assert_eq!(receipts.lookup(&id, &original), Receipt::Replay(outcome));

        let mut task = original.clone();
        task.task_id = "t-2".into();
        let mut node = original.clone();
        node.target.node = NodeId::new("desktop");
        let mut first_run = original.clone();
        first_run.target.first_run = RunId::new([4; 16]);
        let mut target_run = original.clone();
        target_run.target_run = RunId::new([5; 16]);
        for (field, changed) in [
            ("task", task),
            ("revision", request(8, "agent-2")),
            ("node", node),
            ("agent", request(7, "agent-3")),
            ("first run", first_run),
            ("target run", target_run),
        ] {
            assert_eq!(receipts.lookup(&id, &changed), Receipt::Reused, "{field}");
        }
        assert_eq!(receipts.lookup(&id, &original), Receipt::Replay(outcome));
        assert_eq!(
            receipts.lookup(&[1; 16], &request(7, "agent-3")),
            Receipt::New
        );
    }

    #[test]
    fn every_byte_of_the_transfer_id_distinguishes_an_otherwise_identical_request() {
        let mut receipts = Receipts::default();
        let id = [7; 16];
        let req = request(1, "agent-2");
        receipts.record(id, req.clone(), TransferOutcome { claim_revision: 2 });
        for i in 0..16 {
            let mut other = id;
            other[i] += 1;
            assert_eq!(receipts.lookup(&other, &req), Receipt::New, "byte {i}");
        }
    }

    fn receipt(i: u8) -> ([u8; 16], TransferRequest, TransferOutcome) {
        let revision = u64::from(i);
        (
            [i; 16],
            request(revision, "agent-2"),
            TransferOutcome {
                claim_revision: revision + 1,
            },
        )
    }

    #[test]
    fn a_task_keeps_its_newest_receipts_only() {
        let mut receipts = Receipts::default();
        for i in 1..=34 {
            let (id, req, outcome) = receipt(i);
            receipts.record(id, req, outcome);
            let expected: Vec<_> = (i.saturating_sub(15).max(1)..=i).map(receipt).collect();
            assert_eq!(receipts.entries(), expected, "after transfer {i}");
        }
        assert_eq!(
            receipts.lookup(&[18; 16], &request(18, "agent-2")),
            Receipt::New
        );
        assert_eq!(
            receipts.lookup(&[19; 16], &request(19, "agent-2")),
            Receipt::Replay(receipt(19).2)
        );
    }

    #[test]
    fn receipt_age_follows_recording_order_even_after_a_restore() {
        let mut entries: Vec<_> = (1..=16).map(receipt).collect();
        // Transfer ids are opaque. The two oldest requests have the largest ids.
        entries[0].0 = [99; 16];
        entries[1].0 = [98; 16];
        let mut receipts = Receipts::from_entries(entries.clone());
        assert_eq!(receipts.entries(), entries);

        let (id, req, outcome) = receipt(17);
        receipts.record(id, req, outcome);
        let mut expected = entries[1..].to_vec();
        expected.push(receipt(17));
        assert_eq!(receipts.entries(), expected);
        assert_eq!(receipts.lookup(&[99; 16], &entries[0].1), Receipt::New);
    }

    #[test]
    fn restoring_receipts_keeps_the_last_sixteen_in_order_and_replays_the_stored_result() {
        for count in [0, 1, 15, 16, 17, 21] {
            let entries: Vec<_> = (1..=count).map(receipt).collect();
            let restored = Receipts::from_entries(entries.clone());
            let expected = &entries[entries.len().saturating_sub(16)..];
            assert_eq!(restored.entries(), expected, "{count} saved");
            for (id, req, outcome) in expected {
                assert_eq!(restored.lookup(id, req), Receipt::Replay(*outcome));
            }
        }

        // The stored result is authoritative, even if it cannot be inferred from the request.
        let original = request(7, "agent-2");
        let outcome = TransferOutcome { claim_revision: 12 };
        let mut restored = Receipts::from_entries(vec![([7; 16], original.clone(), outcome)]);
        let (id, req, later) = receipt(13);
        restored.record(id, req, later);
        assert_eq!(
            restored.lookup(&[7; 16], &original),
            Receipt::Replay(outcome)
        );
    }

    #[test]
    fn restored_receipts_distinguish_revisions_with_the_same_low_bits() {
        let id = *b"0123456789abcdef";
        let revision = (1_u64 << 32) + 7;
        let original = request(revision, "agent-2");
        let outcome = TransferOutcome {
            claim_revision: revision + 5,
        };
        let restored = Receipts::from_entries(vec![(id, original.clone(), outcome)]);
        assert_eq!(restored.lookup(&id, &original), Receipt::Replay(outcome));
        assert_eq!(
            restored.lookup(&id, &request(7, "agent-2")),
            Receipt::Reused
        );
    }

    #[test]
    fn a_checkpoint_at_all_four_limits_keeps_every_field() {
        let commits: Vec<_> = (0..16).map(|i| format!("{i:040x}")).collect();
        let paths: Vec<_> = (0..64).map(|i| format!("src/{i}")).collect();
        let summary = "ü".repeat(1024);
        let branch = "b".repeat(200);
        let made = TaskCheckpoint::new(&summary, &commits, &branch, &paths, 7, 0, agent("a"));
        let Ok(c) = made else {
            panic!("checkpoint at the limits refused: {made:?}")
        };
        assert_eq!(c.commits, commits);
        assert_eq!(c.paths, paths);
        assert_eq!(c.summary, summary);
        assert_eq!(c.branch, branch);
        assert_eq!(c.written_at_ms, 0);
    }
}

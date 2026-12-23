//! Pure domain model: projects, agents, terminals, worktrees, tasks, leases, and the rules of automatic hub takeover. No I/O, no
//! async, no platform code.
//!
//! Time is plain milliseconds since the Unix epoch (`u64`) passed in by the caller, so everything here is
//! deterministic and testable without clocks.

pub mod agent;
pub mod auto_takeover;
pub mod brand;
pub mod events;
pub mod filename;
pub mod flow;
pub mod flow_run;
pub mod held;
pub mod ids;
pub mod lease;
pub mod project;
pub mod restart;
pub mod secrets;
pub mod steady_clock;
pub mod task;
pub mod task_transfer;
pub mod team;
pub mod text;
pub mod worktree;

pub use agent::{Agent, AgentState, IntegrationLevel, StateSource, Terminal, TerminalPurpose};
pub use events::{Consumer, EventLog, ProducerId, Receive};
pub use ids::{AgentId, CheckoutId, NodeId, RunId, TaskId, TerminalId, WorktreeId};
pub use lease::{Lease, LeaseError, LeaseTable};
pub use project::{
    fold_project_id, former_ids, normalize_remote, normalize_remote_address, same_project,
    ProjectError, ProjectId, CASE_INSENSITIVE_HOSTS,
};
pub use task::{Task, TaskError, TaskState};
pub use team::{AgentIdentity, Role, TeamApplied, TeamChange, TeamError, TeamMember, TeamState};
pub use worktree::{Checkout, Worktree, WorktreeError};

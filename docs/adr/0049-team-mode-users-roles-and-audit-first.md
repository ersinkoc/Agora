# 0049. Team mode: users, roles and an audit trail first, Postgres only when SQLite is not enough
Status: Accepted
Date: 2026-11-10
Amended: 2026-11-23 (Amendment A below: the maintainer's decision on the question in #1049)

## Context
`docs/vision.md` lists a team (shared hub, several users, policies, audit) as a later phase, and the roadmap pairs it with
"Postgres". Today the hub is one owner's: sign-in codes and passkeys (ADR-0015), trusted device keys per node (ADR-0028), signed
grants (ADR-0041), and an event store behind the `EventStore` trait with a SQLite implementation. Nothing says who did what beyond
the device that signed it, every signed-in client sees every project, and `docs/architecture.md` promises an append-only audit log
that does not exist as a view or export. Postgres is a storage choice; what a team actually needs is identities, limits on what each
may see and do, and a record. Building the storage first would cost a heavy dependency and a second backend to keep correct
before any of that exists.

## Decision
1. **Order of work:** (T1) users and roles on the existing SQLite hub; (T2) the audit trail, viewable and exportable; (T3) a Postgres
   `EventStore` only when a measured need appears (many users, hub high availability), behind the trait that exists. Each step ships
   alone and leaves a single-owner hub unchanged: a hub with one user and no roles file behaves as today.
2. **Users and roles:** a user is an id, a display name and the devices they enrolled (ADR-0028 devices gain an owner). Three roles:
   `owner` (everything, manages users), `member` (works in the projects granted to them: start and stop agents, type, approve what
   their devices sign), `viewer` (read only; no commands, no approvals). Roles are held by the hub and shown in the page; they are
   not a security boundary on their own.
3. **The node stays the authority (ADR-0020):** a node trusts device keys, not roles. What a role may not do is enforced twice: the
   hub refuses the routed command, and the node's policy lists which trusted devices (hence users) may sign grants and approvals for
   it. A compromised hub can neither promote a viewer nor forge a member's signature.
4. **Project visibility:** a project is visible to the users the owner adds to it; the hub filters snapshots and events per user
   before they leave it. Nodes are machines, not users; an owner sees all of them, members see the machines that run their projects.
5. **Audit trail:** every routed command, approval decision, grant, sign-in and role change is appended with who (user, device),
   what, where (node, project, agent) and the outcome, in an append-only table that no client command can edit or delete. A page lists
   and filters it, `agora hub audit export` writes it as JSON lines. Terminal bytes and message bodies are not in it, only that they
   happened (ADR-0022: bytes never go through the event store).
   K18 (2026-12-04): a signed decision the machine reports (`ApprovalResolved`) without a routed command that ended `ok` still gets
   its decision row, as the signer device's person, never counted as verified by the hub (a machine's report is a claim), its outcome
   marked `:late` (the hub's own command for that request had failed) or `:machine` (decided at the machine, or answered after the
   hub restarted: which decisions it routed the hub keeps in memory only, so after a restart it cannot say "late"). One row per
   request, only for a request the hub's view holds undecided for that machine, at most 60 reports a minute from one machine; a
   report the hub knows nothing about waits 2 s for the hub's own row of a command it may have just sent. Only an unanswered command
   (`node.timeout`, `node.offline`, a send that failed) makes a later report "late"; any other refusal leaves it the machine's.
   Activity shows "late" or "from the machine" and the person in a quieter style; its person filter (`who=`) matches these claims too.
6. **Sign-in:** passkeys and one-time codes stay; OIDC is added only for team mode and only as an additional way to prove a user id,
   never a replacement for the device key that signs approvals.
7. **No cloud or multi-tenant mode here.** That is separate and out of scope.

## Consequences
- Needs protocol additions (a user on enrollment and on command audit lines, role errors such as `hub.role_denied`) and schema
  fixtures; each slice carries them and an ADR note if the schema changes.
- The hub's filtering per user is a new place where a bug leaks data; tests must prove a member never receives another project's
  events, through the snapshot and the live stream.
- Postgres is deferred rather than rejected: the trait stays the seam, so nothing built now blocks it.
- A single-owner hub pays nothing: no roles file, no filtering, the audit table is the only addition and is small.

## Alternatives considered
- **Postgres first:** the roadmap's wording, but it adds a server to run and a dependency before the features that would use it.
- **One shared owner account:** what teams do today; no audit of who acted and no way to give someone read-only access.
- **Roles enforced only by the hub:** simpler, but a hub compromise would then grant everything, against ADR-0020.
- **Full ACLs per object:** more flexible than three roles and project membership, and far more to build, explain and get wrong.

## Amendment A (2026-11-23, #1049): a member chooses folders and starts agents in their projects
**Why.** Decision 2 lets a member "work in the projects granted to them", but the hub refused every folder command to members
(`DirectoryList`, `DirectoryInspect`, `AgentLaunch`, ADR-0052/0053), so a member could not choose a folder or start an agent in one even
inside a granted project. The maintainer decided on 2026-11-23 (relayed to the agent fixing #1049): yes, a member with a project grant
may browse that project's folders on its machine and start agents there; viewers stay read-only; nothing outside the granted project
is allowed.

**Decision** (the maintainer's answer above; points 1 to 6 are how #1049 implements it, for the maintainer's review with that PR).
1. The hub lets a member's `DirectoryList`, `DirectoryInspect` and `AgentLaunch` through only when the machine the request names is
   the one the grant names and the folder is one of that project's folders on it or below one. A project's folders are the ones that
   machine reported for it (its checkouts, and each workspace's repository root, or its folder when it is no repository), as
   `agora hub user projects` lists them. The nearest reported folder that holds the path decides, as a node places a folder for a
   device limited to some projects: a folder of another project inside a granted one is that other project's, and a folder reported
   for two projects is neither's.
2. The path must be absolute and plain in that machine's spelling: no `.` or `..` part, `/` only as a separator on a Unix machine,
   and on Windows no part ending in a dot or a space and no `:` but the drive's. An empty path (the home folder) is refused.
3. The machine follows links. A listing or a folder's details is therefore checked again in the machine's answer, which names the
   folder it really opened: when that folder is not inside the granted project (a link inside the project that leads out), the member
   gets `auth.forbidden` instead of the answer; a listing whose way up leads out of the project keeps no way up. A start needs no
   second check: a node starts only in the exact real folder named and refuses a path through a link, and the start must name the
   project the hub found for the folder, which the node checks against the folder's own identity.
4. As a node refuses them to a limited device, a member may not make a new project identity (`create_project_id`) or accept a
   changed one (`accept_identity_change`).
5. A refusal stays `auth.forbidden` with `action` set to the refused command's schema name, so clients word it for the person's role
   (#1044). A viewer's folder commands are refused as before, granted project or not.
6. This is the hub's check. The node stays the authority (decision 3): a member's device that the node's policy limits to some
   projects is checked there again by the node's own records.

## Amendment B (2026-12-02): a member sees and works on the shared board of their project

Status: **Accepted** (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K3). Written by agent-113 after the maintainer asked for a professional Kanban that stays clean
with many agents and machines (2026-12-02).

**Context.** A member sees only the projects they were granted, as `MACHINE/PROJECT` pairs. The shared board of a project on two or
more machines is hidden from them. `scope.rs` says why: "the shared board spans machines, so no single grant covers it". So in a team,
only the owner sees the board, and a member cannot give, follow or review work on their own project.

**Proposal.**
1. **Who sees the board.** A member sees the shared board of project P when they hold a grant for P on at least one machine. A viewer
   with such a grant sees it read-only.
2. **What they see.** Every task of P: title, status, subtasks, dependencies, review state. A task's owner, its task-time context
   (machine, branch, workspace, conversation) and its held paths are shown only when the owning agent runs on a machine where the member
   holds P. Otherwise the card says "an agent on another machine", with no name, path or branch. Reports (`TaskReviewRead`) follow the
   same rule.
3. **What they can do.**
   - Give an open task only to an agent they can see. This is the existing `TaskDispatch` check, now with the board's project.
   - Accept or return a report only for a task whose owner they can see, or one the owner allows members to decide. Decided with the amendment: the
     owner only, until a person asks for more.
   - Mark a task for idle pickup: owner only.
   - Board settings: owner only.
4. **Events.** The hub's scope follows a board event when the member holds the board's project on some machine. It redacts the owner
   and context fields as in point 2. `TaskPickupEligible`, `TaskPickedUp`, `ProjectNoticesChanged` and GitHub events stay owner-only.
5. **No schema change.** The redaction blanks existing fields. A member's window already shows "unknown owner" for an empty owner.

**Open questions.**
1. Is a grant on one machine enough to see the whole board, or must the member hold P on every machine of the board?
2. May members accept or return reports?

**Verification (when built).**
- A member granted P on machine A sees P's board. Tasks owned by agents on A show their owner and context. Tasks owned on B show
  "an agent on another machine".
- No event, snapshot or report leaks B's agent name, path or branch.
- A viewer sees the board but cannot act on it.
- A member without P sees nothing of it.

**Authorization implementation (t-945).** Members and viewers with a grant for the board's project can use `TaskRead` and
`TaskReviewRead`. A hidden reporter's report returns empty summary and references, so the response contains no report content.
A missing task or stale report revision keeps its existing error for an authorized reader. A viewer's read may restore a stored
board, using the same idempotent restore as an owner's read. Scoped windows continue to omit shared board snapshots and events
while the projection waits for the addendum.

### Amendment B addendum (2026-12-04): preserve the status of a task with a hidden owner

Status **Accepted**, option (a) (t-945): the maintainer chose the separate flags directly to agent-113, 2026-12-04. It replaces
point 5 of Amendment B. Decision K3 and the other points continue to govern
access to the shared board.

The window and TUI infer whether an unfinished card is open from its owner field. If the hub blanks that field to hide the owner's
identity, a held card can appear in the backlog. The client needs to distinguish an open card from one held by an agent outside the
person's project grants.

- Add `bool owner_redacted = 13` to `TaskSnapshot` and `bool owner_redacted = 6` to `TaskChanged`. The hub sets it when a scoped
  window can read the shared task but cannot see its present owner. It clears the owner ID and applies the context and held-path
  redactions in point 2. Clients preserve the card's status and show the localized “an agent on another machine” label for a hidden
  owner. When an update hides an owner, clients also discard any previously cached owner context. An absent flag means false.
- Add `bool scoped_shared_boards = 4` to `Subscribe`. Updated windows and TUIs opt in on each subscription. Subscribers without the
  flag keep the existing scoped board view. The opted-in projection applies the same rules to initial snapshots, overflow
  snapshots at the same position, replay, and live updates.
- The hub derives the flag from grants and task data at the window boundary. Node input cannot assert it. Durable events, replication
  and the owner's stream keep their current shape and values. The subscription option and projected flag confer no command permission.

The alternative is a reserved string in the owner ID. An older client could show it as an agent name or pass it to agent lookup or
routing. A separate boolean keeps the identity field available solely for a real agent key and lets the hub require client opt-in.

After approval, add wire fixtures for the three fields and verify that older payloads decode with false defaults. Check open,
visible-owner and hidden-owner cards across snapshots, replay and live updates, including a change from visible to hidden owner.

**Built (hub, t-945, 2026-12-04).** The schema and fixtures are on main (cf15a90ee). The hub projects the board for a scoped window
that sets `scoped_shared_boards`: `Scope::cut_shared_boards` adds the hub-board tasks of every project the person holds on some
machine to its cut (no legacy row), each with its owner, anchor, give-back agent and reason, and report reporter left out by their own
agent, and `owner_redacted` set for a hidden owner, in the snapshot and its overflow; `Scope::project_board_event` does the same to the
live `TaskChanged`, `TaskAnchorChanged`, `TaskFieldsChanged`, `TaskReviewChanged`, `TaskParentLinked` and `TaskReviewEnabled`, and drops any
other shared-board body. A scoped window still gets a fresh snapshot and no replay. `created_by` is a person (the hub's user id), kept;
the reviewer is a person, kept. Threat model T112.

**Built (window and TUI, t-945, 2026-12-04).** The window and the TUI set `scoped_shared_boards` on every subscription. A task with
`owner_redacted` stays held (Doing in the TUI, `claimed` in the window's board model, never open or offered to idle agents) and shows
"An agent on another machine" (`board-owner-elsewhere`, `tui-board-owner-elsewhere`); when an update hides the owner, the window drops
the anchor it kept for the task (the TUI reads every change from a fresh snapshot). A node's own row is never taken as hidden.

## Amendment C (Accepted 2026-12-12): when T3 starts, measured

Status: Accepted 2026-12-12 (the maintainer, 2026-12-12: "11 öneriyi de kabul ediyorum"); proposed by agent-225 and agent-224 (M2.4). The plan behind it is
[the Postgres store plan](../reviews/2026-12-12-postgres-store-plan.md).

Decision 1 starts a Postgres store (T3) "only when a measured need appears". This amendment says what that measurement is, so T3 is not
built for a deployment nobody runs and is not forgotten when one appears. T3 starts when a real hub shows any one of:

- sustained ingest above 1,000 events a second (for an hour), as the hub's metrics (ADR-0136) count it;
- a `hub.db` above 10 GB;
- more than 50 people with accounts on one hub;
- an owner who must keep the hub's data in a Postgres they already run (a compliance or operations rule, said by that owner).

Measured on blackview's hub on 2026-12-03: a peak of 30 events a second against 12,000 a second the store applies, 46 MB after 21.5
days. High availability, the other need decision 1 named, is ADR-0086's standby and takeover. Until a trigger is met, new SQL in the
hub goes through `SqliteStore` methods (in `store.rs` or its area's module), never through a raw connection from `lock()`, so the seam a
second store needs does not grow. When T3 starts, the deployment shape (a Postgres hub replaces ADR-0086's replication with the
database's own and takes over through an advisory lock), the optional dependency and the networked append's budget (ADR-0022) are an
ADR of their own.


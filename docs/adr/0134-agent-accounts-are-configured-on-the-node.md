# 0134. Agent accounts are configured on the node
Status: Accepted
Date: 2026-11-27
Accepted: 2026-11-27 (maintainer approval in chat).

## Context

ADR-0084 covers named node secrets and kind-scoped environment injection. M3.10 still needs a
decision on login and account selection. Some tools store subscription sessions in a configuration
directory. Others consume a key or have an ACP authentication method. The current agent-account
design sketches several mechanisms with different trust boundaries.

## Decision

1. Start with one explicitly selected account on one node per agent launch. The node manages opaque
   account IDs, kind, an owner-chosen label and an isolated configuration root for kinds whose
   manifest and runtime can enforce that separation. Default launch keeps the existing behavior
   for agents that use their ordinary local configuration. An explicitly chosen account either
   launches in its own root or fails with a stable reason. It never falls back to another account.
2. Provision, authenticate and remove managed accounts using node-local owner commands. Interact
   with a verified native login flow locally, or through an OS-authenticated SSH terminal. For a
   key-based account use the node's existing local secret mechanism and store its reference only.
   Keep provider credentials, device codes, configuration paths and login output off the hub.
   Use the kind's verified configuration isolation mechanism and node-owned metadata. Grant a
   confined agent only the access it needs to its selected account directory under node policy.
   Refuse managed accounts for kinds whose supported releases cannot guarantee isolation.
3. Determine readiness with a manifest-declared, bounded node-side status check. Report an enum
   such as unknown, ready, needs login or unavailable. The check reveals no identifiers from the
   provider and is neither a login nor a guarantee that the next provider request will succeed.
   Cache its result and invalidate it on account or credential changes. A request may omit the
   check when the manifest cannot perform a safe one. A local launch must remain possible without
   the hub.
4. In a later, separately approved schema step, let authorized owner windows read an opaque
   account ID, kind, label and coarse status from a visible node, and choose it on launch. Include
   the selected ID in the existing node-verified signed launch authorization. Require the
   applicable capability and current node policy. Legacy launches keep their prior defaults.
   Team sharing of account metadata and browser-based login require their own access decisions.
5. Removal refuses new launches and resumes using that account. Initially refuse local removal
   while a run uses the account, so the owner can stop it explicitly. After removal, an interrupted
   session that referenced that account requires explicit recovery. It does not silently switch
   identities. Provider-side revocation remains a provider operation. The node audit records
   account ID, kind, action and outcome, with no provider identifier or login details.

## Alternatives

- Send login screens or credentials through the hub. This would extend connection, storage and
  support surfaces to authentication data and would need a separate protocol and threat model.
- Reuse the user's default configuration for every identity. That cannot isolate accounts and
  can silently bill or act under the wrong one.
- Use only environment keys. Keep that supported under ADR-0084 for compatible tools. It does
  not cover subscription sessions or explicit profile selection.

## Consequences

The first implementation can establish real per-kind behavior without changing the hub protocol.
Owners authenticate where credentials are held. A later UI can choose an existing account after
the signing and visibility rules have protocol approval.

## Verification

Use a fake provider and fake manifest kinds. Show that two accounts and the normal launch use
separate state, that one cannot fall back to the other, and that inherited credentials do not
override the explicit selection. Cover denied policy, incompatible kind, failed or timed-out status,
launch without hub, removal with a live or interrupted run, substituted account ID in a signed
launch, and unauthorized enumeration. On each supported kind, a person verifies its documented
login and configuration isolation on a real release before enablement.

## Amendment A: where account folders live, so a confined agent can be given its own (Accepted 2026-12-01, t-574)

Status: **Accepted** 2026-12-01 (the maintainer's "evet hepsine evet" of 2026-12-01, to agent-113's recommendation list). The answers: point 3 (an account remembers the strictest confinement it ran under) yes; `agora node account trust` resets it; the move happens at start, never under a running or interrupted run. Built for Linux and macOS (t-603, `crates/agora-node/src/accounts.rs`; measured on both) and for Windows (the ACE through the confinement ledger, taken back when the agent ends; measured on WHITE by `crates/agora-node/tests/confined_account_folder.rs`).

**The problem.** Decision 2 says a confined agent gets only the access it needs to its selected account folder. The node-local step put
the folders at `<data>/accounts/<id>/home`, inside the node's data folder, so a confined agent with a chosen account is refused
(`agent.account_unavailable`, `confined`). On Linux, Landlock cannot grant a folder and keep a part of it closed, so the node keeps its
own paths closed by refusing any grant that reaches them, and it refuses any write grant at or below the data folder (T86: one
agent could rewrite what the node keeps there for others). A login and the tool's settings are written into the account folder, so
the grant has to allow writing, and inside `<data>` it never can. The one exception today is a per-start runner folder the node makes
and removes.

**Proposal.**
1. **Folders beside the data folder.** Account folders move to `<agora home>/accounts/<id>/home`, a sibling of `data` like `worktrees`.
   The index (`account`, `use` lines) stays in `<data>/accounts/index`, which no agent is granted. The node's home is protected as a
   whole, but a grant spelled below it is the opening the node meant, as worktrees are today (`first_protected_reachable`), and the
   write rule of T86 covers only the data folder. A node whose data folder is not inside a home of its own (an explicit `--data` in
   the user's home) uses `<data>/../agora-accounts/<id>` only when that parent is the node's own; otherwise a confined launch with an
   account stays refused (`confined`), as now.
2. **The grant.** A confined launch with account `A` gets read and write on `<home>/accounts/A/home` and nothing else of the accounts
   folder: no other account's folder, not the index, not the folder above. No change to the agent's other grants.
   - Linux (Landlock): one more `write` path in the profile; the node's refusal check and the platform's `closed` check run as for any
     grant. A link planted inside the account folder is caught as for a worktree (#1146): the folder is opened by its own path.
   - macOS (Seatbelt): the folder is added to the writes and, if the node's home is in `deny`, reopened after the deny rules (the last
     matching rule wins, as for the agent's own sockets).
   - Windows (ADR-0050 restricted token): an ACL entry for the agent's own SID on that folder, recorded in the confinement ledger before
     it is added and removed when the agent ends (`recover_stale` undoes one a crashed node left), exactly as for its worktree.
3. **No way out through the account (new rule).** An account folder holds files the tool runs or obeys later (settings with hooks,
   plugins). A confined agent that writes them could make a later run of the same account that is not confined, or confined more
   loosely, run its commands: an escape. So an account records the strictest confinement it has been granted to; a launch confined
   less strictly than that is refused with `agent.account_unavailable` and a new reason `confinement`, until the owner resets it
   (`agora node account trust <id>`, which says what it means). The ordinary configuration is never affected, since it is not an
   account.
4. **Moving the existing folders.** At node start, and again before a launch that needs it, each account whose folder is still at
   `<data>/accounts/<id>` is moved to the new place with one rename (both are in the node's home, normally on one file system; across
   file systems, copy and then remove, with the move recorded first so a crash midway finishes it at the next start). An account in
   use is not moved: the ledger now says which run started with which account (t-574), and a running or interrupted agent of that
   account keeps the old path, so that account moves when it is no longer used. A resume after the move gets the new path (the tool
   finds its own files there, since only the folder above changed). Moving changes nothing the hub sees.
5. **Audit.** The node's audit gets `account_move` and `account_grant` rows (id, kind, outcome), with no path and no provider
   identifier, as decision 5 says for the others.

**What it changes in the decisions.** Decision 2 is built as written (a confined agent gets its own account folder). Point 3 is new:
an account can be held to a confinement level. Point 4 is a one-time move of node-local files. No protocol change.

**Questions for the maintainer** (answered 2026-12-01: 1 yes, 2 `trust`, 3 at start).
1. Is point 3 wanted, or is the account folder considered the owner's own (so a confined run may write anything a later run trusts)?
2. Is `trust` the right owner command for resetting it, or should a reset need a new account (the folder is the risk, not the label)?
3. Move at start (as proposed), or only when the owner runs `agora node account move`?

**Verification (when built).** A confined fake agent with account A reads and writes `A/home`, and cannot read `B/home` or the
index, on Linux, macOS and Windows. A grant swapped for a link into `<data>` is refused. An unconfined launch of an account a confined
run wrote is refused until it is reset. A crash midway through a move finishes at the next start. A running agent's account is not
moved under it.

## Built: decision 4, choosing an account from the window (M3.10, 2026-12-02)

Steps 1 (schema, f5620d92c), 2 (node and hub, 3797c66d1) and 3 (the web window) are built. The protocol is in
`docs/specs/protocol.md`, "Agent accounts from the window"; the threat model row is T101; the window's part is in
`docs/ux/main-window.md` (the start window's **Account** row and the pane's account chip). The terminal client's start in a folder asks
the same (t-6790, 2026-12-19): with the machine's accounts for the kind listed, the machine's choice first, then each account with its
status, then the tool's own sign-in when the machine chose one; the answer is signed over `directory-action-v5` and sent in
`AgentLaunch.account_id`, and the conversation question lists that account's conversations.
- An owner window lists a kind's accounts (`AgentAccounts`, signed for the kind; id, label, status, the kind's choice; never a folder)
  and chooses one on launch (`AgentLaunch.account_id`: an id, `none`, or empty as before), signed over `directory-action-v5`. A
  node accepts both actions only from a device marked as the owner's own and without a project limit (K17). The hub refuses a
  member's launch that names an account.
- Statuses (decision 3): the kind's check, at most 4 at once, a window's answer within 10 s, kept 5 minutes, dropped when the accounts
  change.
- **Behaviour change (decision 5):** a run keeps the account it started with. Before, every launch of an agent, a restart after a crash
  and a resume included, took the kind's *current* choice (`agora node account use`), so a run could come back under another identity.
  Now the supervisor pins each run's account (`launched_accounts`, the same record the session ledger keeps): a crash restart reuses it,
  a resume uses the ledger's (`agent.account_unavailable` `removed` when that account is gone), and only a ledger entry from an older
  node, which names none, takes the kind's choice as before. A t-606 sign-in runs in the account its start chose.
- `AgentStarted.account_id` and `AgentSnapshot.account_id` say which account a run uses, to the owner's full window only.

## Status of the build (2026-12-13, t-6792)

Corrections to text above, found by the ADR sweep 0100-0176 (`docs/reviews/2026-12-12-adr-sweep-0100-0176.md`); no decision is changed.

- Amendment A: "Proposal" is stale: it is Accepted 2026-12-01 and built (`ed6538d97`, `23ef8398a`).

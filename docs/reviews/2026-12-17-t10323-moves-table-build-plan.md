# t-10323: a known-moves table folds a transferred repository's project ids (read-only build plan)

gmktec-ubuntu/agent-42, 2026-12-17, at the leader's request. This note plans the build of
[ADR-0189](../adr/0189-a-repository-transfer-keeps-its-projects.md), which is still **Proposed**. Nothing is built until the maintainer
accepts it. Code facts are from the tree at `6e8fe2f6a` and later.

## 1. The one place the id is folded today

[ADR-0115](../adr/0115-a-repository-on-a-case-insensitive-host-is-one-project-whatever-the-case-of-its-url.md) folds letter case in
`crates/agora-core/src/project.rs`, in two functions that every other crate already calls:

- **`normalize_remote(url)`.** A node computes a checkout's id from its remote with it (`directory::inspect` and
  `git::discover_checkout`). It ends with `fold_path(host, path)`, which lowercases the path on the hosts in `CASE_INSENSITIVE_HOSTS`.
- **`fold_project_id(id)` and `same_project(a, b)`.** These fold an id text that someone else made: an older node's event or a stored
  value.
  - The hub applies them on read: `projection::fold_event` for `CheckoutDiscovered`, `AgentStarted`, `AgentInterrupted`,
    `TaskChanged`, `LocalTaskBoardChanged`, `TaskDispatched` and `WorkspaceRegistered`; and `users.rs`, `quota_view.rs`,
    `task_anchor.rs`, `route_advice.rs`, `github.rs`, `helpers.rs`.
  - The node applies them in `mesh_server/server.rs` (19 uses), `mesh_server/hub_team.rs`, `directory.rs`, `github/*`,
    `control/execute.rs` and `ledger.rs` (`recorded_project`).
  - So do the TUI (`board.rs`) and `crates/agora/src/teamgrant.rs`.
  - The web takes ids from the hub, already folded, and folds nothing itself.

**So the table belongs in these two functions.** Every call site above then folds a move as it folds case today, with no change of
its own.

## 2. The change in agora-core

- **The table.** `pub const KNOWN_MOVES: &[(&str, &str)] = &[("github.com/ersinkoc/agora", "github.com/agorawing/agora")];` sits
  beside `CASE_INSENSITIVE_HOSTS`, with the same comment: it is data, never a node setting.
- **Exact matches only.** Each side is a whole normalized `host/path`, lowercased, without `.git`. Neither a prefix nor a sub-path
  matches: `github.com/ersinkoc/agora2` and a GitLab sub-group stay their own.
- **`fn moved(host_path: &str) -> Cow<str>`.** It returns the target of an exact match, else its input. A chain A→B→C is followed to
  its end, bounded by the table's length, so a cycle cannot loop. A test asserts the table has no cycle and that every entry is
  already normalized.
- **Where it applies:**
  - `normalize_remote` applies `moved` to `host/path` after `fold_path`;
  - `fold_project_id` applies it to `host/path` after its case fold and `.git` strip, keeping `#root`.

  Ids of other forms (a portable `id:…`, a `folder:…`, a `#root` with no remote) are unchanged, as today.
- **Which id wins.** The new location's id, as ADR-0189 decision 2 has it. Stored events are not rewritten: the fold happens on read,
  exactly as ADR-0115 does it.

## 3. What the case fold did not need, and the move does: stored keys

The case fold met few stored keys, because ids written by nodes were mostly lowercase already. A move is different. Every value
**stored under the old id**, by this node or the hub, stops matching once the node computes the new one. Unless such a value is read
through `fold_project_id` or `same_project`, it is orphaned silently.

So the build's first step is an audit, store by store. Each one either already compares through `same_project` or `fold_project_id`
(then nothing changes), or gets a fold on read (a migration only if reading cannot fold). Candidates found by a grep, to be checked
one by one:

| Where | What is keyed by project id | Today |
| --- | --- | --- |
| node | the local task board and its files (`mesh_server`, `agora-mesh` `board_*`) | partly through `same_project`: check every lookup |
| node | the session ledger's `project_id` | `recorded_project()` uses `same_project` |
| node | confirmed folder bindings (`directories.previous`) | `same_project` in `directory.rs`: check |
| node | GitHub links (`github/gh_config.rs`, `actions.rs`) | fold used: check every key |
| hub | `project_names.rs` (display names) | check |
| hub | `shares.rs`, `handoff.rs`, `board_recover.rs` | check |
| hub | team grants and roles (`users.rs`) | folded on read |
| hub | `user_settings` `frame_colours` (ADR-0113): the window writes keys and the hub never reads them | **the web must map an old key** (or the hub folds the value's keys on read): check |
| hub | the audit chain | never rewritten; it shows the id as recorded (history) |

## 4. Tests

These are ADR-0189 decision 5's tests, made concrete:

1. **Golden ids.** These forms of the old and the new remote, each with the same root, give one id, `github.com/agorawing/agora#<root>`:
   - `https://github.com/ersinkoc/Agora(.git)`
   - `git@github.com:ersinkoc/agora.git`
   - `ssh://git@GitHub.com/Ersinkoc/Agora.git`
   - `https://github.com/agorawing/agora`
2. **Not folded:** `github.com/ersinkoc/agora2`, `github.com/agorawing/other`, a self-hosted `git.example.com/ersinkoc/agora`, and a
   portable id.
3. **The table:** no cycles, every entry normalized, and a chain followed to its end.
4. **The hub:** events from an old node (old id) and a new node (new id) project into one project, the same way the ADR-0115 fold tests
   run.
5. **The node:**
   - a binding confirmed under the old id is accepted under the new one, with no "identity changed" prompt;
   - a ledger entry recorded under the old id still finds its project;
   - for every store the audit (section 3) found, its own test reads back a value stored under the old id.
6. **A store written before the change reads back unchanged.**
7. **The existing ADR-0115 tests.** Three of them use this repository's own URL as their example:
   - `crates/agora-core/src/project.rs:321`;
   - `crates/agora-node/src/directory.rs:1457`;
   - `crates/agora/tests/hub_cli.rs:1439`.

   With the table, their expected ids become `agorawing`. ADR-0189 says the ADR-0115 tests "stay as they are". The proposal is to give
   those three a neutral example (`owner/repo`), so that they keep testing case alone and the move has its own tests (question 1).

## 5. Docs

- `architecture.md`: the project-identity paragraph.
- `protocol.md`: the id text.
- `normalize_remote`'s doc comment.
- The glossary's Project row.
- A changelog fragment, about the same project shown once after the move.
- The ADR's "Built" note.

## 6. Order and gates

1. **Core:** `KNOWN_MOVES`, `moved`, its use in both functions, tests 1–3 and 7.
2. **The audit of section 3:** a fold on read wherever a stored key is compared without folding, with tests 4–6. This is the risky
   part (project identity, hub and node stores), so it gets an independent read.
3. **The web:** the `frame_colours` keys, if the audit confirms the gap.
4. **Docs.**

It ships in a release that every machine runs **before** the transfer (ADR-0188 decision 7), together with t-10322's redirect test.
Until the transfer, ids print as `github.com/agorawing/agora#…` while clones still point at `ersinkoc`. That is intended: one id
before and after.

## 7. Questions

1. Give the three ADR-0115 tests that use `ersinkoc/agora` a neutral example (proposed), or change their expected ids?
2. Follow chains (A→B→C) as proposed, or allow one level only?
3. For a stored key the audit finds unfolded: always a fold on read (proposed, as ADR-0115 does), and a migration only where a read
   cannot fold?

## Answers (the leader, 2026-12-17)

1. The three ADR-0115 tests that use this repository's URL move to a neutral example repository. The move has tests of its own.
2. Chains A→B→C are followed, with a cycle guard and a test.
3. Fold on read, with no migration of stored values (as ADR-0189 says). Each store in the audit table gets a test that reads back a
   value stored under the old id.

The build starts when the maintainer accepts ADR-0189.

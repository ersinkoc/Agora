# 0039. A shared board for tasks, channels and leases across nodes
Status: Accepted
Date: 2026-11-09
Accepted: 2026-11-09 (maintainer's explicit approval in chat: "0039'u onaylıyorum")

## Context
Phase 5's exit criterion: two agents on different machines complete a task with a handoff and no file collisions. Today every node
has its own broker: tasks, `#channels` and file leases are node-local, and only direct messages cross nodes (ADR-0031, ADR-0035).
So two agents working on the same project from two machines cannot see each other's tasks, cannot hand a task over, and can both
edit the same path in their own checkouts. Nodes stay autonomous (an agent never depends on a live hub), the hub only routes and
stores references, and mesh content is untrusted.

## Decision
**The unit is the project, and its board lives in the hub.** A project is identified machine-independently (`project_id`, already
in `CheckoutDiscovered`). The hub keeps, per project, a *board*: the task list (with dependencies, owner, status), the `#channels`
named inside that project, and the path leases. A node's mesh tools keep working exactly as today for an agent whose project is
only on that node; the board is used when the project has checkouts on two or more online nodes (the hub tells each node, in the
answer to its first board call, whether the project is shared; until then calls stay local).

**Authority and ordering.** The hub is the single writer of a board, so claims and leases are decided in one place and in one
order: `task_claim` and `lease_acquire` are atomic there (all-or-nothing for several paths, as now). Leases carry a TTL and are
renewed by the holder's node while the agent runs; a node that goes offline loses its leases when the TTL ends (the hub never holds
a lease for a dead machine longer than that). The board is stored in the hub's SQLite file with the rest of its state and is part of
its backup.

**Failing closed.** When the hub is unreachable, a shared project's board calls fail with a clear error (`board.unavailable`) and
the agent keeps working in its own worktree with its local tools; nothing about running an agent depends on the board. Edits are
not blocked by the board: a lease is advice agents follow through the mesh (as with local leases today), and the final guard
against two agents' work colliding is still git (each agent has its own worktree and branch).

**Protocol** (new messages and numbers only, ADR-0006): node → hub commands on the existing node-to-hub command path (the one
`MeshPost` uses, ADR-0031) `BoardCall { project_id, tool, arguments_json }` answered with `BoardResult { ok_json | error }`, where
`tool` is one of the mesh tools that touch shared state (`task_*`, `lease_*`, channel send/read, `handoff`). The hub stamps the
caller's `origin` node and agent as for `MeshPost`, so a node cannot act for another node's agent. Board changes are announced to
the owner's clients as events (`TaskChanged`, `LeaseGranted`, `LeaseReleased`, `HandoffCreated` already exist) so the console can
show the board. A handoff is a task owner change plus a message to the receiving agent, both in one hub transaction.

**What does not change.** The hub still cannot widen node policy or answer approvals; board content is untrusted text like any mesh
content (clients render it as plain text); `mesh.remote = false` on a node (ADR-0031) also stops it from using shared boards.

## Amendment A (accepted by the maintainer 2026-11-11: "0039 Ek A kabul"): the board stays in use while it holds unfinished work

Found by the shared-board test on real nodes (macos machine, `comms`, findings B1 to B3 in `docs/backlog/lan-test-findings.md`). The decision above uses the board "when the project
has checkouts on two or more online nodes". When one of the two nodes drops, the project stops being shared: the remaining node falls back to its local broker, the hub's tasks vanish
from its view, a task it creates meanwhile stays local and is never merged, can take an id (`t-1`) that a different task on the hub board already has, and a handoff to the offline node
answers `mesh.recipient_unknown` instead of `node.offline`.

**Amended rule.** For a node that has a checkout of the project, the hub answers that the project is shared when the project has checkouts on two or more online nodes **or** its board
holds a task that is open or claimed, or a lease that has not ended. While the hub is reachable such a node keeps using the hub's board; when it is not, the board calls fail with
`board.unavailable` (as for any shared project). A board with no unfinished work (every task done, no live lease) and one online node goes back to the local broker. A node still cannot
use a project it has no checkout of.

**Consequences.** Tasks made while a node is offline go to the one board, so ids never collide and nothing needs merging; a handoff to an offline node fails with `node.offline` and moves
nothing; the hub's `shared` answer changes, the protocol does not. Local-only projects (one node, no board work) are untouched.

## Amendment B (accepted by the maintainer 2026-11-11, "0039 Ek B kabul"): local work moves to the board when a project becomes shared

Found by the macos machine (`comms`, finding B6 in `docs/backlog/lan-test-findings.md`), measured on a local hub with two nodes `na`, `nb` and clones of
this repository. The decision above says the board is used once a project has checkouts on two online nodes, and the mesh spec adds that tasks and leases
made locally before stay local. So when `nb` comes online while `na` holds a local lease on `README.md`, the board does not know that lease: `nb` was
**granted `README.md` too (two holders)**; `na`'s agent no longer sees its own claimed task (its calls now go to the board), and the board's first task is
`t-1` again, the id of a different local task.

**The trigger has to come from the hub.** A node learns that a project is shared only in the answer to a board call; an idle agent on `na` makes none, so
`nb` can lease the file before `na` ever hears that the project became shared.

**Rule.**
1. When a project gains its second online node with a checkout, the hub sends each of those nodes a `BoardJoin { project_id }` command (hub → node, on the
   path `MeshPost` delivery uses; a new message, ADR-0006). Until every one of them has answered, or 5 seconds have passed, the hub answers lease and claim
   calls for that project with `board.unavailable` (retryable), so nothing is granted against work it has not seen.
2. A node answers `BoardJoin` with its unfinished local work for that project (`BoardJoinResult`: live leases with their end, open and claimed tasks
   with their owner) and stops keeping it; done tasks stay in the local history. The hub, as the board's single writer, puts it on the board: every lease
   for its holder with its remaining time, every task created anew and claimed again by its owner. The hub tells each owner agent the new id in one mesh
   message from `hub/board` (`{"board":"task_moved","from":"t-1","to":"t-4"}`), and the node uses the board for the project from then on (Amendment A
   keeps it there while work is unfinished). Carrying the work in the answer, rather than as board calls made for the agents, means nothing the node
   sends during the wait can be mistaken for a new grant.
3. A lease the board refuses (another node's agent holds an overlapping path) ends on the node, and both holders get a message naming the path and the
   other holder (`lease_refused` / `lease_conflict`); there is no silent second holder. `BoardJoin` goes only to nodes that offer the capability
   `board.join`; an older node is not asked and not waited for. A node that answers after the 5 seconds still moves its work; its conflicting leases end the same way.

**Alternatives.** (a) Separate id spaces only (board ids prefixed): removes the id mix-up but not the double lease. (b) Every project of a connected node
uses the hub's board, one node or many, and the local broker only while the hub is unreachable: no transition while connected, but a single-node project's
board calls then depend on the hub, and the same move is still needed after a reconnect. (c) Leave it, and document that leases are advice and git is the
final guard (as the decision says): cheapest, but the console would show one holder while two agents edit.

**Consequences.** One new hub → node message and one new `board.unavailable` cause; tasks get new ids once, announced to their owners. Nodes that never
share a project are untouched. Tests: the `na`/`nb` sequence above (local lease, second node joins, the other node's lease is refused until the move, then
one holder) and the idle-agent case (no board call on `na`).

## Amendment C (Accepted, 2026-12-04) — Retire imported cards from the legacy board

Accepted by the maintainer on 2026-12-04, schema included: "t-962 için Event 121'i onaylıyorum, devam et".

When `BoardJoin` imports a task under a new ID, the shared board lists the new task and the window keeps the old local card.
In t-962, three local cards became six in the window while `task_list` still returned three. Completing a shared task left its
local copy open. The extra cards also survived replay of the hub's event log.

The hub records `LegacyTaskRetired` only for an accepted import, atomically with the shared task and its events. The record carries
`project_id`, `source_node_id`, `source_task_id` and `shared_task_id`. The source node is the authenticated responder to
`BoardJoin`. The projection retires the source card for that writer, project and task ID. Done tasks that stayed local, tasks
from other writers and existing shared cards remain visible, including when their IDs match the retired source ID. A late node
event for that task stays retired for that source run. A new node run can use the same local ID for a new task.

Use the existing coalesced window snapshot refresh for windows that showed a retired card. Rebuilding the projection from the log
applies the same retirement. The hub's import transaction and scoped retirement serve the same purpose as the accepted outcome
and writer-scoped projection in [ADR-0125 Amendment A](0125-review-a-task-before-accepting-it.md). `BoardJoinV2` retains its durable
commit handshake and retires the node's Review projection when the writer records promotion. The legacy event works with nodes
that already support `BoardJoin`.

The append-only proposal adds `legacy_task_retired` as field 121 of `Event`, with `LegacyTaskRetired` fields 1–4 in the order
listed above. Only the hub may produce it. The maintainer approved the schema on 2026-12-04.

Test the two-node join with three remapped tasks, completion of one shared task, and replay. Cover a colliding ID on a different
writer or on the shared board, a local Done card and an event from the source arriving late.

## Amendment D (Accepted 2026-12-05, proposed 2026-12-04) — Keep legacy retirements through same-process resync

Status: Accepted (the maintainer, 2026-12-05, to agent-191: "adr lere önerdiğin her şeye katılıyorum", option (a): keep fences when the run is unknown).

A full resync can repeat `NodeOnline` for the process that is already running ([ADR-0055](0055-resync-keeps-running-agents-board-work.md)).
The hub currently clears the writer's legacy retirements on every `NodeOnline`. On the next local update from that process the
already imported card can reappear beside its shared copy (t-962).

Add `string process_run_id = 11` to `NodeOnline`. Generate 128 random bits once at node process startup and encode them as 32
lowercase hexadecimal characters. Send the same value at startup and in every resync announcement that repeats `NodeOnline`.
A new daemon process generates a new value. The ID carries no host, process ID, time or agent information. It is evidence only for
the authenticated event producer in its ordered stream. Keep it in the hub's event history for rebuild and standby replay.
Strip it from window events alongside `retained_agent_runs` and omit it from snapshots.

In the projection, remember the last observed run ID per writer. Repeating that ID keeps the writer's retirements. A different
valid ID after a known one lets the new run use the same local task IDs. A missing or malformed ID leaves the run unknown and keeps
the retirements. The first valid ID after an unknown run establishes a baseline without clearing them. Use the same rule during
log replay. Other effects of `NodeOnline` keep their existing meaning.

Legacy `BoardJoin` can be asked as soon as the link opens, before the hub has applied the startup event. An identified node must
wait until the hub acknowledges its current run's `NodeOnline` before making that run's import available. Event delivery and
acknowledgements must continue while the join waits. Verify this ordering before using an ID transition to release a fence.

**Trade-off.** An older node can keep a fence when it reuses an imported task's ID after a real restart. An identified restart
after a known baseline frees it. Keeping the old reset rule for nodes without an ID preserves their immediate reuse but also
keeps the resync bug on those nodes. The proposal keeps the fences when the evidence is unknown.

**Acceptance.** The same-process announcement followed by another local update leaves the original retired, both live and on
replay. A proven new process can reuse the local ID. An absent, invalid or first-seen ID keeps the retirement. A join that races
startup keeps its new retirement when that startup is applied. Test a mixed-version node and confirm the field stays out
of window events.

**Built (t-2319, 2026-12-05).** The node's legacy `BoardJoin` answer waits for the hub's acknowledgement of its last
`NodeOnline` (`uplink_client::start_held_by_hub`); the run rule is `agora_hub::projection::process_runs`, applied in `View::apply`
live and on rebuild; the node makes the ID once per event sink (`EventSink::process_run_id`); `scope::redact_startup` clears it for
every window. The protocol is in `docs/specs/protocol.md` and the fixture in `schema/fixtures/process-run/`.

## Amendment E (Accepted 2026-12-05, proposed 2026-12-04) — The owner recovers one damaged shared board

Accepted (the maintainer, 2026-12-05, to agent-191: "adr lere önerdiğin her şeye katılıyorum", option (a)). Origin: follow-up "Recover one damaged shared board" (t-942); field numbers given by agent-113.

**Context.** Since 85d50b2ca a saved shared board the hub cannot read is refused when it is restored: the board shows as unavailable
(`board.unavailable`) and the hub keeps its bytes (`board.<project>` in its settings) untouched. Today the only way out is to restore
or import the whole hub from a backup, which throws away everything else since that backup. The owner needs to take the damaged
record out for recovery and start that one project's board afresh, leaving the rest of the hub as it is.

**Decision.**

1. **A new window command** (`commands.proto`, additive): `CommandRequest.board_recover = 185`, a `BoardRecover`:
   - `string project_id = 1`;
   - `BoardRecoverAction action = 2`, the enum `BoardRecoverAction { BOARD_RECOVER_ACTION_UNSPECIFIED = 0; EXPORT = 1; RESET = 2; }`;
   - `uint64 offset = 3` (EXPORT: where the chunk starts);
   - `string expected_sha256 = 4` (RESET: the SHA-256 of the kept record, lowercase hex, as EXPORT gave it).

   Its answer, `CommandOk.board_recover = 83`, a `BoardRecoverResult`:
   - `uint64 total_bytes = 1` and `string sha256 = 2` (of the whole kept record);
   - `bytes chunk = 3` (EXPORT: at most 512 KiB from `offset`, since a frame carries at most 1 MiB) and `uint64 next_offset = 4` (0 when
     the chunk ends the record);
   - `uint32 kept_copies = 5` and `uint64 set_aside_at_ms = 6` (RESET: how many set-aside copies of this project's board the hub now
     keeps, and when this one was set aside). The internal names under which the hub keeps them are never sent.

   The hub offers the capability `board.recover.v1`; a window that does not see it shows no recovery buttons.

2. **Owner only, and only for a damaged board.** The person must be the owner of the whole hub: a scoped owner, a member or a viewer gets
   `auth.forbidden`. The command is taken only while that project's saved board is refused (its restore fails as in 85d50b2ca); for a
   board that reads, or a project with no saved board, it is refused with the new code `board.recover_not_needed` (`project_id`).

3. **EXPORT is read only.** It reads the canonical `board.<project>` bytes exactly as kept, from `offset`, and never parses them. The
   window joins the chunks, checks the total length and the SHA-256, and saves the file on the owner's device.

4. **RESET sets the record aside, never deletes it.** `expected_sha256` must equal the kept record's SHA-256, or the command is refused
   with the new code `board.recover_mismatch` (`project_id`), so a stale click or another window cannot set aside a record the owner
   did not export. In one store transaction the hub moves the bytes to a set-aside entry of that project (at most 3 kept per project;
   the oldest is removed when a fourth is set aside, which the confirmation says), removes `board.<project>` so the project's next board
   use starts with an empty board, and writes the audit row. Legacy spellings already marked as merged stay as they are. RESET answers
   only once a standby holds the change, as other owner writes do (`after_standby`).

5. **The audit trail.** Linked rows, each with its outcome: `BoardRecoverExport[project=<id>,bytes=<n>]` once per export (at offset 0),
   and `BoardRecoverReset[project=<id>,sha256=<first 12 hex digits>]`.

6. **What the window shows.** The Board panel of an unavailable board says the board's saved copy could not be read and nothing on it was
   changed. The owner sees two buttons, "Download the saved copy" and "Start a new board…". The confirmation says that the board starts
   empty, that its saved copy stays on the hub (it is the file just downloaded), that the tasks and leases on that board are not
   restored, and that machines join it as a new board. Everyone else sees the first sentence and that the owner can recover it.

7. **Nodes.** No change: a fresh board is joined as any empty one, and Amendment B's rules for local work apply.

`docs/specs/error-codes.md` gains `board.recover_mismatch` and `board.recover_not_needed` (param `project_id`), and the
`board.unavailable` row names this command as the way to recover one board.

**Consequences.** One damaged board no longer costs the whole hub a restore, and the damaged record is kept, twice (on the owner's
device and set aside on the hub), for anyone who can repair it by hand. The work on that board (its tasks, leases and history) is not
brought back by RESET: that is the owner's informed choice, made after the download. The hub keeps up to three set-aside copies per
project in its database (and in exports and standbys) until a later reset pushes them out.

**Alternatives.** Repair the record automatically (parse what can be parsed): it guesses at damaged data and could invent tasks;
refused. A command-line tool instead of a window command: works only on the hub's machine and is not audited the same way; the window
command reaches the owner wherever they are. Delete the record on reset: loses the only copy if the download failed; refused.

**Tests (when built).** A hub with one damaged board and one healthy one: EXPORT in chunks gives the exact bytes and hash; RESET with a
wrong hash is refused and changes nothing; RESET with the right hash sets the record aside, the board starts empty, the other board and
the rest of the hub are untouched, the audit rows are linked and the standby holds the change before the answer; a member, a viewer and
a scoped owner are refused; a healthy board is `board.recover_not_needed`; a fourth reset keeps three copies.

**Note (t-2319; accepted by the maintainer, 2026-12-05, to agent-191: "evet").** Point 6 needs the window to know which board is refused, and
nothing told it: a refused board shows as empty. `BoardRecoverAction` gains `BOARD_RECOVER_ACTION_STATUS = 3`, read only and not
audited. For the owner of the whole hub it answers `BoardRecoverResult` with `total_bytes` and `sha256` (no `chunk`), or
`board.recover_not_needed` while the board reads or has no saved copy. Anyone else gets `auth.forbidden`. The owner's window, with
`board.recover.v1`, asks once when it opens a shared project's Board panel, and shows point 6's notice and buttons only for an answer
with a record.

**Built (t-2319, 2026-12-05).** The store side is `agora_hub::board_recover` (one set-aside row per copy, so no row is bigger than the
board record it came from; at most 3 per project; the audit params blank an id that would split them). The hub's side is
`Hub::board_recover_command` (the folded id; the refusal checked and the record read or set aside under the hub lock; every refused
RESET audited) and the capability in `server::client::client_welcome`. The window's side is `apps/web/src/net/boardRecover.ts` (the
download is kept only when its length and SHA-256 are the ones the hub named) and `BoardRecoverNotice` at the top of a shared board's
Tasks tab. "Start a new board…" stays disabled until a checked download in that panel, and RESET sends that download's hash. A
member, a viewer or a scoped owner sees no notice: STATUS is the owner's alone, so their windows cannot tell a refused board from an
empty one (point 6's "everyone else sees the first sentence" is not built).

## Amendment F (Accepted 2026-12-13, t-6750) — A member or a viewer sees that a board could not be read

Status: Accepted 2026-12-13 (the maintainer: "hepsi önerdiğin gibi, 39 ve 47 hariç", [seventh round, item 36](../backlog/decisions.md#decided-waiting-on-the-build), option (a)).

**Why.** Amendment E's point 6 promised everyone who can see a refused board the sentence "the board's saved copy could not be read and
nothing on it was changed", and that the owner can recover it. Its Built note says that part is not built: the window of a member, a
viewer or a scoped owner has no way to ask, `BoardRecover` is the unscoped owner's alone (`auth.forbidden` for anyone else, the
capability `board.recover.v1` offered to that owner only), so a refused board shows as an empty one. A member then thinks the team has
no tasks.

**Decision (no `schema/` change).**

1. **A capability word `board.recover.notice.v1`**, offered by the hub to every window. It says: STATUS, asked by someone who is not
   the unscoped owner, is answered as point 2 says. It is a name in `handshake.rs`, not a message or a field.
2. **STATUS by a member, a viewer or a scoped owner whose grant covers the project** is answered with existence only, never
   `total_bytes` or `sha256`: `board.unavailable` (parameter `project_id`) while the board is refused, `board.recover_not_needed` while
   it reads or has no saved copy. A project outside the asker's grant stays `auth.forbidden`, as for any board command, so no one learns
   that a board they cannot see exists. STATUS stays read only and not audited. The unscoped owner's answer is unchanged.
3. **EXPORT and RESET stay the unscoped owner's** (`auth.forbidden`, and a refused RESET is audited, as Amendment E says). Nothing
   about the saved record leaves the hub for anyone else.
4. **The window** of a person who is not the unscoped owner, on a hub that offers the capability, asks once when it opens a shared
   project's Board panel (as the owner's window does) and, for `board.unavailable`, shows the first sentence of point 6 and that the
   owner can recover it, with no buttons (en and tr below). An older hub, or no answer, shows what it shows today. The notice appears
   at the top of the Tasks tab where the owner's does.

**Words (`locales/*/web.ftl`).**
- en: "This board's saved copy could not be read, and nothing on it was changed. The owner can recover it."
- tr: "Bu panonun kayıtlı kopyası okunamadı ve üzerinde hiçbir şey değiştirilmedi. Sahibi onu kurtarabilir."

**Verification.** Hub scope tests per role: a member, a viewer and a scoped owner of the project get `board.unavailable` for a refused
board and `board.recover_not_needed` for a healthy one, and never `total_bytes` or `sha256` (the answer's fields are empty); the same
three asking about a project outside their grant get `auth.forbidden`; EXPORT and RESET are `auth.forbidden` for them, a refused RESET
audited; the unscoped owner's STATUS, EXPORT and RESET are unchanged. The capability is in the welcome of every role. Web: a vitest
that the notice shows for each role on `board.unavailable`, shows no buttons, shows nothing for `board.recover_not_needed` or an older
hub, and the owner's panel is unchanged; the Docker visual regression if a screen changes.

**Consequences.** One new capability word, no message change; Amendment E's sentence "Anyone else gets `auth.forbidden`" holds for
EXPORT and RESET and for projects outside a grant, and no longer for STATUS inside one. The existence of a refused board is not secret
from people who can already see the project's board panel; its size and hash stay the owner's.

**Alternatives.** A flag on the board snapshot (a proto field in every board frame): rejected, a schema change for a rare case. A
notice with the recovery buttons for members: rejected, recovery is a hub-wide owner act (Amendment E). Leave point 6 unbuilt: the harm
it was written to remove (a member reading a refused board as an empty team) stays.

**Built (t-6750, 2026-12-16).** Hub: `Hub::board_recover_command` takes the caller's scope; for STATUS by anyone but the unscoped owner,
`refused_notice_answer` answers only for a project the grant covers (`Scope::has_shared_project` on the folded id; otherwise, and for
a `target_node`, an id that cannot name a project, EXPORT and RESET, `auth.forbidden`, a refused RESET audited as before). The verdict
is kept for 10 s per project (`REFUSED_NOTICE_TTL_MS`, at most 512 entries, only grant-covered projects, never read by the owner's
STATUS, EXPORT or RESET), because the parse runs under the hub lock on a record that may be several MB; a successful RESET forgets its
project's entry, so a recovered board stops answering `board.unavailable` at once. `board.recover.notice.v1` is offered in every
window's welcome. The window's side (t-6750, same day): `boardNoticeApi` (`net/boardRecover.ts`, offered only with the notice word and without `board.recover.v1`, so never beside the owner's recovery) and `BoardUnreadableNotice` under `BoardNoticeContext` (`components/BoardRecover.tsx`), shown at the top of the Tasks tab beside the owner's notice for `board.unavailable` only, with `board-recover-title` and `board-notice-line` and no buttons.

## Amendment G (Proposed 2026-12-31, t-18384) — One card the hub cannot read does not take the board away

Status: Proposed. Nothing of it is built, except the test under "Already there".

**Context.** `Boards::load_retaining` reads a saved board whole or not at all. The first cause of refusal ends the load, and the project
answers `board.unavailable` to the person and every agent until the owner recovers it (Amendment E) or a mended release is installed.
Twice the cause was one healthy card in a state the reader did not know: an accepted task reopened (t-6485), and an accepted task reopened
and marked done by hand (t-18383). The hub had written both itself. Nothing was wrong at the moment of the click; the board went at the
next start. A machine's own board does better in two ways: it refuses a person's edit whose card its store could not read back
(ADR-0163), and at a start it sets such a card aside and opens the rest (t-6454).

**Why it was made whole.** Amendment E refused to "repair the record automatically (parse what can be parsed): it guesses at damaged data
and could invent tasks". That stays right, and this amendment guesses nothing: a card is read by all the rules of today or it is not
read, and one that is not read is kept as it is and named.

**Which refusals are about one card.**

| Cause | About | With this amendment |
|---|---|---|
| A field of a card is missing or of another kind; its report, fields or provenance is refused | the card | set aside |
| Its number is not one, is 0, or is at or above the board's next number | the card | set aside |
| Two cards with one number | those cards | both set aside: neither is known to be the right one |
| Its parent is not on the board, or is set aside | the card | set aside with it |
| It depends on a card that is set aside | the card | stays on the board and waits, as for a number no card has (ADR-0115) |
| It is the review of a card that is set aside | the review | stays on the board, as today: a review link to a card that is not there is read, and who may not review stands on the review itself |
| Dependencies in a circle, a tree too deep or too wide | several cards | the whole board, as today |
| Not JSON, no list of cards or leases, no next number | the board | the whole board, as today |
| A lease that cannot be read | the board | the whole board, as today: a lease left out would let two agents edit one file |
| More than 16 cards would be set aside | the board | the whole board: then it is the reader or the record that is wrong, not a card |

**Decision.**

1. **The hub does not write a card it could not read back.** The reader's rules for one card become one function, used by the load and by a
   check of the cards a change touched, before the change is stored. A card that fails is not stored: the change is undone in memory, as
   for a store that refuses, the caller gets `protocol.invalid_message` (`field: edit`) as on a machine's own board, and the log names the
   card and the reason word. A change that already happened on a machine (a join, a legacy revert) is not refused; it is logged.
2. **At a start, a card that is not read is set aside and the rest opens.** Each such card's own JSON goes, unchanged, to a settings row of
   its own, `board-unread.<project>.<task id>`, with the time and a reason word, in the transaction that first stores the board without
   it. If that write fails, the board stays unavailable as today, and its record is untouched. The rows are never trimmed. They are
   settings rows, so a standby, an export and a backup hold them, and an older hub leaves them alone.
3. **A mended release takes the card back.** At each load the hub tries the rows set aside, again and again until no more come back, so a
   child comes back in the same load as its parent. One that reads now, whose number no card has and whose parent is there, is on the
   board again in the same transaction that removes its row. Two rows with one number both stay: that is decided by hand. The row of a
   second card with one number has a key with a counter behind it, so neither writes over the other. Numbers are never given twice, as
   the board's next number does not go back. Its holder, if it had one, is checked as any holder at a start.
4. **While it is aside, it is not gone.** The board itself (`Mesh`) knows the numbers set aside, so its one look-up of a card answers for
   every caller: `board.unavailable` (`project_id`), which may be tried again, not `task.not_found`. That covers a read, a claim, a
   report, an edit, a decision, a take back, the pickup, a pull request's draft link, and a new card that names one as its parent or
   dependency. The places that read "no such card" as "it is gone" are each given the third answer, with a test of their own:
   - the flow's own look at its card (`fact_of`, and the review it waits for): no step is made. At the load the run is paused as one that
     does not match its card (`judge_loaded_flows`, which exists), never ended; the owner lets it go on once the card is back;
   - the claims and leases kept over a start (`retain_claims`, `reconcile_runs`): the claim is in the row and is judged when it comes back.
     Leases belong to the board, not to a card, and end with their holder's run as always;
   - the sweep of the team, the card's history and the settling of a review: they leave such a card alone.
5. **Who is told.** The log and `agora doctor` on the hub's machine name the project, the number of cards and their reason words, never a
   title. The window goes on showing the card as last told, since its events are in the log, and a press on it gets the refusal of
   point 4. A notice at the top of the board needs a way to say it to the window, so it is left to a later step with its own decision.
6. **Recovery (Amendment E).** RESET moves the project's rows set aside away in its own transaction, under a key no load reads
   (`board-unread-old.<project>.…`), so what lies under the live key always belongs to the live board. A hash of the record cannot say
   which board a row is from, as every store changes it. An older hub's RESET does not know the rows: then one whose number the new board
   has given stays aside, and one whose number it has not given yet could come back into the new board. That needs a step back, a RESET
   there and a step forward, and shows an old card, never loses one.

**Steps.** (a) The one function for a card and point 1: small, and it alone would have kept both boards. (b) Points 2 to 6 together:
half of them would hide a card. No `schema/` change, no new error code.

**Already there.** The test `every_card_the_board_can_come_to_is_read_back` in `agora-hub` and `agora-node` does everything the board's own
buttons, two agents and a flow can do to a card, and reads each state back.

**Going back a release.** After (a): nothing new is stored. After (b): the older hub opens the board without the cards set aside, and does
not name them; a card that waits for one waits on. The next newer hub takes them back.

**Consequences.** A defect of the kind of t-6485 becomes one refused click with a line in the log, instead of a board that is gone at the
next start. A card can be out of reach for some time while the rest of the board works; today it is, with all the others. The person
sees it as it was last told and gets a refusal at a press, and only the log and the doctor say why, until a notice is decided.

**Alternatives.** Leave it and trust the test: the test knows the ways it was given, and twice a way was missing. Only step (b): the
click still stores a card that is lost to the project later. Only step (a): enough for all we have seen; a record from an older hub or a
damaged disk still takes the board away. Keep the card's JSON inside the board's record: an older hub would drop it at its next write.

**Question for the maintainer.** (1) Both steps (recommended), or only (a)?

## Consequences
- Hub: a board per project in the store, atomic task and lease operations, TTL expiry, a command handler on the node connection.
- Node: the mesh server routes shared-project tool calls through the uplink (as `MeshPost` does) and renews leases; local-only
  projects are untouched.
- Web: a board view (tasks, who holds which paths) per project in the console.
- Tests: two nodes and a hub in one process, claim races, lease expiry when a node dies, handoff atomicity, hub-down behaviour.

## Alternatives considered
- Leader node per project: no hub dependency for the board, but needs election, a leader that can sleep or leave, and a second
  routing path between nodes (the hub already carries node-to-node traffic).
- CRDTs on every node: converges without a single writer, but task claims and path leases are exclusive by nature; a CRDT cannot
  say "only one of you got it".
- Keep everything node-local and sync through git (a `TASKS.md` in the repository): zero new infrastructure, but no atomic claims, no
  leases and no handoff notice; it is what people do today and is the failure this phase exists to fix.

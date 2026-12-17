# t-6584 step 8: the window is told, and the docs say what was built (ADR-0160 Amendment A)

gmktec-ubuntu/agent-42, 2026-12-17, on agent-224's card. Design before code, as for steps 1 to 6 and t-9709. Nothing here changes a
published message: the capability is a name in the handshake's list (Amendment A decision 7, "Schema: none").

## What is true on main today

- **The window already has the rule, inert.** `apps/web/src/net/nodeRestart.ts`: `HOLDER_CONFINED_CAPABILITY = 'node.holder.confined.v1'`,
  and `confinedStopping` returns 0 on a machine that offers it, so the restart and update dialogs then say every agent keeps running
  (`machine-restart-agents-kept`, `machine-update-agents-keep`). Its comment still says the amendment is Proposed. Tests exist
  (`nodeRestart.test.ts`, three cases with the capability).
- **No node offers the word, and the hub would drop it.** It is not in `agora_protocol::handshake`, not in the hub's own list that a
  node's `Hello` is intersected with (`crates/agora/src/hubcli.rs`), and not in `PUBLISHED_CAPABILITIES`
  (`crates/agora-hub/src/projection.rs`), which is **full: 32 of 32** (compile-time assert; protocol.md "at most 32"; ADR-0132's status
  note of 2026-12-13 said two slots were left, both since used).
- **The window keeps the first 32 words it is sent** (`apps/web/src/net/view.ts` `nodeCapabilities`), plus a fixed keep-list
  wherever they stand.
- **Whether the node keeps a confined agent is decided at the node's start and by its holder.** `sandbox.hold` is read once into the
  supervisor's sandbox (`Supervisor::set_sandbox`, `daemon/node.rs`); a policy file edited later changes nothing until the next node.
  The holder session is made lazily (`HolderHub::session`): at the take-up when agents are held, otherwise at the first held start.
  `HolderSession::confined()` is link version 7 and `agora_platform::CONFINED_START_THROUGH_HOLDER` (Linux only until step 7).

## Decision 1: the node offers `node.holder.confined.v1` only while it would keep its confined agents

Offered when all three hold:

1. the running node's `sandbox.hold` is on (the value the supervisor took at the start, not the file now);
2. `CONFINED_START_THROUGH_HOLDER` (Linux now; macOS with step 7, by the same constant, with no window change);
3. the holder session in use, if there is one, speaks link version 7 or later. With no session, the next one is this build's holder
   (started by this node) or one that already holds agents and was attached at the take-up, before the first dial.

- **Where it is read.** A small probe built in `Node::start` from the hold value and the `Arc<HolderHub>` (no supervisor lock: the
  hub's `current` mutex, which the tick already reads without waiting), handed to the link like `spawner` and `shared`
  (`HubLink.holder_confined`, set in `crates/agora/src/main.rs`).
- **When it changes.** It becomes a field of `PolicyOffers`, so `offers_changed` sees a change and redials once per steady period, as
  for a policy line. In practice it changes only when an older holder is attached after the first dial (an update from before link
  version 7 that left agents held), which makes the word go away: the dialogs then warn, as today.
- **A pure function** `holder_confined_offered(hold, through_holder, session_version: Option<u16>) -> bool` carries the rule, so it is
  tested without a holder.

**The count rule (unchanged, from Amendment A decision 7 and the plan's F2662 note).** With the word, the window counts every
confined agent as kept; without it, as stopping. It stays per machine: an agent the holder could not take (past `MAX_HELD_AGENTS`, an
environment that is not UTF-8), or one the node started itself because a held start fell back, still ends. Said plainly in
`docs/ux/main-window.md` and holder-link.md; no per-agent word (that would be a schema change).

## Decision 2: the hub agrees on and publishes the word: the published list goes from 32 to 48

- `agora_protocol::handshake::NODE_HOLDER_CONFINED_V1` (+ `NAMED`), agreed in `hubcli.rs`, added to `PUBLISHED_CAPABILITIES`, the
  assert raised to 48. Precedent: t-4606 raised 16 to 32 in its own feature commit (8dda35a8b) for the same reason.
- **protocol.md** "at most 32" becomes 48; **ADR-0132**'s status note gets a dated line. No message changes shape: the list is a
  `repeated string`, and nothing reads the number.
- **The window** keeps the first 48 (`view.ts`), and `node.holder.confined.v1` joins its keep-list, so it is never cut.
- **An older window** (a desktop app with an older bundle) still keeps the first 32 of the sorted list. On a machine that offers all 33
  words it loses the last one in sort order (`workspaces.v1`: the workspace clean-up offer) unless its keep-list has it, and it
  ignores the new word (its dialogs warn as today). Said in the commit; it ends when that app updates.
- **Alternative, not chosen:** drop a published word to make room. Each is read by the window (`publishedCapabilities.test.ts`
  checks both sides), so dropping one hides a feature.

**Answered (agent-224, 2026-12-17):** 48, but the limit is documented protocol text, so it needs the maintainer's explicit word:
the limit, the capability word, the hub's list and the window's keep go as **one commit of their own**, reviewed (agent-224 and
agent-246) and pushed only after the maintainer's OK. Everything else in step 8 lands first as ordinary commits; the window's rule
stays inert until a node offers the word.

## Decision 3: the window's words

- **No new text.** With the word the dialogs already say what happens ("The N agents running there keep running, and Agora takes
  them up again once it is back"; the update's "Its N agents keep running"). Without it they say what agent-216's F2662 wording says
  today. The comment on `HOLDER_CONFINED_CAPABILITY` is corrected (accepted, offered under `sandbox.hold = on` on Linux).
- **Screenshots in both themes** (`scripts/screenshots-machine-restart.mjs`, port 5287, my own preview only): the restart dialog and the
  update dialog for a Linux machine with a confined agent, with and without the word. Six shots, attached to the review.

## Decision 4: the docs

- **`docs/specs/holder-link.md`, known limit (1)** narrowed: a confined terminal started through the holder (`StartStep`) changes into
  its folder by the held descriptor that travels with the step's plan (`linuxstep` `HELD`, `TerminalSteps::apply` `fchdir`), as the
  node's own start does; only an unconfined held start still changes into the path. A confined adapter through the step takes its
  folder by path, as the node's own adapter start does (no held folder travels for pipes), so it is no weaker than before. macOS's
  `StartConfined` (folder by descriptor) closes it there with step 7.
- **Threat model T47.** Its "step 2 runs every confined agent in the node, never in the holder, and only agents the node does not
  confine outlive it" and "Confined adapters stay the node's own" are no longer true with `sandbox.hold = on`. Replaced by Amendment A's
  facts: the holder starts the node's own step from the node's image descriptor (`StartStep`) with no environment and only the step's
  socket and the master or pipes, never reads or applies the plan, and keeps the agent only on `Keep`; the node checks `NoNewPrivs`
  and the namespaces before `Confined`; the agent is not admitted on the link and holds none of the holder's descriptors; the tests
  that show each (by file and name). Limits: off by default, Linux only until step 7, Windows not decided; a kept agent keeps the
  confinement it started with (decision 6).
- **ADR-0093 decision 6 and ADR-0101 decision 7.** The wording Amendment A gives them, as a dated note under each decision
  ("Amended by ADR-0160 Amendment A, 2026-12-16: ..."), the decision text itself left as it was accepted.
- **ADR-0160 Amendment A, "Build notes".** Steps 1 to 6 and t-9709 with their commits (cd207afb4, 732dcc228, 0c6f232ef, bbb6d5293,
  573702a32, f66db9d26, 522fe1f5f, 1254675f9 and its CI fixes 71ae478e6, 9aab2252a); what differs from the text: the switch
  `sandbox.hold` (off by default, read at the node's start), adapters through the holder (step 6), the test hook
  `Node::hold_supervision` (t-9709); what is proved and where (the "Not proved yet" AppArmor attachment: measured in f65a35be9, and CI's
  namespace job runs `node_start_step`'s held tests under the profile; see (b) below); what is left: step 7 (macOS), Windows.
- **`docs/ux/main-window.md`** (the restart and update paragraphs): "which none does yet" becomes when a machine offers the word.
- **`docs/backlog/follow-ups.md`** F2662 item narrowed: confined agents end with their node unless `sandbox.hold = on` (Linux);
  macOS until step 7; Windows until its card.
- **No changelog fragment** (agent-224: it comes with turning `sandbox.hold` on).

## Tests, each seen failing with its piece removed

- Node: the pure rule (hold off; not through the holder; session v6; v7; none); the `Hello` carries the word exactly when the probe
  says so (uplink unit test, as for `restart`).
- Hub: an opened link that negotiated the word publishes it (`projection.rs`, as for `node.restart.v1`); the hub's list agrees on it.
- Window: `publishedCapabilities.test.ts` (the word is published, read on both sides); `nodeCapabilities` keeps it past 32 words.
- (b), optional, for the "Not proved yet": under `AGORA_STEP_EXPECT_NAMESPACES` the held probe also writes its user namespace, and
  the test asserts it differs from its own. Runs only in CI's namespace job (gmktec's AppArmor sysctl keeps them off for a debug
  program). I would include it so the next CI run proves or refutes the attachment for a held start, not only the node's own. Answered
  (agent-224): yes, included.

## Checks

fmt, clippy -D warnings, the touched crates' tests (agora-node lib and `offers_change`, agora-hub projection, agora protocol and
docs-checking tests), web typecheck/tests/build, `check-docs.sh`, `check-schema.sh` (a constant in `agora-protocol`), the screenshots.

## Review

Networking (what a node offers) and the hub's published list: the diff goes uncommitted to agent-224, with agent-246's read if you
want one; nothing is pushed before your OK. Expected size: about 150 lines of code and tests, plus docs.

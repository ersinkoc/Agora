# Roadmap (from 2026-11-21, updated 2026-12-18)

The order the work is done in. One milestone at a time, top to bottom; inside a milestone, the tasks in their order unless a task waits
on a gate. From 2026-11-26 work lands straight on `main` after local tests (fmt, clippy, the affected tests, the web checks, docs
checks); CI runs only when started by hand (before a release) and a break is fixed forward. Risky changes still get an independent review first. `docs/capabilities.md`
stays the record of what is built; this file is the plan, and a task is ticked here in the commit that finishes it.

Small leftovers, suspected bugs and flaky tests (formerly GitHub issues) are in [follow-ups](follow-ups.md).

Gates, written in the task:
- **schema**: adds protocol messages or fields; the maintainer approves the schema step before it is built (AGENTS.md).
- **decision**: the maintainer chooses (an ADR, a dependency, a default).
- **human**: needs a person, a real account or a real device; agents never use real accounts or tokens.
- **mac** / **win**: needs the macOS or Windows machine and its session (asked through comms).

Every open **decision** and **human** item, with the Proposed ADRs and amendments, is gathered on one page for the maintainer:
[decisions](decisions.md) (options, recommendation, and what each unblocks).

See [open questions](decisions.md#waiting-for-an-answer) and the [decision log](decisions.md#decided-waiting-on-the-build)
for the current status. A card waiting for a decision carries the label `decision`. Work starts once the relevant ADR is accepted.

Owner: the merger session (Claude, Linux) builds unless the task says otherwise.

Where things stand (2026-11-26, evening): 0.3.40 is released (the theme catalog, hub-stored plugins with grants, theme packs, themes
that follow a person, the signed plugin catalog, sandboxed plugin panels, theme format 2, the terminal client's themes, layouts and
keybindings, CLI scripting, the fleet view, shutdown-safe node state, lease renewal, the skip-permissions stop). blackview and `win` run
it. What is left of M0 is decisions. The order from here: the community milestone (M5), agent coverage (M6), and the half-built and
Accepted work (M2, M3, M7), with real-machine proof (M1) alongside.
The [architecture gap review](../reviews/2026-11-26-architecture-gap-review.md) is the source of M5 and M6; its gap numbers (G1 to G15)
are cited in the tasks.

Where things stand (2026-12-11): v0.3.67 is tagged at `a2f802fbf` and runs on all four machines (Blackview, gmktec-ubuntu,
macOS and WHITE). Both desktop apps run 0.3.67.

Where things stand (2026-12-13): v0.3.70 is tagged at `d1293078c`; all four machines (Blackview, gmktec-ubuntu, the Mac and WHITE) run it; WHITE's desktop app is on it
too, the Mac's stays on 0.3.68 until a person installs the DMG. Landed on `main` since the tag:
- Codex's archive-tree install, the second signed agent list (ADR-0142 Amendment C S4 to S5b, t-6554: 557a77d86, e8137d0f1, 47c98b548);
- a person's Helper presets follow them to their other devices, the `ready_presets` settings key (ADR-0096, t-6771: 8dc5780eb,
  dfbe60b62, a2a30f5f3);
- `hub.releases.fetch = auto` (t-6746, c0b6ac20d);
- `agora mesh stdio` checks that the node's socket is served by this user (ADR-0075 decision 6, t-6751, bb8659485);
- WebSocket upgrades limited per address and for the whole hub (ADR-0067 rung 5, t-6753, 2d4c808de);
- the first takeover drills on real processes, behind `--features test-seams` (ADR-0086 Amendment E, t-6793: 74ee42fae, 6e59ca6a1,
  d9f3c72ff; not evidence for S6c);
- the ADR sweeps: a dated build-status note on ADR-0100 to 0176 (t-6792: 52a2880bc, f791fb19b, a624896c8), and agent-75's sweep of
  0001 to 0099 (a8d75123d);
- the CI flake sweep (t-6640: 415e2a08c, 187ee885e, c2fe0bc33) and the browser job running the flow scripts (c4d0e5302);
- flows: a card's Stop ends that task's run only (t-6653, 6f047e351), a shared flow's give tries the agents that hold no card first
  (t-6624, 035a0cff6), ADR-0169 Amendment C (Proposed, 884cef6a9), and the Team chat's notice rows (t-6613, 1b51090b6);
- release prep: `scripts/update-prices.sh` refreshes the bundled price snapshot before the release commit, and `scripts/local-ci.sh` runs
  `check-prices-catalog.sh` (t-6748, 1dba00bdb); `THIRD_PARTY.md` lists the web client's runtime packages (t-6749, 15392d20a);
- WrongStack's earlier sessions at start (`[sessions] id_after`, engine 36, t-6786, b7bab5b4b); the terminal client's model and provider
  line (ADR-0123, t-6779, bdfb9826a); the private clipboard's refusals tested (t-6788, 7c18aa609).

Where things stand (2026-12-15): v0.3.75 is tagged at `20877b59c` (0.3.71 `847b40717`, 0.3.72 `521c7ae4f`, 0.3.73 `83278eb4c`,
0.3.74 `9f195a2ee`). Landed since 0.3.70:
- flows, window: the set-up window's polish rounds (t-6971 b96a7830b, t-6972 83002494b), the start confirmation that shows what is signed
  (t-6976: 31fc10e58, e74a6a910, 782d59fab), only labelled cards and 3 tasks by default (t-6990, 2596772a0), machine permissions inside
  the set-up window and a local confirmation in the desktop app (830c3320c, 9afb200fd), and picking running specialists (5ea84bcae);
- flows, behaviour: a back edge gives the flow's own reported card again when the board has no Review (t-6674, 7be42876e), the person's
  Accept or Return settles the linked review task (t-6675, f8cd2abec), the hub's log says why a machine refused a give or a check
  (t-6991: ade1b903a, ff1ad58f6), a changed policy offer reaches the hub within about a minute (04d39609c), a take from Blocked no longer
  retakes the card the flow parked itself (t-7128, b1e5fdb08), and Archive all Done on a shared board's Done lane (t-7127, 8fbf8455d);
- the terminal client: a card's flow run, the board's flow line and the owner's stop keys (t-6684: f545d6650, 94e18a824, ed12a5146);
  ADR-0090's slash-command hints, Tab completion and folded tool output (2ec2b92a3, ba6efd8d1, cf650e22f);
- project specialists and conversation coverage (ADR-0185, ADR-0186, accepted): the protocol and stores (999411467, 84b9d24ef), the team
  page and flow set-up (6a202c53a), assigned runs read their own brief (b72fa2ed5), searchable terminal history in Conversation for
  every agent (f6281f65b);
- agents: verified update availability and version reads (#1294: 7491551d4, 1b8aa79aa), signed system prompts with a retained revision
  (#1288: 2739ec3ba, cade89cf1, c93bab717), a closed terminal's restart keeps its identity (#1290, 9c61f74b0); ADRs 0179 to 0184 are
  accepted (fe617fb34);
- hub and node safety: a fenced hub enrolls, pairs, renews and answers no machine (F2799: 950aa4c96, a16c57f6e, be68806f3, d831a5884),
  a forged Git folder or a root-climbing program path no longer widens an agent's sandbox (t-6962, d7fd96162), a signed revoke clears the
  device's owner mark (F2755, F2756, t-6963: 1d05ca54e, 80157ef45), and the holder keeps every departed node whose process still runs
  (F2762, da9a2bd76);
- decided and written down: OIDC sign-in waits until a team needs it (t-6772, 6f4224354); standing start grants stay a window choice
  (t-6785, a21f788b7).

Plan for 0.3.76 (2026-12-15): five lanes, one owner each, and a release when lanes A to D are on `main` and the by-hand CI is green. A lane
pushes its own finished steps; the leader reviews every risky one first (auth, approvals, mesh, networking, hot paths, schema).
- A. Reach from anywhere (ADR-0067 Amendment A, agent-249): done on `main`: t-6759 the owner-only `GET /api/reach` and its read-only place
  (64bfdaf3e), t-6762 the QR code (ffac1ec2b), t-6757 a new browser asks in and the owner approves (hub 01db8f3f5, screen b76ad0ca8; auth,
  reviewed before the push). The two further schema steps, t-6758 and t-6760, have since shipped (M7.14). The web bundle
  is at 98.4% of its budget after the diet of t-7222; each web push reports the bytes left.
- B. Proof replay of the node pile (agent-248): t-7214, t-7215 (approvals, cert_renew, lease_renewal, holder), each with a red test on `main`
  or dropped with a mutation proof; later, evidence-audit rounds on the crates with the least coverage.
- C. Hub (agent-246): t-6961 14a by proof; then t-6820 cold start, coalescing the chatty event kinds first (decided below).
- D. Specialists and Team (agent-256): what is left of t-7148 (runtime revision pins, the board handover), then t-6712 the reason a
  dropped give shows after a leader change.
- E. Platforms (WHITE, the Mac, gmktec): t-6747 the update drill on Windows and any finding it makes, t-6965; t-6789 on the Mac; t-6714
  and t-6986 on gmktec.
Decided by the leader on the maintainer's standing "decide what is needed" (none changes the schema or an Accepted ADR): the hub's cold
start is cut by coalescing the chatty kinds first, replay checkpoints only if that is not enough (t-6820); a taken-up terminal agent keeps
the screen fallback and no report token is stored at rest (t-6784); Agora starts Codex with its own update check off (t-6701); old project
ids that once held a remote's token are not rewritten, the append-only log keeps them and owners were told to revoke the token (t-6737).
What waits for a person: the real-account cards (the L1 manifests, t-6722 first), the decision cards that need an ADR or a schema step, the
gmktec root step, and the Review cards.

UI rounds 3 and 4: the window shell is brought to the t-3703 frames ([round 3's opening audit](../reviews/2026-12-08-ui-round3-gaps.md),
[its close](../reviews/2026-12-08-ui-round3-close.md)).
- Round 3:
  - the Agents list (t-4238 3bd37fd4d);
  - the pane head and tabs (t-4239 428c04879);
  - Team chat's tags and To (t-4240 b415e34ab);
  - Home without tiles (t-4241 96e40e890);
  - the Office at 1280 px (t-4242 4ed8eb97e);
  - the right sidebar without a repeated request, kept per place (t-4267 06abd050a);
  - the top bar and the crumbs (t-4268 cdc88098e, 23625612e, 84460075e);
  - the phone's bottom bar and Home (t-4269 85a365291);
  - the Board on its columns (t-4270 55544de05);
  - Needs you with the request whole (t-4271 70e65fea9).
- Round 4:
  - the Board's head and width (t-4357 b6b8f0c56);
  - Home's grid of short cards (t-4358 e25403200);
  - the pane's head card (t-4359 742042399);
  - Team chat's rooms and room head (t-4360 470411bb4, 0f3788fa5);
  - the phone's Board and Agents (t-4361 76b4640ee);
  - the leftovers (t-4362 d06afccf9, acefbe8dd, 499075daf).

Other work in 0.3.61:
- ADR-0048 Amendment F:
  - `agora desktop` opens the installed app (t-4246 245cb8e54);
  - every release carries the desktop installers with `.sha256` and `.sig` (t-4247 ee28131d2, c4584d15d);
  - `agora update` names the installer while the app is older (macOS 63a619da3, Linux 511b0779b).
- A report about an agent before its start is held for that start in the hub and the window (t-4343 10815b295, 34fa7b98a).
- WrongStack takes shared skills (M8.4, t-2398 8e608bcfc).

---

## M8. Orchestration that runs itself (the maintainer's goal, 2026-11-27): first in the order

The maintainer: Agora must be easy to install and must run many agents on many machines and projects from one screen, coordinating
themselves like a machine: the board in active use, tasks handed out and handed on, messages, agents started on this or another
machine, others told when a task is done, skills and MCP servers shared through the hub, agents that never stop (also while the hub or
a node updates), every agent's provider, model, effort, limits, folder and worktree visible, an agent started by hand in a terminal
caught at once, and a map of what runs where and what it sends and receives, in the web window and the desktop app (the terminal
client after them). Already built: the mesh across machines, the shared board and leases, dispatch of a task to an agent, local
helpers with grants, cross-node handoff recovery, the fleet view for agents, `inbox_wait`, the terminal holder (Linux, macOS),
resume after a restart, Codex plan limits, the model in the agent snapshot, Shell recognising agents started in it (ADR-0094).

- [x] **M8.1 Agents start agents on any machine** (ADR-0119 Accepted, = M7.1). Verified on 2026-11-27 with separate test nodes
  on blackview (Linux) and mac (macOS), both on 0.3.42. A disposable hub on blackview served the web build from `eaf0cbfc`.
  The Blackview agent requested a fake helper in the Mac checkout. The browser's one-time signed approval was resolved on
  the Mac. The hub recorded the helper in the same portable project with its Blackview parent, the browser showed that
  relationship, and the parent followed the helper over the mesh. A separate two-node rehearsal on Blackview with the same
  release and web build also verified that a standing grant covered a later matching start.
- [ ] **M8.2 The board drives the work** (ADR-0095): shared-board Review, subtasks, cross-machine dispatch and automatic pickup are
  built. The remaining work is the agents' read of a project's channel notices (ADR-0130 decision 5), whose messages are not proposed
  yet.
  Manual dispatch to a second node and the existing Done transition were verified in a browser on Blackview.
  Shared-board Review is implemented under [ADR-0125](../adr/0125-review-a-task-before-accepting-it.md).
  Promotion allows up to 500 source tasks within the shared board's 1,000-active-task cap. A hub regression test checks that
  archiving a Done card frees a slot for promotion while preserving the archived card's ID (`fcd7c83c6`).
  The owner's web window shows recently accepted tasks ([ADR-0127](../adr/0127-show-accepted-task-notices.md)).
  [ADR-0128](../adr/0128-notify-the-parent-agent-on-task-acceptance.md) delivers durable opt-in acceptance notices to a
  cross-machine helper's verified parent agent. Notices to the project channel
  ([ADR-0130](../adr/0130-notify-the-dispatcher-and-project-on-task-acceptance.md), Accepted, schema approved) are built at the hub
  and in the owner's window. The human dispatcher gets a personal notice (Amendment B, `991f50da7`, end-to-end test `7450f6c2b`).
  Scoped members can see their shared boards (`ed1c16497`, `cda50c2c2`) and read project notices in the web and terminal clients
  (t-4724). The hub checks project access on every page and sends refresh hints only to eligible subscribers.
  A leader's accepted give notifies the owner who granted the leader (decision 13 (a), 2026-12-11; built in t-6239, ADR-0130 step 5,
  `PersonalNotice.by_leader`).
  Opt-in task pickup ([ADR-0131](../adr/0131-an-idle-agent-can-ask-for-the-next-task.md), Accepted, schema approved) is built
  at the hub, node and owner's window (`3eef1fa96`, `933356be9`, `ffd6e2441`). The restart tests cover a reply lost after commit
  (`df96be61d`) and a node reattaching a run that the holder kept (`b048367b3`, ADR-0124 Amendment A).
  - [x] ADR-0148 shared-board backend (t-942 slice 1): task detail and recent history, guarded take-back and reassignment,
    and release on a failed shared dispatch.
  - [x] ADR-0148 agent workflow (t-942 slice 2): creation metadata, ranked Open tasks, own claims first in status,
    and durable give-back on node-local Review boards.
  - [x] ADR-0148 web board (t-942 slice 3): shared task creation and editing, backlog order and metadata filters,
    task details and history, and guarded reassignment and take-back.
  - [x] ADR-0148 terminal board (t-942 slice 4): shared task creation and take-back, task details and history,
    metadata and Backlog ordering, and warnings for partial views.
- [x] **M8.3 Messages that arrive**: a person's input ends an `inbox_wait` (built); a reply keeps its link across machines (M3.6,
  built); completion notices: an accepted task reaches the verified parent agent's inbox (ADR-0128, built) and the project's channel
  (ADR-0130, built); the dispatcher's personal notice is ADR-0130 decision 2, tracked under M8.2. Handoff delivery and acknowledgment are
  built on the web board (ADR-0121 Accepted)
  - [x] ADR-0192 lets the owner message agents across projects. The protocol and hub landed in
    `d4f498400` and `c8548c5f1`, offline delivery in `18b2d1037` and node delivery in `519ebcc50`.
    Team chat (`3a3830502`), CLI and TUI (`0c0859d04`) shipped in 0.3.86 (t-10592 to t-10597).
    The host wake test (`5fd62b69b`) and filtered CLI check (`6cdf75314`) followed the tag.
- [ ] **M8.4 Shared skills and MCP servers through the hub** (ADR-0122 Accepted 2026-11-27): the owner publishes a skill or an MCP server
  definition to every agent or to one project; each node installs it into the agents' own configuration under its policy (the hub
  cannot widen it); secrets stay on the node (ADR-0084). Built: the hub's store, the node's verification and launch-time injection for
  Claude Code, Settings → Shared with agents for MCP servers, secrets through the node's launcher (Amendment A) and each agent's
  started-with list in its pane, skills for Claude Code (a plugin folder per agent, shared from the window's form), and
  [ADR-0133](../adr/0133-shared-mcp-servers-can-restart-within-an-agent-run.md)'s restarts and URL bridge (its server stream and session end
  too, 2026-11-29), a held run's bindings taken back after a node restart (2026-11-29), and skills for opencode through
  `OPENCODE_CONFIG_DIR` (2026-12-04), Codex through its own plugin cache (ADR-0122 Amendment B, t-2316, 92228969f), and WrongStack's
  terminal kind through `--skills-dir` (t-2398, 8e608bcfc, 2026-12-08; probed on 1.8.3), and its structured kind (`wrongstack-acp`)
  through `WRONGSTACK_SKILLS_DIRS`, which names the folder's `skills/` (engine 24, t-4539).
  Left: the agy 1.5.20 probe found no per-launch skills route. Its `--settings` refused skill and plugin keys, and plugin installs
  went into `~/.gemini` (`19d97dfc7`). Re-checked on agy 1.6.4 (`--help` and subcommands, 2026-12-28, t-6698): still no per-launch
  skills route named. Keep the unsupported-kind fallback (`fcdec3055`) until a scoped route is available.
  The t-829 probe validated the Claude Code plugin folder without an account (`35447891e`). Invoking a shared skill inside a real agent
  session remains a **human** check.
- [x] **M8.5 Agents never stop, also through updates**: the Windows holder (M2.6, done 2026-11-30); the node's exec handoff (M2.7, closed 2026-11-30: the holder is the one mechanism); the hub
  hands out signed node builds after approval (M7.8); a whole-fleet update from the window that keeps every agent and its state
  Recovery (the maintainer, 2026-11-27): a whole-machine power loss (hub, node, supervisors, holder and agents killed at once) brings
  everything back by itself with `resume = "auto"`, a terminal and a structured agent each in its own session: proven by
  `crates/agora/tests/front_door.rs` `a_power_loss_takes_hub_node_and_agents_at_once_and_all_come_back_by_themselves` (it fails with
  `resume = "ask"`). Each terminal agent now runs in a systemd scope of its own on Linux (`agora_platform::in_own_scope`), so memory pressure ends
  that agent, never the node, the holder and the others. The hub's signed node builds and the whole-fleet update from the window are
  built (M7.8, 2026-12-02); the rehearsal (`scripts/e2e-node-update.mjs`) showed the agents answering after every swap and put-back on
  Linux, macOS and Windows. The first real update from a published release is in follow-ups.
- [x] **M8.6 Everything about every agent is visible**. Built: provider, model and effort (ADR-0123) in the snapshot, pane, tile,
  lists and filters; each agent's worktree, files and changes; a machine's workspace sizes and free disk (M3.7, ADR-0136). Codex reports plan limits from
  its rollout file (`eef928c78`), Claude Code reports them through its shipped status line (`30d86e98d`, `2d2df3f63`), and Antigravity,
  terminal and structured, from `agy usage --json` (ADR-0091 Amendments A and B, `f30b056dc`). WrongStack (1.8.16) and opencode (its
  documentation, 2026-12-18) give no plan windows to read (t-6707, noted in their manifests): nothing is left here until one of them does.
  The source check is recorded in `9e94ac65c` (t-6707). WrongStack launch settings now carry provider,
  model and effort through a resume (t-10413 part 1, `5cb0028ce`).
- [ ] **M8.7 Detection that never misses**. Shell detection passed on Linux, macOS and Windows (ADR-0094,
  `docs/reviews/2026-11-30-shell-detection-*.md`); opencode run in a Shell uses the opencode-acp rules (`e55c10832`, t-572).
  WrongStack's provider list and first-run setup read as blocked (`43546a30f`).
  ADR-0117's timing-gate, hold and anchored-region engines and signed rule updates are built (`291434069`, `ec7ad214a`,
  `1df8bca8b` for the update path); ADR-0118's state reports and fake-agent verification are built (M6.2). Left: the real terminal
  captures that gate enabling the rules and starting the OSC progress step (**human**, M6.2), and fixture coverage for kinds
  without captured real screens (**human**, M6.1).
- [x] **M8.8 The map**. [ADR-0129](../adr/0129-a-live-map-of-the-fleet.md) chose a fixed radial layout with no new dependency.
  The web panel shows this window, the hub, machines, agents and helpers, and animates messages, task assignments and delivered
  handoffs. The desktop app uses the same window. The terminal client names the panel as part of the accepted scope.
- [x] **M8.9 The terminal client catches up** with the web window (after M8.1 to M8.8). Built: the Team chat (`messages`), Map
  (`map`), Usage (`usage`, with plan limits) and Shared tasks (`tasks`, read-only) panels as text; the board's Review column with reading, accepting and returning reports,
  subtasks, held files and handoff deliveries with acknowledging an unconfirmed one; an agent's helper permissions (`e`: its machine's
  grants and other machines' standing grants, revoked from there); accepted-task notices in the team chat; the Changes panel; the board's owner settings (notices, automatic pickup, `m` to offer a
  task); the Conversation panel; the Files and File manager panels (2026-11-29).
- [ ] **M8.10 Project teams and leader delegation** ([ADR-0155](../adr/0155-project-leaders-roles-and-presets.md), Accepted 2026-12-05,
  option (a)). Both slices are built. Team setup, presets, roles, review independence and leader changes are exercised in the
  [browser, CLI and fake-agent verification](../reviews/2026-12-06-adr-0155-slice1-verification.md) (`4a7419463`). The guide ships
  (`bf2e1c99c`). Owner-signed grants, receiving-machine policy and cross-machine gives are exercised in `080ecf1be` and the
  [two-node grant and dispatch test](../../crates/agora/tests/hub_dial.rs) (`36845730f`, `cfb7f29b8`). Grant expiry and queued-give
  withdrawal are covered separately (`197d75076`). The ADR's acceptance flow runs as one two-node fake-agent test (t-4725,
  `adr_0155_acceptance_flow_runs_across_two_machines` in the same file): roles from the preset's calls, a cross-machine give,
  independent review, and a queued give dropped on a leader change, open again on the hub's board. Left: the card's "given by A
  (former leader)" line and a "leader changed" reason on the dropped give; the hub stores neither, since a leader's give carries
  no provenance ([decisions](decisions.md) item 13).
  - [x] When a machine requires permission to type a leader's message, the owner's window offers
    Allow typing in Needs you (ADR-0155 Amendment B, t-10723). The event, hub delivery and window
    landed in `a6160d065`, `164e5d0d9` and `26e58bf3f`.
- [x] **M8.11 Plan limits for a project, and a task handed on at a checkpoint** ([ADR-0156](../adr/0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md),
  Accepted 2026-12-05). Quota settings, groups and the node's opaque routes (t-2154, `2c5c80f70`, `ca7a19ba3`), the project view,
  route advice and notices (t-2155 and t-2156), and owner and grantee checkpoint transfers (t-3205 S1–S12) are built. The
  [four-machine quota acceptance test](../reviews/2026-12-06-adr0156-slice2-acceptance.md) (`85f396f0b`), checkpoint refusal and
  replay tests (`5aeb31ebe`), and three-node leader transfer (`6bc59ea05`) cover the shipped flow. The shared transfer is available
  in the window (`71d132cf1`, `bc9fb7427`). The acceptance flow's step 8 is proven through a real hub and node by
  `starting_on_another_account_takes_the_persons_signed_approval_and_a_leaders_grant_cannot_stand_in` in
  [hub_dial.rs](../../crates/agora/tests/hub_dial.rs) (t-4726):
  - a launch naming another account starts nothing unsigned, or signed by a device that is not the owner's;
  - signed by the owner's device, it starts in that account;
  - a leader holding a grant with every action still gets the person's start card. Refused, nothing starts; approved, the agent runs
    in the kind's chosen account, not the one the leader named;
  - the hub refuses a grant that would carry starting an agent.

  Checkpoint-fetch hardening is tracked separately in [follow-ups](follow-ups.md) and t-4618.

- [ ] **M8.12 Project flows** ([ADR-0169](../adr/0169-flows-how-a-projects-work-moves.md), Accepted, in progress, t-5521).
  Phases (a) and (b) are built: one machine's own board, shared boards, the window with its editor, the terminal client, messages to the
  person and use counts. Left: a run with real agents on two machines (**human**, t-19072), then whether a new kind of step comes, phase
  (c) (**decision**, t-19075). What waits for the maintainer's word is in [decisions](decisions.md).
  The [specialist acceptance checks](../reviews/2026-12-16-specialist-acceptance.md) now cover
  a shared board, a local board and a hub restart with fake agents (t-10342, t-9195, `dbb15b112`,
  `e4ef95914`). Specialist activation still awaits the real-machine checks, which are part of t-19072.

---

## M0. Land what is open (2026-11-26)

The earlier M0 (the kanban board gives a task to an agent, ADR-0095 steps 1 to 3, release 0.3.33) is done; see git history of this file.

- [x] **M0.1 The schema stack** (**schema**: the maintainer approves; merge in this order; the hub database moves to version 18)
  - [x] #1225 the theme catalog the hub fetches (ADR-0113 step 5; migration 15)
  - [x] #1226 plugins stored on the hub, with per-person grants (ADR-0114 step 3; migration 16; **decision**: viewers set their own
    plugin grants, which narrows ADR-0049's "viewers have no commands")
  - [x] #1228 theme packs (ADR-0113 step 2; data only, stacked on #1225)
  - [x] #1233 my themes, packs and theme choice follow me across devices (ADR-0113 step 4; migration 17)
  - [x] #1237 the signed community plugin catalog (ADR-0114 step 4; migration 18); **human**: create the catalog repositories and the
    catalog signing key
- [x] **M0.2 Reviewed, merged**
  - [x] #1242 the terminal client: Stop turn, effort and settings in the chat, the start picker, a keybindings file (ADR-0090 step 7,
    ADR-0066, ADR-0068 decision 6; in independent review)
  - [x] #1243 the node renews an agent's file leases while it runs (ADR-0039; review fixes in progress)
  - [x] #1244 a refusing skip-permissions policy stops an agent that starts in, or switches to, a mode that skips (P2-16; needs an
    independent review; **decision**: what `allow` does)
- [x] **M0.3 Architecture decisions** (Accepted 2026-11-27)
  - ADR-0117 (detection engine) and ADR-0118 (agent state reports): implementation in M6.2.
  - ADR-0119 (a helper on another machine): standing grants and chains accepted and built as M7.1.
  - ADR-0114 Amendment B (plugin actions): user-gesture proof and implementation in M5.4.
  - ADR-0130 to ADR-0135: see the [decision review](../reviews/2026-11-27-adr-decisions.md) and the linked work below.
    The schema additions in ADR-0130 to ADR-0132 and the window step of ADR-0134 retain their explicit approval step.
- [x] **M0.4 Other open PRs**: #1188 (Codex's input validation audit) merged on `main`; #1204 (title rules) closed earlier, its
  open point is in [follow-ups](follow-ups.md)
- [x] **M0.5 Release 0.3.40** (2026-11-26), blackview and `win` updated; mac asked. Left: **win**, a real `shutdown /r` check of #1231's
  Windows part, on hold until the maintainer's go

## M1. Prove it on real machines

Most capabilities have tests but no recorded run on a real machine. This milestone writes that evidence down, finds what breaks, and
fixes it. [ADR-0135](../adr/0135-bound-hub-replay-with-projection-checkpoints.md) tracks the hub cold-start remeasurement and the
checkpoint and retention decision.

- [ ] **M1.1 Real-machine checklist**
  - [x] one checklist line per capability in `docs/capabilities.md` (what to do, what to see), in `docs/reviews/real-machine-checklist.md`
    - RM-01 to RM-65 cover every row of `docs/capabilities.md`; RM-61 to RM-65 (ADR-0107, ADR-0101, ADR-0103, ADR-0100, ADR-0102)
      need 0.3.34 to 0.3.38, each named in its entry, and have no run yet; RM-62's no-reprompt check needs a person
  - [x] run it on Linux (blackview), then **mac** and **win** through comms; each run is a dated note in `docs/reviews/`
    ([Linux](../reviews/2026-11-21-real-machine-linux.md), [macOS](../reviews/2026-11-21-real-machine-macos.md),
    [Windows](../reviews/2026-11-21-real-machine-windows.md), all 2026-11-21)
  - [x] the "Real machines" column cites the note; each failure becomes an issue and a fix PR
    - the column cites all three notes; every failure has an issue, and #904 and #942 are closed (checked 2026-12-03). A new run at
      the newest release, RM-61 to RM-65 included, is on the board (t-937 Linux, t-938 macOS, t-939 Windows)
- [ ] **M1.2 Real agents** (**human**)
  - [x] WrongStack 1.8.16 Ready and typed prompt screens captured on Linux without an account (t-10518, `95e977f22`).
  - [ ] fixture screens from dedicated accounts for the kinds still missing (WrongStack, Gemini CLI, OpenCode, ...), P2-09 / P4-05
  - [ ] the kanban dispatch tried once with real Claude Code and Codex (terminal and structured)
- [x] **M1.3 Measurements** (ADR-0022)
  - [x] Linux release measurements (t-10361, t-10509). ADR-0022 Amendment B set the limit at 41 MB
    (`d0796e7a0`) and only the entry package changed optimization level (`833d5cd33`). The
    [0.3.86 comparison](../design/performance.md#binary-size-with-web-assets) records the x86_64
    overrun of 113,976 bytes (`6f89cc872`). The size fix remains in [follow-ups](follow-ups.md).
  - [x] the open Mac holder follow-up (#830) on **mac**: the `hold` rig flake was cargo's copy of the fake agent into place
    (cargo#10060) racing an agent's exec, fixed for the rig's helpers in 334e3a3c (0 failures in 50 sequential runs on 2026-11-30;
    the parallel-process form is in follow-ups.md); the read-timeout case and the exact send deadline are in LocalStream (#864,
    1e81aa43)
  - [x] renderer measurement in a real browser (frame times with many panes), written to `docs/design/performance.md` (2026-11-30,
    `scripts/perf-panes.mjs`: frames hold; the echo behind other panes' output is a follow-up)
  - [x] the same scenario on **win** (125 % and 150 % scale), 2026-12-01: throughput as on Linux and the scale changes little; 400–500
    ms renderer stalls with four or more panes flooding hold the frames and the echo (p95 ~1.2 s), traced 2026-12-11 to WHITE's
    own CPU governor, not the browser (t-5962, performance.md)
- [x] **M1.4 Visual pass** (ADR-0024; `docs/reviews/2026-11-26-visual-pass.md`)
  - [x] headless Chromium screenshots of every main screen in both themes, at phone and desktop width; a page that lists them
    (`scripts/screenshots-visual-pass.mjs`, `docs/screenshots/visual-pass-2026-11/`)
  - [x] fix what does not follow `docs/ux/visual-language.md` (tokens only, UI vocabulary, no internal terms): eleven small fixes; the
    larger ones are follow-ups in the review's findings table
- [ ] **M1.5 Review debt**
  - [x] Codex reviews still owed on merged PRs: list them, review, follow-up PRs for findings (2026-12-01: the lines on main from 761
    merged PRs with no recorded review, 79 files, read by area; findings fixed with tests, the rest recorded:
    [the review note](../reviews/2026-12-01-review-debt.md), t-581 and t-582)
  - [ ] the evidence audit task (#708): the scopes not yet covered (2026-12-03: twenty security scopes read, sixteen fixes on main, three
    amendments proposed: [the round's record](../reviews/2026-12-03-evidence-audit-t832.md), t-832 and t-812; 2026-12-06: the kept
    leases, the node's task checkpoint and transfer and the Linux start step, no finding:
    [the round's record](../reviews/2026-12-06-evidence-audit-t3536.md), t-3536; ADR-0155's per-card boards, two fixes for expired
    role presets and retained review links: [the round's record](../reviews/2026-12-08-evidence-audit-adr0155-boards.md), t-4544; the
    shared-board hand-on of ADR-0156 slice 3, no finding: [its record](../reviews/2026-12-06-evidence-audit-t3590.md), t-3590; the
    night's leader grant, renewal after a takeover and the old holder's prompt drop, one fix:
    [its record](../reviews/2026-12-06-evidence-audit-t3657.md), t-3657; typing grants and the confirmation buffer, one fix:
    [the round's record](../reviews/2026-12-09-evidence-audit-typing-grants.md), t-4597; macOS confinement, one finding the profile
    cannot close (a confined agent reads other processes' environment: T29's line, ADR-0162 Accepted, option (b)):
    [the round's record](../reviews/2026-12-09-evidence-audit-macos-confinement.md), t-4649; Unix terminal holder link, two
    fixes for links in private file paths: [the round's record](../reviews/2026-12-09-evidence-audit-holder-link.md), t-4657; the
    desktop app's own surface on macOS, two fixes (a page's new windows spaced, and the hub page's grant pinned to its own path so a
    plugin frame is not granted): [the round's record](../reviews/2026-12-09-evidence-audit-desktop-surface.md), t-4696, t-4727; signed node builds, the
    whole-fleet update and the window's agent install and rollback (keys, namespaces, downgrade and replay, the hub alone, crafted
    archives, the put-back, checksums), no finding: [the round's record](../reviews/2026-12-09-evidence-audit-signed-updates.md),
    t-5147; the node's file access for windows, one fix (a diff of a multi-GiB changed file outlived the hub's wait; now stopped at
    25 s and answered as cut) and the Windows names kept as a test for every OS:
    [the round's record](../reviews/2026-12-09-evidence-audit-node-file-access.md), t-5149; plugins in the web window (the frame and
    its bridge, another plugin speaking for the window, a frame navigating to the hub's own pages, what a plugin reads beyond its
    grant, the hub's serving and the catalog's addresses, grants in an open window), no finding:
    [the round's record](../reviews/2026-12-09-evidence-audit-plugins.md), t-5146; `agora update` itself (the download, the
    version from `/latest`, the swap through a link or into a folder it cannot write, every refusal), two fixes (the program's
    download cut at its signed size, and its temporary folder private as it is made):
    [the round's record](../reviews/2026-12-09-evidence-audit-update.md), t-5184; untrusted text in the web window (replies, names,
    paths, task text, Team chat, the file and diff views' HTML, links and routes, sizes), one fix (a conversation's link named one
    address and opened another; it now shows where it goes): [the round's record](../reviews/2026-12-09-evidence-audit-untrusted-text.md),
    t-5210; the mesh tools an agent calls (identity, project bounds, lease paths, sizes, helpers), one fix (another machine's posts
    held to a budget per machine, and kept from pushing others out of a full inbox):
    [the round's record](../reviews/2026-12-09-evidence-audit-mesh-tools.md), t-5208; the escape sequences an agent writes (replies to
    queries, links, titles, the clipboard, paste, the repaint, both attaches), three fixes (a terminal link's address shown whole and
    as a click opens it, and `agora terminal attach` keeping a program's control strings from the person's terminal):
    [the round's record](../reviews/2026-12-09-evidence-audit-terminal-escapes.md), t-5244; the GitHub path on a node (the webhook,
    the poll, prepared actions and their delivery), one fix (the record of sent actions now makes room by size, so it no longer
    refuses every action after about 850, nor keeps a sent one as unknown):
    [the round's record](../reviews/2026-12-09-evidence-audit-github.md), t-5261)
  - [x] Hub pairing, sign-in and device trust, one fix to the removed-browser message. [The round’s record](../reviews/2026-12-09-evidence-audit-front-door.md), t-5169.
    Its Part 2 ran live against a disposable hub: sign-in codes, sessions ended while a window is open, a member's and a viewer's
    reach, and codes or tokens in what the hub and node write, no finding, t-5187.
  - [x] Hub HTTP and WebSocket surface, one fix to the cache policy on private POST refusals. [The round's record](../reviews/2026-12-09-evidence-audit-hub-http.md), t-5216.
  - [x] What a second user on the same Linux machine reaches of a person's Agora (folders, sockets, temporary files, the unit, logs),
    one fix: Agora's folder and the agents' worktrees are the person's only, so a private project's worktree is no longer readable
    by others. [The round's record](../reviews/2026-12-09-evidence-audit-second-user.md), t-5219.
  - [x] The ACP client and the adapter host, with the adapter as the attacker (files and terminals, permission requests, framing,
    the stop, what it inherits), one fix: an agent's stop ends the commands its adapter or ACP agent started.
    [The round's record](../reviews/2026-12-09-evidence-audit-adapter-host.md), t-5270.
  - [x] Agents starting agents under the owner's start grant (ADR-0170: the grant and its signature, limits, the hub's relay, refusals,
    the stop), one fix: "Stop the agents started by agents" finds a granted agent after a restart of its node; the hour's count after
    a restart is in follow-ups. [The round's record](../reviews/2026-12-11-evidence-audit-agents-start-agents.md), t-6180.

## M2. Finish what is half built (all ADRs Accepted)

- [x] **M2.1 Install coding agents from the window** (ADR-0087)
  - [x] an archive reader for `.tar.gz` (flate2 + tar; decided 2026-11-30), `.zip` later for Windows
  - [x] the protocol (ADR-0142): the schema, the node's own list (`agora agent source add`), the plan and the signed install (t-616)
  - [x] the window's "Add an agent": the signed list, what is installed where, install with a person's signed approval (t-616)
  - [x] update and roll back from the window: update to the list's version (t-616), go back to the list's lower version (t-618) or to
    a version the machine keeps (t-624, ADR-0142 Amendment A)
- [x] **M2.2 Pickers everywhere** (ADR-0066): the terminal client's start picker for model and effort (#1242; `mode` waits on a checked
  manifest); remembering the last choice per kind and machine (web window and terminal client; never how the agent acts). The
  per-machine allowed-model list is dropped from the plan in favor of ADR-0059 launch-option grants (t-6765, 2026-12-13, `f9345488a`).
- [ ] **M2.3 Confinement** (ADR-0047, ADR-0050, ADR-0083)
  - [x] The Linux machine card reports missing namespaces and offers the owner a fix when available
    (t-10724, protocol `4dc7a8a1c`, node and hub `15337940b`, window `014e0f0a6`).
  - [x] Stopping a Windows terminal also stops the detached child of Store PowerShell (t-6743, `4081f31a2`).
  - [x] per-project and per-kind choice of the level (decision 1): lines that only raise the default (2026-11-30)
  - [ ] **win**: the open Windows line is t-6630 (libuv and Bun blockers). The standing program-reader permission the default
    waited for (t-6744) is ADR-0050 Amendment F, built as t-10854 (2026-12-19): a kept program tree is walked at its first confined
    start only.
    Measure Windows confinement on real agents before changing the default. Measured 2026-12-01: it does not hold (no
    shipped real kind works confined; the Shell kind and git do), so it stays off; what is left is in follow-ups.md
  - [x] Linux `worktree-offline` uses Landlock TCP rules (decision t-6791, built in t-10728, `81f889d63`). The named-host plan is dropped and Windows remains unsupported.
  - [ ] Linux pathname sockets (ADR-0083 Amendment B, accepted 2026-12-22): refused from Landlock ABI 9 (Linux 7.1) on, built and tested
    on Linux 7.3 (t-12834). Up to ABI 8 (Linux 7.0, measured on blackview 2026-12-02; the abstract-socket and
    signal scopes are on) there is none: `agora doctor` says so (`sockets-abstract`), and the window is to say it too.
  - [x] the Windows socket rule (ADR-0083 Amendment A, accepted and built 2026-12-01): the confinement refuses pipes and sockets an agent
    was not given, and `sandbox.sockets` grants an AF_UNIX socket file
- [ ] **M2.4 Team mode** (ADR-0049, [P7-09](phase-7.md)): per-user devices and members' shared-board access are built.
  A two-person run on the LAN (**human**, t-6632) remains open. Postgres (T3) is deferred on measurement: it starts when a real hub meets one of
  ADR-0049 Amendment C's [measured triggers](../reviews/2026-12-12-postgres-store-plan.md) (accepted 2026-12-12 and confirmed in t-6633 on 2026-12-13).
- [ ] **M2.5 Desktop app** (ADR-0048, P7-06): the remaining steps; signed and notarized builds wait on M2.12 (t-6637), and M4.2 follows it. Built for 0.3.61 (ADR-0048
  Amendment F): `agora desktop` / `agora --ui desktop` opens the installed app with the machine's hub filled in (t-4246, 245cb8e54), and
  every release publishes the NSIS, DMG, AppImage and `.deb` with `.sha256` and the release key's `.sig` (t-4247, ee28131d2).
  - [ ] the desktop stays the Tauri shell, held to native-app quality (ADR-0099 closed 2026-11-22): a terminal that feels native, the
    OS's conventions, performance gates, an embedded browser, and checks on real devices (the terminal fixes of #950 were measured in
    three browser engines in a lab, not on real devices)
  - [ ] ⌘W, ⌘Q and File → Close Window, pressed by a person on an unlocked Mac (t-395: closing hides the window, Quit ends the app;
    the driver run behind a locked screen took the same `performClose:` and `terminate:` paths, which need no key window)
- [x] **M2.6 Agents survive the node on Windows** (ADR-0079, ADR-0093): done 2026-11-30. The Windows holder (measured in ADR-0079,
  on since 0.3.45) keeps unconfined agents through a node stop or update, `agora down` stops the node and the holder cleanly (the
  stop request), and a kept agent started again confined keeps its mesh endpoint; checked live on 0.3.47 (RM-63, 2026-11-30)
- [x] **M2.7 The node updates in place** (ADR-0075): closed 2026-11-30 without the exec handoff: the terminal holder (ADR-0079) keeps
  agents through an update on every system, so one mechanism stays
- [ ] **M2.8 Plan limits for more tools** (ADR-0091):
  - [x] Claude Code's five-hour and seven-day windows from the shipped status line reporter on Linux and macOS (step 4).
    Both windows and the chained line were verified on Claude Code 2.1.334 on Linux.
  - [x] Windows support for the status line reporter (t-823, `2d2df3f63`): Git Bash, else PowerShell, with the person's own line
    chained. A real Claude Code reply on WHITE reported both plan windows through Git Bash
    ([live check](../reviews/2026-12-04-audit-t823-windows-status-line.md), `386bbfa96`).
  - [x] Codex's windows checked on a real rollout (codex-cli 0.175.0, 2026-12-12): the shipped mapping reads them.
  - [x] Antigravity's windows, which it gives only through `agy usage --json`: ADR-0091 Amendment A, Accepted 2026-12-12 and built
    (t-6515, a794a61ac): a manifest's `[quota.command]` (engine 35), and the shipped antigravity manifest names the command.
  - [x] Antigravity's two kinds share one command read (`f30b056dc`). The source check for WrongStack
    and OpenCode is complete (t-6707, `9e94ac65c`, M8.6).
  - [ ] Left: a check against a real `agy usage --json` on a machine with a signed-in agy (t-19073, was t-6636).
    WrongStack and OpenCode have no plan windows to read (tokens only; provider API keys).
- [x] **M2.9 ACP registry** (ADR-0092): the reviewed registry feeds the release-signed first-party list used by "Add an agent".
  `scripts/update-acp-registry.sh` updates the registry and `scripts/build-agent-list.sh` assembles the reviewed entries
  (`manifests/agents/list/`) into the same bytes every run. ADR-0142 Amendment B is Accepted and built: the release signs the list
  (`5593e5692`), and the hub can offer it to nodes (`49f171137`).
- [x] **M2.10 Preview a local web server** (ADR-0088): node forwarder, hub relay (Amendment A, Accepted 2026-11-27), the Preview
  panel, suggestions; end to end in a real browser by `scripts/e2e-preview.mjs` (2026-12-01). Left in follow-ups: a measurement on a
  real remote node before it is turned on in a release
- [x] **M2.11 Layouts** (ADR-0068): panel registry (#1214), keybindings and the palette (#1224), the terminal client's layouts (#1230);
  the terminal client's keybindings file is in #1242; rung 6 is closed (ADR-0099 stages rejected)
- [x] **M2.13 Clients know what each machine can do** (**schema**). [ADR-0132](../adr/0132-show-negotiated-node-capabilities-in-the-window.md):
  the hub publishes what each machine's current link negotiated, starting with `task.dispatch`, in the snapshot and live.
  The web and terminal task pickers leave out machines known to lack task dispatch support.
- [x] **M2.14 The terminal repaint carries the program's modes and its history** (ADR-0100, **schema** for step 2)
  - [x] step 1, the modes in the repaint (#953); step 2, the history before the repaint when a window asks (#959); step 3, the web
    window and the terminal client ask for it (#964)
- [ ] **M2.12 Code signing** (ADR-0077, **human**): SignPath for Windows, Apple Developer ID for macOS; one signed release recorded (t-6637; its steps: the SignPath application t-6659, the Apple
  Developer ID t-6660, `release.yml` signing Windows t-6662 and macOS t-6664, one signed release checked t-6666).
  The cards' text: [shelved cards](shelved-cards.md#signed-programs-for-windows-and-macos-m212-m42).

## M3. New features (Accepted, not built)

- [x] **M3.1 The Helper agent** (ADR-0096): the web window's part, no schema change (brought from the archived `claude/helper-agent`, 2026-12-01)
  - [x] the preset format, one bundled preset, start from the palette; tests with `agora-fake-agent` (`scripts/e2e-helper.mjs`)
  - [x] the Helper in the dispatch picker; the empty state that opens "Add an agent"
  - [x] presets from settings (in the browser; on the person's other devices through the hub's `ready_presets` key, t-6771, `8dc5780eb`, `dfbe60b62`)
  - [x] board chores in the client (sort, group, filter), rebuilt on the board's Review column
  - [x] the fake sign-in test (T91): `crates/agora/tests/helper_signin.rs`
  - [x] the terminal client's Helper: "Start Helper in a folder" in its commands (the bundled preset, the same signed folder start; the
    first message to a chat agent once it is between turns)
  - [x] a first message for terminal agents: [ADR-0145](../adr/0145-a-first-message-for-a-terminal-agent-waits-for-its-ready-screen.md)
    point 1 (the node's startup rule, capability `prompt.startup`, t-602) and point 2 (the window and the terminal client, t-602, t-612)
- [x] **M3.2 The board's Review column and subtasks** (ADR-0095 steps 4–5, **schema**)
  - [x] Accept several reports from the Review column (t-10701, `1a2e8643e`).
  - [x] shared-board Review with a person accepting a report into Done or returning the task to Backlog (ADR-0125)
  - [x] shared-board subtasks and parent progress ([ADR-0126](../adr/0126-subtasks-on-the-shared-board.md))
  - [x] web shared-board cards show the current owner’s workspace and branch and open the available conversation, Files and Git history
  - [x] shared-board task-time conversation, workspace and branch anchors (t-803 A)
  - [x] node-local Review, subtasks and task-time anchors, with durable promotion to the shared board (t-803)
- [x] **M3.3 Chat history survives the node** (ADR-0089, **schema**): node writer and paging, resume and purge, pages in the window
  - [x] node writer, bounds, purge, resume (ADR-0104 C1); `chat.history` paging and the window's "Load earlier messages" (t-639, 2026-12-01)
  - [x] the "resumed" and "started again" markers in the conversation (decision 5, 2026-12-02)
  - [x] the terminal client's scroll-back over `chat.history` (t-678, 2026-12-02)
  - [x] read-only earlier saved session in the web window and the terminal client (t-800)
  - [x] Download a saved conversation as Markdown (ADR-0089 Amendment B, t-6768, `7d6d23e55`).
- [x] **M3.4 A plain terminal shows its agent** (ADR-0094, **schema** for step 2, G3)
  - [x] Unix lookup and the node's mark: a program a manifest's `[process] names` lists, started by hand in a `shell` agent, is read
    with its kind's screen rules (state, needs you) until it ends
  - [x] the event and the snapshot field (`AgentRunsInside`, `AgentSnapshot.runs_inside`; schema approved 2026-11-26)
  - [x] the "Claude Code in Shell" chip in the windows and the TUI line
  - [x] the **win** lookup (step 3, measured on WHITE first; ADR-0094 Amendment A)
- [x] **M3.5 Changed file names survive a cut diff** (ADR-0071, **schema**). `GitDiffResult.paths` carries a separately bounded
  list. The review screen says what is not shown (t-625). The terminal client lists the paths too. Reading one on its own in the
  terminal client remains open.
- [x] **M3.6 A reply keeps its link across machines** (ADR-0074, schema approved 2026-11-28): `MeshPost.message_id` / `reply_to`, the broker and hub checks
- [x] **M3.7 Workspace clean-up and disk limits** (ADR-0064): the node cleans what it created, "Clean up workspaces", build output apart, disk watch, the cap
  - [x] the node records its worktrees and removes them after the grace period when nothing would be lost; `agora workspaces [clean]`;
    build output of left-behind worktrees; the cap and the free-disk minimum refuse a new worktree (ADR-0064 "Build status")
  - [x] free space and sizes in the node report, "Needs you" when low (ADR-0136, with CPU and memory; Linux reader first)
  - [x] more build output named by the owner (`workspaces.build_output` in the node policy, ADR-0064 Amendment A)
  - [x] the clean-up buttons in the windows (**schema**, approved 2026-11-30): the commands, node and hub done; the web window's
    **Clean up workspaces** and a closed agent's **Remove workspace…** (t-325); the terminal client's "Clean up workspaces on a
    machine…" and "Remove the selected agent's workspace…" in its palette (t-617)
  - [x] The node can clean build output in a selected folder used by an agent (t-10726, node step, `8a38b0a38`).
  - [x] The window offers it: **Folders agents work in** in a machine's **Clean up workspaces**, ticked by hand (t-10726, window step).
- [x] **M3.8 Measure whether terminals need a direct path** (ADR-0023): measured the existing relay against the performance budgets.
  Closed 2026-12-03 as not needed for now: the relay meets the budgets on one machine (echo 1.1 ms p95) and over a LAN (3.7 ms);
  a hub across a WAN is the case to measure and build for (follow-ups; `docs/design/performance.md`, "Through the hub relay")
- [ ] **M3.9 Any machine can be the hub** (ADR-0086, staged)
  - [x] export and import (`agora hub export` / `import`, fc346e308, 2026-12-02: the state only, never the keys)
  - [x] the signed hub record (**schema**), 2026-12-02: schema 79b2ae99d, hub e7b7d7fec, node 36b1fb35a and 274559f35, the owner's card
    in the web window 25f5cc661, and `agora hub record` on the hub machine.
  - [x] manual takeover with partition tests (`docs/design/hub-takeover.md`, a6d071aef..879125d95 and ea90af470, 2026-12-03)
  - [x] continuous replication with a drill (design: `docs/design/hub-replication.md`; Amendment B accepted, K7, ce366ce23; built
    in t-947, the audit hash chain first; its last step 19936886e, 2026-12-04): a standby copy follows the hub, and
    `agora hub takeover --from-standby` makes it the hub.
  - [ ] automatic takeover (3+ machines, t-3558): ADR-0086 Amendment E steps S1–S6b are on main, through the standby's vote and
    takeover path (`9cce5b8ac`, `62b6251c7`). Automatic takeover requires the owner's signed grant. On 2026-12-10 the maintainer
    dropped the real manual takeover as a build gate and kept it as a recommendation before signing the first grant. S6c waits
    for the drill. The runbook for the first manual takeover on the real machines, blackview to gmktec-ubuntu and back, is
    [2026-12-10](../reviews/2026-12-10-takeover-drill-runbook.md) (it replaces the [2026-12-07 checklist](../reviews/2026-12-07-live-takeover-checklist.md));
    the drill is t-6638 and S6c, the hub stating the word, is t-6639. S8's drills on real processes have started
    (`crates/agora/tests/takeover_auto_drill.rs`, t-6793: a hub, three nodes and two standbys on loopback; A1, a killed hub taken over
    by exactly one standby, d9f3c72ff, behind `--features test-seams`); they are not evidence for S6c. A3, A2 and the UDP 7446
    checks on WHITE and the Mac are still to come. A4, A6 and A7 are proved in `agora-core` and the standby run's tests (the drill
    file's header says so). ADR-0086 Amendment E has no Built section for S1 to S6b yet (t-6793 step 5).
  - [x] The A5 drill now records what happens when the hub process pauses but its kernel still answers.
    The standbys leave the hub in place (t-6793, `45621a23d`, `5d6c980c9`).
- [ ] **M3.10 Agent login and accounts**. [ADR-0134](../adr/0134-agent-accounts-are-configured-on-the-node.md)
  (Accepted) starts with node-local account management (built 2026-11-30: `agora node account`). Built since: a confined agent's own
  account folder (Amendment A), and choosing the account from the window (decision 4: schema f5620d92c, node and hub 3797c66d1, web
  06c5bb71a, 2026-12-02).
  - [x] Show the default Claude Code subscription login per machine to the owner ([ADR-0149](../adr/0149-show-the-default-subscription-account-on-its-machine.md)).
  - [ ] `config_dir_env` in shipped manifests after a **human** check per kind (t-6641): only Claude Code names `CLAUDE_CONFIG_DIR`, and
    only in `[status_line]`; no shipped kind declares `[accounts] config_dir_env` yet.
  - [ ] The terminal client's start asks which account, as the window's does (t-6790).
- [x] **M3.11 A structured agent can be allowed always** (ADR-0101, Accepted 2026-11-22; the agent decides how long it keeps the answer)
  - [x] part A, steps 1 to 3 (**schema**, bridge and node, hub): #1007, merged
  - [x] part B, steps 4 to 6 (the window, the terminal client, docs): #1012

## M4. Ready for other people

- [ ] **M4.1 Name, logo, domain** ([Q1](../open-questions.md), [ADR-0188](../adr/0188-agora-wing-the-product-name-and-the-wing.md))
  The Wing cards' text: [shelved cards](shelved-cards.md#the-name-agora-wing-m41-adr-0188).
  - [x] Project identity survives a repository move (ADR-0189, t-10323, `24a4559cf`).
  - [x] Name and domain chosen. The code uses a shared product name constant in 0.3.84 (`039f48e1d`).
  - [ ] Confirm the logo and trademark checks (**human**).
  - [ ] Change the visible name and commands together, then update the vocabulary by area.
  - [ ] Before transferring the repository, roll out [ADR-0189](../adr/0189-a-repository-transfer-keeps-its-projects.md)
    to every machine and verify redirects with an installed 0.3.83 updater.
- [ ] **M4.2 Signed releases on every OS** (needs M2.12): install guides that need no warnings clicked away
- [ ] **M4.3 Words**: a native read of the Turkish locale (**human**); the English pass over every screen
- [ ] **M4.4 First-run**: from a fresh machine to an agent running in under five minutes, measured with people (**human**)
- [ ] **M4.5 Remote access**: Cloudflare Tunnel tried with a real tunnel (**human**, `docs/guides/remote-hub.md` part C); a phone over mobile data
- [ ] **M4.6 Guides**: install, add a machine, add an agent, the board, team mode, remote access; each tried by someone who did not write it
  (written 2026-12-03 in `docs/guides/`, each step run on Linux against main; the trials by others wait: t-932 Linux, t-933 macOS,
  t-934 Windows). macOS newcomer walk of install, add a machine and add an agent at 0.3.63 (t-5281,
  [record](../reviews/2026-12-09-guides-macos.md)): every step works, the guides fixed; 4 min 23 s from an empty home to an agent
  in the window. Linux newcomer walk of install and add a machine (t-5256,
  [record](../reviews/2026-12-09-guides-linux.md)). The first fake agent answered in the window after 41 s on fresh Ubuntu 26.04
  and 19 s on fresh Debian 13. Terminal pairing and pairing from the window passed. The Board and Team guides and the local
  setup steps for remote access were walked on gmktec-ubuntu at 0.3.71 (t-6680,
  [record](../reviews/2026-12-14-guides-gmktec.md)).
  The Board, Team and remote access guide updates landed in `dd79e5807`, `bd260ddb3` and `0efa0a547` (t-6680).

## M5. Community: themes and plugins (ADR-0113, ADR-0114; gap review sections 3 and 4)

Built: theme format 2 and its editor (#1206), the terminal client's themes (#1222), the panel registry (#1214), the sandboxed plugin
frame with grants and safe mode (#1218, #1236, #1238), and its evidence audit (#1239). The catalogs and sync are M0.1.

- [ ] **M5.1 Theme import** (no schema): iTerm2, Alacritty, Ghostty, Windows Terminal and VS Code colour files mapped to format 2
  - [x] in the web window's editor: all five formats ([themes](../ux/themes.md#import-from-another-app))
  - [ ] as `agora theme import` (not built: the maintainer asked for the web window only)
- [x] **M5.2 Starter themes**: 30 shipped themes in both clients, with six built-ins, 19 project-original starter palettes and five
  well-known palettes ported after a licence check—Catppuccin Mocha, Dracula, Gruvbox (dark and light), Rosé Pine and Tokyo Night
  ([themes](../ux/themes.md#starter-themes)); Catppuccin Latte, Tokyo Night Day, Nord,
  Rosé Pine Dawn and Solarized were left out: with their own colours (and Agora's in the slots they have none for) they cannot pass
  the readability rules without a warning ([why, per variant](../ux/themes.md#starter-themes))
- [ ] **M5.3 A colour per machine or project** (ADR-0113 amendment, decided 2026-11-30): a frame colour that keeps a person from typing into the
  wrong machine
  - [x] per machine, in the web window and the terminal client (t-326, `98c71da12`, `c099ee0c3`): the browser stores the choice
    locally, and the terminal client colours the tab in front.
  - [ ] sync the machine colour across a person's devices (**decision**, an additional key in the hub's closed UserSettings set).
  - [x] per project, in the web window and the terminal client (t-571: the project's folder icon where it is named, changed from
    its Project heading's menu; the project heading's name in the terminal client; `e4f4adecf`, `605a3f7d9`)
- [ ] **M5.4 Plugins can act** (ADR-0114 Amendment B covers P1 and P2, and Amendment C covers P3). P4 is built (Amendment D). P5 awaits its decision.
  - [x] the gesture proof (build step 1, B3), in all three desktop webviews too (the actions script there is in follow-ups):
    `scripts/e2e-plugin-gesture.mjs`, in CI under Chromium and WebKit. Under the hub's frame policy,
    a click or a key inside the opaque frame gives the window activation, and a message the frame sends from a timer finds none. A click
    elsewhere also gives the window activation while the frame is inert, so the window checks that the frame is in use and focused too.
    Activation lasted about 5 s in both engines (2026-11-28, Playwright's builds). WKWebView on macOS, in the desktop app itself:
    passed, 3 runs of 3, about 5.1 s (2026-11-30, t-317; how in [plugins](../ux/plugins.md#tests)). WebView2 on Windows, in the
    desktop app itself over the DevTools protocol: passed in 14 runs of 16, 5.07–5.10 s (2026-12-01, t-560; two early runs failed one
    check, not seen again). WebKitGTK on Linux, in the desktop app itself: passed, 3 runs of 3, about 5.1 s (2026-12-01, t-318), once
    the hub's frame policy named the page's own origin beside `'self'` (before, this engine refused the frame's own script and no plugin
    ran there).
  - [x] P1 UI actions: open a pane, focus an agent, prepare a prompt the person reads and sends: `pane.open`, `agent.focus` and
    `prompt.prepare` (build steps 2 and 3; [plugins](../ux/plugins.md#actions-adr-0114-amendment-b-p1), T82)
  - [x] P2 palette commands and keybindings declared by a plugin (the safe-mode key stays unbindable): `commands` in the manifest with
    `commands.add`, listed under Plugins, keys the person gives, never the palette's or Needs you's ([keybindings](../ux/keybindings.md#plugins-commands-adr-0114-amendment-b-b6), T82)
  - [x] P3 a status-line segment and notices the window draws ([ADR-0114 Amendment C](../adr/0114-community-plugins-run-sandboxed-and-ask-for-what-they-see.md#amendment-c-accepted-2026-12-05-proposed-2026-12-04-p3-a-status-line-segment-and-notices-the-host-draws), `95e3d5d3d`)
  - [x] P4 link handlers (t-6655). Clicking a match in the desktop browser terminal opens the granted plugin's panel.
    The local plugin build (`9018366df`) records the hover and pane benchmarks. Reviewed hub packages followed in
    `270ebdb9f`. It passed three runs of three in the desktop app on Linux (2026-12-15), macOS (2026-12-22) and Windows
    (2026-12-24, t-6678; [plugins](../ux/plugins.md#tests)).
  - [ ] P5 read-only window-side events (**decision**). Node-side automations need their own ADR, with timing also to be decided.
- [x] **M5.5 A gallery** for the theme and plugin catalogs (ADR-0120): previews, sort by popular, new, name or author, search, plugin
  screenshots, one-step theme install (a plugin is still installed by the hub's owner)
- [ ] **M5.6 Distribution** (**decision**): a second, "unreviewed but sandboxed" catalog tier (ADR-0114 decision 7 amendment); members
  installing sandboxed plugins for themselves (ADR-0114 open question)
- [x] **M5.7 Plugin author kit**: reload on save, `agora plugin new` / `check` / `pack` (today `scripts/pack-plugin.mjs`), a typed
  description of the bridge messages ([plugins](../ux/plugins.md#writing-a-plugin): `pack` byte for byte with the mjs, `check` with the
  hub's port of the window's checks, the types held to the window's by `tsc -p plugins`; reload on save where the browser can watch a
  file)
- [x] **M5.8 A second icon set** (ADR-0113 amendment, accepted 2026-12-13, t-6699). The theme keeps one global set of pane styles (t-6697).
  Web and TUI themes can select `rounded` through `chrome.icons` (`5fb247bf7`).

## M6. Agent coverage and detection (gap review section 2)

- [ ] **M6.1 More coding tools out of the box** (G1, **human**): L1 manifests with real fixture screens (Gemini CLI, Copilot CLI,
  Cursor, Amp, Kiro, Droid, Qwen, Cline, ...); the 41 ACP registry kinds checked with real programs. The largest gap.
  The cards' text: [shelved cards](shelved-cards.md#more-coding-tools-m61).
- [ ] **M6.2 Detection engine and self-reported state** (G2): ADR-0117's engine steps 1 to 4 and ADR-0118's state reports and shipped
  hooks are built, with fake-agent verification (t-3535, t-3548). ADR-0117 step 6 now validates, signs, publishes and keeps the
  rule list under Amendment A (`291434069`, `ec7ad214a`, `1df8bca8b`). Left: timed and full-screen captures of real agents to set
  the shipped manifest values in steps 2 to 4, and the OSC 9;4 capture that gates step 5 (**human**).
  [Capture checklist](../reviews/2026-12-06-m6-2-detection-status.md)
  - [x] ADR-0190 host mode for terminal agents. S1 added the manifest and probe (`fbbcfe265`, `fc8174295`).
    S2 launches a supported host (`1f1c29289`), S3 takes state and mail reports (`08b4fb3b6`) and S4
    delivers a wake through the host (`8e7d11519`). S5 supplies the fake host (`143c73908`). S6 enabled
    WrongStack (`2b8e573a5`) after 0.3.86. The compatibility matrix and Windows pipe fix landed in
    `e3443c3ec` and `518d3b967` (t-10471, t-10710).
- [x] **M6.3 A plain terminal shows its agent** (G3): M3.4
- [ ] **M6.4 A pushed event stream and a published API description** (G9, t-6713): keep polling at 200 ms until work on the local stream and machine-readable description starts with one ADR.
- [x] **M6.5 A manual written for agents** (G10, no protocol change): a command that prints how to drive and customize Agora, so an
  agent can write a theme, a layout or a plugin for its person
  - [x] `agora manual [TOPIC] [--json]`: `scripting`, `themes`, `layouts`, `keys`, `plugins`, `mesh`, `board`, `files`, `github` (`docs/manual/`); every
    command line, example and limit in it is checked against the product by tests
- [ ] **M6.6 Images in terminals** (G11, t-6720): measure first, then build opt-in sixel and iTerm2 images in the window with a memory cap.
- [x] **M6.7 Notifications outside the web window** (G13): the terminal client's sounds and the desktop app's own notifications.
  Both halves are done ([main-window.md](../ux/main-window.md#sounds-and-a-finished-mark-that-lasts-until-seen)):
  - the terminal client: the bell, a desktop notification through the terminal, the finished mark;
  - the desktop app: App notifications through Tauri's notification plugin, with a click that opens the agent.

  The desktop half rests on ADR-0048 Amendment A (Accepted 2026-11-26: the hub's page may call one command).

## M7. Accepted, not built (from the 2026-11-26 sweep of every Accepted ADR)

Items already in M2 and M3 are not repeated here.

- [x] **M7.1 A helper on another machine** (ADR-0057, ADR-0119 Accepted 2026-11-27): schema, target node, hub, asking node and
  window built. The physical Blackview-to-Mac run is recorded in M8.1.
  - [x] ADR-0119 Amendment A (K11): the asking node's recorded depth still counts after the hub loses its chain record.
- [x] **M7.2 Leases across a node restart** (ADR-0039): #1243, in 0.3.40
- [x] **M7.3 A node with a clock behind** (ADR-0085 Amendment A): keeps its request, accepts a certificate up to 24 h ahead, and
  `agora doctor` says the clock may be wrong.
  - [x] **Rejoin card** (**schema**): show in the window when the machine needs to join again (t-6183: `NodeSnapshot.cert_ends_at_ms`
    2479ac310, the hub 43aadc5e4, the window and TUI after it).
- [x] **M7.4 Where am I signed in** (ADR-0067 rung 5): the session list with revoke; the rung-4 banner (2026-12-01, `scripts/e2e-sessions.mjs`)
- [x] **M7.5 Pairing leftovers** (ADR-0065): the owner's devices trusted in the same step, the push notice, discovery over IPv6
  (**schema**): all three built 2026-12-02, Windows' IPv6 socket and index included (9586a7ba6). Approve on the hub remains the pairing
  flow (t-6774, 2026-12-13). A browser's sign-in by the owner's approval (ADR-0065 decision 6 = ADR-0067 Amendment A5.1,
  `docs/specs/pairing.md` section 16) is built too, 2026-12-15: the hub's path (01db8f3f5) and the sign-in screen with "Ask the owner to
  approve this browser" (b76ad0ca8). The owner can also trust the new device in the same press (A5.2, t-6758, a9c834801).
  The pairing decision is recorded in `a9cd676b7` (t-6774).
- [x] **M7.6 Prices and the panel** (ADR-0021, ADR-0056): periodic price-catalog fetch (off until `agora hub prices auto on`), owner
  overrides (`agora hub prices set|unset|show`), manifest `model_map`, `agora panel` and `agora web` opening the browser, an exclusive
  bind of the panel port. Plain `agora` opens the panel on a node-only machine when the browser is its chosen interface (done
  2026-11-30). The desktop app saves and retries its preferred tunnel port. ADR-0033's declared-provider lookup is done too
  (t-6184, 2026-12-11): a bare id is priced under the kind's provider.
- [ ] **M7.7 ACP authenticate** (ADR-0092 steps 2 and 3, **human** to verify): the states in the window; the registry update job.
  Done 2026-12-01 (t-591): the update job as a reviewed script (step 3) and `agent.sign_in_required` with the methods (step 2's slice);
  choosing a method in the window: decided 2026-12-01 (option A of [the plan](../design/acp-authenticate.md)) and built in t-606 (schema
  6e3339730, bridge 162b64091, a pending sign-in signed in at the owner's word 5ff01113a, a terminal sign-in method in a terminal of its
  own 20313b08f). Left: a check with real agents and real accounts (**human**)
- [x] **M7.8 Live update** (ADR-0019, ADR-0075; G4): the hub hands out signed node binaries after approval; stable and preview channels
  (M2.7 is the handoff). Built as t-601 (ADR-0019 Amendment A): the signed release manifest, the verify path,
  `agora hub releases`, `ReleaseList`, `ReleaseFetch`, `NodeUpdate` on the node, the swap and the supervisor's restart and put-back;
  `hub.releases.fetch = auto` keeps the release the hub's check found, installs nothing, and does not retry a failed keep within six
  hours (ADR-0019 Amendment C, t-6746, c0b6ac20d);
  t-645: the window (one machine, then the fleet, the hub's own machine last) and `update.auto`. Rehearsed green on Linux, macOS and
  Windows on 2026-12-02 (`scripts/e2e-node-update.mjs`, [review](../reviews/2026-12-02-node-update-rehearsal.md)); the first real
  update of each OS from a published release is in follow-ups.
- [ ] **M7.9 Install channels** (G7, t-6644):
  - [x] The release workflow marks a preview tag as a prerelease and keeps it out of Latest
    (t-10732 step 1, `c768de2c0`). The [install guide](../guides/install.md) covers opting in
    and returning to stable (step 5, `854af5c12`).
  - [x] a signature-checking install script: `install.sh` and `install.ps1` install the newest release, checked against its `.sha256`
    and the release key's `.sig` (92c534de3, 2026-11-27); `--desktop` / `-Desktop` install the desktop app the same way (95cb737b8,
    d3c0b3983, ADR-0048 Amendment G); CI installs the newest release with both and verifies it (463abbdfd)
  - [ ] publish the first preview release, on the maintainer's word, and see a machine on the preview channel take it; after that,
    previews on demand. None has been published so far, and no card holds this. Add the Homebrew tap with M4 once signed macOS builds are ready (t-6644, 2026-12-13).
  - [x] `bench.yml` started by hand builds the base too and fails on a regression over 10% (t-6745, c701b75a2)
- [x] **M7.10 Terminal repaint leftovers** (ADR-0100): origin mode and scroll region restored
- [ ] **M7.11 QUIC and the direct path** (ADR-0011, ADR-0023): **deferred** (2026-12-03). No card holds it:
  the WAN measurement comes first and stands in [follow-ups](follow-ups.md) ("The direct terminal path", t-6740); its number decides whether
  a card is made. Measured first (M3.8): through the hub relay a
  key's echo is back in 1.1 ms p95 on one machine and about 3.7 ms over a LAN, output drains at about 29 MB/s a pane, and the hub spends
  about 30 ms of CPU per MB it sends, all within ADR-0022; so neither a direct path nor QUIC buys a budget today. Reopens when a hub
  is used across a WAN with window and node together and that hairpin's measured echo passes 16 ms (follow-ups; the estimate
  `2 × RTT + ~1 ms` does beyond about 7 ms of round trip; `docs/design/performance.md`, "Through the hub relay")
- [x] **M7.12 A documentation site** (G14, Q15, t-6650): publish the static manual per release and point Help at the hub's version.
  The static build (`f085c72d8`) and release attachment (`d72907574`) produce `manual-<version>.zip`.
  Help opens the release page for the hub's version (`fce31cfdd`, t-10730). These changes landed after 0.3.86.
- [ ] **M7.13 Update installed coding agents from the window**
  ([ADR-0166](../adr/0166-self-update-installed-coding-agents.md), Accepted, t-5518). The node plans and runs its
  manifest-declared updater with the owner's signed approval, then reports the installed version. Built: the manifest's `[update]`
  (a487b0b2c), the plan and the signed run on the node (b226d84ad, bd76d4c1d), the updater's output live in the window (43fc16e14),
  Update from Settings → Agents (6e326d691), Update all agents on one machine or every machine (086679ac6, 796715e6b), and Amendment A:
  each kind says whether it updates itself and whether it can check (6d5fcf743, f65472903, t-6441). The machine page shows the installed
  version and the last update kept on the node (t-6651, b93995f02, ea1c2d552, c2e95c1ff). Left: the recorded runs on macOS and
  Windows (t-6789).
  The macOS run used stand-in programs (`0c14f76e5`). The window's version history after an update
  has a regression test (t-6651, `2acbcab20`).

- [ ] **M7.14 Reach Agora from anywhere, from the window** (ADR-0067 Amendment A, Accepted 2026-12-10 with schema; plan:
  `docs/reviews/2026-12-10-reach-from-anywhere-plan.md`, parent t-6754). Built: A1 one name list (c4d0ff557), A6 the window says why instead
  of failing at a way in (10300b2d1), A2 the owner's read-only reach place, `GET /api/reach` (64bfdaf3e, bdfdaa62a), A5.4 the QR code of
  the address (ffac1ec2b), A5.1 a new browser asks in and the owner approves with one press (01db8f3f5, b76ad0ca8), A5.2 allow and
  trust in one press (t-6758, a9c834801), A3 Tailscale on and off from the window (t-6760, e55a418f5).
  A3 includes the schema, node checks and signed hub relay (t-6760, `2ec5f5d20`, `7cd213980`, `ceae2855c`).
  A4: a proxy's public name on and off from the window, signed (t-15510, t-6761, `189d4870e`, `3cc6a8f2b`), with the lines for `cloudflared`
  to copy (t-15536). Left for a person: the A3 live check on a real tailnet on the Mac, and A4 with a real tunnel (t-6679, **human**).
  Each step gets a review before push, as recorded in the [decision log](decisions.md#decided-waiting-on-the-build).

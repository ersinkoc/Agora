# Decisions that wait on the maintainer

Date: 2026-12-03 (decided K1 to K23 the same day). One page of everything that waits on the maintainer today, gathered from the Proposed ADRs and amendments,
[follow-ups](follow-ups.md) and the [roadmap](roadmap.md). Each line says what it is, the options, our recommendation (agent-86 and
agent-113 unless it says otherwise) and what it unblocks. A decision is recorded where the item lives (the ADR's status, the follow-up
or roadmap line) and its line here is removed in the same commit.

## Proposed ADRs and amendments

Decided 2026-12-07 (to agent-191, the maintainer: "1 a kabul"): [ADR-0147](../adr/0147-an-idle-agent-is-told-when-messages-wait-for-it.md)
Amendment B (t-3966), option (a): the Team chat badge counts a post once (`MeshPost.post_id` 11, `AgentUnreadChanged.keys` 4,
`AgentSnapshot.unread_keys` 64, capability `mesh.unread_keys.v1`). t-3966 builds it in steps, schema first.

Waiting (2026-12-07):
- [ADR-0048 Amendment E proposal](../reviews/2026-12-07-adr-0048-amendment-e-proposal.md) (t-3979, agent-85): on Windows the
  shell's top bar is the window's title bar: no native caption, the page's top bar drags the window, and the page draws the minimize,
  maximize and close buttons (three window grants). It keeps Snap layouts, Alt+Space and Alt+F4. Linux keeps its native frame. Options:
  - yes, built in two steps (the frame and the drag area first, then the caption buttons);
  - no, and only tint the native title bar to the page's theme (the fallback in the proposal);
  - keep today's title bar.

  Recommendation: yes. On acceptance it is appended to ADR-0048.

Decided 2026-12-07 (to agent-191, the maintainer: "1-5 evet"): all five, as recommended: items 1 and 2 are the two schema
supplements under "Decided 2026-12-06" below (ADR-0086 Amendment E's and ADR-0117 S4's), and items 3 to 5 are these.
- [ADR-0048](../adr/0048-desktop-app-is-a-thin-tauri-shell.md) Amendment D (t-3844, agent-67): on macOS the title bar is drawn over
  the page, so the traffic lights sit beside the shell's icon bar, and the hub's page may drag its own window and zoom it from its
  top bar (`core:window:allow-start-dragging`, `core:window:allow-internal-toggle-maximize`, nothing else of the window plugin).
  Options: yes, or keep today's native title bar (a 32 px strip above the shell, light over a dark page when the page and macOS
  differ). Recommendation: yes. **Accepted (item 3);** t-3844 builds it.
- [ADR-0041](../adr/0041-signed-routed-commands.md) Amendment C (t-3854, agent-25): the machine says how typing is set there
  (asks each time, never asks, asks because a device is limited to projects, asks for everything because its policy cannot be read)
  in a new node event `NodeTyping` (Event body 129, said at start, restated on resync, said again on a change) kept by the hub as
  `NodeSnapshot.typing` (29), capability `node.typing.v1`; the owner's full window gets the reason too, a member who sees the machine
  the mode only. The window only shows it and never changes it or skips asking because of it. Options: yes; a `NodeOnline` field 13
  plus a change event (two places for one fact); or no row (the window keeps slice 1's words, which say what to run but not what the
  machine is set to). agora-ac read it and its three points are written in (0fb6ea3a9). Recommendation: yes. **Accepted
  (item 5);** its schema step lands after 0.3.59 and unblocks the Machines row of Amendment B's A2. Decision 5 as built (t-3922), decided by agora-ac under the standing approval: the window shows
  the row when `NodeSnapshot.typing` is present, not by the capability (the published list is full at 16, and the cap is kept). The
  hub clears the report at each new link until the node says it again.
- [ADR-0156](../adr/0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md) slice 3, t-3205 S11 (agent-193, D1
  of [the S11 plan](../reviews/2026-12-06-t3205-checkpoint-transfer-plan.md); agent-191 accepted D2 to D4): how the hub carries the
  leader's hand-on of a shared-board task to the target's machine, which checks the owner's grant itself. Options: (a) a new
  `TeamLeaderTransfer` in `TaskDispatch.leader_transfer` (9) and `TaskCheckpointProbe.leader_transfer` (4), capability
  `team.move_on_quota.target.v1`, no published field changing meaning
  ([the text](../reviews/2026-12-07-t3205-s11-schema-supplement.md), sha256
  cb004fb25464d1554be0e781f602e1256fc3b051171783f033e0072f139b76f0); (b) reuse `leader_give` with `replace_claim_revision`,
  whose published comments say "a give the leader made" and "an owner's request", so two published fields would change
  meaning. Recommendation: (a) (agent-191, agora-ac). **Accepted (a) (item 4),**
  as the text with sha256 28d34a05…; b3aaaa124 then added three threat-model lines from agora-ac's read, no schema change. S11a to S12
  are built after 0.3.59.

Decided 2026-12-06 (to agent-191, the maintainer: "hepsine evet"): every recommendation of the three items below, as recommended.
- Automatic hub takeover with three or more machines (ADR-0086 step 5, t-3558,
  [the plan](../reviews/2026-12-06-automatic-hub-takeover-plan.md)): (1) first one real standby is granted and one manual takeover and
  back runs on the real machines, and 2 to 6 are decided now so the schema is ready; (2) the standby's own owner key signs epoch n+1
  under an owner-signed auto-takeover grant; (3) the member list and order both majorities count are kept in the hub record; (4) a
  signed vote over UDP 7446 tagged with the group key, one per epoch; (5) Windows votes but is no candidate until ADR-0077 signing is
  live; (6) a hub that loses its majority stops serving until it is back (`hub.lease_lapsed`), off by default and switched on by an
  owner-signed setting. Written as [ADR-0086](../adr/0086-any-machine-can-be-the-hub-one-authoritative-hub-with-takeover.md)
  Amendment E (1b3fde209); its pure rules are built (37e6b550b, 8b6e3cd18). The SignPath settings (`SIGNPATH_API_TOKEN`,
  `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG`) are not set in the repository yet (checked
  2026-12-06); that stays with M2.12. **Accepted 2026-12-07 ("1-5 evet", item 1):**
  [its schema supplement](../reviews/2026-12-06-auto-takeover-schema-supplement.md) (sha256
  60ad11e5c7428a92e89eac39da5433d71ae61e7688b555198f8c93887f7478c9, revised 2026-12-07 after agora-ac's re-read and OK'd by it; its
  numbers re-checked free on main at 2342cd66c): `HubRecord` takeover_members 12, auto_takeover_until_ms 13, takeover_signature 14,
  takeover_hub_node_id 15; the new messages `TakeoverMember`, `TakeoverVoteRequest` (signed by the candidate) and `TakeoverVote`; the
  error code `hub.lease_lapsed`; and the capability `hub.auto_takeover.v1`. Recommendation: yes. The `.proto` step is built only after
  the real manual takeover and back (answer 1), and in a free schema slot.
- [ADR-0161](../adr/0161-an-agent-says-in-one-line-what-it-is-doing.md), option (a): the node keeps one line per agent from its
  structured stream and sends it on change, at most every 2 s, as an additive event and snapshot field, with its schema.
- ADR-0117 decision 6 (signed detection-rule updates), option A: the rule list follows ADR-0142 Amendment B (sshsig with the release
  key, namespace `agora-detection-rules`). Written as [ADR-0117](../adr/0117-screen-detection-confirms-idle-keeps-blocked-and-reads-anchored-regions.md)
  Amendment A (t-3591). Its step S4, the hub's offer of the list, is a schema step, **accepted 2026-12-07 ("1-5 evet", item 2)**
  ([the text](../reviews/2026-12-06-detection-rules-hub-offer-schema-supplement.md), sha256
  a90a1807a24f708c2f0ad15a63fec1f316fe434983ed2f3dc32dd3023fd51faa): `ReleaseEntry` detection_rules 10, detection_rules_sig 11, as
  agent_list 8/9; built by agent-188 (t-3857) in the Rust lane.

Waiting (2026-12-06), deferred by the maintainer ("şimdilik beklet bakalım"):
- Replication sends only the changed rows ([the text](../reviews/2026-12-06-replica-settings-delta-schema-supplement.md), sha256
  d629e509adf7f502a083e324f4943df3ed79185d743335a98baa41b8487aea2b, t-3448): `ReplicaTable` delta 10, deleted 11, base_digest 12 and
  `hub.replica.delta.v1`. Comes back after its store step (t-3461, the board kept by card, no schema) is built and measured,
  since that step alone takes a board change from 585 KB to a few KB.

Decided 2026-12-06 (to agent-191, "1 kabul"): [ADR-0124](../adr/0124-preserve-task-claims-across-holder-reattachment.md) Amendment B
(t-3451): a kept run's leases survive its node's restart, by the same evidence as its claims; no message changes.

Decided 2026-12-06 (to agent-191, "Evet, A"): [ADR-0156](../adr/0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md)
slice 3 step S6b, option (A): the additive schema `uint64 claim_revision` on `LocalTaskBoardRow` (11) and `TaskSnapshot` (17), set
while the card is claimed, so the owner's Take back names the claim the window saw (a race stays a refusal); option (B), retrying with
the current revision from the refusal, is not taken.
Decided 2026-12-06 (to agent-191, "ADR-0160 da senin dediğin gibi olsun"): [ADR-0160](../adr/0160-a-confined-agent-starts-without-forking-the-node.md)
option (c), a confined agent starts through the re-exec step `agora start-step`; option (a), the holder, is a separate later decision.
Decided 2026-12-06 (to agent-191, the maintainer: "önerileri onaylıyorum"): every recommendation listed, as recommended.
[ADR-0155](../adr/0155-project-leaders-roles-and-presets.md) slice 2 schema supplement (t-2128,
[the text](../reviews/2026-12-06-t2128-schema-supplement.md), sha256 d233fa6c20e379878a46ad429d8cf1c935fe5b09327f66b491b7485deef6aa8f);
the Office state-time supplement `AgentSnapshot.state_since_ms = 62` and `ApprovalSnapshot.requested_at_ms = 10`
([the text](../reviews/2026-12-06-office-state-time-schema-supplement.md), sha256 721d12d5b3353fd28da36cc579e0c1bce291830c6df066a298aa35b574d4f75a);
[ADR-0157](../adr/0157-a-persons-project-list-is-kept-on-the-hub.md) Amendment A (a machine's missing project folders);
[ADR-0159](../adr/0159-a-typed-terminal-may-hold-back-the-others.md) option (c), no node policy; the desktop decisions
([options](../reviews/2026-12-06-desktop-decisions.md)): zoom keys option (c) (the page handles them when no terminal has the keyboard,
a `page_zoom` command, an ADR-0048 amendment), the preview ticket closed as superseded by ADR-0048 Amendment B, macOS `open` and the
clipboard stay closed for confined agents; the 3D Office on a phone option (b) (Answer hands off to the phone's agent screen and dock);
a second machine's team joining a board that has one: option (a), keep refusing.

Decided 2026-12-04: ADR-0154 (pick an earlier session at start) accepted by the maintainer, option (a).
Decided 2026-12-04: ADR-0039 Amendment C (t-962, `LegacyTaskRetired` as `Event` 121) accepted by the maintainer.
Decided 2026-12-04 (to agent-113): ADR-0049 Amendment B addendum option (a) (t-945, `owner_redacted` 13/6, `Subscribe.scoped_shared_boards` 4)
and ADR-0151 option (a) accepted.
Decided 2026-12-04 (to agent-113): a file dropped on a terminal or a chat, option (a) ([the note](../design/file-drop.md)).
Decided 2026-12-05 (to agent-189): [ADR-0155](../adr/0155-project-leaders-roles-and-presets.md), option (a). The maintainer accepted
both implementation slices and their additive schema. Receiving machines opt in to assignments from other machines.
Decided 2026-12-05 (to agent-189): [ADR-0156](../adr/0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md)
accepted with all three slices and their additive schema, and the recommended answers to its open questions.
Decided 2026-12-05 (to agent-191): [ADR-0157](../adr/0157-a-persons-project-list-is-kept-on-the-hub.md), option (a) ("Evet, a"), and the
left list's flow as [proposed](../ux/sidebar-projects.md).
Decided 2026-12-05 (to agent-191, the maintainer: "adr lere önerdiğin her şeye katılıyorum"): every recommendation that was listed here, as
recommended. Accepted: ADR-0147 Amendment A (unread chip), ADR-0095 Amendment A (Give on node-local boards), ADR-0122 Amendments B
(Codex shared skills) and C (WrongStack shared MCP through one file), ADR-0039 Amendments D (keep fences when the run is unknown) and E
(owner recovers one damaged board), ADR-0086 Amendments C (CLI writers wait for the standby) and D (replica head), ADR-0069 Amendment B
(found outside PATH), ADR-0114 Amendment C (plugins P3, built after the current M8 work; a notice names no agent, a mute per plugin).
Also decided: ask WrongStack upstream for a `--skills-dir` flag (sent; upstream built it on their main for the next release, 2026-12-05, card t-2398); the desktop app says previews open in the
browser (option (a)); a dropped file's name keeps today's quoting (option (b)); Codex hooks ship with one review per machine.
Decided 2026-12-05 (to agent-191): ADR-0158, option (a), only an agent's own processes speak on its mesh socket ("evet"); the
`TeamChanged.full = 8` schema supplement of ADR-0155 slice 2a-2 ("evet onaylıyorum"); ADR-0039 Amendment E's read-only `STATUS`
action ("evet").
Decided 2026-12-05 (to agent-191, the maintainer: "evet aynen öyle kanka"): ADR-0050 Amendment B decision 2 stays as it is
(`SELF_GRANT_WRITE_OWNER = false`: Agora never changes a folder's ACL by itself). A `label_failed` refusal and `agora doctor` name
the fix, and a new explicit `agora confinement prepare-folder <path> [--undo]` fits a data-volume folder only when the person runs
it (card t-2858).
Decided 2026-12-06 (to agent-191, "evet"): a hub that replaced its copy of a team sends `TeamChanged` with `full = true` to windows,
only to those that set `Subscribe.team_restatements` (ADR-0155). ACP agents are not used for project work ("acp kullanmayalım").

Decided 2026-12-06 by agent-191 (decide-by-recommendation), words only: Team's "get the Agora guide at their next start" says that the
guide reaches agents from about a minute after sharing (a machine reads the shared list every 60 s; t-2983).

Nothing else waits. On 2026-12-03 the maintainer approved every recommendation K1 to K23 ("K1-K23 arsındaki her şeyi tek tek onaylıyorum"):
ADR-0052 A (option A after all: the file's id wins everywhere and Agora's file stays, chosen again by the maintainer once B was
seen to move every agent and the board), ADR-0148, ADR-0049 B, ADR-0125 A, ADR-0147, ADR-0150 (option A,
WrongStack first), ADR-0086 B, ADR-0028 A, ADR-0041 A, ADR-0050 C, ADR-0119 A, ADR-0142 B (release key; release plus hub). Each
ADR's status line says so. ADR-0146 stays deferred ("Ertele", 2026-12-02).

## Decided from follow-ups and the roadmap (2026-12-03, K13 to K21)

Recorded here until each is built or closed in its own line:

- **ADR-0152/A (2026-12-04): Preview element selection and reviewed agent feedback, web first.** The maintainer explicitly approved
  the opt-in development-app inspector. ADR-0153's concrete bridge/run-bound delivery schema was explicitly approved too (2026-12-04);
  the reserved protobuf tags are recorded there. The separate desktop-preview decision above remains open. Tool discovery and the
  app chooser landed in `f8b21eda8`.
- K14 audit retention: input rolled up into one row per terminal and minute, after ADR-0086 B's hash chain.
- K15 the scripts' hub token: `agora hub token rotate` and a line in the session list.
- K19 OS shutdown notices: yes, Linux first (logind delay lock); the Windows `shutdown /r` check stays a human item on hold.
- K20 plugins: P3 next (its amendment written first), M5.6 later.
- K21 kept as they are: the desktop preview in its pane; the hub record and default login for the owner's own devices only; board
  handoffs to members; agent names per person; one chrome and one icon set (M5.8); M6.4, M6.6, M7.9, M7.12 wait for their own start.
- K22 trust the maintainer's Firefox on macOS (`web-860de08800494221`) on WHITE and mac, after comparing its fingerprint, so they take
  the hub record.
- K23 a Codex run with the maintainer's login, to see hooks, the review dialog and `notify` (ADR-0118 decision 9).

## Needs a person, a real account or a real device (human)

- **Two clicks on a macOS notification** (t-395 F6, fixed in 1569472e4): in the desktop app rebuilt at main, with the app hidden, let
  an agent finish a turn, then click its notification once on the banner while it shows and once later in Notification Center. Both
  should bring the window forward on that agent. An ad hoc rebuild asks for the keychain once; allow it. Unblocks: the follow-up
  "A click on the desktop app's notification is still to be seen working on macOS".
- **M2.8 Claude Code's plan limits on Windows** (t-823, t-3552): on a Windows machine signed in to Claude Code with a subscription, start
  Claude Code from Agora, send one prompt, and check that the machine's card shows the five-hour and seven-day windows and that the
  person's own status line (if any) still shows under Claude Code's prompt (the reporter runs in Git Bash, or in PowerShell where
  there is none). Unblocks: ticking M2.8's Windows line.
- **M2.12 Code signing**: SignPath for Windows and an Apple Developer ID for macOS (accounts in the maintainer's name). Unblocks:
  M4.2 signed releases and installs with no warnings, the desktop app's notarization.
- **M6.2 detection captures** (ADR-0117 steps 2 to 5, [status](../reviews/2026-12-06-m6-2-detection-status.md)): with real Claude Code
  and Codex in Agora's own terminal, a timed capture of a turn with tool calls and of a permission dialog answered (for the
  `[detection]` values 300 and 800 ms), the transcript viewer and the model picker on screen (for hold rules), and whether either sends
  OSC 9;4 (for the progress region). Unblocks: the timing gate, hold rules and anchors in the shipped manifests, and step 5.
- **M1.2 Real agents**: fixture screens from dedicated accounts for the kinds still missing (WrongStack, Gemini CLI, OpenCode, ...) and
  one kanban dispatch with real Claude Code and Codex. Unblocks: M6.1, detection for those kinds.
- **M4.1** name, logo and domain; **M4.3** a native read of the Turkish locale (start with the 42 keys the English pass changed: `grep -n "t-935: changed" locales/tr/*.ftl`); **M4.4** first-run measured with people; **M4.5** a
  real Cloudflare Tunnel and a phone on mobile data; **M2.4** a two-person team run on the LAN; **M7.7** ACP sign-in with real agents;
  the catalog repositories and keys (M5.5, ADR-0114 step 4).

# Decisions that wait on the maintainer

Date: 2026-12-03 (decided K1 to K23 the same day). One page of everything that waits on the maintainer today, gathered from the Proposed ADRs and amendments,
[follow-ups](follow-ups.md) and the [roadmap](roadmap.md). Each line says what it is, the options, our recommendation (agent-86 and
agent-113 unless it says otherwise) and what it unblocks. A decision is recorded where the item lives (the ADR's status, the follow-up
or roadmap line) and its line here is removed in the same commit.

## Proposed ADRs and amendments

- **ADR-0155: a second machine's team joining a board that already has one** (t-2931 slice 3d-2, agent-188 and agora-ac). Today the
  hub refuses that join (fail closed: the machine keeps its board and team; [follow-up](follow-ups.md)). Options: (a) keep refusing;
  the owner clears that machine's roles, joins, and sets them again; (b) merge: the union of members at a version past both, refused
  on two leaders or one agent in both. Recommendation: (a) now, (b) when two-machine teams are common. Unblocks: shared teams for
  projects whose machines each had a one-machine team.
- **The 3D Office on a phone** (t-3145, agent-197, [the audit](../reviews/2026-12-06-office-phone-audit.md)). The phone layout
  (under 700 px) leaves the Office out by design; the phone answers requests from Home and its dock, and Team chat stands in for
  Traffic. Options: keep it out; (a) a read-only Office; (b) an Office whose Answer hands off to the phone's agent screen and dock;
  (c) the full request card in the Office, a second answer surface beside the dock (risky: T44, a review, a threat-model line).
  Recommendation: (b), or keep it out. Unblocks: the Office's "where" and "who works" on a phone.
- **[ADR-0159](../adr/0159-a-typed-terminal-may-hold-back-the-others.md): a terminal a person types in may hold back the node's
  other terminals** (t-3175, agent-188; the lead agent-191 chose an ADR). Only pausing the other terminals while a person types meets
  the echo budget with five floods running, and that stops programs that may be someone else's, in every window that shows them.
  Options: (a) pause the typing person's own other terminals; (b) throttle them to about half their rate (misses the budget); (c) no
  node policy, take the next step in the browser. Recommendation: (c). Unblocks: closing or redirecting the follow-up "Input behind
  other panes' output".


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
- **M2.12 Code signing**: SignPath for Windows and an Apple Developer ID for macOS (accounts in the maintainer's name). Unblocks:
  M4.2 signed releases and installs with no warnings, the desktop app's notarization.
- **M1.2 Real agents**: fixture screens from dedicated accounts for the kinds still missing (WrongStack, Gemini CLI, OpenCode, ...) and
  one kanban dispatch with real Claude Code and Codex. Unblocks: M6.1, detection for those kinds.
- **M4.1** name, logo and domain; **M4.3** a native read of the Turkish locale (start with the 42 keys the English pass changed: `grep -n "t-935: changed" locales/tr/*.ftl`); **M4.4** first-run measured with people; **M4.5** a
  real Cloudflare Tunnel and a phone on mobile data; **M2.4** a two-person team run on the LAN; **M7.7** ACP sign-in with real agents;
  the catalog repositories and keys (M5.5, ADR-0114 step 4).

# Decisions that wait on the maintainer

Date: 2026-12-03. One page of everything that waits on the maintainer today, gathered from the Proposed ADRs and amendments,
[follow-ups](follow-ups.md) and the [roadmap](roadmap.md). Each line says what it is, the options, our recommendation (agent-86 and
agent-113 unless it says otherwise) and what it unblocks. A decision is recorded where the item lives (the ADR's status, the follow-up
or roadmap line) and its line here is removed in the same commit.

## Proposed ADRs and amendments

- **ADR-0052 Amendment A** (t-940): one project id per folder. A node's own project is registered by its checkout id, but a folder
  chosen in the window takes `.agent-project.json`'s id, so a repository carrying that file (Agora's own does) is two projects and
  a member can start in neither. Options: A, the file wins everywhere (migration of grants, board, history); B, a registered project
  keeps its id; C, both ids stay and either grant works. Also: remove Agora's accidental `.agent-project.json`. Recommendation:
  **B, and remove the file**. Unblocks: members working in a repository that carries the file; one board per project.
- **ADR-0028 Amendment A**: a single (ONCE) approval signs the words the person read (`agora-approval-v2` binds the action and
  `sha256(detail)`, behind a node policy line). Options: accept, or leave single decisions as they are. Recommendation: **accept**.
  Unblocks: a hub that rewrites a card's words can no longer have a key it cannot reach (terminal client, CLI) approve something else.
- **ADR-0041 Amendment A**: the signed-commands gate follows the effect ("terminal input", which `agent.prompt` and `task.dispatch`
  also have), not the command name. Options: accept, or keep name matching (the recommended line and the doctor warning already cover
  it). Recommendation: **accept**. Unblocks: no unsigned command with a signed command's effect.
- **ADR-0049 Amendment B**: a member sees and works on the shared board of a project they hold on at least one machine (other machines'
  owners redacted; accept/return owner-only). Options: accept, or keep the board owner-only. Recommendation: **accept** (asked for by the
  maintainer's "professional Kanban"). Unblocks: team use of the board, ADR-0130's members' reads, "Board handoffs and members".
- **ADR-0050 Amendment C** (Windows confinement): `RESTRICTED` in place of the logon SID in a confined agent's restricting list.
  Options: accept, or keep today's token. Recommendation: **accept** (measured on WHITE: a confined agent can no longer end the node,
  the holder or explorer; PowerShell starts). Unblocks: T100, the Windows confinement follow-up, M2.3's Windows line.
- **ADR-0086 Amendment B** (hub takeover step 4): a standby authenticates with its node certificate plus an owner-signed standby grant
  (no new certificate usage); the audit hash chain is built first; step 4's RPO numbers. Options: accept, or a `hub-standby`
  certificate usage. Recommendation: **accept**. Unblocks: M3.9's continuous replication (step 4) and the audit retention decision below.
- **ADR-0119 Amendment A**: the asking node gives a floor for its helper's chain depth, the hub writes `max(record, floor)`. Options:
  accept, or leave the depth to the hub's in-memory record. Recommendation: **accept** (only narrows; an older node sends 0). Unblocks:
  decision 1's depth 3 holds across a hub restart.
- **ADR-0125 Amendment A**: node-local Review and subtasks for a one-machine project, and durable promotion to the shared board.
  Options: accept, or keep Review on the shared board only. Recommendation: **accept**. Unblocks: M3.2's last line.
- **ADR-0142 Amendment B** (M2.9): the first-party agent list is signed with the release key (A, or a dedicated key, B) and shipped in
  the release, also offered by the hub (A plus B; a URL fetch, C, is rejected). Recommendation: **release key; release plus hub**.
  Unblocks: M2.9's last step ("Add an agent" from the reviewed first-party list).
- **ADR-0147**: an idle agent is told, once per batch, that messages wait for it (a node-side read mark and a fixed notice). Options:
  accept, or agents keep polling `inbox`. Recommendation: **accept** (asked for by the maintainer). Unblocks: agents in worktrees
  answering their mesh without a person nudging them.
- **ADR-0148**: people create, edit, rank and archive tasks from the window; priority and labels; an agent can give a task back.
  Options: accept, or keep the board agent-driven. Recommendation: **accept** (asked for by the maintainer). Unblocks: a usable
  Kanban, and "No cap on a board's tasks" (archive).
- **ADR-0150** (GitHub #1263, step B of t-930): **Copy last reply** for a terminal agent, read by the node from the agent's own
  session file (a new command and answer, a manifest `[reply.file]` section). Options: accept, a plain-text transcript view instead,
  or rely on agents' own OSC 52 offers (step A, on main). Recommendation: **accept**, WrongStack first; the card is shown before
  copying. Unblocks: closing #1263 for the agents people use.
- Already answered, kept for reference: **ADR-0146** (GitHub review and comment receipts) was deferred by the maintainer on 2026-12-02
  ("Ertele").

## From follow-ups

- **A cut request can be approved unread**: a request whose detail was cut ("…") can be approved. Options: offer only ONCE on a cut
  request, keep head and tail, or allow only Deny. Recommendation: **only ONCE**, with the cut shown plainly. Unblocks: no standing
  grant from words the person could not read.
- **Audit retention**: routine audit rows are kept forever (about 2 MB a day on blackview, 75 % `TerminalInput`). Options: trim
  routine rows by age, or roll input up into one row per terminal and minute. Recommendation: **roll up**, after ADR-0086 B's hash
  chain. Unblocks: a bounded `hub.db`, export and standby copy.
- **The scripts' hub token cannot be rotated and is not listed**. Options: `agora hub token rotate` and a line in the session list,
  or leave it. Recommendation: **build both** (small). Unblocks: a leaked script token can be ended.
- **The hub takes any number of connections at once**. Options: a per-address cap on connections still opening, a global cap, the
  owner's loopback and signed-in addresses exempt; or leave it. Recommendation: **build it**. Unblocks: a flood cannot hold the hub off.
- **Desktop preview in the system browser needs a ticket the browser can redeem without a command line**. Options: keep the preview
  in its pane in the desktop app (today), or design a ticket the system browser redeems with nothing on a command line. Recommendation:
  **keep it in the pane** until someone asks. Unblocks: "Open in a new tab" in the desktop app.
- **Co-owners and the hub record**: only the owner's own devices sign a hub record and read the default login. Options: let co-owners
  (an ADR changing the machines' owner mark), or keep it to the owner. Recommendation: **keep it to the owner** for now. Unblocks: a
  co-owner taking over a hub.
- **The account list has the owner-check shape the default login had**. Options: the node checks the owner mark for `AgentAccounts`
  too, or leave it (labels and statuses only). Recommendation: **check it**, as the default login. Unblocks: one rule for both.
- **No cap on a board's tasks**. Options: a cap, archiving (ADR-0148), or the terminal client saying it shows only part.
  Recommendation: **archiving with ADR-0148**, and the terminal client says when it shows part. Unblocks: long-running boards.
- **Late and node-local approvals in Activity**: how to attribute a signed decision that arrives after its command timed out, or one
  made on the node. Recommendation: show them as the signer device's, marked "late" or "on the machine". Unblocks: their Activity rows.
- **Board handoffs and members**: members get handoffs and messages whose ends are theirs. Options: keep, or narrow (the summary is
  board task text). Recommendation: **keep**. Unblocks: nothing waits; a narrowing would remove it.
- **Agent names beyond the person's windows**: show a name given in the window to the terminal client and other agents. Options:
  the hub keeps names as data it reads, or leave names per person (ADR-0140). Recommendation: **leave it**.
- **OS shutdown notices**: a logind delay lock on Linux (D-Bus) and a macOS power-off notice, so the node writes its state first.
  Recommendation: **yes, Linux first**. Unblocks: a clean state at power-off. The Windows `shutdown /r` check is a separate **human**
  item (on hold until the maintainer says go).

## From the roadmap

- **M5.8 Chrome per layout block, and more than one icon set** (ADR-0113 follow-ups): fonts and pane frames that cascade down the
  layout tree, and a second icon set. Options: a theme format change, or keep chrome global and one icon set. Recommendation: **keep**
  until a theme author asks. Unblocks: per-block styling in themes.
- **M5.4 P3–P5** (plugins: a status-line segment and notifications, link handlers, read-only window events) and **M5.6** (an
  unreviewed sandboxed catalog tier; members installing for themselves): each needs an amendment. Recommendation: **P3 next**, M5.6
  later. Unblocks: the plugin capabilities.
- **M6.4** (a pushed event stream and a published API description), **M6.6** (images in terminals), **M7.9** (install channels:
  Homebrew, a preview channel), **M7.12** (a documentation site): each is the maintainer's to start. Recommendation: M7.9 and M7.12
  once the name (M4.1) is chosen.

## Needs a person, a real account or a real device (human)

- **A Codex run with your login** (ADR-0118 decision 9): a few tokens, to see hook events, the review dialog and `notify` (what was
  seen without a login: [the note](../reviews/2026-12-03-codex-hooks-linux.md)). Yes or no. Unblocks: Codex's hooks (M6.2).
- **M2.12 Code signing**: SignPath for Windows and an Apple Developer ID for macOS (accounts in the maintainer's name). Unblocks:
  M4.2 signed releases and installs with no warnings, the desktop app's notarization.
- **M1.2 Real agents**: fixture screens from dedicated accounts for the kinds still missing (WrongStack, Gemini CLI, OpenCode, ...) and
  one kanban dispatch with real Claude Code and Codex. Unblocks: M6.1, detection for those kinds.
- **M4.1** name, logo and domain; **M4.3** a native read of the Turkish locale (start with the 42 keys the English pass changed: `grep -n "t-935: changed" locales/tr/*.ftl`); **M4.4** first-run measured with people; **M4.5** a
  real Cloudflare Tunnel and a phone on mobile data; **M2.4** a two-person team run on the LAN; **M7.7** ACP sign-in with real agents;
  the catalog repositories and keys (M5.5, ADR-0114 step 4).

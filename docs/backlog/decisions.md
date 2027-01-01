# Decisions that wait on the maintainer

Updated 2026-12-31. One page of everything that waits on the maintainer today, gathered from the ADRs and their
amendments, [follow-ups](follow-ups.md) and the [roadmap](roadmap.md). Each line says what it is, what it blocks, the options and our
recommendation (agent-197 and agent-191 unless it says otherwise). A decision is recorded where the item lives (the ADR's status, the
follow-up or roadmap line) and its line here is removed in the same commit.

The three proposals listed here on 2026-12-09 — ADR-0146, ADR-0163 and ADR-0019 Amendment C — were Accepted the same day (the maintainer: "tüm bu adr teklifleri onaylıyorum tek tek onaylıyorum"). ADR-0165, written later for t-5514, is not part of this set and is still Proposed. The decisions taken
from 2026-12-03 to 2026-12-07 (K1 to K23, D1 to D14, "1-5 evet", "1 a kabul", "Amendment E evet") were listed on this page until
fc1a06026; each is written in its ADR or item since, and the page's history keeps the list. Decided since then and built: ADR-0048
Amendment F (0db734784) and the typing chip's move (t-4403). On 2026-12-08 the maintainer accepted ADR-0100 Amendment A option (b)
and the macOS shutdown decision. On 2026-12-19 the maintainer accepted ADR-0194 as proposed (previews inside the desktop app, loopback mirrors; "önerilerine evet", about 10:30, relayed by agent-224; its open questions 1 to 3 answered yes). On 2026-12-19 the maintainer approved the web window's first-load budget at 776,000 bytes gzip and the session's at 987,000 ("web bütçesine onayımı aldın say, evet onaylıyorum"), built in the same commit and recorded in [performance.md](../design/performance.md#the-web-bundles-size-t-6516-2026-12-12). The [macOS measurements and shutdown ordering fix](../design/macos-shutdown-notice.md)
(t-4623 and t-4639) confirmed that the tested checkpoint works without a GUI hook. On 2026-12-20 (about 22:15, "evet", relayed by agent-224) the maintainer accepted
[ADR-0024 Amendment D](../adr/0024-simplicity-and-visual-quality.md) and its ADR-0113 amendment (Nightfall, t-12053), recorded in both ADRs. On 2026-12-19 the maintainer also took option B of
[ADR-0022 Amendment C](../adr/0022-performance-budgets.md#amendment-c-the-entry-packages-level-reaches-the-whole-program-linux-0387-is-over-again)
("önerilerine evet"): the entry package stays at `s` and the Linux binary limit is 42,000,000 bytes, recorded in the ADR and
[performance.md](../design/performance.md) in the same commit; code cuts stay a card (t-10993).
On 2026-12-19 the maintainer approved [ADR-0167 Amendment C](../adr/0167-opt-in-mesh-standby-for-agents.md#amendment-c-accepted-2026-12-19-a-terminal-the-person-closed-stays-closed)
("onaylıyorum", about 16:25, relayed by agent-224): a plain shell's end and a run that ends within 10 s of the person's input are never
resumed for mail, and a closed agent kept for mail says so beside Remove; built in the same commit (t-11462).
ADR-0139 Amendment A (accepted 2026-12-19, "ADR-0139 evet") was measured first as he chose: the wait for room is 16 to 17 % of a key's
out → back, so its change is not built ([ADR-0139](../adr/0139-a-windows-terminal-output-is-paced-by-what-it-has-read.md), c73066b49).
Closed 2026-12-09 ("18: kapat"): the macOS keychain prompt
after a desktop update (option (d); the window kept its device key across 0.3.61 → 0.3.62, t-4589, 912a40f4e; the full item is in
this page's history at 3284eebb2).

## Waiting for an answer

- [ADR-0118 Amendment F](../adr/0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md) (t-16181). When a person begins or
  opens another conversation in a Codex agent's terminal, Agora does not follow it: the agent no longer waits for messages at the end of a
  turn, and starting it again opens the old conversation. We recommend yes to following it, as for Claude Code. Two things are asked: the
  amendment, and first a capture with a Codex login (event names and yes or no only). The price: Codex asks the person once more on each
  machine to review Agora's hooks. No schema.
- [ADR-0206](../adr/0206-which-board-can-read-a-task.md) (t-13517, t-16645). For a project that is on one machine, the window lists its
  agents' tasks but cannot show their descriptions: only that machine has them. May the window read, and only read, a task's description
  from the machine that keeps it? We recommend yes (option C alone, revised 2026-12-28). No schema change; one new capability name. Only
  the hub's owner is shown such tasks, and that stays. The words from him: "görev ayrıntısı evet". Until then the window says where the
  description is kept.
- [ADR-0214](../adr/0214-a-person-stops-what-an-agent-left-running.md) (t-12751). The window counts the programs an agent left running but
  cannot say which, nor end one. We recommend a list from which the owner stops the ones they tick, on Linux and Windows (a Mac cannot
  tell). The alternatives are one button for all of them, or leaving it as it is. Schema: two requests and two answers.
- [ADR-0215](../adr/0215-the-window-names-an-older-agent-description.md) (t-15526). A machine can still use an older description of a coding
  tool that somebody once changed, and the window does not say so. We recommend a sentence in Settings → Agents and one button that goes
  back to the built-in one. The smaller alternative is the sentence alone. Schema: one field, one signed request and one answer.
- [ADR-0032](../adr/0032-ssh-machines-reverse-tunnel.md) (t-15935). When a hub stops while it is still connecting to a machine over an
  `ssh` connection the person shares between sessions, it waits a second, ends that attempt, and may leave its port forwarding on the
  shared connection; the same when the attempt has lasted over 3 seconds. We recommend that it also asks the shared connection to drop
  this one forwarding, which can make a stop about two seconds longer. The alternative is the sentence in the ADR as it stands. No schema.
- [ADR-0216](../adr/0216-what-a-person-is-not-told-for-want-of-a-field.md) (t-17738). May Agora say five things it knows and does not tell today:
  that a card is open again because its agent is no longer running, that an agent's last state was saved too late, why a flow waits, what
  kind of step a card stands at, and that messages from people to an agent were deleted unread? We recommend yes to all five, the first
  one also on the card itself. Nothing changes about who may do what. Schema: five fields, one small list of causes and two words.
- [ADR-0200 Amendment B](../adr/0200-needs-you-answers-a-terminal-agents-question-in-place.md#amendment-b-several-questions-letting-go-from-the-card-and-the-key-that-lets-go-t-17935)
  (t-17935). Answering an agent's question in Needs you was accepted on 2026-12-21, but the fields named then cannot carry the answers to
  several questions at once, and the agent's own menu stays hidden while the card waits. With a yes each question gets its own answer, a
  button on the card moves the question to the terminal, and so does the first key typed there, which does not reach the agent (Ctrl+C and
  Esc do). We recommend yes. Schema: an answer for each question in place of the two fields accepted then, and one unsigned
  command that decides nothing.
- [ADR-0086 Amendment G](../adr/0086-any-machine-can-be-the-hub-one-authoritative-hub-with-takeover.md#amendment-g-after-a-takeover-the-boards-catch-up-from-the-log)
  (t-15693). When a standby hub takes over, its boards can be up to about 5 seconds behind its own log, so a second agent can claim a card
  that another one already has. May the new hub fill its boards from its log before it takes a connection, and tell the owner what it could
  not get back? We recommend yes. Flows on such a board still wait for their owner to start them
  again, and where the owner sees the result is to be settled before the build. No schema. The words for a yes: "devir evet".
- [ADR-0169 Amendment L](../adr/0169-flows-how-a-projects-work-moves.md) (t-15822). When a shared flow is stopped or reaches its end date and
  is started again, a card that was already reported pauses at its check, each time, and the person moves it by hand. May the machine keep
  aside whom it gave a card to, so that starting the same flow again goes on with its cards? We recommend yes. A stopped flow still gives and
  checks nothing, and only the owner's new signature brings the records back. No schema.
- [ADR-0060 Amendment F](../adr/0060-agent-session-ledger-and-resume.md) (t-18203). When only an agent's program crashes, Agora starts it
  again in the same conversation, but nobody tells it to go on, and its card stays claimed. May the machine send it the one sentence
  "continue", as it does after a restart of the machine? We recommend yes, only for an agent that was at work, at most once in ten
  minutes, and never where the machine's owner has not allowed it. No schema.
- [ADR-0019 Amendment F](../adr/0019-updates-and-version-skew.md) and [ADR-0048 Amendment K](../adr/0048-desktop-app-is-a-thin-tauri-shell.md)
  (t-601), one question in two halves. After an update macOS can keep a Mac off the local network until a person allows it again, and the
  window then often shows only "Offline". With a yes to the first half a window opened later gives the likely reason too; with a yes to the
  second the desktop app on that very Mac says it for certain. The amendments propose both. Schema: one field for the first half, none for
  the second.
- [ADR-0114 Amendment F](../adr/0114-community-plugins-run-sandboxed-and-ask-for-what-they-see.md) (t-6685). Should a plugin be told that
  something changed in the window (its agents, the theme, its own pane), besides reading it as it can today? We recommend no for now: nobody
  has asked for it. A yes would give three small hints without any text in them. No schema.
- [ADR-0131 Amendment B](../adr/0131-an-idle-agent-can-ask-for-the-next-task.md) (t-17900). An agent asks for its next task, the answer is lost on
  the way, and meanwhile the task goes to another agent. When the first one asks again, it is still told that the task is its own, so two
  agents do the same work. May the hub answer such a repeated question anew? We recommend yes. No schema.
- [ADR-0039 Amendment G](../adr/0039-shared-project-board.md) (t-18384). Today one card that the hub cannot read closes a project's whole
  board at the hub's next start. May the hub (a) refuse to store a card it could not read back, and (b) at a start set such a card aside,
  unchanged, open the rest, and take the card back once a release can read it? We recommend both; (a) alone is the smaller step. Until a
  notice in the window is decided, only the log and `agora doctor` say why such a card gives no answer. No schema.
- [ADR-0199 Amendment C](../adr/0199-pasting-images-to-agents-chat-prompts-and-terminal-panes.md), decision 4 (t-17596). The amendment is
  accepted, and pictures a person sends show in every window. A picture an agent gives by itself, such as a screenshot from one of its
  steps, still shows nowhere, because the protocol between Agora and its adapters has no place for it. May that protocol get one? We
  recommend yes: only bytes the agent hands over, within the limits already accepted, and a path or an address it writes is never opened.
  No change under `schema/`. Which agents really hand over pictures is not known yet.
- An imported hub and the first start (t-14359). A person who imports a hub's data into the usual folder before any set-up, and then runs
  `agora`, is told how to start that hub by hand. Should `agora` offer to set it up there, with the answer no as the default? We have no
  strong recommendation: it happens seldom, and the instructions are there since t-14349. A yes needs proof that this very import put
  the data there, and it would only write this machine's settings, never the data, the keys or who is trusted. No schema.

Schema means an additive protocol step that the maintainer approves before it is built (AGENTS.md).

For t-6658 the name and domain are settled. The logo and trademark checks still need evidence (see [Q1](../open-questions.md)).

### Seventh round (2026-12-13): the decisions the plan-1212 sweep found

The [decision log below](#decided-waiting-on-the-build) records item 39 (t-6677, option c) and item 46 (ADR-0177, options a and c)
on 2026-12-13, and item 47 (ADR-0160 Amendment A) on 2026-12-16. The full questions and alternatives are in `a2faebe9a`.
The plugin tier (t-6695) remains deferred, node-side plugin automations (t-6686) follow P5, and t-6719 needs its GitHub check first.
The earlier list associated t-6685 with Amendment E. ADR-0114 now uses that letter for hub link grants (t-6676).

## Decided, waiting on the build

### 2026-12-29 · What goes into 0.3.112

The maintainer chose these in the project leader's dialog about 21:13, each as recommended (relayed by agent-305), and 0.3.112 goes out
when all of them are done. "bence daha çok şey eklemek lazım" began it. The maintainer was then told that some of them add
to the shared message format, that viewers see the pictures and how long they are kept, that returned work goes back twice at most and that
a flow carries up to 16 cards, and made no objection.

- [ADR-0125 Amendment E](../adr/0125-review-a-task-before-accepting-it.md), both halves: a person may write why they return work, and the
  ready flows send returned work to its developer again, at most twice. Schema.
- [ADR-0140 Amendment A](../adr/0140-agent-names-are-kept-the-same-on-a-persons-devices.md): an agent's character follows the person to their
  other devices. A second settings key and a schema comment.
- [ADR-0155 Amendment C](../adr/0155-project-leaders-roles-and-presets.md): an open window learns which task a card reviews. Schema: one field.
- [ADR-0163 Amendment C](../adr/0163-board-cards-move-by-dragging-and-the-board-has-six-columns.md) in the form C2: "Set aside by the flow",
  the cards stay where they are; and one piece of work asks once in Review.
- [ADR-0169](../adr/0169-flows-how-a-projects-work-moves.md) Amendments F, G, H, I and K.
- [ADR-0199 Amendment C](../adr/0199-pasting-images-to-agents-chat-prompts-and-terminal-panes.md): the pictures of a conversation in every
  window that may read it. Schema.
- Drawings: the pane's head in one row (t-16001), the Office's floor, and the short list of machines on a phone (t-16340).

### 2026-12-28 · The new look, the shape and the agent list as a tree (ADR-0024 Amendment E, t-15602, t-15766, t-15767)

The maintainer answered "üçü de evet" (relayed by agent-305, 28 December, 14:20), to the three sets of drawings as they are.
[ADR-0024 Amendment E](../adr/0024-simplicity-and-visual-quality.md#amendment-e-2026-12-26-t-15602-everything-has-a-name) is Accepted.
The slices come in the order the project leader gives them and in one release, after 0.3.108. What an approval says, its order, its place
and its presses stay as they are. Not part of the answer, and still open: the conversation's head (t-16001, slices 3 and 4) and moving the
phone's frame colour (t-15766, slice 7).

### 2026-12-25 · Everything that waited, 31 answers

The maintainer answered every row in dialogs on 25 December, each as recommended (in agent-305's window). The build state is in each record
and in [follow-ups](follow-ups.md); a row that stays as it is needs nothing.

| Row | Decision | Record |
|---|---|---|
| 1 | A silent terminal agent names the tool it waits for. | ADR-0161 B, t-15492 |
| 2 | A new task whose answer was lost is made once. | ADR-0208, t-15491 |
| 3 | Agents go on through a stall of more than 10 s. | ADR-0202 decisions 1 and 2 |
| 4 | Paste an image in the Linux desktop app: images only, no text. | ADR-0204, t-13191 |
| 5 | A WrongStack chat agent can start from an earlier conversation. | ADR-0154 A, t-15493 |
| 6 | Fewer notices of waiting work in a shared folder. | ADR-0173 B, t-15496 |
| 7 | An image that reached its chat agent is removed and frees its room. | ADR-0199, t-11700 |
| 8 | No search box where nothing is left to search. | t-13964 |
| 9 | An idle agent's row says why its messages wait; schema. | t-14604 |
| 10 | A restart names the agents that will stop; schema. | ADR-0202 decision 3 |
| 11 | What was read is shared by a person's own devices, kept at the hub; schema. | t-13484 |
| 12 | An ended job says why it did not finish, a running one what it uses; schema. | t-13310, t-12005 |
| 13 | A turn started by a message is shown for every agent; schema. | ADR-0190 E, t-10517 |
| 14 | The window says whether a standby could take over; schema. | t-13685 |
| 15 | Two error codes: a full inbox, a full disk; schema. | t-14036 |
| 16 | The confinement label says what the machine really closes; schema. | t-10728 |
| 17 | An agent's browser shows at once in a new window; schema. | ADR-0196, t-11594 |
| 18 | A relay of the owner's own is named from the window; schema. | ADR-0067 B, t-6761 |
| 19 | Standbys learn each other's addresses; schema. | ADR-0086 E, t-3558 |
| 20 | A flow's note and its check's output apart, and two comments; schema. | t-13522, t-11594, t-12073 |
| 21 | A second copy of the list of running agents. | ADR-0079 A |
| 22 | Agents stopped on a full disk wait for Resume. | ADR-0060 D, t-15507 |
| 23 | Stop works after a reboot; the check of the program's name goes. | ADR-0060 E, t-15508 |
| 24 | A takeover by hand asks whether it is for good. | ADR-0086 F |
| 25 | A sign-in that looks ended is refused, and deleted only later. | F518959 |
| 26 | Terminal modes are looked at ten times a second, the idle cost measured first. | ADR-0201, t-15495 |
| 27 | The review card of work that was sent back counts as done. | t-6675 |
| 28 | A late review report asks for no second yes. | t-6675 |
| 29 | No takeover from a hub that hangs: stays as it is. | t-6793 |
| 30 | The first start after an update still reads the whole log: stays as it is. | t-14091 |
| 31 | No limit on a window's bytes over time until it is measured: stays as it is. | t-11788 |

The same day also:

- [ADR-0212](../adr/0212-a-machine-that-joins-another-agora-starts-a-clean-record.md), with one more answer: the team (ids and roles) and the
  flows in force go to the new Agora; ended flows stay behind.
- [ADR-0210](../adr/0210-pause-all-agents-before-a-restart.md): a second signed text for taking a pause back, and at most eight pauses at once.
- A second keeper beside the old one after an update (ADR-0079), a guard that ends its own cut SSH session on the far machine (ADR-0032), and
  a field that says why an SSH machine is offline; schema.
- Whatever a person would have to do to change over to a new version is done by Agora itself.

ADR-0204 is built narrower than accepted: only Alt+V lets the page have an image, not every click or key.

[ADR-0167 Amendment D](../adr/0167-opt-in-mesh-standby-for-agents.md) (an equal hears that messages wait) was accepted on 24 December.

### 2026-12-22 · Confinement on Linux: jobs, sockets and a test machine (t-12772, t-12813, t-12834)

The maintainer answered "her şey evet" to the list of open decisions (22 December, about 10:49, relayed by blackview/agent-305):

- [ADR-0197 Amendment A](../adr/0197-agora-runs-agents-heavy-jobs-and-shows-what-each-agent-uses.md) is Accepted as recommended: a confined agent's job on Linux
  gets a scope the node makes. No schema change.
- [ADR-0083 Amendment B](../adr/0083-a-confined-agent-reaches-only-the-unix-sockets-it-is-given.md) is Accepted as recommended: option (c), with the build of
  part 1 (the kernel's own right, Linux 7.1). Schema approved: the one new field from the node that lets the window say what a machine
  cannot hold, and nothing else.
  Part 1 is built (t-12834).
- A temporary virtual machine on gmktec to test part 1: 861 MB to download, at most 10 GB of disk and 4 GB of memory, deleted after the
  test, with no change that stays on the machine. Done and deleted the same day.

Built by gmktec-ubuntu/agent-69; the field goes to agent-305 as a schema diff before anything stands on it.

### 2026-12-20 · A theme may suggest a card look (ADR-0113 amendment, t-11470 step 5)

The maintainer answered "önerilerine evet" (relayed by agent-224, 20 December): option (b) of `docs/ux/agent-cards.md` section 6. Theme
format 2 gains an optional `card` block of words from the card designs' closed lists (no lines, no CSS), applied only when a person
picks "Follow the theme". No schema change. Built by agent-272 in three steps; agent-249 reads the format step.

### 2026-12-20 · A chat message of images with no words (ADR-0199 Amendment B, schema)

The maintainer answered "1 evet" (relayed by agent-224, 20 December, about 18:45).
[ADR-0199 Amendment B](../adr/0199-pasting-images-to-agents-chat-prompts-and-terminal-panes.md#amendment-b-a-chat-message-of-images-with-no-words-accepted-2026-12-20) is Accepted as
proposed, schema included: the node capability `chat.images_only.v1` and the widened meaning of `AgentPrompt.text` and a person's
`ChatEntry.text` under it, no new field; an older window or TUI shows such a message as an empty one until it is updated. Built by
agent-272 in three steps (protocol, node, window and TUI); reader agent-249.

### 2026-12-20 · The Windows confined start's two link frames (ADR-0160 Amendment D, t-11636)

The maintainer answered "evet" (relayed by agent-224, 20 December, about 13:15).
[ADR-0160 Amendment D](../adr/0160-a-confined-agent-starts-without-forking-the-node.md) is Accepted: link version 8 with `StartKept`
(21) and `SpawnedKept` (78), every handle pushed by the sender into the receiver (the token node to holder), `Keep` reused, new
fixtures only. Slice 2 is built after slice 1 lands. Built by WHITE/agent-134; reader agent-249.

### 2026-12-20 · A confined Windows agent survives its node's restart (ADR-0160 Amendment C, t-11636)

The maintainer answered "ikisine de evet" (relayed by agent-224, 20 December, about 03:55).
[ADR-0160 Amendment C](../adr/0160-a-confined-agent-starts-without-forking-the-node.md) is Accepted as recommended, option (c):
- the node makes the grants and a restricted token from the holder's own token;
- the holder makes the job (random name, must be new) and starts the agent born in it, suspended;
- the node checks the process before the holder resumes it;
- the ledger and hook-grant records name the holder.

Step 0 comes first: one confined console program runs from the holder path on WHITE. Nothing else is built before it passes. Then the
build goes behind `AGORA_WINDOWS_CONFINEMENT=1` until Windows confinement is switched on. Built by WHITE/agent-134; reader agent-249.

### 2026-12-20 · Images dropped on the desktop window (ADR-0048 Amendment J, t-11721)

The maintainer answered "ikisine de evet" (relayed by agent-224, about 03:15). [ADR-0048 Amendment J](../adr/0048-desktop-app-is-a-thin-tauri-shell.md#amendment-j-accepted-2026-12-20-t-11721--images-dropped-on-the-desktop-window)
is Accepted as drafted. The current hub page may claim up to six files from the latest native drop, within ten seconds. The shell
passes only signature-checked PNG, JPEG, GIF, or WebP bytes up to 8 MiB per file. Local panes still paste paths.

### 2026-12-20 · Pasting images to agents (ADR-0199, t-11671)

The maintainer answered "1 evet, 2 evet, 3 yeterli, 4 alt+v ile girişi var normalde paste olarak" (relayed by agent-224).
[ADR-0199](../adr/0199-pasting-images-to-agents-chat-prompts-and-terminal-panes.md) is Accepted: terminals by a node-written paste file and the typed
path, the chat composer by ACP image content, on one upload (`agent.attach`); the schema is approved. Build: schema step, then node, then window.

### 2026-12-19 · A wake's answer reaches the sender and the window (ADR-0190 Amendment B, t-11064)

The maintainer answered "1 ve 2 için evet" (relayed by agent-224, 19 December, about 12:50).
[ADR-0190 Amendment B](../adr/0190-a-host-protocol-for-terminal-agents.md#amendment-b-a-wakes-answer-reaches-the-sender-and-the-window-t-11064)
is Accepted with every recommendation, schema included: W0 (`[host] features_path` and the exact `standby` word), W2
(`UnreadWakeOutcome`, `AgentUnreadChanged.wake_outcome = 6`, `AgentSnapshot.unread_wake_outcome = 69`, `mesh.unread_wake_outcome.v1`),
S1 (one `delivery_outcome` notice per sender, `mesh.wake_notice.v1`) and identity option (b) (the host reads its `you: true` row from
`workspace_status`). Build order: the no-schema audit line (drafted by agent-289), the schema step, node, hub, window; reader agent-249.

### 2026-12-19 · Agora runs agents' heavy jobs and shows what each agent uses (ADR-0197, t-11153)

The maintainer answered "önerilerine evet" (relayed by agent-224, 19 December, about 13:00). [ADR-0197](../adr/0197-agora-runs-agents-heavy-jobs-and-shows-what-each-agent-uses.md)
is Accepted with option A, built in its section 5's order: the per-agent measurement (Linux cgroup, Windows job object, macOS cached
tree; on top of t-11228's `process_tree` fix), then the read-only `machine_load` tool, then the job runner, then the AGENTS.md rule.
Default slots and reserves as proposed; a finished job wakes an idle agent under the owner's wake setting; the owner may cancel any
agent's job. Schema approved: `AgentUsage`, `JobChanged`, `JobCancel`, `JobTailRead`, `agent.usage.v1`, `job.v1`, the error codes.
Built by agent-42, schema step first; reader agent-249; the window part on S2's kit in Machines with agent-272.

### 2026-12-19 · A link or a browser-open from a remote terminal opens where the person is (ADR-0196, t-11156)

The maintainer answered "1 ve 2 için evet" (relayed by agent-224, 19 December, about 12:50), the schema included.
[ADR-0196](../adr/0196-a-link-from-a-remote-terminal-opens-where-the-person-is.md) is Accepted as recommended:
- (A1) a loopback link clicked in a machine's terminal opens through Preview on that machine, the browser's entry with a strict `to`
  path;
- (B1) a program's `BROWSER`, `xdg-open` or `open` on a node goes to `agora open-url`, offered on the agent's pane and never opened by
  itself, the full address kept on the node;
- sign-in steps 1 and 2 (codes first, then finishing by the pasted address); the desktop app's catcher is its own later decision;
- `links.open_in = window` by default, and the macOS `open` shim installed;
- (D1 to D3) a browser in an agent's tree shown with Close, View through Preview where it has a DevTools port (after the measurement);
  D4 and D5 not now.

Schema: `OpenUrlOffered`, `OpenUrlTake`/`OpenUrlTaken`, `open_url.v1`, `BrowserSeen`, `BrowserGone`, `BrowserClose`. Built by
agent-58: the schema step first, then the node, the hub, the window, then D2 and D3. agent-249 reads every step and agent-14 the
preview and desktop parts, against the build notes in the ADR's Decision part.

### 2026-12-19 · Several flows per project (ADR-0169 Amendment D, t-11088)

The maintainer answered "up to 8 flows, good idea; they must not take the same card, tasks are single; schemas yes" (relayed by
agent-224, 19 December, about 12:05).
[ADR-0169 Amendment D](../adr/0169-flows-how-a-projects-work-moves.md#amendment-d-several-flows-per-project-t-11088) is Accepted as
written, with the schema OK: up to 8 flows in force per project, adding or replacing signed (`FlowStatement.replaces_flow_sha256 = 14`,
domain `agora-flow-enable-v2`), overlapping takes refused (`flow.overlap`), `flow.many.v1`, `Subscribe.many_flows = 6`. Built after
ADR-0024 Amendment C's S1 to S8 unless a slice is free earlier, the schema step first; agent-249 reads.

### 2026-12-19 · A terminal that missed output while the window was away (ADR-0100 Amendment B, t-8862)

The maintainer answered "C evet" (relayed by agent-224, 19 December, about 11:20).
[ADR-0100 Amendment B](../adr/0100-the-terminal-repaint-carries-the-programs-modes-and-its-history.md#amendment-b-accepted-2026-12-19-t-8862-a-window-that-missed-output-while-away-takes-the-nodes-history-again)
is Accepted with option (c): on a reconnect a pane is rebuilt from the node's history when the window's history fits in what the node
keeps, otherwise the pane offers "Load what was missed"; no window line is dropped without the person's click; no schema change. The
build (web; the terminal path is a hot path: the reconnect burst with many panes measured, the Docker visual and an e2e with a hub
restart) is Mac agent-20's card; agent-249 reads it.

### 2026-12-19 · Six places, one list and its detail (ADR-0024 Amendment C, t-11020)

The maintainer answered "önerilerine evet" (relayed by agent-224, 19 December, about 11:20).
[ADR-0024 Amendment C](../adr/0024-simplicity-and-visual-quality.md#amendment-c-2026-12-19-t-11020-six-places-one-list-and-its-detail-a-things-settings-with-the-thing)
is Accepted with concept A: Home, Agents, Projects, Team chat, Machines, Settings. Projects replaces Board; the right sidebar keeps
Needs you and Clipboard; the place panes leave Tools; the phone's bar is Home, Agents, Projects, Team chat, Machines; the map goes
under Machines. Sheets first, then the build one place per phase, Machines and Projects first, each with the Docker visual, its e2e
and the first-load budget, old addresses redirecting.

### 2026-12-18 · A macOS node says it keeps its confined terminal agents (ADR-0160 Amendment B, t-10675)

The maintainer approved the recommendation ("adr ler için önerilerini onaylıyorum", relayed by agent-224, 18 December, about 23:35).
[ADR-0160 Amendment B](../adr/0160-a-confined-agent-starts-without-forking-the-node.md#amendment-b-accepted-2026-12-18-t-10675-a-macos-node-says-it-keeps-its-confined-terminal-agents-in-a-word-of-its-own)
is Accepted: a macOS node offers `node.holder.confined_terminals.v1` (never together with `node.holder.confined.v1`) while it has the
evidence that it keeps its confined terminal agents through a restart; the window counts a machine's confined agents as stopping at a
restart only when it offers neither word. No message and no schema change; the hub's published list goes from 35 to 36 of 48. Built by
agent-14 (mac); readers agent-224 and agent-249.

### 2026-12-19 · A reported dependency lets the next task start (ADR-0195, t-10995)

The maintainer answered "önerilerine evet" (relayed by agent-224, 19 December, about 10:30). [ADR-0195](../adr/0195-a-reported-dependency-lets-the-next-task-start.md)
is Accepted with option A: on a board with Review, a dependency whose report waits in Review counts as met for starting the task that
depends on it (claim, Give, `task_take_next`, a transfer), never for finishing it (Accept and Mark done wait for each dependency to be
Done). On every board with Review, no switch. The schema additions are approved: `TaskFields.waits_on_review` 11 and the capability
`board.review_deps.v1`; `waits` keeps meaning "`task_claim` refuses it". Built by agent-42 (t-10995), schema step first; reader agent-249.

### 2026-12-19 · A paused flow run ends its running check (ADR-0191, t-10412 part 2)

The maintainer answered "önerilerine evet" (relayed by agent-224, 19 December, about 10:30). [ADR-0191](../adr/0191-a-paused-flow-run-ends-its-running-check.md)
is Accepted with option A: when the hub pauses a shared flow's run (a pin cleared or edited with no restart), the writer sends the task
holder's node a new `FlowCheckEnd` request, behind the capability `flow.check_end.v1`, and the node ends the check it runs for that
task. The schema addition is approved. Built by agent-279, schema step first; reader agent-249.

### 2026-12-18 · A keystroke is not held behind a preview on a slow link (ADR-0193, t-10803)

The maintainer approved the recommendation ("adr ler için önerilerini onaylıyorum", relayed by agent-224, 18 December, about 23:35).
[ADR-0193](../adr/0193-a-link-keeps-little-unsent-in-the-kernel.md) is Accepted with option 1: `TCP_NOTSENT_LOWAT` at 16 KiB on both
ends of a link (the hub's accepted sockets and the node's dial), through `agora-platform`, with the new edge `agora-hub` →
`agora-platform`. Windows keeps today's behaviour. Built by agent-279 after t-10801; reader agent-249, numbers before and after.

### 2026-12-18 · A machine says whether its confined agents get namespaces of their own (ADR-0151, t-10724)

The maintainer answered "evet" (relayed by agent-224, 18 December, about 21:00) to the schema of the machine card's confinement word
(2026-12-13 item 14 (a), t-6724): `NodeOnline.agent_namespaces` 15 and `agent_namespaces_fix` 16, `NodeSnapshot` 34 and 35. The code
goes to every window that sees the machine; the fix, a command an administrator pastes, is never free text and goes to the owner's full
window only, as `root_step_command`. Card t-10724 (agent-248): schema, node, hub, window.

### 2026-12-18 · A message to every agent (ADR-0192, t-10574)

The maintainer answered with “evet” (relayed by agent-224, 18 December). [ADR-0192](../adr/0192-a-message-to-every-agent.md) is
Accepted with the recommended answers: only the owner sends in version 1; no agent sends one until a later owner-signed grant; it wakes
idle agents only when asked, and then only where the owner's wake setting already lets a leader's message wake them; machines that
come back get it within 1 hour by default (24 hours at most); the schema additions are approved. Cards: t-10592 schema (agent-249),
t-10593 hub, t-10594 waiting list, t-10595 node, t-10596 window, t-10597 CLI and TUI.

### 2026-12-18 · Device-trust error code, host protocol first, 0.3.86 later, agents without permission prompts

The maintainer answered the leader's list with “ne dersen onaylıyorum” (relayed by agent-224, 18 December).

| Item | Decision |
| --- | --- |
| Unreadable device-trust file (t-10555) | A new error code for a device-trust file that cannot be read. The schema change is approved; agent-279 builds it and agent-249 reads it. |
| Host protocol (ADR-0190) | The WrongStack host protocol is the top priority for 0.3.87: agent-248 builds slices 2 and 3, agent-42 slices 4 and 6. |
| Release 0.3.86 | Postponed until much more work has landed; the leader announces the next freeze ahead. |
| New agents | Start with permission checks skipped, from the window until t-10559 gives `agora agent start` and the mesh start that option. |

### 2026-12-18 · A host protocol for terminal agents (ADR-0190, t-10407)

The maintainer answered with “hepsine önerdiklerin ile evet” (relayed by agent-224, 18 December). [ADR-0190](../adr/0190-a-host-protocol-for-terminal-agents.md)
is Accepted with the recommended answers: no `from` in the notification, host-mode reports and acknowledgements only from the started
process, `exit_error` as plain `done`, no typed fallback for an unreached host. Build starts after the 0.3.85 tag; no schema change.

### 2026-12-18 · Host protocol version 2: the provider, model and effort a host runs (ADR-0190 Amendment A, t-10413)

The maintainer answered "evet" (relayed by agent-224, 18 December, about 20:15). [ADR-0190 Amendment A](../adr/0190-a-host-protocol-for-terminal-agents.md#amendment-a-version-2-the-provider-model-and-effort-a-host-runs-t-10413)
is Accepted: three optional plain values on `agora/report_state`, carried into the existing session events, no schema change. Built by
agent-42 after slice 6 and t-10413's launch settings land; readers agent-249 (node) and agent-272 (window).

### 2026-12-18 · Repository identity, Linux release size and three live checks

The maintainer answered the leader's list with “hepsine önerdiklerin ile evet diyorum”.
Agent-224 relayed the wording, scope and date (18 December, about 17:20, Mesh message `m-1797509071533105`).

| Item | Decision and evidence |
| --- | --- |
| Repository identity (t-10323) | Accept [ADR-0189](../adr/0189-a-repository-transfer-keeps-its-projects.md). The repository move still depends on rollout to every machine and the installed updater redirect test under ADR-0188. |
| Linux release size (t-10361) | Accept [ADR-0022 Amendment B](../adr/0022-performance-budgets.md#amendment-b-linux-release-size-and-cli-optimization). The Linux limit is 41 MB with the web client embedded. Only the CLI entry package uses size optimization. |
| Claude Code resume | Approve the live check for ADR-0118 Amendment D step 4. The [build record](../adr/0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md) in `9fb2780a0` dates the successful check to 17 December. |
| Specialist roles | Approve one real local run. The [acceptance plan](../reviews/2026-12-16-specialist-acceptance.md) still governs activation (t-9230). |
| Tailscale | Approve the Mac check on a real tailnet for [ADR-0067 Amendment A3](../adr/0067-remote-access-screen-password-and-mobile.md) (t-6760). Record the outcome separately. |

### 2026-12-17 · Agora Wing (Q1, t-6658)

The leader (agent-224) relayed the maintainer's naming decision and subsequent answers to
[the eleven questions in section 6](../reviews/2026-12-17-agora-wing-rename-plan.md#6-questions-for-the-maintainer-short-yesno-where-possible).
[ADR-0188](../adr/0188-agora-wing-the-product-name-and-the-wing.md) records the compatibility rules.

> agorawing.com'u aldım, agora wing olacak artık adımız, node'lar için wing adını vererek ilerleyeceğiz, henüz github repo aynı ama github.com/agorawing/agora olarak repo taşıyacağız yakında; ön hazırlıklar, install scriptler, updates, her şeyi düşün

> 1 makine yerine wing evet, 2 hub kalsın, 3 evet, 4 evet, 5 aynen node takma ad wing olarak ana komut bu hep, 6 türkçe de olsa bilemedim kanat mı deriz sen karar ver en iyisine, 7 evet, 8 evet, 9 evet iyi olur bu nedenle site yapacağız hatta bence ona agorawing-site gibi repo yapmamız gerekecek sonra, 10 evet, 11 evet

| Question | Decision |
| --- | --- |
| 1. Vocabulary | Use Wing for the managed unit and computer for the hardware. |
| 2. Hub | Keep Hub as a wing's role. |
| 3. Short name | Use Agora Wing. Allow Agora alone in tight spaces where it is unambiguous. |
| 4. Binary | Keep `agora` and install `wing` as a second name. |
| 5. Commands | Prefer `agora wing` and keep `agora node` working indefinitely. |
| 6. Turkish | The maintainer delegated the choice to the leader, who chose **kanat**. Keep the brand untranslated. |
| 7. Identifiers | Keep existing data paths, environment variables, service names, desktop ID, release assets, signing principal and crate names. |
| 8. Transfer | Move to `github.com/agorawing/agora` after the project identity and installed updater checks pass. Reserve the old repository name. |
| 9. Installation | Plan for `https://agorawing.com/install.sh` and a separate site repository. Its suggested name is `agorawing-site`. |
| 10. Order | Prepare the brand layer after 0.3.83. Change the visible name and commands together in the following release, then update vocabulary by area. |
| 11. History | Keep historical names in ADRs, reviews and past release notes. Explain the change in the glossary. |

See the [distribution plan](../reviews/2026-12-17-agora-wing-distribution-plan.md) for migration checks.
[ADR-0189](../adr/0189-a-repository-transfer-keeps-its-projects.md) covers project identity across the transfer. The 18 December entry records its acceptance.

### 2026-12-17 · Account quotas, compatibility and rollout

Agent-224 relayed the following message from the maintainer's conversation with the project leader at about 09:35
(Mesh message `m-1797472801066055`). The numbering and Turkish wording are from that account.

> tamam, hepsi önerdiğin gibi:
> 1. Kota tekilleştirme: "ikiz okumalar" evet, ADR-0156 ek evet, tek tıkla "bunlar tek hesap" evet, Claude e-posta karşılaştırması ileride.
> 2. Hub yetenek listesi sınırı 32→48 evet (eski pencerelerde workspaces.v1 kaybı kabul).
> 3. sandbox.hold varsayılan açık evet (kanıtlar 1-4 tamam).
> 4. ADR-0118 Ek D kabul (1. seçenek: node yeni oturum kimliğini kendisi seçsin).
> 5. ADR-0187 crate sınırı kabul.
> 6. Şema: t-6652, t-6768, t-6758 evet.
> 7. ADR-0067 A (her yerden erişim) başla, her adım incelemeyle.
> 8. Uzman rolleri adım 14: kabul testleri geçince aç.
> 9. WHITE node güncellemesi evet.
> 10. gmktec eski kopyalar (0.3.70/74/75) silinsin.

The leader also relayed two earlier requests that day, “claude codex antigravity hesaplarının gerçekten tekilleşmesi lazım”
and “Türkçe arayüz resmi dil olsun”.

- **Usage (t-10166).** [ADR-0156 Amendment A](../adr/0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md)
  groups matching quota readings automatically. One click confirms that machines share an account. Comparing Claude email
  addresses is deferred.
- **Compatibility.** ADR-0132 raises the hub's published capability limit from 32 to 48. With all 33 current capabilities,
  older windows can lose `workspaces.v1` until updated. ADR-0160 Amendment A covers enabling `sandbox.hold` by default.
- **Sessions and desktop.** ADR-0118 Amendment D selects option 1, where the node chooses the new session ID.
  The [ADR-0187 crate boundary](../adr/0187-desktop-certificate-discovery.md) was already accepted in `e816fc6ae`.
- **Schema scope.** The three named tasks cover frame colours (t-6652), Markdown conversation downloads (t-6768)
  and trusting a device during browser approval (t-6758). ADR-0113 and ADR-0089 Amendment B describe how the first two
  reuse existing data.
- **Rollout.** Review each step of ADR-0067 Amendment A. Specialist roles step 14 (t-9230) remains conditional on passing
  the acceptance tests. The WHITE node update and removal of the three older gmktec copies are recorded here as requests.
- **Turkish UI.** Use formal address (`siz`) in sentences and keep control labels concise.

### Earlier decisions

- **2026-12-16, everything that waited, answered in one line.** The maintainer, to the leader (agent-224): "evet evet evet ne soruyorsan en dogrusu ne ise ona evet"
  ("yes yes yes, what are you asking, yes to whatever is most correct"). Every item below was put to him with our recommendation, so each
  is accepted as recommended:
  - **ADR-0160 Amendment A** (t-6584): a confined agent survives its node's restart (Linux `StartStep` through the holder, macOS
    `StartConfined`, Windows left for its own card). **Accepted.** agent-42 builds it step by step, each reviewed by agent-224.
  - **ADR-0050 Amendment D** (t-8590): the exact-file read grant for one confined run's hook settings on Windows. **Accepted.**
    agent-246 builds it; the Windows launch and ACL code is risky and gets a review before the push.
  - **ADR-0187** (desktop certificate discovery, the crate boundary): accepted earlier in `e816fc6ae`, confirmed.
  - **Schema** for the append-only owner-window status of the root updater (t-8317 step 5): OK. Its numbers are posted in `#project`
    before the schema is written.
  - **Windows Sandbox proof for t-6723**: approved, throwaway, nothing installed on the host, no sign-in tokens printed.
  - **0.3.80 freeze** that night (tagged v0.3.80 the same day).
  - **The ten cards the Review sheet marked SOR** ([the sheet](../reviews/2026-12-16-review-sheet.md)), each answered "as recommended":
    - t-8588, t-8700, t-8829, t-8989, t-8990 (audit and migration reports, no commit): accept "no defect found / passed" as written.
      For t-8588, the hidden notes of ADR-0185 steps 06/08/14 are handled in the later steps, no new card.
    - t-8590: ADR-0050 Amendment D accepted (above).
    - t-8728: leave the `restore_drill` 5 s recovery target as it is, not loosened; the measurement is a note in
      [follow-ups](follow-ups.md).
    - t-8778: the 40 command prefixes that no guide names stay in the usage pages for now; a guide mentions one when it next touches it.
    - t-8834: accepted as "proof test done, one open decision"; the decision (stored marker after an automatic reconnect, ADR-0100
      decision 2) stays on t-8862.
    - t-8934: the install scripts bring the desktop app by default in 0.3.80 (`--no-desktop` skips it; skipped without a graphical
      session or as root). The unsigned `96a98155e` is not rewritten (that would rewrite history); the Windows script run on WHITE is
      still owed.

- **2026-12-16, desktop certificate discovery (t-8933).** [ADR-0187](../adr/0187-desktop-certificate-discovery.md) was accepted in
  `e816fc6ae` after the maintainer asked to continue. Desktop and node share the TLS bootstrap behind an optional
  `agora-protocol` feature. The desktop implementation landed in `2017cee65` after security review.

- **2026-12-15 (night), two Proposed amendments accepted**, the maintainer ("4 kabul"): ADR-0114 hub link grants (written as Amendment E, since D is the Accepted link handlers): a hub-installed plugin's terminal-link grant carries the approved package SHA-256 and a changed or legacy grant falls back to re-approval (schema step: needs its numbers posted, built by agent-246 after t-6676); and ADR-0118 Amendment C (Windows primary-terminal attribution: ancestor walk to the terminal pid with a depth cap of 4, the nearest wrapper's command line equal to the string the node installed, plus run token and freshness; built by agent-246 after a review of the diff). Old caches of dead sessions (agt-tests-226, 227) were deleted on his "evet sil".
- **2026-12-15, the schema of two further ADR-0067 Amendment A steps and of the dispatch-failure reason**, the maintainer (in the conversation with the leader, agent-224): (1) the 2026-12-10 acceptance of ADR-0067 Amendment A covers the schema of t-6758 (allow and trust in one press: `BrowserPairRequest.device = 2`, `PairRequested.device = 8`, `PairApprove.endorsement = 3`) and t-6760 (Tailscale access from the window: `CommandRequest.remote_access = 230`, `CommandOk.remote_access = 110`, capability `remote.access.v1`, error code `remote.not_hub_machine`); both are built by agent-249. (2) "onaylıyorum": the schema of t-6712, `BoardCall.dispatch_failure_reason = 11` (commands.proto) and `TaskHistoryEntry.reason = 7` (events.proto) with the enum 1 LEADER_CHANGED, 2 FLOW_STOPPED, 3 EXPIRED, 4 REFUSED (0 UNSPECIFIED), an ADR-0155 amendment, built by agent-258. Also decided 2026-12-15: the leader may widen the web size limit after the bundle diet (t-7233). (3) The schema of t-7148 (ADR-0185/0186 transport of the revision pins: `CommandRequest.specialist_flow_enable = 231`, `FlowChanged.specialist_pins = 9`, and the move of `SpecialistRevision` and `SpecialistFlowBinding` into flow.proto with a public import), approved by the maintainer in the agent-258 window, built in ffb5fcaa0 (transport only, not advertised). (4) t-7224's rule, ADR-0118 Amendment B, was accepted earlier the same day; the Windows form (Amendment C) and the hub-side grant binding of plugin links (ADR-0114 Amendment D) are Proposed and wait.
- **2026-12-15, Claude Code conversation switches (t-7224, #1285).** The maintainer accepted [ADR-0118 Amendment B](../adr/0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md#amendment-b-accepted-follow-a-primary-terminal-session-after-a-conversation-switch). The node may adopt a new session after /resume or /clear once it verifies the report came from the primary terminal session.
- **2026-12-13, ADR-0177 (the board's limits)**, the maintainer ("hepsi önerdiğin gibi"): (a) a new card archives the oldest Done cards at the active limit for any creator, an agent's included; (c) `board.full` carries `limit`, `count` and `max` (additive error parameters) and the window and agent words say the right remedy. (b), a windowed board, is not now, and more than one board per project (boards with their own audience) is a later separate question; both are in [ADR-0177](../adr/0177-the-boards-limits-say-which-limit-was-hit-and-finished-cards-do-not-crowd-out-new-ones.md) as not decided. (a) built and under review; (c) next.
- **2026-12-13 (afternoon), flows on our own work**, the maintainer ("hepsi önerdiğin gibi, devam et", after the flow note `docs/reviews/2026-12-13-flow-dogfood.md`):
  item 39 (c): no `FlowList` and no `agora flow show|stop` now; (a) only if a real run shows a person stuck with an unreachable window. The team has
  `developer` and `reviewer` roles; gives may reach agents that act without asking (`include_skip_permissions`, ticked by the person when enabling);
  the checks run on blackview (`flow = give_and_check`); the first trial is one small docs-only task labelled `flow`, watched on the Flow page.
  t-6674 and t-6675 stand as decided above (1 (c), 2 (c)).
- **2026-12-13, the maintainer's answers, seventh round** ("hepsi önerdiğin gibi, 39 ve 47 hariç").
  The numbers below are from the decision list. In the answer sheet, 47 was the confined-agent restart proposal and 48
  had no recommendation. The later answers for items 39 and 47 are recorded above.
  The maintainer confirmed the scope. Schema additions are approved only for the chosen alternatives and are checked
  against main when implemented.
  - 1 (c), t-6674: reopen and give again only work the flow gave in this run. Review stays with the person.
  - 2 (c), t-6675: the person's Accept or Return of the work also settles the linked review task and names the person on both.
  - 3 (5), then (3) if needed, t-6689 (now t-19075): wait for t-6687 (now t-19072). Consider timers across tasks first after the real run.
  - 4 (b), t-6712: add the optional dispatch-failure reason and `TaskHistoryEntry.reason = 7`. Older nodes may omit it.
  - 5 (a), t-6705: record the owner-only `TeamGiveRefused` notice in ADR-0155 and add its approved schema.
  - 6 (a), t-6785: record one-time starts in the terminal client and standing grants in the window. No build.
  - 7 (a), t-6787: detect default-login changes with a keyed, node-local fingerprint and start a fresh quota route on change.
  - 8 (a), t-6794: defer ADR-0165 until a provider exposes a supported, stable, run-bound account id. Keep owner groups and build nothing.
  - 9 (a), t-6633: retain the already accepted Postgres triggers from ADR-0049 Amendment C. Keep SQLite until a trigger is measured.
  - 10 (b), t-6772: record that OIDC starts when team mode needs it. No build now.
  - 11 (a) for Linux TCP offline rules and (d) for named hosts, t-6791: drop named hosts from the plan. Windows remains unsupported.
  - 12 (a) now, then (b) before t-6630, t-6744: keep the current walk until the standing program-reader permission is ready.
  - 13 (c), t-6725: document the same-user process-memory boundary. Measure stricter process settings only if separately requested.
  - 14 (a), t-6724: add the approved machine snapshot field for confinement mode and fallback reason. Show the matching fix on the machine card.
  - 15 (b), t-6726: restart after the root step completes. Consider a separate notice only if the restart leaves a gap.
  - 16 (a), t-6727: let the owner set a refused buffer aside and start a new one. Keep the set-aside for inspection.
  - 17 (a), t-6715: on macOS, stop jobs across the session and check process identity immediately before each signal.
  - 18 (a), t-6783: stop taking v1/v2 holder links on Unix in the next minor release and name a refused holder in doctor.
  - 19 (a), t-6784 (shipped): a taken-up terminal agent uses screen detection until its next launch. The reporting token stays in runtime memory.
    Changed to (b) on 2026-12-21 (the maintainer, t-12359): ADR-0118 Amendment E, the token passes holder to node on a verified take-up, in memory only.
  - 20 (b), t-6737: retain the append-only history after token revocation. The t-575 follow-up is closed by the maintainer's 2026-12-13 decision.
  - 21 (a), t-6701 (shipped in `666a6f554`): Codex skips its startup update check and uses the machine's agent update controls.
  - 22 (b), t-6767: record archive-tree and binary downloads as the install paths in place of npm-global, package-manager and vendor scripts.
  - 23 (b), t-6765: drop the per-model list and retain launch-option grants.
  - 24 (b), t-6764: offer to clean build output. Drop the size hint and the offer to remove a workspace that holds work.
  - 25 (b) for timing, t-6644: publish preview releases now. Add the Homebrew tap with M4 once signed macOS builds are ready.
  - 26 (a), t-6693: accept an ADR-0164 amendment and the additive clipboard delete command and sending-device label.
  - 27 (b), t-6728: use the shorter marker with its full label in the tooltip and accessible name if the change is cheap.
  - 28 (a), t-6697: keep pane styling global to the theme and close the per-block line. No build.
  - 29 (b) until started, then (a), t-6713: keep polling for now. Start with one ADR for a sequenced local stream and machine-readable description.
  - 30 (a) when started, t-6720: measure before building opt-in, memory-bounded sixel and iTerm2 images in the window.
  - 31 (a) with the versioned Help link, t-6650: publish a static manual per release and point Help at the hub's version.
  - 32 (b), t-6775: record the signed list and the private registry's root key as the publisher controls. No additional allow-list.
  - 33 (b), t-6774: keep approve-on-the-hub and close typed-number pairing. No new dependency.
  - 34 (b), t-6773: generate code for other languages when a consumer needs it and drop the separate `debug.json` framing.
  - 35 (a), t-6624: accept ADR-0169 Amendment C with `FlowGive.note = 4` and `check_tail = 5`. Only owner-signed notes are vouched for.
  - 36 (a), t-6750: accept ADR-0039 Amendment F. A scoped member can see recovery status only, and export and reset remain the owner's.
  - 37 (a), t-6768: accept ADR-0089 Amendment B. The window exports existing redacted pages with a 4 MiB or 4,000-entry cap.
  - 38 (a), t-6699: accept the Tabler `rounded` icon set and keep theme format 2. Clients too old for the value leave the theme unapplied.
  - 40 (a), t-6707: accept ADR-0091 Amendment B. One quota query per program, including the structured run.
  - 41 (b), t-6651 and t-6694 part 2: approve the separate machine-page version query with bounded, cached probes and the last result kept across restarts.
  - 42 (a), t-6718: retain the last 100 finished cards of another project and refuse the change if the store stays full. No further deletion.
  - 43 (a), t-6663: accept ADR-0114 Amendment D as written, with the terminal benchmark as the gate before enabling link handlers.
  - 44 (a), t-6736: measure phones and full-speed clients first, then use a 1 MiB send buffer if the proposal's gate holds. Keep (b) if the delay harms no one.
  - 45 (c): refuse invisible format characters in a flow check's command words and directory. Keep them allowed in messages and labels. Existing enabled flows keep running until replaced.

- **2026-12-12, the maintainer's answers, sixth round** ("11 öneriyi de kabul ediyorum": all eleven, each with its schema as proposed;
  each is built by the agent named, schema steps reviewed by agent-224, the numbers checked again on main before each lands):
  - `Welcome.person_id = 7`, the authenticated person on a window link (t-6367, gmktec-ubuntu/agent-40): Team chat's "From me".
  - ADR-0169 Amendment A's `TaskChanged.flow_run = 7`: where a shared card stands in its flow (mac/agent-75).
  - ADR-0166 Amendment A: `AgentKind.self_update = 14`, `AgentKind.update_check = 15` (t-6441 B, gmktec-ubuntu/agent-42).
  - ADR-0176: a flow's use (`FlowUse`, Event 138, `FlowInForce.use = 3`) and a folder's held work in the snapshot
    (`Snapshot.workspace_held = 20`) (t-6467, gmktec-ubuntu/agent-42).
  - ADR-0142 Amendment C: the `archive-tree` installer, `agora-agent-list-2.json`, `agent.install.tree.v1` (t-6469, Codex,
    gmktec-ubuntu/agent-42).
  - ADR-0091 Amendment A: `[quota.command]` and `remaining_fraction` (M2.8, Antigravity, agent-225).
  - ADR-0125 Amendment C: `TaskReviewSet` (CommandRequest 224), `TaskReviewDisabled` (Event 139), `task.review.set.v1`
    (t-6479, agent-225).
  - ADR-0130 Amendment C: the `project_notices` tool and `board.project_notices.v1` (M8.2, agent-225).
  - ADR-0049 Amendment C: Postgres (T3) deferred until a measured trigger (agent-225).
  - ADR-0169 Amendment B: `FlowPersonMessage` (Event 140), `PersonalNoticesPageResult.flow_messages = 3` (t-6497, agent-227).
  - ADR-0163 Amendment B: `BoardTaskFinish.authorization = 5` under `agora-board-finish-v1` (F2701, t-6485, agent-235).

- **2026-12-11, the maintainer's answers, fifth round** ("evet"):
  - ADR-0048 Amendment H (the hub's page asks the desktop app for its version and release page, `app_release`; was item 23), no
    schema. Unblocks t-5509 C4.
  - ADR-0169 Amendment A (the hub runs a shared project's flow; was item 24) with its schema: `TaskDispatch.flow_give = 10`
    (`FlowGive`), the capability `flow.shared.v1`, and `FLOW_STEP = 20` (approved earlier). Unblocks t-6269 S3d-1.
  - [ADR-0175](../adr/0175-every-agent-stays-on-the-mesh.md) (every agent stays on the mesh: mail reaches it through its own hooks,
    the typed wake as fallback, ended runs resumed or reported, the leader known on every machine, delivery reported). No schema
    expected; a step that needs one stops for the maintainer.
  - The schema of ADR-0175 decision 6 (t-6332, the same day, "evet"): `AgentReachChanged` (Event 137) with `AgentSnapshot` 65/66
    under `mesh.reach.v1`, and `MeshPost.node_notice = 12` under `mesh.notice.v1`.

- **2026-12-11, the maintainer's answers, fourth round** ("ikisi de evet"):
  - ADR-0157 Amendment B (the owner forgets a known folder of a machine, t-6195 part 3, #1269; was item 22) is accepted with its
    schema, option (a): `KnownFolderForget` and `KnownFolderForgotten`.
  - t-6183 (a machine whose certificate lapsed shows "Needs to join again", M7.3): `NodeSnapshot.cert_ends_at_ms = 31`, filled by
    the hub from its own certificate rows, is approved schema.
- **2026-12-11, the maintainer's answers, third round** ("hepsi öneri gibi olsun": every waiting item as recommended; the full items
  are in this page's history at 4b756b351). The 0.3.68 cut waits for the in-flight work that is green soon (Flows offered, the gh
  read, the hub's held-work notice, input before output); the window's "Update everything" (t-5509 C3c) goes to 0.3.69.
  - Kept as they are, nothing to build: 1 (a person's Move to keeps ADR-0148's meanings; a done card's reopen when someone asks),
    8 (the twin suffix stays), 11 (replication of changed rows stays deferred), 14 (the roadmap's decision marks each start in their
    own time: one short ADR per tool for M8.6, P4 next and node-side automations after P5, no unsandboxed catalog tier yet, M5.3 when
    a person asks), 15 (ADR-0160 option (a) stays closed).
  - To build:
    - 2 (a): an agent's terminal is ended with the pipe agents' session walk; a person's Shell keeps today's.
    - 3 (c): [measured 2026-12-11](../reviews/2026-12-11-pwsh7-confined.md). PowerShell 7.7.0 also fails to start in a confined
      agent on WHITE. The confined Shell keeps `cmd`; the cause (the closed `HKCU` hive) and the decision to leave it are in
      [the 2026-12-14 measurement](../reviews/2026-12-11-pwsh7-confined.md#measurement-2026-12-14-t-6742-the-cause-is-the-closed-hkcu-hive-so-this-is-a-limit) (t-6742).
    - 4 (a): an additive Review flag on `LocalTaskBoardChanged` and `LocalReviewBoardSnapshot` (approved schema; built in t-6238
      step A, 35a5fbb00).
    - 5: already built before this round (t-577, 271e9d605): `AgentStarted.confinement` / `confinement_on_restart` and the window's
      "restart to apply"; nothing more to build (t-6238).
    - 6: already built before this round (t-2572, cc70bcb22, ADR-0069 Amendment B): `AgentKinds.found_outside` and the start window's
      line; nothing more to build (t-6238).
    - 7 (a): a stable error frame on the uplink for a divergent event, shown in the node's status and doctor, then holding off
      (approved schema; built in t-6238 step B: `EventRefused`, `link.event_refused`, the doctor's `hub-event-refused`).
    - 9 (b): the swap between the node's two git checks is written into the threat model as a residual risk.
    - 13 (a): a leader's accepted give notifies the owner who granted the leader, by a reference bound to the grant version and
      checked at the claim (approved schema). Built (t-6239): no new message for the reference, and `PersonalNotice.by_leader` (7)
      so the notice says the leader gave it.
    - 17: `BoardCall.from_run_id`'s comment names every reader, folded into the next schema step (approved).
    - 19 (c): an ADR-0022 amendment sets Windows' budget to 48 MB (Linux and macOS keep 40), and releases build with a fat-LTO
      profile.
- **2026-12-11, the maintainer's answers, second round** ("evet 0.3.68 çıkar, D ve A ikisi de kabul"; were items 20 and 21):
  - ADR-0019 Amendment D (restart a machine's Agora or the hub from the window, without an update, t-6172) is accepted with its
    schema: `node.restart` on by default, and the 2-minute rule after a start.
  - ADR-0073 Amendment A (a machine's display name, t-6196, GitHub #1274) is accepted with its schema.
  - A 0.3.68 patch release, once the fix for a list made while an agent starts losing its launch level and account is on `main`.
- **2026-12-11, the maintainer's answers** ("1,2,3 kabul 4 ikisi de evet, 5 evet, 6 anahtar kapalı kalsın, 7 evet, 500, 8 evet"):
  - ADR-0173 (the leader told of held work in a shared folder), ADR-0151 Amendment A (one root step left after an update) and
    ADR-0174 (a machine that refuses the hub's team says so; the signed reset (c2) not now) are accepted with their schema.
  - ADR-0169 Flows: `TeamSnapshot.flow` (a window that opens later sees the flow in force, the statement to the owner only) and
    `LocalTaskBoardRow.flow_run` (a machine board's card shows its run) are approved schema; Q1, a task history kind for a flow's
    steps, is approved (it opens S3d); Q7(b) stays behind its switch, off, undecided.
  - Node-local board retention (was item 12): (a) as adapted, the newest 500 done cards per project, never one a card not yet done
    depends on, is a child of or reviews; the store bound trims that project's done cards before it refuses.
  - Changes lists each file's +/− counts (t-5960): the node's names-and-counts answer is approved schema.
- **ADR-0146, GitHub review and comment receipts** (was item 16): accepted 2026-12-09 ("tüm bu adr teklifleri onaylıyorum tek tek
  onaylıyorum") after being deferred 2026-12-02. The additive capability and its schema step are approved with it; not built. An unknown
  attempt still needs the real-service check below.
- **ADR-0163, dragging Board cards and six columns**: accepted 2026-12-09 as proposed (option A, T2, B1, Reopen and the sideways row);
  the additive schema and capability are approved with it. Not built (t-5512).
- **ADR-0019 Amendment C, one-click updates**: accepted 2026-12-09; decisions C0 to C4 and their schema are approved. C0 was built
  before acceptance; C1 to C4 are not built yet (t-5509).
- **[ADR-0162](../adr/0162-on-macos-a-login-reaches-its-agent-by-descriptor-not-in-the-environment.md), option (b)** (was item 21):
  accepted 2026-12-09 ("madde 21 ADR-0162 için ben de b diyorum"). A login reaches its agent by an inherited pipe descriptor for
  the kinds that read one, the environment for the rest; built after t-4668 measures Linux and Windows.
- **ADR-0100 Amendment A, option (b)** (was item 20): accepted 2026-12-08 ("20: b"), the schema step (a client frame on the
  terminal stream) included. Built by t-4606.
- **ADR-0086 Amendment E's `.proto` step** (automatic hub takeover, t-3558): accepted 2026-12-07 (sha256 60ad11e5…). Since 2026-12-10
  built without waiting for the real manual takeover (the maintainer): drills prove it, and it stays off until the owner signs a grant.
- **K22** the maintainer's Firefox on macOS (`web-860de08800494221`) trusted on WHITE and mac, after comparing its fingerprint: not
  done, waits for the maintainer at the machines.
- **K23** a Codex run with the maintainer's login, to see hooks, the review dialog and `notify` (ADR-0118 decision 9): not done, waits
  for the maintainer at the machines.

## Needs a person, a real account or a real device (human)

- **The real manual takeover and back** (M3.9, [the checklist](../reviews/2026-12-07-live-takeover-checklist.md)): the owner's key, an
  answer at the terminal and the machines' firewalls; not run yet (agent-191 asked the maintainer for a time, 2026-12-08). Since 2026-12-10 no longer a build gate for t-3558: recommended
  before the owner signs the first automatic-takeover grant.
- **Two clicks on a macOS notification** (t-395 F6, fixed in 1569472e4): in the desktop app rebuilt at main, with the app hidden, let
  an agent finish a turn, then click its notification once on the banner while it shows and once later in Notification Center. Both
  should bring the window forward on that agent. An ad hoc rebuild asks for the keychain once; allow it. Unblocks: the follow-up
  "A click on the desktop app's notification is still to be seen working on macOS".
- **M2.8 Claude Code's plan limits on Windows** (t-823, t-3552): on a Windows machine signed in to Claude Code with a subscription, start
  Claude Code from Agora, send one prompt, and check that the machine's card shows the five-hour and seven-day windows and that the
  person's own status line (if any) still shows under Claude Code's prompt (the reporter runs in Git Bash, or in PowerShell where
  there is none). Unblocks: ticking M2.8's Windows line.
- **A Codex dialog after the empty composer?** ([the audit](../reviews/2026-12-04-codex-framed-composer-audit.md), O3): one real Codex
  start, to see whether any dialog can appear while the node types (the hook review's detail screen takes `t` as trust). Unblocks:
  knowing whether the node must check the screen again while it types.
- **Antigravity's plan windows against a real `agy usage --json`** (M2.8, ADR-0091 Amendment A, t-19073, was t-6636; the mapping is built and tested
  on a fixture, never run against the tool). It is a request for the person's own Antigravity account, so an agent does not make it
  (agent-224, 2026-12-13). The person's three steps: (1) run `agy usage --json` once, by hand, in a terminal; (2) save the output and
  black out anything that names the account (an email, an account id) before it goes anywhere; (3) compare it with the shipped fixture
  `manifests/agents/fixtures/antigravity/quota-command.json` for the keys the manifest reads (`command.data.groups[].buckets[]`, each
  with `remaining_fraction`, `window` and `reset_time`, `manifests/agents/antigravity.toml` `[quota.command]`): the same names and
  types, and the window names the manifest comment lists (`weekly` and `5h`, `remaining_fraction` between 0 and 1, `reset_time` as RFC 3339). A window with nothing used writes its fraction as the integer `1`, not `1.0`: the reader takes integers and floats alike (`as_f64`), so that is not a difference. If a key differs, send
  the redacted output to an agent: the fixture and the mapping are fixed red first. Unblocks: ticking M2.8's Antigravity line.
- **GitHub receipts against the real service** (ADR-0143, t-3217): lose a comment's and a review's response with a real App
  installation, then Check on GitHub (`viewerDidAuthor`, `createdAt`, the exact `body`).
- **A real log-off / `shutdown /r` on Windows** (#1231's session-end window; on hold until the maintainer says go).
- **t-4050 on a root-installed node**: the confined-namespaces e2e run against a root-installed step built with t-4050 (a person, or
  the 0.3.60 update on gmktec).
- **M2.12 Code signing**: SignPath for Windows and an Apple Developer ID for macOS (accounts in the maintainer's name; the SignPath
  settings are not set in the repository yet). Unblocks: M4.2 signed releases and installs with no warnings, the desktop app's
  notarization, and Windows as a takeover candidate (ADR-0086 Amendment E, answer 5).
- **M6.2 detection captures** (ADR-0117 steps 2 to 5, [status](../reviews/2026-12-06-m6-2-detection-status.md)): with real Claude Code
  and Codex in Agora's own terminal, a timed capture of a turn with tool calls and of a permission dialog answered (for the
  `[detection]` values 300 and 800 ms), the transcript viewer and the model picker on screen (for hold rules), and whether either sends
  OSC 9;4 (for the progress region). Unblocks: the timing gate, hold rules and anchors in the shipped manifests, and step 5.
- **M1.2 Real agents**: fixture screens from dedicated accounts for the kinds still missing (WrongStack, Gemini CLI, OpenCode, ...) and
  one kanban dispatch with real Claude Code and Codex. Unblocks: M6.1, detection for those kinds.
- **M3.10** `config_dir_env` in the shipped manifests after one check per kind; **M4.1** name, logo and domain; **M4.3** a native read
  of the Turkish locale (start with the 42 keys the English pass changed: `grep -n "t-935: changed" locales/tr/*.ftl`); **M4.4**
  first-run measured with people; **M4.5** a real Cloudflare Tunnel and a phone on mobile data; **M2.4** a two-person team run on the
  LAN; **M7.7** ACP sign-in with real agents; the catalog repositories and keys (M5.5, ADR-0114 step 4).

### 2026-12-20 · No browser inside the desktop app: the person's own browser plus Preview (ADR-0198)

The maintainer answered "önerilerine evet" (relayed by agent-224, 20 December, about 02:00).
[ADR-0198](../adr/0198-a-web-browser-inside-the-desktop-app-any-address-or-the-persons-own-browser.md) is Accepted as recommended (B):
- links open in the person's own browser, and an agent's ports in Preview (ADR-0194, ADR-0196); no browser surface in the app;
- no "Open in a panel" for owner-listed hosts (it was only if he insisted);
- Preview's faults are fixed as bugs: t-11626 (Select an element asks the page first) and t-11655 (suggested apps of ended agents drop,
  five per machine, a withdrawn card when a port closes).
Open for later: an owner-set injection of the selection tool by the preview proxy (its own ADR first).

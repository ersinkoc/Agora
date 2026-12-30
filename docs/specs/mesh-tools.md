# Mesh tools (MCP)

The node exposes these tools to every local agent through an MCP server (ADR-0008). Agent identity is bound by
the node per MCP connection; agents cannot impersonate each other.

| Tool | Input | Output |
| --- | --- | --- |
| `agents_list` | `{ project?: string, scope?: "project"\|"hub" }` | `[{ agent_id, kind, node, state, worktree, label }]` (more fields: see "Awareness"; `scope` is ADR-0112's, see "The hub-wide view") |
| `workspace_status` | `{}` | `{ workspace, project, machine, machines_online, partial, agents, same_workspace, working, blocked, idle, open_tasks, leases, summary }` (see "Awareness") |
| `machines_list` | `{}` | `{ machines: [{ id, online, os, build, agents_running, last_seen_ms }], partial }` (ADR-0112; listed only when the node offers it, see "The hub-wide view") |
| `machine_load` | `{}` | `{ cpus, cpu_busy_permille, memory_total_bytes, memory_available_bytes, load_avg_1m?, at_ms, busy: ["cpu"\|"memory"], agents: [{ agent_id, you, cpu_permille, memory_bytes, processes, outliving }], others: { agents, cpu_permille, memory_bytes } }` (ADR-0197; read only, answered by the agent's own node, see "How busy this machine is") |
| `send_message` | `{ to: agent_id \| "#channel", body: string, refs?: [path\|commit\|task_id], wake_feedback?: boolean, reply_to?: message_id }` | `{ message_id, wake?, wake_reason? }` |
| `ask` | `{ to, question, timeout_s?: number (default 600) }` | `{ reply, from }` or error `mesh.timeout` (`wake?`, `wake_reason?`, see "Reach"); an agent on another machine is `mesh.recipient_remote` |
| `preview_suggest` | `{ port: 1..65535, note?: string (at most 200 bytes) }` | `{ suggested: true, port }`, or `mesh.rate_limited` (ADR-0088: the node raises `PreviewSuggested`, a card with Open for the person; it never opens anything; the same port is said once a minute per agent, at most 10 different an hour; listed only where the node takes it) |
| `inbox` | `{ since?: message_id, limit?: number (default 50, at most 500) }` | `[{ message_id, from, body, refs, at, provenance, kind, reply_to }]`, and a second part `{ unread_left?, next_since?, passed_over?, passed_over_after? }` when there is one to say ("Message ids", "Items in doubt") (`kind` is `"message"` or a notice kind; `reply_to` is null when none, see "Safety rules") |
| `inbox_wait` | `{ since?: message_id, limit?: number (default 50, at least 1, at most 500), timeout_s?: number (default 600, at most 3600) }` | as `inbox`, once at least one message is there; `[]` when the time runs out (see "Waiting for messages") |
| `task_list` | `{ status?: "open"\|"claimed"\|"review"\|"done", task_id?, before? }` | `[{ task_id, title, status, owner, depends_on }]`; with `task_id` that task alone, or `[]` (ADR-0095); a big board in part, see "A big board" |
| `task_create` | `{ title, detail?, depends_on?, priority?, labels?, reviews? }` | `{ task_id }`; `reviews` names the task this one reviews (ADR-0155; offered only where the board's writer has `team.v1`, refused with `protocol.capability_missing` elsewhere; see "Teams") |
| `task_release` | `{ task_id, reason (at most 512 bytes) }` | `{ task_id }` for a claim held by the caller |
| `task_claim` | `{ task_id }` | `{ ok }`, and with it what the person wrote when they returned this work (ADR-0125 Amendment E, untrusted text; its key is named in the protocol spec), or `lease.held`-style conflict; `task.blocked` (`task_id`, `depends_on`) while a task it depends on is neither done nor (ADR-0195) waiting in Review |
| `task_complete` | `{ task_id, summary, refs? }` | `{ ok }` |
| `task_report_github` | `{ task_id, summary, refs?, operation, text? }` | `{ ok }` once the report and its draft are stored on the shared board (ADR-0143) |
| `task_give` | `{ task_id, agent }` | `{ task_id, agent, queued, queue_len }` (ADR-0155 slice 2, t-2128: the project's leader gives an open task to an agent of the same project on this machine, under the owner's grant; listed only to the leader a grant in force names, with `give`, not expired, on a board this node writes; the node checks the calling run is the grant's bound run, then the machine's `team.leader_give`, the rates, a target that acts without asking, and the owner's signature again; the give is made on this node's own board only, so while a hand-over freezes it or once the project is shared it is `team.joining`; a give not yet typed into its agent (held for a terminal agent's turn, or waiting in a structured agent's queue) when its grant ends (another leader, unbind, Remove, a renewal, the leader's run ended) or expires is dropped and the task is open again ("leader changed" in the node's log; the node's board keeps no release reason); `team.not_leader`, `team.grant_expired`, `team.grant_refused`, `mesh.rate_limited`, and `board.unavailable` for a moment's retry). On a project shared across machines (t-2128 S7c) it is listed to the leader the hub's statement this machine kept names (with `give`, not expired by this machine's clock), while the hub agreed on `team.leader_give.target.v1` and this machine's `team.leader_give` is not `off` (`team.grant_refused` `reason` `policy` otherwise); `agent` may then name an agent of another machine as `machine/agent_id` (a plain id is one of the leader's machine). The node checks the calling run is the grant's bound run and sends the call to the hub's board stamped with it; the hub takes it only from the leader the grant in force names, on the machine the call came in on, from the bound run live there in its view, under a grant with `give` not expired by its clock, within its rates (1 give per second per leader, 30 per minute per project), and carries it only to a running agent of the project on a machine that agreed on `team.leader_give.target.v1`; that machine checks the give again (protocol spec, "A machine checks a leader's give the hub carries") and its answer is the tool's: `{ task_id, agent, queued, queue_len }` with `agent` as `machine/agent_id`, or its refusal (`approval.grant_required` from a machine whose signed commands gate typing: the owner's team grant does not stand in for a person's grant there). The hub's own refusals: `team.not_leader`, `team.grant_expired`, `team.joining`, `mesh.rate_limited`, `mesh.recipient_unknown` for a target not running, `task.not_found`, `task.not_open` for a task done or another agent holds, `protocol.capability_missing` for a machine that does not check gives; `node.offline` when the target's machine does not answer in time (the give may still have been made). See "Teams" |
| `task_transfer` | `{ task_id, to, claim_revision?, transfer_id? }` | `{ task_id, to, transfer_id, from_claim_revision, claim_revision, replayed }` (ADR-0156 slice 3, t-3205 S7: the project's leader hands a claimed task on at its holder's checkpoint to another agent `to` of the project on this machine, under the owner's grant; listed only to the leader a grant in force names, with `move_on_quota`, not expired, on a project whose tasks this node's own board writes; the node checks the calling run is the grant's bound run, then the machine's `team.leader_give`, the rates it shares with `task_give`, a target that acts without asking, and the owner's signature again; then the owner's transfer rules: a current checkpoint the target's checkout holds, no lease of the holder in the project; the node picks the transfer id when none is named and moves from the card's claim revision now, and the answer gives both, as strings; a call that names its own `transfer_id` is safe to repeat (the same arguments replay the first answer), while a plain repeat after a lost answer is refused once the task has moved (`mesh.recipient_unknown` while the target holds it, `protocol.invalid_message field=claim_revision` once it is open again), so nothing moves twice; `transfer_id` is 32 lowercase hex, not all zero; a prompt not yet typed into the target when the grant ends is dropped and the task is open again (`team.not_leader`); `team.not_leader`, `team.grant_expired`, `team.grant_refused`, `team.joining`, `mesh.rate_limited`, `protocol.invalid_message field=to` for an agent that is not this project's on this machine or not running, `task.checkpoint_missing`, `task.checkpoint_unreachable`, `task.leases_held`, `task.transfer_reused`, and `board.unavailable` for a moment's retry); t-3205 S11b: on a project shared across machines, listed to the leader the hub's statement this node kept names, with `move_on_quota`, while the hub agreed on `team.move_on_quota.target.v1` and the machine's `team.leader_give` is not `off`; `to` may then name an agent of another machine as `machine/agent_id`; the call goes to the hub's board stamped with the calling run, the hub checks the grant, the target's machine (`protocol.capability_missing` for one that does not check a leader's hand-on) and who set the grant (`team.grant_refused reason=version` for a grant set before the hub kept it: the owner renews it), and the target's machine checks the hand-on once more; the answer is the hub's, with the checkpoint on a move) |
| `task_checkpoint` | `{ task_id, summary, commits?: [hex], branch?, paths?: [path] }` | `{ task_id, claim_revision }` (ADR-0156 slice 3, t-3205: the agent holding a task records where its work stands, so the owner, or the leader under the owner's grant, can hand the task on from there; listed on a project whose tasks this node's own board writes, and on a shared project once the hub agreed on `task.checkpoint.shared.v1` (S8a: forwarded with the calling run, which must be the agent's run now, and kept by the hub at the task's claim revision); the node stamps the holder and the claim revision and writes it durably before answering; a new one replaces the last; any change of claim drops it; `commits` are full 40- or 64-hex ids, at most 16, `branch` a git branch name of at most 200 bytes, `paths` at most 64, `summary` at most 2048 bytes and kept as untrusted text, at least one commit or a branch; `task.not_owner` for a task the caller does not hold now, `protocol.invalid_message field=…` for a field out of bounds, `protocol.capability_missing capability=task.transfer.v1` for a task on a shared project while the hub has not agreed, `mesh.rate_limited` within a second of the task's last one, `board.unavailable` for a moment's retry; a stored checkpoint the node would not have written is dropped at its start, never the board) |
| `task_take_next` | `{}` | `{ outcome: "claimed"\|"existing"\|"empty", request_seq, task? }` (ADR-0131 Amendment A; the hub alone answers it, on a link that negotiated `board.take_next.v1`; listed to agents only while their node offers it, `mesh.take_next = true`). See "Taking the next task" |
| `team_status` | `{}` | `{ project, team_version, leader, members: [{ node, agent, role, bound }], you: { role, bound, identity_known } }` (ADR-0155; listed only while the project's board writer has `team.v1`, see "Teams"; `board.unavailable` when the hub does not answer within 10 s or the shared board cannot be reached) |
| `team_role` | `{ language? }` (`en` or `tr`; default `en`), `include_specialist?` | `{ role, bound, team_version, identity_known, instructions, instructions_author, instructions_language, specialist? }` (ADR-0155, ADR-0185; see "Teams") |
| `quota_status` | `{}` | `{ project_id, share, now_ms, routes: [{ route, kind, grouped, state, level, reason, node_id, window, observed_at_ms, resets_at_ms, attribution, source, ready }], not_shared, allowed: [{ route, kind, would_start_on }], agents: [{ agent_id, node_id, kind, role, worktree_id, route, give }] }` (ADR-0156 slice 2; listed only while the node's hub agreed `usage.quota_view.v1`, see "Plan limits") |
| `task_route_advice` | `{ task_id, kind?, role? }` | `{ project_id, board_node_id, task_id, share, now_ms, ranked, listed, excluded: [{ agent_id, node_id, kind, role, route, place, kind_matches, role_matches, give, plan, reason }], holder_agent_id, holder_plan, holder_leases: [{ path, expires_at_ms }] }` (ADR-0156 slice 2, see "Plan limits") |
| `project_notices` | `{ after?, limit? }` (`after` the last `notice_id` read; `limit` 1 to 20, default 10) | `{ notices: [{ notice_id, task_id, accepted_ms, channel }], more, inactive_reason? }` (ADR-0130 Amendment C, see "Project notices") |
| `lease_acquire` | `{ paths: [path], ttl_s: number, reason }` (relative to the project root; a folder covers everything below it; a glob, `*` or `?`, is `lease.invalid_path`) | `{ lease_id, expires_at }` or `lease.held`, which names the asked `path` and the `held_path` it conflicts with; its `expires_at` can move on ("Lease renewal"), so ask the holder |
| `lease_release` | `{ lease_id }` | `{ ok }` |
| `handoff` | `{ to, task_id?, summary, refs }` | `{ handoff_id }` |
| `agent_start` | `{ kind, prompt?, folder?, worktree?: bool, node?, settings?: { id: value }, options?: [id] }` | `{ agent_id }` after the user's decision (ADR-0057); `{ agent_id, skips_permissions }` at once under a start grant (ADR-0170) |
| `agent_wait` | `{ agent_id, state: "idle"\|"working"\|"blocked"\|"done"\|"exited", timeout_s?: number (default 600, at most 3600) }` | `{ agent_id, state }` or `mesh.timeout` |
| `agent_output` | `{ agent_id, lines?: number (default 40, at most 200) }` | `{ agent_id, source: "screen"\|"transcript", lines }` |

## Taking the next task

ADR-0131 (Amendment A): an idle agent asks for the next task with `task_take_next`; nothing is ever typed into a terminal for it and
no run is started. The node fills the call, never from the agent's arguments: `BoardCall.from_run_id` (the calling run) and
`request_seq` (its sequence for that run, from 1; 0 asks only for what the hub committed). The hub keys both by the node of the link and
takes a run only while its projection knows it running on that node, in that project; in order it checks the link's capability
(`protocol.capability_missing`), the node's limit (`rate.limited`: 5 a second), the run (`task.pickup_off` `unknown_run`), the run's
and the project's limits (1 and 20 a second; only a run the hub knows is counted there, and a recovery with sequence 0, which claims
nothing and is followed at once by the node's request, counts only toward the node's), the owner's settings (`owner_off`, `review_off`, `not_shared`, `node`, `kind`; the kind is the one the hub recorded at
the run's start), a run whose launch skips permission prompts (`skips_permissions`, which the node says first) and a board still joining
(`board.unavailable`). Then the sequence: 0 answers the committed outcome (or `empty` with sequence 0), an older one is
`task.pickup_stale` (`committed_seq`), the committed one gets its answer again. Then a claimed task the run already holds is `existing`
(nothing new is claimed; a task in Review holds no slot), else the first open task the owner marked that the board lets the run claim, ordered by explicit rank, then
descending priority, then creation order (ties by ID) (a dependency that is neither done nor waiting in Review blocks it) is `claimed`, with the task as `task_list` shows
it, else `empty`. A claim, the hub's `TaskPickedUp` and the run's outcome row are stored in one transaction under the hub's lock, so a
manual claim or the owner clearing a mark meanwhile wins; the rows of runs that are not running any more are dropped (at a take in the
project and by the hub's sweep once a minute). The node's side: offered to the hub (`board.take_next.v1`) and listed to agents only
while its policy says `mesh.take_next = true` (off by default; only the word `true`), its mesh reaches the hub, and the hub's link
agreed. The node answers the tool itself, never on its own board: `task.pickup_off` `node_policy` with the policy off, `unknown_run`
for an agent the supervisor does not know running, `skips_permissions` while its current mode acts without asking;
`board.unavailable` without a hub link, `protocol.capability_missing` when the link did not agree (or an older hub refuses the call); a
hub that says the project is not shared is `not_shared`. It keeps each run's next sequence in memory: a run it has no count for asks
with 0 first (after a node restart or a reattachment too), the count goes on only past an answer the hub committed, and a stale answer
moves it to the hub's committed one for one more try (that try is a second request of the run in the same second, so it is usually `rate.limited`: the
agent calls again a second later and gets the answer; a fresh recovery never goes stale). One request at a time per agent (another under way is `rate.limited`). Not yet: the window.

## Waiting for messages

An agent that is idle does not see a message until it reads its inbox. No message is ever typed into its terminal (ADR-0031); the
node only tells it, in fixed words of its own, that messages wait (ADR-0147, "Telling an idle agent" below). To stay reachable, an agent calls `inbox_wait` (the maintainer's choice of 2026-11-27, instead of a typed nudge). It answers at once
with the messages numbered above `since`, and the unread ones that `since` would skip ("Message ids" below), when there are any; otherwise the node holds the call and answers as soon as one arrives, or
with `[]` once `timeout_s` passes (default 600 s, at least 5 s: a shorter value, 0 included, is raised; at most 3600 s), so the agent
simply calls again. Without `since` it waits for what arrives from the moment of the call (messages already in the inbox are not
handed back; those of them still unread come with the first one that arrives). The node wakes the call when something reaches the inbox (and looks once a second in any case); it compares the inbox's newest
message number with `since` first, so nothing is built while nothing new arrived. A connection may have 8 calls waiting (`mesh.too_many_asks`); inside a JSON-RPC batch it is refused
(`-32602`, `data.field = "batch"`), so the batch's other answers are never held; a call the client cancels, or one whose connection
ends, is dropped and nothing is kept for it.

**It is opt-in** (the maintainer, 2026-11-27: "do the most sensible"). The standing instructions and the tool's description say to
wait on it only when the person or the agent's task asked it to stay reachable for other agents, between tasks, and that a person's
prompt always comes first. Waiting has two costs: each `[]` at the timeout is one more model turn; and while the call is open the agent's screen shows a running
tool, so it reads as working, never idle or finished (the Finished mark and idle-based waits do not fire). **A person's input ends
it:** when a window or the terminal client sends a line into the agent's terminal (a `TerminalInput` holding Enter, `\r` or `\n`) or
prompts it (`AgentPrompt`), every `inbox_wait` the agent has open is answered at once with what its inbox holds (`[]` when nothing)
and a second content block `{"reason":"person"}`; the tool's description tells the agent to end its turn then and answer the person,
and not to wait again until they are done. Keys before Enter do not end it: the agent holds them in its input box, and each would
otherwise make a model turn while the person types. A pasted text with several lines holds `\n` and ends it before it is
submitted: at most one early answer, harmless. A prompt another agent gives it (a dispatched task) does not end it; a wait begun
after the input waits as before.
It reads exactly what `inbox` reads and the content is the same untrusted data.

**Over a restart of the node** the agent sees one wait. Its `agora mesh stdio` bridge keeps an open `inbox_wait` that names `since`, and
one that comes while there is no connection, and sends it again once the node took the new connection's `initialize`: the same id and
arguments, with `timeout_s` set to the time left (which the node raises to 5 s as always). The call only reads, and message numbers never
go back over a restart, so nothing is lost and nothing comes twice. It ends once: with the node's answer; with nothing when the client
cancels it; with `[]` when its own time runs out while there is no connection; with `mesh.unavailable` after 60 s without one, or at
once when what answers at the path refuses the handshake, or when there is a connection but the bridge has no open file left to send on
it. The bridge keeps at most 8 waits, each of at most 1000 bytes. A wait without
`since`, one inside a batch and every other tool get `mesh.unavailable` at once, as below: a call that changes something is never sent
twice, since its first sending may have been carried out. A line sent into the agent's terminal before the bridge is connected again
does not end the wait (a wait begun after the input waits as before). An agent keeps the bridge it was started with, so one started
before this gets the error until it is started again.

**A node that holds the connection open and says nothing** is noticed too. While a call is open and nothing has come from the node for a
minute, the bridge sends it one `ping` of its own (its answer stays in the bridge); when nothing at all comes for two minutes more, it
closes the connection and goes on as over a restart: open calls get `mesh.unavailable`, a kept `inbox_wait` is asked again on the next
connection. So no call has a limit of its own, and a long one goes on for as long as the node answers. The time is counted in looks 15 s
apart, so a computer that slept does not count as a silent node. A node that stays silent (stopped in a debugger, say) is then one that
is away: after 15 minutes without a connection the bridge ends, and the agent has no mesh tools until its client starts the server again.

## Telling an idle agent (ADR-0147)

The node keeps a **read mark** for each agent: the highest message number up to which `inbox` or `inbox_wait` handed it every unread
item, and, apart from it, the items above that number it was handed while one below was still left (a page brings back 20 skipped ones
at most), and an `ask`'s answer, which the asker got with the `ask` (that reply alone counts as read,
never an older message the agent was not handed). The mark is kept beside the run's durable inbox (`<data>/inboxes/<run id>.read`):
it comes back when the holder's agent is taken up again after a node restart, a new run of the same agent (its process restarted)
keeps it, and an agent that starts fresh begins at what its inbox holds then. A run's inbox kept by a node from before this has no
mark: what it holds is taken as read. The items handed above the mark are kept too, in a file of
their own that every run has (`<run id>.read-also`: the run, a count and a number up to which items are in doubt, 0 when none is; then
one number a line; t-15593). A node from before it does not read that file and goes by the mark alone.

**Items in doubt** (t-15601). A run without that file was last kept by a node that forgot at each restart what was read above a
skipped item. When the item right after its mark is an unread one, which is where such a node let the mark stop, nobody knows which of
the items it holds were read. Up to 20 of them simply stay unread, so a few may be handed once more. More than 20 all count as read: in
no unread number, for no notice or wake, and no sender is told that they wait. The agent's next answer of `inbox` or `inbox_wait` with
a message in it (or of `inbox` in any case) says so once in its second part, `{"passed_over": n, "passed_over_after": "m-…"}`: `inbox`
with `since` set to that id shows them again. `n` leaves out what
that answer hands over. Items above the last one of an answer that its `limit` cut off are unread again, and come with the next call; an
answer that ends at or below the mark settles nothing. `node.log` has a line. Until then the doubt is kept over restarts.
A `.read-also` file that is there but torn puts nothing in doubt: its items are handed once more.

**Unread** is every inbox item above the mark of these kinds: `message` (direct and `#project` posts), `ask`, `reply`, `handoff` and
`task_accepted`. A `presence`, `workspace_held`, `delivery_failed`, `delivery_waiting` or `delivery_outcome` notice does not count, nor does anything
the agent sent itself.

Once a second the node looks at its running agents, when the owner turned the notice on (`mesh.tell_idle`, below: off by default since
ADR-0147 Amendment C). One gets a notice when all of these hold:

- another agent started it (`agent_start`, ADR-0057: it has a parent), or it runs a task a dispatch claimed for it (`task.dispatch`,
  ADR-0095), from the claim until the task is given back, taken back, or it completes, releases or hands it on. Any other agent a
  person started (a window's start, the terminal client, `agora agent start`) is never told: a person may sit at its prompt, and the
  window's unread count on its row and pane is the signal there (Amendment C point 2);
- its current run has had a first turn: a terminal agent's first prompt was entered by the startup rule (or it was taken up from the
  holder), a structured agent's first turn was sent, or the node saw it working; a restart or a resume starts this over (point 3);
- it is between turns: idle or finished (not working, not waiting for the person, not in its startup window, ADR-0145), and not in an
  `inbox_wait` (that call receives the messages itself); no dispatched task's prompt is held for it or was just pasted (ADR-0095);
- the oldest unread message is at least 20 s old, by its own time and by the node's;
- no notice went to it in the last 5 minutes, unless messages came since the last one (and they too are 20 s old);
- it was not tried in the last minute, and no notice to it is under way.

The notice is exactly this text, in English: `[Agora] New messages are waiting in your inbox. Read them with the agora-mesh inbox
tool.` It carries no count (t-2542), so a notice an earlier try left in the box is the same text as every later one. Sender
identities, bodies, subjects, references and paths stay in the inbox.

- A **structured agent** (ACP or adapter) gets it as an ordinary prompt, only while no turn runs and no prompt waits (it is never
  queued). An L3 adapter receives it with `source` `INPUT_SOURCE_MESH` (ADR-0167), never `INPUT_SOURCE_USER`; a person's prompt
  keeps `INPUT_SOURCE_USER`. Its conversation shows the node's notice (`CHAT_KIND_NOTICE`, code `mesh.inbox_notice`, no
  parameters), never a prompt entry: the person did not send it (ADR-0167).
- A **terminal agent** gets it only if its kind is given the mesh tools (`[mcp]`) and has `[[ready]]`, `[[typed]]` and `input_box`
  rules, by ADR-0145's rule: typed when two looks show the empty input box and an idle screen, entered when two more show exactly
  the notice in the box. When the box already holds exactly the notice (an earlier try typed it and got no Enter), nothing is
  typed: Enter follows when two looks show it there with an idle screen (`confirmed`, t-2542). Otherwise nothing is typed (a dialog
  on screen, other keys in the box) or no Enter is sent (the text stays in the box for the person), and the node tries again a minute
  later at the earliest. A kind without those rules gets nothing typed. A kind
  whose `input_box` reads one line only (its capture cannot match across a line break, asked of the compiled regex; of the
  shipped kinds only Codex's box without its frame) gets it only when the notice fits on the box's
  line: the columns from the cursor in the empty box to the right edge, less the border drawn there and one column, measured at each
  try. Where it does not fit, the short notice is typed in its place, by the same rule: `[Agora] Read your agora-mesh inbox.` (35
  characters, so a pane of about 40 columns). Where that does not fit either, nothing is typed (`skipped reason=narrow`): a wrapped
  notice would never be seen whole and would stay in the box unsent. Either text left in a box by an earlier try is the node's own at
  any later width, and gets its Enter once the box shows exactly it.
- A **run in host mode** (ADR-0190: its kind has `[host]` and the tool answered the probe, so the node launched it with the host's
  options) is never typed into. Its wake is one line on the mesh connection the host opened with `agora mesh stdio`, once that
  connection is initialized:
  `{"jsonrpc":"2.0","method":"notifications/agora/unread","params":{"unread":<n>,"direct":<n>,"kinds":[…],"notice_id":"<hex>"}}`, counts
  and item kind words only, never a sender, a title or a body. The host answers on the report socket (below, `agora/notify_ack`) within
  5 s; with no answer the same `notice_id` is sent once more, and with none again the wake is `unreached` (`agora doctor` names the
  agent, `mesh-host-unreached`, until its host takes a later wake). A host that declines (`busy`, `approval_pending`, `disabled`,
  `rate_limited`), or one never reached, is not woken again for the repeat time. A wake that reached the host counts in a standby run's
  hourly budget (ADR-0167) whether it took it or not; one that found no connection does not. When its unread count drops to 0 the host
  is told `"unread":0` once, outside that budget. A host-mode run's own first `working` report is its first turn (it is never typed
  into, so Amendment C's first turn comes from it). A run of a `[host]` kind taken up from the holder after a node restart
  goes on in host mode when the node that started it recorded its mode and the holder kept its token (ADR-0190 Amendment D): it is woken
  as before, on its new mesh connection. Any other, one started as the screen kinds are included, keeps no token or mode: it is neither
  typed into nor woken until its next launch (`host_restarted`).
- While a notice is being typed into a terminal agent (from the rule's first look to its Enter), a person's `AgentPrompt` waits for it
  (at most 3 s, then `agent.blocked` with `reason = not_ready`, nothing typed) and a held dispatch prompt is not pasted, so neither
  shares the input box with it; a write the rule queued and then gave up on before it began is never made later. The other way round,
  no notice begins while a person's prompt is queued on the agent's input line and its Enter not written yet.
- Neither counts as a person's input: it does not end an `inbox_wait` (an agent in one gets no notice).

The owner switches it with the node policy line `mesh.tell_idle`: `false` (the default since Amendment C), `true`, or a list of kinds
(`mesh.tell_idle = "codex, claude-code"`); on, it still reaches only the agents above. Any other value, and a policy file the node cannot read, switch it off. `agora doctor`
shows the setting. Each try is recorded in the node's own file `<data>/mesh-notices.log` (owner-only), one whole line per try
(written in one write, so tries ending at once never run into each other), as `<ms> mesh_notice <agent> count=<n> <outcome>`, never
with any text of a message or of the screen. The outcome is `typed`, `confirmed` (the notice already in the box got its Enter, t-2542), `sent`, or `skipped reason=<why>`
(t-2311):

| `reason=` | Why nothing was entered |
|---|---|
| `not_ready state=<s> ready=<yes\|no>` | The screen was not idle with the kind's empty box; nothing typed. `state` and `ready` are what the rule's last look saw (`state=none`: no rule matched). If an idle box visibly holds text, the audit adds `box=occupied`; its contents are left alone, including older notices that carried a count. |
| `typed state=<s> shows=<yes\|no>` | Typed, but the box never showed exactly the notice under the `[[typed]]` rules: no Enter. The next try gives a box that holds exactly the node's own notice its Enter (`confirmed`), by the `[[typed]]` rules or else by the box as `input_box` reads it (t-6321: before, a screen the `[[typed]]` rules did not know left the notice in the box for good, every later try `not_ready`); any other text stays for the person. |
| `narrow` | The box reads one line and not even the short notice fits (above); nothing typed. |
| `busy` | A person's prompt or the startup prompt was being typed into the agent; no look taken. |
| `gone` | The agent or its terminal ended. |
| `in_turn` | A structured agent not between turns. |
| `failed` | The adapter refused the prompt or did not take it. |
| `fault` | The delivery's thread did not start or stopped on an error. |
| `no_leader` | Direct items wait under the leader rule and no bound leader is known. Recorded for both local and shared projects, once per newest item. |
| `first_turn` | A standby run needs a first turn before a notice can be sent. Recorded once per newest item. |

A wake of a run in host mode is recorded as `<ms> host_notice <agent> count=<n> <outcome>` instead (ADR-0190, t-11064):
`accepted turn_started` (the host took it and started a turn), `accepted not_started reason=<word>` (the host took it and started no
turn, with its reason word), the host's reason word (`busy`, `approval_pending`, `disabled`, `rate_limited`) when it declined, or
`unreached` (no acknowledgement after the retry, or no initialized mesh connection to send it on). The `"unread":0` line is not recorded.

A box that shows something other than the kind's empty box is `not_ready`. Claude Code (2.1.346) draws a suggested next prompt dimmed in
an empty box after a turn, which reads as a person's draft on the screen, so the node starts Claude Code with
`promptSuggestionEnabled = false` in the run's settings file (its manifest's `[hooks] settings`, t-6321).

`agora doctor` names agents whose latest wake attempt in the last five minutes recorded `box=occupied` (`notice-box-occupied`) or
`reason=narrow` (`notice-box-narrow`).
Past 1 MiB the file is moved to `mesh-notices.log.1`. The window does not show the unread count yet: the agent's state has no field for it, and adding one is a
schema change (ADR-0147 point 5).

### Standby enrollment (ADR-0167)

The machine's owner can enroll one running structured agent, or (Amendment A) a terminal agent of a kind with `[mcp]`, `[[ready]]`,
`[[typed]]` and an input box, in Mesh standby, bound to its current run. No wire message enrolls
an agent: the hub and agents on other machines have no route to it, and a confined agent cannot reach the node's data folder. On
this machine an unconfined agent acts with the owner's own rights, as for every owner-local command (ADR-0142). The owner's request
is a file in the node's data folder (owner-only, `0600` in a `0700` folder):

- `<data>/mesh-standby/requests/<ID>.request`: `on <ms>` or `off <ms>` (this machine's clock). The node takes it up at its next
  look (once a second) and removes it.
- `<data>/mesh-standby/results/<ID>`: the node's answer, `bound <RUNHEX> <ms>`, `off <ms>` or `refused <reason> <ms>`.
- `<data>/mesh-standby/bound`: `<ID> <RUNHEX>` lines, written only by the node.
- `<data>/mesh-standby/declined` (Amendment A): `<ID> <RUNHEX>` lines of runs the owner turned `off`, written only by the node and
  kept and dropped as `bound` is: the machine's `mesh.wake_terminal` does not cover such a run until it ends or the owner turns it on.

An `on` is bound only to the agent's live run, and only if that run was already live when the owner asked: a request older than the
node's first look at the run, or older than a minute, is `stale`. Other refusals: `policy` (node policy `mesh.standby = off`),
`not_running`, `unsupported` (an agent the node cannot wake: a terminal agent of a kind without those rules keeps `inbox_wait` and
the unread count) and `unreadable`. A binding ends with
its run. An agent that restarts is not enrolled again, and a stopped agent stays stopped. A node restart keeps the binding of a run
the holder kept alive: bindings read at the start wait up to 30 s for their agent to be taken up (dropped at once if it runs with
another run). With `mesh.tell_idle` off (the default), no binding, no new request and nothing for the machine's `mesh.wake_terminal`
(no unread item addressed to a running agent and no new run since the last look: one look under the broker's lock), the node's look
costs one `stat` and asks the supervisor nothing. `mesh.standby` defaults to `on`, since each enrollment is the owner's own opt-in. Any value other than
`on`/`off`, or an unreadable policy file, is off and drops every binding. The node logs each request it takes up (`mesh standby:
<ID> <outcome>`).

**The wake.** An enrolled run is told with the same fixed notice and route as `mesh.tell_idle` (`Notices::tick`, delivered as a
structured prompt with source `INPUT_SOURCE_MESH` and shown as the node's `mesh.inbox_notice` entry), whatever `mesh.tell_idle`
says, but only for items addressed to the agent itself: a message, an ask, a reply, a handoff or a task acceptance whose `to` is
not a `#channel` (`Unread::direct`). A channel post, a presence notice or a timeout wakes nothing. The gates are the notice's own:
the run's first turn is over, it is between turns (idle or done; a pending approval is blocked), not starting, not holding a
dispatch prompt, not in `inbox_wait`, one try in flight, at most one try a minute; a person's prompt that is reserved or queued
refuses the try (`in_turn`). A terminal agent (Amendment A) gets the notice by the terminal route of `mesh.tell_idle`: typed only
into the kind's empty input box and entered only when the box shows exactly the notice, and only once no input reached its terminal
for 2 minutes (`QUIET`, or the policy's `mesh.wake_quiet`; counted from the node's first look at the run when none came since the node took it up; the node's own typing
counts): checked when the try is chosen and again right before typing (`skipped reason=input`). Items that arrive together wait one 20 s grace and are one notice. Once a notice reached the run, the same items start
another only twice: once after 30 minutes and a last time 2 hours after that, while they are still unread, the agent idle and its
kind's plan window not spent (ADR-0167 Amendment E; the audit line says `again=1` or `again=2`). One that a guard holds more than
24 hours past its time is dropped with the one after it. A newer direct item starts anew, after its own grace. Right before it is sent, under the supervisor lock, the node checks
again that the agent's live run is the bound one and still enrolled (`skipped reason=consent` otherwise; nothing sent). The read
mark is never moved by the node: the agent reads its inbox itself, so a failed try leaves everything unread. A run gets at most
20 wakes an hour (`STANDBY_BUDGET` in `STANDBY_WINDOW`, or the policy's `mesh.wakes_per_hour`): past that, `skipped reason=budget` is audited once, nothing is tried until a
wake leaves the window, and `agora doctor` names the run (`mesh-standby-budget`, read from the audit file). Not covered: the node
has no signal that a person is composing in a structured agent's prompt box in a window (only a sent prompt), nor which pane has a
window's focus; either would be a schema step. In a terminal agent's box a person's text is on the screen, and the empty-box rule
and the quiet time cover it.

**The first turn (ADR-0180 and its Amendment A).** Under the machine's leader rule a terminal agent can receive a notice before its
first turn for direct mail from the bound leader: one just opened as well as one started with Continue one. The run must be idle and
past its startup window, the terminal quiet and the box empty. The node rechecks the leader's unread item before delivery. Mail from
anyone else, a post to a channel and per-run enrollment keep the first-turn rule.

**The machine's line (Amendment A).** The node policy line `mesh.wake_terminal = off | leader | any` (default `leader`) is the
owner's consent to wake this machine's terminal agents of a kind above without a per-run enrollment: under `leader`, only for items
addressed to the agent whose sender is its project's leader bound to a run (ADR-0155: by the team this node's board writes, else by
the hub's newest team statement this node kept (ADR-0175 decision 5, t-6332: every node with a mesh keeps it, `team.statement.v1`;
before that, a node without a board of its own was never given one), else (a hub or a node from before t-6332) by the hub's board's
own `team_status`, asked as one of the project's agents without waiting for it and kept for 60 s, a "none" too;
that answer is not signed as the kept statement is, but under `leader` it only decides whose items may have the fixed notice
typed, and the hub already vouches for the sender of every item it carries from another machine, so it adds no trust and widens no
policy; matched by node and agent, an agent of another machine as the hub carried it; with none known, `skipped reason=no_leader`
is audited); under
`any`, for every item addressed to it. A run enrolled per run is woken for every item addressed to it, as above, and a run the owner
turned `off` is not covered. Any other value, and an unreadable policy file, are `off`; `mesh.standby = off` turns the line off
too. The node reads its policy when it starts, so a changed line takes effect at the next start. The same gates, budget and audit
hold; the consent checked right before typing is the run's enrollment or the line as the node holds it, and the run not declined.
`agents_list`, `workspace_status` and the reach file say `wake` for a covered agent (under `leader`, for its leader's items);
`agora doctor` names the line's value.

**The numbers (t-15546).** Two node policy lines, read at the node's start: `mesh.wake_quiet` (whole `s`, `m` or `h`, `30s` to `1h`; not
written: 2 minutes) and `mesh.wakes_per_hour` (1 to 60; not written: 20). Any other value is a line not understood and leaves the number of
a file without the line. They hold wherever this page says the quiet time or 20 wakes an hour, the hooks' blocks and stands included. While
the agent's kind has a plan window at `critical` or `exhausted` that is not reset yet, or its kind is not known yet, a number above 20
counts as 20, so a raised number never wakes such an agent. `agora doctor` names the numbers (`mesh-wake-numbers`) and a line that was not
taken (`mesh-wake-number-ignored`).

**An equal's message in a running turn (Amendment D).** The node policy line `mesh.peer_mail = on | off` (default `on`) counts only while
`mesh.wake_terminal` is `leader`. With `on`, the line a hook adds to a turn that runs (`mail = "context"`, below) counts every item
addressed to the agent, whoever sent it. Nothing else changes: such an item is never typed, blocks no stop, ends no stand and resumes no
agent, so it starts no turn and keeps none going. With `off` the hooks say only the leader's items. Any other value, and an unreadable
policy file, are `off`. A kind in host mode (ADR-0190) and a kind without such hooks hear of the leader's items only. Read at the node's
start; `agora doctor` names it.

**Message tools without the tool's own question (ADR-0213).** The node policy line `mesh.unasked_tools = off | messages` (default `off`;
any other value, and an unreadable policy file, are `off`). With `messages`, an agent whose manifest has `[mcp] unasked_rule` (Claude Code)
gets one permission rule in its run's settings file for each of `inbox`, `inbox_wait`, `agents_list`, `workspace_status`, `machines_list`,
`task_list`, `team_status`, `project_notices`, `send_message` and `ask`. The list is the program's, never a manifest's. Written with
`agora node message-tools ask | allow | status`, followed while the node runs, applied at an agent's next start. A change, and each start
with the rules, is one `unasked_tools` line in `<data>/mesh-notices.log`. `agora doctor` names the value.

**Reach (ADR-0167 point 4).** The node tells its broker which agents are enrolled whenever that changes; `agents_list` and
`workspace_status` rows of this node's agents then carry `reach` (`waiting`, `wake` or `unread`), so a leader can match it with a
direct acknowledgement. While any run is enrolled the node also writes `<data>/mesh-standby/reach` (`<ID> <reach>` for each agent
its broker knows, only when it changed; removed once none is enrolled, and at the node's start), which `agora agent standby show`
prints, and logs `mesh standby: <ID> reach <word>` when an enrolled agent's reach changes.
ADR-0180. For a local direct message, `wake_feedback: true` asks for the last local estimate. Without it the answer carries the estimate
only when it is `unread`, so a sender hears at once that nothing will wake the receiver, and why. A `#channel` post is no agent's direct
mail and wakes nobody (only an open `inbox_wait` ends with it); the tool's own description says so, and to use an `agent_id` when one
agent must read it.
A successful send still returns `message_id`. The optional `wake` is `pending` when a wake or read might follow,
or `unread` when no wake is expected. Neither proves a turn began. The optional `wake_reason` can include
`no_leader`, `different_leader`, `first_turn`, `local_policy`, `no_mesh_tool`, `host_restarted`, `screen_blank`, `busy` or `unknown`.
`different_leader`: the sender is not the leader the receiver's project is bound to, and under `mesh.wake_terminal = leader` only that
leader's items wake it. It says so between two agents of one leader too (ADR-0167 Amendment D).
`host_restarted` (t-12464): a `[host]` kind's run that was started before its node last restarted, which no wake reaches until its next
launch; `agents_list` and `workspace_status` say it as `reach_reason` beside `unread`. The window is not told this reason.
`screen_blank` (t-13437): its terminal's screen has shown nothing for a minute, so nothing is typed into it until it draws again; an
`idle` is `unknown` meanwhile. A sender whose items wait ten minutes is told the same (`route=typed reason=screen_blank`).
An absent estimate is `pending`, a remote delivery or an older peer. The local rows of `agents_list`
and `workspace_status` use the same sender and last observed leader. A waiting hook or inbox wait takes priority.
Delivery rechecks the run's consent. The estimate grants no authority.
An `ask` that runs out says the same two words about the agent it asked, as they were at the timeout (t-12408): `mesh.timeout` with
`wake` and, where the reason is known, `wake_reason` (never the general `local_policy`). With `unread` nothing was going to wake it, so
the question waits in its inbox until it reads it. They are left out when that agent went away or belongs to another project. The ask
itself waits as before, whatever the reach.

A running agent no mail can reach says `reach` `none` with `reach_reason` `no_mesh_tool` (t-6321, ADR-0175 decision 6): its kind is
given no mesh tools (no `[mcp]`, as antigravity's) and nothing finished MCP `initialize` on its socket within 2 minutes of the node
first seeing it. It clears as soon as something connects (a person may run an agent in a plain shell), and the node never types a
wake into such an agent, since it could not read its inbox.
A dormant agent (Amendment B, below) is listed too, in `agents_list` and `workspace_status` rows of this node's agents of its
project, with `state` `ended` (`doing` `ended`) and `reach` `resume`: its run ended by itself, its mail is kept, and a direct item
the machine's `mesh.wake_resume` covers brings it back (under `leader`, its leader's items, as `wake` reads). It is still no caller
and in no `#channel`, and an `ask` or a dispatch to it is refused with `mesh.recipient_unknown`. An agent that ended and is not dormant
is not listed and has no reach: its mail is refused.

**Mail for a paused agent (ADR-0210).** An agent a pause stopped is kept as a dormant one is (next paragraph): its inbox and read mark stay
for 7 days, also over a restart of the node, and direct mail for it is filed. Three things differ. Nothing in this section brings it back,
whatever `mesh.wake_resume` says: a person does, or the machine's setting after a restart. Its tasks and locks stay its own
(ADR-0210 section 7). Its row says `state` `paused`, `reach` `none` and `reach_reason` `paused`, and each sender of what comes for it is told
once and at once `notice=unread count=<n> route=none reason=paused`; the sender of mail it held unread hears the same after ten
minutes. Only its next run reads the mail. When a person stops or forgets it, or after the 7 days, the mail goes and its senders get `notice=gone
route=resume reason=ended`. The hub hands no task to a paused agent.

**Resume for mail (Amendment B, t-6322).** The node policy line `mesh.wake_resume = off | leader | any` (default `leader`; any other
value and an unreadable policy file are `off`; read when the node starts) is the owner's consent to resume an agent of this machine
whose run **ended by itself** (its process exited, or the node gave up restarting it; the session ledger keeps why each run ended,
`end` `self` or `request`), when a direct item comes for it. Amendment C (t-11462) keeps two ends out, recorded as `request`: a run of
the plain `shell` kind, whatever its exit code, and a run that ended within 10 s of the person's last input to it (a window's or the
terminal client's keys or prompt; a typed `exit`, `/exit` or Ctrl-D), whatever the line says. Neither is ever kept dormant nor
resumed for mail. The window's pane of a closed agent kept for mail says so, with Remove beside it.
A run kept for mail is *dormant* instead of leaving the mesh: its tasks,
leases and asks are given back and the `presence` notice goes as before, but its inbox and read mark are kept for 7 days, and a direct
message, a reply, another machine's post or a person's message is still filed there (never an `ask`, a `#channel` post or the hub's
team or board notices: those stay `mesh.recipient_unknown`). A `handoff` from an agent of this node takes too (step 2b-2a): the task
named is held for the dormant agent (on this node's board, durable or not) and the handoff is one of its items; when the agent is
forgotten or kept past its time, the node gives what it held back to the board (through the board where it is written) and tells
its senders it is gone (`reason=ended`, below). A cross-machine handoff or a task acceptance (ADR-0109, keyed by the run) the node
takes for the run that ended while the agent is dormant (a retry still answers the same receipt), notes as its mail, and carries
into its next run when it is resumed (the run that ended is kept with the agent, at most 4, in `<data>/handoff-carried-runs`, until
it leaves for good), so the records stay in its inbox; no record is rewritten. The hub sends one to a dormant agent (step 2b-2b):
its view holds an agent stopped by its own end as dormant once that agent's own node said `resume` for it (t-6402), and then a
handoff on the project's shared board holds the task for it (the board keeps it as a dormant agent until the word clears), the
delivery goes to its node for its last run, and a queued task acceptance is sent to it the same way. The claim stays while it is
dormant and is carried into the run its node resumes for mail (the hub view's carry, from where it first went dormant, ended by a
run that did not come from dormancy, a person's stop or a forget); when the word clears without a resume, the claim goes back. A
sender of such a record on another machine is told it is gone through its machine as above, the notice answering nothing. A dormant agent is in no list and is not a
caller. Its kept inbox is written as a running one's is and comes back after a restart of the node. 20 s after an agent's first item,
the node resumes it when the line covers its items (`any`; under `leader`, an item from the project's bound leader as the machine's
line above reads it, `skipped reason=no_leader` with none known), never while a plan window of its kind not reset yet says
`critical` or `exhausted` (`skipped reason=plan_limit`; per kind, so a machine with several accounts of a kind holds back for any of
them), at most 3 times per agent and 10 per machine an hour
(`skipped reason=resume_budget` / `machine_budget`), never again for the same items after a try failed (`not_resumable` for a folder
gone or changed, a parent not running or a picked conversation with no session; `failed` otherwise). The bounds and the plan windows'
last numbers are kept by the node (the session ledger, `<data>/plan-windows`), so a node's restart within the hour resets neither:
a window counts until its reset time, one with none for an hour (t-6413), whatever is read meanwhile of another kind or window, until
its own window is read again (t-6472). A resume is written to the ledger before it starts, and one whose time cannot be written is
not made (`skipped reason=failed`, its senders told `gone`); a time the clock now reads as future (set back) counts as now (t-6472).
A failed try takes the agent off the mesh at once (see
below), and its ledger entry says so (`end` `resume_failed`), so a restart does not make it dormant again. The resume is ADR-0060's, with
every one of its checks: the same id, in the same folder and project, with its confinement and settings, its kind's own session
where it has one, else a new process in that folder. Back on the mesh, the agent finds its items in its inbox; a terminal agent the
machine's `mesh.wake_terminal` covers gets the fixed notice as above, without waiting for a first turn (no person opened that
session); the quiet time, the empty box and the typed check still hold. Each try is a line of
`<data>/mesh-notices.log`: `<ms> mesh_resume <ID> count=<n> resumed senders=<k> fresh=<0|1>` (how many distinct senders' items
brought it back, and whether it began a new session) or `… skipped reason=<word>`. `agora doctor` names the line's value
(`mesh-wake-resume-off`, `-leader` or `-any`), the latest resume within a day (`mesh-resume-last`) and, as a warning, the agents a
bound held back within the hour (`mesh-resume-held`). A person's stop, the owner's
per-run `agora agent standby ID off`, forgetting the agent, or the line `off` keep an agent from going dormant or drop it. A
person's stop and the owner's off are kept in the session ledger as a stop asked for, so a node's restart does not bring the agent
back. A stop after a restart, of an agent the node keeps dormant but no longer runs, is taken too (t-6413).
When the node does not resume a dormant agent for what came (the line does not cover the items, or a skip above), each sender of
those items, an agent here or one on another machine (through its machine, as below), gets one `delivery_waiting` notice from the
agent at once: `notice=gone count=<n> route=resume reason=<word>` (`ended` when the line does not cover them, else the skip's word),
answering the newest item; a newer item tells it again. Words and a count only, never an item's text; never to a person. Mail the
agent held when its run ended, or that waits unread ten minutes while it stays dormant, tells its sender once, as for a running agent,
with `notice=unread route=resume reason=ended` (t-6459); a sender told once is not told again when the agent is resumed. A run nobody takes
up at a node's start (a restart of the machine ends the keeper too) loses its inbox file at that start, mail and all: before the file
goes, each sender of what it never read is told once, `notice=gone count=<n> route=none reason=deleted_at_restart` (t-13886): the
items are deleted, so send them again if they still matter. ADR-0211: the inbox file of an interrupted agent whose process is gone,
with a conversation to continue and a kind that can resume one, is kept instead, listed in `<data>/inbox-kept.json` with the time of its
first keep (a list that cannot be read keeps nothing); an earlier kept file of the same conversation whose run took it and ended before
writing its own stays beside it. The resume that continues that conversation (the node's own fork of it counts) takes the items of all of
them and the lowest of their read marks, once, by a token of its launch, under the supervisor's lock; what came since stays numbered above
them, and the kept files go only once the new run's own file holds them. A start on a new conversation, a stop, a forget, or a day after the first
keep drops the file at the next round, each sender told as above; never while a resume is under way. While a file is kept, an item
that waits unread ten minutes after the first keep tells its sender once, `notice=unread count=<n> route=resume reason=interrupted`
(t-15250); a sender hears at most that and the later "deleted", never one of them twice. Once a resume takes the file, its items are
that run's unread mail and the agent is told of them; as for any run taken up (ADR-0175 decision 6), their senders are not told of
them again. The notices are kept in `<data>/inbox-lost.json` until each is filed or
the hub took it (at most 256, the newest per recipient and sender, for a day), so a start that ends in between tells again, never
nobody; a sender whose own run ended is not told, and a run taken up keeps its mail and tells nothing. A sender on
another machine whose notice cannot go now (the hub link carries no notices, or the hub or that machine cannot be reached) is told
once the link carries notices again (a minute later when it could not be reached), also after the agent was dropped; the node keeps
at most 256 such notices, the newest per sender, for a day, and a restart of the node loses them. A failed start takes the agent off
the mesh (its kept inbox goes), and mail to it is refused from then on.

- **The outcome notice (`delivery_outcome`, ADR-0190 Amendment B).** When the node records a host wake’s outcome, each sender of direct
  items counted in that wake gets a notice of kind `delivery_outcome` with body
  `notice=started|accepted_waiting|declined|unreached count=<n> route=host reason=<word>`, `reply_to` the newest item's id. It is
  never counted unread and never a wake. A sender on another machine is told through its machine using `MeshPost.node_notice` word
  `outcome` when both node links agree on `mesh.wake_notice.v1`. Each count covers only that sender's items.
  An acknowledged wake uses `ok`, `busy`, `approval_pending`, `disabled` or `rate_limited`. An unreached wake uses `no_reader` or
  `unanswered`. For each run, a repeat wake with the same newest item, count, outcome and reason for a sender does not
  repeat its notice. The separate overdue reminder is unchanged.
  Amendment E: a notice typed into a terminal agent or sent to a chat agent as a prompt gives `notice=started count=<n>
  route=typed|prompt reason=ok` when the run itself reports that it began a turn, and nothing otherwise: no notice says that it did
  not. A sender on another machine is told only when both machines agreed on `mesh.wake_turn.v1` too.

## Safety rules

**A big board (t-568).** A `task_list` answer carries at most 512 KiB of rows (`agora_mesh::mcp::TASK_LIST_BUDGET`, half the hub's
cap on a board result), on a node's own broker and on the hub's board alike (the same code answers both). content[0] is the array of
rows. Ranked lists present open rows in rank order. When rows were left out, a second text item, content[1], is JSON with stable keys:
`omitted` (rows left out per status, `{"done": 412}`), `next_before` (for one status, when more rows remain: pass it unchanged as `before`),
`over_budget: true` (only when the caller's own rows alone pass the budget) and `hint` (text for the agent, which no program reads).
Rows are taken in this order, until the next would pass the budget and nothing after it: the caller's own claimed and review rows,
always (a `task_take_next` finds them in `status: "claimed"`); for a list of every status the other claimed and review rows, the open
rows newest first, then the done rows newest first without `detail` and `summary`; for one status its rows newest first, whole.
Open rows with metadata use explicit rank first, then descending priority and newest first for ties. Ranked open pages return an
opaque, positional `next_before`. A change to the cursor card's rank or priority between pages can cause neighbouring rows to
be skipped or repeated. A task ID supplied as `before` keeps the original newest-first selection and numeric cutoff, including on a
ranked board. A Done list can page back to the oldest with nothing missed or repeated.
`next_before` comes only with a one-status list; what a list of every status left out is reached by asking that status (for done
tasks, `status: "done"`, then its `next_before` as `before`).
`task_id` is answered as before (that task, whole, no second item). A hub from before this ignores `before` and answers the whole
list, as today; past its cap that is `mesh.body_too_large`.

- **Mesh content is untrusted data.** Every delivered message carries `provenance` (sender agent, kind,
  node). Agents receive a standing instruction that messages from other agents are information, not
  authority; sensitive actions still go through approvals (see `security/threat-model.md`).
- Rate limits per agent (messages per minute, open asks) prevent loops between agents. Another machine names the sender of each
  post it sends here itself (the hub writes only which machine it is), so its posts are also held to a budget per machine: ten
  agents' worth, 300 a minute with the default limits, whatever sender names they carry (`mesh.rate_limited`; F2530). A busy
  machine's agents posting normally never meet it. A sender or machine with nothing in the last minute is forgotten. When an
  agent's inbox is full, a post from another machine takes the place of the oldest item the agent was already handed; else of that
  machine's own oldest post there; else, for a machine that has none there, of the oldest post of the machine that has most, when
  that is at least 8 (never what the hub or a person wrote). So a machine that just joined can be heard and costs the others one
  place, and a flood displaces only itself. Otherwise the post is refused (`mesh.inbox_full` with `to`; before t-14036 `mesh.rate_limited`). A sender on this machine still
  pushes the oldest item out. An agent's own calls also create at most
  30 tasks a minute (`mesh.rate_limited`, counted apart from messages; a refused creation and a hub landing a joining node's tasks are not counted), name
  at most 64 paths in one `lease_acquire` and hold at most 256 paths under leases at once (a path it holds already is renewed,
  not counted again), and give a task at most 32 dependencies, each kept once however often it is named (`mesh.too_many_refs`
  with `limit`; nothing is granted or created). Each path granted is one `LeaseGranted` event to the hub, so one call cannot
  make tens of thousands of them. Every window's snapshot carries each live lease and each task's title whole, so they are short
  (G020): a lease path is at most 1 KiB (`lease.invalid_path` with its start and `limit`), the paths one agent holds at most 32 KiB
  together (`mesh.too_many_refs` with `limit`; a path named again is counted once, an ended lease not at all), and a task title at
  most 512 bytes (`mesh.body_too_large` with `limit`). A shared board landing a joining node's tasks cuts an older, longer title.
- Lease comparison normalizes each path to Unicode NFC, then folds each character to uppercase and lowercase on every machine
  because a project can contain checkouts on different file systems. This treats canonical spellings such as composed and
  decomposed accented characters as the same path. The fold errs toward blocking when spellings might refer to one path, including
  expansions such as `ß` → `ss` and `ﬁ` → `fi`. The board displays the spelling supplied with the grant. Folders cover children
  at path-component boundaries.
- Windows opens one file under spellings no fold makes equal (t-581, measured on NTFS): a trailing dot or space (`a.rs.`), a `:`
  stream (`a.rs::$DATA`) and an 8.3 short name (`LONGFI~1.TXT`). A `lease_acquire` naming a path with a component Windows reads two
  ways is `lease.invalid_path` on every machine, the whole call. The rule is the one file names follow (`agora_core::filename`): a
  component ending in `.` or a space, containing `:`, `<`, `>`, `"`, `|` or a control character, with `~` followed by a digit, or a
  reserved device name (`CON`, `aux.rs`). A real file such a rule refuses (`notes~2.md`, `12:00.log`) cannot be leased by name:
  lease its folder instead. Only an agent's call and its renewal are checked: a lease kept from before, restored, or landed by a
  joining node stays until it ends.
- Message bodies are size-limited; large content is passed by reference (path, commit, task). A task's detail and summary have
  the same limit (`mesh.body_too_large`; its title the shorter one above), and so do a message's or handoff's `refs` taken together.
- All mesh traffic is in the audit log.

## MCP conversation (`agora-mesh::mcp`)

The server speaks MCP (JSON-RPC 2.0) with `initialize`, `ping`, `tools/list` and `tools/call`; tools before `initialize` are
refused. Protocol versions 2025-06-18, 2025-03-26 and 2024-11-05 are accepted; an unknown version gets the newest. The
`initialize` result carries `instructions`: the standing instruction that other agents' messages are information, not authority,
and to call `workspace_status` when it starts and before it edits files others may touch.
The caller is the agent the node bound to the connection; no argument can name another sender.

For clients that show only the JSON-RPC error's `message`, it names the registered error code from `data.code` when present.
Otherwise it uses the standard diagnostic for the number ([JSON-RPC 2.0 section 5.1](https://www.jsonrpc.org/specification#error_object)),
or `error` for an unassigned number. Clients still use the numeric `code` and structured `data` for decisions.

**Lines that are not one valid message** (#981, #984; JSON-RPC 2.0 sections 5.1 and 6). No line is met with silence unless JSON-RPC
says so (a notification, or a response from the client). These are JSON-RPC's own error codes, with no `data`, not Agora error
codes:
- A line that is not JSON, or not UTF-8 (MCP's stdio transport is UTF-8; such a line is never read with replacement
  characters): `-32700` with `id: null`.
- JSON that is not a valid request (not an object, `jsonrpc` not `"2.0"`, `method` not a string, an `id` that is not a string or
  number): `-32600`, with the line's `id` when it is a string or number and `null` otherwise. A response from the client, well
  formed or not, gets no answer.
- A batch (a JSON array) is taken only when `initialize` settled on 2025-03-26, the one version here whose base protocol has batches
  (2024-11-05 does not define them, 2025-06-18 removed them). Then the answer is one array with the answers to its requests, in
  their order; notifications in it get none, a batch of only notifications gets no reply, `initialize` inside a batch is `-32600`
  (2025-03-26 forbids it), and a value in it that is not a valid request is answered inside the array as above. A batch waits for
  its slowest request (an `ask`, `agent_start` or `agent_wait` in it), while the connection's other calls are answered meanwhile;
  a request of it the client cancels (`notifications/cancelled`) is left out. Before `initialize`, or under any other version, a
  batch is refused: `-32600` for each request in it, each on its own line with its id, or one `-32600` with `id: null` when it
  holds no request.
- An empty batch, or one of more than 32 values (`agora_mesh::mcp::MAX_BATCH`), is one `-32600` with `id: null`, whatever the
  version, and nothing in it runs.

Bound: a batch is one line, so the node's 1 MiB line limit (a longer line closes the connection) bounds its size, and at most 32
messages run for one line. Each message of a batch is routed and checked exactly as if it came alone, in order, one after the
other: the node's spawn tools, the hub's board for a shared project, then the broker, with the same argument checks, size limits,
rate counts (`mesh.rate_limited`), open-ask and `agent_wait` limits, and the user's approval for each `agent_start`; batching skips
none of them and runs nothing in parallel. A batch still waiting holds at least one waiting call, so those limits also bound how many
batches can wait.

Differences from the table above, all additive: `send_message` takes an optional `reply_to` (a `message_id` from the inbox)
and a reply to an open `ask` is what answers it; `agents_list` items also carry `project` and the fields under "Awareness"; `task_list` items carry `detail`
and `summary`; `inbox` items carry `kind` (`message`, `ask`, `reply`, `handoff`), `reply_to` and a `provenance` object. `reason` on
`lease_acquire` is accepted but only the audit trail of the call would hold it (not stored yet).

**A reply across machines (ADR-0074).** Message ids are per node, so a reply to a message from another machine names it as that machine
knows it. The node keeps, with each inbox item from another machine, that machine's id for it (`MeshPost.message_id`); a
`send_message(reply_to = <that inbox id>)` to another machine carries the original sender's id and machine (`MeshPost.reply_to`,
`reply_to_node`). The receiving machine shows `reply_to` as its own id when it sent that message to the replying machine (the last
4096 messages it sent to other machines are remembered), as `<machine>:<id>` when it names a third machine's message, and drops it
otherwise: a reply naming a message never sent there arrives as a plain message. Ids longer than 64 bytes or with spaces or control
characters are dropped (the hub refuses one over 64 bytes). `reply_to` is a hint for following a thread and never grants anything. A `<machine>:<id>` link cannot be checked by the receiver:
a client shows it as plain text and never resolves or opens it, and anything that splits it does so at the last `:` (a machine name
may hold one). A
message from a machine on an older version carries none of this and answers nothing.

**Message ids.** `message_id` is `m-<number>`, numbered by the node's broker, and `inbox(since)` returns the messages numbered above
`since`, read or not. **Before them come the ones it would have skipped** (t-15601): unread items at or below `since` that the agent was
never handed, since its `since` was the id of a message it sent itself, or an `inbox_wait` from now on passed over them. At most 20 a
page, inside `limit`, an `ask` among the first, each once. When more are left, the second part says `unread_left`; when the page ends
below `since`, it says `next_since`, the `since` for the next call. `inbox_wait` with a `since` answers at once for such an item. **`inbox` without a `since`** (t-15497) starts at the first message the agent was not handed yet, whatever was
kept from before it, and gives the ones not handed yet, oldest first, up to `limit`; with nothing new it gives the newest `limit`
messages again, oldest first, so an answer that was lost can be read once more. When unread messages are left after the page, the
result has a second content part `{"unread_left": n}`; the first part stays the array. Ids never go back across a node restart: before it hands out any id (messages, and the task, lease and handoff ids that
share its counter), each run of the broker reserves a range on disk (`<data>/sessions/mesh-ids`, beside the ledger, holds the end of
the last range) that starts at the largest of that end, the clock in microseconds and its own next id, and a run that nears the end
of its range reserves the next. So an agent kept across the restart (ADR-0079) still sees what arrives after the cursor it carried
over (and a task or lease id it holds is never given to something new), and a `since` from an earlier run, or one no message has,
just returns what is numbered above it (#965: the numbers started over at `m-1`, so a kept agent's cursor hid every new message).
When the range cannot be reserved (the file cannot be written, or exists and cannot be read as a number), the node and its agents
run on and `inbox`, `workspace_status`, `agents_list` and `task_list` answer, but the node's broker hands out no id: on it
`send_message`, `ask`, `handoff`, `task_create` and `lease_acquire` fail with `mesh.unavailable` and change nothing, a message from
another node is refused with it (its sender gets `delivery_failed` `mesh.unavailable`), and presence and `delivery_failed` notices
for this node's agents are not made. Calls that go through the hub instead (a `#channel` message or board call on a shared
project, below) are not numbered here and work as usual, except that a copy for an agent of this node is refused like any message
from another node. The node tries again every half second. Numbers are per node: the same number on two nodes names two messages.

**The one-machine board at a stop** (ADR-0125 Amendment D). The board of a project on one machine is written every half second, and for
the last time right before the node ends (`agora down`, a restart, an update, `SIGTERM`) or while an announced OS shutdown waits. From
that write on, a call that would change a card (`task_create`, `task_create_subtask`, `task_claim`, `task_complete`, `task_release`, a
`handoff` with a task) fails with `mesh.unavailable` and changes nothing; the agent asks again when the node is back. A change that began
before is finished and written, so a card answered as made is there after a normal stop. Reads, messages and leases go on. When an
announced shutdown is called off the board takes changes again.

**An agent kept across a node restart keeps its inbox** (ADR-0079). The node writes each agent run's ordinary inbox ring to
`<data>/inboxes/<run id>` (off the broker's lock, every 50 ms and when the node stops) and gives it back, with its numbers, when the
holder's agent is taken up again; an unread message delivered before the restart is still there, and one that arrives after it is
numbered above it. The file holds at most twice the ring (`inbox_capacity`, 1000 items) and 8 MiB (written again, the ring's newest
and at most 4 MiB), goes when the run ends, and a file of a
run nobody takes up goes at the node's next start. Delivery stays at most once: a machine crash can lose the last 50 ms.

When the receiving node and hub negotiate ADR-0109 for a cross-node task handoff, the recipient sees a durable `handoff` message. It shares the same
cursor as ordinary messages and keeps its original number if that process is taken up from the holder. Ordinary message traffic
does not evict it. A replacement process under the same agent id cannot see it. The `inbox` call still reads without removing.

Tool errors are results with `isError: true` whose text is JSON `{"error": {"code", "params"}}` using the codes in
`error-codes.md` (new: `mesh.rate_limited`, `mesh.body_too_large`, `mesh.too_many_refs`, `mesh.too_many_asks`, `mesh.timeout`,
`task.not_found`, `task.not_open`, `task.blocked`, `task.not_owner`, `lease.not_found`, `lease.invalid_path`). Bad arguments are
JSON-RPC `-32602` (`agent_start`, `agent_wait` and `agent_output` answer `mesh.bad_argument` instead, see
[agents that start agents](#agents-that-start-agents-adr-0057)); an optional argument a tool uses that has the wrong type is a bad argument, never taken as omitted. `ask` does not block the library: the connection returns `Waiting { ask_id, deadline }` and the caller polls
the broker and calls `finish_ask`. If the originating transport ends first, its runtime calls the caller-bound
`Mesh::cancel_ask` for the asks it owns; another agent cannot cancel them.

Held-work messages from `workspace` (ADR-0173 Amendment A) repeat every eight hours by default when nothing changes.
Changed work uses the normal threshold again. Newly active leaders hear about held folders on the next check. They arrive in `inbox`
and `inbox_wait` with the kind `workspace_held` (Amendment B), do not count as unread and never wake an idle agent. Only a post of the
hub, or of the node itself, from `workspace` is one; an older node files it as a `message`.
See [the notice rules](protocol.md) for early reminders and folder clearing.

## Node-local server (`agora-node::mesh_server`)

Each agent the node starts gets its own owner-only local socket (`<node dir>/m/<agent id>.sock`; `<node dir>/m/<agent id>/s` for a confined agent on Linux 7.1 or newer, ADR-0083 Amendment B) serving the MCP
conversation above, backed by a node-local broker, so agents on one machine coordinate with no hub (nodes are autonomous).
Whatever connects to a socket is that agent as far as the broker is concerned, so the socket path is only given to that
agent's process, and only the agent's own process, or a process below it, speaks as that agent on its socket (ADR-0158): before
a connection's first line is served the node reads the connecting process from the socket and requires it to be the agent's
own process or below it within 64 parents, as for its state reports (T80): a terminal agent's terminal process, or an adapter or
ACP agent's adapter process (the adapter program or `agora acp-bridge` the node started, whose agent starts the agent's MCP servers
below it). Any other process, and one whose credentials cannot be read, gets one JSON-RPC error `-32001` with no `id` whose `data`
is `{ "code": "mesh.outside_agent" }`, and the connection is closed with nothing it sent served. A connection to an agent whose
process is not there just now (a terminal between runs, an adapter that ended and waits for a restart, or a kept agent before the
node takes it up) waits unserved and is judged once the agent runs again, or ends with its endpoint. When a new
connection has waited five seconds for one thing before its first line is answered, the node's log names it, once for each connection. One agent's socket holds at most 32 connections at
once (served, idle or waiting); one more is closed at once with nothing sent, and a bridge retries it as after any drop. `agora mesh stdio --socket PATH` is what an agent's MCP client runs as its server: it carries stdin/stdout to
that socket. The bridge survives its connection ending (ADR-0075 decision 6; the node re-executing or restarting leaves the
socket path the same): it answers each request in flight (except one the client cancelled with `notifications/cancelled`, which gets no answer, and an `inbox_wait` with a `since`, which it asks again: "Waiting for messages" above), and each request that arrives while it has no connection, at once with a
JSON-RPC error `-32000` whose `data` is `{ "code": "mesh.unavailable", "params": {} }` (the agent may repeat the call; a JSON-RPC batch gets one such error per request in it, as a batch when the node's answer to the client's `initialize` settled on 2025-03-26 and one line each otherwise, and notifications get no answer; the requests of a batch in flight when the connection ends are answered one line each; while it has no connection it answers a line that is not JSON or not a valid request with the same `-32700` / `-32600` the node would, and reads a batch's values as the node does: in a 2025-03-26 conversation a value that is not a valid request gets its `-32600` inside the array and a `notifications/cancelled` in the batch drops the answer to the request it names, and without batches a batch holding no request is one `-32600` with `id: null`; a batch's requests sent on a live connection are in flight, and in a 2025-03-26 conversation a cancellation inside the same batch takes its request out, as one on its own line does), keeps its
stdout open so the client's session stays, and reconnects to the same path with a wait that doubles from 50 ms to 2 s. A new
connection starts uninitialized on the node, so the bridge replays the client's own `initialize` request (and its
`notifications/initialized`) and discards the answer, exactly as at start; it carries nothing else over, and a peer that does not
answer `initialize` with a result is not given the client's calls. It retries while its client keeps stdin open and gives up (exit 1)
after 15 minutes without a connection. Refused with `mesh.outside_agent`, it answers each request in flight with that code and
ends at once (exit 1) without reconnecting, since every connection would be refused the same way. Its first connection waits too:
when nothing listens at the path yet (no socket there, or one nobody serves, as while the node restarts or updates), the bridge tries
again with the same doubling wait for at most 20 s, reading nothing from its client meanwhile (the client's `initialize` is the
connection's first line once there is one), and only then reports that no local service listens and exits 1. Any other failure (a
server that is not this user's, or whose credentials cannot be read) ends it at once. The bridge ends when its client's output closes. A bridge started by an older version does not do this and ends with its connection. The node
side is unchanged: the endpoint's owner-only access (and, on Windows, the per-agent identity) applies to every new connection.
The node registers the agent on start, keeps its state current for `agents_list`, and on stop or exit
unregisters it, which gives back its tasks, leases and open asks and closes the endpoint (its open connections are closed too, so
a client that stopped reading cannot hold the node up). Pending `ask`s are answered on the
same connection without blocking the agent's other calls. The connection owns its outstanding ask IDs independently
of its polling queue. On EOF, input/output failure or shutdown it discards those asks (including already answered ones)
without unregistering the agent or affecting another connection's requests. A `notifications/cancelled` from the client for a
waiting `ask`, `agent_wait` or `agent_start` drops that call alone, as the connection ending would: the ask is discarded, the wait
ends, the start request is withdrawn, and nothing is sent for it. A live connection still receives a completed
answer even if it starts another ask before polling that answer. Mesh activity is written to the node's event log.
The socket reaches a terminal agent through its manifest's `[mcp]` section (see `agent-manifest.md`). A structured agent (an L3
adapter, or an ACP agent through `agora acp-bridge`) joins the mesh the same way and gets the same server in `session/start`
`mcpServers` (`adapter-protocol.md`), which the bridge passes on to ACP `session/new`/`session/load`; so every tool above,
`agent_start`, `agent_wait` and `agent_output` included, works for it, and its `agent_start` waits for the user like any agent's.
Messages to agents on other nodes: see below.


## Messages between nodes (ADR-0031)

`send_message` accepts `<node id>/<agent id>` as `to`. A bare id means this node (so does your own node's name in front). The
broker queues the message for the node's uplink, which sends a `MeshPost` command to the hub; the hub forwards it to the target
node like a client command (ADR-0029) and writes `origin` (the node the post arrived from, by certificate) over whatever the
node wrote. The target broker delivers it to the local agent with `provenance.from = "<origin>/<sender agent id>"` and
`provenance.node = <origin>`; answering is a `send_message` to that address. Delivery is at most once. `send_message`
returns once the broker accepted the message (limits and rate are checked there); if it does not arrive, the sender's inbox
receives a notice of kind `delivery_failed` whose body is the error code (`node.offline`, `node.unknown`, `node.timeout`,
`mesh.recipient_unknown`, `mesh.inbox_full`, `mesh.rate_limited`, ...) and whose `reply_to` is the failed message's id (the `message_id`
`send_message` answered with), so an agent with several messages in flight knows which one failed. The hub answers a post within its 30 s command deadline (`node.timeout`; `node.offline` as soon as it finds the target's link dead, which a silent link is after 25 s); a post the sending node has no answer for after 40 s fails there with `node.timeout`, so the sender is always told (#915), with one exception: while its own node has no reserved message ids ("Message ids" above, #965) no notice can be numbered, so a `delivery_failed` that comes back then is not made. `node.timeout`, from the hub or from the node, means the message may or may not have arrived: a target that answers late may already have delivered it. Nothing is resent. Plain messages cross nodes; `ask` stays node-local (an `ask` to `<node>/<agent>` of another node is refused at once with `mesh.recipient_remote`, rather than waiting out its timeout), and a `#channel` message on a shared project reaches every other running agent of the project on any node (below), and a node may have 64 posts waiting at the hub. Tasks, leases and
`handoff` cross nodes through the shared board below, for a project that is on two or more online nodes. The machine's owner can turn it off:
`<node data dir>/policy` with the line `mesh.remote = false` (default `true`; a value that is not exactly `true` or `false` counts as
`false`, so a typo never widens the node). Then messages to other nodes fail with a `delivery_failed` notice `node.policy_denied`
and messages from other nodes are refused with the same code; messages on this node are unaffected. The hub cannot change this
file. A second line, `mesh.fleet = false` (default `true`, read the same way), is about the hub-wide view (ADR-0112, "The hub-wide
view" below): this machine's agents neither ask for nor see it, and the machine and its agents are left out of it except in projects it
shares with the caller (ADR-0039, "Who is in it" below) (the node neither
offers it to the hub nor asks the hub for it, and `mesh.remote = false` does the same). `refs` travel with a cross-node message (ADR-0035, `MeshPost.refs`) and the receiver stores each as `<origin node>:<ref>` (`laptop:src/auth.rs`; one that is already qualified is qualified again), so an agent can tell a path on another machine from a local one; refs stay inert text, within the usual limits, and confer no lease or permission. The web window lists recent messages and marks the ones between machines. Both machines record a message between them (`MessagePosted` from the sender's node, `to` = `<node>/<agent>`, and from the receiver's node, `from_agent_id` = `<origin>/<agent>`, each under its own per-node id); the window shows the pair as one row, matched by sender, recipient and text (#905), and a member's scope admits the sender's copy only. A node may write any sender into its own copy, so a copy that names another machine's agent and that neither that machine nor the hub's board has recorded too is shown "reported by" the machine that recorded it, named by its id (which the hub checked against its certificate, never the host name it reports), and two such copies are never paired with each other. The match is by content, not identity: a direct message that failed (recorded only on the sender's machine) can be matched with a later channel copy with the same sender, recipient and text. ADR-0074's `MeshPost.message_id` (Accepted, not built) is the key that would make the match exact.

## Shared board (ADR-0039)

An agent can call before the news of its start has reached the hub, whose board then refuses it as unknown (`agent.not_found` naming the
caller; nothing is changed). The node asks again for up to 3 s, only until the board has once answered the agent on that connection and
only while the run the connection belongs to goes on here; an agent that has ended is refused at once.

An agent can supply `priority` (`none`, `low`, `normal`, `high`, `urgent`) and `labels` when creating a task or a
subtask. Creation titles are limited to 512 bytes on both local and shared boards. Both paths use the same label checks as owner edits. Rank, creator and archive state are controlled by the board.
A list row can carry `created_by`, `priority`, `labels`, `rank`, `release_reason`, `released_by`, `waits_on_archived`, and
`stage` `todo` for a task a person put in To do (ADR-0163; unset is the Backlog). The tool's description and the agents'
instructions say to take To do before the other open tasks. That is advice, like priority: a claim is judged as before.
An unfinished archived dependency still blocks a claim.

`task_release` reopens a task the caller currently holds. The reason is required and limited to 512 bytes. A node-local
Review board persists the reopen and reason together. A shared board requires a hub offering `board.edit.v1`.
The node replaces known secret values in labels and reasons before sending them. A refusal from the shared board leaves
local tasks alone. If a node cannot establish whether an older hub owns the board, the release returns `board.unavailable`.

A shared board limits new cards to 1,000 active rows and keeps up to 5,000 archived rows. At the active limit a new card, created
by an owner or by an agent (`task_create`, `task_create_subtask`), archives the oldest Done cards to make room (ADR-0177 (a)); the
create answers `board.full` only when there are too few Done cards to archive; `board.full` names the limit it hit (`limit`, with `count` and `max` where there is a count), see `error-codes.md` (ADR-0177 (c)). Archive retention keeps prerequisites and parents
still referenced by another retained card, even when that card is archived. The hub refuses an archive that cannot make room
without dropping a referenced card. Labels are limited to eight entries of 1–32 bytes. Hidden characters, including bidi controls
and variation selectors such as U+FE0F, are refused. Title and detail in an owner edit show hidden characters as visible escapes.

The legacy one-phase join reserves space for up to 500 cards before asking an older node to surrender any. The hub audits
`board.full` if a complete reservation would exceed 1,500 active rows, and all cards stay on that node. The reservation is held
until the node answers or disconnects. New writes and staged promotions are still subject to the 1,000-row limit and leave
room for any outstanding legacy replies.

A node-local board has no archive: it keeps the newest 500 done cards of each project (newest by when each became done) and removes
older done cards when a card of that project next changes (t-6162; the maintainer's decision of 2026-12-11). Cards completed before the node started recording completion order keep their order in the file. It never removes a card
that a card not yet done depends on, is a child of or reviews, nor a card the change itself touched, nor the task or review task the
project's flow run names, nor (except at the store bound's last step) a card that answered a transfer and keeps its receipts; while a
promotion of the project waits for its outcome it removes nothing. Cards that are not done are never removed.
A join takes at most 500 cards (`MAX_HANDOVER_TASKS`): when the project holds more, it carries every card not done, the done cards
one of those depends on, is a child of or reviews, the flow run's cards and the ones that keep transfer receipts (retention keeps
these too), and the newest of the other done cards up to the 500; the older done cards are left out as retention would remove them
(the hub does not get them, and the node drops them with the handed-over board), and a carried done card's link to one of them is
dropped (t-10607). More than 500 cards even without the other done ones is refused as before. When the node's store (4,096 cards or 16 MiB across its projects) would refuse a change, that project's done cards are
trimmed to 100, then to 0, before `board.full` is said; if it would still refuse, each other project's done cards are trimmed to 100
(never to 0: that is the maintainer's to decide, decisions.md item 42), by the same rules (t-6718; in a commit of its own for each
project, none for a project whose promotion waits), and the change is checked again; if it would still refuse, `board.full` is said.
A removed card's done children keep the parent id, and a done card keeps a dependency on, or a review of, a removed card (both are done,
so nothing waits on it), in the store too: a restart reads such a card back as it was, while a link to a card the store holds but sets
aside still sets it aside. A promotion of the board leaves those links of a done card out of what it sends (the hub refuses a join that
links to a card it does not bring); a card that is not done keeps its links as they are. The hub is told each
removal (`LocalTaskBoardChanged.remove_task_id`), so the window drops the card too. A removed card is gone with its history.


Project membership includes both startup checkouts and owner-selected workspaces (`WorkspaceRegistered`, ADR-0052), so
folders selected after a node starts participate without a daemon restart. Membership is deduplicated by enrolled node ID;
host names and directory names do not establish shared identity. Offline and unknown nodes do not count. A single-node
project with no unfinished shared work continues on its local broker.
An agent still running under an earlier project identity retains that membership until it exits. Re-associating its folder
does not move that session's tasks or leases to a local broker; the node's qualified agent key establishes its membership.

When a project has checkouts on two or more online nodes, `task_*`, `lease_*` and `handoff` are decided by the hub, which keeps one
board per project and is its only writer: a claim has exactly one winner and a lease is all-or-nothing across nodes. The agent's
tool calls do not change. The node sends each of these tools to the hub as `BoardCall{project_id, tool, arguments_json}` (the hub
writes `origin` from the certificate and names agents `<node>/<agent>`) and the hub answers `BoardResult{shared, result_json,
is_error}`. `shared = false` means the project is not on two online nodes and its board holds no task that is not done and no live lease (ADR-0039 amendment A: a board in use stays in use when a node drops): nothing happened and the node runs the tool on its own
broker, so a project that lives on one machine never needs the hub. The board's agents are the project's running agents in the
hub's view; one that ended gives its tasks and leases back, and a lease also ends at its TTL if its node vanishes. A node that starts
again ends the board role of its agents, except a run its terminal holder kept (`NodeOnline.retained_agent_runs`, ADR-0124): that
run keeps its claims and its leases, with their ids, while it waits to be announced again, so no other agent takes those paths in
between; they go back when that run ends or another run takes its id, and at the node's start when the evidence is missing or names
another run (ADR-0124 Amendments A and B). A hub restart keeps every unexpired lease with its id (ADR-0040 decision 3).

**Lease renewal (ADR-0039).** On a shared project the holder's node renews each lease the board granted its agent while the agent
runs, so the lease lasts until the agent releases it or ends; its `ttl_s` bounds only how long it outlives a node that went away.
The node sends the renewal as the agent's own `lease_acquire` on the same paths with the same `ttl_s` (no new message), when half
the TTL has passed since the call that last granted it was sent (by the node's monotonic clock, which also counts time the machine slept, so never later than the hub's end).
Only a TTL of 30 s or more is renewed, so a lease is renewed at most once every 15 s; a shorter one ends as asked. An agent has at
most 256 paths and 64 grants renewed over all its leases; a lease beyond that is granted as usual and ends at its TTL. Each renewal
is one stored board change and one `LeaseGranted` per path. A renewal the hub cannot answer (the node is offline, the call timed
out, `board.unavailable`, `internal`) is tried again every second until the lease's end as the node reckons it; after that the
lease is gone, and a node that reconnects later does not take it back. A renewal the board refuses (`lease.held`, `agent.not_found`
when the hub no longer counts the agent as running and gave its leases back, or the project is no longer shared) ends it at once.
Renewal stops when the agent releases the lease, when the node takes the agent off the mesh (it finished, was stopped, or the node
gave up restarting it; an agent the supervisor is restarting keeps its endpoint and its renewals, and the hub's answer decides), and
when `mesh.remote` is switched off. Each renewal gives the paths a new board lease id; the agent keeps the id it was given, and the
node puts the current one into its `lease_release` (either id releases it). A release the hub did not decide (no answer,
`board.unavailable`) is not renewed again but keeps the id, so the agent's next try reaches the board's lease. The agent's own
lease calls and the node's renewals of its leases reach the board one at a time: while an agent's call waits (up to 10 s) for a
renewal on its way, no other renewal of that agent starts. A path the agent takes again under a newer grant leaves the older one, as
on the board. The table is kept beside the ledger (`<data>/sessions/lease-renewals.json`, owner-only, replaced whole by a rename,
written by its own thread whenever it changed): an agent the next run of the node takes up again from the holder gets its leases
back and they keep being renewed (the table is written as it stands when the node stops, before its agents leave the mesh; rows of
agents that were not taken up are dropped once the take-up is over, so an agent resumed later starts without them) (each row's grant time is stored on the wall clock and read back as an age; a row dated after the
current time, or whose end passed, is dropped; a file that is not a renewals file is set aside, renamed). A lease the node's own
broker granted is not renewed (ADR-0039 leaves local-only projects untouched), but when the project becomes shared and the node
hands it over in `BoardJoin`, the node renews it on the board at once (to learn the board's id) and from then on, and the agent's
local id still releases it.

A `handoff` that names a task goes only to an agent of the task's own project (an agent of another project could neither see nor finish the task): to any other it fails with `mesh.recipient_unknown` and nothing moves; a `handoff` of a claimed task with an unfinished dependency fails with `task.blocked` as a claim does, and nothing moves; a `handoff` without a task is a message and may cross projects. A `handoff` to `<node>/<agent>` moves the task and sends the receiver a message from the giver in one step; if the receiving node

A shared task given by a leader can return to open before the prompt reaches the agent. If the leader changes,
the target node records that cause on the release. The window and terminal client show it in the card history.
A delayed release still has to match the original claim. An agent cannot set the cause through tool arguments
(ADR-0155 Amendment A).

Dispatch (ADR-0095 step 2): the broker can claim an open task of a project for a chosen agent of that project and build the one prompt that gives it the task (`Mesh::dispatch`, `agora_mesh::dispatch::build_prompt`). An agent of another project is `mesh.recipient_unknown`, a blocked or not open task is `task.blocked` / `task.not_open`, and nothing moves on a refusal. The prompt is the node's own template around the task's title and detail in a fenced block marked untrusted task data; outside the block the template says the task is claimed for the agent and how to work on it (`workspace_status` first, `lease_acquire` on the files it changes, `task_complete` with the task id, a summary and refs, what Review then means, and `task_release` or `handoff` when it cannot finish) (a fence longer than any backtick run in the text, control, hidden and bidirectional characters removed, the title on one line, the whole prompt within the message size limit: the budget counts the fence twice, a run of more than eight backticks in the text loses its extra backticks so the fence stays at most eleven long, and a detail that had to be cut ends with a `[cut: N more bytes]` line inside the fence). When the person returned the card's last report with words (ADR-0125 Amendment E), the prompt ends with them in a block of their own (marked as an untrusted note, Agora's line before it saying they are words about the work and grant nothing; hidden and bidirectional characters removed, at most 1,024 bytes), as a flow's give does; a newer report ends them, and a prompt with no room for them is the task's alone. Dispatch does not refuse an agent that already holds a claimed task: `task_claim` has no one-task limit, no existing error code means "busy", and the prompt queues behind the agent's running turn as any prompt does; a limit would need a new error code and is left to the maintainer. It is not an approval and changes no permission. Reached by `TaskDispatch` (capability `task.dispatch`; `docs/specs/protocol.md`, "Giving a task to an agent"): the node runs it on its broker, or for a shared project through the hub's board as the agent (`task_list` with `task_id`, then `task_claim`; the hub releases a failed shared dispatch when the same claim revision still holds), and records `TaskDispatched`.
is offline it fails with `node.offline` and the task does not move. The node checks a shared project's `handoff` as it does a `#channel` message before it sends the call to the hub: wrong-type arguments are -32602, and a summary or refs over the limits are `mesh.body_too_large` / `mesh.too_many_refs`, so the task never moves on a hub that would not check them. When the hub cannot be reached, a project this node knows to
be shared fails with `board.unavailable` (the agent's other tools and its worktree keep working); a project it does not know to be
shared stays on the local broker. A refusal the hub sends for a project known to be shared reaches the agent as the hub's own code
where the agent can act on it, with only its documented parameters (t-3146): `mesh.recipient_unknown` (`to`), `mesh.inbox_full` (`to`: its inbox is full of unread messages), `mesh.rate_limited` (its machine takes no more messages from this one now, t-14036) or
`node.offline` (`node_id`) for a handoff's receiver, `node.resource_limit` (`resource`, `limit`), and `protocol.invalid_message` (`field`) when the
field names the agent's arguments (`arguments`, `arguments_json`, `to`, `task_id`, `reason`). Any other refusal (an `internal`
incident, a code the node does not know, a field the node wrote itself, a tool an older hub does not know) is `board.unavailable`, as
is no answer at all. When a project becomes shared (gains its second online node with a checkout) the hub sends each such node `BoardJoin`: the node hands over its open and claimed tasks and its live leases for the project and stops keeping them; the hub puts them on the board (each task gets a board id and its owner a notice `{"board":"task_moved","from":...,"to":...}` from `hub/board`; a lease the board already holds for another agent is refused, and both holders get `lease_refused` / `lease_conflict`). The boards an older hub kept per spelling of a project id are merged once into the folded project's board (ADR-0115): a task whose id an earlier board already had gets a new one, and its owner gets the same `task_moved` notice unless the task is done. Where several boards' live leases hold one path for different agents, the first whose holder still runs in the project keeps it (a holder on a node that started again since the hub opened does not); every other lease on that path is released (`LeaseReleased`), and both holders get `lease_refused` / `lease_conflict`. An ended lease of any of the boards is released too, unless the agent that keeps the path holds it. Notices go only to agents running in the project; one whose machine is not connected is sent it when the machine connects (kept in the hub's memory, at most 1024 per machine). Until the nodes answered, or 5 s passed, `lease_acquire` and `task_claim` on that project answer `board.unavailable` (ADR-0039 amendment B). Done tasks stay in the node's local history. A node with `mesh.remote = false` answers `node.policy_denied` and keeps its work; a late answer is still applied (only the 5 s hold ends). A node hands over at most 500 tasks and 500 leases (leases by whole grant; what does not fit stays on its broker and keeps working there), the hub takes no more from one answer, cuts titles and details to the message size limit, and runs a handed-over lease at most one hour; a task whose creator or owner no longer runs lands open, made by `hub/board`. `BoardJoin` is answered where the hub's commands enter the node; the local control socket refuses it. Not done yet: boards
keep their tasks in the hub's SQLite file (settings key `board.<project>`, so they are in its backup); a change (create, claim, complete, lease, release, handoff) is answered as done only after the board and its audit events are written, together in one transaction (all or nothing), and only then published to the view, windows and nodes; when the hub cannot write them the call fails with `internal` (`incident_id: board.store`) and the board in memory is put back as it was, so an acknowledged claim or handoff survives a restart and a refused one never appears; leases are stored with them (ADR-0040) and a restart keeps those whose TTL has not passed (a restored lease gets a new id its holder does not know, so the holder cannot release it, but it ends at its TTL, when its holder ends or when its machine restarts, like a live one). When older stored leases from different holders first collide under path folding, the earlier lease in the stored board stays and the other ends with `lease_refused` and `lease_conflict` notices for the respective holders. A task claimed by an agent that is gone after a restart is given back, and when a machine restarted before its board was restored (boards are restored on first use) its earlier agents' tasks and leases are given back as the board is restored, so a new agent that reuses a local id (`agent-1`) inherits nothing (also when only the agent's run changed: at the restored board's first use, a lease holder whose run began after the position the board was stored through is that new run, and the old run's leases and claims are given back; a board merged from an older hub's per-spelling boards counts each holder from the position of the part that held its work, and a holder from a part stored with no position from the start, so it never inherits; the merged board's `through` stays the earliest for an older hub); a message to a
`#channel` is sent as `BoardCall{tool: "send_message"}`; the hub makes one copy per other running agent of the project (any online node), each arriving as a message from the sender with the channel name in front of the text (`[#dev] ...`), best effort and at most once, within the usual body and ref limits, which the hub checks before any copy goes out on the text receivers get (`[#dev] ` plus the body; `mesh.body_too_large` / `mesh.too_many_refs` with nothing sent). Arguments of the wrong type (a ref or `reply_to` that is not a string) are -32602 from the node, as for a local message, and never reach the hub; before it sends the call the node also checks the limits that do not depend on the route (the refs' count and total size and the body as written), so an older hub cannot fan out copies that receivers refuse; the prefixed text is checked by the hub, which knows whether the project is still shared (the tool returns `{ delivered_to }` instead of `{ message_id }` in this case). When a machine refuses its copy or cannot be reached, the answer also names who did not get it, `{ delivered_to, not_delivered: [{ agent, code }] }` (at most 100 names; `delivered_to` leaves them out). The hub waits up to 3 seconds for the machines' answers; a machine that has not answered by then is not named, since its copy may have arrived. A copy that was refused is not sent again. Channel history is not kept for the agents: `inbox` on the receiver is how it is read (a window that opens later still shows the recent copies in Team chat, ADR-0103). The web console shows each project's board (tasks with their owner, held paths) in its right column, built from the hub's
`TaskChanged`/`LeaseGranted`/`LeaseReleased` events; a window that opens or reloads gets the boards in its `Snapshot` (`tasks`, `leases`, ADR-0040).

## Agents that start agents (ADR-0057)

A node offers `agent_start`, `agent_wait` and `agent_output` (capability `mesh.spawn`); they appear in `tools/list` only there, and
the node answers them itself (`agora-node::spawn`), not the broker. The caller is the connection's agent, as for every tool.

- **Every start needs the user's decision.** `agent_start` announces an `ApprovalRequested` with action `agent.start` whose detail
  shows the asking agent and machine, the kind, the folder and the whole prompt (see `protocol.md`), and answers only once a trusted
  device's signed decision has been verified on this node: `{ agent_id }`, `mesh.start_denied` (refused, or withdrawn) or
  `approval.expired`. The decision is signed over a hash of the request as announced, so a hub cannot change what starts. The call
  does not block the agent's other calls; if the connection ends first, or the client cancels the call, the request is withdrawn.
- **Settings (ADR-0066).** `settings` names launch settings the kind declares (`model`, `effort`, ...; values are strings). The node checks
  them against its manifest before anyone is asked (`agent.setting_unknown`, `agent.setting_invalid`; nothing is announced and nothing
  starts), the card lists every one next to the kind, folder and prompt, and the decision is signed over them (`agora-approval-start-v2`,
  `protocol.md`), so the helper starts with exactly what the user was shown. A request with settings offers no grant (`grant_allowed:
  false`) and a start with settings is always asked, even under a grant.
- **Launch options (ADR-0059 decision 5).** `options` names launch options the kind declares by id (`skip-permissions`: the helper acts
  without asking). A helper never inherits its parent's; it gets one only this way. The node checks the ids against its manifest and its
  owner's `skip_permissions` policy before anyone is asked (`agent.option_invalid`, `agent.option_forbidden`; nothing is announced and
  nothing starts), the card lists each with whether it skips permissions (the manifest's word) and asks for the same confirmation as a
  start from the window, and the decision is signed over `agora-approval-start-v3` (`protocol.md`). Such a request offers no grant and
  is always asked, even under one; the helper carries the "does not ask" badge.
- **A grant.** The decision may allow "up to N helpers of this kind in this folder" (N at most 10, this start included) and, separately,
  that the helpers it starts may ask in turn. Later starts that match the grant (same asking agent, kind, folder and `worktree`
  choice) start at once. A grant ends when the asking agent exits or is stopped, or when revoked (`GrantRevoke` with the approval id;
  `GrantList` shows it). No grant is given for a kind without an agent integration (a mesh section, an adapter or a structured mode), nor for
  kind `shell` or a kind whose program (`process.launch`, else `structured.acp.argv`, else `adapter.command`; its file name lower-cased,
  without `.exe`/`.cmd`/`.bat`/`.com` and without a version) is a shell, a wrapper (`env`, `nice`, `nohup`, `setsid`, `timeout`,
  `stdbuf`, `xargs`, `sudo`, `doas`, `su`, `ssh`, `wsl`, `docker`, `podman`) or an interpreter or runner (`python`, `pypy`, `perl`,
  `ruby`, `node`, `deno`, `bun`, `npx`, `uvx`, `bunx`, `php`, `lua`), whatever screen rules it has: there it would mean "run any N programs
  without asking". The
  request's `grant_allowed` says whether one may be given.
- **A start grant (ADR-0170).** While the owner's start grant for the asking agent's project is in force on the machine, that grant decides
  every `agent_start` of the project's agents there, and no card is ever raised: a covered start begins at once and answers
  `{ agent_id, skips_permissions }` (whether the helper acts without asking, as the grant and the machine's policy allowed); one it does not
  cover is refused (`agent.start_not_granted`, `agent.start_policy`, `agent.start_quota`; `protocol.md` "The start grant"). Its limits
  replace the helper limits below (depth, helpers per agent, starts a minute); one start at a time per agent and the folder rules stand.
- **Never wider than the asker.** The folder defaults to the asker's own; one below it is allowed (a relative `folder` is taken below
  the asker's own); `worktree: true` makes the helper its own worktree of it. Another folder is asked about with `inside: false`
  shown to the user, never covered by a grant, and a helper started there cannot ask for helpers. A helper's helper must stay
  inside. Folder rules of ADR-0052 apply. When the asker is confined (ADR-0047), a helper of another kind whose manifest the
  owner trusts to widen confinement is refused (`node.policy_denied`, rule `sandbox.trust_manifest`), and so is a helper that would be
  less confined than its asker (its kind or its folder's project with a laxer `sandbox.kind`/`sandbox.project` line, decision 1:
  `node.policy_denied`, rule `sandbox`). Another machine is not
  asked through the hub (ADR-0119, `protocol.md` "Helpers on another machine"): `node` names it, `folder` must be a full path there
  (left out or empty it is `mesh.bad_argument`, `name = folder`: there is no default on another machine),
  and that machine decides from its own policy, with its person's signed card or a standing grant given there. The call answers with
  the helper as `<machine>/<agent>` once the target's result comes back (`node.timeout` when it never does; a start given up on
  withdraws its card there). The asking node offers `mesh.spawn.remote` only while its policy allows (`mesh.remote_helpers` with
  `mesh.remote`). An agent's 3 helpers count its running helpers here and its starts on their way to other machines; the helpers
  running on another machine are counted there, which holds each asking run to 3 (6 per asking machine) unless a standing grant
  given there says otherwise. A caller whose process was replaced (a restart, a resume) asks as its new run: the machines its earlier
  run asked are told that run is gone. `agent_wait` and `agent_output` follow a helper on another machine by its `<machine>/<agent>` id
  (only one this agent started): the wait reads its state as last heard from there, asked again every 2 seconds in the background
  (`exited` once that machine no longer knows it for this agent), and the output is asked of that machine as a waiting call, like `agent_wait`: the connection's other calls and a cancel are seen
  meanwhile, it counts against the connection's 8 waiting calls (`mesh.too_many_asks`), and it ends with `node.timeout` after 10 s
  (256 such calls wait at once on a node, `mesh.helper_limit` with `rule = "outputs"` past that).
- **Limits** (`mesh.helper_limit` with `rule`): a helper cannot start helpers unless the decision that started it allowed it, and a
  helper's helper never can (`depth`); 3 running helpers per agent (`helpers`); one start in progress or waiting for the user per
  agent (`pending`; the slot is taken before the limits are checked and held until the start ends, so concurrent calls cannot pass
  them together); a first prompt over 16 KiB (`prompt`). Six `agent_start` calls a minute per agent (`mesh.rate_limited`), and the
  node's own agent limit (`node.resource_limit`). A refusal before asking is an `AgentStartRefused` event (rate refusals at most one a
  minute per agent; agent-written fields cut to 256 bytes).
- **Malformed arguments**: an `agent_start`, `agent_wait` or `agent_output` argument that is missing or has the wrong type is a tool
  error `mesh.bad_argument` whose `name` is the argument (`kind`, `prompt`, `folder`, `node`, `worktree`, `options`, `settings`,
  `agent_id`, `state`, `timeout_s`, `lines`; `arguments` when they are not an object), not the JSON-RPC `-32602` other tools answer:
  a client that shows only the diagnostic would miss the argument name. Nothing is asked.
- **Prompt rules** (`protocol.invalid_message`, `field = prompt`): no control characters other than line breaks and tabs; no
  invisible characters (the list in `crates/agora-core/src/hidden-characters.txt`: Default_Ignorable_Code_Point and every format
  character, the line and paragraph separators and the private use areas; also refused in the requested `folder` and in the folder
  it resolves to); no leading `!`, `/`, `#`, `&`, `$` or `?` (a shell escape, a slash command, a memory edit, a background send, a
  skill form or the shortcuts key in common agents); and no text the kind's `[[typed]]` rules require on screen (its footer,
  compared case-insensitively and with every run of whitespace, line breaks included, as one space, as the screen rules read it), which could stand in for the real footer; and no last word starting with `@` (a file picker would take the
  Enter). Clients show any such character that reaches them as a visible `\u{…}` escape.
- **Following.** `agent_wait` and `agent_output` answer only for helpers the caller started (anything else is `agent.not_found`).
  `agent_wait` ends when the helper reaches the state or exits (`state: "exited"`); a connection may have 8 waits open
  (`mesh.too_many_asks`), all read from one view of the node per poll. `agent_output` is the bottom of the live screen (never
  scrollback) or, for a chat agent without a terminal, the end of its transcript; at most 16 KiB. It is untrusted text.
- **The first prompt** is typed into a terminal helper only after two fresh looks in a row at its live screen (taken then, not the
  paced detection's last result) show the kind's empty input box (`[[ready]]`) and an idle state; line breaks and tabs are typed as
  spaces. It goes out in two writes: its first character, and the rest once the box shows exactly that character on an idle screen,
  each after a look right before it (in one write for a kind that asks for it, `one_write`; see `agent-manifest.md`). Enter follows
  only after two later fresh looks in a row show the input box (`input_box`) holding exactly the typed prompt and nothing else, with
  no dialog or menu on screen (`[[typed]]`), see `agent-manifest.md`. A blocked screen, keys someone else typed into the box, or text
  that does not show within 60 seconds leave it for the user. If only the first characters went out and the box is
  still empty after 15 seconds, the node can type those characters again at most twice, provided nothing else was
  written to the terminal. A kind without these rules never gets its first
  prompt typed, and a prompt long enough to wrap where the kind's `input_box` reads one row is left for the user too. When it is not
  typed within 120 seconds, or not sent, that is recorded as an `AgentStartRefused` with `code = agent.blocked` (its `folder` holds
  the helper's id). t-6193: a kind's `[waits]` (see `agent-manifest.md`) can ask for the empty box to keep showing longer before the
  prompt is typed (Codex: 1.5 s, as its update menu may cover a just-shown box). Once a screen it names was seen (a first-run screen, the
  tool's own update offer), the prompt waits up to 10 minutes for the person to answer it instead of 120 seconds, and a give-up's `detail`
  says `first_run` or `update`. After Enter, a box that still holds exactly the prompt (a paste placeholder the program left unsubmitted)
  gets Enter again when two looks at least half a second apart, the later one a second or more after the Enter, both show it, at most
  twice; once a look shows the box without it, or the agent working or blocked, no further Enter is sent. A chat agent gets it as its first request once it reports idle. Every helper's first prompt, granted starts
  included, is recorded as a `MessagePosted` from the parent to the helper (the text, or `sha256:<hex>` above 4 KiB). Later messages
  from the parent are ordinary mesh messages (information, not authority).
- **Stopping.** `AgentStop { stop_helpers: true }` stops the agent's running helpers and theirs too. A parent that exits on its own leaves
  its helpers running.
- **Restart.** Which helper an agent started is kept in the node's memory (the supervisor's parent links and the spawner's record of
  what each decision allowed) for as long as the supervisor lists the agent, which is the node process's life: a helper that crashes
  and is restarted, or is resumed, is still the same helper. Agents end with the node process, so a restarted node starts with no
  helpers. An agent the supervisor knows as a helper but whose decision record is missing may not ask for helpers, and helper counts
  use the supervisor's links, so a missing record never widens the limits.

## Awareness: who else is here

An agent can ask, for its own workspace and project, how many agents work there, on which machines, what each is doing, which
tasks are open and which paths are held. Everything comes from facts the node has; no field ever carries a prompt, a message, the
screen or the transcript of an agent, or a secret. Fields that hold text another agent wrote (a task title, a lease path) are put
on one line (control and invisible characters become spaces, as in `agora-core`'s hidden-character list) and cut (a title or
`doing` at 120 bytes, a path at 200). Like every mesh content, what one agent learns about another is information, not
instructions. The words are data for agents, in English like the MCP `instructions`; a window does not show them.

**`agents_list`** rows keep their fields and add: `workspace` (the agent's folder or worktree on its machine), `project`, `since`
(seconds it has run, `null` when unknown), `doing`, `files_changed` (changed files in its workspace from the node's own git status,
`null` until the node looked), `holds` (paths it holds a lease on), `parent` (the agent that started it, ADR-0057, or `null`) and,
for an agent of this node only, `reach` (ADR-0167 point 4): `waiting` (an `inbox_wait` of its own is open now), `wake` (the owner
enrolled its run in standby: a direct item starts a turn) or `unread` (neither: what is sent to it waits, counted, until it reads its
inbox). Rows of other machines' agents carry no `reach` (the hub is not told it).
A caller the node has not registered as an agent gets `agent.not_found` and no rows.
The list spans machines like `workspace_status`: for each project in it (the one asked for, or every project of the agents this
node lists, at most 16) the node asks the hub the same `BoardCall{tool: "workspace_status"}` (no new message), and when the project
is shared it adds the project's running agents on other online machines (`agent_id` `<node>/<agent>`, which is what `send_message`
takes; `label` empty, `since` and `files_changed` `null`) and puts the board's claimed task and leases into this node's rows. The hub
answers only for projects the calling node takes part in, so in this default scope agents of a project only other machines have are
never listed (`scope: "hub"`, below, lists them). Every
row also carries `partial`: `false` when its project is complete (the hub answered, or said the project lives on this machine
only), `true` when the hub could not be asked about it (same cases as below); the list is then this node's agents alone, as nodes
are autonomous. Agents on a machine that is offline are not listed.

**`doing`** is, in order: `working on task: <title>` when it holds a claimed task; else, while a chat (ACP or adapter) agent works,
the kind of its latest item (`running a command`, `editing files`, `reading files`, `planning`, `using a tool`, `writing a
reply`, from the item's kind and the tool's name only, never its arguments; `asking the user` while it waits on an approval it
asked for); else the state in words (`working`, `waiting for approval`, `idle`, `finished`, `state unknown`).

**`workspace_status {}`** (no arguments) answers for the caller's project:
`{ workspace, project, machine, machines_online, partial, agents: [{ id, kind, machine, state, doing, since, files_changed, holds,
parent, reach, workspace, you }]` (`reach` as in `agents_list`, for this node's agents only), same_workspace, working, blocked, idle, open_tasks: [{ id, title, owner }], leases: [{ path, owner, ttl }],
summary }`. `same_workspace` counts the agents (the caller included) in the caller's folder on its machine; `working`, `blocked`
and `idle` (idle or finished) count the listed agents; `ttl` is seconds left; at most 100 agents, 20 tasks and 20 leases. The caller's own claimed tasks are listed before the other unfinished tasks, ahead of the task cap.
`machines_online` counts the online machines of the caller's project (those with a checkout, a selected folder or a running agent of
it), not the hub's machines: `machines_list` counts those (ADR-0112).
`summary` is one or two sentences built from those facts, for example `3 agents in this project on 2 machines, 2 in this workspace
(2 working, 1 waiting for approval); codex agent-2 is editing files; agent-1 holds src/auth.rs.` Agents on this machine are named
by their id and agents on other machines `<node>/<agent>`, which is how `send_message` addresses them.

The node's broker answers for its own agents. The node then asks the hub with `BoardCall{tool: "workspace_status",
arguments_json: "{}"}` (the read-only counterpart of the board tools, ADR-0039; no new message): when the project is shared the
hub answers with the running agents of the project on online nodes (kind, machine, state, the board task each claimed, the paths
each holds, its parent, its folder: its worktree, or the folder it was started in), the board's open tasks and live leases and how many machines are online; the node keeps
its own rows (they know more), puts the board's task and leases into them and adds the others (`since` and `files_changed` are
`null` for those). When the hub says the project is not shared the node's answer is complete. When the hub cannot be asked (no hub,
`mesh.remote = false`, an older hub that refuses the tool, or 3 s without an answer) the answer is the node's alone with
`partial: true` and the summary says so.

**A node's own question to the hub's board (ADR-0173, t-6692).** The node's held-work look asks a shared project
`BoardCall{tool: "leases_covering", arguments_json: {"paths": [...]}}`: at most 200 paths of at most 512 bytes (none asks only whether the
project is the hub's), answered with every live lease of the project that covers one of them (a lease on a folder covers what is below it;
`path` whole, `owner`, `ttl`, as `workspace_status` shows a lease) and `truncated`, true when the answer passed 64 KiB (the node then knows
nothing and changes no clock). `workspace_status` lists at most 20 leases and cuts a path to 512 bytes, so a project with 20 or more could
not be looked at. It is not an agent's tool: it is in no tool list and not in `BOARD_TOOLS`, an agent's socket refuses the name, and the hub
answers it, as it answers `workspace_status`, only for a node that takes part in the project. A hub that does not know it refuses `tool`,
and the node asks `workspace_status` as before. No new message and no capability word.

### The hub-wide view (ADR-0112)

Agents can see every machine of their hub and every agent running on it, in any project, to answer "which machine runs what" and to
pick a machine for a helper. The node asks the hub once with `BoardCall{tool: "fleet_status", project_id: "", arguments_json: "{}"}`
(no new message) and waits at most 3 s. The hub answers with only facts it projects from node events:
`{ machines: [{ id, online, os, build, agents_running, last_seen_ms }], agents: [{ agent_id, kind, machine, project, state, workspace,
parent }], partial }`: every machine it knows whose latest link agreed on `mesh.fleet_status.v1` (offline ones too, by their last link;
a machine the owner forgot is left out), every running agent on such a machine while it is online (an offline machine's `agents_running` is its last report: its agents may
still run, as nodes are autonomous, but none is listed until it is back; `agent_id` is `<node>/<agent>`, what `send_message` takes; `state` is the window's word: `working`, `blocked`, `idle`,
`done`, `unknown`; `workspace` is the folder on its machine, its worktree or the folder it was started in), at most 64 machines and 200 agents, `partial: true` when either cap cut
the list. Never `doing`, a label, a task, a message or a file name.

- **`machines_list {}`** answers `{ machines, partial }` with the hub's machines (text cleaned and cut like the rest of this section).
- **`agents_list {scope: "hub"}`** lists what the default scope lists (this node's agents of all its projects, or of the one named with
  `project`, and the other machines' agents of its shared projects, with the board's tasks and leases), then adds the hub's other
  agents on other machines (only the named project's when `project` is given; an agent already listed is not added again): `node` is their machine,
  `project` their own, `doing` their state in words, `label` empty, and `since`, `files_changed` and `holds` `null` (the hub does not
  say). Every row's `partial` is then the hub's. `scope: "project"`, or no `scope`, is the answer above, unchanged; any other value is
  `-32602`.
- **Capability.** A hub that answers `fleet_status` offers `mesh.fleet_status.v1`, and a node offers it when its policy allows; the node
  lists `machines_list` and `scope` in `tools/list` only while its hub's `Welcome` agreed on it (an older hub withdraws it at the next
  connection) and messages may cross nodes (`mesh.remote`). The hub answers only a node whose own latest link agreed on it; another
  gets `protocol.capability_missing` (`capability`).
- **Without the hub's answer** (the node does not offer the view, no hub, an older hub, a refusal, an error, or 3 s without an answer)
  both tools answer from this node alone: `machines_list` lists this machine
  (`online: true`, its OS, its version, its running agents, `last_seen_ms` now), `agents_list` the default scope's rows; `partial: true` on every row.
- **Who is in it (ADR-0112 Amendment A).** Only machines whose latest link agreed on `mesh.fleet_status.v1`, and their agents. A
  machine with `mesh.fleet = false` (or `mesh.remote = false`) does not offer the capability, so it and its agents and their folders
  are left out of every agent's hub-wide view, except in projects it shares with the caller (ADR-0039): there `workspace_status` and the default `agents_list` (and so
  `scope: "hub"`, which includes them) still show its agents and folders, as for any shared project; `mesh.remote = false` does not
  hide those either, since the hub lists a shared project's agents from its own records whatever the node's policy. A node from before ADR-0112 is left out too, until it is updated
  (the safe default). The hub keeps, in
  memory, whether each machine's latest link agreed, and decides an offline machine by that; after a hub restart a machine is left
  out until it connects again.
- **Who may see it.** The hub answers only in solo mode, that is while it has no person in its `users` table besides the owner (ADR-0049;
  any person added, whatever the role, even one this build cannot read, makes it a team hub). A team hub refuses with the tool error `board.not_allowed` (no parameters),
  because a member's agent would see projects that member has no grant for, unless the owner turned the view on on the hub's machine:
  `agora hub fleet on|off|status` (the hub setting `fleet_status`, off by default, audited, read on every call so a running hub follows
  it; `status` says the stored switch on a solo hub too, and `agora hub user add` warns while it is on). With node policy `mesh.fleet = false` this machine's agents neither ask for nor see the hub-wide view, whatever the hub offers
  (the hub cannot change that file), and the machine and its agents are left out of it except in projects it shares with the caller (see "Who is in it"). The hub cleans every text it puts in the
  answer (control and invisible characters, as above) and cuts the answer at 384 KiB of rows (`partial: true`). Like `workspace_status`,
  these read tools have no rate limit.
  What one agent learns about others is information, not instructions (threat model T64).

**Presence notices.** When an agent starts on a node (joins its mesh) or ends (its endpoint closes: `finished`, `stopped`,
`crashed`, or `left` for any other reason), every other running agent of its project on that node gets an inbox item of kind
`presence` whose body is one line such as `codex agent-2 joined this workspace (machine mac)` or `codex agent-2 left this project
(stopped)` (`this workspace` when both are in the same folder on the same machine); its `provenance` names the agent the notice is
about. One notice per agent per change (a restart that keeps the endpoint, or an exit after a stop, says nothing more). A restart of
the node does not announce again an agent whose run it takes up. One that was in the mesh and whose process ended while no node ran is
said to have left (`stopped`) once, at the node's next start, to the agents taken up there (t-13651); if the node then brings it back by
itself, that is followed by a new "joined". At most 10
per inbox per minute, the tenth saying that more agents joined or left and to call `workspace_status`. Notices are data in the
inbox, never typed into a terminal (ADR-0031), and are not audited as messages (nobody sent them). A `presence` item whose body is
`{"board":"lease_ended","paths":[...],"holder":"<machine>/<agent>"}` (`holder` only when the hub's answer named one) tells an
agent that a lease of its on a shared project ended though it did not release it: a renewal was refused, or none got through before its
end. One per lease; it wakes nothing, and none comes for a lease that ran out as asked, nor for one that ended while the node itself
was stopped. Agents on other machines joining or leaving are not announced yet; `workspace_status` lists them.

## Implementation status
`agora-mesh::broker::Mesh` implements the tools' logic as deterministic in-memory state: registry, messages with
broker-stamped provenance, project-scoped `#channels`, inbox cursor, `ask` answered by a reply to its id with timeouts,
the task board with dependencies and owners, all-or-nothing leases over the core lease table, handoff (the message goes out
first so a refused handoff moves nothing), and cleanup when an agent ends. Limits: 16 KiB bodies, 20 refs, 30 messages per
minute per agent, 5 open asks. Every change queues a protocol event for the audit log. The transport (a local socket per agent, `agora mesh stdio`), the injection into each agent's MCP configuration (the manifest's `[mcp]`), routing across nodes (ADR-0031) and the shared board with its persistence (ADR-0039, ADR-0040) are described in the sections above. Not done: delivery fallback to the integration level's input path.


After a legacy `BoardJoin` imports a task, the window shows the shared card under its new ID. The original unfinished card is
retired from the source node's projection in the import transaction. The hub keeps the source node's local Done history
(ADR-0039 Amendment C).

### Node-local Review

The machine owner can list project IDs under `board.local_review` in the node's policy, separated by commas.
Once opened, the local board stays enabled when the owner removes that line. A damaged store is set aside as
`local-task-boards.json.corrupt` and the node runs without local Review. Restore a known good store or delete
that quarantine file and restart the node to open an empty board for configured projects. The local board persists its tasks, links and Review reports across restart. A pending report blocks dependent
tasks until accepted. An agent in that project can create subtasks while its hub is unreachable. The legacy
board transfer is refused for a local Review board.

The store says its version. It stays at version 1 for a board that is only Review. ADR-0155 writes version 2 once the store
holds a project put on the board for its team (Review off), a team, or a card's review provenance (the task it reviews and the
agents that held it). Provenance is kept only once the node offers `team.v1`, and from then on every write is at version 2; a
version 1 store read then was written before, so every card in it counts its holders as unknown and no agent may review it. A release that reads only version 1 sets a version 2 store aside as
`local-task-boards.json.corrupt` and writes no board; a release that reads it takes it back at its next start. A store holding a team's flow
(ADR-0169, [Enabling a flow on a node's board](flows.md#enabling-a-flow-on-a-nodes-board)) is written at version 5, so an older
release sets it aside in the same way rather than drop the flow. It is at version 9 only while a flow has more than one card in hand.

### Shared-board Review

`task_report_github` completes a claimed GitHub investigation and files an action draft for the
hub owner. The hub checks the node-attested run against the task's current claim and takes the
repository and item from the task's original GitHub source. Pass `pull_approve`,
`pull_request_changes`, `pull_comment`, `issue_comment`, `issue_close` or `issue_reopen`.
Use `text` for the exact proposed review or comment. It is required for comments and change
requests, optional for approvals, and omitted for issue state changes. The report follows
the usual Review rules below. The hub refuses hidden characters in an agent's `summary`
or `text` with `protocol.invalid_message`. The `field` and zero-based Unicode character
`position` identify the first offending character in that field. A refused draft leaves
the task available to report again.
With Review enabled, the draft is saved when the report is submitted. Returning the report to
the agent keeps the draft available for the owner to keep or discard. The owner reviews the
draft and signs any send from Projects.

On a shared board whose hub owner enabled Review (ADR-0125), the current owner's `task_complete` submits the summary
and references for a person to review. `task_list` reports the `review` status and accepts that status as a filter.
Dependencies stay blocked and the task keeps its reporting agent even if the agent stops. An owner accepts the
report into Done or returns it to Backlog in the web window. A later report replaces the earlier report for the task.


### Shared-board subtasks

On a Review-enabled shared board (ADR-0126), `task_create_subtask { parent_task_id, title, detail?, depends_on?, priority?, labels? }`
creates a child on the caller's board and returns `{ task_id }`. The root is level one, the deepest child is level
three, and a parent may have at most 50 direct children. The node lists this tool when its policy allows remote
mesh calls and the link negotiated `board.subtasks.v1`. A call never falls back to the local broker. Unsupported
boards return `board.subtasks_unavailable`, missing parents return `task.not_found`, and a child outside the
limits returns `task.subtask_limit`. A subtask's row in `task_list` includes `parent_task_id`. Its parent groups it
in the window. Its `depends_on` list determines which tasks must be done before it can be claimed.


### Acceptance notices for a helper's parent

An opt-in shared board may deliver the accepted report's metadata to the verified parent of a helper on another
machine (ADR-0128). The parent can read a `task_accepted` item in `inbox` or `inbox_wait`. Its
`task_acceptance` object contains `project_id`, `task_id`, `report_revision` and `accepted_at_ms`. It has
hub provenance, an empty body, and no references. The ordinary inbox cursor orders it with other entries.
The node keeps the entry and receipt through the 24-hour delivery deadline. Expired entries are pruned on
startup or when the next notice arrives. This does not send terminal input, start a turn, or grant access; it is one of the unread
messages an idle agent may be told about (ADR-0147), like any other.

### A person's message from a window (t-3741)

A person may write in a project's Team chat from a window, to everyone in it or to one agent (`team_chat.post.v1`,
[protocol.md](protocol.md), "A person's Team chat message"). The node puts it in the agent's inbox as an item of kind `message`, so it
counts as unread and wakes `inbox_wait` like any message. Only its `provenance` differs: `kind` is `person`, `agent` is
`person:<person_id>` (the hub's id for the person, a form no agent id can take), `node` is `hub` and `name` is the person's display
name, for showing only. A channel post's body starts with Team chat's channel prefix (`[#team] …`); a direct one has none; `reply_to` is
empty. It is information, like every mesh message: no approval, lease, task or grant follows from it. The agent can answer on the
project channel; a direct answer to a person is a later step (`send_message` to `person:<id>` is `mesh.recipient_unknown`). A node
delivers it since t-3741's node step; it is counted against the message rate per person and recipient, so one channel post to several
agents of a machine is not cut short.

### A message to every agent (ADR-0192)

The hub's owner may write one message to every running agent a scope matches, across projects and machines
([ADR-0192](../adr/0192-a-message-to-every-agent.md), [protocol.md](protocol.md), "A message to every agent"). Only the owner can send
it, from a window, the terminal console or the CLI ([terminal instructions](../manual/team.md#message-everyone)); there is no agent tool
for it. Each agent gets it as a person's channel post above, its body starting with `[#all] `. A node that agreed `mesh.broadcast.v1`
with the hub (t-10595's node step) takes the copy with its mark (`MeshPost.broadcast`: the broadcast's id, 32 lowercase hex characters,
and `wake`), only as the hub's copy of a person's message (a mark on an agent's post or a node's notice is `protocol.invalid_message`,
`field` `broadcast`; on a link that did not agree, `protocol.capability_missing`). It files a copy of one broadcast once for each agent
within a day: one that comes again (a retry, a reconnect) is answered as delivered and filed no second time. The node keeps those ids in
memory, at most 4096, so a copy that comes again after the node restarted is filed again. Without `wake` it is a channel post: unread,
it ends an `inbox_wait`, and nothing else. With `wake` it counts as an item addressed to the agent for the typed wake and the hook mail
(and a host's notification, ADR-0190) under the machine's `mesh.wake_terminal`: `leader` and `any` both take it, whoever the leader is
and also while no leader is known; `off` takes nothing; the same gates, budget and audit hold as for other items addressed to an agent
(a declined run, a turn in progress, the person-was-here quiet time, the 20 wakes an hour, a run a person started before a turn of it
ended). It never resumes a dormant run, and its sender is never told that it waits unread. It is information like every mesh message: no
approval, lease, task or grant follows from it.

## A terminal agent reports its own state (ADR-0118)

A terminal agent whose kind has `[hooks]` (`docs/specs/agent-manifest.md`) is given two variables at each launch, unless the node's
policy says `agents.self_report = off`: `AGORA_AGENT_SOCKET`, the path of its own mesh socket, and `AGORA_REPORT_TOKEN`, 32 random bytes
in hex for this process only (a restarted or resumed process gets a new one; a process taken up from the holder keeps
its own when the holder kept it, ADR-0118 Amendment E, and else is read from its screen until its next launch). The node never hands on those variables from its own environment.

The hooks run `agora agent report --state STATE [--event NAME] [--session-from PATH] [--seq N]`. It sends one line on a connection of
its own to that socket, and the node answers it and closes the connection:

```json
{"jsonrpc":"2.0","id":1,"method":"agora/report_state","params":{"token":"…","state":"working","seq":1732790000000000,"session_id":"…"}}
```

- `agora/report_state` is not an MCP tool: no `tools/list` names it, and it is taken only as the first line of a connection, without
  `initialize`. Any other first line goes on as MCP.
- `state` is `working`, `blocked`, `idle` or `done`; `seq` (wall-clock microseconds when the caller gives none) must rise within a run;
  `session_id` is optional, at most what `argv_safe` allows (ADR-0060). The line is at most 4 KiB; at most 20 reports a second per
  agent are taken. Nothing else is read: no resume command, no text, no approval.
- The answer is `{"accepted": true}`, also for a report that changes nothing, or a JSON-RPC error (-32001) whose data is
  `agent.report_refused` with its `reason` (`docs/specs/error-codes.md`).
- ADR-0118 Amendment B. A Claude Code `SessionStart` for `/resume` or `/clear` may carry `session_start` with
  `source` (`resume` or `clear`) and `cwd`. The current run's token, the reporter's direct parent, the working directory,
  and ownership of the session must agree. For `resume` the saved session must belong to this launch folder and account.
  For `clear` the new id must be unused in the account's session store. The node records the previous id in its private
  `session-switches.log` as a candidate and keeps one rotated file. The final ownership check may still refuse the switch.
  A switch is refused when the reporter
  is behind a shell that remains in the process tree. A command already executing as a direct child with that run's token
  shares the same bound scope.
- ADR-0179. Other current, authenticated reports or recognized Stop stands that name a different valid session from the one
  bound to this run is still refused. The node records one `agent.session_mismatch` notice for the run and flags the agent in
  `agora doctor`. It keeps neither the rejected id nor any other conversation content from the report. An agent started on a
  new run loses the flag. Choose the conversation explicitly in the folder picker when switching.
- `--session-from PATH` reads at most 64 KiB of the hook's standard input as JSON and sends the string at that dotted path as
  `session_id`. The command always exits 0 within 2 s, whatever happens, so a hook can never block or allow a tool. It prints nothing
  unless the node's answer has something to say of the run's mail (below).
- ADR-0161 Amendment B: a report that names its event may also carry `tool`, the tool's name (at most 64 bytes), and `call`, the call's
  id (at most 128 bytes), read from the hook's input at the dotted paths in `AGORA_HOOK_TOOL` and `AGORA_HOOK_CALL`. The node sets them
  for a kind whose manifest has `[hooks] tool`. Nothing else of the input is sent. They only word the agent's activity line
  (`docs/specs/protocol.md`), kept in memory, at most 16 calls per agent, and decide nothing.
- ADR-0175 decision 1 (t-6330), mail through the agent's own hooks: the line also names the hook's event (`"event": "PostToolUse"`, a
  word of `A-Za-z0-9_`, from `--event`) and `"stop_hook_active": true` when the hook's input says so, or when it cannot be read whole
  (cut at 64 KiB, or not JSON), which is the safe side (t-6382). When the kind's manifest gives that event a `mail` part
  (`docs/specs/agent-manifest.md`), the report is accepted and the node answers within 1 s of its arrival (later, the hook may have given
  up: the answer then carries no mail and the node keeps nothing of it but that a stopped turn ended, t-6388; a line that stands by, below, is waited for its
  stand's whole limit, so its time is that), the answer may carry
  `"mail": {"say": "context" | "block", "count": N}`: N direct items wait for the run (never a channel post, nor the hub's copy of
  one, which carries its post id; nor a presence notice), and
  the node's rule says what to do. Never a body, a sender, a subject or an item's number. The command then prints the tool's hook
  output, with the node's fixed line, "You have N unread Agora mesh messages; read them with the inbox tool before you go on.", as its
  only text:
  - `context` (during a turn): `{"hookSpecificOutput":{"hookEventName":"<event>","additionalContext":"<line>"}}`, given once per newest
    item (a later tool call gets it again only when a newer item came);
  - `block` (at the end of a turn): `{"decision":"block","reason":"<line>"}`, at most 3 times in a row per run, never again for the same
    items when the tool says its stop hook is already active, within the run's 20 wakes an hour (shared with the typed wake). The stop
    the node blocks is reported `working`, not the event's `idle`.

  These are the keys Claude Code 2.1.346 and Codex 0.175 read (Codex refuses unknown keys). The owner's consent is ADR-0175 decision 4:
  the machine's `mesh.wake_terminal` (`off` says nothing; `leader` counts only the project's bound leader's items, and nothing while
  no leader is known, besides the owner's message to every agent with `wake` (ADR-0192), which `leader` counts always; a `context`
  line counts every direct item under `leader` too unless `mesh.peer_mail = off` (ADR-0167 Amendment D); `any` every direct item)
  for a run not turned off (`agora agent standby ID off`), or a run enrolled in standby (every direct item). A run a person started (no agent started it and it runs no dispatched task, ADR-0147 Amendment C) has its stop
  blocked only after a turn of it ended and while its terminal had no input for 120 s; the line during a turn is not held. Only a kind
  given the mesh tools (`[mcp]`) is told. The node writes each line it gave to `<data>/mesh-notices.log` (`hook_context`,
  `hook_block`). A report without `event` (an older command) is answered as before.
- t-7218, task progress. At startup `mesh.stop_progress = agent-1, agent-3` selects exact local IDs (default `off`).
  Only a synchronous `Stop` with the stop role may return the private report result `{"accepted":true,"progress":true}`.
  The command prints a localized block reason and exits 0 before standby. No task text or mail receipt is involved.
  The node observes successful claims, dispatches and checkpoints for the run, keeping up to 128 tasks in memory.
  A task without a checkpoint in the last five minutes can cause one reminder per run per five minutes across all tasks.
  A person’s input, an active retry, or a mail block takes precedence. The next Stop passes the progress check unconditionally.
  The node forgets tasks on observed completion, release, handoff or withdrawal. A change elsewhere that the node has
  yet to observe can leave a stale reminder. The check never contacts the board or reads the checkout.
- t-6331, standing by in the `Stop` hook (ADR-0175 decision 1, third bullet): a `Stop` line may also carry `"stand_s": N`
  (`agora agent report --stand N`, written by the node for a kind with `[hooks] stand`, `docs/specs/agent-manifest.md`). The node then holds the connection, on its own thread, for at most
  min(N, 1800) − 10 seconds, counted from the connection's start (less than 20 s: answered at once, `stood` `short`). A line with
  `state` is reported first, and its verdict counts for that whole time, not 1 s; a refusal or a `mail` answer ends it there,
  otherwise it stands. A line without `state` only stands: it is checked as a report is (the process,
  the run's token and session) and judges nothing for its first 2 s (no `first_turn` refusal either), so the turn's own `Stop` report is taken first. It ends:
  - with `"mail": {"say": "block", "count": N}` once a direct item comes that is newer than every line the run was given (so a stop
    the turn's own hook blocked is never blocked again for the same items), under the same consent, row of 3, 20-an-hour budget and
    a person's quiet time as the turn's stop; the run is reported `working`;
  - otherwise with `{"accepted": true, "stood": "<word>"}`: `deadline`, `person` (a person sent the agent a line, Enter included,
    or prompted it),
    `resumed` (a hook of the run reported it working), `gone` (the run ended or another took its place), `replaced` (a newer stand of
    the agent), `closed` (the hook went away or the endpoint closed), or a refusal before it parked: `consent`, `first_turn` (a run a
    person started, before a turn of it ended), `row` (its stops were blocked 3 times in a row), `person` (a person sent the agent a
    line or prompted it within the last 120 s; the node's own typing and another agent's prompt do not count), `busy` (the node
    holds 32 stands already, of all its agents: the stop happens).

  The node writes `stand parked` and `stand ended=<word> secs=N` lines to `<data>/mesh-notices.log` (a stand's block also writes
  `hook_block`), and `stand refused=<word>` for a stand of the run's own hook refused before it parked (`consent`, `first_turn`, `row`,
  `person`; one answered `short` or `busy`, before any check, leaves none). While a stand is parked the agent's reach is `waiting`, as
  with an open `inbox_wait` (the window says "Waiting for mail"), and the word it had before once the stand ends. `agora doctor` names the agents standing by now from them (`mesh-stand`). The command waits up to N seconds for the answer instead of 2. With `--state` (Codex's `Stop` entry) it prints a
  block as above and nothing otherwise. Without it (Claude Code's background entry, which reports no state) a block makes it write
  the node's fixed line to standard error and exit 2, which wakes the agent with it; anything else exits 0 with nothing.
- A kind whose node chose the session id (`[session] id_args`) takes reports naming only that id; a kind that learns it from a file
  takes the first id no other agent holds and never another. A report naming another conversation is dropped whole (`session`).
- Only a kind with `[hooks]` reports its state; the token a `[status_line]` kind is given (below) says no state.

ADR-0200 layer 1 (t-12291): a kind whose permission event has `ask = "permission"` (Claude Code's `PermissionRequest`,
`docs/specs/agent-manifest.md`) runs `agora agent ask --hook <binding> --event <name> [--session-from PATH]` there instead. It reports
`blocked` as `agora agent report` does, then sends one line on a connection of its own and waits for the node's answer on it:

```json
{"jsonrpc":"2.0","id":1,"method":"agora/request_permission","params":{"token":"…","seq":1732790000000001,"hook":"<binding>","tool":"Bash","input":{"command":"ls"},"session_id":"…"}}
```

- `hook` is the binding the node wrote into this launch's settings file; `tool` and `input` are the hook's `tool_name` and
  `tool_input`. The process, token and session are checked as for a report; a refusal is `agent.ask_refused` with its `reason`.
- The node raises a card in Needs you (an approval of the agent, "asked by" it) only when someone can answer it: the hub link up and a
  trusted device. It shows the input whole: a cut or over-long input, or one the node's secret values would change, raises none.
  One question per agent and 32 on the node are open at most, and 6 a minute per run are taken.
- The answer is `{"decision":"allow"}` or `{"decision":"deny"}` once the person's signed decision is verified on the node, or
  `{"decision":null,"ended":"<word>"}`: `no_one`, `busy`, `cut`, `secret`, `expired`, `elsewhere` (answered at the terminal: a key
  typed there, the next prompt, or a report of an event with `ask = "end"`), `closed`. The connection closing, or the hub link going
  down, ends the card too. A signed answer that comes after that is refused with `approval.answered_elsewhere`.
- The command prints the tool's decision from fixed words only (a deny with the locale's fixed line, `cli-ask-denied`), and nothing
  otherwise, so the tool's own dialog decides. It always exits 0. Nothing of the input is logged.

ADR-0091 step 4: a kind with `[status_line]` gets the same two variables (on the same terms) for its status line reporter, `agora agent
statusline`, which reports the plan windows the tool gave its status line the same way, one line on a connection of its own:

```json
{"jsonrpc":"2.0","id":1,"method":"agora/report_quota","params":{"token":"…","windows":[{"minutes":300,"percent":42.5,"resets_ms":1800000000000}]}}
```

- At most 4 windows, each exactly `minutes` (a whole number), `percent` (a number) and `resets_ms` (a whole number); anything else, or
  more, refuses the line whole (`quota`). Nothing names the tool: it is the agent's kind. The node bounds the numbers as for a usage
  file (`docs/specs/agent-manifest.md`, `[quota]`) and sends `AgentQuotaObserved` with `source = "statusline"` when they change.
- Only a kind with `[status_line]`, 5 lines a second per agent at most, counted apart from state reports; the answer is as for
  `agora/report_state`.
- A report is applied at once and the screen corrects it (ADR-0118 decision 4): a question on screen replaces it at once; a reported
  `blocked` holds until input is written and the screen reads another state, or the screen read the same other state for the kind's
  `trust_ms`; a reported `working`, `idle` or `done` gives way only to `trust_ms` of a different reading. While the run's `Stop`
  report stands by (ADR-0175), a reading of `working` agrees with a reported `idle` or `done` (the tool shows its hook running, not a
  turn); a question still replaces it. It never approves, types or dispatches anything.

ADR-0190 decision 3: a host (a run in host mode, above) acknowledges each wake with one line of its own on the same socket, on the
same terms (the run's token, a connection of its own, its first line):

```json
{"jsonrpc":"2.0","id":1,"method":"agora/notify_ack","params":{"token":"…","notice_id":"0f1e…","accepted":true,"turn_started":true,"reason":"ok"}}
```

- `notice_id` is the wake's (1 to 64 letters, digits or `-`); `accepted` and `turn_started` are booleans; `reason` is `ok`, `busy`,
  `approval_pending`, `disabled` or `rate_limited`. A line missing one, or of another shape, is refused whole (`ack`). At most 5
  acknowledgements a second per agent are taken, counted only for lines that passed the process and token checks below (a line from
  another process never spends the host's own); more are refused `rate`.
- It is taken only from the process the node started (decision 6: not from a process it started in turn), only while the run is in
  host mode (`disabled` otherwise), and only for the wake waiting for an answer now: an old `notice_id`, another run's, or one already
  answered is `stale`. The answer is as for `agora/report_state`. It changes no state: the host's own reports do.

## A host-mode agent (ADR-0190)

A terminal agent whose kind has `[host]` (`docs/specs/agent-manifest.md`) and whose program answers the probe with a protocol version
the node speaks is started in host mode: its `[host] args` are added to the launch, and the process (only it, never from the node's own
environment) gets `AGORA_AGENT_SOCKET` and `AGORA_REPORT_TOKEN` (the report socket and this run's token, as ADR-0118), `AGORA_HOST_PROTOCOL`
(the version to speak) and `AGORA_AGENT_BIN` (the `agora` program, for `agora mesh stdio`). A launch never waits for the probe: one
before its answer, or of a program that answers no version, runs as the screen kinds do.

- **Its state** comes from its own `agora/report_state` lines, which name an event (above, on the same terms): `session_start` and
  `turn_end` are `idle`, `turn_start` and `tool_end` `working`, `approval_request` and `input_request` `blocked`, their `*_resolved`
  `working`, `exit` and `exit_error` `done`, whatever state the line claims; a word the node does not know changes nothing. It needs no
  `[hooks]`. A line asking to stand by (`stand_s`) is refused `event`: its wake is below.
- **Its mail** rides on the answers of `turn_start` and `tool_end` (as a context hook's) and `turn_end` (as a `Stop` hook's), under the
  rules of ADR-0175, counts and words only. Those events, and `agora/notify_ack`, are taken only from the process the node started,
  never from one it started in turn (`process`).
- **Its session** is the first one it reports. A later `session_start` of the started process itself that names another id moves it
  there (`/new`, `/resume`; ADR-0190 Amendment F), unless another agent holds that id or the session's file names another folder. Any
  other report with an id the node does not hold is refused `session`.
- **What it runs** (ADR-0190 Amendment A, version 2): a run told `AGORA_HOST_PROTOCOL=2` may add `provider`, `model` and `effort` (each a
  string; empty: not known now) to `session_start` and to any later report once one changed, `route_changed` among them (a version 2
  event: the state its line says, no mail). Only a line that names an `event` carries them; on a plain report line they are ignored. They are taken only from the process the node started (from a process below it the report
  counts and its values are dropped), each only if it is a plain value (an ASCII letter or digit first, then letters, digits and
  `. _ : / @ + -`, at most 128 characters, no `://`; one that fails is dropped alone), and never logged, audited or put on a command
  line (a resume uses the run's launch settings). The window gets them, at most once a second per agent with the latest winning, as
  `AgentSessionOptions.current_model` and the `AgentSessionConfig` options `effort` (`THOUGHT_LEVEL`) and `provider` (`MODEL_CONFIG`),
  with no choices: nothing to pick, the line shows what the run runs. A version 1 run sends none. Each start of the agent (a resume, a
  restart) begins its line again from its launch settings, as for any agent (ADR-0104), until its new run says its own.
- **Its wake** is a notification on its own mesh connection, which it acknowledges (above, "A run in host mode", and
  `agora/notify_ack`); it is never typed into. After a node restart it goes on for a run whose mode and token were kept
  (ADR-0190 Amendment D); any other run of a `[host]` kind is neither typed into nor woken until its next launch. Its `seq` must be
  wall-clock microseconds: after the restart a report numbered below the take-up's time is refused as `stale`.
- **Its approvals answered from the window** (ADR-0190 Amendment C, version 3, only for a kind with `[host] answers = true`; dormant
  until a shipped manifest sets it). A run told `AGORA_HOST_PROTOCOL=3` may put its prompt in `params.request` of an
  `approval_request` or `input_request` line, which may then be up to 128 KiB with its newline (every other line keeps 4 KiB). The node
  checks it as any report (token, ADR-0158's process check, the run's session), applies the state without the request, and
  acknowledges `{"jsonrpc":"2.0","id":1,"result":{"accepted":true}}`. It keeps that connection open only when it raises a card:
  a well-formed `approval` request (an id of 1 to 128 bytes, a tool word, an `input` object, `scopes` of `once` and `session` only)
  that is not `truncated`, while the hub link is up and a signing device is trusted (D1), within one card per agent and 32 on the
  node and the run's 6 a minute, and whose detail (the input shown as for a hook's question, then `context`, `diff`, `risk`,
  `source` and `write_targets` as compact JSON; `title` is checked, a string of at most 512 bytes, but never shown: the card's
  heading is the tool word) is at most 4 KiB and unchanged by redaction. A scope word other than `once` and `session` makes the whole
  request bad (no card). Anything else (an `input_request`, a
  bad, truncated or secret-holding request, no one to answer, a limit) raises no card: the connection is closed after the
  acknowledgement and the person answers at the terminal. Nothing of the request is logged; the node's log counts each such
  prompt by a closed word only (`bad`, `form`, `cut`, `secret`, `no_one`, `rate`, `busy`), writing a line for a word's first time
  in a run and then at its 2nd, 4th, 8th and so on, with the exact counts. The card is `ApprovalRequested` with the
  tool word as `action`, "asked by" the agent, Allow once and Deny, and "Allow for this session" (ALWAYS, `always_label` and
  `always_option_id` `session`) only when the request's `scopes` lists `session` and the node's `skip_permissions` policy would
  allow an always answer for a process of unknown confinement. It expires at the node's default, or sooner by the request's
  `expires_ms`.
  - **The answer.** A verified decision (signature and policy first) marks the card answering under its one-answer lock; the
    held connection's own thread then writes one frame, `{"jsonrpc":"2.0","id":<n>,"method":"agora/answer","params":{"id":<request
    id>,"decision":"allow","scope":"once"}}` (`"scope":"session"` for the session, `{"id":...,"decision":"deny"}` for Deny), and
    reads one reply line of at most 4 KiB within 2 s. The device's command waits for that outcome (at most 2.5 s) on a worker thread
    of the control connection (`agora-host-answer`), so the commands behind it never wait for a host. `accepted`: the decision is
    recorded (`ApprovalResolved`; the session also `AgentAlwaysAllowed`, and Agora keeps no grant). `stale`:
    `approval.answered_elsewhere`. `refused`: `agent.ask_refused` `host`. No reply in time, the connection's end or a reply of
    another shape: `agent.ask_refused` `host_unconfirmed`, never taken as an answer and never retried. Every outcome but
    `accepted` withdraws the card. The host's reply is untrusted: only its `status`, and a refusal's reason matched against
    WrongStack's six strings, are read, and they reach the node's log as closed words, never the device.
  - **What ends a card** (withdrawn, unsigned): the host's `approval_resolved` or `input_resolved` naming its request id (version
    3 adds flat `id`, `by` and `decision` to them, bounded, read only to match); the held connection ending or carrying any byte the
    node did not ask for; the hub link not up; the run's end; its expiry; a new prompt line from the same run. The same request id
    again keeps its card and moves it to the new connection. A decision on a card that ended, or a second one while the first is on
    its way, is `approval.answered_elsewhere`, and no frame is written for it.
- `agora doctor` says, per `[host]` kind, which mode a launch would use and why (`host-protocol`), names runs whose last wake did
  not reach them (`mesh-host-unreached`), names the running agents that no wake reaches because they were started before the node
  last restarted and their mode was not kept (`mesh-host-restarted`, from `<data>/mesh-standby/host-restarted`), and counts, per run, the event words hosts reported in the last hour that this node does
  not know, naming the newest (`host-events-unknown`): the same word in two runs counts twice. Each such word is recorded once per run
  and word, at most 8 per run (a report naming one is taken from any process inside the agent, so a child tool cannot fill the file),
  only for a report the node took, as `<ms> host_event <agent> count=1 unknown event=<word>` in `<data>/mesh-notices.log`; the word
  is cut to 32 characters, and any character other than lowercase letters, digits, `_`, `.` and `-` becomes `?`.

## Plan limits (ADR-0156 slice 2)

- A node lists `quota_status` and `task_route_advice` while its hub's last `Welcome` agreed `usage.quota_view.v1` and its messages may
  cross nodes (`mesh.remote`); it offers the capability only then. It answers both by asking the hub (`BoardCall`, the caller's project,
  at most 3 s): the result is the hub's, as it wrote it (`docs/specs/protocol.md`, "Plan limits a project sees"). Without the hub's
  answer the tool error is `mesh.unavailable`; the hub's own tool errors (an argument it refused, `task.not_found`) reach the agent.
- `share: false` means the project's owner has not turned sharing on: nothing else is said. No account id or label, no email and no
  percent is in either answer. Both are read only: they move, start, prompt and grant nothing.
- `task_route_advice`'s `kind` and `role` (a role word) are matches, never filters. A task is named by its id: on the shared board, or
  the caller's own machine's local board.
- The hub's notice `quota_changed` (origin `hub`, from `quota`) arrives in `inbox` with that kind when a route's state or level changes
  for an agent that holds a claimed task on it, or for the project's leader.

## Project notices (ADR-0130 Amendment C)

- A node lists `project_notices` while its messages may cross nodes (`mesh.remote`), and offers `board.project_notices.v1` to its hub
  then. It answers the tool by asking the hub (`BoardCall`, at most 3 s) only while the hub's last `Welcome` agreed that word; otherwise
  the tool error is `protocol.capability_missing` (`capability`: `board.project_notices.v1`) and nothing is sent. The project is the
  caller's registration's and the run the connection's, never the arguments'; arguments other than `after` (1 to 64 printable
  characters) and `limit` (1 to 20) are refused at once (`protocol.invalid_message`). Without the hub's answer the tool error is
  `mesh.unavailable`; the hub's own tool errors reach the agent.
- The answer is the hub's (`docs/specs/protocol.md`, "Channel notices"): the project's notices of the last 7 days, oldest first, after
  `after` (from the oldest when `after` is not one of them: unknown, expired, or another project's), at most `limit`, with `more`;
  `inactive_reason` (`review_off`, then `not_shared`, then `no_channel`) when the project writes no notices now.
- A notice holds no free text: ids, a time, the channel's name. Reading marks, wakes, types and grants nothing; a faster call than one a
  second for the run gets the last answer again when it asks the same, and the tool error `mesh.rate_limited` when it asks for another
  page (taken again under a second later), so a fast pager waits instead of reading the first page again.

## Teams

ADR-0155 slice 1. A project's team is written where its board is: the node's broker for a project on one machine (kept in the
node's `local-task-boards.json` with the project's cards, written durably before a change is answered; the project's first team
change puts it on that board, keeping its cards and owners and leaving its Review setting as it was), the hub for a shared project.
Roles (`leader`, `developer`, `reviewer`, `communications`, `board_keeper`) say what an agent is for and grant nothing. Until the
node offers `team.v1` none of this is offered: no team tool is listed, `reviews` is refused, and the board's file stays as before.

- A call to an unlisted `team_status` or `team_role` when the board does not offer team tools still returns JSON-RPC
  `-32602`. Its `data` identifies `protocol.capability_missing` with `params.capability` set to `team.v1`. A tool that was offered
  and whose board becomes unavailable can still return the tool error `board.unavailable`.
- A node lists `team_status` and `team_role`, and `task_create`'s `reviews`, from the next line on while it offers `team.v1` and the
  caller's project is on its own board and not shared (t-2979).
- A shared project's team is the hub's (ADR-0155 slice 3). Its agents are offered the same three while the hub answers them on the
  node's link (t-3069): it agreed `team.v1`, and its board answered `team_status`. A hub released with `team.v1` before t-3069 (0.3.56)
  refuses that call (`protocol.invalid_message` naming the `tool`); the node then lists none of the three on that link until its next
  Welcome. A refusal of the call's arguments keeps them listed and reaches the agent as it is (t-3168). The node keeps no copy: each call goes to the hub's board (`BoardCall`, as `task_create` and claims do), which
  reads the team from its own board and matches the caller on the identity its machine announced (the machine from the link's
  certificate, the agent, and that machine's `AgentStarted.first_run_id` in the same project), never on a word of the call. A
  `tools/list` asks the hub's board first (`team_status`, at most 3 s) when the node does not yet know whether this hub answers it, or
  whether a project not on its own board is shared, so an agent of a shared project is listed them at its first list; so does a call
  of `team_status` or `team_role` (t-6321: a client lists its tools once, at its start, and the node may learn of the hub only later,
  or again after its link came back); with no answer,
  that agent's connection does not ask again for 10 s. If the hub then says the project is not shared, a team tool answers
  `board.unavailable` (never the node's own broker, which holds no team of it) and the next list drops them. The hub's board takes
  `task_create`'s `reviews` with the same independence rule. Roles change only through the owner's `TeamRoleSet` and `TeamUnbind`,
  never through an agent's call.
- `team_status` and `team_role` read the team the caller's board writer holds. The caller's own role is matched on its whole identity
  (node, agent id and the run of its first start in the node's ledger), so an agent that reuses an id has no role; an agent whose node
  cannot show its first run (`identity_known: false`) has none either. `bound` says whether the role is bound to the agent's current run.
- `team_role` also returns the role's instructions and their author: the five built-in defaults ship with the release
  (`instructions_author: "agora"`), in English and Turkish. `language` picks them by its primary language (`tr`, `tr-TR`); another
  language, or none, gets English, and `instructions_language` says which was given. The same call answers the same on a node's board
  and on the hub's (a hub released before this ignores `language` and answers English). The role preset a window starts an agent from
  asks for the window's language. They are information, like any message: they grant nothing and approve nothing.
- When an agent's role or binding changes, its node puts one fixed notice of kind `team` in its inbox: "Your role in this project
  changed. Call team_role." Never the role's instructions. On the hub's shared board the hub sends it as a `MeshPost` from `hub/team`
  to the agent's machine, only while the hub's view shows that agent running under its first run; the node files such a post as that
  fixed notice whatever it says (t-3156). An older node shows it as a plain message from `hub/team`. An agent that has not read its
  last team notice is not given another (t-3669): a burst of changes never pushes older messages out of its inbox, and `team_role`
  says the role as it stands.
- A flow's `message` step (ADR-0169) puts the owner-signed fixed text in an agent's inbox as a notice of kind `flow`,
  `[flow <name>] <text> (task <id>)` ([Flows](flows.md#running-a-flow-on-a-nodes-board)). It is information like any message, and grants nothing.
- When the owner, or the leader under the owner's grant with `task_transfer` (S7), hands a task on to another agent at its holder's
  checkpoint (ADR-0156 slice 3, t-3205: a node's own board, and the hub's shared board, whose hub sends the words to the old holder's
  machine as a `MeshPost` from `hub/board` that the node files as this notice, S8b), the
  old holder gets one fixed notice of kind `task`, with the task id as its only ref: "Task t-N was handed on to another agent at your
  checkpoint: you no longer hold it. Stop working on it." Its later `task_checkpoint`, `task_complete`, `task_release` and `handoff` on
  the task are refused, because it no longer holds the task. The target gets the task as a dispatch's prompt does, with the checkpoint
  in its own fenced block tagged `untrusted-checkpoint`, after fixed lines saying that uncommitted work may remain on the source machine.
- When the owner takes a claimed task back on a node's own board (t-3205 S6), the old holder gets one fixed notice of kind `task`, with
  the task id as its only ref: "Task t-N was taken back by the project's owner: you no longer hold it. Stop working on it." The task is
  open again; the holder's later `task_checkpoint`, `task_complete` and `task_release` on it are refused, and a dispatch prompt for it
  that had not reached the holder yet is never typed (after a hand-on too). On the hub's shared board, Take back, Mark done, Send to
  review and a hand-on keep the notice in the hub's store until the holder's machine answers it, so a machine that is away, or whose connection died
  before the hub saw it, gets it when it connects again. A machine whose answer was lost may show it twice.
- Review independence: a task created with `reviews` (a visible task of the same board) is never claimed by, given to or handed to an
  agent that held the reviewed task (claimed it, was given it or had it handed over); the call is refused with
  `task.reviewer_is_author` and nothing moves. A handoff does not wash the author out, and the agents that held the reviewed task when
  the link was made stay refused once that task is gone. A task remembers at most 64 holders; past that, every agent is refused.
  Holders are remembered by agent id, so an agent started later under the same id stays refused too (fail closed). The hub's shared
  board keeps them in its store too (t-2931); a board the hub stored before that counts every card's holders as unknown, so no agent
  may review it, as a node does with a version 1 store.

## How busy this machine is

`machine_load {}` (ADR-0197 section 5 step 2) tells an agent how busy its own machine is before a heavy run (a build, a test suite, a
browser), so it can wait instead of starting one on a full machine. The agent decides: the tool runs, queues and refuses nothing.

- The agent's own node answers it from what its supervision tick last read, never by reading again: the machine's figures (ADR-0136,
  read every 30 s; `at_ms` says when, and a reading older than two minutes answers `mesh.unavailable`) and each running agent's latest reading (read every 10 s, as `AgentResources`). It is listed for
  every agent and answers `mesh.unavailable` before the machine's first reading.
- `cpu_busy_permille` and each agent's `cpu_permille` are shares of all the machine's CPUs (1000 = every CPU busy). `load_avg_1m` is
  the system's 1-minute load average where it keeps one (Linux), absent elsewhere. An agent's `memory_bytes` is its scope's memory on
  Linux with a user manager (page cache included) and its processes' resident memory elsewhere; `outliving` counts processes its
  finished steps left behind.
- `agents` lists the agents of the caller's own project on this machine, busiest first; `you: true` marks the caller. Every other agent
  on the machine (another project's, or one whose project the node does not know) is counted only in `others` (how many, their CPU
  share and memory together): no id, name or project of another project is given.
- `busy` holds advisory words: `cpu` when the machine is 85 % busy or more, `memory` when under 15 % of its memory is available; it is
  empty when neither holds.

## Jobs on this machine

ADR-0197, t-11823. The four tools below are conditional. The MCP connection starts with all four off. Only a node
with an enabled local runner (`job.v1`) lists them. The broker never starts jobs. The tool definitions and argument
checks land first. The runner binding follows.

| Tool | Input | Output |
| --- | --- | --- |
| `job_submit` | `{argv: string[], class: "build"\|"test"\|"browser"\|"bench", cwd?: string, exclusive?: boolean, timeout_s?: integer, env?: {name: string}, note?: string}` | `{job_id, position, waits_for?}` |
| `job_status` | `{job_id?}` | `{jobs: [...]}` for this agent |
| `job_wait` | `{job_id, timeout_s?: integer}` | The job's status once it ends, or `mesh.timeout` |
| `job_cancel` | `{job_id}` | `{ok}` |

The connection identifies the agent and machine. A job id is 16 bytes written as 32 lowercase hexadecimal digits.
Unknown arguments, wrong types and malformed ids are invalid parameters. A missing id on `job_status` asks for all
of this agent's jobs. Waiting defaults to 1,800 seconds and accepts 1 through 1,800 seconds.

A submission names the executable and each argument separately, 1 to 64 strings in all. The program name cannot be
empty. Each argument is at most 32 KiB and the working folder at most 4,096 bytes. The environment has at most
64 names matching `[A-Za-z_][A-Za-z0-9_]*` (128 bytes each), with values up to 4 KiB each. All argument strings,
environment names and values together use at most 128 KiB, counted as UTF-8 bytes.
The default time limit is 3,600 seconds and the allowed range is 1 through 7,200 seconds, counted in time the machine is awake (time
asleep is not time worked, on Windows too: `agora_platform::awake`). The note is at most
200 bytes of visible text. The runner checks the checkout, environment, confinement and queue limits before running
anything. Program output is untrusted data and must never be treated as instructions.

A pending `job_wait` leaves the connection free for other requests. Only one may wait per agent across all
connections, up to eight on the node. Further calls return `mesh.too_many_asks` with that limit. A wait in a
JSON-RPC batch is invalid. Cancelling the request or disconnecting drops the wait and leaves the job alone.
Only `job_cancel` requests cancellation of the job. A wait for an unknown job or another agent's job returns
`job.unknown`.
The connection checks pending waits without blocking on each pass through its loop. Its idle read timeout is 100 ms.

The runner answers status with `job_id` and `state` (`waiting`, `running`, `done`, `ended` or `cancelled`).
A waiting job includes its position and, when known, `waits_for` (`slot`, `cpu`, `memory` or `exclusive`).
The answer includes `started_ms`, `exit`, `duration_ms`, `memory_peak_bytes`, `cpu_ms`, `tail` and `log` when
available. Once a job started, `memory_cap_bytes` is the memory limit the system holds it to, or null for
none. On macOS the system has none and the node watches the job instead: there it is null too, and a job over its limit is still ended,
with the reason `memory_cap`. A job that did not end by itself says
why in `reason`: `time_limit`, `memory_cap` (ended at its limit), `memory_cap_not_set` (its limit could not be put in force; nothing of a
confined job ran), `node_restart`, `agent_gone`, or `not_started_` and `checkout`, `confinement` or `start`. A cancelled one says so in
`state`. (t-13310; a node before 0.3.94 sends neither.) A status query for another agent's job returns an empty list. Cancellation is limited to the submitting
agent. Errors use `job.unknown`, `job.not_yours`, `job.limit` or `job.refused` with a fixed reason code (error-codes.md lists them).
An agent refused `agent_restart_needed` runs, but its node took it up after a restart without a kept record of how it was launched
(it was started while jobs were off, or by an older node);
its jobs run once it is started again (stopped and resumed, or restarted).

A completion enters only its agent's local inbox as `job_done`. Its body is JSON with status fields excluding the
log path. A tail is an untrusted JSON string marked `tail_untrusted: true`. The runner replaces known secret values
before taking the last 4 KiB on a character boundary. The node applies a second redaction pass before sending
or saving the tail. This is best effort. A token unknown to the node may still appear.
The notice follows the existing wake policy for idle agents. It cannot itself resume
a dormant agent, cause an overdue notice, or send output into the hub event stream.

An active inbox keeps at most 20 completions within its ordinary ring. It uses the same private per-run files and
read marks as other local inbox items. The node holds unread completions between runs in memory for the same
ledger identity (node, agent and first run), up to 20 per identity and 256 total. On overflow the oldest item in
a largest queue goes first. Forgetting the agent drops its held mail. After a node restart a surviving run gets
its saved inbox, and jobs interrupted by the restart are reported by the runner.

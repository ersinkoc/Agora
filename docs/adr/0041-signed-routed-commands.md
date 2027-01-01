# 0041. User-signed grants for sensitive commands routed through the hub
Status: Accepted: 2026-11-09 (maintainer's explicit approval in chat)
Date: 2026-11-09

## Context
ADR-0020 says a hub breach "cannot execute privileged actions on nodes": the node enforces policy, and sensitive actions need a
signature from a trusted device (ADR-0028). What the node enforces today is narrower: `approval_required` covers what *an agent asks to
do* (an approval request the user signs). The commands a client sends through the hub (ADR-0029) are not covered: `agent.start`,
`agent.prompt`, `agent.set_mode`, `terminal.open`, `terminal.input`, `files.write`, `worktree.*` run as soon as they reach the node. A
compromised hub, or a stolen client session (T2), can therefore start an agent and type into it, which is code execution on the machine.
The Codex review of 2026-11-09 found this (`docs/reviews/2026-11-09-codex-security-surfaces.md`, finding 1); the threat model (T1) now says it.

Signing every keystroke is not workable, and neither is a prompt on every `agent.prompt`. The signature has to buy a *grant* that covers
a stretch of use.

## Decision
1. **A grant, signed by a trusted device, authorises a class of commands for one scope and a short time.** The signed message is
   `agora-grant-v1 NUL node_id NUL grant_id NUL scope NUL commands NUL expires_at_ms` (the same ES256 scheme and trusted-devices file as
   ADR-0028). `scope` is `node` (all agents on the node), `agent:<id>` or `project:<id>`; `commands` is a list of command names; the
   expiry is at most 8 hours after issue (default 1 hour).
2. **The node stores grants in memory only** and checks one on every routed command that its policy lists in a new line of the policy
   file, `signed_commands = agent.start, agent.prompt, terminal.input, ...` (a prefix ending in `*` or `*` works as for
   `approval_required`). A command that is listed and has no live grant is refused with `approval.grant_required` and the name of the
   command; nothing runs. Grants are lost on restart on purpose.
3. **Defaults.** An absent `signed_commands` line means today's behaviour, so nothing changes for a machine until its owner sets the policy
   (a deliberate change, like the existing policy lines; the hub cannot change the file). The documented recommendation for a machine
   that is not a throwaway is `agent.start, terminal.input, files.write`, so reading (list, diff, history, chat, terminal output) stays free.
   *Annotation (t-832 F2240, 2026-12-03):* the recommended line is now `agent.start, agent.prompt, task.dispatch, terminal.input, files.write`. With the line above, a
   routed `agent.prompt` or `task.dispatch` needed no grant, yet for a terminal agent each types its text and Enter into the agent's
   terminal just as `terminal.input` does, so a compromised hub could still type into every terminal agent unsigned. The matching rule is
   unchanged (a command is gated by its own name); Amendment A below (Accepted 2026-12-03) makes the gate follow the effect instead.
   `agora doctor` warned about a line that gates `terminal.input` but not those two (`signed-commands-typing-gap`); with Amendment A built
   (t-944) there is no such gap and the warning is gone: doctor lists the class spelled out.
4. **Protocol (new messages and numbers only, ADR-0006).** `GrantCreate { grant_id, scope, commands[], expires_at_ms, signer_device_id,
   signature }` as a new routed command, answered with `Empty` or the error; `CommandRequest` is unchanged. A grant created through the
   hub is verified on the node, so a hub that forges one fails the signature check. `GrantList` / `GrantRevoke` let the owner see and end
   grants (revocation needs no signature: ending access is always allowed to a signed-in client).
5. **Local control socket is not affected.** A command that arrives on the node's own socket (the person at that machine, or an agent's
   own tools) is not routed through the hub and needs no grant.
6. **Web client.** The console asks for a grant when a command is refused with `approval.grant_required`, shows what it covers and for
   how long, signs it with the device key already used for approvals, and then repeats the command. No UI text names internal terms: "Allow
   typing into this agent for 1 hour".
   *Annotation (#810):* a grant asked after a refusal covers the refused command only, for the one agent and one hour, and the question
   names that command and the agent (typing, sending messages, stopping and the like are asked separately). It is never wider than the
   sentence the user answered.
   *Annotation (t-3728, slices 1 to 5 of Amendment B option C):* typing is asked in the terminal's own bar, not a dialog, and nothing
   typed is lost: the refused key and every key typed while the bar shows wait in order and are typed once the grant is given (Not now
   drops them). The bar offers the length (15 min to 8 h, signed 5 minutes under the node's cap for clock skew), the scope (this
   agent, its project, its machine) and, for a wider scope, messages to agents without a terminal (`agent.prompt`), and its sentence
   states exactly the grant signed. A live grant shows as a chip in the agent's pane with the minutes left and End (t-4403: a grant for
   the agent alone at the pane's bottom, under the terminal; one for a whole project or machine once in the window's status bar). The owner's window
   offers every scope; since t-3777 (ADR-0049) a member's window offers Allow and the chip too, for an agent in its own
   projects or one of those projects, never its machine: the hub lets a member's `GrantCreate` through only for those scopes, shows it
   only the grants of `GrantList` that its own devices signed for them, and sends its `GrantRevoke` only after the machine's own list
   shows the grant is one of those; a grant the owner or another member signed for the same project is not the member's to see or end. A
   member's bar for a terminal that names no agent (a machine-wide ask) asks it to have the owner allow it.
   *Slice 4 (t-3816):* asking ahead is Extend: from 5 minutes before a live grant ends, the chip offers to sign it again (same scope,
   same typing commands, the device's last chosen length) with one press that leaves the keyboard in the terminal, then ends the old
   grant; only a grant of typing alone is extended. The chip reads the grants again after the window's link or the machine comes back.
   Since t-3777 the chip prefers a grant one of the person's own devices signed, and Extend is offered only for such a grant: one a
   member signed, seen in the owner's window, shows End and runs out, so the owner never takes over a member's grant, which its signer
   could then no longer end. Since t-5452 (agora-ac's N1 on slice 5), only a grant this device signed itself: one a compromised hub lists
   under the person's device id is never signed again with one press (`terminal/signedHere.ts`).
   *Slice 5 (t-3818):* when a machine or the window's link comes back and none of the grants the window had listed there is still
   running (a restart ends them all; when some remain, the others were ended by someone), one card asks once to allow again the typing
   grants among them that the person's own devices signed (since t-5452, this device itself, exactly so), each as it was (reach,
   messages, time left); one Allow reads the machine's
   grants again and signs each still missing with the same scope and commands and the same end, never a later one. Not now drops it.
   With it, option C is built.

## Security
- Closes T1 for the listed commands: a compromised hub cannot create a grant, so it cannot start or drive an agent on a node whose policy
  lists them. It can still deny service and read what the hub already sees (metadata, terminal output it relays).
- A stolen client session (T2) cannot sign a grant without the device key (passkey or non-extractable key), so it can read but not act.
- Replay: a grant is bound to the node id, a random grant id and an expiry; the node refuses a grant id it has seen and one already past its
  expiry. A grant for another node does not verify.
- The blast radius of a grant is its scope and time; `node` scope with all commands is allowed but the console defaults to one agent, one hour.

> **Note (2027-01-01, t-18699), no decision changed:** `approval_required`, which the Context and the decision name as what the node
> enforces for an agent's own requests, is not in force. `approvals::Policy` exists in the code and is used by its tests only; no policy
> line, flag or file fills it. What asks a person on an agent's behalf today is its program's own permission question, a start it asks for, and
> acting without asking. Certain commands of a person need a device's signature of their own beside that, among them a start in a chosen
> folder, a clone, a preview, installing an agent, pausing a machine's agents, and a node's update and restart
> (`crates/agora-node/src/grants.rs`). `signed_commands` is built as this ADR says.
>
> Later the same day (t-18703) `approvals::Policy` and its `approval_required` list were taken out of the code, as nothing set them. What a
> person is asked did not change. A list of actions that always ask would be a new decision.

## Consequences
- Schema: `GrantCreate`, `GrantList`, `GrantRevoke` and their results (new message numbers), golden fixtures, error code
  `approval.grant_required`. `schema-breaking` stays green.
- Node: a grant store beside the approvals queue, a check in the routed-command path only, a policy line, tests (no grant refuses, a valid grant
  allows, wrong signer, wrong node, expired, replayed id, scope mismatch, local socket unaffected, hub-forged grant fails).
- Hub: routes the new commands like any other (ADR-0029); no new authority.
- Web: the grant prompt and the retry. Docs: protocol, threat model (T1 text), policy file format.
- A machine with the line set is less convenient: typing into an agent needs a grant first. That is the point; the default stays open until
  the owner chooses.

## Alternatives considered
- **Sign every sensitive command**: strongest, but unusable for `terminal.input` and slow for `agent.prompt`.
- **Make the hub a trusted party and rely on mTLS and sessions**: this is today's state and what the review flagged; a hub compromise is
  full compromise of every node.
- **Per-session proof-of-possession on the client connection** (sign a challenge when connecting): stops a stolen *token* but not a hub that
  speaks for the user, and gives the node nothing it can check for a routed command.
- **Make the line default to the recommendation**: safer by default, but it would break every existing install on upgrade; a later ADR can flip
  the default once the console flow exists.

## Amendment A. The gate follows the effect: typing into a terminal, whatever command carries it

Status: Accepted (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K9)
Date: 2026-12-03

Proposed by agent-86 with agent-113's recommendation, from t-832 F2240. The maintainer decides; nothing is built before.

**The gap.** Decision 2 gates a routed command by its own name. Three commands have the same effect on a terminal agent:
`terminal.input` writes bytes to its terminal; `agent.prompt` types its text and Enter into the same terminal (`control::execute`,
`task_dispatch::type_prompt`); `task.dispatch` claims a task and pastes its prompt there. An owner who gates `terminal.input` means
"nobody types into my terminals unsigned", but a line that names only `terminal.input` (the recommended line until 2026-12-03) leaves
the other two free, so a compromised hub types through them. The recommended line now lists all three and `agora doctor` warns about a
line that does not (decision 3's annotation), but the rule itself still follows names.

**What changes.**
1. An **effect class** "terminal input": `terminal.input`, `agent.prompt` sent to a terminal agent, and `task.dispatch` (its prompt is
   typed into a terminal agent the same way). A `signed_commands` line that names any member of the class (or a pattern that matches
   one: `terminal.*`, `agent.*`, `*`) gates every member.
2. A grant covers the class the same way: a live grant whose commands name any member covers each member for its scope, so the one
   grant the window asks for ("Allow typing into this agent for 1 hour", annotation #810) covers a prompt to that agent too. The signed
   bytes (`agora-grant-v1`) are unchanged; only what a grant's command list is matched against widens to the class, and only on a node
   that has this amendment.
3. `agent.prompt` to an **adapter** agent (its prompt goes through its adapter's protocol, not a terminal) is not in the class: it is
   gated by its own name as today.
4. `GrantList` and `agora doctor` show the class as the commands it stands for, so the owner sees what a line or a grant really covers.

**Compatibility.** A line that names only `terminal.input` now also refuses unsigned `agent.prompt` (to a terminal agent) and
`task.dispatch`: a tightening. A window that sent prompts freely to such a node gets `approval.grant_required` (`command =
agent.prompt`) and asks for a grant, as it already does for typing; nothing is widened anywhere. A line that names only `agent.prompt`
now also gates `terminal.input` and `task.dispatch`, the same tightening the other way. A node without a `signed_commands` line, and
one with `*`, behave as before.

**The team default** (ADR-0049) already lists all three, so a node in team mode changes only in what one grant covers (2): a limited
device's grant for typing into an agent of its project then also covers prompts and dispatches to that agent, which today need it to
list each. Its project limits are unchanged.

**Threat-model effect.** T1: "a compromised hub can still start and drive agents" holds only for what the owner left unlisted; with
this amendment, gating any form of typing gates them all, so a hub cannot type into a terminal agent unsigned through another command.
The F2240 note in the signed-commands section is replaced by a sentence naming the class.

**Cost.** One mapping on the node (name to class), used by the gate and by grant matching; the doctor warning becomes unneeded and
goes; tests for each member against a line and a grant naming each other member.

## Amendment B. "Don't ask again" for typing into agents

Status: Accepted as C + A2 (the maintainer, 2026-12-07: "ADR-0041 B (C+A2) evet"); A1 and B are not taken. C is card t-3728,
A2 is card t-3740. Proposed by agent-113 for agent-191 the same day.
Date: 2026-12-07

**The request.** The maintainer wants a "never ask again" choice for typing into agents. Today the window asks for a grant ("Allow
typing into this agent for 1 hour"), a grant lasts at most 8 hours (`grants::MAX_TTL_MS`), it is kept in the node's memory and ends when
the node restarts, and while it lives every routed command it covers passes. So the question is how long, and by whose hand, a node may
take typing (the terminal-input class of Amendment A) unsigned without widening what a compromised hub can do.

**Two facts that decide it.**
- *T55 (not mitigated).* The window's device key, and the desktop app's (its webview loads the hub's page, ADR-0048), lives in a page
  the hub serves. A compromised hub can make that page sign anything the key can sign, whenever the person has the window open. So a
  grant or a policy change signed from the window is only as strong as the hub, while that page is open. What bounds the damage today is
  that a grant expires within 8 hours, lives in memory only and covers one scope.
- *The node cannot tell who sent an unsigned routed command.* The hub names the actor; the node verifies nothing about it. So any
  rule that lets typing through unsigned lets it through for every device and for the hub itself, never for "the owner only".

**Option A: "Don't ask on this machine".** The typing class leaves this machine's `signed_commands`, so routed typing needs no grant
there, until it is turned back on.
- *A1, signed from the window* (as asked): a new routed command, signed by a trusted device and verified on the node, that changes
  the policy line; reversible from the window and recorded. The hub cannot forge the signature, but through T55 it can have the page
  make it. The change is durable (it survives restarts) and unbounded in time, so one signature made by a compromised hub's page turns
  the gate off on that machine for good, with no window open afterwards. That is a hub widening node policy, which the invariant
  forbids; today the same page can at most sign an 8-hour grant held in memory. It also needs a schema step (a new command and its
  signed bytes). **Not recommended** while T55 stands. It becomes reasonable only with a key the hub's code cannot reach (the terminal
  client's, the CLI's), and the node cannot tell such a key from a page's today (ADR-0097 proposed exactly that record; closed "not now"
  on 2026-11-22).
- *A2, on the machine itself:* the owner turns typing back to unsigned on the machine, by the machine's own files: a CLI command
  (`agora node typing ask|free|status`, built in t-3740) that rewrites the `signed_commands` line of `<data>/policy` without the typing
  class, or with it again; the node follows that line. Nothing goes through the control socket or the hub.
  The window shows the state ("Typing on this machine: asks each time / never asks") and, for "never asks", says what to run there; it
  never sends the change. This is the same as an owner who never listed the class, a choice ADR-0041 already allows, so nothing widens
  what the hub can do: the owner's hand at the machine, which T55 does not reach, makes the choice. No schema change.
- *Team mode (ADR-0049) for both:* on a machine with limited devices (`device.<id>.projects`) the typing class stays gated, because an
  unsigned command carries no device the node can hold to its projects (the second fact). A2 refuses there and says why.
- Today the node reads `signed_commands` only when it starts. A2 either asks for a node restart (agents held through it, grants
  ended) or the node re-reads that line when the control socket changes it; the second is better and small. Built (t-3740): the node
  reads the policy file again every 2 s and takes its `signed_commands` line when it changed, one log line a change: a change that
  gates more at once, one that ungates anything only when the same text is read twice in a row (fail-closed: a file seen half written
  never ungates); a file it cannot read gates everything that changes something at once (below). `free` takes out only the exact members of the class; a pattern that covers one and more (`terminal.*`,
  `agent.*`, `task.*`, `*`) is refused by name, and on a machine with limited devices the node keeps typing gated whatever the line
  says. A policy file the node cannot read at its start, or a `signed_commands` line without `=` or with a value that is not a list
  of command names (a piece other than `*` or `[a-z0-9_.-]+` with an optional trailing `*`), may have meant any set, so the node
  gates every command that changes something (`SignedCommands::team_default`, the ADR-0049 set) as it takes the stricter reading of
  every key it cannot read; it logs the reason code once, `agora node typing status` and `agora doctor` say it, and `free` is refused
  until the line is fixed. A file that stops being readable while the node runs is read the same way: the node gates that set beside
  the one in force at once, and a readable text that gates less applies only when it is read twice in a row (agent-191, 2026-12-07:
  tightening is always safe; the cost is a few extra asks while a file is rewritten). `free` and `ask` write only over a plain file of
  the user's with one name (`check_own_file`).

**Option B: a longer standing grant per device and agent** (for example "until this device locks" or 7 days).
- "Until the device locks" is not something the node can see. Ending the grant then rests on the window sending `GrantRevoke` through
  the hub, which a compromised hub drops, so the enforced length is the cap.
- With a 7-day cap, a hub compromised up to a week after the person's last grant types into the granted agent with no window open (T1:
  from 8 hours to 7 days). T55 does not change: the page could sign a fresh grant whenever the window is open, whatever the cap. T2 does
  not change: a stolen session has no device key and signs nothing. A restart still ends the grant (memory only), so "never ask again"
  is not what it gives either.
- It needs no schema change (the same `agora-grant-v1` bytes; only `MAX_TTL_MS` and the window's choices move). **Not recommended**: it
  widens T1 by the whole cap for every grant, and it is neither "never" nor bound to anything the node can check.

**Option C: keep the 8-hour cap and make asking rarer and quieter** (card t-3728).
- One question per session, not per agent: the grant the window asks for can cover "typing into agents of this project" or "on this
  machine" (scope `project:` or `node`, already in the signed bytes) for up to 8 hours, chosen once.
- Ask ahead, not on refusal: shortly before a live grant ends, while the person is typing, the window offers to extend it with one
  touch, so a refused keystroke is rare.
- After a node restart, the window asks once for the grants it held, in one card.
- No schema change, nothing widens; T1 and T55 stay as they are.

**Recommendation: C now, plus A2.** C removes most of the asking without moving any bound. A2 gives a true "never ask on this
machine" to an owner who wants it, made where only the owner's hand reaches, and it is exactly the state a machine without the line
is in today, so it adds no new power to a hub. A1 and B are left out because each lets a compromised hub, through the window's page,
turn one signature into typing for far longer than 8 hours. If the maintainer wants A1 anyway, it should wait for a key the node knows
is out of the hub's reach (ADR-0097's record, reopened), and then accept only such a key for it.

**Threat-model diff for the recommendation.**
- T1, after "the hub cannot forge one": "An owner can turn the typing class off on one machine from that machine (`agora node typing
  free`, the machine's own policy file only; refused on a machine with limited devices); that machine is then in the state of a node without the
  class in `signed_commands`: a compromised hub can type into its terminal agents. The window shows the state and never changes it."
- T55: no change (A2 is not signed by any device key; C signs only grants within the 8-hour cap).
- The signed-commands section gains one sentence for the CLI command and the state the window shows; `agora doctor` lists the machine
  as "typing: never asks" so the choice stays visible.

**Cost.** C: window work only (t-3728). A2: one CLI command that rewrites the policy file (not the control socket, t-3740), the
node re-reading `signed_commands` when it changes (or a restart), a doctor line, the window's state row and its text, tests (the command toggles the class; refused with
limited devices; a routed typing command passes after "free" and needs a grant after "ask"; nothing reaches it through the hub).

## Amendment C. The window shows how typing is set on each machine

Status: Accepted 2026-12-07 (the maintainer, 2026-12-07, to agent-191: "1-5 evet", item 5). Proposed by agent-25 for
agent-191 (card t-3854), read by agora-ac. A schema step, built one schema step at a time in the Rust lane.
Date: 2026-12-07

**The gap.** Amendment B's A2 says the window shows each machine's state ("Typing on this machine: asks each time / never asks") and,
for "never asks", what to run there. The node knows the state (`agora_node::typing::typing_of`: asks, never asks, asks because a device
is limited to projects, asks for everything because the `signed_commands` line cannot be read), but it tells no one: no event or
snapshot field carries it, and `NodePolicyGet` (commands.proto 70) is named but never answered. So today the window learns "asks" only
from an `approval.grant_required` refusal and never learns "never asks". Slice 1 of t-3854 (window only, no schema) offers "Never ask
on this machine…" with the command to run there, and words the team-mode case as a condition; the row of each machine's state waits
for this amendment.

**Decision (proposed).**
1. *One node event, said like `NodeTrustedDevices`.* A new `NodeTyping` event (Event body 129, producer the node, so it carries no node
   id one machine could set for another): `mode` (enum `NodeTypingMode`: `UNSPECIFIED` 0, `ASKS` 1, `FREE` 2, `TEAM` 3, `UNREAD` 4) and
   `reason` (the reason code of `UNREAD`: `policy.unreadable` or `policy.signed_commands_unparseable`; empty for every other mode).
   `reason` is a stable code from that closed set, never words: the window shows only a code it knows, through its Fluent key, and
   words any other as the general "cannot be read"; it never puts the string itself on screen, so neither a hostile hub nor a machine
   can put words in the row.
   The node says it at its start, restates the last one on every resync (as it does the trusted devices, so one lost with the rest is
   not wrong until the next change), and says it again when the mode it applies changes: on the 2 s policy read, after the change has
   taken effect (a change that ungates is said only once it applies, read twice in a row; one that gates at once). It reports what the
   node enforces, never the file's text, a path or a pattern.
2. *Why not `NodeOnline` field 13.* The mode changes while the node runs (`agora node typing free|ask`), so a change event is needed
   anyway; one event that is also restated covers the start, and `NodeOnline` stays what it is.
3. *The hub keeps the latest per machine.* `NodeSnapshot.typing` (field 29, message `NodeTyping`), from the newest `NodeTyping` of that
   node; absent: not known (an older node, or none yet). A machine that goes offline keeps its last report, shown as last known.
4. *Who receives it.* The owner's full window: the event and the snapshot field whole. Any other window that sees the machine (a
   member's or a scoped device's, `Scope::node_visible`: it hosts a granted project): the `mode` only, `reason` cleared, since a
   member's bar needs to know whether it will ask, not why the owner's file cannot be read. No window that does not see the machine
   gets either. A scoped device of the owner counts as "not full", as for `NodeOnline.missing_projects` (T120). The clearing is done
   where that list's is, in `scope::redact_account` beside `Scope::admit` and `Scope::filter_view`, so it covers every way the
   event reaches a window: the live fan-out, the events a resuming or reconnecting window is sent again from the store, the copies the
   node restates after each resync, and `NodeSnapshot.typing`. Each of the four paths gets its own test.
5. *Capability.* The node publishes `node.typing.v1` on its link; the window shows the row only for a machine whose link has it
   (`NodeSnapshot.capabilities`), and slice 1's words for any other (an older node, or one that has not said it yet).
6. *The window only shows it.* The row reads "Typing: asks each time", "never asks", "asks: a device here is limited to projects" or
   "asks for everything: the machine's policy cannot be read", with the command to run on that machine (`agora node typing free`,
   `ask`, `status`) to change or check it. For a machine that is offline the row shows the last report as last known, with the time
   it was said, never as the machine's state now. The window never changes the mode, never skips asking because a report says "never asks",
   and still learns that a grant is needed only from the node's `approval.grant_required` refusal.

**Field numbers, checked free on main at fda4366a4.** Event body: the highest taken is 127 (`TaskCheckpointChanged`); 128 is named
for `PersonMessagePosted` by the [team chat composer supplement](../reviews/2026-12-07-team-chat-composer-schema-supplement.md)
(t-3741), so this takes 129. `NodeSnapshot`: the highest is 28 (`missing_projects`), so 29. No other supplement in `docs/reviews/`
names either message. The numbers are checked again on the tree the schema step lands on.

**Threat note.**
- *T1 and the invariant.* Nothing here changes what any command needs: the event is a report, the gate stays the node's own line, the
  mode is changed only by the owner's hand on the machine (Amendment B, A2), and no routed command reads or writes it.
- *A compromised hub lies about it.* It can drop the report, hold an old one or forge one for the windows it serves. The worst is a
  row that says "asks each time" on a machine whose owner freed it, or the reverse; the window's behaviour does not follow the row
  (decision 6), so a forged "never asks" skips no grant and a forged "asks" blocks nothing the node lets through. A forged "asks" can
  lead the person to sign a typing grant they do not need; that widens nothing, since on a machine that takes typing unsigned a grant
  adds no reach, and the grant is the same 8-hour, memory-only one the bar asks for today. A hub that can type into a freed machine
  could already do so before this amendment. The machine's own `agora node typing status` and `agora doctor` stay
  the authority, and the row's words say "this machine reports".
- *Another machine lies about it.* The event has no node id: the hub records it under the link's own node, so a machine reports only
  itself.
- *What a member learns.* A member who sees a machine learns whether typing there asks. On a machine with a device limited to projects
  it always reads `TEAM`, since such a node keeps typing gated whatever the line says; elsewhere a member whose typing passes without
  a grant learns the same at the first key today. The reason code, which describes the owner's policy file, is the owner's alone.
- *T55.* No change: nothing here is signed by any device key.
- *Event-store volume.* Each change and each resync's restatement is one stored row. Changes are bounded by the node's 2 s policy read
  (4 s for one that ungates, read twice), and the policy file is a protected path an agent cannot write, so it cannot be used to
  flood the store.

**Cost.** Schema: the message, enum, Event body 129, `NodeSnapshot` 29, the capability, golden fixtures. Node: say it at start and
resync, and on a change of the applied mode from the policy read it already does. Hub: keep the latest per node, the snapshot field,
`redact_account` clearing `reason` for every window but the owner's full one on all four paths of decision 4. Window: the Machines row and the typing bar's sheet read it.
Tests: the node says each mode and a change once; the hub keeps and restates it, records it under the link's node, and a member's
window gets the mode without the reason on the live fan-out, a replay from the store, a resync's restatement and the snapshot; the
window's row follows the snapshot, words an unknown reason code generally, marks an offline machine's report as last known, and its
asking does not follow the row.

**Built** (t-3922, agent-25, in four steps: the schema, the node, the hub, the window). One change from decision 5, decided by agora-ac
under the standing approval: `PUBLISHED_CAPABILITIES` is full at 16 and `NodeCapabilitiesChanged` carries only published names, so the
window cannot read `node.typing.v1` from `NodeSnapshot.capabilities`. Instead it shows the row whenever `NodeSnapshot.typing` (or a
`NodeTyping` event) is present, and slice 1's words otherwise. The hub clears a machine's report at each new link, and the node says its
last report again on each new link that agreed (a resumed one too), so a machine whose node no longer says it shows none. The cap of
16 is kept. The window keeps the same report per machine (`apps/web/src/net/machineTyping.ts`, `view.ts`). It shows the report on the
machine's Machines row and in the bar's "Never ask" sheet, as "This machine reports: …", or, while the machine is offline, as "Last
known, as of <last heard>: …" (the report held until then, since the machine says each change).

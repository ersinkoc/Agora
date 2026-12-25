# 0145. A first message for a terminal agent waits for its ready screen
Status: Accepted
Date: 2026-12-01
Accepted: 2026-12-01 (the maintainer's "evet hepsine evet" of 2026-12-01, to agent-113's recommendation list): points 1 and 2, no schema.

Built: point 1, the node (t-602; `Supervisor::startup_gate`, `spawn::deliver_at_startup`, `crates/agora-node/tests/startup_prompt.rs`). The
startup window opens at each start of the agent's process (a start, a restart, a resume; not a take-up of one the holder kept) and
closes when a prompt is entered by the rule or after 120 s. A node that does this offers the capability `prompt.startup`; a client
gates on that capability, not on `NodeOnline.binary` (agent-113's call under the maintainer's standing yes of 2026-12-01). Point 2:
the window and the terminal client are built (the 2026-12-01 note at the end; t-612).

## Context

ADR-0096 sends Helper's first message only to agents with a conversation (ACP or adapter): the window and the terminal client wait until
the new agent is in the snapshot and between turns, then send the ordinary `AgentPrompt`. A terminal agent (`claude`, `codex`,
`wstack`) starts without it, and the person types it. The reason is the node's terminal path: `AgentPrompt` for an agent with a terminal
types the text and Enter at once (`crates/agora-node/src/control/execute.rs`, `Cmd::AgentPrompt`), whatever the screen shows. While the
program starts it may show a sign-in, a "trust this folder" question or an update notice, and a typed message with Enter can answer it.

The node already has a careful rule for the same moment. An agent-started helper's first prompt (ADR-0057, `crates/agora-node/src/
spawn.rs`, `prompt_step`) is typed only after two fresh looks at the live bottom of the screen show the kind's empty input box
(`[[ready]]`) and an idle state; Enter follows only after two more looks show the box holding exactly the typed text with no dialog
(`[[typed]]`); a blocked screen, keys typed by someone else, or text that did not arrive leave it for the person (`agent.blocked`).
`claude-code`, `codex` and `wrongstack` have these rules today. The task board's dispatch (ADR-0095) holds a terminal agent's prompt on
the node until it is between turns.

Waiting in the client for the snapshot to say "idle" and then sending `AgentPrompt` is not enough on its own: the snapshot's state is
the last detected one, "idle" is not "the input box is empty and nothing covers it", and the node would still type blindly.

## Proposal

**1. The node: a terminal agent's startup window (no schema change).** From an agent's start until its screen is first seen ready (at
most `spawn::PROMPT_WAIT`, 120 s), an `AgentPrompt` for it is delivered by `prompt_step`'s rule instead of being typed at once:
- ready now (two looks): typed, checked in the box, then Enter; answered as today (empty `AgentPromptResult`);
- not ready: nothing is typed and the answer is `agent.blocked` (a code `AgentPrompt` can already return) with the parameter
  `reason = not_ready`; the client may send it again later;
- typed but not confirmed in the box (a dialog came up, someone else typed): no Enter is sent and the answer is `agent.blocked` with
  `reason = typed`; the typed text stays in the box for the person (as `prompt_step` leaves it today), and the client does not send it
  again;
- a kind with no `[[ready]]` rule: unchanged (typed at once), and clients do not send it a first message (point 2).
After the startup window, `AgentPrompt` for a terminal agent behaves exactly as today. The checks take a few seconds (the looks on
the supervision ticks, `ENTER_AFTER`), well inside the hub's 30 s command deadline, so nothing is held on the node and nothing outlives the request.

**2. The clients.** The window and the terminal client also queue Helper's first message for a terminal agent of a kind whose manifest
has `[[ready]]` and `[[typed]]` rules (a new boolean on the kind list would need the schema; until then the clients keep the names of the
kinds that have them: `claude-code`, `codex`, `wrongstack`), and send it once the agent is in the snapshot and idle. On `agent.blocked`
with `reason = not_ready` they try again at a later snapshot, as they already do for chat agents, within their wait. A node too old for point 1 would type at once,
so the clients send to a terminal agent only on a node whose `NodeOnline.binary` version is at least the release that ships point 1.

**3. Later, if it is wanted (schema).** A first message carried on the signed `AgentLaunch` itself, which the node delivers with the same
rule after the start: it survives the client closing before the agent is ready, and the person's device signs what the agent is first
told (useful when the agent may act without asking). It needs a new launch field, a new signed-message version and an event for a
message the node gave up on.

## Decision

Points 1 and 2, with no schema (accepted 2026-12-01). Point 3 (a first message on the signed AgentLaunch) is not taken.

## Consequences

- Point 1 changes what the node does with an existing message during a short window: a prompt that today would be typed into a starting
  agent is refused with `agent.blocked` until the agent is ready. A person typing into the agent's terminal is not affected (that is
  `TerminalInput`, not `AgentPrompt`).
- Tests (with `agora-fake-agent` frames for a sign-in screen, a trust question and the ready box): a prompt sent during the sign-in is
  refused and nothing reaches the terminal; the same prompt after the ready screen is typed and entered once; a dialog that appears
  after typing gets no Enter; after the startup window a prompt is typed at once as before; a kind without `[[ready]]` is unchanged.
- Threat model: a new row (a first message that answers a startup dialog of a terminal agent), mitigated by this rule; T90 (Helper as a
  confused deputy) is unchanged, since the message is the preset's or the person's own text either way.
- The two refusals differ for the client (send again, or not) only by the error's `reason` parameter (errors already carry parameters;
  the new values go into `docs/specs/error-codes.md`). A client that ignores it and sends again is refused with `not_ready` while the
  box still holds the first text, so nothing is typed twice.

2026-12-01 (t-602 point 2, the window): the clients gate on the node's capability `prompt.startup` (offered by a node that has point 1)
instead of its release version; the hub publishes it to windows (ADR-0132). The window queues Helper's first message for a terminal agent of `claude-code`, `codex` or `wrongstack` on such a machine
(`apps/web/src/readyAgent/instruction.ts` `firstMessageFor`), sends it once the agent has its terminal and is idle, sends it again no
sooner than 3 s after `reason = not_ready`, and never after `reason = typed`, when the agent's pane says the message is in its input box, not sent. Elsewhere the start window still says the first message is
not sent. The terminal client does the same (t-612, `crates/agora-tui/src/helper.rs` `first_message`; a message left typed is said
on its notice line).

2026-12-06 (t-3219, the lead agent-191's card from the t-602 follow-up): Claude Code shows a text of more than 800 UTF-16 code units,
typed at once, as one `[Pasted text #N]` in its box, so "exactly the typed text in the box" could never hold for it and such a first
message always ended as `reason = typed`. A kind's manifest may now say how its box folds a long text (`[paste_fold]`,
`docs/specs/agent-manifest.md`): for a text longer than `over`, the box holds it when it shows that one placeholder and nothing else.
The exact match stays for every other text, and a shorter text never stands behind a placeholder. Measured on Claude Code 2.1.337:
Enter on the placeholder submits the whole text, wrapped in `<pasted_content>` tags; a second paste, or text typed beside it, shows as
its own placeholder or text, so it is refused. ADR-0153's reviewed input keeps the exact match. A text that is not folded but is taller
than the rows the box shows (Claude Code draws `↑ N more` in its top rule: a 790-character text at 80x24, Helper's own 474 characters
at 50x24) still ended as `reason = typed`; the note below covers it.

2026-12-06 (t-3275, agora-ac's design review): the startup check reads the live bottom over the screen's whole height, so a box taller
than the twelve rows read per frame is read whole (Helper's 474 characters at 50x40 fill eleven rows): the state rules read it from its top
rule down, where its prompt row is, so it is idle by the rules and never by an unknown state. A kind's `[box_scroll]` says
how its box shows a text scrolled to its last rows (Claude Code's `─── ↑ N more ───`). A scrolled box holds the text only when its rows
are exactly the last rows of the node's own wrap of it and its count exactly the rest; any doubt about the wrap leaves the text typed.
Only for such a box may Enter follow an unknown state, since its prompt row, which the state rules read, is gone. The rows above are never
read: the residual is text typed into the box by whoever has the keys between the ready look and the node's write, and whoever has the
keys can press Enter anyway (threat-model T95).

t-6447 (2026-12-12): a prompt in the startup window that is refused because the box already holds text gets its own reason,
`box_not_empty`, not `not_ready`. That is an idle screen whose box is not the empty one (`[[ready]]` does not match) while the kind's
`[[typed]]` rules see text in it: a paste placeholder, keys a person typed, an earlier try's text. Nothing is typed, and the person is
told to finish or clear what is there instead of waiting. An agent still starting keeps `not_ready`. A notice of waiting messages
keeps `not_ready` and its own handling of a box it filled itself.

2026-12-24 (follow-ups, "can a Codex dialog appear after the empty composer"): the ready look says nothing about a dialog the program
opens before it reads its input, and a whole text typed then is that dialog's keys (`t` trusts a hook in Codex's hook review). The text
now goes out in two writes: one character, then the rest after the box shows that character (`docs/specs/agent-manifest.md`), each after a
look right before it and only if nothing else was written since. The first character goes as a paste where the program has pastes on. Read
in Codex's public source (0.170, 0.176 and 0.179): while a dialog is open a paste goes to the dialog, and the hook review takes none.
Left: a dialog that acts on a paste, or one letter in a program without pastes; a dialog that opens in the moment between the look and the
rest; and Claude Code's texts over 800 code units, which go in one write after the look, because its rule takes no text beside its
placeholder. An agent that is busy for longer than the rule waits can keep the first character in its box; the node remembers it as its
own until anything else is written to the terminal, and the next text deletes it first, so the box does not stay occupied. A manifest can
ask for one write (`one_write`). Claude Code and Antigravity do: how their boxes take a pasted character is not known, so they keep
today's way plus the fresh look, and get the two pieces once a person has seen one message arrive. The refusals and their reasons are
unchanged.

## Note (t-15390, 2026-12-25): a program that still loads

A new agent often draws its empty box while it still loads its tools, and reads nothing for some seconds. The rule gave the typed text
one second to show, so the first message was given up with one letter in the box, and `typed` told the window and
`agora agent start --prompt` never to send it again. Now a prompt in the startup window waits up to 10 s for each part to show, and a
helper's first prompt up to 60 s. Waiting sends no key, and Enter still needs two looks at exactly the text. When only the text's first
characters went out, no dialog came up and nobody else wrote, the answer is `not_ready`: the client sends it again, and the node goes on
from those characters instead of typing them twice.

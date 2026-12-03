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

## Security
- Closes T1 for the listed commands: a compromised hub cannot create a grant, so it cannot start or drive an agent on a node whose policy
  lists them. It can still deny service and read what the hub already sees (metadata, terminal output it relays).
- A stolen client session (T2) cannot sign a grant without the device key (passkey or non-extractable key), so it can read but not act.
- Replay: a grant is bound to the node id, a random grant id and an expiry; the node refuses a grant id it has seen and one already past its
  expiry. A grant for another node does not verify.
- The blast radius of a grant is its scope and time; `node` scope with all commands is allowed but the console defaults to one agent, one hour.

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

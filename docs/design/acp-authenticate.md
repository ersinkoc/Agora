# ACP sign-in in the window (ADR-0092 decision 4, build step 2): plan

Status: plan for a decision (t-591, 2026-12-01). Showing sign-in in the window needs new protocol messages, so nothing is built until the
maintainer chooses (AGENTS.md: schema changes need the maintainer's explicit OK). Real agents stay a human check (M7.7).

## What ACP says (agentclientprotocol.com, read 2026-12-01)
- `initialize` answers `authMethods` (default `[]`). A method is `{id, name, description?}` with `type` absent or `"agent"` (**agent
  auth**), or `{type: "terminal", id, name, description?, args?, env?}` (**terminal auth**). An agent may offer a terminal method only when
  the client sent `clientCapabilities.auth.terminal: true`.
- Agent auth: the client sends `authenticate {methodId}`; the answer is `{}` on success. The agent does its own flow (it may open a
  browser on its machine).
- Terminal auth: the client starts **the same agent program and launch configuration** again, with the method's `args` appended and its
  `env` applied, as an interactive process; exit status 0 is success, anything else failure. It then reconnects, initializes the agent
  again and retries what needed sign-in. It must never send `authenticate` for a terminal method. The spec asks clients to pass `args` as
  separate arguments (never a shell line), to show `args` and `env` before launch, and not to apply an `env` that changes `PATH`, `LD_*`,
  `DYLD_*`, `NODE_OPTIONS`, `PYTHONPATH`, `BASH_ENV`, `HTTPS_PROXY` or `SSL_CERT_FILE` without the person's approval.
- `session/new` (and `session/load`) may fail with `auth_required` (JSON-RPC `-32000`) until the agent is signed in. Optional `logout`
  when `agentCapabilities.auth.logout` is advertised.

## What Agora does today
The ACP bridge (`crates/agora-adapters/src/acp`) sends `clientCapabilities` without `auth`, ignores `authMethods`, and an `auth_required`
answer to `session/new` becomes the generic session refusal (`refused(.., "session", ..)`): the window says the start failed, not that the
agent needs signing in, nor how.

## What the window has to show and do
1. On the agent's card: "Needs sign-in" (ADR-0069's wording for "needs sign-in on the machine"), with the methods the agent offers.
2. The person picks one. That runs a login with the person's account on that machine (a browser flow, or the agent's own program with
   extra arguments), so it is a sensitive action: signed by the person's device and verified on the node (ADR-0020); the hub cannot pick
   for them, and a mesh message cannot either.
3. Agent auth: the bridge sends `authenticate {methodId}`, then retries `session/new`. Terminal auth: the node opens a terminal on that
   machine running the kind's ACP program (its manifest `[structured] acp` argv) with the method's `args` appended and its `env` filtered
   as the spec asks (a listed variable is refused unless the person's signed choice named it), shows it like any terminal, and when it
   exits 0 restarts the bridge (initialize again) and retries the start. Secrets never leave the node: the login writes the agent's own
   files on that machine.

## Option A: new messages (recommended)
- `events.proto`: `AgentSignInRequired { agent_id, repeated SignInMethod methods }` with `SignInMethod { id, name, description, kind
  (agent | terminal), repeated string args, repeated string env_names }` (env values stay on the node; the window shows names), and
  `AgentSignInEnded { agent_id, outcome }`.
- `client.proto`: command `AgentSignIn { agent_id, method_id }`, signed over a new domain `agora-agent-sign-in-v1` (node id, agent id,
  method id, a hash of the method as announced), verified on the node like an approval.
- `adapter.proto`: the bridge reports `auth/required` (methods) and takes `auth/authenticate {methodId}`; terminal auth is the node's
  (it owns terminals and the kind's manifest).
- Capability `agent.sign_in.v1`, so an older window or node keeps today's refusal.
- Window: a "Needs sign-in" card with one row per method (name, description; for a terminal method the arguments and variable names it
  adds), one Sign in button that signs the choice; the terminal method's terminal opens as a pane.
- Cost: schema (three files), golden fixtures, node, bridge, hub routing and scope (a member may sign in only an agent of their project),
  web, TUI, fake-agent support (`AGORA_FAKE_ACP_AUTH=agent|terminal`), tests. About the size of ADR-0101.

## Option B: no new messages (possible, not recommended)
Raise one `ApprovalRequested` per method (`action = "agent.sign_in"`, `detail` = the method as JSON); an approved one makes the bridge
send `authenticate`, or the node start the terminal method. It works with today's signed approvals (the node keeps the detail, so the hub
cannot swap it), but: several cards for one choice, approvals expire and are counted as "waiting for approval" (the state is wrong: the
agent is not asking to do something, it cannot start), the terminal method's process is started from an approval path that was made for
tool calls, and the window cannot word it as sign-in without guessing from `action`.

## A slice that needs no decision (built, t-591)
`auth_required` at `session/new`, from an agent that listed sign-in methods, is its own refusal code, `agent.sign_in_required` (`methods`,
`how`, `command`), so the window says the agent needs signing in on that machine and, for a terminal method, which command signs it in,
instead of a failed start. It is an error code and its words (`docs/specs/error-codes.md`, `locales/`), not a message shape. The bridge does
not advertise `clientCapabilities.auth.terminal`, so an agent that follows the spec lists only agent methods and the words then point to
the agent's own sign-in; one that lists a terminal method anyway gets its command named. Tested with the fake ACP agent
(`AGORA_FAKE_ACP_SIGN_IN=agent|terminal`).

## Questions for the maintainer
1. Option A (new messages, recommended) or B (approvals)?
2. May a member (not only the owner) sign an agent in on a machine of their project? (Proposed: yes, as starting one.)
3. Build the no-decision slice now? (Proposed: yes.)

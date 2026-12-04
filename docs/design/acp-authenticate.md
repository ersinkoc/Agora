# ACP sign-in in the window (ADR-0092 decision 4, build step 2): plan

Status: decided 2026-12-01 (the maintainer's "evet hepsine evet" of 2026-12-01, to agent-113's recommendation list): option A, the owner only at first; its schema step is approved. Not built yet beyond the
slice below. Real agents stay a human check (M7.7).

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

## Build plan for option A (t-606)

**Built (2026-12-01), step A, agent methods:** the bridge (`auth/required`, `auth/authenticate`, `clientCapabilities.auth.terminal`),
the node's pending sign-ins (`crates/agora-node/src/sign_ins.rs`; the refused start's id reserved in the ledger), `AgentSignIn` checked
in the grants and against the announced method, run off the supervisor's lock (`control/sign_in.rs`: the kind's bridge made as its
start makes it, `authenticate`, then the start once again under the same id), the hub (owner only, the capability gate, the view and
the owner's snapshot). Terminal methods are not announced until step B (their terminal, `signin-agent-N`). The window: a card for the
owner (`apps/web/src/components/SignInRequest.tsx`, `net/signIn.ts`: the method's hash computed in the window from the method as
announced, `agora-agent-sign-in-v1` checked against the shared vectors), one row per method and Sign in, then how it ended; only on a
machine that offers `agent.sign_in.v1`, never for a member (screenshots `docs/ux/screens/sign-in-request-{dark,light}.png`). A start refused
for sign-in on such a machine closes the owner's start window (and Give's dialog), so the card is in front (t-621 F4); anyone else's
start window, and the owner's for a machine without it, says the agent needs signing in there and that its owner can do so. "Later" puts a card off for this window only, on purpose: after a reload it
shows again while its sign-in still waits on the machine (at most 15 minutes).

**Built (2026-12-01), step B, terminal methods:** announced when every argument is plain text and every variable a name a sign-in may
set (`sign_ins::env_allowed`: `[A-Z_][A-Z0-9_]*`, none of the ACP spec's list, `HOME`, `USERPROFILE`, the temporary folders, `SHELL`,
`ENV`, the proxies, `CLAUDECODE`/`CLAUDE_CODE_*`, the sockets a confined agent's environment leaves out (`sandbox::SOCKET_VARIABLES`
itself: `SSH_AUTH_SOCK`, `DOCKER_HOST`, ...), the report socket and token, `AGORA_*`, or an interpreter or Git hook (`PYTHONSTARTUP`,
`PERL5OPT`, `RUBYOPT`, `JAVA_TOOL_OPTIONS`, `NODE_EXTRA_CA_CERTS`, `GIT_*`, ...), compared without case), with the names only. The node runs the kind's
`[structured] acp` program with the method's arguments appended and its variables set, through `Supervisor::spawn_terminal` (the
account, the confinement, the scrubbed variables of the agent's own launch), never through the holder, in a terminal of its own:
`signin-agent-N`, terminal `t-signin-agent-N`, announced by `TerminalOpened` with no agent (so only the owner's scope has it) and
`TerminalClosed` before the start runs again. Only the terminal's stream, input and size reach it (`Supervisor::sign_in_terminal`); a
prompt or a task asks for an agent's own terminal and never does. Exit 0 signs in; anything else, or 10 minutes, fails (ended). The
window shows that terminal inside the card (`TerminalView`; after a reload, `SignInSnapshot.terminal_id`).

The shapes marked (added) below: agent-113's call, 2026-12-01, under the maintainer's standing yes of 2026-12-01 (option A and its
schema approved; these are additive refinements), with five conditions, part of this plan:
1. Owner only: the hub relays `AgentSignIn` only when `who.role == Role::Owner` (checked explicitly, besides the scope), and neither
   `Snapshot.sign_ins` nor the two events reach anyone else.
2. At most 16 pending sign-ins per node (the oldest dropped with `AgentSignInEnded` EXPIRED), at most 8 methods each, every field bounded.
3. A method is not announced when one of its variables is not `[A-Z_][A-Z0-9_]*`, is one the ACP spec names as sensitive (or `HOME`),
   or is one the node scrubs for agents (its inherited-session and pass-env rules). Values never appear in an event, the snapshot or
   the hashed text; only names are hashed.
4. The `signin-agent-N` terminal is the owner's only: never granted to a member, even one of the project, and no transcript or log
   keeps anything of it (T91: a sign-in code passes only through the live terminal bytes).
5. Signing vectors from an implementation independent of the Rust one (`schema/fixtures/signing/agent-sign-in-v1.json`, Python).

Marked **(added)**: a shape or rule the approved text above does not name. Marked **(safer choice)**: where a choice was taken.

### What `agent_id` names before sign-in
Today a start refused with `agent.sign_in_required` leaves nothing: the worktree is abandoned, no id, ledger entry or event survives.
With the capability `agent.sign_in.v1` the node keeps a **pending sign-in** instead, in memory only: the refused start's id (the
`agent-N` it would have had; ids only grow, so it is never reused by another start), its start request and launch choice, and the
methods the bridge reported. The start's answer is unchanged: still the error `agent.sign_in_required`, so an older window shows
today's refusal, and a newer one finds the pending sign-in from `AgentSignInRequired` (or `Snapshot.sign_ins`). (Proposed first with an
added `agent_id` parameter; left out, since the event names the id and the refusal's words would have had to name it too.) It is
not an agent: no `AgentStarted`, no terminal, no ledger entry. It ends after 15 minutes (outcome `expired`), when a sign-in leads to a
start, or with the node: a node restart forgets it, and the hub drops a node's pending sign-ins at its next `NodeOnline` **(safer
choice: nothing about a login outlives the node process)**. The worktree is not kept; the retry creates it again like any start.

### Messages (numbers above main's 161 / 69 / 111 and agent-161's 157-158 / 65-66)
- `events.proto`: `AgentSignInRequired { agent_id, kind, project_id, repeated SignInMethod methods, expires_at_ms }` (Event 112;
  `kind`, `project_id`, `expires_at_ms` **(added)**: the card's words and the hub's scope) with `SignInMethod { id, name, description,
  SignInKind kind, repeated string args, repeated string env_names }`, `enum SignInKind { UNSPECIFIED, AGENT, TERMINAL }`;
  `AgentSignInEnded { agent_id, SignInOutcome outcome }` (Event 113) with `enum SignInOutcome { UNSPECIFIED, STARTED, FAILED, EXPIRED,
  STILL_REQUIRED }` **(added: the values)**. `STARTED` is followed by the ordinary `AgentStarted` of the same id; `STILL_REQUIRED` by a
  new `AgentSignInRequired` (no loop: one start per signed choice).
- `commands.proto`: `AgentSignIn { agent_id, method_id, bytes method_hash, AgentSignInAuthorization authorization }` (CommandRequest
  162), `AgentSignInAuthorization { device_id, nonce, expires_at_ms, signature }` **(added; the shape of AgentInstallAuthorization)**;
  answered at once with `AgentSignInAccepted { terminal_id }` (CommandOk 70) **(added)**: the terminal a terminal method runs in, empty
  for an agent method. The outcome comes later as `AgentSignInEnded` (a browser sign-in can take minutes, past the 30 s deadline).
- `client.proto`: `Snapshot.sign_ins` (15) of `SignInSnapshot { node_id, AgentSignInRequired required, string terminal_id }`
  **(added)**: a window that reloads still shows the card and the running sign-in terminal.
- `adapter.proto` (bridge and node only): adapter → node notification `auth/required` `{methods: [{id, name, description, type, args,
  env}]}` before it refuses the session (raw values, bounded; env values reach the node and never leave it); node → adapter request
  `auth/authenticate {methodId}`, sent after `initialize` and before `session/start`, only for an `agent` method the bridge listed
  **(safer choice: never for a terminal method; the bridge refuses one)**. The bridge advertises `clientCapabilities.auth.terminal`.
- Capability `agent.sign_in.v1`: the node offers it, the hub agrees, gates `AgentSignIn` on it and publishes it to windows.

### What the person signs: `agora-agent-sign-in-v1`
`agora-agent-sign-in-v1`, one NUL, then F(node_id) F(agent_id) F(method_id) F(hex(method_hash)) F(nonce) F(expires_at_ms), F as in
`agent-install-v1`. `method_hash` is SHA-256 of `agora-agent-sign-in-method-v1`, one NUL, F(id) F(name) F(description) F(kind number)
F(count of args) F(each arg) F(count of env names) F(each name), over the method **as the node announced it**. The node verifies against
its own pending copy, never against what the hub relays; the nonce is single use, the expiry at most 10 minutes after signing; the
device must be one the node trusts and not limited to some projects **(safer choice: a login acts for the whole account on the machine)**.
Vectors from an independent implementation, as for `agent-install-v1`.

### Rules on the node
- **Owner only**: the hub relays `AgentSignIn` only from an owner's session (as ADR-0142's install); a member's scope sees no
  `AgentSignInRequired`. Never from the mesh, never under a standing grant.
- **Methods announced** only when exact: at most 8, ids and names plain and bounded, a terminal method's arguments at most 8 of at most
  100 bytes with no control character, its env at most 8 names `[A-Z_][A-Z0-9_]*`. A method that sets a variable the ACP spec names as
  sensitive (`PATH`, `LD_*`, `DYLD_*`, `NODE_OPTIONS`, `PYTHONPATH`, `BASH_ENV`, `HTTPS_PROXY`, `SSL_CERT_FILE`, and `HOME`) is **not
  announced at all** in this first build **(safer choice)**.
- **Agent method**: the node starts the bridge again for that id with the same request, sends `auth/authenticate` after `initialize`,
  then `session/start`; the start goes on as any start.
- **Terminal method**: the node runs the kind's own ACP program (`[structured] acp` argv, the part after `acp-bridge --`) with the
  method's arguments appended as separate argv entries, its env applied, the same account variables (ADR-0134) and the same confinement
  profile as the agent's launch, in the project folder, in a terminal of its own (`signin-agent-N`), never the agent's terminal: a
  prompt, a dispatched task or a first message cannot reach it. Exit 0: the start is tried once again; anything else: `FAILED`.
- **A confined agent that cannot open a browser** (T16, built 2026-12-04): an agent method runs under the start's confinement, and
  the agent opens its browser itself. Where a confined process cannot open a URL (`agora_platform::CONFINED_OPENS_URLS` false:
  macOS, whose Seatbelt profile denies `lsopen`), a confined agent's start keeps only its terminal methods, whose program prints the
  address or code in the owner's terminal (`sign_ins::plan`). When none is left, nothing is kept and the start is refused with a
  code of its own, `agent.sign_in_confined` (`methods` only; F2460: an older window takes any `agent.sign_in_required` as kept and
  would wait for a card, while an unknown code is a start that failed). The window words it in the start window
  (`start-sign-in-confined`) and does not wait for a card. Unconfined agents, and Linux and Windows, are unchanged. Residual,
  conservative: every agent method is dropped, also one that would not open a browser (an ACP method that takes a key), since ACP
  gives no flag to tell them apart. Tested end to end through a node, the ACP bridge and the fake agent in
  `crates/agora/tests/confined_agent_sign_in.rs` (t-2098), with the same kind unconfined in the same node as its control.
- **One sign-in at a time** per pending id (`agent.sign_in.busy`).
- **Error codes (added)**: `agent.sign_in.not_pending` (no such pending sign-in, or it ended), `agent.sign_in.method_unknown`,
  `agent.sign_in.approval_mismatch` (the hash differs from the method announced), `agent.sign_in.busy`; signature, nonce, expiry and
  device refusals use the existing approval codes.
- **Window**: a "Needs sign-in" card per pending sign-in (owner only): the agent's kind and folder, one row per method (name,
  description; for a terminal method its arguments and variable names), one Sign in that signs the choice; a terminal method's terminal
  opens as a pane. TUI later.
- **Tests** with `agora-fake-agent`: `authenticate` accepted; a `--login` run that writes "signed in" to a throw-away folder and one
  that exits 1; wrong hash, replayed nonce, expired, untrusted or limited device, a member, an unannounced id, `authenticate` for a
  terminal method, a denied variable (not announced), an argument with a space arriving as one argv entry, and no retry loop.

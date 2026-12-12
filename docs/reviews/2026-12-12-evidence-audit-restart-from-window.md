# Evidence audit: restarting Agora from the window (t-6439)

Date: 2026-12-12. Baseline: `22c26ed01`. Machine: blackview, Linux x86_64. The auditor (agent-235) wrote neither feature (t-6297,
agent-225; t-6340). A fresh read-only reader made the first hunt from the contract and the code, and a candidate counts only once it was
reproduced on the baseline.

## Scope

ADR-0019 Amendment D as built: `4cb224634` (D1, node and hub), `108a03bb2` (D3, `agora supervise`), `77fade5b3` (D2, `HubRestartPlain`
in the hub), `25ecf765b` (D5, the machine card) and `2735e9542` (t-6340, the hub's own machine card). It is read against Amendment D,
`docs/specs/protocol.md` (`NodeRestart`, `HubRestartPlain`), ADR-0020 and the threat model.

## Method

Finding numbers start at F2660. F2660 was fixed in `c4988af94`.

- **Proofs** run on the baseline with a control and printed `PROBLEM CONFIRMED` in two runs before any change. The hub's are tests in
  `agora-hub` with a real WebSocket connection over an in-memory pipe and a stub restarter (nothing restarts).
- **Fixes:** each regression test was seen failing on the baseline, then passing three runs in a row.
- **Setup:** an export with its own target folder. No real agent or account was used, and the running hub was not restarted.

## Findings

### F2660: a ready hub restart is lost with its answer, and the hub stays "busy" (Medium-low)

- **Contract:** Amendment D, D2 and `protocol.md`: `HubRestartPlain` is answered, then the hub restarts; one at a time with
  `HubRestart` (`update.busy` only while a restart is under way).
- **Root cause:** `forward_command` sent the answer with `?` before it asked the hub to restart, and `hub_restart` ran the check inside
  the connection's task. If the answer could not be written, or the connection's task ended while the check ran, the restart was never
  asked for. The busy flag, set before the check and given back only on a refusal, then stayed set: the plain restarter had already
  written `run/hub.restart`, and the audit line said `ok`. Every later `HubRestartPlain`, `HubRestart` and home update was answered
  `update.busy` until someone restarted the hub by hand.
- **Reachability:**
  - The window's connection fails before the answer is written: a reset already received on the socket.
  - The connection's task ends during the check: `serve_client_while` ends it within a second of the session being signed out or
    revoked, or of the hub stepping down. `HubRestart`'s check can take up to `RESTART_CHECK_WAIT` (60 s), which widens this window.
  - A plain tab close usually does not trigger it: the first write after a peer's close normally succeeds.
- **Proof:** "answer sent: false; restart asked: false; busy left set: true; a later try busy: true", twice.
- **Fix:**
  - The check and what follows it run in a task of their own, not the connection's. A refused restart gives the flag back.
  - A ready restart waits for `go` (`HubRestartAnswer`) to be let go. `forward_command` lets it go once the answer was sent or could not
    be, and so does any end of the connection's task. The hub then restarts, so the answer still goes first.
- **Regression test:** `an_accepted_hub_restart_goes_ahead_though_its_window_is_gone`, for both `HubRestartPlain` and `HubRestart`:
  - the answer cannot be sent, and the hub still restarts;
  - the connection's task is aborted while a gated check runs, which then finds the restart ready, and the hub restarts;
  - the same with a refusing check: the flag is given back, and nothing restarts.

  It was red on `22c26ed01`, then green 3/3; the proof then printed `PROBLEM NOT REPRODUCED`.

### F2661: the hub's own machine card restarts only the hub, and says both restart (Medium)

- **Contract:** Amendment D, D5. The machine menu restarts a machine that offers `node.restart.v1`, and the confirm says what happens.
  The stated reason for a restart is a policy file the node reads only at start.
- **What it does:** on the machine card marked `hubLocal`, **Restart Agora on this machine** sends only `HubRestartPlain`. The dialog
  says "Both your Agora and this machine's Agora start again together", and `docs/ux/main-window.md` and the ADR's "Built" paragraph
  say the same.
- **What runs:** `agora up` starts the hub and the node under two separate supervisors, `agora supervise hub` and
  `agora supervise node` (`frontdoor.rs` `up`). blackview's process tree shows the same. The plain restart writes only
  `run/hub.restart`. So the node on the hub's machine is not restarted, and `restartable` ignores `node.restart.v1` for a `hubLocal`
  machine: that node cannot be restarted from the window at all.
- **Status:** established from the code and the running machine, with no runnable proof.
- **Decided (agent-224):** the card offers both, the node's signed `NodeRestart` as on any other machine and the hub's restart as an
  item of its own, each saying what it restarts. Built by agent-216 (t-6340's author), with an e2e check that the node's process is
  the same after the hub's restart.

### F2662: a confined agent ends at a node's restart, though the dialog says agents keep running (Medium-low)

- **Contract:** Amendment D, D4 and D5. The confirm "says what happens to its agents (D4, by the machine's OS and holder)". On Linux
  and macOS it says "The N agents running there keep running", counting every running agent.
- **Root cause:** a confined agent is always started by the node, never by the holder (ADR-0160). It ends with the node's process.
  On Windows, `end_confined` ends it on purpose. Elsewhere it ends because its terminal goes with the node.
- **Proof** (on `22c26ed01`, twice; a temporary test in `crates/agora/tests`, not committed):
  - Setup: a real `agora node run` in a home under the target folder (T16), its role lock naming it, so it starts agents through the
    holder. Two kinds write their pid. `sandbox.kind.boxed = worktree` confines one.
  - Stop: `kill -TERM` the node (`stop_keeping_agents`, as a restart's stop), wait for it to exit, look 2 s later.
  - Result: "control: the unconfined agent runs after the node's restart stop: true"; "ACTUAL: the confined agent runs after the stop:
    false".
- **Decided (agent-224):** the window says which agents stop. On Linux and macOS it counts running agents confined `worktree` or
  `worktree-offline`, and says those stop and come back as the machine's Resume setting says while the rest keep running. The same
  rule applies to the update dialogs (`machine-update-agents-keep`). Built by agent-216 with F2661.
- **Recorded:** making confined agents survive (the holder carrying a confinement, ADR-0079 decision 6) is in
  `docs/backlog/follow-ups.md`.

## Lows, recorded

- A window limited to projects still sees the menu item (the hub refuses it). Given to agent-216.
- The threat model has no rows yet for `HubRestartPlain` and `run/hub.restart`. Given to agent-216.
- `protocol.md` lists the node's busy check before its too-soon check, and the node checks them the other way round. Given to
  agent-216.
- The node's 2-minute rule uses the wall clock (`updates.rs`), the hub's a monotonic one: a clock step back holds restarts off for as
  long as the step. Kept as recorded.
- `HubRestartPlain` takes up whatever program is at the supervised path, without C3's put-back. Kept as recorded.
- Settings › About's **Restart your Agora** (D5) was not built; F2661's decision gives the hub's restart a place of its own instead.

## Checked and sound

- **Signature:** checked on the node, for both the hub's path and the local socket. It is the restart's own domain over the node's own
  id, an expiry at most 5 minutes ahead, from a trusted device not limited to projects (ADR-0020).
- **Replay:** the nonce is spent durably before the stop, so it stays spent across the restart it causes.
- **Policy:** `node.restart` defaults to on. A typo or an unreadable file means off. It is re-read at each dial and each restart.
- **Roles:** only the unscoped owner can send either command. A member, a viewer, a scoped owner, or a `HubRestartPlain` naming a node
  is refused.
- **Markers:** a marker is tied to the pid and removed on every read, and consulted only after an exit with 75. A stale one cannot loop.

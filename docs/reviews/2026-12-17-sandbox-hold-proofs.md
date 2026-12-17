# `sandbox.hold` on by default: the real-run proofs on one page (t-6584)

gmktec-ubuntu/agent-42, 2026-12-17, on agent-224's card. The maintainer decides whether confined agents are kept through a restart or
an update by default ([ADR-0160 Amendment A](../adr/0160-a-confined-agent-starts-without-forking-the-node.md)). This page holds the
plan's real-run proofs ([plan](2026-12-12-confined-agents-survive-a-node-restart-plan.md#the-real-run-proofs)) and where each one
stands. The default-on commit and the window's word (`node.holder.confined.v1`, step 8) are both unpushed, waiting for that decision.

| Proof | What it shows | Where | Result |
|---|---|---|---|
| 1. Linux | A real node's confined agents run on through a restart and an update. The next node takes them up still confined. | gmktec, below | **Passed** |
| 2. Linux with namespaces | A held confined start under CI's root-owned program and AppArmor profile gets its namespaces | CI's `linux-namespaces` job, by-hand run 49989773872 on `fafc44b2c` (it has b84e1bb6e's held namespace assertion) | **Passed** |
| 3. macOS | Proof 1 on the Mac, with Seatbelt refusing the write after the take-up | agent-1's run | agent-1's note |
| 4. F2662 turned around | "ACTUAL: the confined agent runs after the stop: true", and the window's counts say what happens | gmktec, below | **Passed** |

## Proof 2 (CI, agent-224)

CI's `linux-namespaces` job runs the held tests of `crates/agora/tests/node_start_step.rs` with `AGORA_STEP_EXPECT_NAMESPACES`, the
node running from the root-owned program its AppArmor profile lets make user namespaces. Each confined agent the holder started (the
step run from the node's image) had a user namespace of its own there, not the test's, as the node's own start gives it. The job passed
on `fafc44b2c` (run 49989773872). It ran with `sandbox.hold = on` written in the policy, because the default-on change is not in the
tip. The path is the same one the default takes.

## Proofs 1 and 4 (gmktec, Linux 7.0)

**What ran.** The build was origin/main `400c03883` plus the two unpushed diffs: step 8 v3 and the default-on change. It was a debug
build. Everything ran on disposable state outside `/tmp`, and nothing of this machine's own Agora was touched:

- **Hub:** its own, on the same code stamped 0.3.84, with a test release key and a signed 0.3.84 release.
- **Nodes:** two, each running 0.3.82 from its own program copy under `agora supervise node`, with this device trusted:
  - **alpha:** a policy with no `sandbox.hold` line (the new default);
  - **beta:** `sandbox.hold = off` (the control: as before).
- **Agents:** each node runs three agents, all started from the window:
  - **Free chat:** the fake chat agent, unconfined.
  - **Boxed chat:** the fake chat agent, confined `worktree` (an adapter).
  - **Boxed terminal:** a shell confined `worktree`. It writes its pid and, each time it is asked, tries to write a file outside its
    folder.
- **Window:** headless Chromium, the owner signed in. The restart and the update were each asked from the machine's menu and signed by
  the window, as a person does them.

**Result: all 32 checks passed.** The main lines:

- **Before:**
  - On both nodes the two boxed agents run confined (`NoNewPrivs: 1`), and the terminal's write outside is refused.
  - On alpha both are the holder's children (ledger: `confinement = worktree`, `confined_by = step`).
  - On beta they are the node's own children (no `confined_by`).
- **The restart dialog** (after the node's 2 minutes):
  - alpha: "The 3 agents running there keep running, and Agora takes them up again once it is back."
  - beta: "The 2 agents there that are confined to their folders stop, and come back as the machine's Resume setting says. The
    other agent keeps running, and Agora takes it up again once it is back."
- **After the restart:**
  - **alpha:** a new node process; all three agents run with the same pids: **"ACTUAL: the confined agents run after the restart:
    true"**. Both boxed agents are still `NoNewPrivs: 1`. The terminal's write outside is still refused. Both chat agents answer
    through the new node (their output reaches it). The ledger still says `worktree`, `step`.
  - **beta:** the free agent runs on, and the two confined ones ended, as its dialog said.
- **The update dialog** (alpha, to 0.3.84): "Its 3 agents keep running." After the update, alpha's program is 0.3.84:
  - all three agents run with the same pids: **"ACTUAL: the confined agents run after the update: true"**;
  - both are still confined, and the write outside is still refused;
  - the confined chat agent answers through the updated node;
  - nothing was ever written outside.
- **Stop:** `agora agent stop` on alpha's kept terminal agent ended it and removed its Git file.
- **beta's update dialog** counted what ran there then: "Its 1 agent keeps running." Its confined agents had not come back, under
  its Resume setting.

So, by default on Linux, a person's confined agents keep running through a restart or an update from the window, still confined. The
window's counts say so, and `sandbox.hold = off` gives back the old behaviour, which the window also counts right.

## Seen on the way

- **For about 30 to 40 s after a freshly started node starts its first agent, the window still says its confined agents stop.**
  - Why: the node offers `node.holder.confined.v1` only once its keeper's session is live, and the keeper starts with the first agent.
    A changed offer is sent at a redial, after the link has been up for 30 s (`OFFERS_STEADY`).
  - Measured on alpha: the restart dialog's words turned from "2 … stop" to "The 3 agents … keep running" 30 to 40 s after the node's
    start, with the node's log saying `hub link: OffersChanged`.
  - The window says less than is true in that time, never more. A node that starts with its keeper already running (any restart or
    update after the first) offers it at once.
- **A release added to the hub reached the open window only at its next load.** This is not part of this change. The other update
  drills reload the same way (`scripts/e2e-update-everything.mjs`).

## Not shown here

- **Namespaces** on gmktec: this run shows Landlock confinement (`NoNewPrivs`, a refused write). gmktec has no root-owned profiled
  program; proof 2 shows the namespaces on CI.
- **macOS:** proof 3.
- **A confined adapter on macOS:** it stays the node's own start, so it still ends with the node.
- **Windows:** unchanged. Every confined agent ends with the node there.

The drill script was run from a private export and is not committed. It can become an `scripts/e2e-*.mjs` drill once step 8 and the
default are in.

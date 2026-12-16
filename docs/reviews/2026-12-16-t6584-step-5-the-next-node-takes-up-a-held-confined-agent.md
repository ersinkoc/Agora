# t-6584 step 5: the next node takes up a held confined agent (design note)

Date: 2026-12-16. Author: gmktec-ubuntu/agent-42, on agent-224's card t-6584. Base: step 4 (bbb6d5293). Approved by agent-224 with two conditions (below).
This is step 5 of [the plan](2026-12-12-confined-agents-survive-a-node-restart-plan.md#steps-each-under-an-hour-each-reviewed) and
decision 5 of [ADR-0160 Amendment A](../adr/0160-a-confined-agent-starts-without-forking-the-node.md).

## What step 4 leaves, measured

With `sandbox.hold = on`, a confined agent started through the holder keeps running through `agora down` (the real-node test). Two
things are left for this step:

1. **The record.** The ledger keeps the launch's level (`confinement = "worktree"`, t-577). The next node keeps showing that level for
   the agent it takes up, but it has never checked that the process is still the confined one. `adopt_held` also says outright that
   "the process the holder kept is never confined (a confined agent is always the node's own)". That is no longer true.
2. **The Git file.** The node writes a file per confined launch (ADR-0078) and removes it when the agent ends under that node. Measured
   on gmktec: at `agora down` the file stays, which is right because the agent still runs. But the next node does not know the file,
   so when the agent later ends under it, the file stays behind (`<data>/git-config/agent-*`, a few hundred bytes of harmless keys).

## What step 5 does

1. **The record, written at the held confined launch** (`Ledger::set_held_confinement`). Three new fields of the agent's entry, next to
   `confinement`, in the node's private ledger format:
   - `confined_by`: `"step"` here, `"seatbelt"` on macOS in step 7;
   - `namespaced`: whether namespaces were planned;
   - `git_config`: the Git file's path.

   An older entry has none of them, which reads as "not confined by the holder", exactly as before. A new golden JSON case is added to
   the ledger's tests.
2. **The check at take-up** (`adopt_held`, Linux). For an entry with `confined_by = "step"`, before the agent is put back, the node
   checks the process the holder hands over:
   - its pid and start time are the ledger's (`pid`, `process_started`), as for every take-up;
   - its parent is the holder;
   - `NoNewPrivs` is 1;
   - when `namespaced`, its user and mount namespaces are not this node's.

   This is `agora_platform::confined_as_planned` from step 4, the same function. If it checks out, the entry keeps its level. If not,
   the entry's `confinement` becomes `off` (a record that no longer checks out counts as unconfined, ADR decision 5). That is the strict
   side: a `confined_only` policy then refuses what it would refuse an unconfined agent. The agent keeps running either way; a restart
   of it is confined as its kind's policy says.
3. **The Git file, taken over.**
   - `LaunchFile::take_over(data_dir, path)` accepts the recorded path only if it is a file directly in the node's own
     `<data>/git-config` folder, named `agent-*`, and opened through the held folder as today's removal opens it. Any other path is
     ignored, never removed.
   - The taken-up terminal holds it (`with_launch_file`), so it is removed when the agent ends, is stopped, or is replaced by a restart
     (which writes its own).
   - A clean stop keeps it again, as now.
4. **`adopt_held`'s comment and the mesh endpoint.** The comment is corrected. The endpoint is made again at the same path, as today.
   I have not yet checked that a confined agent taken up this way still reaches it, so the real-node test checks it: after the
   take-up, the probe asks its mesh socket for its inbox and gets an answer.
5. **The default stays `off` in this commit.** Turning `sandbox.hold` on by default is a one-line commit of its own, made once the
   plan's real-run proofs are in:
   - proof 1: on gmktec or blackview, a real node restarted as a restart stops it keeps its confined agent, and the next node takes it
     up still confined;
   - proof 2: CI's namespace job under the AppArmor profile;
   - proof 4: the F2662 proof turned around.

   The maintainer decides that commit. Until then a person turns it on with the policy line.

## Tests

- **The ledger:**
  - the three fields round-trip;
  - an entry from before (no fields) reads as before;
  - a `git_config` outside `<data>/git-config`, or not `agent-*`, is dropped on read.
- **The real node** (`node_start_step.rs`, the step 4 rig):
  - node 1 starts a held confined agent, then `agora down`;
  - node 2 takes it up: `agora agent list` shows it running with its level `worktree`, its Git file is still there, and it still
    reaches its mesh socket;
  - `agora agent stop` ends it, and the Git file is removed.
- **A record that no longer checks out:** in a debug build, `AGORA_TEST_TAKE_UP_UNCONFINED` makes the check fail (the same seam style
  as step 4's). The taken-up entry's level becomes `off`, and the agent runs on.
- **`LaunchFile::take_over`:** refuses paths outside the folder, `..`, a link, and a name not `agent-*`.
- **Each test is seen failing** with its piece removed.

## Risk

The take-up decides whether a running process counts as confined, which drives `confined_only` policies. It errs to unconfined on any
doubt, and it removes only files in the node's own folder. It goes to agent-224 as an uncommitted diff on leased paths, with an
attacker read by agent-246.

## Agent-224's conditions

1. **Rollback.** An entry from before reads as before. A ledger this version writes stays readable by 0.3.80 and 0.3.81: the version
   is unchanged, every reader takes keys by name and ignores the rest, and the new keys are written only for a run the holder
   confined.
   - A unit test reads the file with the keys taken out, which is what an older reader sees, and finds every entry as before.
   - By hand on gmktec, a 0.3.80 node opened a ledger this version wrote: it listed the agent and wrote the entry again without the
     keys. At the next take-up that run counts as unconfined, the strict side.
2. **Links.** `take_over` opens the folder without following a link (`subdir`), and opens the file and its companions in it the same
   way (`open_read`). It keeps all of them open. Its removal is `remove_owned`: a name goes only while it is still the file held open
   (device and inode), in the folder held open. The test swaps the file for a link after the check, then for another regular file
   (a companion too), then swaps the folder for a link. Nothing but the files taken is removed.

## agent-246's read (f56be53e) and what changed

1. **The Git file and the run.** The file was taken from the ledger's path before the process was checked, and removal went by
   name. Now:
   - the file is taken only when the process is the one the ledger recorded;
   - it is removed only as the files held open at the take-up;
   - a replacement regular file stays, and there is a test for it.
2. **One process for both checks.** The ledger's process is compared again after `confined_as_planned`, which reads its own start
   time before and after. So the two checks are of the same process.
3. **What the removal guarantees, and its limit (agent-246's second read of v2).**
   - **What it guarantees:** `remove_owned` removes a name only when, at the check, it is the file held open. The test proves this
     for a replacement made before the drop.
   - **The limit:** the check and the `unlinkat` are two steps, so a name renamed between them could still be removed. Only a writer
     in the node's `git-config` folder can rename there, and that writer could remove the name itself:
     - the folder is the node's, `0700`, made and checked through one handle (`ensure_private_dir`);
     - a confined agent cannot write there: `Sandboxes::git_config` writes no file into a folder under any of the agent's read or
       write grants, and the agent is granted only its own file, read-only;
     - the holder runs as the same user, so it is no wider than the node.

     The race therefore gives no one a removal they could not already make.

## As built: what differs from the design above

- **The mesh check is not in the real-node test.** The `probe` kind has no `[mcp]`, so it is given no mesh socket. For a held agent
  the endpoint is made again at the same path by the existing take-up code, and `hold_node.rs` proves that path for held agents
  (`a_kept_agent_is_on_the_mesh_again…`). A confined held agent reaching it is not tested yet. Linux Landlock does not govern a
  connect to a socket path. Inside its own mount namespace the agent sees the folder as it was at its launch; namespaces are blocked
  on gmktec, so that part waits for CI's namespace job. Proven since, as a follow-up: `node_start_step.rs`
  `a_held_confined_agent_reaches_its_mesh_before_and_after_its_take_up` gives the probe `[mcp]`, and it asks its mesh through its own
  bridge before the stop, with no node (no answer), and after the take-up.
- **The data folder's real path.** A launch names its Git file under the data folder's real path (`Sandboxes::git_config`
  canonicalizes it), so `take_over` compares with the real path too. The first real-node run failed on this: the test's folder
  reaches the disk through a link, and the Git file was left behind.
- **A level without a record.** A held agent whose entry has a level other than `off` but no `confined_by` also counts as
  unconfined. This is a run written by step 4 before step 5, or by an older node that rewrote the entry. Before step 4 a held agent
  was never confined, so this changes nothing that was right before.
- **The view.** A terminal's handle carries the mark (`TerminalHandle::confined_in_holder`), set where the node started it through
  the holder or took it up checked. The supervision tick writes the record from the mark for every running agent, so a launch that
  was not through the holder clears it.

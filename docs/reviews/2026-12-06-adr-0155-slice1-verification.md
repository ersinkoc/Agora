# ADR-0155 slice 1 end to end: the leader and roles across the window, the CLI and the agents (t-2127)

Date: 2026-12-06
Author: gmktec-ubuntu/agent-25, for agent-191's card t-2127.
Scope: ADR-0155 slice 1 as it is on `main` at 360a64056: build order step 4 (acceptance steps 1, 2 and 4, with a person giving the
tasks), plus interrupted and restarted runs, stale writes, offline state, review provenance and the Agora guide. It was first run at
673ee0d53 and gave the same results. Slice 2 (the leader's grant, acceptance steps 3 and 5) and slice 3 (the hub's own team writer)
are not built, so they are out of scope.

## How it was run

- `scripts/e2e-team.mjs` (new) against `target/debug/agora` and `agora-fake-agent` built at 360a64056, with a web build of the same
  tree (`AGORA_TEST_WEB`). It uses a throw-away hub and three real nodes on this machine:
  - `laptop`, the harness's own node, with a plain project and the project `dual`;
  - `desk`, with the project under test, put on its own board by the policy `board.local_review`, so the window shows that board with
    its writer;
  - `far`, added at the end with a clone of `dual`, so that `dual` becomes a project of two machines.
- The agents are fake ACP adapters, started with `--relay-session`. ADR-0158 lets only an agent's own processes speak on its mesh
  socket, so the test speaks to an agent's tools through the fake agent's relay (`<home>/r/<agent>.sock`).
- `browser-harness.mjs` gained `addNode({ policy })`, which writes the node policy before the node starts, and `restart()`.
- Command: `PW_DIR=… CHROME=… AGORA_PERF_BIN=…/agora AGORA_TEST_WEB=…/dist AGORA_SCREENSHOTS=… node scripts/e2e-team.mjs`.
  The run takes about 3 minutes.
- Result: 31 checks pass and 9 fail. Each failing check names the card that tracks it.

## What works

- **Start from preset** (step 1). Team → Start an agent with a role → Developer opens the ordinary signed start, limited to the
  project's folders on `desk`. The agent starts and waits under Roles as "Waiting to connect". Giving it the role reached version 1.
  The agent got the fixed notice ("Your role in this project changed. Call team_role.") and never the role's text.
- **Elect and replace** (step 2).
  - Choose leader in the window confirmed "… becomes this project's leader", and `agora team show` showed the leader bound at
    version 2.
  - `agora team role … reviewer` was shown in the window at once, without a reload.
  - `agora team lead` moved the single leader role: the old leader keeps no role, and both the old and the new leader were told.
  - Changing the leader in the window says "… keeps no role" in its confirmation.
  - The window, the CLI and the agents' notices agreed after every change.
- **Refusals that change nothing.**
  - A role for an agent of another project is refused, and so is the same role again.
  - Two `agora team role` commands sent at once, each read at the same version: one applied, and the other was refused for its
    version (`team_version`). This is the stale-write case.
- **Interrupted and restarted runs.**
  - Stopping the leader shows "Leader not running". The CLI keeps the leader with `not_running`, and the owner can choose another
    leader.
  - When the board's machine goes offline, the window shows "Leader offline" and offers no agent to choose.
  - After the machine restarted, every role stayed. The node's sweep unbound every run that ended with the old process (version 10),
    and the window showed the team again.
  - `agora agent resume` of the leader gave a new run of the same agent. The window offered "Give the role to its current run"
    (after a reload until t-2980, without one since). That bound the new run, and the resumed agent was told.
- **The Agora guide.** Share the Agora guide in Team turned Team's line to "get the Agora guide at their next start". A kind with
  `[skills] layout = "skills_folder"` got `<data>/shared-items/skills/<agent>/skills/agora-mesh/SKILL.md`.

Screenshots, both themes:
- `docs/ux/screens/team-e2e-team-{dark,light}.png`: the leader and two roles.
- `team-e2e-start-waiting-*`: an agent started for a role, waiting.
- `team-e2e-leader-not-running-*`.
- `team-e2e-leader-offline-*`.
- `team-e2e-give-current-run-*`: the resumed leader's actions.
- `team-e2e-shared-project-*`: Choose leader on a project of two machines.

## Bugs found (cards)

- **t-2979 (high)**: agents are never offered `team_status` or `team_role`.
  - The node never calls `McpConnection::set_team`, so both tools are unlisted and answer -32602.
  - `task_create`'s `reviews` argument is stripped, so no agent can make a review link.
  - The notice tells an agent to call a tool it does not have.
  - Review independence (step 4, `task.reviewer_is_author` through a handoff) therefore could not be reached end to end. Only the
    writer's own tests cover it today. The card asks for that flow to be added to the script.
- **t-2980 (high)**: the window learns an agent's first run only from the snapshot. The hub clears `AgentStarted.first_run_id` from
  every event. Until a reload, these fail:
  - an agent started after the window opened cannot be chosen;
  - an agent started for a role never reaches "Give it the role";
  - a resumed leader shows as "Not shown in this window", with no "Give the role to its current run".
  - Fixed by t-2980: the hub now sends `AgentStarted.first_run_id` to the owner's full window, the one that gets
    `AgentSnapshot.first_run_id`, and empties it for every other window. The three checks pass without a reload, and the script no
    longer reloads.
- **t-2981 (high)**: a project whose node board has Review off is listed only as the hub's board, without its writer.
  - Its Team tab shows "No leader yet" while the CLI shows the leader.
  - Every change from that tab is refused as "Someone changed the team first": it is sent at version 0.
  - On a project with node-local Review, the second ("One machine") entry has the same Team tab.
- **t-2982 (normal)**: refusals read as invalid messages.
  - A project of two machines answers `protocol.invalid_message` (`project_id`). The window says "The change did not go through. Try
    again.", which never helps.
  - `agora team` prints raw "The request was not valid (field: …)" for another project's agent (`agent`), an unchanged role
    (`change`) and a stale version (`team_version`). The window already has words for the last two.
  - Fixed by t-2982, after slice 3 (t-2931) made the hub write the team of a project of several machines. Such a project's team now
    changes from the CLI and from the window, and the script checks it does. `agora team` words each writer's refusal as the window
    does: another project's agent, an unchanged role, a stale version, a moved run, and a board moving to be shared. The window and
    the CLI read a `project_id` refusal (a node asked about a project the hub writes now) as a board moving to be shared.
- **t-2983 (normal)**: ADR-0155 point 11's route for a kind that takes no shared skills is not built. The window says nothing about
  the guide for such an agent. Also, an agent started within a few seconds of sharing starts without the guide, while Team already
  says the agents get it at their next start. A node asks the hub for the list of shared items every 60 s (`shared_items::POLL`),
  so the script waits 65 s; a 10 s wait passed in one run and failed in the next two.

## Not covered

- **Agents on two machines in one team** (acceptance steps 1 to 4 as written, with B on machine 2). A project with a folder on two
  machines is the hub's to write (slice 3, t-2931). The script gives one of its agents a role from the CLI and makes it leader from
  the window (t-2982), but does not run the whole acceptance flow across two machines.
- **The review flow** (step 4): blocked by t-2979.
- **Leader gives, the queued give, `team.not_leader` after a replacement and "given by A (former leader)"** (steps 3 and 5): these are
  slice 2.
- **The hub's board join carrying a team** (`BoardJoinV2Result.team`, `team.joining`): this is slice 3 (t-2125's left-overs).
- **`agora team unbind`**: not run. The window's equivalent ("Give the role to its current run") and the node's sweep were run.
- **Identity reuse** (the same agent id with another first run): not reproducible with one node's counters. The node's writer tests
  and `team_loop.rs` cover it.
- **Hub restart**: not run. `team_loop.rs` covers the node restating its team in full.

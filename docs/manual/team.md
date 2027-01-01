# Project teams

A project's team is the roles its agents hold in that one project: one **leader**, and any number of **developer**, **reviewer**,
**communications** and **board_keeper** agents. A role describes what an agent does for the project. It grants nothing: approvals,
confinement and the board's rules stay as they are. The window's **Team** view and the commands below read and change the same team.

These commands run on the hub's machine, as the hub's owner, like `agora pair open`. They need the hub. If a machine loses contact with the hub, its agents keep
working locally. On that machine a shared board call such as `task_list` returns `board.unavailable`. Once the machine
reconnects, read the board again before acting. People and agents still connected may have moved a task.

The first trial of a project's flow is written step by step, in Turkish, in `docs/guides/flow-trial-tr.md`.

## Read the team

```
agora team show github.com/acme/shop#9f1c2d
```

The first line is `version` and the team's version. Each next line is one role holder: the role, the agent as `MACHINE/AGENT_ID`, and
how it is bound, separated by tabs. The leader comes first, then the other roles in the order above, then by agent.

```
version	7
leader	far/agent-3	bound
developer	mac/agent-12	not_bound
reviewer	white/agent-4	offline
```

| Binding | Meaning |
| --- | --- |
| `bound` | The run the role was given to is running now. |
| `not_bound` | The role is kept with no run behind it. |
| `not_running` | The run the role was given to has ended, or another run of the agent is running. |
| `offline` | The agent's machine is not connected to the hub. |

`--json` prints one object: `project_id`, `version` and `members`, each with `role`, `agent` and `binding`. A project nobody has a
role in prints `version 0` and says so on stderr.

## In the window

Look for a role chip beside an agent's name in the sidebar, on a pane's head and tabs, on task cards and in task details,
in Team chat, in Office, in **Machines** and on the phone's Home. The leader's chip is filled and the other roles are outlined.
A muted chip with a dashed outline means the assigned run is inactive (`not_running`, `not_bound`) or the machine is offline.
Point to the chip for the reason. Where space is tight the chip shows one letter. Its tooltip and a screen reader give
the full role. An agent with no role has no chip.

The ring below an agent's mark tells you its state without colour. A half ring means **Idle** and a full ring
means **Finished**. On a phone, the screen reader names the open conversation or terminal.

## Find agents and helpers

The ring on the left counts working and idle agents. Open it for the list, with the longest-idle agents first,
their machine and project, and **Last task** when known. A phone's Home shows the counts too.
Choose **Settings → Notifications → Tell me when → An agent finishes** for the short line in front or an enabled
notification in the background. It waits for at least two idle minutes; work resuming cancels it. Sound, if enabled,
comes at once. A desktop notification for a program that ends successfully does not wait those two minutes.
At the top of **Agents**, **Add a project** sits beside **Start an agent**; in a narrow list it is a folder icon.

Helpers appear below the agent that started them only within the same visible group. If that agent is elsewhere or
not shown, the helper names it instead. Use the helper count to fold the family; helpers waiting for you stay visible.
In **Table**, families appear only when sorting by **Agent**. Other columns sort every helper by that column.

## Plan resets

In **Usage**, open **Reset timeline** for the reset times reported by plans, over **24 hours** or **7 days**.
The first reset in the top bar opens the same timeline. On a phone, open the agent's **⋯** menu and choose
**Reset timeline** when a reset time is known.
An agent's **Plan limits** shows the time remaining. The agent's pane head shows it when there is room,
as does the status line on a phone.
A reset time is a report, not a new reading: after it passes, the window says when no new reading has arrived.

## When a machine goes offline

In **Machines**, choose the offline machine to see when it was last seen and how many agents were running then.
In **Team chat**, open **To** below the message list to check the project and the agent's role and availability.
In **All messages**, choose a recipient or open a message to use its project. Check **To** before sending.
A draft keeps its recipient when you open another message.

- In a chat agent's conversation, **Machine away** means you can keep writing. The window keeps the draft.
  Choose **Send** when the machine is back. Reconnecting alone does not send it.
- If the connection drops while you answer an approval request, check the request after reconnection.
  Answer again only if it is still pending.
- A direct Team chat post can have an uncertain result. Check the conversation before sending again.
  A project room post can reach just the connected machines. Check the reported count and which agents missed it, with the reason.
  To hold a message for an offline machine, use the broadcast command below and check the waiting count.

If the page reloads while you send a message, expand the delivery warning in **Team chat**. Compare the recipient and
the copy with your recent messages before sending again. A text match alone does not confirm delivery. **Dismiss this copy** removes only the local copy.

If a machine disconnects before answering a command, the action may already have happened. Check its state before repeating the command. If the machine was offline before you sent it, nothing was done.

If a message fails or has uncertain delivery after you leave a conversation, the warning appears when you return in the same window.
**Send again**, when offered, puts the earlier words before your current draft. Read the warning and combined text before choosing **Send**; it does not send automatically.
If the warning directs you to the input box and last messages in the agent's terminal, check them before sending again: the words may still be in that box.
There is no **Send again** for that warning or after the agent's session has ended.

## Message everyone

To reach agents across projects, open **Team chat** and choose **Everyone** above **Rooms**.
If you leave an unsent draft, return in the same window to continue writing. Check the projects, machines and agent
types again, then choose whether to **Tell idle agents now** and set the deadline. A message with uncertain delivery does not return as a draft.

The owner can reach running agents across projects. In a terminal layout showing Team chat, press **B** from the list.
Use the up and down arrows to move between fields. Separate IDs with spaces and leave a filter blank for all.
Press Space on the idle-agent option to change it.
Press Enter in the message field to review, Space for the next page, **b** to go back and **y** on the last page to send.
Escape returns to editing, then cancels.

On the machine running the service, the owner can also use its local session. For example, to reach only the agents of
one kind on either of two machines, run

```sh
agora hub broadcast --machine laptop --machine desktop --kind codex "The build is ready."
```

Repeat `--project`, `--machine` and `--kind` as needed. An agent must match at least one value of each kind of filter
you use, so the example reaches the Codex agents on either machine. With no filters, even agents outside a project are included. Give the message as one argument or pipe UTF-8 text into the command.
The limit is 4096 bytes after trimming. The result counts agents the service sent to now and machines still waiting
to reconnect. It cannot tell you whether an agent has read the message.

Use `--keep` to request a waiting time for offline machines, from `5m` to `24h` (default `1h`). Only machines
counted as waiting can receive the message later. Add `--wake` only if you want to notify idle agents now.
You can send one broadcast per minute and six per hour across the window and command line.
Each machine still applies its own rules for waking agents. A message grants no permissions.

## Change it

```
agora team lead github.com/acme/shop#9f1c2d far/agent-3
agora team role github.com/acme/shop#9f1c2d white/agent-4 reviewer
agora team role github.com/acme/shop#9f1c2d white/agent-4 none
agora team unbind github.com/acme/shop#9f1c2d far/agent-3
```

- `lead` makes the agent the project's one leader. The previous leader loses the role in the same change.
- `role` gives a role. `none` takes the agent's role away.
- `unbind` keeps the role and lets go of the run behind it, for an agent that stopped for good.

The agent is named as `MACHINE/AGENT_ID`, as the window writes it. The hub checks it by the agent's first run, so an
id that a later agent reuses never takes over an earlier agent's role. An agent the hub cannot check, or one with no role to
unbind, is refused before anything is sent.

Every change carries the team version it read. If the team changed in between (in the window, or by another of these commands), the
change is refused with its error code and nothing is changed. Run `agora team show PROJECT_ID` with the same project ID and try again. A change is never retried by
itself.

## Let the leader give tasks

```
agora team grant github.com/acme/shop#9f1c2d
agora team grant github.com/acme/shop#9f1c2d --hours 8 --actions create,give,take_back_stale
agora team grant github.com/acme/shop#9f1c2d end
```

- A leader gives nothing until the owner lets it. `grant` gives the project's current leader, while it runs under its run now, the
  right to give open tasks of the project to its agents (`task_give`) and to create tasks, for 4 hours (`--hours`, at most 24).
  `--actions` chooses what it may do; `--include-skip-permissions` also lets it give to agents that act without asking.
- It is signed with this machine's terminal key, which must be one of your own devices on the leader's machine; that machine checks it,
  and its own `team.leader_give` policy says whether it takes a leader's gives at all.
- On a project shared across machines the hub keeps the grant and states it to every machine with the project, and each checks it
  with the owner's devices it trusts. The leader can then give to an agent of another machine (`machine/agent_id`) when that machine's
  policy is `team.leader_give = other_machines`.
- A new leader, a restart of the leader, or `end` ends it. Give it again after a leader restarts.
- In the window, the Team tab's **Allow the leader…** offers the same choices, on a project shared across machines too (signed with
  that window's device, which the leader's machine must trust). **Move a task when an agent's plan runs out**
  (`move_on_quota`) appears only where the machine that keeps the team acts on it, and is never chosen by default (ADR-0156).
- A card the leader gave says "By *leader*, with your permission" in its history. The window and the terminal client add
  "(former leader)" when their team information shows that another agent leads the project or that the project has no leader.

## When a machine refuses the hub's team

```
agora down
agora team reset-kept github.com/acme/shop#9f1c2d
agora
```

- Each machine keeps the newest team version of a shared project it took from the hub, and refuses an older one, so a hub restored
  from an older copy (or one that took over without the last changes) cannot bring back a grant that ended. Until the hub's own changes
  pass that version, the machine keeps the team it had; the hub's log and its activity record say which machine refuses, with both
  versions. The owner's window says it on that machine's row and on the project's Team tab, with this command to copy.
- `reset-kept`, run on that machine while its local service is stopped, drops what it kept of that project's team (`--data DIR` for
  another data folder). When the service starts again it takes the hub's next word on the team, whatever its version, and checks any
  grant in it again against your devices. It refuses while the local service runs and changes nothing then.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Done. |
| 1 | The hub is not running here, does not keep teams yet, or refused the change; for `reset-kept`, the local service runs or the file could not be read or written. The line says why. |
| 2 | The command line was not understood, or the role does not exist. |

## Example

```
agora team lead github.com/acme/shop#9f1c2d far/agent-3
agora team show github.com/acme/shop#9f1c2d
```

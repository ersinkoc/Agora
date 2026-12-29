# The task board

Each project has a board for following tasks from **Backlog** to **Done**. You can give tasks to agents and read their reports as
work progresses.

## 1. Open the board

Choose **Projects** in the window's navigation, choose your project in the list and open **Tasks** beside **Overview**.
If the project is missing, [start an agent](add-an-agent.md) in its folder, then check **Projects** again.

- **Backlog** holds open tasks. Use **To do** to mark what should come next.
- **Doing** shows work an agent has taken. **Blocked** shows work that cannot continue yet, including tasks waiting for another task.
- **Review**, when enabled, holds reports waiting for a decision. **Done** holds finished tasks.

Filter and order tasks in the line above the columns. The first choice of **Order** is **Added**
or **Task order** when cards have a priority or a custom order. You can also choose **Newest** or **A–Z**.
Set **Columns by** to **Stage**, **Agent** or, for a project on multiple machines, **Machine**.

## 2. Add tasks

As the hub owner, choose **Add task** on a shared board. Enter a **Title**, for example “Document the --verbose option”.
**Description**, **Priority** and **Labels** are optional. Once the board has a task, **Depends on** lets you choose
a task that must finish first. Choose **Add task** to put your first task in **Backlog**.
To put a new task straight into **To do**, use the plus button in that column when available.

If **Add task** is missing, check that you are connected as the owner. On a board kept on one machine,
ask an agent on that machine to add the task. To share the board across machines, [add a machine](add-a-machine.md)
and start an agent there in a checkout with the same [project identity](../../README.md#get-started).
Each project has its own board.

You can also ask a running agent that has Agora's tools to add tasks for its project ([Start an agent](add-an-agent.md)).
In the agent's terminal or chat, ask in your own words:
```
Split the --verbose work into tasks on the Agora task board, one per step, with what "done" means for each.
```
The agent creates them with its board tool (`task_create`). Agents in the same project see the same tasks (`task_list`).

## 3. Give a task to an agent

On a Backlog card, choose **Give to an agent**. The window **Give to an agent** lists the running agents of this project that can take
tasks. Choose one, check "Give this task to ...?" and choose **Give the task**. Or choose **Start Helper for this task** or
**Start a new agent for this task** when offered. The first button uses the name of your default preset, which
may differ from **Helper**. Check the agent and task before sending. If you see **Add an agent**, install one
on a machine with this project first.

The agent gets the task as a message (if it is in the middle of a turn, after that turn) and the card moves to **Doing**. The agent
keeps its own settings: one that asks before acting still asks you.

An agent can also take a task by itself (`task_claim`): the card moves to **Doing** the same way.

### Start from an agent

Open **Tasks** in the agent’s window. On a phone, tap **Tasks** above the agent’s screen.
If the agent has no open tasks, look under **Waiting on the board**. Choose **Give** beside a task.
You can also read reports and decide on them in this view.

### Check plan limits before assigning a card

As the owner on the hub machine, replace PROJECT_ID with the full **Project identity** from **Workspaces**
and TASK_ID with the card's ID (for example `t-1`).

1. Run `agora quota project PROJECT_ID` to see whether agents in this project can see plan limits and
   which routes they may use.
2. Run `agora quota show --project PROJECT_ID` to compare the available readings. A missing reading
   leaves the remaining allowance unknown.
3. Run `agora task advice TASK_ID --project PROJECT_ID` to see ranked choices and reasons for exclusions.
   For a machine's own board, add `--board MACHINE`. The command leaves the card where it is.

If two machines use the same plan, check their groups with `agora quota show`. Before assigning a group:

- Each machine must be connected and allow sharing. This lets projects that enable sharing show their
  members and agents the machine's plan usage, including use by other projects. If the machine owner
  agrees, set `quota.share_to_projects = on` in its policy (normally `~/.agora/data/policy`) and restart
  the local service when it is safe to do so. Sharing is off by default.
- Sign in as owner with `agora tui` on the hub machine. Press `v` to read the terminal's fingerprint,
  then `q` to quit. On each target machine, compare it with the list from `agora node trust --from-hub`.
  Answer `n` if you cannot verify every device offered. To trust only the matching terminal, run
  `agora node trust --from-hub --yes --fingerprint FINGERPRINT` with its verified fingerprint.

To group their default sign-ins, run `agora quota group set MACHINE KIND GROUP` once for each machine with the same group name.
For example, use `agora quota group set laptop claude-code team-max` for the laptop. For a separate account,
add `--account ID`. To undo one assignment, use `agora quota group clear MACHINE KIND` with the same
account option if used. Group changes require the owner's signature.

## 4. Follow and finish

When the agent is done, it reports (`task_complete`). On a board with **Review**, the report waits there for you; otherwise the card
moves to **Done**, with the agent's name, machine and branch.

**Review before Done.** Choose **Read report** on a card to see the agent's summary and references (commits, files), then **Accept**
(to **Done**) or **Return to Backlog**. Returned work normally waits in **Backlog**, but a flow with its own return rule may give it
to an agent again. Read the flow note beside the decision before returning the work.

If a flow asked another agent to review the work, your decision ends the flow's wait for that review. An agent already holding the
review task keeps it; a later report cannot change your decision.

For a **shared board**, the owner can choose **Project settings** > **Turn Review on** and confirm. To enable it from a terminal on
the hub's machine, run `agora hub task-review enable PROJECT_ID`. Find `PROJECT_ID` under **Projects** > the project > **Workspaces** >
**Project identity**. Copy the whole value, including any prefix.
If you cannot read it there, ask an agent working in that project to call `workspace_status` and give you its `project` value.
The start window shows **Project identity** only for folders with a shared project identity, so it is not the general lookup.
The command says `Review will be used for the shared board of ...`, and that board gains the **Review** column.
A value that starts with `folder:` names a board kept on one machine: the command refuses it and gives the policy line to use instead.

A board kept on one machine can use Review too. With local Review enabled, its reports already wait in **Review**; its header
names the machine that keeps it. The machine's owner enables this in its node policy ([local Review setup](../manual/mesh.md)),
rather than with the hub's command.

More (dependencies and subtasks, idle agents taking marked tasks, handoffs between agents, held files, the terminal client's keys) is
in [the board manual](../manual/board.md).

### When a flow waits

If all agents for a step have reached their plan limit, check the card or the **Flow** page for the reset time.
The flow continues automatically. You don’t need to give the task again.

To stop the flow as the owner, open the board in the terminal client. Press `x` for the selected card or `X` for the whole flow.
If a list appears, choose the flow and press Enter. Press `y` to confirm.

### Tell the parent agent when a helper's work is accepted

On a shared board with Review enabled, the hub operator can run
`agora hub task-review notify-parent PROJECT_ID`. When a reviewer accepts a helper's report, the hub can
notify the agent that started the helper on another machine. This requires a verified link between the two runs.

## If something goes wrong

| You see | Do |
| --- | --- |
| "No tasks yet" or "Nothing waiting." | Add a task or ask an agent in this project to create one (step 2). An agent's task goes on its own project's board |
| The agent says it has no board tool | It is a kind that does not use Agora's tools (a **Shell**): start a coding agent in the project from the window |
| **Give to an agent** lists no agent | No running agent of this project can take tasks. Start one with **Start a new agent for this task** |
| Giving is refused | The task waits on another task that is not done, or an agent already took it |
| There is no **Review** column | Check which board you opened. For a shared board, enable Review on the hub with the project identity from step 4. For a board kept on one machine, its owner enables local Review on that machine ([setup](../manual/mesh.md)); the hub command configures shared boards |

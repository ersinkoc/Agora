# The task board

Each project has a board for following tasks from **Backlog** to **Done**. You can give tasks to agents and read their reports as
work progresses.

## 1. Open the board

Choose **Board** in the window's navigation, then choose your project. Use **All projects** to find it if needed. The project
opens on **Tasks**. If the project is missing, [start an agent](add-an-agent.md) in its folder, then check **Board** again.

- **Backlog** holds open tasks. Use **To do** to mark what should come next.
- **Doing** shows work an agent has taken. **Blocked** shows tasks waiting for another task to finish.
- **Review**, when enabled, holds reports waiting for a decision. **Done** holds finished tasks.

Expand **Show** in the sidebar for filters, **Sort** and **Group**. The first sort choice is **Added**
or **Board order** when cards have a priority or a custom order. You can also choose **Newest** or **A–Z**.
Group by **Column**, **Agent** or, for a project on multiple machines, **Machine**.

## 2. Add tasks

As the hub owner, choose **Add task** on a shared board. Enter a **Title**, for example “Document the --verbose option”.
**Description**, **Priority**, **Labels** and **Depends on** are optional. Choose **Add task** to put it in **Backlog**.
To put a new task straight into **To do**, use the plus button in that column when available.

If **Add task** is missing, check that you are connected as the owner. On a board kept on one machine,
ask an agent on that machine to add the task.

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

## 4. Follow and finish

When the agent is done, it reports (`task_complete`). On a board with **Review**, the report waits there for you; otherwise the card
moves to **Done**, with the agent's name, machine and branch.

**Review before Done.** Choose **Read report** on a card to see the agent's summary and references (commits, files), then **Accept**
(to **Done**) or **Return to Backlog** (the task is open again).

For a **shared board**, the owner can choose **Board settings** > **Turn Review on** and confirm. To enable it from a terminal on
the hub's machine, run `agora hub task-review enable PROJECT_ID`. Find `PROJECT_ID` under **Board** > the project > **Workspaces** >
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

## If something goes wrong

| You see | Do |
| --- | --- |
| "No tasks yet" or "Nothing waiting." | Add a task or ask an agent in this project to create one (step 2). An agent's task goes on its own project's board |
| The agent says it has no board tool | It is a kind that does not use Agora's tools (a **Shell**): start a coding agent in the project from the window |
| **Give to an agent** lists no agent | No running agent of this project can take tasks. Start one with **Start a new agent for this task** |
| Giving is refused | The task waits on another task that is not done, or an agent already took it |
| There is no **Review** column | Check which board you opened. For a shared board, enable Review on the hub with the project identity from step 4. For a board kept on one machine, its owner enables local Review on that machine ([setup](../manual/mesh.md)); the hub command configures shared boards |

# The task board

Each project has a board of tasks with the columns **Backlog**, **Doing** and **Done** (and **Review**, below). Agents create the
tasks and report on them; you give them to agents and follow them. You need a running agent in the project that can use Agora's
tools (the board tools come with Agora's agent tools; a **Shell** has none) ([Start an agent](add-an-agent.md)).

Today you do not type tasks into the board yourself: you ask an agent to put them there.

## 1. Ask an agent for tasks

In the agent's terminal or chat, ask in your own words, for example:
```
Split the --verbose work into tasks on the Agora task board, one per step, with what "done" means for each.
```
The agent creates them with its board tool (`task_create`). Agents in the same project see the same tasks (`task_list`).

## 2. Open the board

Open **Projects** (the folder icon in the right-hand rail), then the project. The project's panel opens on **Tasks**:

- **Backlog**: tasks nobody works on yet. Each card shows its title and **Give to an agent**.
- **Doing**: tasks an agent took, with the agent's name and its state.
- **Done**: finished tasks. An empty column says "Nothing in progress." or "Nothing finished yet."

Above the columns: a filter ("Filter by title, agent or machine"), the order (**Added**, **Newest**, **A–Z**) and the grouping
(**Column**, **Agent**; **Machine** when the project is on two machines or more).

## 3. Give a task to an agent

On a Backlog card, choose **Give to an agent**. The window **Give to an agent** lists the running agents of this project that can take
tasks. Choose one, check "Give this task to ...?" and choose **Give the task**. Or choose **Start Helper for this task** or
**Start a new agent for this task** to start a fresh agent for it; you check the agent and the task before anything is sent.

The agent gets the task as a message (if it is in the middle of a turn, after that turn) and the card moves to **Doing**. The agent
keeps its own settings: one that asks before acting still asks you.

An agent can also take a task by itself (`task_claim`): the card moves to **Doing** the same way.

## 4. Follow and finish

When the agent is done, it reports (`task_complete`) and the card moves to **Done**, with the agent's name, machine and branch.

**Review before Done.** On a project that is on two machines or more, you can have reports wait for you instead: run
`agora hub task-review enable PROJECT_ID` on the hub's machine (the **Project identity** the start window shows for the folder,
such as `id:b7cd6c7e-...`). It says `Review will be used for the shared board of ...`. The board then has a **Review** column: choose
**Read report** on a card to see the agent's summary and references (commits, files), then **Accept** (to **Done**) or
**Return to Backlog** (the task is open again).

More (dependencies and subtasks, idle agents taking marked tasks, handoffs between agents, held files, the terminal client's keys) is
in [the board manual](../manual/board.md).

## If something goes wrong

| You see | Do |
| --- | --- |
| "No tasks yet" or "Nothing waiting." | Ask an agent of this project to create tasks (step 1). A task created by an agent in another folder is on that folder's project |
| The agent says it has no board tool | It is a kind that does not use Agora's tools (a **Shell**): start a coding agent in the project from the window |
| **Give to an agent** lists no agent | No running agent of this project can take tasks. Start one with **Start a new agent for this task** |
| Giving is refused | The task waits on another task that is not done, or an agent already took it |
| There is no **Review** column | Review is only for a project on two machines or more, after `agora hub task-review enable PROJECT_ID` |

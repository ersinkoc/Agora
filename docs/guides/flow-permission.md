# Let a machine take part in a flow

A flow (see [the board manual](../manual/board.md)) moves a project's tasks between agents. Two people each decide a part of it: the
project's owner sets the flow up and signs it, and the owner of every machine decides what that machine accepts from a flow. This
guide is about the second part: the machine's **Flow permission**. A machine that has not been told yes takes no flow work, whatever
the flow says; Agora's hub cannot widen it.

## The three choices

| In the window | What the machine does |
| --- | --- |
| **Off** | Its agents get no tasks from a flow. This is the setting until someone chooses another. |
| **Receive tasks** | Its agents can be given tasks by a flow. The flow's checks do not run there. |
| **Receive tasks and run checks** | The same, and the flow may also run its checks (a command in a folder, such as the project's tests) on this machine. |

In the terminal on that machine the same three choices are the words `off`, `give` and `give_and_check`.

A check runs in the project folder on the machine of the agent that holds the task at that step. For example, if the flow checks
the developer's work before handing it to a reviewer, the developer's machine needs **Receive tasks and run checks**. The
reviewer's machine needs **Receive tasks** if its agent receives the task and runs no checks later in the flow.

### What happens when you choose Off

This machine takes no new work from a flow. A task waiting to reach an agent goes back to the board. On a shared board the change
appears when the hub hears from the machine. An agent that already received its instructions keeps working. Older machines may
still deliver queued instructions.

After about five seconds with permission off, a check running here stops and its flow pauses. This applies to both local and
shared boards. A flow on this machine’s own board also pauses at its next step. On a shared board, a flow can still use other
machines. Choosing **Receive tasks** instead of **Receive tasks and run checks** stops a running check here immediately.

To stop a flow now, use **Stop** on the board. If a flow paused because the permission was off, the owner must set up the same flow
again after restoring the permission.

## 1. See what a machine allows

Open **Machines**, choose the machine, then open **Permissions** and find **Flow permission**.
Only the owner sees how to change it.
Beside the title a small tag says which of the three choices is in force. **Status unavailable** means the machine is not connected
right now, so Agora does not know.

## 2. Change it

There are two ways. The second works on every machine, including one you reach only over SSH.

- **On the computer itself, in the desktop app.** The **Change permission…** button appears only when the window you are using is the
  desktop app of that same machine (it checks its own enrollment, not the machine's name). It opens a separate local window that
  names the machine and the effect of each choice (**Off**, **Assign tasks to agents**, **Assign tasks to agents and run checks**).
  Choose one and **Save permission**: a person at that machine has to confirm it there. A browser, a plugin or a window on another
  computer cannot change it. If the setting changed while the window was open it asks you to close and open it again.
- **With a command in a terminal on that machine.** Under **Terminal commands** (open it first when the **Change permission…** button
  is also shown) the window says "Run one of these commands in a terminal on *the machine's name*" and lists a **Copy** button for each:

  ```
  agora node flow off
  agora node flow give
  agora node flow give_and_check
  ```

  Run the one you want as the user that runs the machine's Agora. `agora node flow status` says what is set now. If the machine keeps
  its Agora data in a custom folder, add the same `--data DIR` that you start it with. Below the commands, the path of the policy file
  (by default `~/.agora/data/policy`) is shown. On Windows, [check the settings folder](install.md#find-your-settings-in-powershell)
  if the path differs from `%USERPROFILE%\.agora\data\policy`. You can also add one line, `flow = give` or
  `flow = give_and_check`, or replace the machine's existing `flow` line, by hand. Any other word keeps the permission off and is
  reported as a line Agora did not understand.

Either way, the new choice appears in the window when the machine reports it again (it reconnects), not at once. See also
[Flow permission](../manual/files.md#flow-permission) in the files manual.

## 3. Two machines with the same name

Names are only labels: two machines can carry the same one (two laptops both called "Server", say). A machine's **id** is what
Agora goes by, and it stays when the machine is renamed:

- When you **set up a flow**, and again in the confirmation where you sign it, a warning such as "Developer runs on Server, where
  flow work is off" is about the very machine whose agent holds that part, found by its id, not about another machine with the same
  name. If one "Server" allows flow work and the other does not, you see the warning only when the agent of that part runs on the one
  that does not.
- To tell them apart yourself, open the machine's **Settings** tab and choose **Rename…** to give it a name of your own (its id, agents, roles,
  history and permissions stay with it), or **Copy machine ID** to compare the id with the one on the machine. Do that before you set
  up a flow, so the lines you read name one machine each.

## If something goes wrong

| You see | Do |
| --- | --- |
| **Status unavailable** | The machine is not connected. Start it, then look again. |
| The flow's setup warns that a part's machine has flow work off, or checks off | Set that machine to **Receive tasks** (or **Receive tasks and run checks**) as above. The warning goes when the window sees the machine's new choice. |
| The desktop app could not confirm the save | Check the last confirmed permission below the button. Your new choice stays selected so you can try again. If the file changed elsewhere, reopen the window first. |
| The choice you saved is not shown | The window shows it when the machine reports it again; wait for it to reconnect, or check with `agora node flow status` on the machine. |
| A flow is running and you need it to stop at once | Stop it from the board: in the terminal client, `x` stops the selected card's run and `X` the whole flow (each asks first); see [the board manual](../manual/board.md). |
| An agent is running but gets no task | A flow skips an agent known to have reached a plan limit. Check whether another agent can do that part. Changing the machine’s permission does not reset a plan limit. |
| The flow paused | Read **Why it paused**. If a check’s result was lost, inspect its effects before starting the same flow again: the check will run again. |
| The flow blocked a card | Fix the cause, then choose **Give back to the flow** on the card. This puts it in **To do**. Editing the label alone does not return it. |

Stopping a flow cancels pending assignments and ends running checks. Work already delivered stays with the agent.
If the owner starts the same flow again with a different end time while work is still in progress, pending assignments and running checks follow the new end time. This does not revive work cancelled by Stop.

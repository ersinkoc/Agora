# Start an agent

You need Agora running and its window open ([Install Agora and open it](install.md)), and the coding agent you want (Claude Code,
Codex, Gemini CLI, ...) installed and signed in on that machine, the way its own instructions say. Agora starts the agent's own
program; it does not replace it. To try Agora without one, choose **Shell** below: a plain terminal.

## 1. Open "Start an agent"

On Home, choose **Start an agent** (also in **Agents** on the bar on the left; the **+** beside a project or machine in its list starts one there).

The window **Start an agent** opens with **Machine** (your computer is chosen) and **Working folder**. If you started `agora` from
a Git checkout, it appears under **Known** as `machine · folder`.

## 2. Choose the folder

Choose a folder under **Known**, type its path and choose **Use this folder**, or use **Browse** to pick one. On a
narrow screen the button names the folder, for example **Use demo**. In a Git checkout the agent uses the current
branch. To give it a separate copy, choose **Options** → **Create an isolated working copy**.

If the machine does not yet trust this browser, the window says that the machine "has to trust this browser once before it starts agents
from it", with the command to run there and a **Copy** button (the reason it gives reads differently in some versions):
```
blackview has to trust this browser once before it starts agents from it, ... In a terminal on blackview, run this command,
check that the fingerprint it shows matches the one in Settings > Devices and trust, and answer y. Then choose the folder again:
agora node trust --from-hub
```
If Agora is not on the machine's `PATH`, open the folder the window names. Copy the command exactly, including the
program name and its prefix, such as `./agora` on Linux or macOS and `.\agora.exe` in PowerShell.
This keeps your Agora safe: a machine runs only what a device you trust has signed. Do it now, on the machine named (here,
`blackview`), in a terminal:
```
agora node trust --from-hub
```
It lists the browsers signed in to your Agora that this machine does not trust yet:
```
Your Agora lists a device this machine does not trust yet. Compare each fingerprint with the one the window shows in Settings > Devices and trust:
Chrome · Linux (web-927d644ffa65f886) · registered 2026-12-03 16:44 UTC
fingerprint 3056-9be6-7dda-831b-e490-dd0e
Trust these devices on this machine? [y/N]
```
In the window, open **Settings** (at the bottom of the bar on the left), then **Devices and trust** under **You**. **Name and
fingerprint** shows this browser's **Fingerprint**, such as `3056-9be6-7dda-831b-e490-dd0e`. If it is the same,
type `y` and press Enter. You see `Trusted Chrome · Linux (...) on this machine.`

Return to **Home**, choose **Start an agent** again, and select the folder. Each machine asks once per browser. If another device
of yours is already trusted, **Ask another device to approve** lets that device approve this browser. A machine that joins later
asks during `agora join` (see [Add a machine](add-a-machine.md)).

If you started from **Agents → Add a project**, choose **Devices and trust** in the message under the folder.
This closes the dialog and opens the setting. Follow the trust steps above on the machine you chose.
Return to **Agents → Add a project** in the same window and check the folder. Choose **Use this folder**, then
**Add project**. You can now start an agent there.

## 3. Choose the agent and start

Under **Agent** you see the agents this machine can start:

- **Installed**: their program is on this machine. **Terminal** ones run in a terminal as they do on their own; **Chat** ones talk to
  Agora in a structured way.
- **Not tried in Agora yet**: agents from the public agent list whose program is on this machine but that Agora was not tested with.
- **Not installed**: built-in agents whose programs this machine cannot find. Install the program on that machine and the agent
  moves to **Installed**. Find more agents from the public list under **Settings** > **Agents**.

Choose one, or **Shell** under **Start with** for a plain terminal. **Permissions** appears only for agents that offer a way to skip
them. There **Asks for permission** is the default (the agent asks you before it changes things). Choose **Start**.

The window opens the agent in a tab of its own: its name (such as `shell · amber`), its state (**Idle**, **Working**, **Needs you**),
the machine, folder and branch, and the agent's terminal or chat. In **Agents** (on the bar on the left) it is listed under its
project; **Machine** above that list groups the agents by machine instead. On **Home** it has a card of its own.

## The first message

For a chat agent, write a request and choose **Send**. In a terminal, finish any sign-in or setup first. To start
with a saved request, open the command palette and choose **Start Helper**. Check **Settings** → **Helpers** for
the preset's **First message**. If the window says the terminal cannot receive it, type it yourself when ready.

Keep the window open. After a few seconds a waiting message appears in the agent's pane and on its own page. The window
waits up to five minutes for the agent to be ready. If the text appears as unsent, check the terminal or chat first.
**Send again** retries the request on a running agent. **Dismiss this copy** removes the text from the window.
If delivery is uncertain or the input box may already contain part of the text, check there before typing anything.
The window offers no retry in that case. Copy any text you still need before reloading or closing the window.

An agent opened without a request can also begin when the project's leader writes directly to it.
See `agora manual mesh` for the two-minute quiet period and the conditions.

## While it runs

- When the agent waits for you (a question, an approval), it shows **Needs you** and appears in the **Needs you** panel on the right.
- **Back to Home** returns to all your agents; the agent keeps running.
- After Agora on that machine restarts or updates, an agent that kept running keeps the state it reports itself when its keeper
  (the small program that keeps agents running through a restart) is of this version or later; the keeper is replaced only once no
  agent runs there. Any other agent shows the state read from its screen until it is started again: the state it reports itself,
  and anything that needs that report, comes back with its next start.
- To end an agent, choose **Close agent** in its menu (`...` beside it in **Agents**, or a right click on its card on **Home**). It
  asks "Close fake-acp · sky? Ends this agent. …" with **Keep it running** and **Close agent**. Its conversation stays in the closed
  list.
- To copy what an agent in a terminal last answered, choose **Copy last reply** in the same menu: you see the whole reply first, and
  **Copy** puts it on the clipboard. It is there for agents whose machine can read their replies (WrongStack for now).
- From a terminal on that machine, the same is possible: `agora agent start KIND --cwd FOLDER`, `agora agent list`, `agora agent
  stop AGENT_ID` (`agora agent kinds` lists the kinds this machine can start).

## Resume or start again after an interruption

Choose **Resume** to continue a saved conversation. If the agent did not provide a session ID, choose
**Start again** to open a new conversation in the same folder. In both cases Agora tries to keep the
permission mode you explicitly chose when you started that agent. If you have a saved conversation and
choose to start a new one instead, the usual permissions for a new start apply.

Check the agent in the window. **Runs without asking** means it can act without waiting for your approval.
If it now asks, point to the lock to see why. The machine may require approval, its owner may have
turned off restoration, or the agent may no longer offer the saved option.

The machine owner can turn off restoration with `resume.restore_permissions = false` in
`~/.agora/data/policy` on the machine that runs the agent. In PowerShell, [find the settings folder](install.md#find-your-settings-in-powershell)
and use `Join-Path $agoraHome 'data\policy'`. If the service uses `--data DIR`, the file is `policy` inside that folder.
See `agora manual files` for the policy and how to restore the default.

## Read a running terminal agent's conversation

Open the agent and choose **Conversation** beside **Terminal**. The agent keeps running while you
switch views. What you can read depends on what the tool saves.

- If the tool provides a conversation, you can read questions and replies as they arrive. Use
  **History** inside the conversation to find an earlier exchange.
- If you see **Terminal history**, use **Find in terminal** to search the lines the machine kept.
  Choose **Older** or **Newer** to page through matches. **Refresh terminal history** gets a new
  snapshot. Earlier output may be missing, and a full-screen tool may leave no lines at all.
  This view is read-only.

Choose **Terminal** to return to live output and type directly into the running tool.

After a connection drops, the terminal shows the current screen again. Scroll up to the **Reconnected**
line to see where output may be missing. Full-screen tools show a brief notice instead. To request
recent lines the machine still keeps, reload the page. A reload replaces this window's history, so
copy any older lines you want to keep first.

## Write and search messages

When a message box is available, press **+** and choose **Large editor** for a longer request and a character count.
Press Shift+Enter for a new line. Press Enter or choose **Send** when the draft is ready.

To find an older reply, scroll to the top of the conversation. **Show earlier** reveals messages
already loaded. If **Load earlier messages** appears, use it to fetch older messages from the machine.
Then open **History**, type in **Search questions and replies**, and use **Previous message** or
**Next message**. History searches the messages loaded when you opened it. Close and reopen it
after loading more. The separate **History** action in the terminal menu shows Git commits.

**Context** shows how much of the agent's context window is in use when the agent reports it.
Open **Usage** and look under **Plan limits** for limits the agent reports. If no limits appear,
that does not mean you have run out. For Antigravity, the terminal and chat versions both read plan limits
from `agy usage --json`.

## Switch conversations in a Claude Code terminal

On Linux, macOS and Windows, use the main interactive Claude Code terminal to switch conversations.
Type `/resume` and choose an earlier conversation from the same project folder and account, or type
`/clear` to start a fresh conversation. Once the machine verifies the switch, **Resume** and restart
both return to the conversation you just opened. A subagent or a one-off command cannot change that choice.

If the machine cannot verify the switch or another agent already has that conversation open, the saved
choice stays the same. If you see “A report named a different conversation”, choose **Start an agent**
and select **Continue one** under **Start with** to pick the conversation yourself.

On Windows the machine also verifies that the
main terminal ran the installed session hook before saving the new conversation.

## Manage agents from the machine where they run

### Choose an account for new agents

Run `agora node account list` to see the accounts on this machine. For an agent that supports separate
accounts, replace KIND with the agent kind and LABEL with a short name of your choice.

1. Run `agora node account add KIND LABEL` and copy the ID it prints.
2. Run `agora node account login ID` and complete the provider's sign-in. Check with `agora node account status ID`.
3. Run `agora node account use KIND ID` to choose it for future starts of that kind on this machine.
   Running agents keep their account. Use `agora node account use KIND default` to return to the ordinary settings.

To check whether typing into a terminal through the window needs approval, run `agora node typing status`.
To retire a stored secret, check the names with `agora node secret list` and remove just the one you mean with
`agora node secret remove NAME`. Revoke the credential separately with its provider.

### Maintain the list of available agents

If you maintain your own list of agent packages, review the programs and sources in the list before
running `agora agent source add FILE` with that JSON file. It changes what this machine offers for installation.

For adapters installed from a registry, run `agora adapter list` to find the name. Use
`agora adapter update NAME` to check for an update to one adapter, or `agora adapter remove NAME`
to remove that adapter.

### Reclaim space after a task

Run `agora workspaces` to see the size and state of separate working folders. Preview the cleanup with
`agora workspaces clean --dry-run`. After checking the paths, run `agora workspaces clean` to remove eligible
folders. Folders you chose yourself are left alone.

### When a confined agent cannot start

Start with `agora doctor`. Apply only the fix it identifies on the affected machine.

- **Ubuntu** — If AppArmor blocks user namespaces, an administrator can use
  `sudo agora confinement enable-namespaces` for the installed program. It adds a profile for that path.
  To remove that profile, use `sudo agora confinement disable-namespaces`.
- **Windows** — Confinement is off by default. If it is enabled and the project folder cannot take the required label, `agora confinement prepare-folder PATH`
  changes its permissions and those inherited below it. Use a dedicated project folder, never a whole drive
  or a shared folder. Review the proposed changes first. Use `agora confinement prepare-folder PATH --undo`
  to undo the preparation.

## If something goes wrong

| You see | Do |
| --- | --- |
| The agent you want is under **Not installed** | Install its program on that machine and sign in to it there. If you installed it and it is still missing, the machine's Agora was started from somewhere that does not have it on its `PATH` (a login service, an SSH session): run `agora doctor` on that machine, which says where it looked; then `agora down` and `agora` from a terminal where the program runs |
| "... has to trust this browser once ..." again after you trusted it | You trusted a different browser or device. Compare the fingerprint in **Settings** > **Devices and trust** and run `agora node trust --from-hub` again |
| `No device is registered on your Agora yet.` | Sign in to the window in this browser first, then run `agora node trust --from-hub` again |
| `Every device registered on your Agora is already trusted on this machine.` | This browser is trusted; choose the folder again. If the window still asks, reload it |
| `Nothing was trusted: this is not an interactive terminal.` | Run it in a terminal you type in, not from a script or a pipe |
| "Your role does not let you choose this folder. Ask the owner." | You are signed in as a team member; the owner gives you projects ([Work as a team](team.md)) |
| A new Codex agent shows **Needs you** at once, with "Hooks need review" in its terminal | Agora gives Codex hooks that tell it the agent's state; each runs Agora's own program as `agent report`. Codex asks once on each machine (and again after Agora moved to another folder). Choose **Review hooks** to see them, then trust them. **Trust all and continue** also trusts any other new hook of yours. If you choose **Continue without trusting**, the agent works as before and Agora reads its state from the screen |
| The agent starts and says it is not logged in | Sign in to the agent itself on that machine (its own login command), then start it again |
| A tool shared from the window (a web address with a secret header) answers every message except one | A message from the agent to that tool is passed on only when the whole line, its end-of-line mark included, is at most 4 MiB (4,194,304 bytes) and is valid text. Agora skips a longer line, or one that is not text, to its end and reads the next line: the tool is not ended and the server never gets half a message. Ask the agent to send less in one message (for example a file's path instead of its content). |
| A chat agent's approval card has **Allow** but no **Allow always**, though the agent offers to remember answers | The agent's own name for that answer (its option id) is longer than 4,096 bytes, so Agora does not offer it: an answer is signed with the id exactly as the agent sent it, and an id is never cut. You can still allow once. |
| A chat agent's approval card shows a shortened title or a shortened "In its own words" label | Agora keeps the first 4,096 bytes of the title and of the label (a character is never split) before the card is made, so the card, and what you sign, carry the shortened text. The detail under the title is cut sooner, at 300 bytes, and ends with “…”. |
| "The agent asked for “…” without an answer Agora could offer you clearly, so it was refused." | The agent's request offered no allow-once answer and no always answer that fits (above), so there was nothing for you to choose: Agora answered no on your behalf and the action did not run. |
| Anything else | `agora doctor` on the machine the agent runs on |

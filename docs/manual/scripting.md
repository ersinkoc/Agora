# Scripting: drive agents from a shell

Agora runs a **node** on each machine. The node starts **agents** (coding tools) in folders and keeps them running. The commands
here talk to the node on this machine through its control socket: `node.sock` in the Agora folder (`$AGORA_HOME`, else `~/.agora`).
Use `--socket PATH` on commands that list it, such as `agora agent list --socket PATH`.
`agora status` checks the machine's configured services. The `wing` command runs the same program; `wing run` is `agora wing run`. If `wing` is missing after an update, type `agora update` once more in a terminal. The older word `node` stays a permanent alias for `wing`: `agora node run` is `agora wing run`.

Only the person's own user can use the control socket, from their own shell. A confined agent cannot open it. An agent that runs
inside Agora talks to other agents through the mesh tools instead: see `agora manual mesh`.

## Garbled letters in PowerShell

If Turkish letters look right on screen but wrong when `agora status` is piped into `Set-Content -Encoding utf8 out.txt`,
run `[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)` in that PowerShell session and try again.
Agora writes UTF-8. On code pages 857 and 1254 PowerShell can read it as another encoding.
This also affects `agora status` redirected with `> out.txt` in Windows PowerShell 5.1.

## A lost key in Git Bash

On Windows, the interactive shell of Git for Windows (Git Bash, `sh`) can lose the first key you type after its window changes size.
Git Bash itself drops the key, not Agora: typed straight into a terminal with nothing of Agora's in between, it lost the first key after
about one resize in four, while `cmd.exe` and Agora's own path lost none. If a command then fails with a missing first letter, type it again.

A machine added earlier may not start its service when you log in. If you want it to start by itself, check `agora status` or `agora doctor` and run `agora service install` on that machine when they say setup is needed.

## What is there

```sh
agora status
agora agent kinds
agora agent list
```

- `agora status` says whether the hub and the node that `agora` set up on this machine are running.
  It can also detect a hub you started by hand at the usual address or a node you started in this machine's usual folder.
  It names both the hub address the machine is connected to and the one it is set up to use, and says when a restart is needed to switch.
- `agora agent kinds` prints one line per kind this node can start: `KIND<TAB>NAME<TAB>FOUND`, where FOUND is `installed` or
  `missing`. A fourth column may follow: `downloads` for an installed kind whose agent is downloaded at its first start (only the
  package runner, such as `npx`, is on this machine), or for a missing kind the folder off the `PATH` that holds its program.
- `agora agent list` prints one line per agent: `AGENT_ID<TAB>KIND<TAB>STATE<TAB>RUN`, where RUN is `running` or `stopped`. After
  the node restarted, an agent it found interrupted has `interrupted` in the fourth column and a fifth: `still-running`, `resume` or
  `start-again`. When there are no agents, it prints a sentence instead of nothing; a script tells the two apart by checking for a tab in each line.
- A state is one of these words: `working`, `blocked` (it waits for the person), `idle`, `done`, `unknown`.

## The first message in the window

For a chat agent, write a request and choose **Send**. In a terminal, finish signing in and wait for an empty input
box. To save a first message for an agent with a chat view, open **Settings → Helpers**. Choose **Edit** next to
the helper or **Copy** for a built-in helper. Fill in **First message** and choose **Save**.
In the command palette, **Start Helper** starts the default helper. To start another one, search for its name and choose **Start NAME**.

- Keep this window open. After a few seconds the agent's pane and page show that the message is waiting. The window
  waits up to five minutes for the agent to be ready.
- If the message was not sent, you can copy the text. **Send again** retries on a running agent.
  **Dismiss this copy** clears the text from this window.
- If the agent may already have the message or part of it, check the terminal or conversation first. There is no
  retry button in that case. Copy any text you need before reloading or closing the window.

If you started a terminal agent without giving it any work, a direct message from the project's leader can start its
first turn. Run `agora manual mesh` for the conditions.

## Start, prompt, wait, stop

```sh
agora agent start codex --cwd /home/me/src/app
agora agent start claude-code --cwd /home/me/src/app --worktree --setting effort=high
agora agent start codex --cwd /home/me/src/app --option skip-permissions --prompt "fix the failing test"
agora agent prompt agent-1 "fix the failing test" --wait --timeout 600
agora agent wait agent-1 --until blocked,idle --timeout 60
agora agent stop agent-1
agora agent resume agent-1
agora agent resume agent-1 --again
```

- `agora agent start KIND` starts an agent in `--cwd` (default: the current folder). `--worktree` gives it a new git worktree of
  that folder. `--setting ID=VALUE` sets a launch setting the kind declares (for example `model` or `effort`); the node refuses one
  the kind does not declare. `--option ID` starts it with a launch option the kind declares, for example `skip-permissions` (the agent
  then acts without asking); naming it on the command line is the confirmation, and the machine's `skip_permissions` policy still
  decides: `forbid` refuses it, `confined_only` allows it only for a confined agent. `--prompt TEXT` sends the agent its first
  instruction once it is ready, waiting at most 2 minutes for that (it says so on stderr while it waits). It prints a sentence with
  the new agent id; `agora agent list` shows the id as data. When the agent started but its first instruction could not be sent, it
  still exits with 0 and names the running agent on stderr. Do not start a second agent. Check the conversation and the
  terminal first. If part of the text is already in the input box, finish it there. Use `agora agent prompt` only if the
  message did not arrive and the box is empty.
- `agora agent prompt AGENT_ID TEXT` sends the text as the agent's next prompt. With `--wait` it waits until the agent leaves
  `working`. An agent in `blocked` is not sent the prompt: the command exits with 6. `--force` sends it anyway (for example to type
  the answer to a terminal agent's question).
- `agora agent wait AGENT_ID` returns as soon as the agent is in one of the `--until` states (`working`, `blocked`, `idle`, `done`;
  `exited` waits only for its end). Without `--until` it waits for `idle,done,blocked`.
- Both print `AGENT_ID<TAB>STATE` on stdout (`exited` when its process ended). They say why on stderr when it is not a plain end.
- `agora agent stop AGENT_ID` stops the agent and its process group. On Linux, by default, after two seconds it also
  ends helpers still in the agent's scope, even those started with `setsid` or `nohup`. WrongStack and WrongStack ACP
  skip this last step to keep helpers serving other clients alive. A detached helper used only by the stopped agent
  can also remain. Run shared helpers outside the agent's scope in their own unit. Windows always ends the whole job.
  macOS has no Linux scope cleanup step.
  If the service was killed and an agent is still running, Stop can name the process for you to end.
- In the terminal client, stopping an agent that started helpers asks whether those helpers should stop too.
  Press lowercase `n` within 30 seconds to keep them running. Any other key, or no answer, stops them too.
- `agora agent resume AGENT_ID` continues the agent's last conversation in the same folder. `--again` starts a new conversation
  there instead. It also brings back an agent you stopped yourself, for as long as the machine still keeps it (14 days).
- `agora agent pause --all` prepares this machine for a restart. It shows who will be paused, asks, tells the agents to save their
  work, and stops them once all are ready. `--project ID` does the same for one project. The agents get 5 minutes, or `--minutes N`
  (up to 120). If some are not ready then, it asks whether to wait longer, stop them anyway or cancel. `--yes` skips only the first
  question. Without a terminal the late question waits for an answer elsewhere, and after an hour the pause is cancelled.
  The command ends with 0 only when every agent is paused.
- `agora agent resume --paused` requests resumption of all paused agents on this machine, including other projects.
  Check `agora agent list` to see which restarted. With `--after-restart go-on` on the pause they go on
  by themselves once Agora runs again. In the window the same is on the machine's **Updates** tab: **Pause all agents…**.

For `--cwd`, give a folder you can open on this machine. Use each supported `--setting` ID once. On a prompt,
`--wait --timeout 120` waits up to 120 seconds for the reply. Omit `--timeout` if you do not wait. For workspace
cleanup, give an age with a unit, such as `--older-than 7d`, `12h` or `30m`.

If you make the folder a Git repository, you can still resume the conversation. The same applies when you add the first
remote to a repository with the same root commit. The agent stays in its original project. A new agent in the same folder
uses the repository's project. If the root commit or an existing remote changes, start a new agent there.

After the local service restarts, a helper agent that could not come back because its parent was not running waits for that same parent. If the parent starts or resumes within an hour of the restart, the service tries the helper once more under the current resume policy.

If an agent did not come back after a restart, look at its row in the window. When the machine gives a reason, you can
see whether it tried and failed, had no conversation to continue or left the choice to you. **Resume** continues the
conversation. **Start again** opens a new one in the same folder.

If a machine has used all its terminals, starting another agent says so. Free a terminal or wait for another program to end; macOS allows 511 terminals in all.

When the local service is running but does not answer, commands wait up to 15 seconds and say so. If `agora down` cannot stop it, the command names the process to end by hand.

Exit codes of `prompt --wait` and `wait`:

| Code | Meaning |
| --- | --- |
| 0 | idle or done, or working when `--until` asked for it; a wait that ends in blocked returns 3 and one that ends in exited 4, also when `--until` asked for them |
| 1 | an error: no node, an unknown agent, a refusal from the node |
| 2 | a usage error |
| 3 | blocked: the agent needs the person |
| 4 | exited: stopped, crashed, restarted, interrupted or no longer listed |
| 5 | `--timeout` ran out |
| 6 | the prompt was not sent, because the agent is blocked |

## Attach to a running terminal

Run `agora agent list` on the machine hosting the agent. In an interactive terminal, run
`agora terminal attach AGENT_ID` with the ID of a running terminal agent. The terminal resizes
to match yours. Your keystrokes go to the agent. Press Ctrl+] to detach and leave it running.
To search earlier output in the window, see "Read a running terminal agent's conversation" in docs/guides/add-an-agent.md.

In the web window, if you type while waiting for permission and the waiting keys fill the buffer, the window
keeps only the beginning. After permission arrives, check the terminal before typing the missing part.

## Remove saved chat history

**This deletes the saved chat transcripts for every agent on this machine in the selected data folder.**
Use `agora history purge` only if you intend to remove them all. The default location is
`data/transcripts` under the folder described in `agora manual files`. If you started the node
with `agora wing run --data DIR`, use `agora history purge --data DIR` with that same folder.
The running node can save later messages again.

## Watch every change

```sh
agora events --json --agent agent-1
agora events --json
```

`agora events` prints a line for each agent when it starts (`present`), then one per change: `added`, `state`, `exited`,
`running`, `restarted`, `interrupted`, `removed`. With `--json` each line is one object with `event`, `agent_id`, `kind`, `state`,
`running`, `restarts`, `time_ms` and, for `state`, `previous`. It runs until it is stopped, exits with 1 when the node goes away, and
with 0 when its reader went away, which it notices at its next line: piped into `head -1` it prints one line and ends at the next change.

## What to know

- These commands ask the node for its agent list every 200 ms. A state that lasted less than that may not be seen, and `events`
  lines have no sequence numbers.
- After a prompt, an agent that still shows its earlier state counts as finished after 5 s. An agent whose state Agora cannot tell
  (`unknown`) is waited for until it shows one, so give such a wait a `--timeout`.
- Ids, states and the columns above are fixed words. Sentences follow the person's language (`AGORA_LANG`, then `LC_ALL`,
  `LC_MESSAGES`, `LANG`); `AGORA_LANG=en` gives English.
- Answering an agent's request (Allow, Deny) is never a command: the person answers it on a device they trust.

A helper launched by another agent keeps its account if Agora restarts immediately after launch.

## Other commands

```sh
agora doctor
agora agent explain claude-code --file screen.txt --size 120x40
agora manual files
```

- `agora doctor` checks this machine: terminals, git, the data folder, the node, the agent kinds, the policy file and the
  certificates.
- `agora agent explain KIND --file SCREEN` replays a captured terminal screen and says which rule of the kind's manifest decides its
  state, and why each other rule did not. It needs no node.
- Run `agora --help` for the command list, and put `--help` after a command's name (for example `agora join --help`) for the
  usage of that command. An unknown command points to `agora --help` and exits with code 2; invalid arguments to a known command
  print its usage on stderr and also exit with code 2. `agora agent prompt --help` prints its usage on stdout and exits with code 0.
  After an agent ID, `--help` and `-h` are prompt text sent to that agent.

## Example

Give an agent a task and check how it ended.

In PowerShell use `$LASTEXITCODE` for the exit code. `$?` only tells you whether the command succeeded.

```powershell
agora agent prompt agent-1 "run the tests and fix what fails" --wait --timeout 1800
switch ($LASTEXITCODE) {
    0 { "Done." }
    3 { "The agent needs you." }
    5 { "The 30-minute wait ended." }
    default { "See the message above." }
}
```

In Bash or sh, use this form.

```sh
rc=0
agora agent prompt agent-1 "run the tests and fix what fails" --wait --timeout 1800 || rc=$?
case $rc in
  0) echo "done" ;;
  3) echo "it needs you" ;;
  5) echo "still working after 30 minutes" ;;
  *) echo "see the message above" ;;
esac
```

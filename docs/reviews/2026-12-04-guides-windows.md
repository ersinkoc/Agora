# The guides on Windows, tried as a newcomer, 2026-12-04 (roadmap M4.6, t-934)

An agent session (Claude Code, agent-73) on WHITE (Windows 11 Pro 26300, PowerShell 7) followed four guides as written on `main` at
`72f248496`: [Install Agora and open it](../guides/install.md), [Start an agent](../guides/add-an-agent.md),
[Add a machine](../guides/add-a-machine.md) and [The task board](../guides/board.md). It used the release the guides follow,
**0.3.53**, from the installer.

How it was run, and where that differs from a person:

- **Kept apart from the machine's own Agora:**
  - Everything ran in a scratch folder with its own `AGORA_HOME`. The machine's own node, its `agora.exe` and its agents were not
    touched.
  - The installer ran with `-Dir <scratch>` `-NoModifyPath` `-NoService`. The guide's one-liner (`irm … | iex`) takes no
    parameters, so the downloaded script was called as a script block with them.
  - The hub used the default port, 7443, which nothing else uses on this machine.
  - "Start Agora when you log in?" was answered **n**.
- **A terminal driven by a program.** `agora` sets a machine up only in a real terminal. It refuses a pipe and says to run it in a
  terminal. So each interactive command ran in a pseudo console (ConPTY), and the answers were typed into it.
- **A browser of its own.** The window was opened in a separate headless Chromium with an empty profile, never the person's
  browser, so no certificate exception was added anywhere. `AGORA_NO_BROWSER` made `agora` print the sign-in address instead of
  opening it.
- **The second machine was this same computer.** It was a second scratch `AGORA_HOME` that joined over `127.0.0.1`. That skips
  step 1 of Add a machine (listening on the network) and the Windows Firewall prompt, and makes both machines carry this
  computer's name.
- **No real coding agent.** The board needs an agent that uses Agora's tools. The repository's fake agent
  (`agora-fake-agent --acp`, added as a kind in the scratch manifests folder) stood in for one: told `mcp task_create {...}`, it
  calls the board tool as a coding agent would. No account was used.

**Result:**

- Almost every step said and did what the guide says.
- **Product problems, sent to agent-113:**
  1. A browser cannot show the fingerprint that install step 3 asks to compare.
  2. The hub's record stays refused after the browser is trusted, until a restart.
  6. `agora hub task-review enable` reports success for a board kept on one machine, and nothing changes.
- **Wording fixes in the guides:**
  3. Only a git checkout is offered under **Known folders**.
  4. The **Not installed** group lists only built-in kinds whose program is missing.
  5. On Windows `agora down` no longer stops the agents.

## Install Agora and open it

| Step | What happened | Result |
|---|---|---|
| 1 | `Downloading agora 0.3.53 for x86_64-pc-windows-msvc`, `Checksum and release signature verified`, `Installed …\agora.exe (Agora 0.3.53)`. It also printed `note: another agora is at …\Programs\Agora\agora.exe; whichever folder comes first in PATH wins`: a useful line, not in the guide. The user PATH was not changed (`-NoModifyPath`). | ok |
| 2 | Word for word as the guide: the three choices, `Let other machines of yours connect? [y/N]`, `Bring agents back by themselves after a restart? [Y/n]`, `Saved in …\machine.toml.`, `Starting the hub…`, `Starting the node…`, `Start Agora when you log in? [Y/n]`. Then `Open this address in your browser to sign in (it works once, for 10 minutes; …)`. After **n** it says `Agora will not start by itself when you log in. agora service install sets that up whenever you want.` | ok |
| 3.1 | The browser refuses the certificate (`ERR_CERT_AUTHORITY_INVALID`), as the guide says it warns. But the fingerprint cannot be compared there. The hub sends only its own certificate (`CN=localhost`, SHA-256 `23:21:9B:…`), not the CA's, so a browser's certificate viewer shows that one. `agora hub fingerprint` prints the CA's (`A3:6D:A6:…`), which is in `hub/ca.pem` and never reaches the browser. Finding 1. | no |
| 3.2 | The card "Confirm your Agora's address" shows the name, this computer's name with port 7443, and the CA fingerprint, which does match `agora hub fingerprint`. **Confirm** closes it. It is the one place where the guide's comparison works. See finding 2 for what this signature does next. | ok |
| 3.3 | Home: "Your machines are ready. Start the first agent." with **Start an agent** and **Add a machine**; WHITE on the left with a green dot ([01](../screenshots/guides-windows-2026-12/01-home-signed-in.png)). | ok |
| Every day | `agora status` lists the hub and node, their versions, addresses and logs. `agora doctor` ends with "Everything Agora needs is in place." `agora down`, then `agora` restarts both. But on Windows `agora down` says `2 agents keep running. agora brings them back`, and they did come back, while the guide says that on Windows they stop with it. Finding 5. | no (doc) |

## Start an agent

| Step | What happened | Result |
|---|---|---|
| 1 | **Start an agent** opens with **Machine** and **Working folder**, but no **Known folders** ([02](../screenshots/guides-windows-2026-12/02-start-no-known-folders.png)). The folder `agora` was typed in was an empty folder, not a git checkout, and only a git checkout is offered right away (`frontdoor.rs`: "Only a git checkout is offered as a project right away"). Typing the path and **Use this folder** worked. Finding 3. | no (doc) |
| 2 | The red request is word for word the guide's: "WHITE has to trust this browser once …", with `agora node trust --from-hub` and **Copy** ([03](../screenshots/guides-windows-2026-12/03-trust-this-browser.png)). The command listed `Chrome · Windows (web-…)` with the fingerprint shown in **Settings** > **This device**, and `y` gave `Trusted Chrome · Windows (…) on this machine.` | ok |
| 3 | **Agent** lists **Installed** (Terminal and Chat kinds) and **Untested** ([04](../screenshots/guides-windows-2026-12/04-agent-list.png)). No **Not installed** group appears. That group lists only built-in kinds whose program is missing (`StartKinds.tsx`), and every built-in kind is installed on this machine. Registry agents whose program is missing are listed only in Settings > Agents, under "Add an agent" (here 14; `agora doctor`: 40 registry agents known, 26 find their program). Finding 4. **Shell**, then **Start**: a tab `shell · violet`, **Idle**, WHITE, the folder, and the `cmd` prompt in that folder ([05](../screenshots/guides-windows-2026-12/05-shell-tab.png)). | ok, finding 4 |

## Add a machine

| Step | What happened | Result |
|---|---|---|
| 1 | Skipped: the new machine was on the same computer. `agora pair open` said exactly what the guide quotes: the hub listens on this computer only, this computer's addresses, `agora --listen ADDRESS:7443`. It also added that another Agora on this same computer can join with `agora join 127.0.0.1:7443`. | ok |
| 2 | `Your hub is open for new machines for 10 minutes.`, the fingerprint in groups of four, `Waiting for a machine.` | ok |
| 3 | `agora join` alone: `No hub that is open for new machines answered. … Or give its address`, as the guide's table expects for a hub that listens on this computer only. `agora join 127.0.0.1:7443` went straight to `Number 306-633. … Waiting for the owner...`, with no fingerprint question: the guide shows that question only for a hub found by search. | ok |
| 4 | The hub's terminal showed the same number and `Approve it? [y/N]`. An answer typed at once was refused: `That key came too soon after the question to be an answer. Look at both numbers, then answer.` That is a good guard, not in the guide. Then: `Approved. "white2" is joining.` On the new machine: `Joined. This machine is "white2". …`, then the offer to trust the browser, as in the guide. Before `--id white2`, the hub asked `A machine named "white" has already joined. Replace it?`, which the guide's table covers. It was left unanswered, and nothing was replaced. | ok |
| 5 | `agora` on the new machine asked `Bring agents back …? [Y/n]`, started the node and opened the hub's panel at `http://127.0.0.1:7480/`. A code from `agora hub login` on the hub's machine signed a second browser in there. Both machines show **Online** ([06](../screenshots/guides-windows-2026-12/06-two-machines.png)). The left list tells them apart by id (`white`, `white2`), but the Fleet cards both read "WHITE": only a same-computer test meets this. | ok |

## The task board

| Step | What happened | Result |
|---|---|---|
| 1 | The fake agent created two tasks with `task_create`. | ok (stand-in) |
| 2 | **Projects** in the rail lists `proj · One machine · 2 tasks`. The project opens on **Tasks** with **Backlog** (2, each with **Give to an agent**), **Doing** "Nothing in progress.", **Done** "Nothing finished yet.", the filter, **Added**/**Newest**/**A–Z** and **Column**/**Agent**. | ok |
| 3 | **Give to an agent** lists the running fake agent, **Start Helper for this task** and **Start a new agent for this task** ([07](../screenshots/guides-windows-2026-12/07-give-to-an-agent.png)). After choosing the agent, the window names the agent, kind, machine and project and offers **Give the task**. That is the guide's check, though it does not read "Give this task to …?". The card moved to **Doing** with the agent and its state ([08](../screenshots/guides-windows-2026-12/08-doing.png)). | ok |
| 4 | After `task_complete` the card moved to **Done** with the agent's name and machine ([09](../screenshots/guides-windows-2026-12/09-done.png)). | ok |
| 4, Review | **Workspaces** shows **Project identity** `folder:white:…\proj` ([10](../screenshots/guides-windows-2026-12/10-project-identity.png)). `agora hub task-review enable folder:white:…\proj` answered `Review will be used for the shared board of folder:white:…` and exited 0. The board, reloaded right after, still had Backlog, Doing and Done only ([11](../screenshots/guides-windows-2026-12/11-no-review-column.png)). No task was completed after the command, so whether a report would then wait in Review was not seen. Finding 6. | no |

## Findings

1. **A browser cannot show the fingerprint that install step 3 asks to compare.**
   - The hub's TLS handshake carries only the server certificate. The browser's warning and certificate viewer show its
     fingerprint, which changes when the certificate renews.
   - `agora hub fingerprint` prints the CA's, which a browser never receives. The comparison as written cannot succeed.
   - The "Confirm your Agora's address" card does show the CA fingerprint, but only after the warning was accepted.
   - Suggested: send the CA certificate in the chain, so the viewer shows it as the issuer. Or say in the guide to compare in that
     card, and to accept the warning only for `localhost` on this computer.
   - Not Windows-only.
2. **The hub's record stays refused after the browser is trusted, until a restart.**
   - Install step 3 has the person **Confirm** the address card, which signs the hub's record with this browser. That comes before
     Start an agent step 2 trusts the browser, so the node refuses the record.
   - After `agora node trust --from-hub` trusted that very device, `agora status` and `agora doctor` still said the record "is
     signed by device web-…, which this machine does not trust", and told the person to run `agora node trust --from-hub`. Doing so
     only listed other devices: the advice goes in a circle.
   - `agora down` and `agora` fixed it (`hub record: … confirmed by your device web-…`).
   - Suggested: the node takes the hub's record again when it trusts a new device. Every newcomer who follows the guides in order
     meets this state. A joined machine trusts during `agora join` and did not.
3. **Only a git checkout is offered under Known folders.**
   - Start an agent step 1 says the folder `agora` was typed in shows under **Known folders**. That is so only for a git checkout.
   - Suggested wording for install step 2: "Go to the folder of a project (a git checkout) …", and in Start an agent step 1: "if it
     is a git checkout; any other folder: type its path or **Browse folders**".
4. **The Not installed group lists only built-in kinds whose program is missing.**
   - Start an agent step 3 describes **Not installed** as "agents Agora knows whose program this machine cannot find".
   - The window lists there only the built-in kinds; registry agents whose program is missing appear only in Settings > Agents. On a
     machine with every built-in agent installed, as here, the group is absent.
   - Suggested wording: "Not installed: Agora's own agents whose program this machine cannot find. More agents, from the public
     list, are in Settings > Agents."
5. **On Windows `agora down` no longer stops the agents.**
   - The holder keeps them (M2.6, since 0.3.45), and `agora down` says so ("`agora` brings them back; `agora down --agents` stops
     them").
   - The guide's Every day section still says that on Windows they stop with it.
   - Suggested: drop the Windows exception and mention `agora down --agents`.
6. **`agora hub task-review enable` reports success for a board kept on one machine.**
   - The board guide sends the person to **Workspaces** > **Project identity**, which also shows a value for a folder board.
   - Given that value, the hub command says Review "will be used for the shared board" of that folder identity and exits 0. The
     board, reloaded right after, showed no Review column: that board is kept on one machine, and its Review is set in the node
     policy. Not seen: whether a task completed after the command would wait in Review.
   - Suggested: the command refuses a folder identity (or any project with no shared board) and points to the local Review setup.
     The guide's step 4 then needs no extra warning.

Notes, no change asked:

- Home's hint reads `agora agent start codex --cwd /path/to/project`, a Linux path, on Windows.
- The address card proposes this computer's name with port 7443 for a hub that listens on `127.0.0.1` only and whose certificate
  names `localhost`.
  Other machines could not use that address until `agora --listen`. The guide's "Confirm" is still harmless.
- Copying the sign-in address from the terminal works. A person in a real terminal gets the browser opened for them instead.

## Not tried

- [Work as a team](../guides/team.md) and [Reach your Agora from a phone or another city](../guides/remote-hub.md): not in this
  task.
- The other path of several steps:
  - pairing in the window (**Add a machine** > **Allow a new machine to join**, **Review**, **Numbers match…**);
  - **Browse folders**;
  - **Start Helper for this task** and **Start a new agent for this task**;
  - Review's **Read report**, **Accept** and **Return to Backlog**.
- "Open a new terminal so that `agora` is found" (install step 1): the commands ran from the scratch folder by full path or on a
  PATH set for the run, never at a fresh PowerShell prompt.
- The Windows Firewall prompt: there was no network listener.
- A real coding agent on the board.
- The guides in Windows PowerShell 5.1.

## Guide corrections (t-2418)

[Install Agora and open it](../guides/install.md) now puts the CA fingerprint comparison in the address confirmation card and
explains `agora down --agents` on Windows. The install guide and [Start an agent](../guides/add-an-agent.md) describe which
folders appear under **Known folders** and how to choose other folders. Start an agent also describes the **Not installed** group
and points to **Settings** > **Agents** for the public list. The CA certificate chain and the example path on Home are listed in
[Follow-ups](../backlog/follow-ups.md). See the guide changes in
[`1a518e36d`](https://github.com/ersinkoc/Agora/commit/1a518e36d91ee1903ef939bf3c55aef9c862ade9).

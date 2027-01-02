# Changelog

Each release lists what a person using Agora can now do. The reasons are in `docs/adr/`; the state of every task is in `docs/backlog/`. Changes since the last release not listed under Next yet are in `changelog.d/`, one file each; the release folds them in.

## Next

_Nothing yet._

## 0.3.116

### In short
- On a project with very many tasks, typing into a terminal no longer hangs for a moment when a task changes, and the machine that runs your Agora needs far less memory.
- An agent whose turn is over while programs it started still work says "Idle · busy in the background" instead of looking as if it did nothing.
- On a phone, a waiting request stands once, with its buttons, and steps back to one line while you write.
- Every page of the window has the same edges, and what follows its title starts at one height.
- A new browser no longer starts with red text: the window says how a machine comes to trust it, and goes on by itself.
- A part of the window that does not load no longer empties the whole window, and what you type while the connection is dead no longer disappears without a word.
- A laptop rests better while its agents wait.
- A backup says what you have to keep with it, and a restored one never uses a lost task's number again.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows. Update every machine before you set up a flow that works on several tasks at once, above all if it runs checks.
- If a script of yours waits for `agora hub` to end: an address in use now ends it with code 74.
- If you go back to 0.3.115 by hand on Windows and keep your agents running, start the Claude Code agents there anew afterwards: the older version does not know their new way of reporting.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it. An older copy that takes over does not yet hold tasks with missing changes for you.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- If a flow is running, let its check finish before you update the machine that runs your Agora. A check that is running just then can lose its result: the flow pauses and says so. Look at what the check has already done before you start the flow again: the check then runs once more.
- After a restart, look at the Flow page for tasks that wait or are paused: a notice to the leader may not arrive.
- Coming from 0.3.111 or older: if a flow of yours gives an accepted task to an agent, or moves a task away right after giving it, it keeps running after the update but cannot be started again as it stands: change that step before you stop or change it.
- Coming from 0.3.111 or older: the ready-made flows changed. One you set up earlier works as before until you set it up again.
- After a machine restarted, an agent that you resumed may need its role once more before you set up a flow: Set up a flow says so and has the button for it.
- Coming from 0.3.104 or older: after the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- The desktop app has not been looked at on a screen for this release.
- Windows confinement and the job runner stay off by default.
- On Windows, the first key typed in a Git Bash terminal after it changes its size can be lost. This version does not change that.
- **Coming from 0.3.101 or older:** in a project whose folder is on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.
- 0.3.115 said that the memory of one machine that runs Agora for everyone had grown to about 1 GB after 16 hours. This version uses much less in our tests with many tasks. Whether that was the whole cause, only a longer run will show.

### Agents and conversations
- An agent whose turn is over while programs it started still work now says "Idle · busy in the background" instead of plain "Idle", and the foot of the window counts such agents.
- On a machine with many cores, the window now hears within seconds that an idle agent's programs are working, not up to a minute later.
- An agent that builds or runs tests shows the processor use it really has. Before, the use of each short program was forgotten as soon as it ended, and a command the agent started under its own memory limit was not counted at all, so a busy agent could look idle.
- On Linux, an agent that kept running through an update shows again what it left running, and all it uses is counted.
- A conversation marks only the turn that needs your answer as waiting for you. Stop turn says “Stopping…” immediately, and a failed stop's message clears when that turn ends or another begins.
- When an agent answers a queued message immediately, the reply stays below its question without a reload.
- An agent you close with Ctrl-D or Ctrl-C in its terminal stays closed when new messages arrive.
- When a laptop changes its network, typing into a terminal no longer disappears without a word: after a few seconds without an answer the terminal says that what you typed may not have arrived, and the window looks for a working connection sooner.
- Reloading an agent's page while its machine does not answer no longer leaves an empty terminal without a word: after five seconds it says that the machine did not answer in time, and clears that line once the screen arrives.
- A project's Overview and a task's card and details no longer say "Working" of an agent whose machine is offline; they say that its machine is away.
- **A machine that cannot open more files says so at every step of a start.** An agent's start could fail with "Something went wrong" there when the last file was taken by one of its later steps.
- Reminders about uncommitted work could stay silent when a shared folder took more than half a second to answer. A slow drive now gets another chance on the next rounds, with a wait of up to three seconds.
- On Linux, stopping an agent of an Agora that another agent runs no longer ends that other agent as well.
- On Windows, Claude Code waits less before and after each tool call of an agent that Agora started: its report to Agora now starts without Git Bash in between, about 0.05 s less each time on the machine it was measured on. It applies to agents started after the update, with Claude Code 2.1.358 or later.
- While agents are being paused, **Wait 5 more minutes** pressed right after **Stop now** is kept: the agents are not stopped a moment later all the same.

### Tasks, flows and projects
- On a project with very many tasks, typing into a terminal no longer hangs for a moment when an agent takes, returns or changes a task: your Agora now stores only the tasks that changed.
- A project with very many tasks uses less memory on your Agora: reading, taking, or returning a task no longer copies the whole board several times over, and neither does opening a window.
- After Agora starts, the first change of a very large task list holds other work up for about a third less time.
- A task no longer stays with an agent that never heard of it when the machine's service ends while it waits for the board's answer. The next start gives the task back.
- Fixed: giving a task right after its board became shared could be refused with "This task is no longer on the board."
- The empty Flow page explains the next step for the project's machines, including where to manage flow permission.
- In flow setup, owners can give an available agent a team role and choose that agent for a part. Manage opens the machine's flow permission without leaving the Flow page.
- When a reviewer leaves without a report or a reason, both cards now show that the flow is waiting for another reviewer. The leader hears about it after ten minutes.
- When a task that a flow gives is not sent because someone is typing in that agent's input box, the project's leader now hears which agent's box still holds the task's text. Until now the leader heard this only for tasks that no flow gave.
- A queued task returned after a failed save keeps its missed delivery in the flow history across restarts. Stopping the whole flow no longer also records a missed delivery.
- Changes stacks the file list above the code in narrow panes, keeps the selected file in view and leaves room to read the diff when resizing.

### The window
- Every page of the window has the same left and right edge, and what follows a page's title starts at one height. On a wide window the cards of a Settings section stand in two columns, and a switch stays near its words.
- Coming back after a while says more at a glance: Home's "Needs you" also counts the requests when agents asked for several, the phone's Home says how many agents failed (a tap shows the first), which reports wait for your review (a tap opens the first, to accept or return it there) and how many messages are unread, and the list of machines says for how long one has been offline.
- One file of the window that did not come (Pause all agents, a custom colour, the group titles, Card designs, a picture, the sign-in settings) no longer empties the whole window: its place says so and offers another try, and an error nothing expected is said too, with what you typed kept for the reload.
- A part of the window that does not load once is fetched again by itself. If it still does not come, its place says so and has a button to try again; "Agora was updated" is now said only when Agora really was updated.
- A part of the window whose look did not load once no longer stays bare until the window is loaded again: it is asked for again by itself.
- Small things that looked wrong: a long "Pause its agents on …" has room in its button, Priority stands level with Labels when you add a task, the activity log calls a machine by its name, tabs that do not fit get an arrow to press, and a helper's line no longer begins with a dot. After a task was given, "Sent to …" closes by itself, and the two ways to start an agent for a task say how they differ.
- Long repository names wrap inside confirmation dialogs. Agent cards keep the counts of claims, reviews, files held, terminals, agents and items visible when a label needs shortening.
- **Machines** no longer moves every row down a moment after you open it when your Agora keeps no release: the line that says so is there from the start.
- **Machines** no longer says that your Agora keeps no release after you pressed **Get it**, and **Update machines…** stands in its place from the start instead of pushing the machines down a moment later on a phone.
- In the Office, an idle agent whose programs still work stays at its desk instead of resting in the garden, and it is counted as idle. On a narrow board card its state is shorter, so the machine's name has more room.
- Leaving the Office right after it opened, and opening it again at once, no longer makes the window stand still for seconds on a computer without a graphics card.
- In a short 3D Office view, camera controls and time and label settings fold into menus so building names remain visible. Show all opens the full machine list.
- Building labels in the 3D Office stay clear of camera controls when the controls wrap across several rows.

### On a phone and with large text
- On a phone, an agent's screen shows a waiting request once, with its buttons, instead of up to three times. When the machine does not trust the phone yet, the way to approve the phone stands where Allow and Deny would be; before, you learned it only after an answer was refused.
- On a small phone with large text, a waiting request shows what it asks and both answers together, without scrolling. On every phone, Allow and Deny wait a moment after the keyboard comes or goes, so that a tap meant for something else does not answer.
- On a phone, while you write to an agent that waits for an answer, its request steps back to one line, so that you see what you write. Tap the line, or leave the field, and the request is back.
- With large text the names in the phone's bottom bar are no longer cut: Home, Agents, Projects, Team chat and Machines stay whole in one row.
- The card of a machine that asks to join says "There is more below" too, when it is higher than the window.
- On narrow phones with large text, Office keeps the search field usable and shows the waiting count, building names and activity counts.
- With large text on a small phone, the button of the notice at the foot no longer covers its words.

### First steps and machines
- The first start in a new browser no longer ends in red text. The window says calmly that the machine has to trust this browser once, shows this browser's fingerprint and the two ways (the command, or another device of yours), and goes on by itself once the machine trusts it.
- Home now suggests a command for an installed agent or links to installation. Long project paths keep the folder name in view. For the owner, Devices and the first start show the same fingerprint check and command, with the program path available on demand.
- "Connect your first machine" no longer tells you to get a code first: its text says what a machine is for, and the steps below start with the way that needs no code.
- Adding a machine starts with the code-free option. The confirmation asks about fingerprints only when shown, the same request appears once and the joining message clears when the machine connects.
- A first start whose port is held only for a moment tries again and then goes on to the next free port, instead of saying that Agora did not start. `agora hub` ends with code 74 when its address stays in use.
- Starting Agora right after it was ended by force could fail while the old one was still closing; it now waits for it.
- A start refused because the local service already runs names `agora down` when that command stops it.
- The update command and the window now explain when a program exceeds the download size limit. A checksum mismatch has its own message.
- On a Mac, an installation that was stopped while it replaced the desktop app no longer leaves you without one: the next one puts your app back first, and clears what was left beside it.
- When a drive stops answering Git or Git reports a read error, clean-up keeps that workspace and continues with the others. You can still remove verified build output separately if Git answered but could not check the branch.

### People who are not the owner
- For a person who is not the owner, the window now says why something is missing or refused: no project given to them yet (in **Start an agent**, **Add a project** and **Agents**), a machine that does not trust this browser (cloning), watching only (the terminal), access to a project taken away (a pane), and, on the sign-in page, what to do when they were invited or removed.
- For a person who is not the owner, a refusal no longer shows an inner request name in brackets, the phone and an agent's full page say that access to its project may have been taken away, and a folder's refusal no longer stays on screen once you switch to Clone.
- A person who is not the owner now reads that only the owner sees plan limits there, on Usage and on an agent's limits, instead of being told they will appear; a viewer's Helpers settings are read-only and say why.
- People who are not the owner are no longer offered a task's **History**, which was always refused, and someone who only watches no longer its **Conversation**.

### A computer that rests
- A laptop rests better while its agents wait: an agent that waits for your answer, for another agent's answer, or for mail at the end of its turn no longer wakes the computer many times a second.
- With agents running, Agora wakes a Mac far less often: with eight quiet agents its service went from about 110 to 50 wake-ups a second, and the part that keeps the agents alive from 10 to 3.
- When nothing happens, your Agora wakes the computer it runs on half as often: it now rests until another machine looks for it on the network.
- A machine where nothing runs is woken less often by Agora: what waited a minute in tenths of a second now waits in one piece.
- A laptop wakes up less often while structured agents that use the Mesh are quiet: with eight of them, Agora on that machine woke it about 63 times a second in our measurement, 133 before.
- A quiet structured agent no longer wakes the computer: with eight of them, Agora's helpers beside them went from about 140 to 2 wake-ups a second.
- When many machines reconnect at once, a slow log disk no longer makes each connection wait: Agora writes logs in the background, and notes how many lines were skipped if logging falls too far behind.
- An open window's routine check that it is talking to the machine in charge no longer waits for the disk while another machine takes over, so that check does not hold up other connections.

### Backup and the command line
- `agora hub backup` now says what to keep with the backup (the two certificate files, without which every machine has to join again) and warns when the file lies in the folder it protects. `agora hub restore` says how far the backup reaches and that tasks made, taken or reported after it are gone.
- After restoring a backup, importing an export, or taking over from a slightly older copy, new task numbers jump ahead (for example from `t-11` to `t-2000`) instead of reusing numbers of lost tasks.
- **`agora status`** now says which machines the automatic takeover line counts: this machine and each machine whose standby copy is running. A machine that is only connected is not counted, so "it hears 2 of 5" no longer reads as three machines gone.
- `agora doctor` names a damaged or unreadable `github.toml`, agent record or Agora certificate and a data folder open to other users, says which lines of the policy file it could not understand, and no longer says that every other policy change waits for a restart.
- When Agora starts on a machine, it names a line of the policy file it does not understand by its number, and by the setting's name where that is safe, never by its value.
- Command-line help shows only the command that was asked for, a wrong `agora agent pause` value says what is allowed, and `agora hub user list` no longer creates an empty folder.
- Command-line errors say why in your language: reasons that were English or an internal error name are now translated. What the system or `curl` itself says stays as it is.
- Commands wait briefly for a starting local service to open its connection. They still fail immediately when no service holds the data folder.
- `agora hub user grant`, `revoke`, `projects` and `list` know the name you gave a machine.
- `agora hub record --takeover` also takes the name you gave a machine, and shows it by that name before you say yes.
- On Windows, Ctrl+C in the console of `agora node run` or `agora hub run` now lets it finish writing before it ends, as closing that window does. Before, it was cut off at once, and the last seconds of usage, an agent's last state or the newest activity rows were lost. Pressing Ctrl+C again ends it at once.

### Terminal client and Turkish
- In the **terminal client**, the box for a device that a machine does not trust yet gives the command that runs on that machine (`.\agora.exe` on Windows, `./agora` elsewhere) and `c` copies exactly that; "y / n answer" and allow or deny are offered only while a request waits; after a restart the side panel describes the open conversation; Ctrl-U empties the command filter and PageUp/PageDown move a page.
- In the **terminal client**, a narrow pane no longer cuts the end of a word after a long agent name (the text starts on the next line), and the theme list wraps its folder sentence instead of cutting it.
- In the **terminal client**, while your Agora cannot be reached the open tab says so instead of "terminal is opening", and tabs kept from last time are no longer shown as raw agent ids before it answers.
- The terminal client names the same machine in the agent list and the start dialog, distinguishes matching names and shows the flow once on the board. Board shortcuts and agent selection hints fit narrow windows and long rows keep their task numbers.
- In the terminal client, **Usage**, the map, the card for a new device and the clean-up question show a renamed machine by its new name, as the rest of the client does.
- On the terminal client's task list, two agents that show the same name are told apart by a number also when one of them runs inside a shell.
- In the **terminal client**, two machines that share a display name now keep separate plan-limit rows in Usage, in a stable order.
- Fixed the terminal client's review view placing the "content hidden" line for a changed secret file on the wrong file or leaving it out when the file's name has accents, tabs, or ` b/` in it.
- Turkish: the low-disk warning no longer puts a wrong ending after the percentage, and several sentences and lists read more naturally.

## 0.3.115

### In short
- A press on Allow or Deny just as another request takes the place answers nothing and asks you to look again.
- On a computer's keyboard, what you type just as the window redraws is no longer lost, and a letter of yours is not sent along with a task an agent is given.
- Flows give tasks on projects added after a machine started, and follow a decision you made while a check was running, also after a restart.
- After another machine takes over from an older copy, tasks with missing changes wait for your decision.
- Your phone is told of a waiting request even if the notification service was down for some minutes.
- With large text and on narrow phones, more requests, flows, changes and agents can be read whole.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows. Update every machine before you set up a flow that works on several tasks at once, above all if it runs checks.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it. An older copy that takes over does not yet hold tasks with missing changes for you.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- If a flow is running, let its check finish before you update the machine that runs your Agora. A check that is running just then can lose its result: the flow pauses and says so. Look at what the check has already done before you start the flow again: the check then runs once more.
- After a restart, look at the Flow page for tasks that wait or are paused: a notice to the leader may not arrive.
- Coming from 0.3.111 or older: if a flow of yours gives an accepted task to an agent, or moves a task away right after giving it, it keeps running after the update but cannot be started again as it stands: change that step before you stop or change it.
- Coming from 0.3.111 or older: the ready-made flows changed. One you set up earlier works as before until you set it up again.
- After a machine restarted, an agent that you resumed may need its role once more before you set up a flow: Set up a flow says so and has the button for it.
- Coming from 0.3.104 or older: after the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- The desktop app has not been looked at on a screen for this release.
- Windows confinement and the job runner stay off by default.
- On Windows, the first key typed in a Git Bash terminal after it changes its size can be lost. This version does not change that.
- **Coming from 0.3.101 or older:** in a project whose folder is on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.
- On one machine that runs Agora for everyone, its memory had grown to about 1 GB after 16 hours. We do not know the cause yet. Restarting Agora there frees it; the agents keep running.

### Answering requests
- A press on Allow, Deny, Accept or Return right after the button came to its place on the screen, for example because another request came in above it, now answers nothing and says so: "Look again, then press." Before, it could answer another request than the one you aimed at.
- In the terminal client, Allow and Deny answer only the request that is on the screen. When another request took its place a moment before the key was pressed, nothing is sent and the line says "Look again, then press.". A request also has to be on the screen for just over half a second before a key answers it at once.
- Requests that wait for your answer keep their place in the terminal client: the oldest stands first and a new one goes behind it, where before it could take the place of the one you were reading. After a machine connects again, its requests keep their true age, and your phone is told of each of them only once.
- In the terminal client, a key held down no longer answers the next request as well: it answers the one it was pressed on at most. The box that shows a whole request takes an answer only after it stood for just over half a second, so a quick second press there is refused once, says "Look again, then press." in the box, and has to be made again.
- In the terminal client, the page that shows a long request to start an agent says that you go back with q before you allow or deny it. It named y and n before, which do nothing there.
- A request to let an agent act without asking keeps its height when its answers get ready, so the buttons below it no longer move away from a press.
- A request whose text goes on below the edge says "There is more below" until its end has been in sight.
- The terminal client shows how long a request has left in the list, the side panel and the answer box when there is room. The list says **Needs you** beside that time, no longer "Idle".
- While you answer a request, the terminal keeps the last screen in view and marks it as paused. Resizing hides the picture until the console returns.
- After switching away from a request to start an agent and returning, read the full request again before allowing it if the card is cut short.
- When a long request does not fit, the terminal now keeps the beginning of the question above the Deny key if there is room.
- The terminal console shows how to reopen a start request from the list or a tab. At 80 columns, finishing the reader leaves the answer keys in view without a notice box.
- Your phone hears of a waiting request even if the notification service was down when it came: Agora tries again for up to ten minutes, where before it tried once. A request you answered meanwhile is not told late.

### Tasks and flows
- A flow now gives its tasks on a project that a machine came to know after its Agora had started, for example when you started the first agent in a new folder from the window. Before, the flow stayed on "Waiting for developer" there although the agent was free, and a project leader could give nothing on that machine either.
- When another machine takes over as the one that runs your Agora, with a slightly out-of-date board, tasks affected by the missing changes are held for you to check. Agents and flows cannot take them, and their assigned agents cannot report them. The leader sees which tasks need a decision, even when no flow is running. Use **Take back**, **Mark done**, **Archive** or **Move to** → **To do** to release a hold; in Review, use **Accept** or **Return to Backlog**.
- After another machine took over from a slightly older copy, a flow counts an agent that took a task in the copy's last seconds as busy until you decide that task: its tasks go to agents with free hands first.
- After a restart, a flow follows your **Accept** or **Return to Backlog** decision made while a check was running, instead of pausing because the check result was lost.
- On a machine's own board, a flow now follows your **Return to Backlog** decision even if the machine stopped while saving the failed check result.
- On a machine's own board, a pending flow notice now survives a restart even if the flow moved on before the recipient was available.
- A flow's message to an agent is no longer lost after a restart when Agora could not tell whether the board had saved the step before it.
- A task given to an agent no longer stays in Doing when the answer to its machine was lost and the task's flow had stopped or your Agora had started again: the machine gives it back.
- If a machine stops while an agent is answering a cancellation, a task whose prompt was still waiting in the queue can go back to the board even when the cancellation came just before the prompt would have gone out.
- Setting up another flow with a specialist part ended the one flow that was running without saying so. The window now names it before you start and again before you sign.
- The draft of a flow beside others no longer closes when the running flow ends or the last place is taken meanwhile, and a confirmation that ends the running flow is asked again when another flow has taken its place.
- A machine's Flow page and card steps stay readable as last known while it is not connected. A draft of a new flow or of a change to one keeps its words, and changing or stopping the flow waits for its connection and a fresh confirmation.

### Messages and agents
- On a computer's keyboard, a letter typed in the very moment an answer of a machine redraws the window is no longer lost: messages, searches, tasks, settings and flows. Words a phone is still putting together are as before.
- A letter you type into an agent's terminal at the very moment Agora hands it a task, a helper's first request or a notice about waiting messages is no longer sent along with it. Agora leaves its text and yours in the input box and does not press Enter. A task goes back to the board at once, and the agent gets no other task until its box is free again.
- A waiting message that could not be sent keeps its words in the terminal client and in Earlier saved session after Start again. A message whose send was interrupted is shown as uncertain, and the earlier session offers no Send again button.
- After you send a message to a terminal agent, the window says “Sent to the terminal.” The program may read it later.
- An agent, a chat agent too, that ends just while Agora on its machine starts again can now go on by itself, as one that ended a moment earlier, and keeps its unread messages.
- An agent you end by typing a command or sending a prompt stays ended when new messages arrive, even if it exits immediately after Enter.
- An agent that kept running while Agora could not reach it at a start keeps its settings, its always-allow answers and its pictures until Agora takes it up at the next start.
- A working agent stops showing for how long it has worked as soon as the link is lost.
- Updated model prices from the catalog (2027-01-01); Google Gemini 3.6 Flash, 3.7 Flash, 3.8 Flash and Flash Latest moved to their January 2027 rates (input $1.50, output $7.50, cached read $0.15 per million tokens).

### Projects and machines
- **Add a project** now keeps a folder typed immediately after the dialog opens. In Safari's engine it was lost about once in a hundred times.
- A machine can answer while its first agents resume after a restart. Checks of a project's identity share the existing 40-second limit; a folder that cannot be checked stays unavailable for that run.
- Away from home, a machine finds your Agora sooner after it restarts: the address that worked last is tried first.
- Changes and history no longer wait without end for a slow Git. New files can still appear when a large change takes too long to compare. History now times out after nine seconds.
- Restoring a backup now warns you if its latest record of which machine runs your Agora names a different certificate authority. The restore still completes, but machines may need to join again.
- `agora update` now verifies the actual replacement file immediately before installing it. If verification fails, the current program is kept.
- On macOS, confined agents keep private temporary folders also when Agora was started with its temporary folder inside `/tmp`. Before, they could open each other's there. With the usual macOS setting nothing changes.
- On Windows, `agora doctor` said that the memory and CPU limits of a terminal do not reach PowerShell from the Microsoft Store. Agora sets no such limits on agents, so the note no longer speaks of them. It still says that ending the terminal may leave that PowerShell running.

### The window
- The list of agents no longer moves under your finger or pointer when an agent further up begins to ask for something, or has been answered. Its row takes more lines then, and the rows you were looking at went up or down by as much.
- On a computer, the notice that a newer version is available now stands in the line at the bottom of the window, with Open and Later. Before, it lay over the upper corner of the page, where the task list has Add task, until one of the two was pressed.
- "Agora was updated" in that line keeps it one row high in a narrow window or with larger text; before, long words could make it grow and move the page. When both are there, it comes first.
- "Go to the notice" in the command palette now also reaches the notice of a newer version, so it can be opened or put off with the keyboard alone, from a terminal as well.
- A window opens in your own theme's background from the first moment. An empty page in the plain dark or light colour came first, for up to a second on a slow connection.
- Text in conversations, lists, tabs and Usage now follows the browser's text size, instead of staying at its old size. Agents and Usage make room for larger text on small phones. Terminal text keeps the size you chose in the terminal's **⋯** menu.
- The **Start again** button on a stopped agent stays fully readable with larger text or a narrow list, including on desktop.
- The sentence describing a permission request now wraps instead of being cut off on Home and in narrow agent lists. This affected Turkish text.

### On a phone and with large text
- **More windows stay whole with large text**: on a phone with large text, the changes window shows the file's name and its lines again, a machine's name in Start an agent and an agent's task titles keep their words whole, the choices behind Show on a project's tasks can be read, and a tooltip no longer runs off the screen. Search, the plan limits, an agent's last reply and the question whether a machine may take over have more room for their words too. At every text size, Tab now also stops at the file in the changes view, so Page Down reads it to its last line.
- With a large text size set in Agora itself, a phone shows these whole: a flow's steps while you set it up, the window that lets agents start other agents, and the ways to sign an agent in. Their words were broken, cut or covered by a button. On a narrow phone that window no longer breaks a limit such as "(1–64)" in the middle, at the usual text size too.
- On a small phone with large text, a request to start an agent or to let one act without asking shows its machine, folder and settings whole, and its answers come after them.
- On a small phone with large text, the card of a machine or browser that asks to join scrolls, so who asks can always be read.
- On a phone narrower than 390 px the changes window gives the file's name a line of its own, with the counts and buttons under it. Before, a few letters of the name were left. On the narrowest phones the whole window scrolls, so more of the file's lines can be read.
- On a narrow phone the window for a colour of your own, the windows that import a file and the one that saves a layout stay inside the screen, with large text and at the usual size; the colour's code can be read whole, and on a short screen the colour window scrolls.
- With larger text set in the app, an agent's page on a phone held upright moves **Search this conversation** beside the view buttons to leave room for the agent's name. Previously, this layout responded only to the browser's text size.
- With large text on a small phone, Agents shows each portrait in full, machine colour choices fit side by side, and the agent's page heading stays readable. Agent names in Changes also fit on a computer.
- On narrow task cards, the elapsed time moves below the task number and ⋯ menu. The agent's status and machine name stay inside the card. At the usual text size nothing changes.
- With large text a narrow Working card on Home keeps its state and time inside the card, and its limit stands beside the sign that an agent works without asking.
- On a phone with large text, the stage buttons over a project's tasks grow with their words.
- On a small phone with large text, conversation steps keep their names, results and controls inside the screen. Long file names in answers and lists wrap instead of running past the edge.

### Clearer words
- When the answer to something you asked for was lost on the way, some places said that it did not go through and told you to try again, so a task could be given twice. Giving a task, changing an agent's settings, a shared board's settings, handoffs, ending a permission to type, setting up or stopping a flow and confirming your Agora's address now say that it may have been done, and where to look first. So do the switches for Tailscale access and a public name, the approval of a new device or machine, and getting a new version.
- A few messages blamed one cause where there can be several: a request a machine took as expired, a signature it could not confirm, installs or agent updates that are off, and an access change it could not take. They now say what is certain and where to look.
- Denying a machine or a browser that had been allowed a moment before said that your answer could not be sent. The card now says that it was already allowed, and where to take the machine out or end the sign-in.
- Some error messages told you the wrong thing. When a Git lock stopped a task from being handed on, Agora told you to delete the lock file, which another Git could still be using. It now says to wait first. Other messages no longer claim that a request was never sent, that an agent's program is unsigned or was updated, or that settings will be merged, when Agora does not know that; they say what you can check instead.
- Hints in the window promised more than Agora does, and now say what happens. Pausing a machine's agents said that all of them go on with their conversations; only those with a conversation that can be continued do, and plain terminals close for good. A name you give an agent is not kept to one browser. A lost connection in Team chat sends a message only once when you send it again within a day. A preview a machine refused is not always a matter of trust, an agent in a separate Git copy does not get your uncommitted changes, and a theme's check covers the colour pairs it tests. Where Agora names `agora remote off` for a proxy, it now says that the command closes your other ways in too.
- The terminal client now tells you where to check a change when its reply is lost, so you can avoid repeating it.
- Command line and terminal messages now describe unconfirmed delivery, pause and restart results, and workspace safety checks accurately. The helper stop question says that no answer within 30 seconds also stops the helpers, and Turkish prompts and settings use clearer wording.
- Turkish window text uses clearer sentences and consistent terms for file reservations. Messages now distinguish saving from committing, state the eight-label limit correctly, and name the permission option shown on screen.

## 0.3.114

### In short
- A message you send no longer runs together with words left unsent in an agent's terminal box.
- Flows follow your decisions, give a lost task again and say what they wait for.
- Marking a card done, sending it to Review or reopening it by hand no longer keeps a project's board from being shared.
- Phone screens handle large text better, and long lists of agents scroll without jumps.
- A folder you type while adding a project stays with its machine, apart from a rare Safari issue, and conversations open at their latest message.
- Dialogs open and close faster, and a machine finds its way back sooner after a short loss of connection.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows. Update every machine before you set up a flow that works on several tasks at once, above all if it runs checks.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- If a flow is running, let its check finish before you update the machine that runs your Agora. A check that is running just then can lose its result: the flow pauses and says so. Look at what the check has already done before you start the flow again: the check then runs once more.
- After a restart, look at the Flow page for tasks that wait or are paused: a notice to the leader may not arrive.
- Coming from 0.3.111 or older: if a flow of yours gives an accepted task to an agent, or moves a task away right after giving it, it keeps running after the update but cannot be started again as it stands: change that step before you stop or change it.
- Coming from 0.3.111 or older: the ready-made flows changed. One you set up earlier works as before until you set it up again.
- After a machine restarted, an agent that you resumed may need its role once more before you set up a flow: Set up a flow says so and has the button for it.
- Coming from 0.3.104 or older: after the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- The desktop app has not been looked at on a screen for this release.
- Windows confinement and the job runner stay off by default.
- On Windows, the first key typed in a Git Bash terminal after it changes its size can be lost. This version does not change that.
- **Coming from 0.3.101 or older:** in a project whose folder is on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Tasks and flows
- A flow follows your decision to accept or return the work even if a check is still running, has just failed or times out just afterwards, also on its last allowed try.
- A machine's board does not move to the shared board while tasks are still being handed to agents. If the machine that takes over has an older board than its saved records, the whole flow stops, so that it cannot give the same task twice.
- When another agent takes over a card and reports it before the flow looks again, the flow can now send the card back as you set it up, also on a board without Review. Before, the card could stay in Review or Done and the flow paused.
- Stopping a task in a flow now also cancels its message, as long as no part of it has been typed into the agent's terminal.
- Plan warnings now retry on time after a clock change and reach the leader again when you start the same flow again.
- On a project whose board is on one machine, you can accept or return reported work again while the flow's review of it still waits for a free agent. Before, your decision was refused. A review the flow no longer needs now stands under Done, also after a restart.
- A running flow now gives a task again when the connection was slow or broke just as the task was given, instead of leaving the card in Doing. If the machine stops before that is recorded, or the flow is stopped or replaced meanwhile, the card can still need Take back.
- A flow you stop and start again no longer pauses at once saying that the machine does not allow it. This happened when the machine's word about the stop came late.
- When a flow retries a prompt that never reached an agent, the next attempt includes the reason the previous agent gave the card back.
- When you return work while its developer is busy, the card and the Flow page now show at once that it goes back to the developer. Before, they went on showing the review until the developer was free, and the leader was not told when nobody took the card for ten minutes.
- Choosing Later on the notice of a flow's wait or pause no longer hides a later notice for the same task. Editing a task that waits for an agent no longer starts its ten minutes again.
- Open flow in Needs you leads to the board the flow is on, also when that is a machine's own board. Before, it opened the project's shared board.
- A flow's message no longer shows the title of a task from another board of the project with the same number.
- In the terminal, a waiting task now says what its flow is waiting for when the step is known. A timed wait shows its limit.
- When a task given to an agent has to wait, the window and the terminal client now name both reasons: the agent is busy, or words somebody typed into its terminal are not sent yet. They named only the first.
- A project's board on one machine now becomes the shared board also when you marked a card done yourself, sent one to Review or reopened one that was accepted. Before, one such card kept the whole board on its machine.
- When you accepted an agent's work, reopened the card and then marked it done yourself, the project's shared board was not read again after the hub's next restart. It is now. On a board kept on one machine, that last step was refused; it now goes through.
- On a machine's own board, a task's history now says when the agent stopped before it received the task that a flow had queued for it.

### Messages to agents
- When unsent text is found in an agent's terminal input box, a new message from the window is refused and stays in the message box. Before, both were sent as one.
- A task waits too when unsent text is found there, instead of being pasted behind it. Text the terminal does not show yet can still be missed.
- If a message remains in a terminal agent's input box as a turn ends, Agora can press Enter again once the agent is idle. It does so only if it can verify that the text is unchanged and no question is waiting. If delivery is uncertain, `agora agent prompt` tells you to check the terminal; before, it said "sent".
- A brief change on the agent's screen no longer interrupts the entry of its first message.
- If your message may already be in a terminal agent's own input box, the chat clears its copy from the message box and tells you where to check before you send it again.
- A message that waited for an agent to finish no longer disappears when Agora ended suddenly within a second of it and the agent could not go on. You see it in the conversation, with a line that says it was not sent, or that nobody can say if it arrived. Agora never sends it again by itself.
- A queued message could disappear from the conversation if the machine stopped just after sending it. The conversation now recovers recent messages from that gap without sending them again.

### Agents and conversations
- A conversation now opens at its latest message. If you are at the bottom, that message stays in view while you type one that takes several lines.
- In a conversation, the count of failed steps is no longer cut off on a phone or in a narrow pane.
- Table columns in a conversation keep their alignment. Short values in a right-aligned column, such as a number and its unit, stay together.
- A change shown in a conversation starts with its first line of code; between two parts of a file stands a thin gap.
- When an agent's turn was stopped at the very moment you answered its permission request, and the agent then took too long to reply, the request could come back as if you had not answered. It now ends with the turn.
- An agent that finishes a tool step with a message too long to display and then goes quiet is now reported as silent during the same turn, as expected. Before, the dropped message left that step marked as running until the turn ended, so the silence notice never appeared.
- When an agent continues in another folder, its header no longer briefly shows the previous folder’s branch.
- The End key in a long list of agents goes to the end of the list. It could stop short of it, by several screens at times.
- In a long list of agents that is opened at its end or scrolled there at once, the rows no longer jump while you scroll back up. This holds in every view of the list.
- With many machines, plans, projects or waiting requests, the rows of the list at the side no longer press together so that their lines run into each other. Each row keeps its height, and the list scrolls.

### Projects and machines
- **Add a project keeps the folder you typed, with its machine,** when you close and reopen it, also while your machines are still loading or that machine is offline. In Safari the first letters typed just as the dialog opens can still be lost, very seldom.
- After a short connection drop a machine tries the last working address first, instead of waiting behind addresses that do not answer. After its background service restarts, or after more than five minutes offline, it uses the usual order.

### On a phone
- With large text on a small phone, words, buttons and states no longer run over the edge of the screen on Home, Agents, a project's Overview, Team chat, Machines and Settings. At the usual text size nothing changes.
- On a phone with large text, Machines moves the buttons below a machine's name when they no longer fit beside it.

### The window
- With many cards or agents on screen, dialogs open and close faster: the window no longer works out the look of the whole page again each time.
- If a window stays blank because its page did not finish downloading, it now offers a reload button and can try once more by itself when Agora answers.

### The manual
- The English and Turkish manual explain plan reset times, working and idle agents, helper groups, pane headings and limits, terminal colours and adding a project.
- The English and Turkish manual explain flow return paths, taking over a review, plan-limit waits, lost check results and which allowances refresh when the same flow is set up again.
- The English and Turkish manual explain when Send again is offered and when to check the agent's terminal before sending another copy.

## 0.3.113

### In short
- See when your plan limits reset, over the next 24 hours or 7 days.
- A ring in the bar at the left counts the agents at work and the idle ones, and the window tells you when an agent has finished and stands idle.
- Helpers stand below the agent that started them, and every pane says its agent's project, machine and branch.
- A terminal can stay dark in a light window, or light in a dark one.
- A task you take back stays with you, and a message you threw away is not sent any more.
- Dialogs, menus and boards with many cards answer sooner.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows. Update every machine before you set up a flow that works on several tasks at once, above all if it runs checks.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- If a flow is running, let its check finish before you update the machine that runs your Agora. A check that is running just then can lose its result: the flow pauses and says so. Look at what the check has already done before you start the flow again: the check then runs once more.
- Coming from 0.3.111 or older: if a flow of yours gives an accepted task to an agent, or moves a task away right after giving it, it keeps running after the update but cannot be started again as it stands: change that step before you stop or change it.
- Coming from 0.3.111 or older: the ready-made flows changed. One you set up earlier works as before until you set it up again.
- After a machine restarted, an agent that you resumed may need its role once more before you set up a flow: Set up a flow says so and has the button for it.
- Coming from 0.3.104 or older: after the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- The built desktop app was tested by its automatic tests, not looked at on a screen.
- On a board without Review, a flow that gives finished work once more can pause when the task changed hands and was finished before the flow looked at it again. The task then stays in Done. Earlier versions do the same. A fix is planned for the next version.
- Windows confinement and the job runner stay off by default.
- On Windows, the first key typed in a Git Bash terminal after it changes its size can be lost. This version does not change that.
- **Coming from 0.3.101 or older:** in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Tasks and flows
- A task you take back stays with you when the machine it was handed to answers late. An agent whose machine was away no longer gets a task as new work after you took it back, finished it or gave it to another agent.
- **An agent hears that its task was taken back or handed on, also when its machine had just lost its connection.** The notice waits until the machine has answered it.
- A card that a flow gave and that comes back to it stays the flow's until the flow goes on with it. Before, another agent could claim it in the second in between, for example when you returned the work or an agent gave it back.
- When an agent stops or ends while a task from a shared flow is waiting in its queue, the flow now gives it to another agent instead of moving it to **Blocked**.
- When a shared flow’s task prompt certainly never reached an agent, the flow tries again up to once a minute and tells the leader once after ten minutes instead of moving it to **Blocked**.
- **A task that is open again after a restart says why.** When Agora restarted before a busy agent was told about its new task, the task was simply open again. Its history now says so and names the agent, in the window and in the terminal.
- On a task board with many cards, a card you drag follows the pointer more smoothly: the board is no longer drawn again for every step of the pointer.

### Agents and conversations
- Helpers stay below the agent that started them inside the same list group, with an indented joining line. Families sort together and can be folded without hiding a helper that needs you. Grouping by machine keeps helpers on their own machines. A helper names its starter when the starter is absent or in another group. Changing groups keeps your focused control, the open phone card and unfinished rename text. Table shows families only when sorted by Agent; other columns keep their strict order and show all helpers with their starter's name.
- The bar at the left now shows how many agents work and how many are idle: a ring above Health with the two numbers under it. Press it to see them in a list, the longest idle first, each with its machine, project and last task. On a phone, Home has one line with the counts.
- The window now tells you when an agent has finished its work and stands idle: two minutes after it stopped, a short line says "agent-5 has finished and is idle", with **Open** and, if known, the number of the task it worked on. Several agents share one line, and the line goes by itself. While the window is in the background, the browser's notification says it, if you have notifications on. You can turn it off in **Settings → Notifications → Tell me when → An agent finishes**.
- In the desktop app, the notification that an agent finished now comes two minutes after it stopped, not at once, and not at all if the agent goes back to work before then. If the agent’s program ends, you are told at once, as before. The sound, if it is on, does not wait either.
- Agent panes and the phone show the project, the machine and, when there is one, the branch beside the agent’s name. Narrow panes keep the details on a second line. In project view, generated names leave more room for the branch.
- A pane's branch now follows a `git switch` done in its terminal: within a few seconds the window shows the branch the folder is on, and nothing for a detached HEAD. Before, it kept the branch the agent started on.
- In an open agent’s header, switching to the project-first view now keeps the project name at the same size, weight, and row height as the agent’s name so the header does not shift.
- When a new pane would nest too deeply, it opens where it fits. Near the limit the window shows the pane count. At 32 panes you can choose one to close and open the new one without stopping its agent. The suggestion skips waiting requests, drafts and panels that may hold local edits. Selecting an agent in the list brings a pane following the selection to the front, leaving zoom if another pane was maximized.
- Beside **Start an agent** at the top of the Agents list, a matching **Add a project** button now opens the same dialog (collapsing to its folder icon when the side list is narrow); the button at the foot stays as it was.
- Earlier messages you loaded in a conversation stay there when the connection drops and comes back. Before, they went away, and **Load earlier messages** could be missing until you opened the conversation again.
- Words you had typed but not sent to a chat agent are still there to read when the agent ended while you were on another page.
- On a phone you can read the conversation of a chat agent that has ended: its page has a **Conversation** button. If the agent ends while you are typing, your words stay on the screen.
- A message that could not be sent after you left the conversation is no longer lost when you come back and type something else. The conversation says so when you are back in it, and **Send again** puts the message in the box before what you are typing; it is sent when you choose.
- **A message you threw away is not sent any more.** Stopping an agent's turn and dropping the waiting messages could still send them, when the turn ended just before the agent answered the stop. A message you write after the stop is no longer thrown away with them. And when Agora restarted on its own machine a moment after you wrote a waiting message, that message could stay marked as waiting for good without being sent; it is sent now.
- **A message no longer leaves without the picture you just added.** Send is ready again as soon as the picture is in the message box. Before, a message sent in that moment went without it.
- When a plugin puts a text into an agent's message box and the box shows all of it, the window no longer asks you to scroll to its end first. Before, a box made wider or higher could keep asking, and keep Send off, with nothing left to scroll.
- If two windows answer a permission request, the second says what happened only once the machine confirms it. A reminder to answer again disappears with the request. Stopping a turn no longer reports a cancellation for an answer that already reached the agent.

### Plan limits
- **Usage** now has a **Reset timeline**: it shows when each plan’s limits reset over the next 24 hours or 7 days. Open the same timeline from **First reset** in the top bar, when there is room for it.
- With a current reading, an agent’s **Plan limits** button shows how long until its fullest limit resets. On a phone, find the time in the agent’s menu and, when there is room, in the status line. Open the limits to see the reset timeline.

### Terminals
- Terminals can stay dark in a light window, or light in a dark one: Settings › Terminal › Terminal colours, or a terminal's own menu. They follow the window unless you choose otherwise. A program that is already running can keep the colours it chose when it started. A theme that brings its own terminal colours now colours a terminal's kept lines too.
- A program in a terminal can ask whether the terminal is dark or light, and be told when you change it, so it can switch its own colours without a restart. It keeps getting these updates after you reload the window. Nothing is sent to a program that did not ask.
- **A terminal gets the same width for the same space.** In some window widths a terminal came back one column wider or narrower after the space around it had changed for a moment, and the program in it drew itself anew.
- A terminal now fits its pane again when the window moves to a screen with a different scale or the graphics card stops drawing it. Previously the last columns could be cut off until you resized the pane.
- Hiding the side panel and typing in a terminal right after no longer moves the keyboard to the panel's icon in the middle of a word.

### Machines and connection
- After an update or a restart, a message that reached an agent is no longer shown as not sent, a resumed agent finds the messages that waited for it, and turning off **Go on by themselves after a restart** counts at once, also while they are coming back. Before, such a message could be shown as not sent and be sent twice, the waiting messages could be counted lost, and the setting counted only from the next start.
- **Machines away from home come back sooner after an update.** When your Agora restarts, a machine that is not on its network no longer waits up to half a minute on addresses it cannot reach from there; it goes on to the one that works.
- After this machine's link to the hub comes back, a folder's change count and branch stay the ones of now. Before, a count that came while the machine told the hub its state again could be replaced by the older value until the folder's next change.
- When a new connection from an agent to its node waits longer than five seconds for its first answer, the node's log now names what it waits for.

### Quicker with much on the page
- Dialogs open quicker, most of all on a page with much on it, such as a task board with many cards. Before, the browser worked out the look of the whole page again several times for each one.
- With hundreds of agents in the list, choosing one shows it sooner: the window no longer works out the look of the whole page again each time.
- The window does less work for each change when many agents run: it makes its list of agents once for a change, not again for the requests, the messages and the boards.

### On a phone
- On a phone, the reason a machine needs attention now wraps so you can read it in full at larger text sizes.
- On a phone, an agent's terminal keeps its size when the agent starts and finishes a turn. Before, the line that says what the agent is doing came and went above it, and the agent's program drew its screen again each time. The line is now one row; tap it to read all of it.
- A link opened in the same moment as a phone or a narrow window becomes wide opens what it names. Before, the window could go back to the page it was on.

### With the keyboard
- In the Office, choosing a search result with the keyboard now moves focus to the selected place. Press Tab to continue there in either 3D or Plan.
- On **Home** on a phone, showing more requests with the keyboard now puts focus on the first new one.
- Dismissing the stop confirmation with the keyboard now returns you to the pause controls on the machine or project.
- On the phone, putting a project back with the keyboard now keeps focus on that project in the list or on its page.
- In **Settings → Shared with agents**, the keyboard follows the item you edit, save or cancel, and stays in the file list when you remove a file.

### The terminal client
- When you return a report in the terminal client you can now say why: `X` returns with words, and the next agent that takes the work reads them. `x` still returns at once without words. Before, the terminal's Return sent no words.

### Windows
- A Windows machine no longer keeps its agents and commands waiting while it looks for the installed agent programs.

## 0.3.112

### In short
- On a project shared by several machines, when you return a report in the window you can say why, and the next agent that takes the work reads your words.
- A flow can carry several tasks at once, and you can stop one of them while the others go on.
- With Review on, a flow sends work whose tests failed back to its developer by itself; you are asked once the work has passed, or once the flow has tried as often as you drew it.
- The images you send to a chat agent also show on your phone and in the other windows of people who may read that conversation.
- Each agent can have a character or emoji of its own, and its header fits on one line.
- On a phone, All machines is a short list with the machines that need a look on top.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows. Update every machine before you set up a flow that works on several tasks at once, above all if it runs checks.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- If a flow is running, let its check finish before you update the machine that runs your Agora. A check that is running just then can lose its result: the flow pauses and says so. Look at what the check has already done before you start the flow again: the check then runs once more.
- If a flow of yours gives an accepted task to an agent, or moves a task away right after giving it, it keeps running after the update but cannot be started again as it stands: change that step before you stop or change it.
- The ready-made flows changed. One you set up earlier works as before until you set it up again.
- After a machine restarted, an agent that you resumed may need its role once more before you set up a flow: Set up a flow says so and has the button for it.
- Coming from 0.3.104 or older: after the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- The built desktop app was tested by its automatic tests, not looked at on a screen.
- On a Windows machine with a long `PATH`, each window you open or reload can hold that machine's agents and commands for up to a second or so; many at once, for up to about a minute. Earlier versions do the same. A fix is planned for the next version.
- Windows confinement and the job runner stay off by default.
- On Windows, the first key typed in a Git Bash terminal after it changes its size can be lost. This version does not change that.
- **Coming from 0.3.101 or older:** in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Tasks and flows
- **A flow can carry several tasks at once.** Put `at_once = 3` (up to 16) at the top of the flow's text and it goes on with up to that many tasks side by side. It takes a new one only when somebody is free, gives no agent two at a time, and one task that stands still does not hold up the others. Without the line a flow works on one task at a time, as before.
- Set how many tasks a flow can work on at once. See which tasks need your review and why others paused, read a report in place or stop one task while the others continue.
- On a board with Review, a flow now sends work back to the developer by itself when its own tests failed or the reviewer it asked gave the review back with a reason. Before, the flow stopped at the first such failure until you returned the work and started the flow again. You are asked only once the work has passed, or once the flow has tried as often as you drew it. Work you accepted, returned or moved yourself is never taken back, and only you can accept it.
- **You can read why a check failed after the flow gave the work back.** The task said that the tests failed and that their output is below, but the output was gone as soon as the agent had the work again. It stays now until the agent reports the task again.
- On a project shared across machines, when you return a report in the window you can say why, in a box above Return. The next agent that takes the work reads your words. Before, a returned card went back without a word and the next agent had to guess what to change.
- The ready-made flows now give work you return in Review back to their developer, with a note to read the task again, at most twice; a third Return sets the card aside and tells the leader. Before, returned work went to the Backlog and the flow stopped. A flow you set up earlier keeps working as it was until you set it up again.
- **A flow takes a task as returned only when you returned it.** At a step that waits for your decision, a task whose agent had just stopped was read as your Return and could go round once more. Now it is marked "Set aside by the flow" and the leader is told.
- **A task you put in To do is no longer set aside right after.** When a flow was still busy with what came before, it set the task aside. Now it takes the task again.
- **When an agent says it cannot do a task, a flow no longer takes that for your Return.** At a step that waits for your decision, the task is now marked "Set aside by the flow" and the leader is told.
- **A flow no longer goes round on one answer of yours.** When its steps led back to the same question, one Return, or one "I cannot do this" of an agent, was read again and again, and the same message was sent each time. Now each answer is read once.
- **A task you mark done is no longer read as accepted once more.** When you had accepted work, opened it again and marked it done after the flow gave it anew, the flow read your earlier Accept, went on with it, and could tell the leader that it had no way on. Now it ends there.
- **A flow no longer stands still after you accept a task whose review you took over.** With one more wait drawn after your decision it waited for that review for good. Now the flow ends there and the leader is told.
- **A flow that takes a task away as it gives it cannot be started.** A step that moves the task right after an agent got it, with nothing waited for in between, had the same task given again and again. Set up a flow names that step before you sign. A flow that already runs goes on.
- **A shared flow tries again if a machine restarts before an agent gets its task.** The task used to move to Blocked even though nobody had turned it down. The flow now gives it to an available agent up to three more times. The task history says why.
- **A task no longer stays taken after a prompt that never went out.** When a machine gave a task of a shared board back and the hub could not take it at that moment, the task stayed with an agent that knew nothing of it until the machine connected again. The machine now tries again once a minute.
- On a project several machines share, when an agent hands its task to another agent of the same role and that agent reports it, the flow's check now runs for it. Before, the flow paused.
- When you stop one card of a flow on a shared project while its prompt is still waiting for a busy agent, the stop now reaches that machine, withdraws the waiting prompt before it is typed, and returns the card open while the flow keeps running.
- When a person takes back, finishes or sends a shared task to Review while its agent is offline, the agent gets a notice when its machine reconnects unless it holds the task again.
- When a flow sends a message to the project leader and the service restarts before it arrives, the message is no longer lost; it is sent again for up to an hour.
- When a machine's clock is set back, a flow that waits for someone still reminds the project leader within seconds when its first message could not be delivered. Before, the next try waited as much longer as the clock had gone back: an hour for one hour.
- **A paused flow's task says more often why it paused.** The machine of a check never took the flow; the agent's machine no longer lets a flow give it work, or runs an earlier version that takes no work back from Review; or a check ran past its time limit. Before, only the project's leader was told the first three.
- A flow's check that waits says when the machine it runs on is offline.
- A card a flow set aside now says "Set aside by the flow". It said "Blocked", although it stands in Backlog or To do.
- A flow’s review report now names the work it reviews. Both reports stay readable in Review, with one decision on the work.
- In English and Turkish, the notes when you return several reports explain that a flow may give the work to an agent again; the result says the reports were returned for changes. The guides explain the same return rules and the terminal’s Move to To do action.
- A machine's own board now shows the assigned agent in newly recorded flow Give history lines, including after a restart. Earlier history stays readable by older versions.

### Agents, conversations and Office
- The images you send to a chat agent now show in its conversation on your phone, in another browser and to the people who may read that conversation, not only in the window that sent them. The agent's machine keeps them for up to 30 days (64 MB for one agent, 512 MB for the machine; the oldest go first), and they go when you remove the agent from the list or delete the saved conversations. A large image loads when you press it, and one that is gone says that it is no longer kept.
- One very large message from an agent no longer ends its session. The conversation says that a message was too large to read, and the agent goes on. This holds for agents that Agora shows as a chat.
- An agent's header now fits on one line. A monitor with a dot tells you about a new preview even when the port number cannot fit. Warning labels stay visible below it, even in narrow panes. Press the context ring or gauge for usage, or choose **About this agent** in the ⋯ menu for its machine, folder and model.
- Choose a character or emoji for an individual agent from its menu, preview it before saving, or return to the general look. Your choice follows you across devices, lists, tabs, conversations, the board and Office; older hubs keep it in this browser.
- Choose from 24 named agent characters, including Balloon, Cat and Snail; the expanded palette scrolls inside the phone dialog and keeps each agent’s saved choice.
- Pilot and Toolbox are easier to distinguish at small sizes while keeping their familiar faces and identity.

### Machines and connection
- On Linux, when Agora's local service was killed while its disk was slow, a program started by one of its jobs could run on until the service was started again. It now ends with the service, however long that takes.
- The connection code is about half the size. In the recorded comparison, that code took about half as long to load.

### On a phone
- On a phone, Machines > All is now a short list: machines that need a look come first, with load, version and the usual buttons on each row. Tap a machine's name or agent count to open its Overview and see its agents. Larger text moves the figures onto more lines, so the values stay readable.

### The terminal client
- The terminal board now explains when a flow is paused or none of its available machines trusts the device that set it up.

### Windows
- When an agent exits just as a task prompt is being sent to it, the task is now returned to the board right away instead of staying claimed for about a minute.
- On Windows, a check for changes could leave Git suspended in the background if the process starting it closed at just the wrong moment. Git now closes with that process.

## 0.3.111

### In short
- A task you return, take back or put in Backlog waits there for you. A flow gives it out again only when you move it to To do, or by a step you drew for returned work.
- In the window, a flow that waits says so: paused, blocked or standing still, with the task and the reason, also on a machine's own board.
- A flow can be set up and changed on a phone.
- Messages you queued for a chat agent survive an update of Agora.
- **Group titles** is now in the agents list's **View** menu, no longer in Card designs.
- On a phone the bars and the Machines tabs stay in place, and short notices no longer cover buttons.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- If a flow is running, let its check finish before you update the machine that runs your Agora. A check that is running just then can lose its result: the flow pauses, says so, and goes on when you start it again.
- If a flow of yours has a step that gives an accepted task to an agent, it keeps running after the update but cannot be started again as it stands: remove that step before you stop or change it.
- After a machine restarted, an agent that you resumed may need its role once more before you set up a flow: Set up a flow says so and has the button for it.
- Coming from 0.3.104 or older: after the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- The built desktop app was tested by its automatic tests, not looked at on a screen.
- On Windows, a task given to an agent that ends in that same moment can still now and then stay with it for up to a minute before it is free again. Nothing is lost.
- On Windows, a Git process can stay behind, idle, if Agora itself is ended at the very moment it starts one. A fix is planned for the next version.
- Windows confinement and the job runner stay off by default.
- On Windows, Git Bash itself can lose the first key typed after a terminal changes its size; this is not from Agora.
- **Coming from 0.3.101 or older:** in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Tasks and flows
- **A task in Backlog stays yours, even if its agent previously gave it back with a reason.** Restarting a flow no longer assigns it to an agent or marks it Blocked: it waits in Backlog until you move it to To do.
- **Return to Backlog** and **Take back** now put a task in Backlog, as they say. Before, a task that came from To do went back to To do. With a flow this changes what happens next: returned work used to be taken again at once and counted as another task; now it waits in Backlog until you move it to To do. A flow that has its own step for returned work still sends it back to the agent by itself. A task you take back from its agent no longer says "Blocked by the flow": the flow lets go of it and takes the next one, unless it has its own step for a task given back.
- **A flow no longer takes back a task that is yours.** A task you return, take back or move to Backlog while the flow's check runs, or after a waiting time ran out, stays in Backlog. If you return work while its check runs and the flow has a step for returned work, the task goes there, not where a failed check would send it.
- When you **take back a flow's review task**, mark it done or delete it, the flow no longer hands it to a reviewer again: the work waits for your decision, and the leader is told. A review whose agent ended without a word now stands in To do until the flow gives it again.
- A flow can no longer be started with a step that assigns an accepted task to an agent, because accepted work is already done. An existing flow with such a step keeps running after the update. Remove that step before stopping or changing the flow: it cannot be started again as it stands.
- With a flow running, a task you **send to review** yourself is now yours to decide: the flow runs no check on it and asks no reviewer, but waits for your Accept or Return and then goes on as you drew it. Before, its check could run in the folder of an agent that had not reported the work, and after your Accept the flow stopped there.
- In the window, when a flow pauses on a task, the board, the Flow page and Needs you show the task and the reason instead of saying “Running”, and tell you to set it up again to continue. The terminal’s board still says Running; the pause and its reason stand in the task’s details there.
- If a machine does not trust the device that set up a flow, Set up a flow, the board and the Flow page name the machine and lead to this device’s settings. A task waiting for this reason says so on its card and in its details.
- In the window, if every available machine for a flow refuses the device that set it up, the flow says “Standing still” instead of “Running”; the terminal’s board still says Running. With several flows, the board says which flows are waiting on which machines.
- **A card that a flow blocked says so on a machine's own board too**, with the button Give back to the flow. Until now only a board that several machines share showed them; on a machine's own board the card said "Returned · blocked" and could be given back only by moving it to the Backlog and then to To do.
- An agent that runs again after its machine restarted is no longer called "Not running". Set up a flow says that its role is still with its earlier run and has the button that gives the role to the current one.
- When you start a flow again and it gives an agent its task once more, the agent is told why the work came back, such as what the failed check said. Before, it got the task without a word.
- When a reviewer sent work back with a reason and you return it, the flow's next round gives the agent that reason too.
- On a shared board, an agent is told at once when you take back its task, mark it done or send it to Review.
- On a machine’s own board, the program keeps a flow’s notice to its leader when it closes just as the flow stops or pauses a card, and tries to deliver it after the next start. Previously, the notice could be lost at that moment.
- Stopped flows now say so on their task cards. Task details show recorded actions and the card’s current column.
- The Flow page keeps the last reported number of tasks taken after Stop. If no count arrived, the page shows only the task limit.
- Before you return work in Review, a shorter note names the flow’s next step and, when it loops back, its repeat limit.
- Take back explains a flow’s return rule while a task is being assigned or while the flow waits for it to be given back. If the rule only sends a message, the confirmation also names the column the card returns to.
- Flow steps show exact time limits and the correct next task step. Flow history no longer guesses who gave a task back.
- Running flows with the same name show the task label or column they take work from. The board’s summary of several flows is shorter on a phone.
- The Review heading stays readable beside Select all. Task cards say when a flow created them. On a shared board, task history names the agent that a flow gave the task to.
- New flows start with editable notes and messages in the window's language. Existing flows keep their text. Task details explain when a missing label keeps a To do task out of a flow.

### Machines
- In Machines › All, each machine’s row shows its last reported update progress or result, on desktop and phone. A lost connection labels this as the last report, without saying the update stopped. A success message clears after ten minutes; the line also clears when the machine reports a version newer than that update.
- In a wider window, the opened row and group choices in All stay as you chose them while you visit a machine or another page. On a phone, an opened group closes when you leave All. Reloading or closing the window clears these choices.
- If Jobs cannot load because the connection failed, it shows Retry and tries again when the connection returns, keeping the window and your drafts open. A failed Jobs load no longer claims the program was updated; Reload appears when the window confirms a changed version.

### On a phone
- A flow is set up, changed and set up again on a phone too: the Flow page there no longer sends you to a wider window.
- On a phone, the five Machines tabs stay directly below the window header as you move between All, Plans, Jobs, Updates and Map, instead of moving with each page’s contents. Map keeps its view choices and Back.
- Phone page headers stay below the notch, including standalone Machines, Usage and Settings pages.
- Short notices sit above the phone’s bottom bar or message box, leaving page controls and drafts accessible. If a notice moves a request’s buttons, they briefly wait again before they can answer.
- Set up a flow no longer scrolls sideways on a phone when a machine it warns about has a long name.

### Agents and Office
- Messages you queued behind a chat agent's turn now survive a restart or update of Agora while the agent lives on: they wait on in the same order and are sent when the turn ends. Before, they were dropped. If Agora stopped in the very second a message was being sent, it is not sent twice: the conversation says that it may not have arrived, with a button that puts the words back in the message box.
- A message you send to a chat agent right after Agora restarted or updated waits until the agent finishes what it is doing. Before, it was sent into the running turn, and the agent could refuse it.
- Group titles has moved from Card designs to the Agents list’s View menu, with Off beside the four looks. Colours and more… opens the colour and per-grouping choices.
- The window for a custom colour opens on top of the window that asked for it. From Group titles it opened behind it, out of sight.
- Agent characters are larger and easier to recognise inside the same avatars. Logos, emoji, state rings and list row heights keep their sizes.
- When names are shown in Office, each agent’s name has the same logo, character or emoji beside it that it uses elsewhere in the window.
- Needs you in the side panel no longer says all is calm while reports wait for your review: it shows how many wait and opens the first. If the connection drops, it keeps the last known count.

### The terminal client
- The terminal distinguishes stopped flows from paused ones. When you return or take back work in a flow, it no longer says where the task goes: usually Backlog, but a flow with its own step for returned work may give it to an agent again.
- In task details, **Move to To do** replaces **Give back to the flow** for the same **t** action. Stopping a task’s flow also says that work already given stays with its agent.

### Windows
- On Windows, a task assigned just as its agent ends is released promptly even when another program briefly holds one of the files. Before, the task could stay assigned for up to a minute.
- On Windows, a Git comparison or change count no longer waits for a program Git started to close its output after the time or output limit is reached.

## 0.3.110

### In short
- Machines has two new pages: the jobs of every machine, and the updates of every machine, each in one place.
- On a phone a project's page has its own top bar, and the board you chose stays chosen.
- An open menu keeps its rows still, an agent that starts elsewhere opens behind the one you look at, and a click on the agent in front no longer closes it.
- After you answer a request with the keyboard, the keyboard is at the next one.
- Every agent Agora knows has a character of its own, if you choose characters.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- If a flow is running, let its check finish before you update the machine that runs your Agora. A check that is running just then can lose its result: the flow pauses, says so, and goes on when you start it again.
- If a flow paused and you sent its card back, the flow can still say Running though it takes no new task: set it up again.
- After a machine restarted, give an agent that you resumed its role again under Team before you set up a flow.
- Coming from 0.3.104 or older: after the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- The built desktop app was tested by its automatic tests, not looked at on a screen.
- On Windows, a task given to an agent that ends in that same moment can now and then stay with it for up to a minute before it is free again. Nothing is lost.
- Windows confinement and the job runner stay off by default.
- On Windows, Git Bash itself can lose the first key typed after a terminal changes its size; this is not from Agora.
- **Coming from 0.3.101 or older:** in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Machines
- Machines adds **Jobs** and **Updates**. Jobs groups running, waiting and ended work of all machines; you can cancel a job and read its output there as before. Updates keeps Agora on your machines apart from the agents' own programs, with the same checks, confirmations and results. The colour choices of a machine are easier to press.
- Plans, Jobs and Updates fit a narrow screen, and a long note of a job stays inside its card.
- While your Agora cannot be reached, the agent list stays dimmed and the card with Retry stays in place, instead of blinking at every try to connect.

### On a phone
- A project's page has its own top bar: the project's name, which opens the choice of another project, an arrow to the list of all projects, and **+** to add a task from any of its tabs. The board starts higher on the screen, and a card opens the agent that holds it, or the request that agent waits on.
- A project with a machine's own board comes back to that board after a reload or with Back, not to the shared one. Choosing another project keeps the open tab, such as Team or Changes, where that project has it.

### Agents and menus
- An agent that starts by itself no longer takes the place of the one you are looking at, and no longer closes that pane's open menu.
- Clicking the agent that is already in front, in the agents list, no longer closes its tab.
- While a menu is open its rows stay where they are: a new one waits for the next opening, and one that no longer applies turns grey. The keyboard keeps its place in the menu too.
- In a narrow pane that shows one agent, the view buttons are larger: they take the room the agent's name leaves.
- Every known kind of agent has its own original character and emoji, among them Gemini, Cursor, GitHub Copilot, Goose, Qwen Code, Kimi, Cline, Devin, Junie, Factory Droid, Amp, Auggie, Kiro, Mistral Vibe, Qoder and Pi. A tool Agora does not know keeps 🔷. Characters are shown when you choose them under Settings › Appearance › Agent look.

### Requests
- After you answer a request with the keyboard, the next request is selected as a whole, or the page's title when none is left, so the keyboard no longer starts again at the top of the page. Pressing Enter once more never answers the next request.
- The keyboard stays on a request's button during the short wait before it can answer again.
- A request to join waits a moment after it moves, so a quick second press cannot answer the wrong card. Home shows these requests in the same order as the side list.
- A request for permission, or a change of state, that a coding agent reports no longer shows up to a fifth of a second late now and then.

### Tasks and flows
- Grouped by agent, the board keeps the tasks nobody holds (**Unassigned**) apart from those held by an agent you cannot see, in the window and in the terminal. Grouped by machine, those stand under **A machine you cannot see** instead of **No machine yet**.
- A flow no longer starts a task over from the beginning when a failed check sent the work back and the message never reached its agent. The agent gets the task again with what the check said, and the number of tries the flow allows still counts.
- A shared flow's messages to an agent arrive in the order things happened. What several flows have to say at the same time goes to the leader as one message, and a pause that is over by then is no longer reported.
- A flow you stopped right after it gave a task out goes on correctly when you start it again, also for a task you had returned before.

### Other mends
- Viewing or pasting a shared clipboard item uses fewer requests. If you reach the request limit, the clipboard tells you to wait before trying again.
- Devices and trust suggests what to try when a browser cannot save its device key.
- In Turkish, token and context counts use “bin” and “milyon” throughout the window, so they read differently from memory sizes.

## 0.3.109

### In short
- The window has a new, calmer look: grounds instead of lines, less frame, and more of your work on the screen.
- Home shows everything that waits for you on one page, and you can answer it there.
- The Agents list has views: Card, Line, Detailed, Tiles, Table and Classic. Agents can wear a character.
- The task board shows more at once, and a card says who holds it and what that agent is doing.
- Machines and Office are easier to read, and Office is in the sidebar.
- Picking an agent, and opening or closing a conversation, is about three times as quick.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- If a flow is running, let its check finish before you update the machine that runs your Agora. A check that is running just then can lose its result: the flow pauses, says so, and goes on when you start it again.
- Coming from 0.3.104 or older: after the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- The built desktop app was tested by its automatic tests, not looked at on a screen with the new look.
- Windows confinement and the job runner stay off by default.
- On Windows, Git Bash itself can lose the first key typed after a terminal changes its size; this is not from Agora.
- **Coming from 0.3.101 or older:** in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### The new look
- Buttons, fields, cards and lists stand on a ground of their own instead of between lines. Menus, dialogs and requests keep their line, and High contrast and Classic keep every one.
- Page titles, cards, settings and the rows of the Agents list are closer together with a mouse, so more of your work fits. Under a finger every button keeps its size, and a theme that asks for a roomy layout keeps the old sizes. **Compact** takes clearly less room again.
- Corners are smaller and calmer, and chips, rows of choices and the search field are no longer fully round. A theme of your own that chose its corners keeps them; one that never did follows the new ones.
- An agent's terminal fills its pane, without a frame inside a frame. Its plan limits are a button beside the views.
- With two machines or more, a pane shows its machine's colour as a small mark before the machine's name. Before, it was a line under the tabs.
- The count of what waits for you is the same clear amber with dark figures in every theme. Switches are a little larger, the chosen option of a row of choices has a quiet edge, and an empty page shows its icon on colour.

### Home
- Home with something waiting is one page. Its title says how many agents need you; every request, machine asking to join and waiting agent stands under it as a card you can answer there. The agents at work, the reports to review and the unread messages follow. Before, Home opened the first request on its own page; that page is one press away, behind a card's **Review** or its row in the list.
- A request that cannot be read whole on its card, such as a file change, needs **Review** first: one press more than before. After an answer you are back on the page of cards.
- With only reports waiting, Home opens the Overview; each report is one press away in the list.
- The phone's bottom bar counts the agents that wait, as the window does, not each request.

### The Agents list
- The **View** button beside the filter chooses how the list looks. **Card**, the new default, says each agent's state in words, since when, and what it does or asks, beside its model, context and use. **Line** shows the most agents on one screen. **Detailed** adds the task, the plan, bars for context and processor, the branch and the changed files, and can be only for the agents at work. **Tiles** stand side by side, and **Table** has columns you can sort. **Classic** is the list as it was. If you had chosen a card design you keep it, and all designs are under **Card designs…**.
- The list reads as a tree: a group's title has its own mark, its agents stand further in, and one thin line joins them. A helper has a short line from the agent that started it. With the list by machine, a project folds and opens with a press, and folded it still says what needs you, what works and how many agents it has.
- A machine's or a project's name is no longer cut while there is room for it.
- Beside an agent, the **Needs you** panel shows that agent's figures under what waits: how full its context is, tokens used, processor and memory.
- On a phone the Next button beside an agent's name is an arrow and the number waiting, so the name keeps its room.

### Tasks and projects
- The task board's columns are narrower, Blocked and Done start as strips with their counts, and a card says who holds it, what that agent is doing and where, each on its own line. Press anywhere on a card to open its details; a press beside its title used to do nothing. **Conversation**, **Files** and **History** are in the card's **⋯**.
- A card whose agent waits for you has an amber frame and a **Review** button that opens the agent where you can answer it. Urgent is a small red mark.
- A project's page starts with its agents, their machines and how many tasks are done, and its tabs have pictures. The filters above its tasks are one line: search, agent, label, what the columns are and their order. Machine, role and priority are in **⋯**, and a filter in force shows with an × that takes it off.
- For a project that is on one machine, a task's details say that its description is kept there and cannot be shown here yet. Before, they said that the details could not be loaded and offered Try again, which could not help. The task's menu there no longer offers Move to › Backlog, because it never did anything.

### Machines
- The Machines list shows agents, projects and resource readings together. Press a machine's name to open its full page, or the quiet space in its row to see its readings and actions without leaving the list. **Update machines** is beside **Add a machine**, and the Health tab is called **All**.
- A machine keeps the connection state it last reported when this window loses the hub.

### Office
- **Office** is in the sidebar and in the phone's menu; the command palette finds it as Map too. The flat view keeps the name **Map**.
- How many agents a machine has, and which requests wait, is easier to see in Plan. Unread messages have a round badge.

### Conversations and team chat
- Type **@** in an agent's message box to complete the name of a file in the agent's folder. Only the name goes into the message.
- The message box is calmer: **+** holds images, commands and the large editor, and the model and its effort are one menu. The box grows by itself for a long message, and while an agent works you can stop its turn without clearing what you typed.
- Team chat gives the message list the full width until you open a message. Back or Escape closes the message and returns to the same row. In All messages, choose a recipient or open a message before you write. The subject has its own line, and bulleted lists show their marks.

### Appearance
- Settings › Appearance has **Corners** (From the theme, Sharp, Balanced or Round) and **Room** (From the theme, Compact or Roomy), apart from your theme's colours. The choice stays when you change the theme and follows you to your other devices.
- Agents can wear a character: choose **Logo**, **Character** or **Emoji** under Settings › Appearance › Agent look. Logo stays the default. A character takes the agent's own colour, and the signs for its state, for what needs you and for the leader stay where they are. The choice counts for this browser.
- Everything on a Settings page has the same width.

### Usage
- Usage shows the plan closest to its limit, when it resets, and which agent has used the most tokens since it started. Plan warnings stay amber until the limit is reached, when they turn red.
- Plan cards show their bars without the rings that repeated them.

### Speed and mends
- Picking an agent, and opening or closing a conversation, is about three times as quick: the window no longer works out the style of the whole page anew each time.
- In Safari, folding the right panel no longer makes the terminal beside it take its size twice when the machine is busy.
- Flows: a machine with a slow disk carries out a flow's stop and start in the order you made them. Before, a flow you started again could stay stopped on that machine, and one you stopped could go on.
- In a preview, what your browser had already sent to the program when it closed a connection now always reaches the program, also when the program reads slowly. Before, a part that still waited could be dropped.
- Usage can be scrolled with the keyboard, on a phone too. Screen readers tell the Details button from its tabs, and read a conversation's line of work with its visible words first. Voice commands can use the words shown on buttons.

## 0.3.108

### In short
- Conversations with agents are calmer to read: one line for each piece of work, no frames around tables and code, and the first changes of a piece of work stay in sight.
- You can search inside a conversation, and go back to any question you asked.
- An empty conversation offers the project's open tasks to start from.
- A flow no longer sends a task to Blocked when its agent cannot take it just then: another agent of the role gets it, or the flow pauses and says why.
- Files with thousands of changed lines open in about half the time.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- If a flow is running, let its check finish before you update the machine that runs your Agora. A check that is running just then can lose its result: the flow pauses, says so, and goes on when you start it again.
- Coming from 0.3.104 or older: after the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- On Windows, Git Bash itself can lose the first key typed after a terminal changes its size; this is not from Agora.
- **Coming from 0.3.101 or older:** in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Conversations with agents
- A conversation with an agent is calmer to read. What the agent did is one line ("Read 3 files, ran a command") with a coloured bar per step; press it for the steps. The step that runs now is shown with its last line of output, and a failed one says so in red. The first three changes of a line stay in sight as cards, and each turn ends with the files it changed. Names, avatars and times no longer stand between the messages: point at a message, or press it on a touch screen, for its time and Copy.
- Tables, quotes and code in a conversation are easier to read: no frames, more room, and code has **Wrap lines**. The plan line above the message box shows a bar for each step. With the keyboard you can now reach and scroll a wide table or long code, and **Jump to latest** no longer covers the step you moved to.
- Search in a conversation, in place: press the magnifier above it (on a phone, in the agent's menu). It counts the matching messages, marks the words where they stand, and Enter goes from one to the next. Older messages are searched when you ask for them.
- Go back to what you asked: beside a wide conversation there is a thin bar for each of your questions. Point at one to read it, press it to go there. In a narrow pane, on a touch screen and on a phone the same questions are a list, **Your questions**.
- An agent's empty conversation offers up to four of the project's open tasks to start from. Pressing one writes a request with the task's number and title into the message box; nothing is sent, and the task stays open, until you send it.
- Keyboard focus stays in the conversation after you stop a turn, answer a request, or jump to the latest message.
- On a phone, tapping outside the request bar now keeps the next request from pulling keyboard focus back to the bar.

### Flows
- When an agent's queue is full or its terminal cannot take a prompt, a flow gives the task to another agent of the role or tries again later. Before, the task went to Blocked and had to be moved back by hand.
- When an agent switches to acting without asking while a flow's task waits for it, the flow gives the task to another agent of the same role or pauses at it, on projects whose tasks live on one machine too. Before, the task went to Blocked there.
- When a machine stops allowing flows while a task waits there for its agent, the flow pauses at that task and its leader is told why. Start the flow again and the task is given once more. A task you moved to the Backlog meanwhile is left alone.
- When a flow's time ends while a task waits for its agent, the task stays with the flow and goes on when you start the flow again. Before, it could go to Blocked instead, and the leader was not told that the time was over.
- A task you take out of To do while a flow waits to give it to an agent is left alone. Before, the flow could still give it.
- A flow's leader hears again that a task waits for a plan limit when the flow was stopped and started again, or replaced.
- A task a flow gives a second time because the first prompt never reached its agent keeps the reviewer's note, and a task a flow moved to Blocked says so once in its history, not twice.
- When you choose a flow to stop in the terminal client, the hint now says Enter selects the flow. It used to say Enter selected an agent.

### The window
- A file with thousands of changed lines opens in about half the time in the changes view, and **Show all** holds the window up less. After **Show all** is pressed with the keyboard, the arrow keys scroll the diff.
- In a narrow agent pane, the sign that an agent runs without asking (or asks less) is always in sight again, with "confined" beside it and **+N** for the rest; the words about changed files make room for them.
- Vietnamese text is drawn in one font. Before, letters with two marks (as in "Việt") came from the system's font in the middle of a word.

### Agents and machines
- An OpenCode 2.x agent starts in a few seconds instead of after 20 seconds: Agora answers the question OpenCode asks first while the agent is still starting.
- An agent's folder on a slow network drive gets its count of changed files too: a drive that needs more than half a second for each answer is given up to three seconds.
- After a restart, an agent whose folder was slow to answer and turns out not to be one this machine brings back now says so, instead of waiting with no reason.
- `agora hub takeover --from FILE`, when it stops after copying the data, says where the copy is and that the next try needs `--replace`.

## 0.3.107

### In short
- Every agent has a **Tasks** view: what waits for your decision, what it works on, what it was given and what it finished.
- Pictures you send to an agent are shown at a readable size, and a press opens one large.
- A flow says when a task waits for a plan limit and until when, and gives a task to a free agent before a busy one.
- The terminal client shows and stops every active flow on a board.
- The Linux packages of Cursor, Amp and Autohand are no longer refused when you install them.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- If a flow is running, let its check finish before you update the machine that runs your Agora. A check that is running just then can lose its result: the flow pauses, says so, and goes on when you start it again.
- Coming from 0.3.104 or older: after the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- On Windows, Git Bash itself can lose the first key typed after a terminal changes its size; this is not from Agora.
- **Coming from 0.3.101 or older:** in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### An agent's tasks
- Beside Terminal, Conversation, Files and Changes, and on the phone, **Tasks** shows an agent's cards: what waits for your decision, with the decision in place; what it works on, since when and at which step of a flow; what it was given and has not begun; and what it finished. What a flow or somebody else decides stands under **In review**.
- A card on a machine's own board can be given to an agent from the window and from the terminal client, as on a shared board.
- The view's button counts what is open. An agent with no card is offered the ones waiting on the board.
- A web address in a report opens, on the board too.

### Conversations with agents
- Pictures you send to an agent are shown at a readable size. A press opens one large; there you can go through the pictures of the same message and save one.
- In a long conversation, **Jump to latest** and sending a message put away the older messages you had opened, so the window stays quick. **Show earlier** brings them back.

### Flows: giving tasks
- A task that waits because every agent of its part has used up its plan says so and when the limit resets, on the card, the board's flow line and the Flow page, and in the terminal client. Before, the card said the task was with that agent.
- On a shared board a flow gives a task to an agent that is free before one that is busy or waiting for you.
- A card given back to its flow stays with that flow until it gives the card again; another agent can no longer take it in between.
- When an agent gives a flow's task back with a reason, the next agent the flow gives it to reads that reason.

### Flows: checks and reviews
- A flow with a check no longer stops at every task on a machine's own board without Review: the check runs in the folder of the agent that reported the task. A flow that stands there goes on when you start it again.
- When a reviewer keeps a review for two hours without reporting it, the flow tells the project's leader once. The time its computer sleeps does not count.
- A check whose agent gives up the task just as the check ends pauses the flow at once, instead of only after the check's time limit.
- A flow started again with a new end date applies it to work already under way: a nearer date ends a running check on time, a later one no longer cuts a check short or takes back a waiting task.
- Agents read more clearly what a flow expects of them: what happens after their report, not to pass the task on by themselves, and not to give back a review they cannot do.
- When a reviewer sent work back and the flow has no step for that, the leader hears exactly that, and a flow's message to the leader names the task.

### Flows: in the window and the terminal
- When a flow cannot be started or stopped, the message says why, in the window and in the terminal client.
- The terminal client shows every active flow on a board and lets the owner stop each. It shows the default limits instead of `0`, and a state it does not know as Unknown.
- On the board of a machine of its own, a card in a flow says its step in words, and its owner can stop the flow for that one task there.
- A card whose report waits for your decision says "Waiting for your review" in every kind of flow.
- On a phone, the Flow page shows why a task paused and what to do next, **Open board** leads back to the project's tasks, and long flow names wrap.
- In a narrow window the Flow details use the whole width, and what a team's leader may do is no longer cut off.

### The window
- A project's own pages (tasks, Flow, Team, settings) load on their own once the window is drawn, or at once when it is opened at a project. The first load is smaller.
- Fixed: in the Mac app and in some browsers, when a page of the window could not be loaded once, Reload could keep saying that Agora was updated, until Agora was opened anew.
- Switching a diff between unified and side by side keeps its colours and does not repeat the work.
- The 3D Office keeps its camera buttons together when the side panels leave little room.
- While one window waits for a busy activity log, other windows are no longer held up.

### Messages and the board
- When an older version of Agora kept an agent's unread mail, the senders are told about every item it never read.
- When the archive of a shared board is full, it no longer drops a card that another card still reviews.

### Machines
- When a network drive goes away while Agora reads a folder on it, the changes of the other agents' folders keep coming.
- On Windows, when Agora will end with the terminal that started it, every later `agora`, `agora web` and `agora desktop` says so too, not only the first start.
- `agora down` in the instant a part of Agora ended by itself counts as the stop you asked for, with exit code 0.
- `agora doctor` names a file in your `manifests` folder as passed over exactly when your machine passes it over.
- When you tell a machine to follow a new Agora at the moment it learns of a newer one by itself, the newer one stays. A takeover also looks once more, after copying the data, whether another machine took over meanwhile.
- Installing an agent package whose program is listed as `./name`, as those of Cursor, Amp and Autohand on Linux are, no longer stops with `archive_unsafe_path`.
- Your own status line is run under Agora again when its command only holds the words of Agora's own, as `my-agent statusline.sh` does.

## 0.3.106

### In short
- Flows are more reliable: a task waits for a free agent instead of getting lost, a card you decide on stays decided, and a paused flow says why and how to go on.
- You can give a card back to its flow, stop a flow that has used up its tasks, and see before and after a flow ends that it does.
- The 3D Office uses your machine colours, shows where someone needs you, and is downloaded only when you open it.
- The window downloads less, on the first visit and after small updates.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- If a flow is running, let its check finish before you update the machine that runs your Agora. A check that is running just then can lose its result: the flow pauses, says so, and goes on when you start it again.
- Coming from 0.3.104 or older: after the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- On Windows, Git Bash itself can lose the first key typed after a terminal changes its size; this is not from Agora.
- **Coming from 0.3.101 or older:** in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Flows: giving tasks
- By default a shared flow takes matching cards from **To do**, in the board's order, not from the Backlog. If matching cards are still in the Backlog, the flow links to the board.
- A flow waits for a free agent, tries another one when a machine refuses a task, and withdraws a task that has not reached its agent when you stop the flow.
- On a machine's own board and on a shared one, a flow does not give a task to an agent whose plan limit is nearly used. Another agent gets it; when all are at their limit the task waits until one resets, and the leader is told.
- When an agent's session ends, the flow goes on with the next task, also when nobody has the board open. After a restart a task that never reached its agent is open again.
- After a handoff the card stays in the flow only if the new agent fits that step. When a shared flow cannot check a task after a handoff, it pauses and says what to do instead of using the folder of the agent before.
- Time a machine was asleep no longer counts toward the reminder for a task an agent holds. When many flow notices come at once, the leader still gets them, a little later.
- When a flow is about to give a card, the window and the terminal say how to stop it for that task, so that you can take the card yourself.

### Flows: checks and reviews
- Accepting or returning work counts at once, also while a review is out. A late review cannot change your decision, and checks and reviews not started yet are skipped.
- A review goes to somebody else than the author, and waits for one when only the author is free. It goes to another reviewer when the first leaves without a reason.
- Reviewers see how to accept work or send it back with a reason, and the developer gets that reason.
- Checks for one agent run one at a time, and wait while the project is pausing or the machine is busy with another check.
- On Linux and macOS a check that ends, times out or is stopped also stops the background processes it left that Agora can still identify.
- Jobs and checks make sure that they run in the agent's own project folder.

### Flows: pauses, stops and the end
- A paused flow says why and how to go on when the cause is known, in the window and in the terminal; the card warns when a check may already have changed files. A missing check result pauses the flow instead of leaving the task running for ever.
- Starting a flow again can continue a paused check instead of pausing at once, and the checks of the last hour still count. When another machine has not heard of the restart yet, the check is tried again for up to five minutes.
- After an agent named in a flow restarts, confirm that agent and the check goes on. Confirming the same agents keeps the flow at its step.
- **Needs you** tells you before a flow ends and again when it has ended, with the number of tasks still in it. **Open flow** leads to its controls, **Later** puts the reminder away.
- **Give back to the flow** on a card the flow blocked puts it in **To do**; on a shared board also in the terminal's task details: press `t`, then `y`. Any card moved to **To do** is picked up again.
- You can stop a flow after it reached its task limit. Stopping and starting a shared flow at once no longer leaves it stopped on another machine.
- Turning flows off on a machine returns tasks still waiting there and stops running checks.
- You can no longer turn Review off while a flow needs it, and setup refuses steps that would move a card straight to Doing.
- Flows of the same name in different projects no longer delay or hide one another.

### Flows: setup and history
- Setup keeps quotes and line breaks in a command, asks before it discards what you changed, and leaves a saved command alone when the quotes do not match.
- A report says when the flow still has work to do on it before your decision, and setup does not count cards the flow set aside until you put them back in **To do**.
- Each way back shows its own limit, and the card shows how often it went back in all.
- A flow's history describes its steps in English or Turkish, in the window and in the terminal.
- If saving **Flow permission** fails, the desktop window shows the last saved setting and keeps your choice for another try. Screen readers read the choices in the window's language.

### The 3D Office
- Buildings use your machine colours, and roof lights show where someone needs you. The Office shows how many agents need you; select a building's count to go to a waiting agent.
- By default it opens in 3D on a desktop and as a plan on phones, with all three views in one place.
- Agent search results show the project, the machine and both ends of long names.

### The window
- The first visit downloads fewer files, a desktop skips the phone's screens, and a small update needs a smaller download.
- Long names of machines no longer push agent names out of the Agents list, and **Needs you** keeps the ends of long names, so you can tell agents and machines apart before you approve.
- Lists have thinner scrollbars and keep their counts visible when a heading is narrow.
- On a phone you can look around the demo without being sent to sign in after the first tap.
- The Turkish window and manual use the same words for the same things, and the manual explains how agents hand on tasks.

### Agents, tasks and jobs
- A newly started agent can use the shared board at once.
- When a file is in use, the refusal names the path in the way and says why waiting may not help.
- After another machine takes over as the hub, new tasks do not get recently used numbers, and a recent task is not given twice.
- Two quick changes to a team no longer cause a false warning that a machine has a newer team.
- On macOS, and on Linux without a user service manager, stopping a job, reaching its limit or restarting after a crash also ends the background work it left.
- A full disk is less likely to make a running agent stop at the next restart.

### Machines
- On Windows, starting from a terminal that must end Agora with it no longer says that Agora keeps running after you close the window. Task cards there lose their branch and History button less often when Git starts slowly.
- On macOS, `agora doctor` says when something else can reach the agents' project folders.
- SSH uses connection sharing also when you turn it on later, and removes its own port forwards when it ends.
- Mac benchmarks, and Linux jobs without a user service manager, show processor time and memory during and after each run.

## 0.3.105

### In short
- A machine, a project, a kind of agent or a state in the Agents list can have any colour you like.
- The number of unread messages beside an agent is true again, and a message that crossed with one of the agent's own is no longer skipped.
- A first visit to the window has less to load: its font files are a quarter smaller and everything else is packed more tightly.
- A standby copy of your Agora waits for room when its disk is full, instead of stopping.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- After the update an agent may get a few older messages from other agents once more, or be told once that there are older ones it may not have read. This happens once.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- On Windows, Git Bash itself can lose the first key typed after a terminal changes its size; this is not from Agora.
- **Coming from 0.3.101 or older:** in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### The window
- A machine, a project, a kind of agent and a state in the Agents list can have any colour, not only one of four: choose **Custom colour…** and pick one, or type its code. Names, icons and lines stay readable whatever the colour, in dark and light, and **Back to the automatic colour** undoes the choice. Machine and project colours follow you to your other devices, as before.
- A group's title drawn as a card stays readable under the pointer, in every look. In the solid look the head lost its colour there and its light words stood on a light ground (or dark on dark). Now it keeps its colour, a shade stronger and with a thin line around it, and its + and ⋯ buttons, pressed or reached by the keyboard, are drawn to match.
- The window's font files are a quarter smaller, so a first visit has less to load. Every letter looks as before.
- The window loads about 4 % fewer bytes the first time, and the program is a little smaller: its web files are packed more tightly.

### Your agents and their messages
- The number of unread messages beside an agent is true again. Messages an agent had read before a restart of Agora no longer count, and a message that crossed with one of the agent's own is no longer skipped: the agent gets it with its next look into its inbox.
- An agent is no longer told again, after a restart of Agora on its machine, of messages it had already read.

### Machines and your Agora
- When the disk of the machine that keeps a standby copy of your Agora was full just while the copy moved on to a new version, the copy stopped. Now it waits for room and goes on; if the new version does not start, the version from before comes back.
- `agora status` says again that a standby copy runs once it has been started again after a crash. It went on saying "not running" for as long as the copy ran.
- On a busy Windows machine the check whether an agent's folder was made again starts Git four times instead of seven, so it says less often that the folder did not answer in time.

## 0.3.104

### In short
- Restarting an ended Claude agent brings the whole conversation back also when Claude Code had moved it into a new file.
- An OpenCode agent starts without a wait of half a minute and has Agora's tools from the start. If it cannot reach its AI service, its chat says so.
- When a machine is very busy, a restart or an update of Agora waits for the agents that kept running, instead of showing them as interrupted.
- The activity log shows when someone made a sign-in code for a team member.
- You can set how often messages from other agents may wake an agent on a machine.
- On a Mac, a job says how much processor it uses, as on Linux and Windows.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- On Windows, Git Bash itself can lose the first key typed after a terminal changes its size; this is not from Agora.
- **Coming from 0.3.101 or older:** in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Your agents through a restart or an update
- When a machine is so busy that Agora's helper process, which keeps the agents running, takes 10 to 30 seconds to answer, a restart or an update of Agora now waits for it. Before, Agora came up without those agents: they ran on, but were shown as interrupted until it started once more.
- A machine that brings its agents back by itself in folders its owner listed (`resume.folders`) starts also when such a folder lies on a network drive that does not answer. The agent there comes back once the drive answers.
- Restarting an ended Claude agent goes on with the whole conversation when Claude Code moved it into a new file while it ran. Before, the restart began from the older file, without what was said since.
- When the power goes in the middle of an update that changes your Agora's database, the next start again keeps a copy of the database from before, so the update can still be taken back. This update does not change the database's form.
- A shared tool that replaces its own program while it runs is no longer started a second time.

### Your agents and their messages
- An OpenCode agent starts without a wait of half a minute, and has Agora's tools for working with the other agents from the start.
- When an agent such as OpenCode cannot reach its AI service and keeps trying without a word, its chat now says so after half a minute, with the last errors it wrote. Before, it only looked busy.
- Two lines in a machine's policy file set how often messages from other agents may wake an agent there. `mesh.wakes_per_hour` is the most times in an hour (1 to 60, usually 20), and `mesh.wake_quiet` how long nobody may have typed in its terminal before (`30s` to `1h`, usually 2 minutes). More wakes use more of your plan. Where Agora knows how much of the plan is used, an agent near its limit gets no more than the usual number. `agora doctor` names the numbers and a line that Agora did not take.
- Waiting messages to a chat agent keep their order when the agent begins a turn by itself just as its last one ended. After Stop in that moment the next waiting message is sent, and the queue no longer stands still.
- In a flow whose decision step is written above its check, a task that passed the check now goes on to the reviewer. Before, it was put back on the board and given out again as if the check had failed.
- An agent whose inbox is full keeps the notice that a message of its own did not arrive. Before, the next message from that machine could push the notice out unread.
- A stray escape character in an agent's error output no longer joins two lines or leaves formatting codes in the message.

### Machines and your Agora
- The activity log now shows when someone made a sign-in code for a team member with `agora hub user login`. Before, only the use of the code was shown. The code itself is never in the log.
- On a Mac, a job an agent runs (a build, a test) says how much processor it uses while it runs, and how much processor time it took when it is over, as on Linux and Windows.
- A Mac that came back from an update with its old version and is switched off later is no longer said to be kept off the local network by macOS.
- A machine's log (`node.log`) says when the connection to your Agora is back, after how many seconds and how many tries.
- The list of workspaces opens also when a network drive no longer answers. If an agent's folder lies there, every workspace counts as in use and none is removed until the drive answers. A workspace whose own project lies there is shown with "Git could not answer" and stays.
- Agent packages whose archive pads file sizes and permissions with spaces now unpack correctly. On Windows, installing stops if an archive contains a link whose target cannot be read.
- Preview cookies with a very long lifetime now last until the preview ends instead of expiring at once.

## 0.3.103

### In short
- An agent comes back from a restart with its true last state: what it did in the last seconds is no longer lost when Agora or the machine ends without warning.
- If a new version ever has to change your Agora's database and does not start, the version before finds its database again.
- Agora starts even when a project's folder does not answer, such as one on a network drive that is gone.
- You can let Claude Code agents read and send messages between your agents without asking you each time. It is off until you turn it on.
- The phone has a project's tasks whole again: add, sort, group and filter them.
- The titles of the groups in the Agents list can be cards in the group's colour.

### Before you update
- Update the machine that runs your Agora first, then the others, then reload open windows.
- If another machine keeps a standby copy of your Agora, update it too. Its copy goes on with the new version by itself a minute or two later; you need not restart anything for it.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- On Windows, Git Bash itself can lose the first key typed after a terminal changes its size; this is not from Agora.
- **Coming from 0.3.101 or older:** in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards once more. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. Projects shared by two or more machines are not affected.
- Coming from 0.3.101 or older: should the new version not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Coming from 0.3.101 or older: if you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Your agents through a restart or an update
- An agent's last state is now written to disk within a few seconds. When Agora or the machine ended without warning, an agent could come back with an older state: shown as working though it had finished, or not told to carry on though it was working.
- An update that changes the form of your Agora's database now does so in a copy. If the new version does not start, the version before it finds its database unchanged or gets it back. The database from before stays on the machine for 7 days, and `agora status` says where. This update does not change the form.
- A machine that keeps a standby copy of your Agora now runs that copy with the new version too, by itself, a minute or two after its update. Before, the copy went on with the old version until the machine or its login service started again, and could stop following your Agora until then.
- When Agora starts on a machine that is very busy and cannot end a leftover agent at once, the other agents that kept running stay fully connected: they are kept again at the next restart, and new agents are kept as well.
- An agent that starts again after a failure goes on in its conversation also on a machine that is very busy just then. Before, one that had not been spoken to since it was resumed could come back empty.
- A chat agent keeps running over a restart also when Agora stops in the moment its connection to the agent's keeper was lost.
- Continuing an earlier Claude Code conversation from the start window now brings all of it. When Claude Code had moved the conversation into a new file while it ran, only the part before the move came back.
- The windows for restarting and updating a machine now say truly how many of its agents keep running and how many stop. An agent left from before a restart that still runs is shown as such, and that Agora takes it up at its next start.
- When an agent's folder is deleted and made again as another project, Agora no longer shows that project's files and changes under the agent, and does not start the agent again in it. The window says that the folder is gone or belongs to another project. When the same project is there again, for example cloned anew, everything is shown as before.
- An agent whose process outlived its machine's Agora says "Still running" in the lists and on its page, no longer "Stopped with its machine".
- An Antigravity agent whose command or helper agents still run in the background is now shown as Working. Before, it was shown as Idle until it went on by itself.
- After Agora restarts, an agent whose screen was kept no longer now and then prints its conversation a second time on a busy machine.
- On Windows, an agent whose program ended in the seconds before you signed out, shut down or restarted is now offered to Resume after the next sign-in, like the others. It is never brought back by itself.
- `agora down` right after the window that ran Agora was closed, followed at once by `agora`, no longer says that Agora's address is in use: `agora down` now waits up to 5 seconds for the service that is still ending.

### Messages and tasks
- **Claude Code agents can read and send messages without asking you, if you choose so.** Run `agora wing message-tools allow` on a machine, in a terminal of your own; it says what the risk is and asks for your yes. It is off until you do, covers messages only, and an agent gets it at its next start. `agora wing message-tools ask` takes it back.
- An idle agent in standby that was told of a message and did not read it is told once more after 30 minutes and a last time two hours later, not while its plan's limit is near or reached.
- A first message to a WrongStack agent is no longer typed into its open panel list (`/panels`); it waits.
- An image you send to a chat agent is removed from the agent's machine once the agent has read it and answered, so a long conversation no longer runs out of room for images. When the turn fails or you stop it, the image stays. Agents that open images by their path, as terminal agents do, keep them until they end, as before.
- A task card that an agent makes or changes in the very last moment before Agora stops on a machine is never confirmed and then lost: the agent is told to ask again instead.
- A permission request for a shell command that begins with `{` shows the whole command. Its card could show only a part of it.
- A card's flow shows its note and the check's output apart, also when the note has more than one paragraph.
- On Windows, `agora agent standby on` and `off` no longer say there was no answer when another program, such as a virus scanner, held the answer's file for a moment.

### Machines and your Agora
- Agora now starts even when Git gives no answer for a folder, for example on a network drive that is gone. It waits less than a minute, starts without that project and says so. An agent that is to go on there comes back by itself once the folder answers. Before, Agora waited without end and no window could reach the machine.
- When the folder of one agent lies on a network drive that no longer answers, the changes and shared folder notes of the other agents on that machine go on being kept up to date.
- A machine reached over SSH is no longer shown as not connected while your SSH settings share one open connection to it. Before, Agora said the tunnel had ended and dialed again and again, although it worked. When your Agora stops, only its own tunnel is closed on that connection. We have not tried it where your Agora itself runs on Windows.
- The way-in card in Settings can turn a proxy's public name on or off (a tunnel in front of your Agora, such as Cloudflare's), signed by your device and done on the machine that runs your Agora. It shows the name and the header first and asks you to acknowledge that anyone who knows the name reaches the sign-in page. A proxy set on the machine with more than one name stays the command line's. The machine can turn this off with `remote.from_window = off`.
- The card for a public name gives the lines a Cloudflare Tunnel needs for that name and your Agora's port, ready to copy. We have not tried it with a real Cloudflare Tunnel yet.
- A machine's **Jobs** say what a running job uses (processor, memory, and its memory cap), and why an ended one did not finish: its time limit, its memory cap, a restart, or why it never started.
- On Windows, Agora's service starts faster: it no longer reads its whole program twice at every start. The first such reading of a new copy took about half a second.

### On the phone
- Add task is back on a project's tasks. It had been missing there since 0.3.61.
- A project's tasks can be sorted, grouped and filtered by agent, machine, role, label and priority again: **Show**, beside the search, opens the choices and says how many filters are on.
- Home and **Agents** show how many Team chat messages an agent has not read. The agent's page (over a terminal, its **⋯** menu) also says why they wait and opens them.
- The words of an unfinished task, an edit of one or a note on one are still there after the phone has dropped the page or the window was reloaded.
- Five small controls are as large as a finger: the switches on Clipboard, the edges of a folded board column, the message box before a second line, **Drop the queue**, and the button that removes a picture from a message.
- A job's state stands right under its command, not at the foot of its row beside Cancel.

### The window
- The titles of the groups in the Agents list (machines, projects, agents, states) can be cards in the group's colour. Choose Tint, Card, Solid or Line under Agent card designs, Group titles, for all of them or for each grouping, and pick a colour for each kind of agent.
- On Linux, Alt+V in the Agora app pastes an image every time, also when an input method (IBus, Fcitx) passes the keys on without their time. It worked once only.
- The 3D Office opens without holding the window on a computer that draws without a graphics card, such as over a remote desktop: its first opening held everything for about a second.
- Drop-downs are as high as the other fields in the macOS desktop app and in Safari, where they were half as high and hard to hit with a finger.
- A machine that is offline and has a long name no longer pushes the count of agents that need you out of a narrow Agents list. The offline time steps aside there; it stays in the title's tooltip.
- Selecting elements in a preview very quickly, one after another, now says to try again instead of saying that the page cannot do it.
- Running times read in the window's language ("1 sa. 29 dk." in Turkish); English is as before. The activity log says the owner and how someone signed in in words.
- Turkish: about thirty texts in the window read more naturally and use one word for one thing (çevrimdışı, mesaj, token, "Devam et").

## 0.3.102

### In short
- An update no longer puts new agents into the old program that keeps your agents running: a new one starts beside it, and the old one ends by itself with its last agent. You need not do anything for it. If that program was started by 0.3.93 or later, you see no difference this time; it matters for older ones and for later updates.
- A machine that is very busy, or whose list of agents was damaged, keeps its running agents.
- A machine that did not come back online after an update that failed now comes back by itself, on the version before.
- You can pause all agents before a restart and bring them back with their conversations.
- An agent with many messages sees the new ones again, and unread messages follow a conversation you resume.
- Claude Code with work in the background, and Codex with its other input signs, get their messages.
- Task cards of a project on one machine survive a restart.
- After a takeover, the new machine can keep running your Agora, and the old one can stop.
- A machine reached over SSH comes back by itself after its line was cut, and the window says why one is not connected.

### Before you update
- Once more in this update, because 0.3.101 is the version that stops: in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards. Before you update, open such a project's board in the window and take a screenshot of the open cards, or copy them. From 0.3.102 on they are kept. Projects shared by two or more machines are not affected.
- This also holds for one last time: should 0.3.102 not start on a Windows machine while another program holds Agora's file, that machine can stay offline until the next sign-in.
- Update the machine that runs your Agora first, then the others, then reload open windows.
- If another machine keeps a standby copy of your Agora, update it too.
- If you keep an old, unchanged copy of one of Agora's own agent descriptions in your `manifests` folder on purpose, change one character in it: an unchanged old copy no longer replaces the newer one.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Your agents through a restart or an update
- After an update, new agents no longer go into an agent keeper from the earlier version: a new keeper starts beside it, and the older one
  ends by itself with its last agent. No agent is ended or moved for it, and nothing has to be done. `agora update` and the window say
  when agents still run in an older keeper and what that means until they end.
- An unchanged copy of an older built-in agent description left in the manifests folder no longer hides the newer one after an update:
  the built-in one is used and the file stays. A copy you changed still wins; `agora update` and `agora doctor` name it when it is older,
  and `agora manifests set-aside KIND` renames it so the built-in one is used.
- A machine that is so busy that Agora's own process there answers late no longer costs its agents: they were ended and started again
  after 10 seconds, and now they go on. Until it answers, starting and stopping an agent on that machine is refused with the reason.
- A machine whose list of agents was damaged or removed keeps its running agents at the next start: it now writes a second copy of the list and uses it then. Before, all of them ended.
- If an update does not start and Agora goes back to the version before, the machine now always comes back online. On Windows, another program holding a file for a moment could leave it offline until the next sign-in.
- If a Linux machine stays online on the older version for 90 seconds after announcing an update restart, the window now explains how to check whether an administrator needs to finish the update.
- You can now pause all agents of a machine before you restart it: **Pause all agents…** on the machine's Updates tab, or
  `agora agent pause --all`. The agents are told to save their work and start nothing new, and once they are ready they are stopped. After
  the restart **Resume all** (`agora agent resume --paused`) brings them back with their conversations, or they go on by themselves when you
  chose that. A project's Overview and `--project ID` do the same for one project's agents.
- The terminal window (`agora tui`) shows an agent that a pause stopped as paused, and brings it back with the keys for resume and start again.
- After `agora down --agents` or a restart of the machine, an agent that comes back in the same conversation within a day reads the
  messages it had not read before; one started on a new conversation does not, and their senders are told. A sender whose message
  waits unread ten minutes meanwhile is told once that it waits for the resume.
- When Agora itself brings back a chat agent that was in the middle of something, it now tells the agent to check where it stopped and then
  carry on, as it already did for terminal agents. Before, a chat agent came back and waited. The conversation shows that Agora said it.
- When the disk was full as the local service died, an agent whose last state could not be saved is no longer brought back by itself or for mail: it waits with its Resume button. Before, an agent you had stopped could start again.
- An agent that went on running after Agora's service was killed, under another program name than the one written down, is ended by Stop. Before, Stop was refused and you had to end its process on that machine yourself.
- `agora down --agents` now also works when the process that keeps the agents no longer answers: after 10 seconds it ends the agents
  itself and names each one, and it names any it cannot be sure about and sends them nothing.
- When Agora's background service on a machine crashes moments after a program started in a terminal, the mouse wheel, clicks and focus
  still reach that program once the service is back. Before, what the program had just asked for could be lost for up to a second.

### Messages that reach the agent
- An agent that has received many messages sees a new one again. Its `inbox` tool used to start with the oldest messages kept, so with more than 50 of them a new message never appeared and the agent was woken for it again and again. It now starts with the first unread message and says how many are left.
- **A Claude Code agent that has finished its turn and still has a monitor or several background tasks gets its messages again.** Agora knew only
  the line Claude Code shows for shells, so such an agent counted as not ready, and no message or prompt reached it.
- A first message should now also reach a newly started Codex with the effort "ultra", whose input box has another sign in front, and one that shows small stars around its empty box.
- When a message wakes Claude Code, Codex or a chat agent and the agent itself says that its turn began, the agent that sent the
  message is told so once, also on another machine once both run this version. Its unread chip says
  "started" then too. When that is not certain, nothing is said.
- When messages wait for an idle agent in a terminal and Agora cannot tell it, the agent's unread count now says why: text stands in its input box, or its terminal is too narrow. The count's tooltip says what to do.
- A terminal agent that has gone quiet now says which tool it is waiting for, such as "Waiting for inbox_wait, 6 min". This works for Claude Code and Codex. Only the name of the tool is shown, never what the agent asked of it.
- Agents are told less often about uncommitted or unpushed work in a shared folder. While somebody is working there, a second notice comes at the earliest after half the set time (one hour by default), and only when the work has grown a lot. These notices wait in the inbox and no longer wake an idle agent.
- An agent that cannot save a task because the machine's disk is full is now told so. Before, it was told that the board could not be reached, and it waited for a connection.
- An agent whose message is refused because the other agent's inbox is full is now told that. Before, it was told that it was sending too fast.

### The board and flows
- Task cards in a project on one machine now survive a normal restart even without Review or a team. When the project becomes shared, the machine saves the handover before sending it so a lost answer can be repeated safely.
- **Add task** no longer makes the same task twice when the answer was lost and you press it again. This holds after a restart too, on a shared board and on a machine's own board. Your Agora, or the machine for a board of its own, must be on this version.
- A team member with a role this version does not know (written by a newer version) no longer keeps a machine's whole board from opening. All cards and teams come up, only that member has no role until you give it one, the board as it was is kept in a file beside it, and `agora doctor` says who it is. A board an earlier version had set aside for this comes back by itself.
- When you accept or return work that a flow had reviewed, the review's own card is done too. Before, returning the work put the finished
  review back on the board, where another agent could take it, and a review that came in after your decision asked you a second time.
- In the terminal client, a task's card now shows a flow's last note and its check's output under their own headings; before, they ran together.
- A blank line in a flow note used to make the rest look like the result of a check. The card now says that the text may be more of the note or output from a check.
- **A machine whose board moved to the shared one no longer writes `could not settle orphaned claims` into its log at each start.** Nothing was
  wrong there; the line stays for real failures.

### Machines, and moving your Agora
- After you move your Agora to another machine with `agora hub takeover`, it asks once whether that machine should run it from now on. Yes starts it there, also after a restart, and that machine follows the new address by itself. No, or Enter, leaves everything as before.
- When another machine took over your Agora, `agora` on the old one asks once whether to stop starting the old one there. Its data and its other settings stay.
- A machine whose Agora had once been taken over by another machine could not be joined to a different Agora: at its next
  connection it went back to the old one's address and then reached neither. It now stays with the Agora you join it to; join a
  machine this happened to once more. What it kept of the old one is set aside, never deleted, and `agora doctor` names it.
- A machine that joins another Agora no longer sends it what happened there before. The new Agora sees the projects, the running agents
  and those you can resume, waiting requests and open cards, and everything from then on; no agent stops. The earlier activity record
  stays on the machine: joining says where, and `agora doctor` lists each kept file with its size. A takeover you signed keeps its
  history as before.
- A machine reached over SSH comes back by itself after its line was cut. The old connection used to keep the port on that machine for a long time, sometimes hours, and no new one could be made. It now frees the port within a minute and a half. Where the SSH account may run no command, or your SSH settings share one connection between sessions, the tunnel works as before.
- `agora hub ssh` says why a machine reached over SSH is not connected: its port is still held by an earlier connection, it refused the sign-in, its SSH key is not known, or it cannot be reached. Before, it said only that ssh had ended.
- The Machines page says why a standby machine cannot take over now, and why an offline machine is not reached over SSH. Before, the
  first looked ready and the second only said "offline".

### Access and shared items
- Adding a person, raising a role, sharing a project with `agora hub user`, and `agora hub metrics-token create` now give access only
  together with the entry in the activity log: when the entry cannot be written, the command fails and nothing has changed. Taking access
  away still works then, with a warning. The same holds for `agora hub fleet`, `agora hub remote-helpers` and `agora password`: turning
  the two on and removing the password need the entry; turning them off and setting a password do not.
- `agora hub plugins on|off`, `key set`, `install` and `upgrade` say in plain words when the change was made but its entry in the
  activity log could not be saved, as the other owner commands do.
- An Agora whose clock reads far ahead for a moment no longer deletes every sign-in: one that looks ended then is refused, and counts again once the clock has been right for a quarter of an hour. A window that was refused in that time still asks you to sign in.
- A shared MCP server or prompt you took back no longer returns after a restart when its file could not be deleted at that moment.

### The window
- An agent you looked at on one device no longer says **New** on your others, and closed agents you clear from the list on your phone leave it on your computer too.
- An agent that finishes while you are on Home or Projects is marked **New** and plays its sound, also when it is the one open under Agents. The window took it for looked at.
- A window you open or reload shows at once that an agent has a browser open on its machine. Until now that line could take up to five minutes to appear.
- In the desktop app on Linux, Alt+V pastes a copied image into an agent's terminal. Until now it had to be saved as a file and dropped there.
- On an agent held offline, a Linux machine's label now says "Confined to its folder, no internet" instead of "no network", since programs
  on that machine can still be reached. Where a machine's system cannot fully close the way out, pointing at the label says that it protects
  against mistakes, not against an agent that tries to get out.
- In the 3D Office, a bar above each working agent makes it easier to see who is working from across campus, even with motion paused.
- A WrongStack chat agent can now start on one of its earlier conversations in the chosen folder: the start window lists them by
  their first prompt and date, and a picked one is loaded as it was or not started at all, never replaced by a new one.
- When a chat message takes time to send, the box now says it is waiting for delivery confirmation. Your text stays in the box while you wait.
- An ended agent whose output is no longer on its machine shows that line alone, without a search field that had nothing to search.
- When a window closes with commands still on their way while Agora's storage is busy, your other windows no longer stand still for that time.

## 0.3.101

### In short
- Agora now waits with the first message for an agent that is still loading, and tries again if it was not taken. WrongStack 1.8.24 should get its first message too.
- A direct message from the project's leader can now begin an agent that was opened with nothing to do.
- Flows go on after an update of Agora.
- Removing a device now signs it out too. If a device has not connected since this update, also end its sign-in under "Where you're signed in".
- After a restart you see why an agent did not come back.
- The last screen of an ended terminal agent stays readable for up to 24 hours.
- Claude Code and Codex agents at work hear at once when another agent writes to them.
- Unsent words to Everyone and in Team chat survive leaving the room or a reload.
- Many quiet agents cost less, most of all on Windows.

### Before you update
- If you go back to 0.3.100, a device you removed there stays signed in until you end its sign-in too.
- If another machine keeps a standby copy of your Agora, update it too: until then its copy gets nothing new.
- Update the machine that runs your Agora first, then the others, then reload open windows. A machine still on 0.3.100 gives no reason for an
  agent that did not come back.
- Known, and in earlier versions too: when a machine is so busy that the program holding its agents gives no answer for more than ten seconds while Agora runs, Agora ends the agents there and starts them again. We are working on it.
- Known, and in earlier versions too: in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards when Agora restarts, also after an update, while the window still shows them. Note open cards before you update. Projects shared by two or more machines are not affected.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.92 or older, or if you have not done it since: once per machine, after the update and at a moment when every agent and open terminal on it may end, run `agora down --agents`, then `agora`. It replaces the program that holds the machine's agents. Agents with a saved session and chats can be resumed; unread messages between agents are not handed to the new run.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Devices and what you see after a restart
- Removing a device in Settings > Devices and trust now also signs it out: it can no longer read or write to your agents. A device that has not
  connected since this update may still be signed in; also end its sign-in under "Where you're signed in". Before, a removed device stayed
  signed in until you ended it there too.
  Before you confirm, you can see how many sign-ins will end and which other devices share them. After removal, you see how many ended.
- After a restart, the agent list and the agent’s page show why the machine left an agent stopped when it reports the reason.
- After a machine restarts, it now tells your Agora why an agent did not come back by itself: automatic resume does not cover it, it has no conversation to continue, it was brought back a short while ago, too many agents were waiting, or the resume was refused.
- After a terminal agent ends, its last screen and recent output can still be read when you reload the window or open it on another device: for up to 24 hours, for the 16 agents that ended last, and until Agora restarts on that machine. They stay in that machine's memory and are never written to disk. On the phone, choose Last output in the agent’s summary.
- An agent that another agent starts keeps its account when Agora on that machine stops right after the start. Before, Agora could forget which account it used, and resuming it could pick another one.
- You can now resume a conversation after turning its folder into a Git repository or adding the first remote to an existing
  repository. The agent stays in the project where the conversation began.
- If a machine cannot offer a saved agent for Resume or Start again, the window now explains what to do if the machine no longer has the agent’s record.
- On Windows, the very first start could stop with "Access is denied" when a second command opened Agora at the same moment.

### Agents that work together
- A newly opened agent, or a helper another agent opened, no longer stays idle with its first message unsent because it was still
  loading. Agora now waits for it, and sends the message again if it was not taken. An agent opened with nothing to do begins when the
  project's leader writes to it by name.
- When a Helper’s first message has to wait, the agent’s pane shows it. If the message could not be sent, you can read
  it and try again. If it may already be in the terminal, the window asks you to check there first.
- A first message should now reach a newly started WrongStack 1.8.24, and word of new messages an idle one. Its empty input box says something new, which Agora took for "not ready yet", so nothing was typed. Narrow WrongStack panes work too, and older versions work as before. Checked against the program's own drawing code, not yet with a real start.
- If a newer Claude Code writes the keys of a question or an offer with small letters ("esc to cancel"), the agent stays shown as waiting for you. Before, it could turn to idle after a few seconds.
- A Claude Code or Codex agent at work is now told in its running turn when another agent writes to it, not only when its project's leader does. Such a message never starts a turn or keeps one going. `mesh.peer_mail = off` in the node's policy turns this off, and `agora doctor` shows the setting.
- Agents are now told, where they send messages from, that a message to the whole project wakes nobody, and to write to one agent directly when they need it read.
- A notice written while the computer clock of your Agora was ahead no longer hides the newer ones from your agents until that date.
- When a flow's check has used up its number of loops, the flow now goes on to the step named for that. Before, it could go back into the loop instead.
- A flow with a number that is too large is refused while you set it up. Before, the window showed it as valid and enabling it failed.
- **Flows go on after an update.** A flow's check ran only for an agent that had been started since the machine's own last start, so after
  each update the next check was refused and the flow waited until you started the agent again and turned the flow on again. Now the
  check runs under the same limits the agent was started with. Where those limits have changed since, it is still refused.
- A paused task now says why its flow paused and what the owner can do next, when the machine or your Agora gives a reason.
  If a check lost its result, the card warns that starting the same flow again repeats the check.
- Files shows that another agent holds a file also when its folder is written once with "ß" and once with "ss", as Agora itself treats them.

### What you write is not lost
- An unsent message to Everyone stays in this window when you leave the room and return. Audience, wake and deadline choices start fresh; a message whose delivery is uncertain is never restored.
- If the page reloads while you send a Team chat message, you can check a copy against recent messages before sending again.
- Pressing Escape in Preview used to lose your note. You can now select and copy the last note in the same session. A new selection starts without it.
- When you edit agent names, account groups, projects or frame colours in two windows of the same browser, each window now picks up changes from the other without waiting for the next sync.
- When you type more into a terminal than can be kept while its owner is asked for permission, what you typed after the part that was dropped is no longer sent on its own.

### The window
- An idle agent now has a half ring below its mark. A finished agent keeps the full ring, so the two are easier to tell apart without colour.
- The Office's "Just now" list again says that an agent needs you when you had answered an earlier request of the same agent.
- In the Office’s Just now list, earlier requests now have a history icon and say “Asked earlier” so you can tell them apart from requests that still need you.
- On touch screens, task titles, the repository link and the machine’s agent list toggle are easier to tap.
- On the phone, screen readers can now identify the open conversation or terminal by name.
- On touch screens, Try again is easier to tap when an ended chat cannot be read.
- Set up a flow shows “More steps below” when the font finishes loading and text wraps onto another line below the visible area.
- Buttons, cards and dialogs now use the theme’s corner size on both sides. Chat bubbles keep their smaller trailing corner.
- The 16 px app icon has thicker strokes so the letter is easier to see on the desktop and in browser tabs.
- The desktop update notice now fits in the status bar so it leaves project actions accessible.
- On a phone the update notice now fits below the top bar and leaves the project tabs visible.
- An agent's activity line no longer shows a broken character where a long path or step was cut in the middle of an emoji.

### In the terminal, and looking after Agora
- `agora doctor` now says so when other people who sign in to the computer can open the folder where agents keep their copies of
  your projects, and what to do about it. Before, a folder Agora could not close (one of another account, say) was named only in
  the log.
- The command line explains how to correct an unknown agent setting and how to check a release in a local folder.
- The command line shows examples for incorrect time limits and cleanup ages, and explains when a prompt needs `--wait`.
- When `--cwd` points to a missing folder or a file, the command line names the path and explains how to choose a working folder.
- Agora reads a folder's Git changes every 15 seconds instead of 5 while none of its agents does anything, so many quiet agents in folders of
  their own cost less, most of all on Windows. A file you change in your own editor beside a resting agent, or one that a silent background
  build or script changes, can show up to about 15 seconds later; output, typing, a start, or an open view of the folder's changes keeps the
  5 seconds.
- A fetched price list now keeps the bundled estimates for models it no longer lists. Prices for models still listed use the fetched values.

## 0.3.100

### In short
- Unread messages survive a restart or an update, even after an agent’s role changes.
- Messages reach agents after busy starts and short connection failures, and you see why when one cannot get through.
- Files, Changes and File manager refresh as agents edit; the terminal client follows those changes too.
- Unsent task, Helper, specialist and GitHub action drafts can be resumed in the same window.
- Keyboard, phone and large-text navigation keep focus, controls and forms in reach.
- The manual lists every command, in English and Turkish.

### Before you update
- An agent that was running before the update keeps the older way of talking to other agents until it is started again. Until then a call to another
  agent can still wait without end when Agora on its machine stops answering.
- Known, and in earlier versions too: when a machine is so busy that the program holding its agents gives no answer for more than ten seconds while Agora runs, Agora ends the agents there and starts them again. We are working on it.
- Known, and in earlier versions too: in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards when Agora restarts, also after an update, while the window still shows them. Note open cards before you update. Projects shared by two or more machines are not affected.
- Known, and in earlier versions too: a running flow pauses at its next check after every restart or update of Agora. The task stays with its agent.
  To go on, start that agent again, which ends its running session, and switch the flow on again.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- Coming from 0.3.98 or older: if the second command name `wing` is missing afterwards, type `agora update` once more in a terminal, and it is made.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.92 or older, or if you have not done it since: once per machine, after the update and at a moment when every agent and open terminal on it may end, run `agora down --agents`, then `agora`. It replaces the program that holds the machine's agents. Agents with a saved session and chats can be resumed; unread messages between agents are not handed to the new run.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- If you go back to 0.3.99 or older, have your agents read their messages first: the older version loses unread messages that wait behind a notice
  about the agent's role or its task.
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### What you write is not lost, and goes where you meant it
- **A half-written form is still there when you come back to it.** In the same window you can now go on
  with (reloading the page or Cancel forgets it): a new task, an edit or a review note on the board; the private instructions of a start, with the same system prompt and
  agents chosen ("Continue editing"); a specialist's instructions in Team; an action on a GitHub item; and the first message of a Helper in
  Settings. If someone changed the specialist meanwhile, you can copy your text before you open the latest version.
- **Closing with unsaved changes asks first** in a flow's setup, in Plan limits and in Import pack, and so does reloading the page while a form or a task has
  unsaved text. Add a project keeps the folder you typed until you add the project or clear it.
- **A message to a Codex or WrongStack agent is no longer typed whole into a question that opens at that moment.** Every letter of it could act as
  a key there. Agora now types one character and waits until the agent's input box shows it; only then comes the rest, so at most its first letter can still land there. For every
  agent, nothing is typed any more when its screen changed at the last moment.
- Holding Enter, Space or Escape while a dialog closes no longer sends the repeated key to the terminal behind it.

### Seeing what an agent changes
- **Files, Changes and the File manager follow an agent while it works.** They read again when the lines it changed, its last commit or its
  state move. Before, the File manager stayed as it was first read, and in Files and Changes a second edit of the same file showed only at the
  end of the turn.
- The terminal client's panels for Changes, Files and the File manager do the same, and Shift+F reads them at once. They used to stay
  as they were first shown.
- Interrupting the view of an agent's changes no longer leaves a Git lock in your project that blocks commits.

### Agents that work together
- **Unread messages are no longer lost when Agora restarts or updates.** They were lost when a notice about the agent's role in the project, or about
  its task being passed on, waited in front of them.
- **An agent that writes to another on the same machine hears at once when nothing will wake that agent**, and why: for example, that only the
  project leader's messages wake it. Until now it heard this after ten minutes and without the reason.
- An agent you started waits for messages after its first turn, also when the machine was busy at that moment. Before, a message could lie there
  until a slower notice or the agent's next turn.
- An idle Codex agent in a narrow terminal (less than about 92 columns) is told that messages wait for it. `agora doctor` names the agents whose
  terminal is too narrow even for the short notice.
- An agent's call to other agents no longer waits without end when Agora on its machine stops answering. After about three minutes the
  agent hears that Agora cannot be reached, and it is connected again once Agora answers. When Agora cannot open more files, the agent
  hears it at once. This holds for agents started after the update.
- When you hand a task to an agent on another machine and that machine could not check its copy of the project, the message says so. Before,
  it spoke of missing work and left the name out. The check has more time on Windows.
- When the other agent's inbox is full, the one that hands on a task is told so, and no longer that the machine is offline. An agent that asks
  for a helper on another machine without naming a folder is told that the folder is missing.
- When you hand on work to an agent whose terminal takes no pasted text, the window says so. It asked you to update a machine that was up to date.
- When you share your Agora with others: someone who started an agent is still told of the preview ports it opens after Agora restarts. Until now only the
  owner was.
- An agent you started with limits is still shown with them when Agora stopped right after the start. It was shown as having none.
- On a Mac, Stop no longer answers with an internal error when an agent left running by an earlier Agora ends at that very moment. The agent is cleared
  and you can resume it.

### The window
- If a machine's answer cannot be read, the button no longer waits without end. It says that the machine did not answer and that you should
  check whether the action finished.
- While it connects, the window waits for the first data before it says that a list is empty, an agent is missing or nothing needs you.
- **On a phone**, you can try a lost connection again from any page, and Machines no longer shows a machine as online while the window itself
  has no connection. You can scroll to a task form's buttons while the keyboard is open, an empty Team chat says where messages will appear, and Send stays in
  reach there while the keyboard is open.
- The GitHub tab offers Try again when it could not read the project.
- Long lines stay inside their cards on Home, long names no longer run into times in Team chat or into the agent count on the 3D map, and boxes for
  comments and notes are easier to see as boxes.
- **With the keyboard, you stay where you were.** After a menu, a dialog or a pane closes, the keyboard goes back to the button or card
  you came from, or to what is left beside it. Tab leaves an open menu in the right order. On a phone with a keyboard the bottom bar keeps the link
  you chose, and on a narrow screen the chosen tab is no longer under the faded edge.
- With large browser text, long buttons wrap, tall questions scroll, and a machine's checkbox no longer runs into the option to refuse.
  The details stay in their own column on a wide screen.
- When the window's fonts load late, what was measured before them is measured again: a project's counts in the Agents list, the labels at the top
  of an agent, "Show all" in Team chat, the chat box, open menus and the name tags in the 3D Office. Before, they kept the size chosen for the first font.
- Turkish: a machine that is away now reads "Makine çevrim dışı", in full also on agent cards with an upright label, the update button says "Güncellemeleri denetle", and labels in Settings and
  Usage are clearer.

### In the terminal
- `agora agent list` no longer shows a stopped agent as working when Agora restarted while you were closing that agent.
- The folder picker keeps the end of a long path and the machine's name in view. At 60 columns you also see the key that cancels, and the
  tree says how to resume an agent or start it again.
- `agora open-url --help` now shows how to use the command, and `agora wing status --help` says the same as `agora status --help`.
- `agora agent prompt --help` shows how to use the command. After an agent's ID, `--help` is sent to the agent as text.
- The example for packing a plugin works in a folder whose name has spaces. Error messages say what to do next: when a port is busy, an agent or project does not exist, a machine cannot be reached, pairing took too long,
  or a file cannot be read or written. `agora doctor` says how to install Git on your system.
- When the list of earlier agents cannot be read, `agora status`, `agora doctor` and an empty `agora agent list` name the copy that was kept.
  Settings that cannot be read no longer look like a machine that was never set up.
- Messages about the machine you are on now say `agora wing`. Commands to copy to another machine keep `agora node`, which every version knows.
- **The manual lists every command**, in English and Turkish, with what it does and what to check before a command that changes saved data.

### Updating, moving and looking after Agora
- **When the disk is full while Agora starts in the background, it waits and starts by itself once there is room.** Before, it stayed off until
  you started it again. `agora status` says that it waits for free space.
- **On Windows, a coding agent that Agora installed can be updated while it is at work.** Before, the update failed while a session of that agent
  was open. On every system, an update that fails or is cut short brings the old version back in more cases.
- On Windows, the time the computer sleeps no longer counts toward the time limit of a job or of a flow's check.
- `agora status` and `agora doctor` say when the folder for temporary files is nearly full. Programs that your agents run can fail then.
- Usage estimates the cost of models that came out up to December. Many of them had no price before.
- The installer no longer adds a file on macOS that keeps bash from reading your own `~/.profile` or `~/.bash_login`. If an earlier installer did,
  run the installer again. If you only update, add this line to `~/.bash_profile`: `[ ! -r ~/.profile ] || . ~/.profile`
- When the installer cannot write a startup file of your shell, it shows the line for you to add. It refuses a folder it cannot write to before it
  downloads anything. On Windows it gives you a command to paste when the program is outside your PATH. When it cannot reach the network, or the version you asked for does not exist, it says so in one sentence.
- On a slow disk, a command beside the very first start of your Agora waits until it is ready. It could fail and speak of a restore.
- The first setup checks that your settings can be saved before it asks anything. Two Agoras set up on one computer at the same moment no longer
  take the same port, and when another Agora already uses a saved port, `agora` says so instead of showing a certificate error.
- `agora` says that your browser may warn about the certificate when it opens the sign-in address. A machine that joins an Agora which is not
  open for new machines is told what to run there.
- `agora update --check --version X` says so when you already run X, and otherwise gives the command that installs exactly that
  version. It called the version you run available.
- If the second command name `wing` is missing, `agora update` in a terminal makes it, also when there is nothing to update. A name that another
  program uses is left alone.
- After you move your Agora to a new computer with `agora hub import`, the command shows how to start it there. If that computer then does
  not connect, starting Agora can explain how to check its link and pair it again.
- The program that an update from the window downloads (about 40 MB) is no longer left behind. The next start removes it, and also one
  left by an earlier update.
- The settings folders Agora kept for agents started in a project's own folder no longer pile up. When Agora starts, it removes those of agents
  you removed or that it no longer keeps.
- New lines in `hub.log` and `node.log` start with their time (UTC). On Linux and macOS, a machine whose Agora stops closes its
  connection first, so `hub.log` no longer shows an error that looks like a broken connection.

## 0.3.99

### Before you update
- `agora update` does not make the new second name `wing` this time, because the version you update from does that update and does not know the
  name: to get it at once, run the installer again; otherwise the next update you type in a terminal makes it.
- Known, and in earlier versions too: when a machine is so busy that the program holding its agents gives no answer for more than ten seconds while Agora runs, Agora ends the agents there and starts them again. We are working on it.
- Known, and in earlier versions too: in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards when Agora restarts, also after an update, while the window still shows them. Note open cards before you update. Projects shared by two or more machines are not affected.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.92 or older, or if you have not done it since: once per machine, after the update and at a moment when every agent and open terminal on it may end, run `agora down --agents`, then `agora`. It replaces the program that holds the machine's agents. Agents with a saved session and chats can be resumed; unread messages between agents are not handed to the new run.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Two command names
- **Agora has a second command name, `wing`.** `wing run` is `agora wing run`, and `agora` and `agora node …` keep working. The installers put
  it beside `agora` where no other program has that name. If you update with `agora update`, the earlier version does that update and does
  not know the name yet. To get it at once, run the installer again; otherwise the next update you type in a terminal makes it.

### After an update or a restart
- **An ended chat agent's conversation can be read after its machine's Agora restarted.** It was kept on the disk, but the machine
  answered that it did not know the agent.
- A message you queued behind an agent's turn that Agora could not send (the machine restarted, the agent ended, or the send failed)
  now stays in the conversation with its words, marked "Not sent", and "Send again" puts it back in your message box.
- An agent that waits for messages from other agents no longer gets an error when Agora restarts or updates on its machine: it goes on
  waiting and gets the messages once Agora is back. This helps agents you start after this update.
- After a restart, an agent that you can only resume no longer shows its old question as waiting for your answer. The question is shown as
  cancelled, as after a stop.
- An agent that was stopped or interrupted and then started again no longer shows as Finished while it runs after Agora restarts on its machine.
- A plain terminal still shows Idle after Agora restarts on its machine. It showed Unknown.
- Loading earlier messages of a Claude Code conversation no longer stops early when Claude Code moved the conversation to a new file and
  the old file was deleted: the messages are read from the new file, each once.
- An agent you close stays closed when its machine restarts Agora in the seconds the agent takes to end. Before, it could go on working,
  or come back by itself.
- After Agora's service was killed, an agent that runs on can have changed its program's name. It is now listed as still running, and Stop
  names the process for you to end. Before, it was shown as gone, Stop said it was done, and Resume could start a second one beside it. Stop
  with helpers now ends all the other helpers even when one cannot be ended.
- An agent that was just starting when Agora's service was killed no longer runs on unseen, which happened rarely: the next start ends it
  or shows it again.
- Agora starts faster after an update when it has a long history.
- Linux: on a busy machine, as right after login, or when another agent failed as it started, agents could run without a systemd scope of
  their own until Agora was restarted, and stopping one could leave programs it had started running. They now get their scope again.

### The window
- When the connection to your Agora drops while you change something, the window no longer lets you believe that nothing was changed when it
  may have been. This now holds for the screen password, a new passkey, showing a plugin, letting agents start agents on a machine, and
  letting a machine take over, or do so automatically. The window says what may have happened and what to do, such as trying the new
  password. A machine's list of permissions that could not be read says so; it is never shown as empty.
- **The sign-in screen no longer waits without a word when your Agora goes silent.** If its machine fell asleep in the middle of a sign-in,
  the screen waited until you reloaded it. A sign-in request now ends after 30 seconds and the screen says that your Agora could not be
  reached.
- Two Agora windows in one browser no longer undo each other's choices: the settings for terminals (row height, lines of history, readable
  colours, copy on select, graphics card), agents you cleared from the list, plugins you muted or put in another order, the lanes of a
  board and the sidebars. Terminal settings and cleared agents also change in the other window at once.
- Projects and Team chat now show the same name when a project's folders have different names on different machines. The project keeps that
  name even when all its agents have closed.
- After you update a machine from the window, the result names the version it came from beside the new one until you close it.
- The cost estimate knows the newest models again, among them Claude Fable 5.2, Opus 5.6 and Sonnet 5.6, GPT-6.2 and 6.3, and the four
  newest Gemini models. Until now it left out what agents used on them. GPT-5.6 Sol is counted at its present price.
- The page of an agent that ended no longer offers what cannot work. Its empty chat says when its machine is back, shows the conversation
  again after that machine restarted, and says so if it could not be read. It speaks of Resume only where there is a Resume button.
- If you open History before messages have loaded, they now appear as soon as they arrive, also after the connection was lost. You can keep
  your search open.
- When a file you import as a layout is not one, the window now names the first field that is wrong, as the terminal client does. A file nested
  far too deeply says so.
- A job that was ended at its memory limit shows at least that much as its highest memory use. One that grew quickly showed the little it had
  used a moment before, sometimes 0.

### Several machines
- After a machine restarts, the phone and an agent's full page offer Resume and Start again for the agents that stopped with it, as the
  Agents list of a wide window does. The phone also lists them apart, under their machine, and lets you stop one whose old process still
  runs. The settings under an ended agent's conversation are now plain text instead of menus in which nothing could be chosen.
- **Before Agora forgets several machines, you see which ones.** On a phone, the question did not show their names, and its buttons lay over
  the text. It now lists every name, a long list scrolls, and the buttons stay below it.
- Long machine names are easier to tell apart: when you resume, start, move or swap an agent, in the Machines list, and in the order for
  Automatic take-over, where each name stands above its role and buttons on a narrow screen.
- An agent on a machine that just joined can reach an agent whose inbox is full: what that agent has already read makes room first, and
  a newcomer costs the others at most one message. A message to the whole project now tells its sender which agents did not get it, and
  why, instead of losing it without a word.
- When a machine's connection ends before it answered a command, the window says that the command may have been done. When the machine
  was not connected in the first place, it now says for certain that nothing was done.
- A machine you add to your Agora can now start Agora by itself when you log in: its first `agora` asks, as the first machine's does.
  Before, it came back after a restart only once somebody ran `agora` there. Machines you added earlier are not asked: `agora status` and
  `agora doctor` say when this is not set up, and `agora service install` sets it up.
- `agora status` names the address this machine is really connected to. After joining another Agora it could say "connected" with the
  new address while the connection still went to the old one. It now also says which one the machine is set up for, and the restart
  that takes it there.
- When you join a machine, or join it again, while Agora already runs on it, the command tells you when to restart Agora to use the new
  connection.
- `agora update` stores the programs for your other machines only on the machine that runs Agora for them. A machine that had joined
  another one kept a copy nobody fetched, about 200 MB for each version. Copies already stored stay: on a machine that only joined
  another one, you can delete the folder `.agora/hub/releases` in your home folder.
- A takeover that cannot save one of its own entries in the activity log now names that entry instead of saying nothing. The takeover
  itself goes on as before.

### In the terminal
- When Agora's local service runs but gives no answer, for example because it has too many files open, `agora status`, `agora doctor` and
  the other commands say so. Before, some waited without end, and others said it was not running and advised to start a second one. A
  command now waits up to 15 seconds for an answer, then ends without having sent anything. `agora doctor` ends with an error code then,
  `agora workspaces clean` removes nothing, and when `agora down` cannot stop such a service, it names the process to end by hand.
- The terminal client says why it does not use your keybindings, theme or saved layout file, with the line or the field at fault. At the
  start, "Connecting" was written over that message.
- Once a keybindings file changes your keys, the terminal client names them in its footer, its commands and its hints. It kept naming the
  default ones.
- `agora terminal attach` names an agent it cannot find as you typed it, and `agora tui` on a computer without an Agora says how to set one up.
- In the terminal client, when agents on different machines look the same, you now see which machine each one is on before you type to it,
  stop it, resume it or answer its request.
- `agora agent kinds` and `agora doctor` now tell you which agents are not on the machine yet and are downloaded at their first start.
  Before, they were listed as installed.
- Starting an agent on a machine whose programs have used up all its terminals now says so and what to do. Before, it said only that
  something went wrong. macOS allows 511 terminals in all.

### Installing and updating
- **The installer checks every step of a download made with wget.** Where there is no curl, `install.sh` now follows redirects one by
  one, over https only and at most five. A wget that cannot show its redirects, such as busybox's on Alpine Linux, was used until now;
  the installer now stops and asks you to install curl.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: when that updater has stopped, `agora status`,
  `agora doctor` and `agora update` say that the new version waits and which command an administrator runs. `agora status` no longer advises
  a restart that would start the old version again.
- The Windows installer takes its files over https only, also after a redirect, and follows at most five redirects. When it refuses an
  address, it names it.
- A computer that sleeps most of the day looks for a new Agora every six hours again. Before, the hours asleep did not count, so a laptop
  used for an hour a day looked about once in six days. The same is fixed for automatic updates, for the list of agents to install and for
  the renewal of your Agora's own certificate.
- `agora adapter install` and `agora adapter update` no longer follow a redirect from a secure (https) address to one that is not, and follow at
  most five redirects in a row.
- On Windows, open terminals you are not using cost about half as much processor time. A program that starts by itself in such a terminal,
  with nothing typed or printed, is noticed within 10 seconds instead of 2.
- When Windows cannot start the local service or an agent because the folder path is too long, the message now gives the length and suggests
  a shorter path.

## 0.3.98

### Before you update
- Known, and in earlier versions too: when a machine is so busy that the program holding its agents gives no answer for more than ten seconds while Agora runs, Agora ends the agents there and starts them again. We are working on it.
- Known, and in earlier versions too: in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards when Agora restarts, also after an update, while the window still shows them. Note open cards before you update. Projects shared by two or more machines are not affected.
- Linux, only where an administrator installed the updater that keeps a protected copy of Agora: if `agora status` still names the older version some minutes after the update, `agora doctor` says that the updater is not running. `sudo systemctl start agora-root-step.service` applies the waiting version; the agents keep running.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.92 or older, or if you have not done it since: once per machine, after the update and at a moment when every agent and open terminal on it may end, run `agora down --agents`, then `agora`. It replaces the program that holds the machine's agents. Agents with a saved session and chats can be resumed; unread messages between agents are not handed to the new run.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Coming from 0.3.96 or older: usage totals from before 0.3.97 can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### After an update or a restart
- Agora comes back without waiting for a drive that does not answer. A start read the folder of every agent that had kept running, so
  one folder on a network drive that hangs held up the whole window. The folders are now read after the start, by the agents that need them.
- Agora starts on a machine whose disk is very busy, as right after a reboot. Before, when one small write took longer than 5 seconds,
  `agora` ended with "Another process already looks after the Agora service" and started nothing.
- One agent that restarts slowly no longer holds up the others. After a crash, an agent whose folder is on a drive that does not
  answer, or whose program takes long to start, kept every other agent's restart and state waiting. Each now restarts by itself.
- An agent that runs on while Agora restarts or updates is no longer ended because its folder cannot be found at that moment, for example
  on a drive that is not connected yet. It goes on, in the same project.
- After a machine's restart, a helper agent whose parent did not come back by itself now comes back once you start or resume that
  parent (within an hour of the restart), instead of staying in the list for you to resume by hand.
- When a restart deletes unread messages to an agent that does not come back on its own, each agent that sent them is now told once that they were deleted and should be sent again.
- A message you send again because its answer was lost no longer reaches the agent twice when the agent's machine restarted Agora in between. When nobody can say whether it arrived, the window still says so and asks you to look first.
- Agora starts sooner where the disk is slow or busy: on Linux a start with 14 running agents waited for the disk 84 times, now
  20, and more agents no longer add to it.
- `agora` run right after Agora's local service was killed now starts it again. For a moment the ended service could still answer or hold
  its place, so `agora` either said nothing and left nothing running, or said that the service did not start.
- What a job left running when Agora was killed now also ends at the next start when jobs were turned off in between.
- After the program that keeps the agents ended unexpectedly, its successor no longer gives up when the old one's socket is still held for a moment.
- The program that keeps the agents no longer stays behind when it was started just as Agora was stopped and never had an agent.

### Chats and terminals
- The words typed in an agent's chat you left for another agent come back after the page is reloaded or dropped, as the open chat's already did.
- After a reload of the tab, a chat you left also gets back its unsent images, as far as they fit (1.5 MiB in all, the open chats first). Images that did not fit are said in the chat before you send, and the update notice names such a chat before you press Reload.
- After a page reload, an agent that has ended no longer opens as an empty conversation: an ended terminal agent shows what its machine
  still keeps of its output, or says that the output is no longer there.
- If a terminal agent finishes while you are reading its history in the full-size Conversation view, the lines you already opened stay visible and searchable, even if its machine disconnects.
- A message over 64 KB written while the agent works is no longer refused with "Try again": the chat says it is too long to wait for the turn to end, and keeps it until the agent has finished.
- Adding several files to a chat message at once, the line now says how many were left out, which ones, and why, instead of the first reason alone.
- An agent's History with no messages no longer says "No matching messages" when you have not searched for anything. It says
  "Nothing said yet." when the whole conversation is loaded, and otherwise that no messages are loaded there yet.

### The window
- Activity's Person filter finds a person by their name as people type it, also with letters such as ş or ü ("Ayşe K." finds `ayşe-k`), and text no name can be shows no rows instead of everyone's.
- Activity filtered to one person with no entries no longer says "Nothing has happened yet."; it says there are no entries under that name and to write it as the list shows it.
- Activity says when it shows only the newest 500 entries and older ones are left out.
- Activity shows a device, agent or machine name that a machine reported with its hidden and direction-changing characters made
  visible, as everywhere else in the window, so such a name can no longer rearrange what a row appears to say.
- The console’s Working count and filter exclude agents on disconnected machines. They remain in the full list.
- If sharing an item or removing it fails after you leave Settings, a notice names the item and explains what happened.
- If you open task details too often, the board tells you to wait a moment and try again.
- A page you open just as a dialog closes on your phone stays open. Back closes a second dialog first.
- On a phone or in a narrow window, the names of the machines that can take over are no longer cut off, and a flow's limit of checks per hour is shown first.

### Quieter and steadier
- While nothing happens, Agora wakes a laptop's processor clearly less often: its background tasks sleep until there is something to do, instead of looking many times a second.
- An idle Agora writes less to disk: what several agents report at the same moment is stored in one step instead of one step each.
- When the disk of the machine that runs your Agora is slow, machines that come back or leave at that moment no longer hold up the windows and the other machines.
- When the clock of the machine that runs your Agora reads weeks ahead for a moment, Agora no longer deletes a project's notices and the messages kept for you.
- An agent you removed is gone from its machine's own list (`agora agent list`) at once, not only after the machine's next restart.

### Setting up, updates and backups
- The first start of a new Agora no longer fails when a command such as `agora hub code` runs at the same moment. Before, it could stop
  with "table events already exists", and in rare cases its folder was left with a key that did not fit its certificate, so it never
  started again.
- If a command-line update stops halfway through a download in its private folder, the next update clears it.
  A second update tells you when the first is still running.
- On a Mac, `agora update` no longer says that a release "could not be fetched whole" when an address simply has not published it. The next
  address is used without a word, as on Linux and Windows.
- Agora's clean-up of old backups no longer deletes a copy you named yourself in the same folder.

## 0.3.97

### Before you update
- Usage totals from before this version can be too high for agents that kept running while Agora restarted. They are not corrected afterwards.
- Known, and in earlier versions too: when a machine is so busy that the program holding its agents gives no answer for more than ten seconds while Agora runs, Agora ends the agents there and starts them again. We are working on it.
- Known, and in earlier versions too: in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards when Agora restarts, also after an update, while the window still shows them. Note open cards before you update. Projects shared by two or more machines are not affected.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Coming from 0.3.92 or older, or if you have not done it since: once per machine, after the update and at a moment when every agent and open terminal on it may end, run `agora down --agents`, then `agora`. It replaces the program that holds the machine's agents. Agents with a saved session and chats can be resumed; unread messages between agents are not handed to the new run.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- Coming from 0.3.95 or older: if you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.

### Your agents
- After an update or a restart, a machine with many running agents is back sooner: Agora no longer reads each agent's whole Git history
  first, and no longer ends a running agent because its folder could not be read at that moment.
- An agent whose folder became a Git project while it ran keeps its old project in the window until you start it again. Before, a restart of
  Agora moved it.
- Usage no longer counts a terminal agent's tokens again after its machine's Agora restarts (an update, a stop and start, a crash) while the agent keeps running. Totals from before this version may be too high for agents that were running over such a restart.
- An agent that Agora started again by itself right before Agora stopped is taken up again as it was started. It could be taken up with
  the record of its earlier run, for example as not confined to its folder.
- An agent that waits for messages gets one at once instead of after up to a tenth of a second, and waiting costs far less processor
  time: 0.1% of one core instead of 0.9% for 40 waiting agents in our Linux tests.
- If a chat permission request ends before your answer reaches the agent, the ACP bridge now tells you that the request ended and nothing was sent.
- The terminal client lists the choices, the option Allow selects, and the files an agent names alongside the original permission request. It flags shortened requests and missing explanations.
- A permission or a request that has run out stays ended when the computer's clock is set back.
- Plan usage readings recover after the computer's clock is set back: new readings are used at once, and old ones age out on schedule.
- Usage no longer says "0 tokens" above a project whose agents have reported none yet; it says "no tokens yet", as the project's row does.

### Notifications
- One computer tells once: while one Agora window is in front, the others in the background no longer sound or notify, and of several windows in the background only one does.
- A browser notification that an agent needs you goes away once nothing waits any more, as when the request was answered on the phone or in another window.
- A window opened or reloaded while a request has waited a while sends one notification about it, not a reminder and a notification at once.
- Reminders about a request that waits keep coming after the computer's clock is set back, instead of stopping until the clock catches up again.
- Turning notifications or reminders on or off in one window holds at once in the other windows of the same browser, as the sound settings already did.

### The window
- A machine's own task board that stays apart from a project's shared board because both have roles now says so on its Team tab, with what to do: clear its roles there, and its tasks join the shared board by themselves within about a minute. Before, one of its tasks also had to change.
- When a listed task's details cannot be loaded, the window and terminal keep the card visible and say that reading them failed. The terminal stops offering Add task after the board says it is unavailable until you reopen the board.
- Signing out another session in Settings › Sign-in no longer says "It was not signed out" when no answer came: it says it may be signed out already, and to press Sign out again to make sure.
- Turning Tailscale access on or off in Settings › Sign-in no longer says the machine that runs your Agora is not connected when only the answer was lost: it says access may have changed and reads the card again once the connection is back. A press while this window is not connected says nothing was changed.
- New terminal sign-ins show the terminal client and operating system in your sessions list.
- The "Applies to" line above each Settings section is now true for every choice in it: Advanced says this window, Helpers your account, and Appearance, Sign-in and Plugins name the one choice each keeps elsewhere.
- Settings says "Kept in this window" the same way in every section that keeps its choices here (Notifications, Terminal, Advanced), and the idle lock no longer says "only" this window, since every window of this browser or app uses it.
- Plugins loaded from a file are said to be kept "in this window", as Settings says it elsewhere.
- The settings file's line in Advanced says what it holds: the choices this window keeps in Settings; keyboard shortcuts have their own file in Keyboard.

### A second machine that can take over
- On a standby machine’s Updates tab, owners can see how to check whether the machine can take over.
- On a standby machine, `agora status` now checks local requirements for manual takeover and reports whether the copy was behind at last contact.
- If a standby takeover finds its destination in use, the command explains how to retry with an empty folder and keep using that folder.
- You can set up a standby with an empty folder on another drive. If the destination is in use, `agora status` and automatic takeover now name it and explain what to check first.
- If a standby takeover stops while it waits for confirmation, you can retry in the same folder. Earlier attempts stay private and are left untouched.
- If a takeover succeeds but the standby may still start at login, the command tells you to disable it without repeating the takeover.
- After a takeover, `agora status` on the previous machine tells you when its hub has stopped serving requests, even if the process is still running.
- After a takeover, machines retry sooner when the computer that used to run your Agora is offline or slow to reply. This helps it learn about the move when it comes back.

### Mac, Windows and backups
- On a Mac without Apple's command-line tools, Agora no longer calls the `git` stand-in that opens Apple's install dialog, which it did
  many times when an agent started in a checkout and again every few minutes. `agora doctor` and a refused separate worktree now name
  `xcode-select --install`, and Git is used without a restart once it is there. A folder that has become a Git checkout since the last
  start says so when it asks you to accept its new project identity.
- On a Mac whose disk is too full for the desktop app, the installer no longer stops halfway: it sets up the `agora` command, keeps an
  older app and leaves no hidden partial copy. `agora doctor` no longer tells you to renew a login entry you never made when it finds an
  agent's program outside its PATH.
- Windows: `agora service status`, `install` and `remove` now say when the login task starts the Agora of another folder than the one
  they are run for, as on Linux and macOS; `install` then changes nothing.
- Windows: `agora hub restore` and `agora hub import` say when another program has the hub's database open and change nothing, in
  place of the system's own error; a failed restore or import no longer leaves its copy (`hub.db.restoring`, `hub.db.importing`)
  behind.
- `agora hub restore` now refuses a hub folder missing either certificate authority file. Its message explains how to restore with the saved original files or import the backup and join machines again.

## 0.3.96

### Before you update
- **Coming from 0.3.94 or older:** approval cards there can show less than a request holds. Until you have updated, open the full request before you allow it. Update every machine, then reload open windows.
- Once per machine, after the update and at a moment when every agent and open terminal on it may end, run `agora down --agents`, then `agora`, unless you already did so with 0.3.93 or newer. It replaces the program that holds the machine's agents. Agents with a saved session and chats can be resumed; unread messages between agents are not handed to the new run.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 or 0.3.95 only a terminal with a very large, colourful screen can.
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- If you keep files made with `agora hub backup` on Linux or macOS, others on that computer may be able to read them: `chmod 600 FILE`.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- Known, and in earlier versions too: when a machine is so busy that the program holding its agents gives no answer for more than ten seconds while Agora runs, Agora ends the agents there and starts them again. We are working on it.
- Known, and in earlier versions too: in a project with a checkout on one machine only, without Review and without a team, the agents forget the board's cards when Agora restarts, also after an update, while the window still shows them. Note open cards before you update. Projects shared by two or more machines are not affected.

### What you approve
- **Two windows open at once tell the same story about a request.** When the computer and the phone answered the same request together, the
  second one said "The request was not valid (field: approval_id)" and kept saying it on every page. It now says that the request was
  already answered and whether it was allowed or denied. Removing a device says that it stays signed in until you sign it out.
  An Allow refused because the device was just removed always says why.
- When an agent asks you to accept its plan, the request shows the plan as readable text, on the phone too, instead of raw data.
- Under an agent's request, "Also in the request" says well-known fields in words ("the old text, the new text") instead of `old_string` and `new_string`.

### Agents
- An agent's state is now a ring round its logo, in the Agents list, on tabs and tiles, on Home, on the board and on the phone. The ring
  turns only while the agent gives signs of working. After two minutes without one it stands still, and where Agora knows which tool the
  agent waits for, it says so and for how long. The small state mark at the end of a row is gone; the ring says the same.
- After `/new`, `/clear` or `/resume` in a WrongStack agent, Agora goes on hearing it: its state, the word that messages wait, and the
  right conversation after a restart. Before, Agora held on to the first conversation and took nothing more from that agent until it was
  started again.
- A terminal with a very large, colourful screen shows that screen again after an update or a restart instead of a blank one.
- An agent no longer comes back with its earlier account or conversation when Agora stopped right after you had restarted that agent.
- After Agora restarts on a machine, the agents that kept running are no longer told again that the others joined the workspace. They
  are told once about an agent that ended while Agora was not running there.
- When Agora starts on a machine and cannot reach the agents that kept running there, it no longer deletes their unread messages.
- On macOS, `agora open-url`, an agent's own state report or a permission question could now and then count as unanswered although the
  machine's Agora had answered, because it had closed the connection already. The answer is read now.

### The window
- When starting an agent, answering a request or sending a message is refused, the window now says what happened and what follows,
  instead of a bare "Try again": that the machine is not connected (and that the message or answer may have arrived, so look before
  sending it again), that your role or that machine's policy does not allow it, that Agora there is too old, that it is at its limit.
  "Try again" is offered only where trying again can help. A machine's own explanation is shown with its name in front.
- A message refused because its machine was not connected is sent again as the same message when you send the same words, so if
  it had arrived after all, the agent gets it once.
- Stopping a turn, closing an agent, posting in Team chat, updating a machine and signing an agent in say the same way what happened
  when they are refused, and when the machine may have done it after all (its link ended, it did not answer in time) they say so
  instead of "It was not closed" or "Try again when it is back".
- Restarting a machine, opening a preview, removing a closed agent, changing a board task or the team, and installing or updating an
  agent say the same way what happened when they are refused, and never say it was not done when the machine may have done it.
- Handing a task on to an agent whose machine is not connected says so, instead of "did not answer in time", and a hand-on whose
  connection was lost says to hand it on again: the same request goes again, so the task moves at most once.
- Home and the status bar no longer count an agent as working while its machine is away: they say "2 working · 1 away", and the agent's card stays, after the others.
- In the Agents list, the counts beside a project's name fold into one when they grow, so the name is not squeezed.
- Changes: a file that became a link is one entry with its old and new lines (it was listed twice, and one half could not be opened);
  "Read only this file" says when the file alone is too large, instead of doing nothing; a new empty file says it is empty.
- Files: an open file, its change marks and the open folders now follow what an agent writes (the old text stayed, with the new marks beside
  the wrong lines); a file that cannot be shown says why; the name filter says when it lists only the first 500.
- Changes: a line says when the files changed after the changes were read, and the page reads again by itself once a machine that was away
  is back.
- Changes: one changed file that its machine cannot open no longer hides all the others; names and renames are right whatever git is set to
  (`diff.mnemonicPrefix`, `diff.noprefix`, `diff.renames`); the number of changed files is the number in the list; a new file up to 512 KiB
  can be read on its own.
- Team chat: an open message shows every character that was sent (the stars of `src/**/a.ts`, the end of a long commit and of a UUID were
  lost, and a message beginning with a code block lost its frame); "DONE, 3 tests are red" is no longer hidden as activity; the search finds
  a commit or a task between backticks; an agent's name in a message opens the right agent on any machine; the end of the list says that
  older messages are not kept there.
- An emoji in an agent's answer, a Team chat message or a task's title shows as one emoji again: "⚠️" read `⚠\u{fe0f}`, and a family showed its joiners. Every other hidden character still shows as its code, and commands, paths and names are as strict as before.
- Every search and filter in the window finds a name whatever language the computer is set to: on a Turkish one "install" did not find
  "INSTALL", and "istanbul" did not find "İstanbul".
- A lost link no longer empties an open Add task or Edit task: what was typed stays, Save waits with the window's offline words until
  the link is back. A task that leaves the board while open stays in view with the words, and a save whose answer was lost says it may
  be done and is not sent again.
- An edit in progress is no longer lost when the task is taken, finished or sent to review in another window: the editor stays with
  what was typed, says who took it, and saves nothing over the change.
- A lost link no longer closes Start an agent with a role and the brief typed in it: the Team tab stays as it was with its changes off,
  until the link is back. A start or a team change whose answer was lost says it may have been done, so nobody starts a second agent.
- A lost link (sleep, Wi-Fi, a restart of your Agora) no longer closes an open Set up a flow and what was typed in it: it waits, Start off,
  until the link is back. An enable or a Stop whose answer was lost is said as maybe done and is never sent again by itself.
- Set up a flow says when the flow in force was changed elsewhere (another window, device or the command line) while it was open,
  and offers to start again from the current flow. What was typed stays until the person chooses that, and the signing step says it
  too.
- Change… on a flow in force, and Set up again… on one that ended, open with that flow's own steps instead of the Develop, test,
  review template, so signing it unchanged enables the same flow again.
- When an image cannot be sent, the window tells you whether a message is full, uploads are still in progress or the agent has reached its image limit.
- English and Turkish error messages now suggest a next step, including how to reopen an unavailable preview.
- Paste from a menu says which keys to press when the clipboard cannot be read, as in the desktop app on Linux.
- **The phone's Projects page keeps to your project list.** A project you removed from your list was still the one the phone opened on. It
  now opens on a project you kept, lists the removed ones under Removed, and has Put back on a removed one that is open.
- The idle lock of an open window now follows a change made in another window of the same browser, or by a settings file applied in Advanced, at once instead of after a reload.
- Removing another device in Settings › Devices no longer says "Could not remove it." when only the answer was lost (sleep, Wi-Fi, a restart): it says the device may have been removed, and the device list decides. Under a device the list shows as removed, no line says otherwise.
- Settings › Shared with agents no longer says "It did not go through" when only the answer was lost: it says the change may have been made, keeps the form, and reads the list again once the connection is back.
- Settings › Agents no longer calls an online machine "Offline" while only this window's connection is away, or when it did not answer just now; it reads the machines again once the connection is back.
- In the desktop app, the settings file (Settings › Advanced) saves and applies the app's own notifications and "Tell me when", as Settings › Notifications shows them; a file from a browser means the same there.
- In Agents, updating one agent uses less processor time when the other rows stay the same.

### The hub and machines
- When saving is slow on the machine that runs your Agora, for example while its disk is very busy, the other machines no longer go
  offline so easily. The log now says when the disk is that slow and why a machine's connection ended.
- A machine whose disk is very busy is no longer shown as offline for a minute or more.
- A window waiting for its session check no longer pauses other windows while your Agora is busy saving.
- A machine that can open no more files says so: a refused start no longer claims that the folder's project changed (with the advice to
  accept that), a folder is never recorded as another project because Git could not be started, and `agora doctor` and `agora status`
  name the service that is short of open files (`agora doctor` from a quarter left on). Linux only for the last two.
- When a machine cannot read its list of trusted devices for a moment (it can open no more files, say), your grants and the shared items
  in use there no longer end for good. They cover nothing until the list can be read again, then hold as before.
- A backup file made with `agora hub backup` can now be read only by you. For older backup files on Linux or macOS, check with `ls -l FILE` and run `chmod 600 FILE` if anyone else can read them.
- The activity log retries failed entries for commands and account changes. `agora status` shows entries still missing,
  including machine and team events. Local commands warn when a completed access, theme or password change was not
  logged.
- Repeated refused sign-ins are one entry in the activity log, with how many there were. Pairing and passkeys are the same.
- On Linux and macOS an idle machine uses less processor time: on Linux 1.76% of one core instead of 2.87%, with 40 idle agents in our
  tests.
- On Linux with glibc, stopping agents can now return unused memory to the system even while other agents keep running.
- If the disk fills while the installer copies the program on Linux or macOS, or the Linux AppImage, it removes the incomplete file and keeps the previous copy.
- On Linux and macOS, reinstalling from a script without a terminal now finishes without asking about starting at login.

## 0.3.95

### Before you update
- **Approval cards in 0.3.94 and earlier can show less than a request holds.** In a long request that the machine cut they can even show a command that is not the request's own. Until you have updated, open the full request before you allow it, and refuse one that does not say what it will do. Part of the fix is in the window, which comes with the hub (the desktop app opens the hub's window too), and part is on each machine: update every machine, then reload open windows. The terminal client shows a request as it came and was not affected by the window's part.
- Once per machine, after the update and at a moment when every agent and open terminal on it may end, run `agora down --agents`, then `agora`, unless you already did so with 0.3.93 or 0.3.94. It replaces the program that holds the machine's agents.
- Coming from 0.3.93 or older: agents that have run for a long time come back with an empty screen once. Coming from 0.3.94 their screen itself is kept.
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- Known, and in earlier versions too: when a machine is so busy that the program holding its agents gives no answer for more than ten seconds while Agora runs, Agora ends the agents there and starts them again. We are working on it.

### What you approve
- An approval card says what its short form leaves out: a request that shows as `ls` but also sets a folder or variables has the line "Also in the request: cwd, env" under it, wherever Allow is beside it.
- A long request that the machine cut could show a command from inside another field instead of its own. The card now reads only the request's own fields, shows a request that names a field twice as it came, and shows the shell when it is not one of the system's.
- An agent's request says what it is for in more cases: one that names only a tool call shows that call's command or files, every file it
  would change is listed, and up to 4 KiB of the request is shown instead of 300 characters. When the agent asks you to choose between several
  answers, the card lists them and says which one **Allow** gives; before, Allow sent the first one without a word. A request whose agent
  said nothing about it says so.
- Known: an agent's plan is shown as the raw text of the request, and the terminal client lists choices and files as the agent's machine sent them, not yet as a list.

### Agents
- A question a Claude Code agent asks after Agora itself was restarted under it reaches your windows again. Before, an agent that kept
  running through the restart had its questions refused, and they could be answered only in its terminal.
- A conversation that Claude Code moved to a new file still shows all its turns, each once, after the older file was deleted. Before,
  the turns from before the move were missing from the chat.
- Agora starting while the process that keeps a machine's agents is slow to answer no longer costs those agents their work: they run on, and Agora takes them up at its next start.
- An agent whose terminal has been blank for a minute is no longer shown as idle, and an agent that writes to it is told why its message waits.
- Clients that show only a tool call’s JSON-RPC error message now show the error code or the standard diagnostic. An unavailable team tool names the missing capability.

### The window
- A preview opened from a suggestion or by entering a port now waits up to five seconds for the hub to learn about it. A fast click could say the preview had ended while it was still opening.
- Lock now ends what the session left in the window: the next person who signs in no longer sees the work, copied text, open questions (Give to an agent, Close agent) or other things of the person before, and after the window locked, open windows are closed for whoever signs in next.
- What you type in a chat while your last message is still on its way is kept when you leave the chat before its answer; if that message then did not go, it comes back before what you typed. Before, the later words were gone.
- A Team chat message you typed and did not send is still there when you come back from another tab or place, in the room it was written for; a message that was on its way and did not go comes back too.
- A Team chat message that was sent while you chose another room leaves the box. Before, it stayed there as if unsent, and changing it sent it a second time.
- A Mark done or Send to review that fails keeps its question open, with the reason you typed and why it failed.
- While a new or changed task is being saved, Escape or a click outside no longer closes the editor; Cancel still does, and if the save then fails the board says so.
- A card in a flow says "Checking" only while a check runs; a card whose run waits at its check (its machine away after the flow
  went on again) says Waiting.
- A plugin’s open panel goes on working after “What it can see and do” is saved unchanged in Plugins. Before, it stopped getting updates and answers until it was opened again.

### The terminal client
- The terminal client tells you when a request has already ended and whether it was allowed or denied if the machine reported that decision.
- After you sign out the terminal client from another window, it tells you how to sign in again and stops retrying. It still reconnects after an outage.
- Closing a terminal window while the terminal client runs in it now ends the client cleanly.
- Closing a tab in the terminal client no longer says the agent is running when it has finished or its machine is away.

### The hub and updates
- The hub no longer keeps what a returning window missed in memory for as long as that window stays open. Windows that come back after a
  pause or a hub restart now cost it a small part of what they did.
- The updater and hub now keep HTTPS release downloads on HTTPS across redirects, including repository moves. Explicit HTTP mirrors still work.
- When a standby's copy of the hub no longer matches and is set aside, the kept copy now holds its newest events too. Before, those
  still in the database's log were lost.

## 0.3.94

### Before you update
- Once per machine, after the update and at a moment when every agent and open terminal on it may end, run `agora down --agents`, then `agora`, unless you already did so with 0.3.93. It replaces the program that holds the machine's agents. Until then, agents that run on through a restart of Agora no longer report their own state, and WrongStack agents are not woken for messages; `agora doctor` says so.
- Agents that have run for a long time come back with an empty screen in this update. Most agents draw it again within a few seconds; a plain terminal does so at its next output. From the update after this one their screen itself is kept.
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- On Linux 7.1 or newer, after going back to 0.3.93, stop and resume the confined agents that 0.3.94 started.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- Open windows need a reload after the hub is updated.
- Known, and in earlier versions too: when a machine is so busy that the program holding its agents gives no answer for more than ten seconds, Agora ends the agents there and starts them again. We are working on it.

### Agents and their models
- After an update or a restart, an agent that has run for a long time shows its screen again instead of a blank one.
- **A resumed WrongStack keeps its provider.** An agent started with a provider other than WrongStack's own default now comes back
  with it. Before, only the model and effort were given back, and WrongStack asked for a provider.
- **After a computer's clock was wrong and was set right, agents no longer lose the files they had reserved.** Until the clock's old time was
  reached again, which could take hours, reservations ran out unnoticed and another agent could take the same files.
- On Linux and macOS a machine with many agents no longer runs out of open files: past about 90 agents on Linux, and fewer where the
  system's limit is lower, it refused new agents and could lose its connection. A Mac that started Agora at login refused about the 30th agent, with a wrong reason. Agents run under the limit they had before.
- **On Linux, a confined agent's heavy job now has a memory limit and ends cleanly, as any other agent's job does.** Before, it ran with no
  limit, and a process that left the job kept running after it. Where the limit can't be set, the job doesn't start. On a machine with no
  systemd user session, or with one that has no message bus (some servers and containers), nothing changes.
- An agent that runs a heavy job through Agora can now see the job's memory limit and, when the job was ended early, why (`job_status` and
  `job_wait`).
- **On Linux 7.1 or newer, a confined agent can no longer reach your other programs through their socket files** (an SSH agent, the desktop
  session, Docker, tmux). To let it reach one, list that socket in `sandbox.sockets` in the machine's policy file. The agent's own servers
  still work, with one exception: a heavy job of the agent can't reach a server the agent started in `/tmp`; put that socket in the
  agent's folder. On older kernels nothing changes; `agora doctor` says what this machine can refuse.
  If you go back from 0.3.94 to an earlier version on such a kernel, confined agents that 0.3.94 started lose the mesh tools: stop and
  resume them.

### Nothing is lost, nothing stays behind
- **A message to an agent is no longer done twice when the connection breaks at the wrong moment.** The message had arrived, but the window
  said "It did not go through. Try again.", and trying again gave it to the agent a second time. Now it says that the message may have
  arrived, and sending the same words again reaches the agent once. The first message of a ready-made agent is kept from going twice in
  the same way. It works with machines on older versions too: nothing has to be updated on them.
- **An Allow or Deny given just as the connection breaks is told as it is.** The window said "The answer did not go through. Try again."
  and went on saying so after the connection was back, although the machine had taken the answer. Now it says that your answer may have
  arrived, and the line goes away once the request is no longer open.
- A terminal now says when what you typed may not have reached its machine, after a lost connection or when the machine was away, and when
  there is no connection and nothing you type is sent. Before, those keys were lost without a word.
- **A hub restore or import that was stopped midway no longer costs you the hub's last changes.** Run the command again, or start the hub:
  it has the database it had before. `agora hub restore` and `agora hub import` also refuse while an Agora or another command has the
  database open, and a second restore keeps what the first one replaced and says under which name.
- What happens on a machine while its disk is full now reaches Agora once there is room: an agent that ended there no longer shows as
  running, and the record of messages has no gaps. Up to 4 MiB wait in memory, and what waits is lost if Agora on that machine ends
  before there is room.
- An agent you stopped while its machine's disk was full stays stopped. If Agora on that machine then ended unexpectedly, automatic
  resume could start it again. Agora now writes the stop as soon as there is room. If it ends while the disk is still full, that can
  still happen.
- A machine whose disk is full no longer shows as offline again and again while its agents go on working.
- **When the disk is full, Agora says so.** `agora` names the folder and says to free some space, instead of "No space left on device (os
  error 28)". `agora status` says it too. `agora doctor` reports a full disk as a failure, also inside a container, on a network disk and
  when a quota is used up.
- Starting an agent on a machine whose disk is full now says that the disk is full. Before, it said that the request was not valid. The
  window also says so when a machine has less free space than it is set to keep, where it told you to stop an agent.
- `agora status` no longer says "connected" for a link that has ended when the machine cannot save the change, for example on a full disk.
- An agent that crashed and was about to be started again is no longer counted as finished when its machine shuts down or Agora
  stops in that moment: after the restart it is offered with Resume, and brought back by itself where the machine does that.

### The window and the desktop app
- **The lists say when an agent's machine is away.** An agent on a sleeping laptop stood in the agents list, on its card and on a phone's Home
  as "Idle" or "Working" with a running time, as if it were so now. It says "Machine away" there too, as its own page did.
- **A laptop that went to sleep with Agora open no longer keeps a shared terminal small for everyone else.** The others get their size back
  after at most about a minute and a half; the laptop's window reconnects by itself when it wakes. A terminal
  client that sleeps or is suspended (Ctrl-Z) has ten minutes, and reconnects by itself too.
- A plugin’s panel could stay empty when it loaded quickly. It now opens on the first try.
- The window does less work, both when nothing changes and while many agents write at once.
- Before the first agent starts, Home says “No agents running”. If a machine needs to trust your browser, Add a project links to Devices and trust and remembers your folder when you come back.
- Shift+wheel over WrongStack and other full-screen terminal programs scrolls only the window's own history. Before, it could send arrow
  keys to the program. The wheel alone scrolls the program, as before.
- The desktop app on Linux now saves files to the Downloads folder: a settings file, a theme, a layout, a conversation or a file from
  Files. Before, nothing was saved and nothing was said.
- The desktop app on macOS and Linux tells you where a file you save went ("Saved theme.json in Downloads.") and says so when it could not
  be saved. Two notices at once no longer cover each other.
- In the macOS desktop app, changing or deleting a specialist and using a saved brief over the length limit work again: the question is now asked in the window, where before nothing happened.
- Plugin panels work in the macOS and Linux desktop apps again: since 0.3.88 a plugin's panel opened there but stayed empty.
- On a tablet, long agent names have more room in the sidebar: Rename and the other actions are behind the arrow beside the name. In
  Machines, "Update all agents" is now beside "Add a machine", and on phones "Manage" has a row of its own.
- With larger text, map labels grow to fit their lines and the Details panel keeps its tabs and close button in reach. Notices wrap long machine names.
- A screen reader says once who is asking and what they want, and no longer interrupts you each time the remaining time changes. The time is
  there when you read the request.
- When you close the card design editor in Settings, the keyboard focus goes back to "Choose a design".

### The phone and touch screens
- **What you typed to an agent survives a page that the phone throws away.** A phone drops the page while you are in another app; the words in
  the message box were gone when you came back. Now they are there, in the same tab, and a message that was still on its way is there
  too, with a line that it may have arrived; sending it again reaches the agent once.
- **On a phone, Back closes what is open.** With Start an agent, Search, a menu or an agent's Files open, Back changed the page under it and
  left it open, or left the agent. Now Back closes it first and you stay where you were.
- On a phone, drag up or down to scroll a terminal program that tracks the mouse.
- On a phone held sideways, you can scroll past the project controls to read and select tasks. Long machine names, disk warnings and permission actions wrap on narrow screens.
- On a phone, a link to a machine that is no longer listed now explains what happened and offers a link back to All machines.
- On touch screens, the machine frame colours and Leave safe mode are easier to tap.

### The terminal client
- **The terminal client no longer types into an agent what you typed while it had no connection.** Those keys are thrown away until you see
  a live screen again, and a line says that they may not have reached the machine. You can also quit while it is trying to connect again.
- The terminal client no longer connects again and redraws its screen for the changes that come often: an agent's state and tokens, a
  machine's numbers, changed files and messages now go straight into its list.
- The terminal client keeps answering its hub while a question is on the screen, so a question left open for long does not cost the
  connection.
- On a narrow terminal, the line about typing that may be lost is shown whole, in fewer words.

### Machines and the command line
- Agora uses less CPU in the background when many agents and terminals are open.
- On a Mac that keeps Agora off the local network, the desktop app, `agora node enroll`, `agora tui --hub` and `agora panel` now say so
  and name the permission to turn on, instead of "did not answer", an internal error text or "connection lost". `agora status` no longer
  blames macOS when your Agora's machine is only off or this Mac has no network, and no longer says your Agora ended a connection that was
  never made.
- `agora service status` says when the login service starts another Agora folder than the one you use. `agora service install` leaves such a
  service as it is and says how to replace it. `agora service remove` names that folder first and does not stop the Agora you use
  (Linux and macOS).
- On macOS Agora no longer takes its own login service for somebody else's after you log in: `agora service status` names it as
  Agora's, and `agora service install` and `remove` work on it again.
- `agora status` shows the current address alongside a change saved for the next start. First setup explains when automatic startup is unavailable, and `agora agent start --worktree` explains when Git, a checkout or a first commit is missing.
- If another program takes the address you chose, `agora` and `agora status` say so within seconds.
  You can choose another port without waiting 20 seconds for the connection to fail.
- After a manual takeover, the terminal shows how to start the hub with the right address and folder. It tells you when to keep the terminal open and how to restart the hub.
- If Git is installed but fails to start, `agora doctor` and `agora agent start --worktree` now suggest checking `git --version`.
- If Git cannot run, background checks for changes pause for five minutes. Starting an agent prompts an earlier check.

### Windows
- Windows: at a log off, shutdown or restart the local service is now told before the agents are, and its supervisor is ended last,
  so an agent that the computer stops is offered to Resume (or brought back by itself) after the next login instead of being taken
  for one that finished.
- On Windows an agent's first Mesh call starts faster. With 40 idle agents, the node's average CPU use
  fell from 3.39% to 2.59% of one core in our tests.
- Windows (with agent confinement turned on): when an agent cannot start because a folder it would use cannot be marked for confined
  agents, or lets every user write, the message now says where: the folder it works in, which folder inside it, or another folder it
  is given.
- Windows, with confinement switched on (it is off by default): a confined start is refused, naming the file, when a file in a folder
  the agent may write has permissions that cannot be read, instead of being let through as if nobody else could write it.
- Windows, with confinement switched on (it is off by default): a confined agent's permissions are no longer taken back because
  another agent's record of them could not be read for a moment, or because the folder they are on sits on a drive or share that is
  not there right now. Such a record is kept and tried again at the next start, and the node's log names it once. A dead share no
  longer holds up a starting agent while the node tidies old records.

## 0.3.93

### Before you update
- Once per machine, after the update and at a moment when every agent on it may end, run `agora down --agents`, then `agora`. It replaces the program that holds the machine's agents. Until then, agents that run on through a restart of Agora no longer report their own state, and WrongStack agents are not woken for messages; `agora doctor` says so. From then on they stay connected through every restart and update.
- A WrongStack agent that was already running when you update asks before it acts only after its next start.
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store). After going back to 0.3.92, WrongStack agents running then need a new start to be woken again.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- Open windows need a reload after the hub is updated.

### Agents and their models
- A WrongStack agent stays reachable when Agora restarts or updates: messages wake it as before, and its state, model and effort go on
  being shown. This holds for agents started by this version or later and held by a keeper of this version or later (the small program
  that keeps agents running through a restart). The keeper is replaced only once no agent runs on the machine, so after the update,
  when you can stop the machine's agents, run `agora down --agents` and then `agora` once.
- An agent that keeps running through a restart or update of Agora on its machine keeps reporting its own state (Claude Code's
  hooks, for example), instead of falling back to its screen until it is started again. This holds for agents held by a keeper of
  this version or later: the keeper is replaced once no agent runs on the machine.
- **WrongStack asks before it acts unless you chose "Runs without asking".** WrongStack's own default is to act without asking, and a
  start that left the option off did not turn that off, so the agent acted unasked while the window said it asks. It now asks. To keep
  it from asking, choose "Runs without asking" when you start it. A WrongStack that was already running when you updated keeps acting
  without asking until you start it again.
- A WrongStack agent whose prompt is being rewritten before the turn shows as working, and one whose rewrite failed shows that it needs
  you: before, it stayed idle although the prompt had not been sent.
- `agora doctor` names the WrongStack agents that cannot be woken for messages because an older Agora started them before it
  restarted, and an agent that writes to one is told why no wake follows.
- `agora doctor` says when the program that keeps this machine's agents running through a restart is too old for that, what the agents
  lose at the next restart, and how to replace it.
- **WrongStack keeps its own way of working with Agora after it updates itself.** The first WrongStack started after an update, or
  after one slow answer, ran as an ordinary terminal program for its whole life: `agora_work` refused, and mail was typed into it. A
  start now asks the new program first and waits up to 5 seconds for its answer, and a failed answer is asked for again.
- WrongStack's todo list shows as its plan in the Chat view of its terminal, with each step's status, as Claude Code's does.
- **WrongStack in chat leaves nothing running for long.** The background helpers its chat agents start now end about a second after the
  last agent that uses them, not five minutes later.
- **Agents whose program renames Agora's tools find them.** Some coding agents list `inbox` as `mcp__agora-mesh__inbox`, or only after a
  search, and gave up when the short name was "not found". Agora's instructions and its skill now say so.
- When a question times out, Agora tells the sender whether the other agent was likely to be woken, when that information is available.
- The warning that an agent acts without asking now follows session changes on Home, in panes and tabs, on phones, in machine views and in the terminal client. A warning from launch stays in place.
- The Classic agent list now shows the red bolt when a session switches to a mode that acts without asking. The warning stays visible under the pointer and clears when the session switches back, unless the agent started with that permission.
- The session bar now shows launch settings even when you started the agent on another device. Settings with a live picker still show the current choice.
- When an ACP turn fails or returns an empty response, the app reads the last lines of the agent’s error output for that turn
  without waiting 100 ms, even on a busy machine.
- A Claude Code agent's Chat view no longer shows its earlier turns twice after Claude Code moved the conversation into a new file at a sign-in change.
- After an update, agents that kept running can again save a checkpoint of their task.
- **See how many helpers an agent has running.** Select the agent’s processor and memory figures to see the count when it has
  active helpers. Each helper has its own figures and is excluded from the parent’s totals.
- **An agent is told when it loses its claim on files.** If its machine slept or was cut off and the claim ended, or another agent took the
  files meanwhile, it finds a notice in its inbox with the paths.
- Reminders about unchanged work now repeat every eight hours by default. A new leader hears about it on the next check, and changes restore the usual reminder interval.
- Local flows now retry saving a check result after a temporary board write failure, so the run can continue or pause without repeating the check.
- When several flows are active, agents now receive the note from the flow that gave them their card. They also receive requested check output even when there is no note.
- Local boards now keep the most recently completed cards when trimming history, even after a restart.
- If you switch flows while deciding whether to stop one, the question now closes so you can’t accidentally
  stop the other flow. The previous flow’s stop request and any error stay with it.

### Nothing is lost, nothing stays behind
- An account's sign-in files can no longer be lost when Agora moves them to another disk and the move is interrupted.
- A machine that cannot read its record of which Agora it follows no longer connects to an older one meanwhile. `agora status` says so, its
  agents keep running, and it connects again by itself once the file can be read.
- An agent's inbox that cannot be read when its machine's Agora restarts is no longer emptied: its messages come back once the file
  can be read.
- A shared item you removed does not come back when a machine cannot read its files for a moment.
- An agent you took out of standby is not woken because a machine could not read its list for a moment.
- A device you limited to some projects can no longer act in the others for a moment after a machine starts while its list of trusted
  devices cannot be read; until the machine has read it once, no device acts there.
- **A folder of stored secrets that cannot be read is no longer taken as an empty one.** An agent that could reach it is refused, an
  agent's updater does not run meanwhile, the values already known stay out of the chat history, and `agora node secret list` says so.
- **A wrong clock no longer deletes chat history.** If a machine's clock read weeks ahead for a moment, its Agora removed the chat history and
  the list of ended agents as too old, for good. It now waits until the clock has run evenly for 15 minutes.
- **On macOS, ending an agent or a job no longer leaves some of its programs running.** A program that macOS runs with special rights, such as
  `top`, was not seen as the agent's and stayed behind; so could a program started in the very moment the agent ended.
- **On macOS, an agent that runs as another user is still shown as running after Agora on that machine was killed and started again.**
  Before, Agora forgot it though it still ran. Agora may not end such an agent: **Stop** says at once that it did not work, and you end it
  yourself.
- On Linux, ending an agent also ends a child that one of its background processes starts at that very moment. Such a child could run on
  before.
- **On macOS, `agora down --agents` ends its agents even when Agora on that machine hangs.** Before, an agent with output that nobody had read
  could stay, and the command said it was stopped.
- **Nothing of a job runs on after Agora is gone.** Stopping or updating Agora ends its running jobs with everything they started; if
  Agora was killed, its next start ends what is left. On Linux and macOS, a process that a job had put in a group of its own, or that
  ignored the request to end, kept running.
- **Stopping a confined agent's job on Linux also stops what it moved to a process group of its own.** Before, such a process kept running
  after the job's time limit or a cancel.
- **On a Mac, a heavy job that passes its memory limit is ended.** Agora now reads the job's memory twice a second and ends it, with all it
  started, over its class's limit (`jobs.memory.*`); before, such a job ran with no limit at all.

### The window and the desktop app
- **Home's Working cards show how far an agent's plan is.** While an agent works on a plan it reported, its card has a thin line with
  the steps done of all beside it ("2 of 5"). An agent that reports no plan has no line.
- Home keeps agent names and numbers inside their cards, even when two machines with long names
  use the same agent number. Hover over a shortened agent name to read it in full.
- In Home’s Needs you list, the agent name now has its own line. The time stays visible beside the machine name even in a narrow sidebar.
- Counts in the navigation bar now sit above the icons so even 99+ leaves each icon easy to recognize.
- When the agent list is empty, the Agents page now offers to start an agent if you can start one.
- Narrow task filters now show a short hint that fits. The full list of ways to filter remains available on hover and to screen readers.
- Hovering over an agent now covers its state mark completely while the row controls are visible.
- In Machines, the Map now fills the space below the tabs even when an update notice or the steps to add a machine are visible.
- **The current section tab is no longer cut.** On a narrow screen the end of the current tab (a project's Changes, a machine's Settings)
  could stay cut at the edge when the window's font arrived late. The row now follows, unless you scrolled it yourself.
- If the tab row cannot settle on whether to show the More button, you can still scroll through the tabs and use the window.
- **A message you sent no longer comes back in the box.** Leaving an agent's chat in the moment a message went could leave its words and
  images in the box as a draft, and a press on Send would have sent them again. A message that did not go is now kept as a draft even
  when you had already left the chat.
- **View stays on an agent's browser that chose its own DevTools port.** It used to disappear after about a minute.
- **View is offered only for a DevTools port that the agent's browser really listens on.** A port named on the browser's command line is
  now checked first, so a wrong one, or one another program holds (two browsers told the same port), is no longer offered.
- Forgetting a machine now hides its own task boards in open windows. Boards on other machines stay visible, even
  when their tasks have the same numbers.
- Team chat now uses the shared task’s title in acceptance notices, even when a machine’s own board has a task
  with the same number.
- The window shows one tooltip at a time, and Escape closes it before the dialog, menu or sheet under it. Escape typed in a terminal
  still reaches the agent while the mouse rests on a label.
- Screen readers announce new requests while you work elsewhere in the window, without moving the keyboard focus.
- Screen readers announce a lost connection once, without repeating the message at each retry.
- **Notifications go on after the clock is set back.** The window kept silent until the clock had caught up, for hours if it was set back by hours,
  also when an agent needed you.
- Typing in a terminal stays responsive while a preview page loads over a slow connection between the machine and the hub.
- The desktop app's window opens in its own dark or light colour at once; on a dark system it no longer flashes white first.
- Opening or reloading the window with Light or Dark chosen in Settings no longer flashes the system's colours first when the system is set to the other one.
- **The desktop app keeps you signed in when the saved hub’s old local address is free.** If the hub was offline at startup,
  press **Connect** once it responds to reopen it at that address. The connect screen also makes one connection at a time,
  connects with a certificate you have just fetched, and drops the “agora desktop” note after **Cancel**.
- **The desktop app's page keeps still.** On a Mac, scrolling past its top or bottom no longer pulls the whole page away and shows another
  colour behind it. In a browser nothing changes.
- Turkish menus and messages now use “görev listesi” for task lists and reserve “pano” for the clipboard.

### The phone and touch screens
- On narrow phones, swipe the agent’s tools sideways to reach every button. A fade shows when more tools or Preview setup steps are out of view.
- On a phone, the Map's two views are named 3D and Map, as in the window, and a link to the flat map opens it.
- On narrow phones, an agent’s activity moves below its state and machine when the words need more room.
- On a phone or tablet, tapping Esc in the terminal now discards keys waiting for typing permission, just like
  pressing Escape on a keyboard.
- On touch screens, the System prompt link and pane header buttons are easier to tap without changing the layout.

### The terminal client
- Narrow Needs you panels in the terminal client keep the waiting agents’ names visible, even with long translated states.
- The terminal client’s narrow sidebar now keeps space for the names of agents waiting for you.
- The terminal client's command menu shows more of each command and marks shortened labels with an ellipsis.
- Long terminal notices use the space above the footer and keep the copy or close hint visible on narrow screens.
- In the terminal client, a new link waits for the current notice to finish instead of replacing it before you can read it.
- When several servers start together, the terminal client shows their preview suggestions one at a time.
- In the terminal client, Escape pressed just before a reconnect no longer turns the next letter into an Alt shortcut.
- The terminal client shows the full layout replacement warning at 80 columns in English and Turkish. Turkish shortcuts now name project tasks separately from the clipboard.

### Machines and the command line
- **A laptop that wakes is back online at once.** If its Agora had been out of reach for more than five minutes before it slept, the machine
  could stay Offline for up to about a minute after it woke.
- After an update, `agora status` shows the version of the running hub even when its supervisor still runs the previous release.
- `agora status` says when your Agora answered but does not accept this machine's certificate, and how to join the machine again. With
  several addresses it no longer shows "nothing is listening" from another address instead.
- `agora doctor` says when agents held by an older agent keeper stop reporting their own state (once they run through a restart of Agora), and `agora update` says what to type to use the new version.
- A takeover or `agora node follow` that waits for your answer checks again before it changes anything: when this machine learned of a
  newer hub meanwhile, it says so and leaves it in place, instead of going back to the older one or making a second hub. Of two
  changes to the hub's saved address confirmed at the same moment, only one is taken; the other window is told.
- `agora hub takeover --from` with an export older than the Agora this machine already follows says so before it asks, and refuses with
  `--yes`: other machines would not follow the result. The guide says what to do when only that old export is left.
- **Agora says plainly what confinement does not hold on Linux.** `agora doctor` and the guide now say that it guards against mistakes, not
  against a program that wants out: such a program can ask a service that runs as you to start something outside.
- **On macOS, a disk larger than 16 TB is shown at its real size.** Agora said about 4.4 TB for one of 20 TB, and its free space could be too
  small in the same way.
- On Windows, Changes now shows edits to files with long paths correctly, even when Git's long path support is off.
- The command line names an unknown command and suggests a close match when there is just one.
- Command help lists the leader's optional task handoff on a plan limit, the data folder for agent listings and the hub folder and release URL for diagnostics.
- Command help wraps at spaces in the terminal and keeps its original lines in files and pipes.
- First-run instructions now reflect that setup can ask several questions.

## 0.3.92

### Before you update
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- New in Needs you: a Claude Code agent's permission prompts can be answered from the window and the phone. This works for Claude Code agents started after the update; one already running when you update keeps asking in its terminal until its next start.
- On Linux, an agent confined with no network now has no network at all (no UDP, ping or raw sockets either). A 32-bit program ends there, and a machine without seccomp, or not x86_64 or aarch64, refuses that level.
- Open windows need a reload after the hub is updated.

### Needs you
- A Claude Code agent's permission prompt now also appears in Needs you, on the window and the phone. Allow or Deny it there and
  the agent goes on; the prompt stays open in its terminal too, and whichever answer comes first counts. It needs the hub reachable
  and a trusted device; otherwise, or for a command too long to show whole, the prompt is answered in the terminal as before. An
  agent that kept running through a restart or update of Agora on its machine has its permission questions answered in its own
  terminal until it is started again: the window can answer only an agent the running Agora started.
- A Claude Code agent no longer shows "Needs you" for minutes while it works or waits, only because a command or an answer on its screen quotes the words of a question such as "Do you want to proceed?".

### Agents and their models
- An agent's card shows the model it uses now, and its tokens and cost keep counting, after Claude Code moves the agent's running conversation into a new file while other agents work in the same folder.
- A Claude Code agent whose conversation Claude Code moved into a new file (at a sign-in change) is resumed into that conversation after a restart, a take-up or Resume, instead of the point where it moved, which lost everything since.
- The full-size agent page shows the agent's model and effort chip in its bar, as its row, pane and card do.
- Agents list: hovering an agent that acts without asking no longer hides its red bolt under Rename, Close and ⋯; the bolt is drawn first among them and still opens its tooltip.
- Image paste for WrongStack: an image pasted or dropped on a WrongStack agent's terminal, from any device, is sent to its machine and its path typed into the prompt, which WrongStack 1.8.18 and later attaches at Enter.

### Terminals
- A terminal whose program ends (it exits, crashes or is killed) no longer stays in mouse mode or on the program's full-screen view: the wheel scrolls and a drag selects again, and the view's last screen stays readable as plain text.
- On Linux and macOS, a program that asked only for focus events (an editor that rechecks its files when you come back to it, for example) still gets them after a node that was killed or crashed is replaced.
- In the terminal client, closing the pane in focus or applying a saved layout now moves focus to a pane on screen, not a tab in the background, so what you type goes to the agent you see.

### The window, themes and the phone
- Agent card designs: a new choice, "Follow the theme", draws every card in the look the active theme suggests (frame, fill, strip, logo, density, spacing), with each agent's name, number, role, model, effort and context; a design set for a state, agent, project or machine still comes first, and a theme that suggests no look keeps Classic.
- Themes: the starter themes Aurora (dark) and Lagoon (light) suggest a look for agent cards, which your cards take when you pick "Follow the theme" in Agent card designs; the terminal client lists it as not used.
- The desktop app now uses the same wing-shaped A icon as the web app on Linux, macOS and Windows.
- On a phone narrower than 360 px, an agent's screen keeps the agent's name readable: Next in its top bar shows an arrow and its count there (its words stay its name and tooltip).

### Confinement and the node
- On Linux, an agent confined with no network can no longer send its own DNS queries over UDP, use QUIC, ping or use any other network socket but TCP, which was already refused; unix sockets stay (so a local name service's socket still answers), a 32-bit program cannot run under that level, and a machine without seccomp filters refuses it.
- A `sandbox.kind.<kind>` or `sandbox.project.<id>` line the node cannot read now confines every agent at its level even when a `sandbox = …` line comes after it, as it already did when the `sandbox` line came first.
- A test run that closes a port and opens the same one again between two of the node's looks no longer raises a "Started a server"
  notice: a port is suggested only while the same socket keeps listening.
- A shared folder's held-work notice no longer says a whole new set of more than 2000 changed files has been held since an earlier, already finished set was first seen.

## 0.3.91

### Before you update
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- This release brings the new look (Nightfall) in full. What moved: the places bar shows icons only (Settings › Appearance › "Show names under the place icons" brings the names back); Tools and Choose theme are in the top bar's "⋯"; Home's right side is a quiet Changes · Finished column (its other tabs are behind the panel button, which also folds it on a second press, or Esc); Home's agents at work are cards; an agent's views are one pill. The old look stays one click away as the Classic theme.
- Open windows need a reload after the hub is updated.

### The new look: Nightfall
- The window has its own mark, a wing-shaped A on the brand gradient: in the top bar, on the sign-in page, on the phone and in the network view, and as the web app's icon (the tab's icon and the home-screen icon). The desktop app's icons follow later (Nightfall).
- The window has a deep frame and one canvas: the places bar, the top bar, the list and the status bar stand on a darker ground, and the work sits on a rounded canvas with a soft glow of the brand's colours at its top, with no lines between them. The top bar's search is a round pill, and the theme editor now offers the window layout and the glow. The Classic and High contrast themes keep the window as it was.
- The places bar on the left shows icons only, with the current place on the brand gradient; each place's name shows when you point at it. Settings → Appearance → "Show names under the place icons" brings the names back.
- Tools and Choose theme moved from the top bar into its "⋯" menu, with the same commands and keys, and Lock is a quiet icon. The status bar now shows its facts as words, each led by a coloured dot, with no icons.
- Heads are larger and clearer in the default themes: a page's name is set large with its summary under it, lists and sections get
  their own steps, and pages have more room around them. Classic and High contrast keep their sizes.
- A request is a warm card with no outline in the default themes, its change in a darker box, and Allow (like every main button) in the brand gradient. Classic and High contrast keep theirs.
- Home's right sidebar opens as a quiet column with the Changes and the agents that finished or failed; the other subjects are one click away on the top bar's panel icon, and every other place keeps its tabs (Nightfall, move 2). To fold it on Home: click the panel icon twice, or press Escape in the column.
- Home shows the agents at work as cards: each says where it runs, what it is doing now, its model and effort, and how long it has worked.
- An agent pane's views (Terminal, Conversation, Files, Changes) are a taller pill whose chosen view sinks into the window's tone in bolder words (Nightfall, move 5).
- In the Agents place each pane is a soft card on the canvas, set apart by space instead of a line, and an agent's terminal sits in it as a deep well with no frame (Nightfall). The Classic and High contrast themes, and a theme that sets its own pane spacing or lines, keep their panes.
- The window's cards, Settings groups, chips and segmented controls lose their outlines (Nightfall): they stand apart by their colour and a soft shadow, the chosen row is brand-tinted, and pills, chips and the view switch are round. The Classic theme keeps the window as it was, and High contrast and a system asking for more contrast keep the lines.
- The agent chat takes Nightfall's look: one 760 px column, your messages as soft tinted bubbles, the agent's steps, plan and changes as quiet boxes without lines, round chips in the message box and a round Send on the brand gradient. Classic and High contrast keep today's look.
- In Nightfall a project's task columns are soft tinted panels with no outline, and in Settings the language list and the plain buttons are soft chips without a line; the chosen choice in a switcher like "System · Dark · Light" sits in the page's tone with its ring. Classic and High contrast keep today's look.
- On a phone, Home takes the new look: the screen is one canvas with the brand's glow at its top, the lists and the request card stand on it as soft raised cards with no lines between rows, and the bottom bar marks the current place with the brand's tile. The Classic and High contrast themes keep the phone as it was.
- On a phone, an agent's screen takes the new look too: its chat is the window's (no lines on its boxes or your messages, round chips and the gradient Send), and the buttons above it, the notices, a folded request and the bar for what needs you stand on the canvas with no lines. The Classic and High contrast themes keep the phone as it was.
- The terminal client draws Nightfall's darker frame around the work under the Dark and Light themes, and an installed web app's splash takes the same colour; Classic and High contrast keep their look.
- A chip that shortens its words (Runs inside, Account, Model, Shared, Unread, Confined, Asks less, Can't receive mail) now shows its
  whole meaning in a tooltip on hover, on keyboard focus and on a tap, on the desktop and the phone, as the acts-without-asking sign
  does; before, only a screen reader could hear it.

### Terminals
- After a node that was killed or crashed is replaced, a full-screen program that asked for the alternate screen and mouse reports only once (WrongStack's terminal UI) keeps getting the mouse wheel, instead of the window scrolling its own history.
- A terminal on another machine no longer stays frozen after that machine's node restarts cleanly: the window subscribes again and shows the program's output, where it could keep its last screen and show nothing new until a reload.

### The window and the phone
- A window narrowed to a phone's width while an agent's pane was open in the Agents place no longer goes blank: the pane's tab row, drawn with no room for a moment, kept showing and hiding its "more" button until the page stopped.
- In Preview, the "This page cannot select an element" note and its "How to enable" steps sit between the Preview bar and the page instead of over the page's top corner, so the app's own buttons under it stay usable.
- On a phone 390 px wide, an agent's screen keeps the agent's name in its top bar: a "Runs inside" chip shows its terminal icon there (its words stay in the Agents list) and no longer covers the agent's state.
- On a 340 px phone a working agent's top bar gives its activity the machine's room, as it already did on narrower phones (the machine is still read out).
- On a board too narrow for one column, a card dragged to the end of the column tabs now scrolls them, so it can reach a column whose tab was out of view.

### Agents, jobs and browsers
- An agent the node takes up after a restart or an update keeps handing heavy jobs to Agora, as before the restart.
- An agent's short-lived servers, such as the ones its test runs start and stop, no longer flash a "Started a server" notice: a
  port is suggested only once it still listens about 5 s later.
- On Linux, a headless Chrome an agent starts is now shown as headless, with its DevTools port and View, and Playwright's headless shell is noticed at all: Chrome rewrites its own command line into one line, and Linux shortens a long program name, so before neither was read right.

### Sign-in
- After the hub-wide sign-in limit was reached, a right password or token that had been counted among the tries now lifts the lock when the count falls back under the limit, instead of leaving every remote sign-in locked out until it expires.

## 0.3.90

### Before you update
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the job runner stay off by default.
- The window's Dark and Light themes now use the new Nightfall colours; the old look is the Classic theme in Settings › Appearance.

### The look: Nightfall
- The window's Dark and Light themes take Nightfall's colours: ink-blue surfaces, a violet accent and rounder corners. The colours from before, with their flat look, are a new starter theme, **Classic**, one click away in the theme chooser. Themes you made or copied keep their own colours; a theme file that inherits Dark or Light gets the new ones for what it leaves out.
- Theme files: six colours the window now derives from a theme's surfaces and accent (`ground`, `inset`, `side`, `brand-from`, `brand-to`, `on-brand`) are refused when a file sets one, with what to set instead, and two new chrome words, `layout` (`canvas`, `flat`) and `glow` (`soft`, `none`), are read; a file names them only off their default, so older windows keep reading every theme. They are drawn from the Nightfall shell on.
- The 3D Office has a layered skyline outside the windows, oak ceiling fins and more detailed workstations when you walk inside.

### Agents and their chat
- A Claude Code agent's todo list now shows as its plan in the agent's Chat view, each step with its status. The newest list is shown and earlier ones stay folded.
- A Claude Code agent that tracks its work with the Task tools now shows its task list as its plan in the agent's Chat view, each task with its status, updated as tasks are made, changed and removed.
- An agent's model follows a switch made inside its session (Claude Code's `/model`). Before, the window and the terminal client kept showing the model it was started with ("opus"). Now they show the model the agent last reported, by the name the agent reports ("claude-fable-5-2"), once it has reported one. The details still say what it was started with.
- A chat message can now be images alone: on a machine updated to this release, Send goes with an image and no words, and the bubble shows just the images. The terminal client names them ("You: 2 images (PNG · 240 KB)"). A window tab left open across the update shows such a message as empty until it is reloaded.
- An agent's unread chip now says how its machine answered the latest wake-up in a short word, "started" or "accepted, waiting", with the reason beside it when there is one; the full sentence stays in its tooltip.
- In Team chat, read and archived marks and phone links stay with the right message when several messages arrive
  in the same millisecond and the oldest leaves the list.

### The window and the phone
- Home's Overview no longer repeats who needs you while Home's list beside it shows them: it starts at Working, and the head's "N need you" opens the first request. Fold the list and the Needs you group is back.
- A tool asked for from the command palette (Terminal, Changes, Files, File manager), or a terminal started from Machines, now opens the Agents place where its pane is shown, instead of opening unseen behind Settings or Machines.
- The "N things need you" banner no longer lands on a request pinned above an open chat's composer: it stands above the request (and the queue or plan strip there), as it already stood above the composer.
- On a machine's own board, a report in Review whose task builds on one that was returned now shows Accept waiting and names the task to accept first, as the hub's board does, instead of letting you press it and be refused.
- On the phone, Forward after Back from a page an agent sheet's action opened reaches that page again, instead of being sent back.
- On a narrow phone, a notice or error in a dialog no longer squeezes its words into a thin column beside its icon: the icon shares the title's line and the words take the box's whole width.

### Jobs: Agora runs agents' heavy work
- A machine's owner can let agents hand their builds, test runs, browser runs and benchmarks to Agora (`jobs = on` in the node's policy): they run one class at a time at the lowest priority, capped in memory where the machine allows it, and the agent is told when each ends. Off by default.
- On a machine whose owner turned jobs on, the machine's page and its row in Machines list the builds, tests, browser runs and benchmarks Agora runs for its agents: what runs and for how long, what waits and why, and the last ones that ended with how they ended. A finished job's output can be read, and the owner can cancel a waiting or running job. An agent's breakdown (behind its "12% CPU") says how many jobs it has.
- Structured agents (those Agora drives through an adapter) can hand heavy jobs to Agora too, with the same clean environment as their
  adapter and never their sign-in secrets; an agent taken up after a node restart is told to be started again before its jobs run.
- A heavy job no longer ends as "did not finish" with its exit code lost on some machines: its memory cap is now a whole number of
  pages, so the node reads it back as asked.

### Machines and trust
- When a machine cannot read one of its trust files, allowing a project's leader and giving or changing what agents may start now say which machine and which file, and how to fix it, instead of "Try again". Team changes, ending those permissions and stopping a flow also use the shared error words for a refusal they have none of their own for.

## 0.3.89

### Before you update
- Your Agora's store is still at version 29, as in every release since 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement and the new job runner stay off by default.

### The window: places, panes and the sidebar
- Machines is one place with tabs: All machines shows Update all and the other lines about every machine above Health, Plans and the Map, and a chosen machine shows Overview, Updates, Permissions and Settings right there, instead of a separate Manage page. Each machine and tab has its own address, so Back, a reload or a link opens it again.
- Home is now where you answer what waits for you. Its list shows Needs you (the request that runs out first on top), Review (reports waiting for your decision), Unread messages (the rooms and conversations with new messages) and, last, Overview. Choose a request to read it whole and Allow or Deny it, or a report to read it and Accept it or Return it to Backlog. Overview shows your agents by state, and an agent that waits for you is no longer counted as working. The Needs you place is gone: its count is on Home's icon, and old links to it open Home. The right sidebar stays folded on Home.
- Home's Needs you has an "All" button again that shows every request as a full card on one page, beside the one-at-a-time queue, and Home's right sidebar starts open again (your own choice to fold it is kept).
- The right sidebar has Changes, Projects, Team chat and Usage beside Needs you and Clipboard again, on Alt+Shift+1 to 6 as before, while each of them keeps its own place too.
- Overview, Needs you, Projects, Team chat, Usage, Map and the theme editor can be opened as panes again, in Agents beside your agents, from the pane menus, the + menu, Tools and the command palette, while each keeps its own place. A saved layout that holds one shows it again.
- Project tabs now have their own addresses, so Back, Forward, reload and copied links return to the same tab.
- Team chat now opens on All messages, or on your project's room, so you can always write; an unread talk between two agents stays a row with its count instead of being the first screen.
- More ⋯ says when an agent you are not looking at wants to open an address, and its row takes you to that agent. The terminal
  client says it in its footer, where Shift+O opens it on your computer.
- Percentages read the same way everywhere in English, as "97%" with no space, and the agent card designs have an icon of their own, apart from the theme palette.
- A language chosen in Settings now reaches what the window already shows: a conversation's messages, steps and plan, the agent tiles and the health ring no longer keep the old language's words until something else changes. On a phone, an agent's Terminal | Conversation row fits 390 px again: beside the tool buttons, the view not shown is its icon alone.
- A project's Overview keeps each agent's whole name in its Agents card: the agent's state is a coloured word under the name, beside its machine ("Laptop · Needs you"), and its shape at the row's end.
- In Turkish, an agent pane's head keeps the agent's name readable: its Restart and Stop, then its views, turn to icons earlier, since their Turkish words are longer.
- A menu row shows an agent's or a machine's name written right to left in its own direction, without reordering the words around
  it.
- The floating "Needs you" card no longer opens over an agent's chat for the request already pinned above its composer; it opens as before once that chat is closed, hidden or scrolled away, and the request still counts on Home, in the tab title and on the badge.
- The default terminal colours are easier to read: dim grey text on dark themes, and the greens, yellows, reds and cyans on light
  themes, now stand out from the background as much as other text does.

### The phone
- On a phone the bottom bar is the window's places: Home, Agents, Projects, Team chat and Machines. Only Home carries a count,
  how many need you, and Home lists every request (the first three, then "Show N more"). More is the ⋯ in every place's header and
  keeps what it listed before; Settings is also Home's gear. Clipboard and Preview are also buttons on an agent's screen, and the
  Clipboard's Back returns to that agent. The file browser and the empty clipboard no longer say "on the left" or "click".
- On the phone a project has the window's tabs in one row: Overview, Tasks, Flow, Team, Workspaces, Changes, GitHub and Project settings, none in a menu. A link to a project's tab opens that tab on the phone too.
- On the phone a machine has the window's tabs: Overview, Updates, Permissions and Settings, in place of one long page, with its system and whether it is online over them. A link to a machine's tab opens that tab on the phone too.
- On the phone, a project's Tasks shows its columns as chips, with the chosen one filled, so they no longer look like a second row
  of the project's tabs.
- On the phone, More lists an agent that asked to open an address, as the window's More does, and its ⋯ shows a dot while
  something there is new.
- On a narrow phone, a working agent's top bar says what it is doing instead of cutting both its machine and its activity to a letter.
- On the phone, each agent in the Agents list has a More button that opens the agent's actions (open, rename, choose a card design, give a task, close) as a sheet from the bottom of the screen.
- On the phone, an agent's More sheet also closes with a swipe down from its top or with the phone's Back, which then stays on the page.

### The agent chat
- An agent's chat takes less room to write in: the message box starts at one line and grows as you type, on a phone or in a narrow pane the agent's settings are one "Session settings" button holding the same menus, "Sent." goes after a few seconds, an ended agent no longer shows an empty box (a draft you had typed stays readable), and the "things need you" note no longer covers the Send button.
- An agent's chat says things once: in a pane, the plan limits button is only the pane's own; on a phone, the bar above the conversation goes, its state shows in the top bar (with "85% context" when the context is nearly full), History is in the agent's ⋯ menu, and the usage dialog starts with the conversation's context, tokens and running time.
- An agent's chat reads more plainly: your message's time and Copy sit in a quiet row under it, so a short message is a one-line bubble; a group of steps that still runs says so ("Running a command"); the working line says what runs now and for how long ("Running a command · 12 s"); and on a touch screen a reply's Copy shares its row with the reply's time.
- An agent's chat keeps its plan in sight: while steps are left, one line above the box says "Plan · 1 of 2 done · fix the bug" and takes you to the plan. An empty conversation says "Tell {name} what to do" and offers up to three of the agent's own commands, which go in the box without sending anything.
- A chat agent's unsent message and the images waiting with it stay when the window crosses the phone width, or when you open another agent and come back, as a terminal agent's words already did.
- Conversation now finishes reading a long tool result when you open the view while the agent is still writing it.
  Live updates and history use the same 16 MiB limit per line.

### Images for agents
- An image pasted (Ctrl/Cmd+V) or dropped on an agent's terminal goes to the agent's machine, and its path there is typed at the cursor, so Claude Code, Codex and other terminal agents can read it, on this machine or another.
- A chat agent's message box takes images: add them with the image button, paste or drop them, and they are sent to the agent with your next message.
- On a phone, while an agent's terminal is shown, its ⋯ menu has Send an image: the picked photo or screenshot goes to the agent's machine and its path is typed for the agent, as a pasted image's is.
- On Windows and Linux, Alt+V in an agent's terminal sends an image on the clipboard to the agent, as pasting it does; with anything else on the clipboard, Alt+V reaches the program as before.
- In the desktop app, drop a PNG, JPEG, GIF, or WebP of up to 8 MiB on an attachment-capable pane on another machine to send the image. Panes on this machine still paste file paths.
- In the desktop app, images dropped on the chat of an agent on another machine now wait in its message box, ready to send with your message.
- A chat message's images show in its bubble: the pictures in the window that sent them, and a tile with each image's type and size in any other window or after a reload.
- Images sent to an agent no longer carry their location, camera details, comments or hidden thumbnails; a photo still shows the right way up. A huge JPEG or WebP is refused before your browser tries to open it.
- A machine can now receive images for a running agent. Chat agents with image support receive the images directly, and other agents can read them from private files that disappear when the agent ends.
- Only the window that sends an image receives its file path. If a machine lacks image support, the hub now rejects the message before its images can be lost.

### What each agent uses
- The Agents list now shows what each running agent uses, such as "12% · 1.2 GB", under its name (hover for the full figures). A new card design, Agent resources, puts these figures on their own line, and any design can add them as the Agent CPU and Agent memory fields.
- An agent's pane says what it uses on its machine, "12% CPU · 1.2 GB", and pressing it shows the breakdown: processor, memory and the most so far, processes, what is left running after it and the programs running longest.
- A machine's page lists what each of its agents uses (CPU, memory, processes, and what still runs after the agent), sorted by CPU or memory, with the agents' sum and what the rest of the machine uses.
- A machine's page lists each agent once: an agent with a reading is a row of the use table (with its state), the others stay in the list below.
- A rich agent card and the breakdown behind an agent's "12% CPU · 1.2 GB" show the last readings of its processor use as a small strip.
- An agent's breakdown lists the programs it has run longest, up to three, each with how long it has run and its share of the processor.

### Agent cards
- Agent cards can have two new frames, a soft glow and a ring, and a fill, all in the agent's own colour. Pick them in Card designs. Agents coloured amber or rose keep the plain border, because those colours mean Needs you and a problem; their colour stays on the avatar.
- Agent cards can show one line only, or a card with a strip of the last minute's activity. Pick the density in Card designs; the card you use today stays as it is.
- Every agent card has a More button that turns the card to its back: its actions (open, open in a new pane, rename, copy the last reply, close) and a few facts (context, branch, changed files, tokens). Press Less or Escape to turn it back. The card's other menus stay as they are.
- The back of an agent card has a Give a task menu: pick one of its project's open tasks and the usual Give dialog opens, ready to send it to that agent.

### Tasks and flows
- The Tasks board's columns keep a readable width and scroll sideways instead of squeezing, with a fade at the edge that has more. Each column can be widened by its edge or folded to a slim strip with its name and count, and the board remembers that. An empty column starts folded. In Review, each report has its own box, Select all takes the reports the filter shows, and the selected ones can be returned to Backlog together as well as accepted.
- A project's Flow page lists every flow in force, each with what of its limits is used and its own Stop; choosing one shows its steps,
  tasks and parts, and the board's flow line names each one. A card in a run names its own flow's step. Set up a flow adds the new one
  beside the flows in force or replaces one of them, and says before signing when it could take the same tasks as one it runs beside.

### Previews, links and browsers
- Preview checks, when a page loads, whether it carries the selection tool. On a page that doesn't, "Select an element" stays quiet and leads to one short line you can dismiss, with the setup steps behind "How to enable". A reload clears it.
- Preview's suggested apps drop the ones whose agent has ended, and a machine shows its newest five, with "N more" for the rest.
- Preview's suggested apps go by themselves when the server an agent started stops listening, on a machine that says so.
- In the desktop app, a previewed app's WebSockets now connect (a dev server's hot reload among them): the app's loopback mirror now
  sends the preview's own origin, as a browser tab does. A preview a machine refuses because it does not trust the device now says
  which machine and the command to run there.
- Programs started by an agent can still offer links in your window when the agent keeps its reporting credentials
  private. A failed offer leaves the address out of the error message.
- Links offered by an agent to `[::]` or an IPv4-mapped local address such as `[::ffff:127.0.0.1]` now use Preview on
  the agent’s machine. The window also recognizes these links from older nodes.
- An agent's pane says when a real browser runs in its process tree on its machine, where nobody sees it, and has Close, which ends that browser and leaves the agent running.
- An agent's browser started with `--remote-allow-origins=*` now has a View button next to Close, and its DevTools port gets a Preview card that says it controls that browser. A browser started with `--remote-debugging-port=0` is found by the port it listens on.

### Agents: waking and stopping
- An agent’s unread count now shows whether its last wake started a turn or was accepted and is still waiting.
- Agents that send direct messages now learn whether the receiving agent started a turn, is waiting, declined the wake or did not answer.
- `agora doctor` now shows when a terminal agent reports that a wake can start a turn.
- A terminal agent that tells Agora its provider, model and effort keeps showing them after its machine's node restarts; before, they went blank.
- A terminal you close stays closed. A plain shell ended with `exit`, or an agent you end yourself with `exit`, `/exit` or Ctrl-D, is
  no longer started again when mail comes for it. A closed agent whose machine keeps it for mail now says so in its pane, with Remove
  beside it.
- Stopping an agent on Linux also ends the helpers it started that left its process group (a tool's background daemon): they get
  two seconds, then they are ended with it.
- On Linux, stopping a WrongStack terminal or ACP agent now leaves detached helpers available to other clients.
  A helper used only by the stopped agent can also keep running.
- Stopping an agent that runs through an adapter (a chat agent) on Linux now also ends the helpers it started that left its process
  group, as stopping a terminal agent does, and such an agent runs in a memory scope of its own.
- On Linux, an agent that runs through an adapter and whose own settings name another way to the user's service manager now starts
  without a memory scope of its own, instead of failing at every start.
- On Linux, starting an agent that runs through an adapter no longer fails when the user's service manager went away since the
  node last checked it: the start is tried once more without its own memory scope.
- On Linux, a terminal agent whose own settings name another way to the user's service manager now starts without a memory scope of
  its own, instead of being restarted in one that cannot start.

### Machines and trust
- A machine's **Clean up workspaces** also lists the folders you chose for its agents and offers to clean their build output (`target`, `node_modules` and the folders the owner named) when you tick them; the folder and your files always stay.
- `agora node untrust` says which trust file cannot be read, in your language, when it refuses to rewrite one; before, it showed the node's English sentence with the whole path.
- When a machine cannot read its device revocations file, an action your device signs there (or a hub record) now says which file to fix and how, instead of "signature not valid" or "revoked".
- When a machine cannot read one of its trust files, answering a request, saving a project's plan limits or starting a flow now says which machine and which file, and how to fix it, instead of "did not go through".
- A name you gave an agent whose machine or agent id is long is no longer dropped when it is read back, and a long name on a request card no longer ends in half of a written-out hidden character.
- A typing grant signed under a repository's old name now shows on its new name after a move: the "You can type" chip and Extend follow the move, as the machine already does.
- A standby copy now stops promptly during shutdown or takeover even if the old hub accepts a connection and never replies.
- The hub now keeps job status for machines with a job runner. The first start after this update replays the event log to rebuild the checkpoint and can take longer on a large log.

## 0.3.88

### Before you update
- Your Agora's store is still at version 29, as in 0.3.87, 0.3.86, 0.3.85, 0.3.84, 0.3.83, 0.3.82, 0.3.81, 0.3.80, 0.3.79 and 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Windows confinement stays off by default; turning it on waits for a change that lets a confined Claude Code use its shell tool.

### The window: one pattern for every place
- The window's place for projects and their tasks is now called Projects (Projeler in Turkish; it was Board and Pano, and Pano also
  meant the clipboard). The live office is called Map, with 3D as a switch on it; "Fleet" is now "Overview". Old links and
  bookmarks (`#/board`, `#/needs`, `#/changes`, `#/usage`, `#/office`, `#/messages`) still open the right place. On a phone,
  a project's flow settings no longer open a blank page, and the status bar, Home and the Machines page now count machines
  and agents the same way.
- A project now opens as one place with tabs under its name: Overview, Tasks, Flow, Team, Workspaces, Changes, GitHub and Project settings
  (Genel bakış, Görevler, Akış, Ekip, Çalışma alanları, Değişiklikler, GitHub and Proje ayarları in Turkish). The Overview shows what needs you
  and what waits for Review first, then the project's agents, its tasks, its changes and the tokens it used. The list beside it starts with
  All projects, marks the projects that wait for you, and has chips All and Mine; the board's sort, grouping and filters are now chips
  above the columns, and "Add task" is in the project's head.
- Settings groups controls by what they affect. Find accounts, machine updates and project flows from search, and browse themes, plugins and activity without leaving Settings.
- Team chat follows the list pattern: All messages first, then Rooms and Direct, each on one line. To me, From me and Needs a reply are now chips above the messages, and they filter whatever is open. Show activity is a single switch. A post to the project channel is called "Everyone in <project>", never "#project". In a room, Reply says whom it goes to, with a way back to the room. Mark all read shows only while something is unread, and every empty view says what would be in it.
- Team chat shows each of an agent's messages once and in order when several arrive within the same millisecond. Before, a quick run of
  messages from one agent to one place could be drawn twice or out of order, and reading one of them marked the others read too.
- The right sidebar now holds only Needs you and Clipboard (Alt+Shift+1 and 2). Changes, Projects, Team chat and Usage have their own places in the icon bar, so Alt+Shift+3 to 6 no longer open sidebar tabs. The old frame keeps its six tabs for now.
- The pane menus and the command palette no longer offer Needs you, Projects, Team chat, Usage, Map or Overview as panes: each has its own place in the window. The theme editor is not offered as a pane either; it still opens from its command. A saved layout that still holds one of them shows where it went, with a button to open it.
- Back, Forward, a reload and a copied link now come back to the place you were in, and to the project, agent or room chosen there.
- The widget gallery shows the parts every place's list and detail will share: filter chips, an overview row, groups with their
  counts, a bar for the rows you chose, a detail header with one main action, section tabs that scroll instead of hiding a tab, and an
  "Applies to" line above settings.
- Undoing the removal of a project no agent runs in now brings it back under its own name in the left list, not under its id.
- A quiet project chosen in the Projects list now opens in the main area instead of another project.
- Screen readers now say each stage of a machine's restart and when an agent's machine goes away, and the keyboard's focus no longer
  drops out of the page when Accept several, the restart dialog or the preview line replaces the button it was on. The Mode and
  Model menus and a card's "Give to an agent" are now named by the words they show, so voice control finds them.
- Every agent card design now fits a 320 px phone screen and high-contrast (forced colours) mode: a vertical label such as "Needs you" or "Claude Code" is no longer cut, a card's state word no longer gives way to the name, and context bars show how full they are in high contrast.
- The sign-in page fits narrow phone screens in longer languages: its buttons wrap instead of pushing the card past the screen's edge.
- On a narrow phone, the keys under a terminal take two rows when one row does not fit, so Paste is no longer cut off at the edge of
  the screen. A task's number on a board card is a full finger wide on a touch screen. The Machines intro stays readable beside
  Update machines…, and the file browser no longer shows keyboard hints on a touch screen.

### Tasks and the board
- On a board with Review, a task can be claimed or given as soon as each task it depends on is done or its report waits in Review, so work that only needs the earlier task's changes no longer waits for your next review round. Its card says "Waits for a review". You still accept in order: a task's Accept says which task to accept first, and Choose several accepts a task and what it builds on together. If a report is returned, the tasks that depend on it wait again; an agent already working on one keeps it.
- Every task card shows its task's number (such as t-6641, as agents and messages name it), and so do its details; click the number to copy it. The project's filter finds a task by its number, with or without the "t-".
- A board card shows its task number beside Details, so long titles keep their full width.
- Typing a task's number (such as t-6641, or just 6641) in the command palette opens that task's details in Projects.
- A task's number written in Team chat, an agent's reply or a task's details is a link that opens that task in Projects.
- A task number in Team chat's mailbox now opens that task's details, as it does in the other readers.
- The command palette and task numbers written in text now find tasks on a machine's own board too, whose numbers are long.
- In a task's details, each task it depends on shows its title and number; click it to read that task's details.
- The terminal client's board can accept several reports at once, as the window does: Space chooses a card in Review, `*` chooses all of them, and `A` lists them and accepts them after you press `y`. Each report is accepted as it was when you chose it; one that changed since then is left for you to read.
- The terminal client's board shows each task's number at the end of its card and first in its details. Press `/` to filter the cards by number, title, label, parent's title, agent or machine: "6641", "T-6641" and "6641 parser" all find t-6641.

### Previews, web servers and links
- On macOS, Windows and Linux, the desktop app now shows a preview inside its own window, with the same size buttons and element selection as the web window, instead of sending you to your browser. An older app, or one that cannot open the preview, keeps opening the browser.
- A program an agent runs can offer a web address to you with `agora open-url ADDRESS` (a sign-in, for example), instead of opening it
  on the agent's machine where nobody sees it. The agent's pane says "<agent> wants to open <address>" with Open, which opens it on your
  computer, or Preview for the agent machine's own server. A machine's policy line `links.open_in = here` turns it off.
- Programs in an agent or a Shell can offer web links in your window. Set `links.open_in` to `here` in the machine's policy to keep
  its local browser, or to `auto` to use the window only when the machine has no graphical session.
- On Linux, when an agent or a terminal starts a local web server (`npm run dev`, for example), a card offers to preview it.
  Nothing opens until you press Open. Turn this off with `preview.notice_ports = off` in the machine's policy.
- On a Mac, a card now also offers to preview a local web server an agent or a terminal starts (`npm run dev`, for example), as on Linux; nothing opens until you press Open.
- On Windows, a card now also offers to preview a local web server an agent or a terminal starts (`npm run dev`, for example), as on Linux and macOS; nothing opens until you press Open.
- When a machine notices an agent's web server, the Preview pane says "claude-1 started a server on port 5173", and More ⋯ shows a dot until you have seen it.
  You can dismiss the card; a newer suggestion for that port shows again. If the agent also describes the app, its words stay on the same card.
- When a machine notices that an agent started a web server, the agent's pane says so in one line, with Preview to open the Preview pane.
- The dot on More ⋯ for a new preview suggestion follows each machine's own clock, so a machine whose clock runs ahead no longer hides another machine's later suggestion.
- The terminal client (`agora tui`) now says in its footer when an agent starts a web server ("claude · teal started a server on port 5173 (laptop). Open it from Preview in the window.").
- Over a slow connection between a machine and the hub, typing into an agent stays quick while a preview of its web page is loading.
  Before, a keystroke could wait behind up to a quarter of a megabyte of page data for every open preview connection (on a 10 Mbit/s
  link, a quarter of a second with one and a second and a half with six); now it waits behind at most 16 KiB. On Linux.

### Agents and the team
- The team's leader stands out wherever agents are shown: a crown on its avatar on Home's cards, a Leader chip with an accent crown
  whose word stays even on a narrow screen, and the first place in Home's groups and the Agents list. Each role has its own mark
  (a shield for a reviewer, a megaphone for communications), and Home's cards and the phone's agent screen now show the role too.
- A WrongStack agent wears WrongStack's own five-block mark instead of the letter W, and an Antigravity agent started over ACP shows its
  mark too.
- The terminal client (`agora tui`) writes each agent's team role after its name, in the agent list and its pane's title. The leader reads "★ Leader", the others their role's word. The team's running leader, with its helpers, comes first in its group.
- The Team tab and an agent's role chip say **Restarted** for a role whose agent runs again under a new run, instead of **Not running**; the member's **⋯** still offers **Give the role to its current run**.
- `agora agent resume` now also brings back an agent you stopped yourself, under the same name and in the same folder, for as long as the machine keeps it (14 days). Before, it said the agent was not interrupted. The window shows Resume in the pane of a stopped agent that can continue its conversation.
- A WrongStack agent resumed without a fresh confirmation of auto-approve now starts with it off (`--no-yolo`); a manifest option can name the arguments that turn it off (`off_args`).
- Claude Code can have accounts of its own on a machine: `agora node account add`, sign it in with `agora node account login`, and `agora node account use` makes its new agents start with it. Each account keeps its login and sessions in a folder of its own, its agents' usage, Chat view and Continue read from there, and your own login outside Agora is not touched.
- Codex can have accounts of its own on a machine, as Claude Code can: each account keeps its login, sessions and shared skills in a folder of its own, its agents' usage, Chat view and Continue read from there, and your own login outside Agora is not touched.
- The terminal client's start in a folder asks which account the agent starts with, as the window's start does, when the machine has accounts for that agent: this machine's choice first, then each account with whether it is signed in, then the tool's own sign-in.
- Claude Code's sign-in token (`CLAUDE_CODE_OAUTH_TOKEN`) now reaches it on a private pipe, as its API key already did, never in its environment. If you list both for it, it keeps getting the API key, as before (that is what Claude Code uses when it has both), and the sign-in token is no longer passed beside it; `agora doctor` says so.
- On Linux, a node killed while it starts a terminal agent no longer leaves that agent running unrecorded: the agent's program runs only once its process is written down. Terminal starts are also answered about 12 ms sooner, as that record is no longer synced to disk (it only has to outlive the node, not the machine).

### Flows
- Set up a flow offers six ready flows to start from, as cards with a small drawing of their steps: develop, test, review; develop and
  review; one developer whose tests decide; tests with a coverage bar; develop and review with a two-hour reminder to the leader; and one
  that gives blocked tasks to a developer again.
- A flow's part can name a project specialty: Set up a flow offers the project's specialists, the owner signs the flow pinned to the specialist's running agent, and the flow gives that part's work only to it, pausing when the assignment or its run changes until the owner sets it up again.
- A shared flow's check now stops on its machine when the flow no longer waits for it (paused, stopped, replaced, or its answer lost), instead of running to its end. Machines on an older version still run it to its end.

### Desktop app
- The desktop app's connect screen now wears the window's own look — the same design tokens, dark and light, and the same shipped font — and speaks the window's words from the app's translations. A saved Agora can be undone with Cancel, and when its usual local address is busy the screen says so (you'll be asked to sign in again) instead of jumping there unexplained.
- The desktop app's Help holds the manual and the release notes beside Open in Safe Mode on macOS; Windows carries the same three commands in the system menu and Linux in the title bar's menu.

### Faster and steadier
- The window starts a little sooner on a slow computer: it no longer reads and checks all 24 starter themes on every start, only the
  one you chose, and the rest when you open the theme chooser.
- The window starts a little sooner again on a slow computer: it reads each piece of its text when it first shows it, not all of
  them on every start.
- Opening or rearranging terminals while others print a lot no longer makes the window stall for a tenth of a second: each
  terminal now measures its common characters together as it opens, instead of one at a time while drawing.
- A terminal pane that reconnects after the window's connection dropped gets back what the program wrote meanwhile: it is rebuilt from the machine's history when that holds at least the pane's own lines, and otherwise the pane keeps its lines and offers **Load what was missed**; a pane that missed nothing just reconnects.

### Terminal client
- In the terminal client, the chat and terminal tabs of an agent whose machine is away wait for it, as the window does. They no longer say "Could not open" every few seconds or "This agent's terminal is opening". The chat's hint says the line waits for the machine, and Enter keeps what you typed. A tab says "Shown when <machine> is back" until its lines or screen arrive. Lines and a screen already shown stay, and both are read again by themselves once the machine is back.
- The terminal client says "Machine away" for an agent whose machine is not connected (it said "offline", and some of its views still showed the last state, such as "Needs you"), and never counts such an agent as waiting for you. A WrongStack agent's details name the provider it runs now, or the one it was started with, as the window does, instead of guessing from the model's name.

### Machines and confinement
- Windows confinement (still off by default): a confined agent's program folder or npm package is opened once and kept open to
  confined agents, so a large npm tool no longer costs seconds at every confined start and stop. `agora doctor` lists each kept folder,
  and `agora confinement forget-programs` closes them all again.
- On a Mac, `agora doctor` now names an agent keeper that is too old to start confined agents although its link version looks current, and says how to replace it.
- On a Mac, the restart and update dialogs no longer list a confined **terminal** agent as stopping once the machine's agent keeper has kept one: they count as kept, and only confined chat agents are listed as stopping.

## 0.3.87

- Your Agora's store is still at version 29, as in 0.3.86, 0.3.85, 0.3.84, 0.3.83, 0.3.82, 0.3.81, 0.3.80, 0.3.79 and 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- WrongStack 1.8.16 or newer runs in host mode: it reports its own state, takes its mail and is told of waiting messages through Agora's host protocol, so Agora no longer reads its screen or types into it. Its line in the window says which provider, model and effort it runs, also after you change them in its own screen, and you can start it with a provider, a model and an effort chosen in the start window (a resume keeps them). On Windows, such a host tool now reaches Agora at all: its reports and messages used to miss Agora's pipe.
- The board's Review column can accept several reports at once: **Choose several**, choose the cards or **Choose all**, then **Accept**. Each report is accepted as it was when you chose it; one that changed since then is left for you to read.
- An agent whose machine is away says so ("Machine away, last seen 5 minutes ago") instead of its last state, its chat no longer invites you to write above the waiting line, and its Conversation and Terminal tab say "Shown when <machine> is back" and fill in by themselves once it is.
- On Linux 6.7 or newer, the `worktree-offline` confinement level now works: a confined agent can make no TCP connection and listen on
  no TCP port, localhost included, so a local model must be reached through a unix socket. UDP is not refused. Older kernels still
  refuse the level, and `agora doctor` says which case your machine is.
- In Safari on a Mac with Full Keyboard Access off, Tab now reaches the "Agora was updated" notice's Close button from Reload, and Shift+Tab goes back.
- A Claude Code agent that the node resumed or restarted just before the node was stopped hard keeps the conversation it went on
  with. The node now writes that conversation's id down before the agent starts, so the next node follows it instead of refusing the
  agent's reports and resuming the earlier conversation.
- When a project's leader gives a task to an agent on a machine that asks for your OK before anyone types there, Needs you now says
  so, with **Allow typing** for that agent; the leader can then give the task again.
- A Linux machine's card says when its confined agents get no namespace of their own (they share its terminals and shared memory), why,
  and, for the owner, the one command to run as administrator to give it back.
- Small wording and display fixes on 0.3.86's new screens: a project row says "1 machine" (not "One machine") as it says "2 machines"; the Everyone room says "Keep for offline machines"; an agent card writes its context figures as 42,000 / 100,000; Accept several shows a changed report's reason in calm text, keeping red for a decision that failed.
- The manual comes with every release as a small website (`manual-<version>.zip` among the release's files, readable offline), and **Settings → About and updates** has a **Manual** row and the command palette **Open the manual**, both opening your version's release page.
- A theme chosen right after another device's choice arrives is no longer undone by the sync (it kept the other device's choice when both fell in the same moment).
- A machine whose updates your Agora keeps refusing (agora doctor: "could not keep update N") can start over: stop it, run
  `agora node reset-buffer`, and start it again. The waiting updates are set aside and kept, never deleted.
- Plan limits: a machine now tells when the default login of Claude Code or Codex changed, so a login that was swapped no longer
  counts for the old login's group; its readings wait as "not tied to one account" until you confirm the route again.
- `install.sh` no longer prints curl's `404` for a release address that has no release yet while another address answers; the error is shown only when no address does.
- On Linux and macOS, Agora no longer uses an agent keeper from before 0.3.45 (link version 1 or 2). Such a keeper and the agents it keeps
  go on running, and `agora doctor` and `agora status` name it and say to run `agora down --agents`, then `agora`.
- Four new agent card designs show current activity time, remaining context, session options and why messages are waiting. All eight new fields are available in the card editor.
- A running check on a board card shows invisible characters in its command as escapes, just like the flow preview.
- When you message everyone again within the once-a-minute or six-an-hour limit, the window's Everyone room, `agora hub broadcast` and the terminal client say when you can send again, instead of a general "too many changes".
- Installing Claude Code from the agent list gets 2.1.345.

## 0.3.86

- Your Agora's store is still at version 29, as in 0.3.85, 0.3.84, 0.3.83, 0.3.82, 0.3.81, 0.3.80, 0.3.79 and 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- The owner can message running agents across projects from Everyone in Team chat, the terminal’s Team chat panel or the command line. Filter by project, machine or agent kind. The window shows how many agents are reachable before sending and keeps a history of sent messages. A machine that is offline gets the message when it comes back, within the time you choose (an hour unless you pick another).
- Reading GitHub with a machine's own GitHub login works again for a repository Agora knows is about to move (Agora's own): 0.3.85
  asked GitHub for its new address, which does not exist yet, so Connect said "Something went wrong. Reference: github.read."
- A Claude Code agent that asks you a question with choices (one answer or several) shows as needing you again (Claude Code 2.1.351 changed the question's wording).
- Agent cards: choose a design in Settings under Appearance, from the command palette (search for "Agent card designs"), or from an agent's ⋯ menu with a preview before applying it to the agent, its project or its machine. Search designs by name, field or style, compare two with the same agent, pin favourites, and in the editor move whole lines and undo or redo edits for each design; new designs show run results, machine resources and overdue changes.
- The window's cards and groups are calmer: the top of an agent's pane is no longer a box in the pane, the Board's columns stand on the page as titled groups with their tasks as cards, Changes shows each agent's changes as one card with its files inside, Team chat's title wraps and an open message loses its extra lines and boxes, and the Office's camera caption has rounded corners again. With more contrast asked for, the frames come back.
- A tab in a narrow pane no longer cuts its agent's name while it still shows the agent's number: the number now really gives way first.
- On a phone the 3D Office keeps its buildings' tags apart: Time and Labels fold behind one **Time and labels** button, each choice is one field, and the opened legend takes the whole stage instead of sliding under the controls.
- An agent that was just started or brought back no longer shows in the window as unable to receive mail, or without its unread
  count, when the machine noted either before it recorded the agent's start.
- While an agent's machine is not connected (for example just after Agora restarts there), its prompt box says it waits for that machine and keeps what you type, instead of sending a prompt that cannot go through.
- An agent whose run ended by itself is brought back for a message addressed to it only, never for a Team chat or channel post.
- After "Restart Agora on this machine" or "Update everything" on the machine your Agora runs on, the window says that machine is back only once it has connected again, so a prompt sent then goes through; if it takes more than a minute, it says so calmly, and its agents keep running.
- In a narrow Team chat reading pane, Reply, Mark unread and Archive wrap onto a second line instead of running off the edge, and a thread's messages show their subject under the sender instead of a few letters. On a touch screen a machine's frame colours are larger and easier to tap.
- After Agora restarts on a machine, an agent's page no longer keeps saying "Could not read or change the helper permissions." until
  you open it again: it waits until that agent's machine is back and reads its helper permissions then.
- The login service names its Agora folder by the folder's real path, also when the folder is reached through a link: on Linux
  its unit file named the link in one place and the real path in another.
- On Linux, `agora doctor` no longer reports the root updater as still applying a version after its run was stopped (by its
  timeout or a restart): it says the run stopped and what brings the release in, `agora update --version` when nothing waits, or an
  administrator starting the updater again when the stopped run's submission still waits. An update that was interrupted while it
  was handing the release to the root updater no longer leaves its temporary folder behind: the next update removes it.
- On a phone, Settings and Machines have the same top bar as every other phone screen: a Back arrow and the screen's title, without the
  desktop window's page links.
- The right sidebar's Team chat shows up to 50 messages, not the last 5, with the box to write in at the top.
- The right sidebar's Projects tab no longer offers a project you removed from your list, and each project there has the same ⋯ menu
  as the left list (Pin, Colour, Remove from list).
- Saved projects, project colours, and usual agent choices follow a repository to its new address.
- In the Clipboard tab, Remove on an item from another device now takes it off all your devices, not only this window, and each
  item says which device it came from, also after a reload.
- A project with more than 500 cards on this machine's own board can be shared again: the oldest done cards are left out instead of the whole share being refused.
- `agora agent start KIND --option ID` starts an agent with a launch option its kind offers, for example
  `--option skip-permissions` so it acts without asking. The machine's `skip_permissions` setting still decides and refuses it
  where it is forbidden. `--prompt TEXT` gives the new agent its first instruction once it is ready.
- A shared project's flow now gives its agent the note of the step that led to the give, and a failing check's output, for every give, not only a reopened card; only words the project's owner signed are shown.
- Plugin lines at the bottom of the window show their icon and text again when several plugins add one: they now get the free room of the line, and the "Plugin" mark in each is only an icon, with its words in the tooltip.
- When a machine cannot read one of its device trust files, approving or removing a device there now says which machine and
  which file, that a device you removed may still be trusted there, and how to fix the file, instead of "Something went wrong".
- Closing a confirmation returns keyboard focus to its opener or a nearby control when the opener is disabled or gone.
- On a machine’s board, readers with limited access can still see flow steps and reopens. History hides notes tied to people or agents and the text of checkpoints and transfers.
- The Board shows a project's Tasks, Team, Flow and Workspaces as views under its title, with GitHub and Board settings in More, instead of rows at the bottom of the side list; GitHub and Board settings open in the window for the first time.
- On a narrow phone the Board's column tabs keep their names whole and the row scrolls, instead of squeezing the names into each other;
  choosing a column by key or tap brings its tab whole into view.
- The machine log now reports checkpoint references that Git packed and kept. The board manual explains how to check them.
- A line you wrote by hand in a machine's device revocations or owner devices file, or one that got damaged, is no longer lost
  the next time Agora rewrites that file: it is kept as it was (and still not used), and Agora's log says how many such lines it kept.
- When macOS supports it, stopping an agent's leftover jobs checks each process's identity at signal delivery.
- Flow setup shows **Status unavailable** for an offline machine and waits until all machine permissions are known before showing project-wide warnings.
- In the Agents list, plan limit warnings now appear on their own line below the details in every card design.
- Flow setup warnings name the permission to choose in Machines for the affected task or check.
- With a high-contrast (forced colours) theme, each agent's tool mark is drawn again on Home, in the agent list and on requests; it had disappeared into the background.
- The command palette shows each agent with its tool's mark, as the Agents list does, instead of a letter for most of them.
- On Home, an agent's name stays on one line in a narrow card: when its state does not fit beside it (often in Turkish), the state moves under the name instead.
- The Needs you card is calmer and shows what the agent wants in full: the request's change sits in the card's own body with a thin line instead of a second box, and a request that does not fit (often in Turkish, in the narrow right sidebar) continues on a second line with the time and the machine below it, instead of being cut.
- In Turkish, the clipboard tab is now called "Kopyalar", so it is no longer named like the Board ("Pano"), and an agent's effort is called "Efor" everywhere.
- Usage shows your plans as cards in the right sidebar and on the phone, as the Usage page does, and every machine's subscription logins show in all three; each machine's CPU, memory and disk are on the Machines page.
- A pane's tab in a narrow window no longer cuts the agent's name while still showing its number: the tabs measure again once the window's font has loaded.
- `agora update` no longer prints "could not be fetched whole" for a release address that has not published the release yet, when another address provides it. If no address provides the release, each one is still named; an address that serves files that do not check out is still named every time.
- Every card in the main area (Home's tiles and counts, the Board's tasks, Usage's plans, Settings' sections, Needs you, Changes and
  Machines) is now one tone, a step darker than the page, as the window's design has it; before, some were the page's own colour with
  only a line around them and others were darker. A theme that colours cards still decides their colour.
- On Linux, `agora update` hands a release to the machine's root updater only from the Agora folder its login services run, so a test or scratch run can no longer leave a refused release (and an `agora doctor` warning) behind.
- A flow's check allowance per hour now counts a project once, whichever spelling of its address asks (an old and a new address of a moved repository, or another letter case).
- A project whose address is written in another letter case, or with a trailing .git, now shows as one project everywhere in the window: lists, boards, colours, the office and the phone view.

## 0.3.85

- Your Agora's store is still at version 29, as in 0.3.84, 0.3.83, 0.3.82, 0.3.81, 0.3.80, 0.3.79 and 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- When this repository moves to its new address, `github.com/agorawing/agora`, clones made before and after the move stay one
  project. Its board, settings, notices, team grants, start grants and flows carry over, and a grant the owner signed before the
  move keeps working. The project's colour in the window may change once. If a machine's board holds the project under both
  addresses, `agora doctor` names it; nothing is merged or removed. Going back to an older version keeps your
  boards in a backup copy, `local-task-boards.json.before-0189` in the data folder.
- Agent cards: choose from 30 designs (and Classic) or build your own with a live preview of your own agents, a search over the available fields and values, up to six lines per card, line spacing and one emphasized field. Assign a design to an agent, to a project on every machine or on one machine, and to each agent state so the list switches designs by itself; the editor shows which design wins when several assignments match, and compares drafts before saving. Export one design or back up your whole collection, and import designs as new drafts. Saving in a second tab keeps the first tab's changes, and the editor warns about conflicting changes or storage errors; on phones the gallery scrolls apart from the save button. The agent's ⋯ menu also assigns team roles and can load a session title when the layout has one (ADR-0024, ADR-0154, ADR-0155).
- The Agents list is calmer: a group (a project, a machine, a kind of agent) is no longer a box with a coloured band. Its name is in
  bold with a thin line under it, and there is more space between groups. With more contrast asked for, the boxes come back. When every
  project is shown, the project button is just its folder icon, so the filter beside it has room to type.
- The terminal diff summary shows the right file name for a folder whose name contains " b/".
- A project's GitHub actions, drafts and saved connection, and its folder, notices, team and review board in the terminal view, now match when its address differs only in letter case or a trailing .git.
- The icon bar shows the current place's name whole in Turkish too: "Değişiklikler" and "Ekip sohbeti" are no longer cut with "…"
  when you are on them.
- The Usage page matches Home: the plans sit under a "Plans" heading with their count, each plan card uses the same colours as Home's
  cards (and a theme's card colours), and a reset or "Observed" time no longer breaks in the middle of its words.
- A check that a Flow runs on a shared project now stops when its agent is restarted, and ends with the Agora service when that is stopped or killed, together with everything it started, instead of finishing in the background.
- Live Office keeps the new theme's lighting when you switch themes during a change of time of day.
- Closing the signing step of a flow with Escape or Cancel puts the keyboard back on Start flow.
- Flow shows the same machine permissions as Machines and marks offline machines as having an unavailable status.

## 0.3.84

- Your Agora's store is still at version 29, as in 0.3.83, 0.3.82, 0.3.81, 0.3.80, 0.3.79 and 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Agora can now look for new versions at more than one address, and the old address keeps working. `agora update`, Agora's own check for new versions and `agora hub releases add` ask each address, take the newest release whose signature checks out, and name any address they passed by and why. Nothing else changes except that `agora doctor` shows which address is used (and warns about a plain `http://` one); you can name your own with `AGORA_RELEASE_URL` or a one-line `release-url` file in the data folder. `agora update --check` announces a release only when its release list checks out.
- A Claude Code agent resumed after a restart or an update now goes on under a session id Agora chose and keeps, so the next restart
  continues its newest turns instead of the conversation as it was one restart earlier. An agent restarted before anyone spoke to it
  again continues the conversation it came from, never an empty one (ADR-0118).
- The window has a calmer frame: the top bar, the left bar and the status bar share the darkest tone without lines, the panes inside
  are a step lighter, and cards on a page sit back in the frame's tone. With more contrast asked for, the lines come back.
- The install scripts ask both release addresses and install the newest release whose signature checks out; `--base-url` (Windows: `-BaseUrl`) or `AGORA_BASE_URL` limits them to one https address. Every signature check stays.
- A project's counts in the Agents list fit again after the window's font loads: they no longer stay folded with room to spare, or
  spill past the end of the row, when the list first drew in a fallback font.
- On a very narrow screen or at a large zoom, a plan's limit no longer covers the name of its window ("Seven days") in Usage: it moves
  under the name.
- Every filter and search box in the window now looks and behaves the same: the search icon inside the box, one height and one text
  size, from the agent list to the Board, Team chat, Changes, files and Settings. Page titles share one look too.
- In a new folder, a Claude Code agent waiting at its "trust this folder" question shows as needing you again (Claude Code 2.1.351 changed the question's wording).
- Going to another place, its highlight in the left bar slides there from the place you left, and the right sidebar's chosen tab does
  the same; nothing moves when the system or the Motion setting asks for less motion (ADR-0024).
- On Windows, the installer now suggests another folder if the chosen one cannot be used. If the desktop download is not yet available, the default install continues with the command-line program alone.
- On Home each agent's picture sits in a ring that shows its state (a turning arc while it works, a notched ring when it needs you,
  a whole ring when it finished), so the state reads at a glance even before the word beside it (ADR-0024).
- Section labels are written in sentence case instead of capitals (Team chat folders, a project's quota panel), and Home's title is
  the same size as every other page's (ADR-0024).
- Home shows its agents under three headings, Working, Finished or failed, and Stopped or idle, so what is running stands apart from
  what ended (ADR-0024).
- On Home the right sidebar starts folded to its narrow rail when it has nothing beyond the request Home already shows; opening it
  there is remembered as before (ADR-0024).
- Calmer colours in the Dark and Light themes: the greys lean slightly toward the accent and the lines between areas are fainter, with
  the same contrast for text (ADR-0024).
- Buttons and choices answer the touch: a button gives slightly under the pointer and springs back, a segmented choice slides to the new
  option, a switch's knob springs across, a changed count settles in, and an agent's ring fills once when it finishes. Reduce motion
  and the Motion setting turn all of it off. Quiet states (working, finished, idle) show as their coloured word without a filled
  background, so Needs you and Failed stand out (ADR-0024).
- The window now ships its own UI font (Inter), so text looks the same on Linux, Windows and macOS instead of falling back to each
  system's font, Turkish and other Latin Extended letters included (ADR-0024).

## 0.3.83

- Your Agora's store is still at version 29, as in 0.3.82, 0.3.81, 0.3.80, 0.3.79 and 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Agents confined to their folder now keep running when Agora restarts or updates: on Linux all of them, on macOS those in a terminal (a confined chat agent there still stops and comes back as your Resume setting says). Windows is unchanged. The update that brings this still ends confined agents that are running at that moment; they come back as your Resume setting says. To go back, add `sandbox.hold = off` to the machine's policy and restart Agora (ADR-0160 Amendment A).
- The same Claude, Codex or Antigravity login on several machines now shows its plan limits once in Usage, in the side panel and on the phone, not once per machine: machines that report the same limits fold into one card that names them and shows each machine's own reading on request. "These are one account" keeps a card folded, and "Not the same account" keeps two machines apart; both follow you to your other devices (ADR-0156 Amendment A).
- Download a conversation or an earlier saved session as Markdown from its history. Long conversations include the latest 4,000 entries or 4 MiB of text, whichever comes first (ADR-0089 B).
- Check now no longer says "No newer version was found." when it started no check: it says nothing newer is known yet and that new versions are looked for at most every 10 minutes.
- The frame colour you choose for a machine or a project now follows you to your other devices. It shows there the next time that window comes back into view, and it is part of "Keep my themes the same on my devices": turn that off and colours stay in this window (ADR-0113).
- `agora update` now says in plain words why a release was refused (a different version, a different kind of release, nothing for this computer), and no longer quotes an empty answer when a download is not an Agora program.
- The warning count, the status bar and the phone's plan fact now count the same Claude, Codex or Antigravity login on several machines once, as the Usage page does (ADR-0156 Amendment A).
- The terminal client's Usage panel now shows the same Claude, Codex or Antigravity login on several machines once, as the Usage page of the window does: machines whose plan limits agree are one entry that names them (ADR-0156 Amendment A).
- Open the sign-in page on another device by scanning the QR code in Settings → Devices and trust (ADR-0067).
- A plugin that sends the window something it cannot read is now stopped with a message that says so, not "too many messages". Changing what an added plugin may see is titled "What it may see and do", not "Add". A refused plugin file with a leading dot is named correctly, and `agora hub plugin add` with a folder says it takes one package file.
- Activity and conversation notices explain missing or unfamiliar errors in the window language. Open Details to see the original code.
- Clipboard times and compact token counts follow the window language. English counts now use singular forms for one character, token, task, file, step and check.
- Turkish instructions, alerts and questions use a consistent polite tone. Task suggestions now say which agent has the task and where it can run.
- The terminal input name for screen readers and the examples for environment variables and headers follow the window language.
- File sizes, machine storage and short durations now use the decimal separator of the window language.
- Dates and times in chat, history, file views, previews and activity records now follow the language selected in the window.
- An agent whose tool started its Agora mesh tools while Agora was restarting or updating no longer loses them: the tools wait up
  to 20 seconds for Agora to come back instead of failing at once (`agora mesh stdio`, ADR-0075).
- High-contrast navigation marks the current page with a line. On very narrow screens the phone tabs wrap so every tab stays reachable.
- Two machines with the same name can now be told apart where you choose one: the list of agents in "Hand on at checkpoint…" and the machines in the board settings show the machine's id after its name, as the "Give to an agent" window already did.
- Saved layouts now show long names in full and keep the action buttons in view.
- `agora doctor` now says when the program that keeps your agents running is older than the installed Agora, and how to replace it, instead of telling you to act "before updating".
- `agora doctor` no longer opens an "all fine" line with "No credential found": where agents are not confined it now says no separate credential is stored and the agent uses its own login.
- `agora doctor` now tells you to restart the local service with `agora down`, then `agora` (or its login service), not `agora node run`, which would start a second one beside it.
- The install script now says in plain words when the folder it was given cannot be written to, and installs nothing, instead of ending with a bare message from mkdir or cp.
- Long names in keyboard shortcut import errors now wrap so you can read the message without scrolling sideways.
- In the terminal client, x (stop) and d (remove) now ask first, as the window does, and the "q quit" hint is kept on narrow screens.
- Search and Keyboard settings now wrap long command names so you can read the entire command beside its shortcut.
- A command typed wrongly now shows the usage of that command only, and `agora COMMAND --help` shows it too, instead of the list of every command.

## 0.3.82

- Your Agora's store is still at version 29, as in 0.3.81, 0.3.80, 0.3.79 and 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- Live Office is easier to see in Evening and Night, including when Local time selects them. Screens cast a cool glow on desks, and lamps light the workspaces and paths.
- On a phone, open Team from the project board and tap the project name to return to its tasks (ADR-0155).
- A button that runs a slow action no longer stays busy for ever, and a late answer no longer lands on the wrong thing, when the connection drops and returns or the project, machine or item it acts on changes meanwhile (ADR-0024).
- Long project names wrap on the board, and long folder paths no longer push the Forget button out of view in Start and Add project.
- The terminal client no longer offers "N add task" on a project that only one machine runs, where adding the task could only fail.
- On phones, long commands, theme colour labels and agent names wrap so you can read them in full.
- On phones, both theme menus fit on screen and short buttons in Start, Settings and chat are easier to tap.
- Opening Team in a new project no longer shows a role update error before the first role is assigned.
- Agent counts are easier to read in the selected group in both light and dark themes (ADR-0102).
- Closing the Start window with Escape returns keyboard focus to the control that opened it (ADR-0024).
- The desktop connection button and error messages are easier to read in dark mode (ADR-0102).

## 0.3.81

- Your Agora's store is still at version 29, as in 0.3.80, 0.3.79 and 0.3.78: going back to 0.3.78 or newer needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- Agents that ran without asking come back that way after a restart or a machine restart when this machine's policy allows it (0.3.80 did this for agents with a saved conversation; 0.3.81 adds Start again for agents without one). `resume.restore_permissions = false` in the node policy turns it off.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- When you press Start again for Antigravity or another terminal agent with no saved conversation, it can keep the permission mode you chose if this machine allows it.
- A button in a dialog (confirm, save, disconnect, start, update and similar) no longer runs its action twice when it is clicked twice quickly, and a slow answer that arrives after the dialog has moved on is ignored.
- Addresses with port 0 or a malformed host part are refused wherever you enter a remote address, a passkey sign-in works when your Agora is reached by an IPv6 address or a host name typed in capitals, and the terminal client recognises a package runner given by path or as a `.bat` file.
- An adapter package that lists the same file twice (or two names that differ only in capitals), or has a "." part inside a path, is now refused when it is unpacked.

## 0.3.80

- Your Agora's store is still at version 29, as in 0.3.79 and 0.3.78: going back to 0.3.79 or 0.3.78 needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- Linux machines with the root updater: the one-time setup can be done now (`agora update` on the machine, then the steps in the install guide).
- The install scripts now add the desktop app; `agora update` still leaves it as it was: update it from the installer beside this release, or with `install.sh --desktop` / `install.ps1 -Desktop`.
- The install scripts now install the desktop app by default where the release has one (Linux x86_64 AppImage, Apple-silicon macOS,
  Windows). It is checked as before and never installed as root, and a Linux machine with no graphical session leaves it out with one
  line. `--no-desktop` / `-NoDesktop` installs the program alone (ADR-0048 Amendment H).
- The desktop app can fetch your Agora's certificate from its address, a name or an IP address, and shows its fingerprint for you to
  compare before it connects.
- **Board** columns now stay at least 280 px wide and scroll sideways when the window is too narrow; a narrow board still shows one
  column at a time.
- Agents that ran without asking come back that way after a restart when this machine allows it. The window explains when a saved mode cannot be restored.
- The desktop connection form keeps every fingerprint byte together when it wraps, including in narrow windows.
- After a terminal reconnects, a line in its history marks where output may be missing. Full-screen tools show a brief notice instead.
- The Changes panel keeps the folder name in view when several agents share a folder.
- Terminals no longer show a second scrollbar along their right edge; scrolling back through earlier output works as before.
- `agora hub ca` prints your Agora's certificate so you can copy it to the computer that runs the desktop app (`agora hub ca path` says where the file is), and the guides now say this up front.

## 0.3.79

- The hub's store is still at version 29, as in 0.3.78: going back to 0.3.78 needs no backup, and going back to 0.3.77 or older still needs the backup taken before the 0.3.78 update (an older hub refuses a newer store).
- Linux machines with the root updater: the one-time setup needs this release (`agora update` on the machine, then the steps in the install guide).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- Added one-time setup and a read-only release check for the signed Linux root updater.
- `agora status` now says when the local service still runs a different version than the installed program, so you can tell whether an update took effect.
- The Terminal and Conversation buttons on phones now meet the 44 px touch target.
  The terminal key bar also fits on a 360 px phone in the Large text theme.
- **Board** now tells you when a shared board’s saved copy could not be read. The owner can start recovery above the task columns.
- A refused sign-in code and the messages about an offline machine now say what to do next.
- `agora update` no longer tells you to reinstall the desktop app when your Linux AppImage, kept under the release's own name `agora-desktop-linux-x86_64.AppImage`, is already that release: it checks the file against the release's signed installers' manifest and only reads it (ADR-0019 Amendment B).
- A coding agent whose program file name is longer than 31 bytes is now recognized on macOS, so its state shows in a plain terminal and its screen rules apply (macOS cuts the name it reports at 31 bytes; Linux was fixed the same way at 15).
- **Reach from anywhere** now describes the Tailscale controls when available and aligns the HTTPS note and error message with the other settings.
- Queue signed Linux updates for the configured root updater and report its progress in `agora doctor`.
- `agora --help` now lists every command and option, including `agora --listen`, `agora remote proxy` and `agora node github post-commit`, and a test keeps the page from falling behind again.
- The Start dialog keeps the machine picker open when the working folder field scrolls as it loses focus.

## 0.3.78

- Update the hub first, then the machines: the hub serves the window, and Tailscale from the window, the terminal link panels and the board notice need both sides on 0.3.78.
- The hub's store moves to version 29 on its first start (a plugin grant gains the package it was reviewed against): going back to 0.3.77 needs the backup taken before the update, because an older hub refuses a newer store.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- The "Reach from anywhere" card in Settings can turn Tailscale access on or off from the window, on the machine that runs your Agora. A trusted device signs each change, the machine checks it again itself, and a machine's own setting `remote.from_window = off` turns the button away. Every refusal (no screen password, Tailscale missing or signed out, a port in use) comes back in words, and nothing changes (ADR-0067 Amendment A3).
- Plugins installed on the hub can open a panel from matching terminal text after
  you review and allow their link patterns. Changed declarations ask for review again.
- A member, a viewer or a scoped owner now sees, at the top of a project's Tasks tab, that the board's saved copy could not be read and that the owner can recover it (ADR-0039 Amendment F).
- Machine health now lists online machines without readings under **No figures yet** and waits for readings from all online machines before saying they are all fine.
- Themes can now name a second icon set, `rounded` (Tabler's outline icons), in the editor's Icons row; it loads only when a theme uses it, and `lines` stays the default (ADR-0113).
- Antigravity chat agents now show plan limits too, from the same `agy usage --json` as its terminal, asked once for both (ADR-0091 Amendment B).
- On Windows, Agora now follows Claude Code's `/clear` and `/resume` in a terminal, after checking that the report comes from the session hook it installed for that terminal.
- A member, a viewer or a scoped owner can now find out whether a project's shared board could not be read; the answer says only that, never its contents (ADR-0039 Amendment F).
- A machine's page now says which versions an agent's last update went from and to, next to when it happened (ADR-0166).
- Text from agents and terminals is cleaned more strictly: an interrupted escape sequence no longer swallows the text after it, and a second escape character starts a new sequence instead of leaking its parameters.
- The window handles edge cases more safely: hidden characters stay out of theme and plugin names, tiny or huge layout ratios fall back to equal panes, a port forward with no end time stays listed, a team member without a running agent still shows its task and files, and a theme that a newer window wrote is no longer written back over a local edit.

## 0.3.77

- Update the hub first, then the machines: the hub serves the window, and the browser trust card, the hub's checkpoint and the terminal link panels need both sides on 0.3.77.
- The first restart of the hub on this version replays its whole log as before and writes its private copy of the state when it stops cleanly (and about every hour or 50,000 events); the restart after that starts from it. The copies sit beside the database as `*.replay.*` files; an older hub ignores them.
- The hub's store stays at version 28: going back to 0.3.76 needs no backup.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- **Allow and trust in one press**: when a new browser asks the owner to sign it in, its card now shows the browser's fingerprint and, in a window whose device your machines trust, offers "Also trust it on my machines" (unticked until you have compared the fingerprints): ticking it lets the browser in and signs the trust for your machines in one press. The waiting browser shows the same fingerprint, so you can compare both before you approve; leaving the box unticked allows the sign-in alone (ADR-0067 Amendment A5.2).
- The hub keeps a private copy of its state beside its database and starts from it, so a restart of a hub with a long history takes a fraction of a second instead of most of one; if the copy is missing or does not fit, it reads the whole history as before. (ADR-0135)
- A task handed to an agent on another machine now stays assigned when the handoff wakes the agent (ADR-0167).
- `agora doctor` now warns when the disk that holds your local service's data folder (or this machine's Agora server folder) has under 10% or under 5 GB free, and says which folder and how much is left (t-8085).
- Plugins loaded in the window can turn matching text in desktop terminals into links to their own panels (ADR-0114, t-6676).
- When the local service or the Agora server cannot start because its folder has no space left, is on a read-only disk, or is closed to your user, the message now names the folder and what to do (English and Turkish), instead of only the system's error number (t-8007).
- On a Mac, stopping a held agent that ignores `agora down` now ends the programs it started in groups of their own too (job control), as on Linux (t-7829).
- The card that asks to trust a new browser now starts with "Also trust it on my machines" unticked, shows its number in one format on both screens, asks about the number and the fingerprint together, and the Reach card no longer shows stray backticks.
- Machine page, agent versions: it no longer lists the public registry's agents that are not installed, nor an agent with nothing to show, and says in plain words what it has not recorded ("No check recorded", "No version check for this agent", "No update recorded") (t-6651).

## 0.3.76

- Update the hub first, then the machines: the hub serves the window, and signing in by approval, the machine page's agent versions and the dispatch-failure reasons need both sides on 0.3.76.
- The reminder for terminal agents that end a turn without progress is off until the machine's policy file names the agents (`mesh.stop_progress = agent-1, agent-3`, read when the node starts).
- The hub's store stays at version 28: going back to 0.3.75 needs no backup.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- **Sign in by asking the owner**: the sign-in screen has "Ask the owner to approve this browser": it shows a number, the owner compares it on a card in a window they are already signed in to and approves, and this browser is signed in without typing a code (ADR-0067 Amendment A, A5.1). The code still works beside it.
- **Reach from anywhere**: the owner's Settings shows, read only, how Agora can be reached from outside the machine: the screen password, the address it listens on, Tailscale and the address Agora set up, Funnel and foreign rules as warnings, and public names (ADR-0067).
- In an interactive Claude Code terminal, Resume follows the conversation you choose with /resume or start with /clear.
- Shared task history now shows why an assignment returned to open, including a change of leader before delivery, in the window and terminal client (t-6712).
- The machine page shows installed agent versions and the last recorded check and update.
- Codex terminals skip the startup update prompt. You can update Codex from the machine’s Agents page.
- Flow setup and signing confirmation now show the right policy warning when two machines have the same name (ADR-0169).
- You can turn on a reminder for selected terminal agents to record progress or release a claimed task before ending a turn. It is off by default (t-7218).
- **Signing in by approval (hub side)**: a browser at any of the hub's names can ask to sign in, and the owner's window gets a card with a number to compare; the session goes to that browser once, only after the owner approves (ADR-0067 Amendment A, A5.1; the window's own screen follows).
- Plugin packages can declare terminal link patterns for their own panels. The package checks and install screen show the patterns before they are granted.
- The doctor names agents whose most recent attempt to deliver a waiting message found text already in their input box.
- The node log now says when unread messages could not wake an idle terminal agent because its input box already held text.
- The web app loads about 18 kB less (gzip): it no longer carries the protobuf writers of messages it only reads (t-7222).
- `agora doctor` no longer lists a terminal agent as held at the wake budget after a later wake of it got through (ADR-0167).
- **Reach from anywhere**: the owner's Settings shows a QR code of the address the window is open at, so a phone can open it; the address only, never a code or token, and none at `localhost` (ADR-0067).
- The shared `agora-mesh` skill tells agents that a reply is not progress: they continue the task they hold, end a turn with a commit or a note on the task, and give back a task they do not work on.
- A message to a shared web tool (a URL server with a secret header) that is longer than 4 MiB, or not valid text, no longer ends the tool or reaches the server in two pieces: the bridge skips that line and reads the next.
- **Window at a way in**: a window opened at a tailnet or tunnel name no longer puts that name in the "Add a machine" command (it shows the address to fill in and says why), and a preview says in words that it opens only at Agora's own address and port (ADR-0067).
- **Terminal client**: the owner can stop a flow from the board: `x` stops the flow's run of the selected card and `X` stops the whole flow, each after a confirmation (ADR-0169).
- A permission request from an ACP agent with a very long tool title or option name no longer gets lost: the title and the "always allow" label are cut, and an "always allow" option whose id is too long is not offered (you can still allow once).
- Machine Flow permissions put the local desktop control first and name the machine where terminal commands must run.

## 0.3.75

- Update the hub first, then the machines: the hub serves the window, and the specialist, Conversation and update-check features need both sides on 0.3.75.
- The board's Done column has Archive all Done…, so a board stuck at its 1,000-task limit can be cleared in one go by its owner.
- A flow's own parked card is no longer taken again once the hub runs this version (restart the hub after updating it).
- The hub's store stays at version 28: going back to 0.3.74 needs no backup.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- The Done column has Archive all Done… for the owner of a shared board: one confirmation, then every Done task goes to the archive one after another with progress, stopping at the first refusal (t-7127).
- A flow that takes from Blocked no longer takes again a card it parked itself; it waits until a person returns the card (t-7128).
- Project owners can create specialist roles with a badge and instructions in Team and assign them to running agents with a matching base role. Team and Flow can reuse the brief at launch. Flow lists current specialties beside agent names (ADR-0185).
- A narrow pane's head card hides the agent's name sooner (under 20 rem, not 17) and closes up its buttons under 14 rem, so the new Conversation button no longer leaves a sliver of the name or squeezes the grip.
- See why direct messages are waiting beside an agent’s unread count. The agent menu lets you choose a project leader when one is missing.
- A handoff no longer moves a task whose dependencies are unfinished, so the receiver cannot be given work the sender could not claim.
- A folder with more than 2000 uncommitted files now keeps its held-work count when one of those files is committed, so the leader is told the right number (ADR-0173).
- A fresh edit after a folder's held-work backlog falls below the cap no longer inherits the old backlog's age and is not reported as held for hours it has not been changed.
- Agents can request their current specialist instructions through `team_role` with `include_specialist` enabled. The brief is available only to the assigned run (ADR-0185).
- Flow setup lets owners select a running agent by specialty badge and read its brief before starting the flow.
- When a member starts an agent from an untrusted browser, the window explains how to share the browser's fingerprint with the machine owner.
- Agents can see when a teammate is busy or waiting for a pause in typing before a message can wake them.
- Recheck the project leader’s unread message before waking a terminal agent after its first turn. Skip the wake if a hook already handled that message.
- A hub that has stepped down for a takeover, or whose automatic-takeover lease has lapsed, no longer enrolls new machines or starts a pairing: the attempt is answered that the hub moved, and the enrollment code stays unused.
- Open Conversation for a running terminal agent even when its tool has no structured transcript. Search and refresh saved terminal lines, then return to the live terminal (ADR-0186).
- Show whether a checked agent is current or has a newer version available when its updater reports one. In Update all agents, you can limit the batch to confirmed updates.
- Search loaded questions and replies, scrub through them, expand the editor and check context and plan usage in Conversation. Returning from Terminal restores an unsent personal draft within the same connection (ADR-0168).
- Choose a specialist brief and edit its instructions when starting a role from Team or Set up a flow. Role badges show icons even in narrow panes (ADR-0155).
- Recover a new Claude Code agent that crashes before its first input. A saved conversation still requires a successful resume.
- Flow setup identifies machines that can receive work and need check permission even when another agent in the same role can run checks.
- Long-running terminal apps keep clicks, dragging and scrolling after a clean node restart even when their output or window resizes exceed the recording limit (ADR-0183).

## 0.3.74

- Update the hub first, then the machines: the hub serves the window and the new system-prompt and restart commands need both sides on 0.3.74.
- A hub that refused the shared board after the 0.3.73 restart (every board action answered "unavailable") starts it whole again on this version: nothing was lost.
- The hub's store stays at version 28: going back to 0.3.73 needs no backup.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- A hub restart no longer leaves the shared board unavailable after a flow gave a card back: a board holding a card the flow itself released is restored whole (the cards were never lost).
- Start a closed terminal agent again from its page or row on supported machines. Confirm the saved choices and continue the recorded conversation or start a new one with the same agent id (#1290).
- Save, review and sign system prompts for one project or all projects under Shared settings. Sharing alone gives no agent the prompt or extra permissions (#1288).
- Flow setup and signing review show permission problems for all affected parts together, with shortcuts to manage their machines during setup.
- Clear pending system prompt choices after failed starts and remove unused saved revisions when the machine service restarts. Saved conversations keep their referenced versions.
- Inspect a saved system prompt in agent details and compare it with a newer library version before explicitly starting a new conversation. A role preset can suggest a chosen version in this browser without selecting it automatically.
- Flow setup points to the machine and check steps affected by a missing permission, even when a flow reassigns the task or loops.
- Use the lock beside the project list filter to keep projects in name order and agents in start order (#1283).
- When a machine resumes a Claude Code or Codex conversation, it restores the saved model and effort if still supported. Permission choices still need confirmation (#1284).
- If the machine cannot find a saved Claude Code conversation, Resume reports it missing and leaves the choice of starting over to you (#1285).
- Project owners can choose, change or remove a leader from the agent menu after confirmation (#1286).
- Agents can ask whether a direct message is likely to wake a teammate on this machine. The answer considers who sent it and whether the recipient has started a turn (#1286).
- A leader can wake an idle agent started with Continue one before its first turn, after the usual quiet time. The machine also logs when a first turn or a missing leader prevents a wake (#1286).
- After a clean machine service restart, a held terminal can keep its screen and mouse scrolling when the recording fits in memory and both processes support the handoff (#1287).
- Settings recognises agents you installed yourself and explains which copy new agents will use before you install another (#1292).
- When an update waits for the server to reconnect, you can check the connection in another tab without interrupting the update (#1293).
- A hub restart keeps its valid server certificate when its names and authority still match, so a browser can reconnect during an update (#1293).
- On a machine’s page, use Read versions to see the versions reported by its installed programs without starting any updates (#1294).
- Each agent update row shows the last version reported in this window when available and says when checks are unsupported (#1294).
- WrongStack 1.8.7 and later show as idle again when the input box says “Ready”. The Send button returns when a turn ends (#1296).
- Show check support and completed checks beside versions in Update all agents. A check only counts for the same machine and version.
- Choose a shared system prompt when starting Claude Code, preview the instructions or edit a private copy for that agent. Resuming keeps the saved revision.
- Read the version of a personal agent installation and see a warning before switching to an older offered copy.
- An agent’s conversation and the machine diagnostic now flag a rejected conversation change without showing the unverified session id (#1285).

## 0.3.73

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.72 keeps working with it.
- The hub's store stays at version 28: going back to 0.3.72 needs no backup.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- The flow set-up window takes only To do cards labelled "flow" by default, shows the label as an editable "Which cards" field, warns when a step would take any card, and starts with 3 tasks.
- A closed agent's conversation can be continued from the Agents list again: an agent that has ended no longer counts as holding it, so "Continue" starts it instead of saying it is open in Agora.
- On Windows a flow's check now finds its tools: `cargo`, `rustup`, the MSVC linker and `.cmd` shims work in a check, which got an environment without the user's, temporary and program folders before (ADR-0169).
- Open the affected machine’s permission directly from a warning in flow setup.
- Open a machine's flow permission from inside flow setup while keeping the current draft.
- Change flow permission for this machine from the desktop app with local confirmation, or run `agora node flow` on any machine's terminal.
- Codex agents with queued follow-up questions (`Queued follow-up inputs` / `? N questions` / `to answer`) now read as needing you instead of idle or working.
- Manage opens a single machine with visible settings, permissions and maintenance actions. The Flow page links to each machine's permission and shows how to set it locally.
- The flow set-up window now says, beside a part, when its agent acts without asking and giving tasks to it will be refused.
- If WebKit cannot read the saved device key, the browser stops waiting for it and leaves the key in place for the next visit (ADR-0061).
- A policy line changed on a machine (such as `flow`) reaches the hub within a minute, without restarting the node; the node's link briefly drops and returns.
- The terminal client's board names the flow in force under its title, with its state and what it has used of its budget (tasks taken, checks this hour) where it was told. (ADR-0169)
- In the project-first view, an agent's pane shows which project it belongs to by colour: its head card is softly tinted in the project's colour, the one on its
  folder in the Agents list, so a command goes to the right project. The default view stays unchanged. The background stays plain when contrast is too low.
- The terminal client shows a card's flow run in its details: the flow's name and state, the step, how many times it went back, and the last note. (ADR-0169)
- Start an agent is easier to read and to use. It has three numbered panels: where the agent works, which agent, and its settings. Folders are in a real explorer with its path, the keyboard and a new folder; agents that are not installed have a tab of their own and cannot be chosen by mistake; agents can be searched and pinned; earlier conversations have room to be read; and a line beside Start says what will start, with "Skips permissions" in red first. Skipping permissions is confirmed in a dialog, every time. On a phone the window fills the screen and shows one step at a time, says on each closed step what is chosen, keeps the button that goes on in view, and fits above the keyboard.
- On a phone the page no longer stretches and springs back when a finger slides on the top or the bottom bar, the screen no longer zooms in when a field is tapped, and an agent can be started from the Agents page.
- The row under an agent's name separates its branch, its marks and its changed files with thin lines.
- A Windows terminal's end is now seen at once even when another program started at the same moment holds a copy of its pipe: the last lines are read first, then the terminal ends, and the folder permissions of a confined agent are given back when the agent ends, not a quarter of a second later.

## 0.3.72

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.71 keeps working with it.
- The hub's store stays at version 28: going back to 0.3.71 needs no backup. One exception: while a flow run is active, a machine on 0.3.71 sets its board aside (nothing is lost) until it is on 0.3.72 again.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- Starting a flow now asks you to confirm first: the window shows the flow's name, who does each part, every check's exact command with its folder, time limit, variables and pass rule, what the flow may do on its own, the limits as numbers and when it ends, and which machines take part, and only a second click signs it. Tasks can be limited to 1 or 3, and a warning appears when no machine takes part.
- When a flow goes back to a give on a board without Review, it can give the same card again after the agent reports, if that run gave the card. Cards in Review wait for a person’s decision.
- When you accept or return work in Review, your decision also settles the linked review report the flow created for that work.
- The Turkish terminal client uses a consistent polite form of address in its shortcuts, prompts, and messages.
- The flow start confirmation says "Replaces" once, shows each part's role without repeating it, lists every signed note and message (forward ones too), shows the Take step's column, label and live match count, checks the machine of the bound agents for the policy warning, and counts only To do cards.
- A hub takeover record carries a single CA certificate. The hub retries reading its step-down record after a temporary settings read error (ADR-0086).
- The flow set-up window shows the live number of To do cards each take step would pick, counts a role's running agents instead of only the first, shows the flow's name, how long the flow it replaces still has to run, keeps the repeat labels from overlapping, and hints when more steps are below.
- When a second computer connects to a machine's holder while an earlier one's link has dropped but its program still runs, the holder now keeps waiting for both to end before it reads the terminals itself, so two programs never read one terminal.
- A sandboxed agent's folder grant spelled with `..` that climbs out of a closed folder through a link (such as `data/../../shared/link`) is now refused instead of being allowed.
- The node's Git no longer fetches a missing file from a repository's own remote when a project asks it to, removing a worktree whose Git folder is a link to somewhere else no longer writes through that link, and the list of changed files refuses a path that climbs out of the folder.
- The flow window's Turkish labels and target lists use Turkish role names, drag refusals name the step in words instead of file keys, the Add-step menu offers a branch, the Start button stays beside Cancel, the Turkish limits line up, and the "flow's file" wording is clearer.
- The flow set-up window now says where a machine chooses to take part (its policy file), keeps the text editor and "Who does each part" in view while the text is invalid, asks before replacing edited text with the template, and words the Wait step's exits as what they do; Flow can be found from Settings and from the phone.
- A revoked device's owner mark now goes with its trust, and an unreadable list of revoked devices refuses the request instead of being treated as empty.
- A shared Git folder planted inside an agent's own folder is no longer trusted when its sandbox is built, and a program path that climbs out to the filesystem root (such as `/tmp/../agent`) no longer opens the whole disk for reading.

## 0.3.71

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.70 keeps working with it.
- The hub's store stays at version 28: going back to 0.3.70 needs no backup.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- Codex can be added and updated from Settings → Agents on every system. Its download holds several programs (the code-mode host,
  the voice host and its own search tool), so the card says how many files it writes and which one runs, and lists every file before
  you approve (ADR-0142 Amendment C).
- A shared board that is full of finished cards no longer stops an agent from adding a card: as for a person, the oldest finished cards are archived to make room, and the board says it is full only when too few finished cards are there to archive.
- A refusal because a board is full now says which limit it hit and what makes room, instead of one sentence for every case: too many unfinished tasks on a shared board, an archive that other tasks still refer to, cards that older machines are still handing over, or a machine's own boards being out of room. The window and the terminal both say it, in English and Turkish.
- The terminal client's Commands list shows the full one-hour typing permission command and its shortcut in English and Turkish.
  The Turkish home screen uses the same form of address in its shortcuts and welcome message.
- A node's own task board keeps a finished card whose dependency or parent was removed by the finished-card trim when the node restarts; before, the restart set it aside.
- A clone that a machine starts a moment after you closed the window that asked for it is now still followed in your other windows, so they show its progress and can stop it. The same goes for an agent you started, a task you gave and a plan limit group you set for a machine from a window that closed before the machine answered.
- Clearer Turkish wording for machine health, sharing, board limits, and terminal chat.
- Stopping a Windows terminal that runs PowerShell from the Microsoft Store now also ends a program it left running in the background (for example one started with `Start-Process -WindowStyle Hidden`); it used to keep running after the stop.
- A new update download is no longer interrupted when an earlier download finishes closing.
- Starting another update or restart is blocked while a finished update is still completing its restart.
- A plan limit is marked as used up only when the reported usage reaches 100%; 99.6% no longer shows as used up.
- Untracked links now follow the same file visibility rules as other files in Diffs and Changes.
- You can no longer forget an agent while it is still stopping or resuming.
- Saved chat history still loads the rest of a conversation when an interrupted write left one message damaged.
- The terminal client's board finds a project's folder and agents when its id is spelled another way (different case, or with `.git`), as the window does.
- A card's Flow section counts a review that sends the task back ("2 of 5 times") the way it counts a failed check.
- Dragging a wait step's time-limit link onto a step in the flow editor now keeps its time limit, so the flow still reads.
- A machine you named keeps its name in the window when it reconnects, instead of falling back to its host name until the next full refresh.
- Setting up a flow finds a role's running agent even when a stopped one of the same role comes first in the team, instead of saying the role is not running.
- A machine whose clock jumped far ahead and was then set right no longer keeps a sign-in lockout, or the limit on opening live connections, forever: both now end after their own length of real time instead of staying until Agora restarts.
- Reaching your Agora through `tailscale serve` and a reverse proxy together now works without naming your Tailscale address twice, and notices link to the address that is on when `public-url` says nothing.
- With `tailscale serve` alone, a request that came through it for an address that is not your Agora's own is now refused (ADR-0067).
- A hidden or direction-changing character in a Clipboard row (a copy of yours or another device's) or in a Team chat channel name an agent chose shows as its escape (`\u{202e}`) instead of being drawn; pasting and copying still use the text as it is.
- Transferring a task on a shared board now counts against the same limit of 8 a minute as assigning tasks, so a script cannot flood a machine with repeated transfers; a retry counts too.
- Hidden or direction-changing characters in the Update agents log now show as visible escapes.
- In Turkish, the icon bar's "Sizi bekleyenler" place is named "Bekleyen" under its icon, so it is no longer cut to "Sizi bekle…" (its hover and screen-reader name stay "Sizi bekleyenler"); "Yeniden başlat" is in sentence case like the actions beside it, and the phone's back link "Diğer'e dön" is short enough for "Makineler" to show whole beside it.
- A held-work notice shows a file name's hidden characters (a right-to-left override, a zero-width mark) as `\u{…}` escapes, as it already did control characters, so the name read is the name held.
- In the Light theme the amber used for "Needs you" text, such as the plan-limit chip, is a little darker (4.25:1 to 4.82:1 against its tint), and
  the selected row in the Agents list is a little lighter (text on it 4.38:1 to over 4.5:1), so both read at 4.5:1 or better.
- The request in the side panel keeps its space before the time and the machine ("8 min ago · Laptop" instead of "8 min ago· Laptop").
- On Linux, a plain terminal now recognises an agent whose program name is longer than 15 characters (the Corust agent), which the system shows cut. (ADR-0094)
- Workspace clean-up keeps a workspace that holds an edit git hides (a tracked file marked `assume-unchanged`, or `skip-worktree` and present on disk) instead of removing it.
- A clone address with a `?` query or a `#` fragment is refused, so a token typed into it is never kept in the audit or taken as the folder name.
- The Clipboard tab masks and never sends on its own more copies that are secrets: Stripe and Hugging Face keys, a PGP private key block, an `Authorization: Basic` header, and an address with a password in it.
- A new folder or a clone's folder can no longer be named `.git` (or `GIT~1`), whether typed or taken from an address that ends in `/.git.git`.
- A machine's own board whose store is full of another project's finished cards no longer refuses a new card at once: it trims those projects' finished cards down to 100 each, as a project keeps, before it says the board is full.
- A failed or refused agent update no longer shows an internal status tag under its message; only the updater's exit code is shown (ADR-0166).
- The window and the terminal client's task history show "By *name* (former leader), with your permission" on a card given by the
  project's former leader. The window also marks the former leader on the card's hand-on line. (ADR-0155, t-6710)
- The warning for work held too long in a shared folder now also works on shared projects with 20 or more locked files.
- A download install and an agent install work on a system with no `cp` (NixOS): the copy that makes the new program runs through Agora's own copy step instead of failing with "not found".
- In the terminal client's chat, a prompt you sent while the agent was still answering now reads after that turn's answers, as in the
  window; a prompt that still waits is shown last. (ADR-0090, t-6838)
- A card on a machine's own board now shows the steps its flow took on it in the card's history ("Flow step" lines: the step, why, and how many times it went back), as a shared project's card already did (ADR-0169).
- In the terminal client's chat tab, a tool call shows what it printed under its line: the first six rows and how many more there are.
  `/output` shows every row and folds them again. (ADR-0090, t-6843)
- In the terminal client's chat tab, Tab on a line that starts with `/` completes the first command the agent offers that matches
  (`/name `) and sends nothing; with no match it does nothing, as before. (ADR-0090, t-6842)
- Settings → Shared with agents: an item can be limited to some kinds of agent (an "Agents" row of chips beside the project; none chosen still means every kind that can use it), and the list says which kinds a limited item is for.
- A skill in Settings → Shared with agents can now get extra files beside its `SKILL.md` from your disk, and the skill note names WrongStack among the agents that load skills.
- The terminal client's agent list ends each row with the model and effort the agent runs with ("opus · high"), and an agent's details give its provider, its model or "Model not known", and its launch settings (ADR-0123).
- The Helper presets you make in Settings follow you to your other signed-in devices: a preset made, changed or removed, and the one chosen as the default, show up in the next window. An older Agora that does not keep them yet leaves them in the browser, as before.
- A click on the agent's name at the top of a pane shows its project's name large instead, in
  every pane, with the agent, its machine and its state under it and the state as a ring around the agent's mark. The card keeps its size,
  another click turns it back, and the choice is remembered on this device.
- Agora now limits new live connections per address (30 at once, then one every 2 seconds) and overall (300 at once, then ten a second): past a limit a connection is turned away and told to retry later, and Agora's own machine is never limited (ADR-0067).
- In the terminal client, typing `/` in an agent's chat now lists the agent's own commands that match what you typed (name, hint and description) in place of the usual hint, as the window's `/` menu does (ADR-0090).
- Settings → Shared no longer says a shared server at an address that needs a secret "is not given yet": the note now says each machine fills the secret in when it starts the server, and that its policy must allow the address. A machine on an older version still shows that it needs an update.
- Starting a WrongStack agent in a folder now offers its earlier conversations there, as Claude Code and Codex do; picking one resumes it (ADR-0154).
- Your Agora can now download new releases by itself: with `hub.releases.fetch = auto` in `hub-policy.toml`, the release its check finds is downloaded and kept as "Get it" would, checked the same way, and nothing is updated until you press Update everything; the default stays `manual` (ADR-0019).
- With automatic resume on, chat agents (WrongStack, opencode, Antigravity) now resume after a restart without listing their kinds; a custom `resume.kinds` list still applies (ADR-0093).
- A machine's card now says, before its certificate ends, when it has not renewed it about a month ahead: "Its certificate ends on <date>", with the two commands that join it again before then (ADR-0085, t-6766).
- You can now rename a machine from the terminal client's command palette (**Name this machine**), and the Machines list shows its chosen name first beside its host name (ADR-0073).
- Local agent connections now check that the local Agora service belongs to your own user account before sending anything, and refuse another user's socket (ADR-0075).
- Fixed: a card's "Stop for this task" always said "The flow was not stopped". It now stops the flow for that task only: the flow goes
  on with its other tasks and does not take that card again, a card already given stays with its agent, and on a machine's own board a
  check running for it is ended.
- Starting an agent when a machine's workspaces folder has reached its size limit now runs a clean-up first (up to 20 seconds) instead of failing at once (ADR-0064).
- Cost totals in `agora usage` now price models correctly right after Agora starts, without waiting for a window to open first (ADR-0033).
- Team chat's All messages and a project's room, in the window and on the phone, now list an accepted task's notice and a flow's
  message to you among the messages, as the right sidebar does; To me lists the flow's messages too.
- A Health ring in the icon bar, above Settings, that turns amber when a machine's disk runs low and red when a disk or the memory
  is almost full, marks high memory or a busy CPU in a neutral tone, and says which in words. A click lists every machine in the side area (needs a look, fine, offline) without leaving what you are
  working on; a machine opens in Machines (ADR-0136, #1280).
- A machine's board whose saved store is older than the finished-by-person cards no longer sets the whole board aside for one damaged card: that card is kept aside and the rest of the board opens.
- A member whose project grant is taken away while a card's details are loading from a machine no longer gets that card's details; the request is refused.
- Your own Team chat messages stay yours after a reload and in your other windows: they say "You", sit under "From me" and are not
  marked as new to you (ADR-0106 Amendment A).
- Comments and reviews Agora posts to GitHub now carry a hidden marker, so a retry after a dropped connection finds the original comment instead of posting a duplicate (ADR-0146).
- The Agents list keeps the projects and groups you folded: they stay folded when you go to another place and back, fold the side area or
  reload the window, on this device. A search still shows what it finds in a folded one.

## 0.3.70

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.69 keeps working with it.
- The hub's store stays at version 28: going back to 0.3.69 needs no backup.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- The window loads faster from another machine: the hub sends its files compressed (about a quarter of the bytes), and a browser
  keeps them until an update changes them instead of downloading 4.5 MB again on every load (t-6524).
- The sign-in screen loads by itself, without the window behind it: about half the time on a slow laptop (837 to 414 ms at 4× CPU), and the window is fetched while the code is typed. A window opened with a signed-in session is not slower (t-6575).
- A project shared by several machines can now run its flow: the hub takes the next card, gives it to an agent on a machine whose policy allows flow work (`flow = give` or `give_and_check`), and runs the flow's checks on that machine; while the flow is giving a card, it cannot be taken by hand (ADR-0169 Amendment A).
- The hub now tells every window that it passes on a finish's signature. A machine that takes Mark done and Send to review only when they're signed never gets an unsigned one through the hub (ADR-0163 Amendment B).
- A Mark done or Send to review on a machine's own board is now signed by your device, and the machine takes it only signed, so your
  Agora alone can no longer finish a card there. If your Agora is too old to pass the signature on, the window says to update it
  (ADR-0163 Amendment B).
- A flow can now send you a message: when it reaches a step that tells you something, the message shows in Team chat, in the window
  and in the terminal client, with the flow's name and the task it is about. The words and who reads them come from the flow you
  signed, never from a machine (ADR-0169, t-6526).
- From a terminal, the keyboard can reach the "Agora was updated" notice: the command palette (Ctrl+Shift+K) offers Go to the notice, which moves the keyboard to its Reload. Closing the palette, with Esc or a command, now gives the keyboard back to where it was, such as the terminal, instead of leaving it on nothing (t-6414).
- On a phone the terminal's Paste key is as wide as its word, so a longer word such as Turkish "Yapıştır" is not cut off (t-6579).
- A flow that stopped or ended no longer shows a count of this hour's checks on its page (t-6579).
- A running flow that has taken all its tasks, or used all of this hour's checks, says so on the board's line and its page, in the warning tone (t-6579).
- The sidebar's Changes list keeps a folder's name and its count of changed files in view when the folder has kept work too long: that note gets a line of its own under the row instead of pushing the name out (t-6579).
- An agent's helper permissions break a long folder path only where it must, so a short path moves to its own line whole (t-6579).
- A machine's board whose store can't be read at start (an I/O error, or damaged and can't be set aside) no longer opens empty for that run. Its tasks answer `board.unavailable`, and the store is left as it was for a start that can read it.
- A machine's board is no longer set aside as damaged when a card it cannot read cannot be kept in its file of cards set aside (that file full or unreadable, or the data folder unwritable or out of space). The store is left as it was, and that run's board answers `board.unavailable` instead of running empty. The next start that can keep the card opens it. `agora doctor` warns when that file is three quarters full.
- The restart and update dialogs no longer say that an agent confined to its folder keeps running. Such an agent stops with Agora on its machine and comes back as the machine's Resume setting says, and the dialogs now say so; the other agents still keep running.
- On a busy machine, `agora remote` no longer fails a successful `tailscale` call, an agent install's version check no longer fails a good install with `no_match`, and an ACP agent that ended keeps its last error lines: the program's output is now read to its end rather than up to a short pause.
- The owner turns a shared project's Review on or off from its board's settings, or on from Set up a flow, after a confirm that says
  what changes; turning it off waits until no task waits in Review (t-6479, ADR-0125).
- An agent can read its own project's channel notices of the last 7 days with the new mesh tool `project_notices` (ids, the time and
  the channel only, paged, at most one read a second), where the hub supports `board.project_notices.v1` (ADR-0130 Amendment C).
- A flow's line and its Flow page now say "2 of 10 tasks taken · 6 of 20 checks this hour" from the board's own count, and a window that opens later shows a folder's held work at once (ADR-0176).
- A card of a shared project's board now shows where it stands in the project's flow (its step, the times it went back, the last note, and whether it runs, waits or is paused), as a machine's own board already did (ADR-0169 Amendment A).
- A first prompt to Claude Code is entered when the person's own status line wraps to two or three rows under the input box; before, it was typed but not sent (`agent.blocked`, `typed`).
- An agent waiting for mail in its `Stop` hook stays idle even when its own screen shows the hook running (Codex 0.177 on macOS read as working).
- Antigravity agents now show their plan limits (the weekly and 5-hour windows), read from `agy usage --json` at most every five minutes
  while an Antigravity agent runs. (t-6515)
- A machine's agent updates offer "Check for update" only for agents that have a check, and list only agents the machine would update; Claude Code and Codex keep Update (t-6441, ADR-0166 Amendment A).
- An agent kept running by the terminal holder is no longer ended when its node stops or is killed right after starting it: the
  next node takes it up from the holder, as it does every other held agent.
- A project's shared board is no longer unavailable after the hub restarts once an accepted task was reopened (a board already hit
  is read again, nothing lost), and Send to review works right after a hub restart. On a machine's own board a reviewed card can be
  reopened or marked done, and a card a person sent to review and returned is no longer set aside at the machine's next start
  (t-6485).
- On a phone, an agent's screen now says when it can't receive mail or wakes on mail, with the reason in words, and lists what it may start without asking, with Revoke (t-6496).
- In the 3D Office, the cat keeps only the soft shadow under it, so its walk no longer redraws the sun's shadow map and an office where agents work draws less.
- An agent's helper permission line names the agent kind as its machine does ("Claude Code"), not by its id ("claude-code") (t-6495).
- The window's notices (Agora updated, a new release, a copy the browser refused) no longer cover the right sidebar's buttons or its open panel; they sit just beside it (t-6494).
- Claude Code and Codex agents now stand by for their next direct mesh message when a turn ends, for up to 30 minutes: Claude Code in
  a background `Stop` hook that wakes the agent when a message comes, Codex in its own `Stop` hook, which then carries the turn on. A
  line the person sends or a prompt ends the wait. It follows the machine's `mesh.wake_terminal` and the run's hourly wake budget. Meanwhile the agent shows "Waiting for mail". Codex
  asks to review its hooks once after this update. (t-6331)
- On a phone, a screen no longer runs off its right edge (in Turkish, the agent's "Next" button was cut off), a machine's agent updates keep each agent's name whole in Turkish, and the Turkish GitHub tab calls checks the same word everywhere (t-6477).
- An agent started through a launcher (a script that hands over to the real program) just before its machine's Agora was killed is
  now also found at the next start, and one that could not be ended then is tried again at the start after (t-6472).
- The owner sets up, watches and stops a shared project's flow from its board's Flow page, as on a machine's own board; Set up a flow
  says when the project's Review must be on first (t-6476, ADR-0169).
- A node's restart no longer lets a dormant agent be resumed against a plan limit it kept, once any other plan reading arrives, nor after the clock was set back; a resume for mail is recorded before it starts (t-6472).
- An agent started just before its machine's Agora was killed is no longer left running unnoticed: the next start lists it as still
  running (so it can be stopped), or ends it when its stop was already asked for (t-6465).
- Mail an agent left unread when its run ended now tells its sender after ten minutes ("unread", the run ended), as for a running agent, and mail that came while it was ended is reported once it is back; a sender is told once even when many senders wait on one agent (t-6459).
- A card on a machine's own board now says who created it as that machine's word ("Created by Ada, as laptop says"), and a card its flow made as "Created by the flow", never as a verified person (t-6462).
- A start grant's limit of starts per hour still counts the hour's starts after the machine's node restarts or updates, instead of
  allowing a full hour's starts again (t-6456, ADR-0170).
- A card on a machine's board that the local service cannot read no longer takes the whole board with it: that card (and the cards that depend on it) is set aside in `local-task-boards.rows-aside.json`, `agora doctor` counts them, an agent that held one is told it no longer holds it, and the rest of the board keeps working (t-6454).
- A shared project's flow that was stopped while it checked a task now sends the check again when you enable it again; before, it
  waited for good. Automatic pickup no longer takes a card the flow is giving to someone (t-6451).
- A prompt sent to an agent whose input box already holds text (a paste or something a person typed) now says to finish or clear that text, instead of saying the agent is still starting (t-6447).
- A hub restart you asked for from the window now goes ahead even when the window lost its connection while it was being checked.
  Before, the hub stayed up and answered "already restarting" to every later restart or update until it was restarted by hand (t-6439).
- The terminal console no longer says a machine "needs to join again" from a certificate end its machine may have renewed since: like the web window, it first takes a fresh snapshot after the end (t-6444).
- An agent with a structured session (an adapter or ACP kind) whose session ended by itself, or that you ended with `/exit`, now shows as finished instead of being restarted as if it had crashed; a crash is still restarted (t-6430).
- A machine's "Update agents on this machine" shows an agent whose terminal and chat versions run one program (WrongStack, Antigravity) as one row, instead of a second row whose Check and Update always failed (t-6441).
- The owner can now disconnect a project's read-only GitHub binding from its GitHub tab, after a confirmation, instead of running `agora node github disconnect` on the machine (t-6435).
- An agent's full view now shows what it may still start without asking, with Revoke, as its pane does, so a "More like this" permission can be ended wherever the agent is opened (t-6434).
- Restarting or updating Agora no longer lets a message wake a sleeping agent more often than the hourly limit allows, or while its
  plan is used up. An agent that can't be woken any more (its folder is gone) no longer takes mail it will never read (t-6413).
- A task can be handed to an agent on another machine whose session ended by itself: the hub holds the task for it and delivers the handoff, which brings it back there with the task still its own; if it is not brought back, the task returns to the board and the agent that handed it is told (ADR-0167 Amendment B, t-6322).
- On a machine's own board, the owner can now reach Mark done and Send to review from a card's Move to or by dragging it, including a card an agent holds (t-6432).
- An agent you stopped, or whose standby you turned off, now stays stopped after Agora restarts or updates: a message no longer
  brings it back. Stopping a sleeping agent after a restart works too, instead of saying it was not found (t-6413).
- A card on a machine's own board now opens its details: the task's description and what it waits on, read from that machine, for the owner and for members who have the project there. They are read-only; that board's moves stay on the card (#1279).
- A flow's check no longer runs when its flow is stopped or replaced at the moment the check was being started (t-6181).
- Machine-owned task boards now support a person's **Mark done** and **Send to review** (`board.finish.v1` on the node, atomic claim release + prompt withdrawal at `claim_revision`, store `VERSION_6` only when needed, hub projection validation/routing, and window wiring).
- A terminal copy by its copy key (Ctrl+Shift+C or ⌘C) or its right-click Copy that the browser refuses now says so and shows the
  selection to copy by hand; copy on select stays quiet (t-6420).
- In the 3D Office, a floor with more agents than its nine desks seats the rest at a hot-desk bench in its meeting room, one small figure per agent in its state colour. Select a figure to open its agent.
- A refused copy of a card's task id, a Team chat message, a machine ID, a file path, a right-click Copy or Copy link, or the trust
  command now says so too and shows the text to select by hand, instead of doing nothing (t-6417).
- A closed agent whose run ended by itself and that a message from another agent would start again now says "Wakes on mail" on its card, its pane header and its Team row, until its machine no longer keeps it for mail (ADR-0167, t-6402).
- When the browser refuses a copy from a pane's ⋯ (Copy agent address, Copy agent name) or the palette, the window now says so and
  shows the text to select by hand, instead of doing nothing (t-6414).
- In the 3D Office, an agent that finishes stretches once and its monitor shows a green tick, and a stalled agent stands at its desk with its head bent.
- When Agora's node is slow to answer an agent's hook (for example while it starts another agent), it no longer counts a held turn
  that the agent never saw. The agent is woken for its mail later instead (t-6388).
- A task can be handed to an agent of the same machine whose session ended by itself: it is held for that agent, and the handoff brings it back as a message does; if the agent is forgotten or not brought back within 7 days, the task returns to the board and the agent that handed it is told (ADR-0167 Amendment B, t-6322).
- **Restart Agora on this machine** now also restarts the hub's own machine (`HubRestartPlain`) when the hub's Welcome offers `hub.restart.plain.v1` (t-6340).
- A card's right-click menu now works on a project's board, which opens in a dialog: with the mouse and from the keyboard (Shift+F10,
  arrows, Enter). Escape closes only the menu, and the board stays open (t-6385).
- The owner can now use To do on a machine's own board: move a card there or back, reopen a done card into it, add a card inside it
  and change the cards' order, each kept by that machine across restarts. A card that waits on an unfinished card shows as Blocked
  there too (t-6186).
- A running agent that nothing on its machine can bring messages from other agents now shows "Can't receive mail" on its card and pane header, with why, and a project's Team tab says how mail reaches each live member ("Waiting for mail", "Woken by mail", "Reads mail when it looks"), once its machine and the hub are both on this version (ADR-0175, t-6332).
- In the 3D Office, + and − or Page Up and Page Down zoom the camera, and "How to read the office" names the camera keys.
- An agent whose session ended by itself and that a message would bring back is listed to other agents as ended, with how it is reached (`resume`), so they know their mail will reach it; `agora doctor` says whether this machine brings agents back for their messages, the latest one it did, and any a limit holds back (ADR-0167 Amendment B, t-6322).
- In the 3D Office, the cat walks to an agent who needs you and waits beside it, then goes back to its round.
- When mail to an agent whose session ended does not bring it back (the policy covers only the leader's messages, no leader is known, or a limit holds it), each sender is told at once, with the reason, instead of waiting for an answer that cannot come (ADR-0167 Amendment B, t-6322).
- In the 3D Office, the camera glides to a stop after a drag instead of halting with the pointer.
- A 3D Office campus of more than four machines draws its agents as simple blocks in one batch and its trees coarser, so a large campus draws in about a third of the time.
- The 3D Office goes still when nothing happens: agents on a break walk out to the garden and stand, the cat dozes, and the Office stops drawing until something moves.
- The 3D Office redraws its shadows only when something in it moves, about a quarter fewer shadow passes where agents work.
- An agent whose session ended by itself is brought back when its project's leader sends it a message within 7 days: its messages are kept, and 20 seconds after the first it is resumed in the same folder, where it reads them. `mesh.wake_resume = any | off` in the node's policy widens or turns it off; an agent you stopped or forgot is never brought back this way (ADR-0167 Amendment B, t-6322).
- An agent that cannot receive mesh mail (its kind has no mesh tools, as antigravity started from the snap) is said to be unreachable
  in `agents_list` (`reach` `none`, `reach_reason` `no_mesh_tool`), so a sender knows not to wait for an answer (t-6321).
- A flow paused because a machine refused to run its check now runs that check again when the owner turns the same flow on again, instead of waiting for it forever (ADR-0169).
- When an agent's direct messages to another agent wait unread for 10 minutes, the sender gets one notice from that agent saying how many wait, how its machine tried to reach it and why that did not reach it, instead of waiting in silence; across machines once both machines and the hub carry these notices (ADR-0175, t-6332).

## 0.3.69

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.68 keeps working with it.
- The hub's store stays at version 28: going back to 0.3.68 needs no backup.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- A Claude Code or Codex agent started by Agora now hears about its mesh mail inside its own turn. A direct message adds one line to its
  context ("You have N unread Agora mesh messages…"), and its turn doesn't end until it has looked, at most 3 times in a row. It
  follows the machine's `mesh.wake_terminal` setting and never shows a message's text (ADR-0175, t-6330).
- The owner can restart a machine's Agora from its card (**Restart Agora on this machine** in its ⋯ menu), without an update and
  without a shell on that machine: the device signs the decision and the machine checks it, its own `node.restart = on | off` policy
  (on by default), and that it started at least 2 minutes ago. Agents keep running on Linux and macOS (ADR-0019 Amendment D, t-6297).
- A post to a channel, or a Team chat post to everyone, no longer counts as a message addressed to each agent that receives it, so it
  no longer holds an agent's turn or wakes it. A very long last reply no longer makes Agora hold a Codex agent's turn a second time
  for messages it was already told about (t-6382).
- The 3D Office no longer keeps extra frame loops running after it opens, which used up CPU for as long as it was on screen.
- Make leader and other team changes work again for a project whose board a machine keeps as its own, when the hub also has a board of
  that project. The hub stopped answering them from its own copy (which refused them as out of date every time) and sends them to that
  machine, and `agora team lead/role` does the same (t-6375).
- A wake line Agora typed into an agent's box but could not confirm no longer blocks that agent for good: the next try presses Enter on
  it when the box holds exactly Agora's own notice, even where the screen rules do not recognise the box (seen on gmktec's Codex
  agents, t-6321).
- 3D Office: added Time of day lighting (`Follow my local time`, `Day`, `Evening`, `Night`) with warm-lit active building windows at night, and a `Tour` button that steps through waiting and working agents (t-6314).
- An agent's own updates now run from its machine's page (Machines › a machine, its **Manage** button), and **Update all agents** sits beside **Add a machine**; Settings → Agents links there instead of listing them. (ADR-0166, t-5518)
- About and updates shows the desktop app's version and links the owner to a newer compatible release when one is available (ADR-0048 Amendment H).
- Every machine of a shared project now knows its leader: the hub sends the project's team to machines that write no board of their
  own too, so `mesh.wake_terminal = leader` wakes idle agents for the leader's mail on every machine, not only where the board lives
  (ADR-0175).
- Agora's own agent list now offers Claude Code 2.1.332 to install on Linux, macOS and Windows. Each download is checked against the
  hashes npm and Anthropic publish (t-6182).
- A machine whose certificate ended while it was offline now says **Needs to join again** in Machines, with the two commands that join it again under its own name (`agora hub code`, then `agora node enroll`); it reconnects within a minute with no restart, and keeps its agents and waiting work. The TUI says so on the machine's line, and `agora hub machines` reads a renewed certificate's real end.
- From a project's Team tab, let its leader start helpers in selected folders on the project's machines (ADR-0170).
- The 3D Office's "Labels" caption has a backing, so it stays readable over a light floor in the dark theme.
- The 3D Office draws an agent who needs you at any size: past twelve machines, four projects in a machine or nine agents on a floor,
  its desk, floor and machine are still on the map, and an offline machine never takes an online one's place on the campus.
- The 3D Office says how many machines, projects or agents its map leaves out, with Show in Places, instead of asking you to choose one.
- A crowded floor's "+N" in the 3D Office counts every agent without a tag, those with no desk on the map too.
- On a phone, a 3D Office campus of more than three machines tags only the two that matter most (someone waiting, then the busiest)
  and says how many more there are, so tags no longer pile over a campus of many machines.
- An idle Claude Code agent started by Agora is woken for its mail again: the suggested next prompt Claude Code drew in the empty box
  read as a person's draft, so the box never looked empty; Agora now starts Claude Code without prompt suggestions. The box is also
  recognised under a session title and beside a background task (t-6321).
- Update all agents at once. Settings → Agents has "Update all agents" (for every machine that can) and each machine's list has
  "Update all". One dialog first shows every agent's update plan; then the window updates them one at a time on each machine, the
  machines at once, and says for each how it ended (ADR-0166, t-5518).
- A project's empty GitHub tab offers the owner "Connect with <machine>'s GitHub login": each of the project's machines says which repository its folder names, and one click connects it, read only, through that machine's own `gh` login. A tab read this way says so, and says when that login stops working (ADR-0172, t-6009).
- An idle Codex agent is woken for its mail again after its first turn: its empty box then says "Ask a follow-up question", which the
  wake did not take for an empty box. A machine without a board of its own now learns a shared project's leader from the hub, so the
  leader's mail wakes its terminal agents; when no leader is known, `mesh-notices.log` says `skipped reason=no_leader` instead of
  nothing. `team_status` reaches the hub again for an agent whose client listed its tools before the machine's link was up (t-6321).

## 0.3.68

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.67 keeps working with it.
- The hub's store stays at version 28: going back to 0.3.67 needs no backup.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- Machines can update everything from the window in one go: when your Agora runs under `agora supervise hub` and a newer release is
  known, **Update everything** downloads it to your Agora, updates the machine your Agora runs on, restarts your Agora into it (the
  window reconnects by itself, and a release that does not start is put back within a minute), then updates the other machines one at
  a time. (ADR-0019 Amendment C, t-5509)
- A machine card's ⋯ menu has Rename… for the owner: give a machine a name of your own, shown first with its host name and id beside
  it; its id, agents, roles and permissions stay as they are (ADR-0073 Amendment A, #1274, t-6196).
- 3D Office: agents now animate their limbs while walking and working on the campus and multi-machine project views, not only inside a zoomed-in floor (t-6312).
- "Update" no longer breaks an agent installed with npm 12 or newer. npm 12 skips a package's install scripts unless its allow-scripts
  setting names the package, which left Claude Code unable to start. The machine now refuses that update and says why. The window
  gives the command that allows the package for good, keeping what npm already allows, and one that updates it once by hand. After any
  update, an agent that no longer starts is reported that way, never as updated (ADR-0166, t-6307).
- The owner can forget a known folder that was moved or deleted: its row in Start an agent and Add a project has an ×
  (**Forget**) at its end, and the hub stops listing it in every window until its machine reports it again (ADR-0157 Amendment B,
  #1269, t-6195).
- Set up a flow's steps can be changed in place: choose a step to change its fields and where each of its ways goes, move it with Alt+↑ /
  Alt+↓ or by dragging its grip, drag a way's end onto another step, add a step after it or remove it. The ways that skip ahead or loop
  back are drawn beside the list. Every change is written back as the flow's text and read again as the machine reads it, so one it
  would refuse is undone with the reason (ADR-0169, t-6175).
- "Update agents on this machine" now shows in Settings → Agents: the hub never passed on that a machine runs agents' own updaters, so
  no window offered it. A machine that offers many features also keeps offering tasks, prompts at start and workspace clean-up: the
  window kept only its first 16 words (ADR-0166, t-5518).
- `agora hub folders` lists the known folders of each machine, and `agora hub folders forget --machine ID PATH` forgets one that
  was moved or deleted, after a yes (ADR-0157 Amendment B, t-6195).
- On a Linux machine whose local service runs the root-owned copy of Agora, an update now tells the owner's window what is left: the
  machine's card says "One step left on <machine>: run this as administrator" with the exact install to copy, and Machines lists it,
  until the machine runs the new version. The window only shows the command, and only when it is that one install (ADR-0151 Amendment A).
- When a project's leader gives a task under your permission and the work is accepted, Team chat tells you ("A task your leader
  gave"), and the task's history names the leader who gave it (ADR-0130, decision 13).
- The owner can give a machine a name of their own without changing its id: `agora hub machines rename ID "Name"` (`""` shows the
  host name again), and `agora hub machines` prints the name beside the id. The window's Rename comes next (ADR-0073 Amendment A,
  #1274, t-6196).
- A machine whose GitHub CLI is logged in can show a project's open pull requests, issues and checks with no GitHub App: run
  `agora node github connect` in the project's folder there (`disconnect` removes it). It reads only, never writes, and keeps no token;
  `github.gh_read = off` in the machine's policy file turns it off, and `agora doctor` lists each such connection (ADR-0172, t-6009).
- "Let agents start agents…" now shows on a machine's card: the hub never passed on that a machine keeps start grants, so the window
  never offered it (ADR-0170, t-6280).
- A helper's start prompt now reaches Codex 0.176 when Codex folds it into `[Pasted Content N chars]` (Enter is sent again if it
  stays), is never typed into Codex's update menu, and waits while agy 1.5.29 shows its first-run screens. A prompt refused then says
  the agent waits for you on its first-run or update screen instead of "still starting" (#1277).
- A shared folder that keeps changed files no agent holds, or commits not pushed, past its machine's limit now says so beside its
  changed files, in the pane's header and in the rail's Changes list ("3 files uncommitted for 3 hr · 1 commit not pushed") (ADR-0173, t-5974).
- When your Agora cannot keep an update from a machine because it already holds a different one with that number, the machine now says so in `agora status` and `agora doctor` and waits before it tries again, instead of reconnecting and failing over and over.
- Start an agent no longer fills in a known folder that was moved or deleted on its machine: the folder is listed last as **Not found**,
  and Browse on a path that is gone opens the nearest folder above it and says so (#1269, t-6195).
- A one-machine project with Review off whose team is on its machine's board now shows one board instead of that board beside an empty copy.
- Answering an approval request from an untrusted browser now shows the trust instructions, `agora node trust --from-hub` command, and browser fingerprint directly on that request while keeping it answerable after trust. (#1276)
- A model id that several providers sell at different prices is now priced by the agent's own provider (from its kind), so its usage
  shows a cost instead of none (ADR-0033, t-6184).
- On Linux, closing a held agent terminal ends the background jobs in its session. Jobs launched in a person's Shell keep their existing behavior.
- The built-in Shell on Windows opens PowerShell 7 when available, with Windows PowerShell and Command Prompt as fallbacks. Confined Shells keep Command Prompt.
- The owner can set up a flow on a machine's own board from the window (the board's Flow tab), and stop it there. The machine takes the
  next task, gives it to the agent bound to each step, runs the flow's checks in that agent's folder, and shows each card's place in the
  flow, with the last note and the check's output folded on the card. A machine joins in only as its `flow` policy line allows (`give`
  or `give_and_check`; `off` by default). Flows on a project the hub shares come later (ADR-0169, t-6003).
- On a project shared across machines, your Agora tells the project's running leader (else the agents working in that folder) when a
  shared folder on any machine holds changed files no lease covers, or unpushed commits, past the machine's threshold: once, then at
  most once per threshold while it still holds (ADR-0173, t-5974).
- Changes can show the files in each workspace and their added and removed line counts. Counts from Git remain visible even when the diff text is cut.
- "Stop the agents started by agents" also stops an agent a project's start grant started when its machine restarted after the agent
  that asked for it was removed or ran on another machine (t-6180).
- A standby that takes a long snapshot from your hub now pings it every 30 s, so with automatic takeover on, your hub no longer
  pauses while that machine is still connected (ADR-0086 Amendment E, t-6179).
- An agent whose start overlapped another view of the machine's agents no longer loses what its launch recorded: its confinement level
  (every flow check of it was refused) and its account (that account could be removed while the agent used it) (t-6088, t-6003).
- On a narrow window, the `agora team reset-kept` command of a machine that keeps a newer team stays on one line and scrolls
  sideways in its box, so it reads as it is typed (ADR-0174).
- A failed clone from a bracketed IPv6 SSH-style address says which host could not sign in, instead of naming only its opening bracket (ADR-0171, t-5890).
- Clone a repository from an IPv6 host in an scp-like address such as `git@[::1]:owner/repo`, not only from a URL (t-5890).
- A clone address whose repository path contains a colon now suggests that whole last path part as its folder name, instead of only what follows the colon (ADR-0171, t-5890).
- A clone address with brackets around something that is not an IPv6 host is now refused with a stable address error instead of being passed to Git (ADR-0171, t-5890).
- A machine looks every 5 minutes at each folder two or more agents share, for changed files no lease covers and commits not
  pushed, kept past 2 hours. A one-machine project's running leader (else the agents in that folder) gets a notice in its inbox.
  `workspace.held_after = 2h` (30m to 24h) in the node's policy sets the time, and `workspace.held_notice = off` turns it off
  (ADR-0173, t-5974).
- In the Agents list, each group now stands out from the list on every theme, its name in a heavier weight, and its agents and shells
  each sit on their own tile so they can be counted at a glance. The agent in front is filled with a clearer accent tint, and its
  group's band is tinted too. Agent icons there are round chips in the agent's colour, and a group's corners no longer let the list
  show through.
- A standby machine sees at once that the hub folder it was refused for is empty again. Before, on Windows, it could keep refusing a
  takeover until another of its files changed (t-6190).
- A machine now shows its current host name beside its id, the hub's own machine included: a service started without `HOSTNAME`
  in its environment said only the id it got at its first start, so a host renamed since kept its old name in the window (#1274,
  t-6196).
- A terminal program's clipboard offer and an agent's Copy last reply, once copied, show in the Clipboard tab under that terminal's or agent's name instead of as copied from the window.
- The right sidebar has a Clipboard tab (a page of More on a phone). It lists what you copied in this window, newest first, with where it came from. One click pastes an item into the terminal or agent draft you used last, and its menu offers your other open ones. A copy that looks like a secret is masked until you hover it. The list stays in this window's memory, and locking or signing out clears it. With the shared clipboard set up, your copies also go to your other devices (turn off "Send my copies to my other devices" to stop it; secret-looking copies go only when you press Send), and theirs show under "From your other devices". Usage's side panel key is now Alt+Shift+6.
- `agora update` now reads the version from a Tauri-named Linux AppImage whose name starts with `agora-desktop_`, so it can say when the installed app is older instead of giving the generic note (t-4396).
- `agora update` no longer calls the installed desktop app older just because its `.deb` version carries a package revision, such as `0.3.61-1` (t-4396).
- A shared skill whose `SKILL.md` header has a colon without the space that makes `name` or `description` a YAML key is not given to agents, so a malformed header cannot be read as permission to ask for more (t-5148).
- A project named with an older case spelling still offers the channels its agents wrote to, rather than treating it as a different project (ADR-0115, t-5512).
- A copied SSH-style Git address with a token in its query no longer makes that token part of the project's identity (G008, t-575).

## 0.3.67

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.66 keeps working with it.
- The hub's store stays at version 28: going back to 0.3.66 needs no backup.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- The owner's window says when a newer Agora is out: "Agora X is available" in Settings › About and updates and in Machines, and once as
  a toast. **Get it** downloads it to your Agora with every check, and **Check now** looks again (ADR-0019 Amendment C, t-5509).
- A Claude Code agent started in a terminal can also be read as a conversation: its pane has **Conversation** beside **Terminal**. Its machine reads the conversation file the tool writes. You can scroll back to earlier turns, and what you type there goes to its terminal. The terminal stays as it was (ADR-0168, t-5520).
- The owner's window says when a machine keeps a newer team of a shared project than your Agora, on that machine's row and on the
  project's Team tab, with both versions and the `agora team reset-kept` command to copy (ADR-0174).
- A machine's own task board keeps each project's newest 500 finished cards. Older finished cards are removed when the project next changes, so a long-lived machine's board no longer fills up and refuses new cards. A card that unfinished work still needs is kept.
- `agora tui --code` from another machine now signs in to an Agora that has a screen password: it asks for the password (hidden as you type) before it sends the code. Before, every try was refused as a wrong password, and the machine was locked out. A refusal now says that the code or the password may be wrong. A lockout says how many minutes to wait.
- The Map's Fleet view keeps its size after a visit to the Team tab: coming back no longer draws the machines and agents huge.
- A clone started from the Start an agent dialog is shown again, with its progress and its Cancel, after you reload the page (t-6143,
  ADR-0171).
- An agent that writes its session file the moment it starts no longer loses its usage, its Chat view and Copy last reply when the machine is busy: the file is matched against the time the agent started, not the moment the machine first looked at it.
- Automatic takeover can now be set up from a terminal on the machine running your Agora:
  `agora hub record --takeover MACHINE[,…] [--voter MACHINE[,…]] --days N` shows the list and when it ends, and signs it with your
  owner's terminal key once you confirm. Your Agora checks it as it checks the window's (t-6136, ADR-0086).
- A machine now removes the private refs a task hand-on fetched once its copy holds the work on its own, and those unused for 14 days, safely through the folders it holds (refs packed by git are left).
- Handing a task on now says when a lock file left by a git that stopped blocks the other agent's copy from fetching the work, and names the file to remove, instead of saying the work is missing.
- Copy last reply on a WrongStack agent no longer stops at a note WrongStack writes beside its tool results: the whole reply to your last message is copied.
- A clone from the Start an agent dialog now runs in a private folder of the machine and is put into its folder when it finishes, so
  an agent can no longer redirect where it is written. A clone that fails or is cut off by a restart leaves its folder as it was
  (t-6112, ADR-0171).
- `agora team reset-kept PROJECT_ID`, run while the local service is stopped, drops what a machine kept of a shared project's team, so it takes the hub's team again after the hub lost versions. The hub's log and activity record now say which machine refuses the hub's team and both versions.
- The board's To do column has its own **+**: a task added there goes straight to To do instead of the Backlog (on a phone, the To do
  tab starts with "Add a task to To do"). (ADR-0163)
- In the 3D Office beside an open sidebar, Needs you names who waits ("claude · amber wants to run a command", or "2 agents wait:
  …") instead of "1 in the sidebar". Project work rows keep Remove from list in their ⋯ menu, and a long project name stays on one
  line. (t-5495, t-6019)
- In the 3D Office, a right click on an agent, or on its name tag on its floor, opens that agent's menu, the same one as on its card
  elsewhere: Open, Open in new pane, Close agent, Show on board, Show machine. A right drag still moves the camera. (t-5511)
- Starting or resuming an agent no longer holds up the rest of its machine: the window's other actions there (a list, a stop, a
  prompt) answer at once while an agent's program starts and, for a structured agent, while it opens its session, which takes seconds
  for some; stopping a structured agent no longer waits for it either (t-6088).
- A project's members can now make a new folder or clone a repository from the Start an agent dialog, inside their projects' folders on
  that machine, and stop a clone they started; a viewer cannot (ADR-0171, t-5890).
- A Claude Code agent's Conversation shows each edit's change under its step, as other agents' edits are shown, and a file it wrote reads "Wrote NOTES.md · 3 lines" (t-5520, ADR-0168).
- A terminal agent's Conversation no longer offers "Load earlier messages" when its whole session file is already on screen (t-5520, ADR-0168).
- The steps in a conversation say what the agent did in plain words, "Ran cargo test" or "Edited src/parser.rs", instead of the tool's own name ("Bash", "exec_command"). The name is still there when you open a step. Code an agent ran reads "Ran code", and a plan step reads "Planned" (t-5520).
- A WrongStack agent started in a terminal can be read as a conversation too: its messages, thinking, and the tools it ran, with their output. **Copy last reply** no longer counts WrongStack's own notes as your message (ADR-0168, t-5520).
- Board, the Map tab, and 3D Office now share Pin, Colour, Remove from list, Quiet projects (collapsed when a project has no running agent, open card, or online workspace), and Removed (Put back), and allow removing `local:` projects too.
- A Codex agent started in a terminal can be read as a conversation too, like Claude Code: its messages, reasoning summaries, and the commands and patches it ran, with their output (ADR-0168, t-5520).
- Team chat on a phone is the mailbox, as in the window: its folders, channels, rooms and direct threads first, then a folder's
  messages, then one message with its chips, attachments and thread. The phone's back goes one step back each time, and Reply opens a
  composer addressed to the sender that stays above the keyboard. A list row shows a second line only when the message says more than
  its subject (t-6063).
- The owner can let agents start agents on a machine without asking: on the machine's card, "Let agents start agents…" signs a
  permission for one project (its leader or any of its agents, which agents, which folders, whether they may act without asking,
  limits, up to 30 days), which that machine keeps and checks before every start; the card says where it is in force, and ends it or
  stops what agents started, and Team › "What the leader may do" lists those machines (ADR-0170, t-5861).
- On a Linux machine whose login services run the root-owned copy of Agora (the namespaces root step), `agora update` now ends with
  two clear lines: the one install to run as administrator, then the command that restarts the services, instead of a paragraph
  (t-6046).
- The full-size view and the phone have a **Terminal | Conversation** switch for an agent whose conversation can be read (ADR-0168, t-5520).
- Start an agent can make a new folder from the folder browser, and clone a repository onto the chosen machine with that machine's own Git sign-in, showing its progress and going on with the new folder chosen (ADR-0171).
- The hub owner can move a Backlog, To do, Blocked or Doing card straight to Done (**Mark done**) or, on a board with Review, to Review (**Send to review**), with an optional reason. A held task's agent stops holding it, the card and its history say a person did it, and a parent is marked done only once its subtasks are (ADR-0163 Amendment A, t-5961). A hub older than this version can't read a board after a person's Mark done or Send to review: it shows the board as unavailable and keeps it untouched until the newer hub runs again.
- Your Agora checks for a new stable release every 6 hours and keeps its signed, verified list of files (never a program), ready for
  the window to offer; `hub.releases.check = off` in `hub-policy.toml` turns it off, and `agora doctor` flags a line it cannot read
  (ADR-0019 Amendment C, t-5509).

## 0.3.66

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.65 keeps working with it. Choosing
  a leader on a machine whose agents run in a folder chosen from the window needs that machine on 0.3.66.
- The hub's store stays at version 28: going back to 0.3.65 needs no backup.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- Choosing a leader or a role, unbinding a run, allowing a leader and moving a card now work on a machine whose agents were launched from a chosen folder. Before, a machine with no projects set in its own configuration refused them all. In the window and in `agora team`, a refusal now says that the machine does not keep the project's team, not that its board is moving (t-6016).
- **Team chat mailbox** (`t-5993`): Team chat now opens as a three-pane mailbox (folders, searchable/virtualized message list, and reading pane with composer — never a modal), parsing commit hashes, task IDs, file paths, agent links, collapsed patch attachments, and folded Activity slot pairs.
- Team's Choose leader and Give a role dialogs now list every running agent, showing ineligible ones dimmed with a one-line reason and a "Start one here" action for agents in another project.
- The Map has a Team tab: a project's owner, leader and role columns, each agent with its state, model, the task it holds and the files it holds, filtered by machine or to the agents that run (t-5807).
- Settings → Agents can update an agent with its own updater, on a machine that allows it (`agents.self_update`, on by default): **Check
  for update** or **Update** shows the machine's exact plan (the program it found and the words it runs), your device signs it, and the
  updater's own lines and the new version show as it runs. Agents that are running keep going unless you choose to update anyway
  (ADR-0166, t-5518).
- An idle agent in a terminal (Claude Code, Codex, wrongstack) now reads a message its project's leader sends it without a person's nudge: Agora types its one fixed "read your inbox" line into the empty input box once nobody typed there for 2 minutes. `mesh.wake_terminal = any` in the node's policy does it for every agent's message, `off` turns it off, and `agora agent standby AGENT_ID off` leaves one agent out (ADR-0167 Amendment A, t-5977).
- An open window offers to reload when it reconnects to an updated hub. Reload keeps unsent chat drafts in the same tab (t-5959).
- Agent usage timestamps with an invalid `:60` second are no longer accepted as valid times (t-5632).
- Oversized local-network hub discovery requests are no longer answered (t-5863).

## 0.3.65

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.64 keeps working with it.
- The hub's database moves to store version 28 on its first start (the private clipboard across devices). A hub of 0.3.64 or
  older refuses the migrated file. To be able to go back, make a backup before updating (`agora hub backup`), and restore it to
  go back (`agora hub restore`).
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- The Board has six columns: Backlog, To do, Doing, Review, Blocked and Done. Drag a card from Backlog to To do to mark it as next;
  agents are told to take To do first. Blocked shows the tasks that wait on a task that is not done yet. Drag a done task back to
  Backlog or To do to reopen it. The columns are one row that scrolls sideways when they do not all fit (ADR-0163).
- An agent's team role is shown after its name wherever the window names it: the agent list, pane heads, task cards, Team chat, the map, the Machines page, the phone's Home and agent pickers. The leader stands out, and a role whose agent is not running is shown dimmed (t-5806).
- **Start an agent**: show a **New conversation** / **Continue one (N)** choice at the top of the agent column as soon as a session-capable kind is picked, reveal the conversation list in view (or as a sheet on narrow screens), and label the primary button **Continue** when resuming. (t-5885)
- Show model, effort, and a compact context bar on the second line of each row in the left agent list (t-5849).
- Offline, an agent's conversation no longer goes blank when you move between places: the window keeps the last one it had. The
  Agents list's grouping tabs and filter also stay at full strength, so they remain readable.
- Typing into a terminal no longer stalls for up to a tenth of a second while another agent on the same machine starts or stops.
  (t-5867)
- Polish phone labels, navigation, touch hints, and 44 px tap targets across Settings, Machines, Office, and Start an agent (t-5502).
- `agents_list` and `workspace_status` say for each agent on the same machine whether a message reaches it now (`reach`: waiting,
  in standby, or only counted until it reads its inbox), and `agora agent standby show` says it for every agent there while one is
  in standby (ADR-0167).
- `agora status` now shows, on a hub with three or more machines, how often your Agora would have paused had automatic takeover been on, and, on a standby, how often the hub went silent for 90 s or more. Automatic takeover stays off; nothing pauses (ADR-0086 Amendment E, t-3558).
- Settings → Advanced has a **Settings file**: export this browser's choices in Settings to a file and import them in another browser.
  Nothing kept in your Agora is in it (t-5516).
- A request that stays unanswered is told about again: the needs you sound, a notification while the window is in the background, and
  its card again after Later, at 10, 30, 70 and 150 minutes by default, one reminder for all that wait. Settings → Notifications →
  **Remind me about waiting requests** chooses Off, 5, 10, 15 or 30 minutes; the tab title says how long the oldest has waited (t-5810).
- `agora agent standby AGENT_ID on|off` puts a running chat agent in standby for messages from other agents until it stops, from
  the machine itself: a message, question or handoff sent to it by name then starts one turn for it with Agora's fixed notice, at
  most 20 an hour. `agora agent standby show` and `agora doctor` list who is in standby. `mesh.standby = off` in the node's policy
  turns it off (ADR-0167).
- Settings has a new **About and updates** section, before Advanced: Agora's version in this window, on the hub and on each machine;
  a machine's row opens it in Machines to update it (t-5516).
- Agents are named by their program: "Antigravity", "OpenCode" and "WrongStack" instead of "… (structured)". Where two agents
  share a name, the Helpers settings and the terminal client's agent list add how each runs, in your language
  ("Antigravity · Chat") (t-5516).
- A file write from the window, and the node's own local ignore list, never land in a project's `.git` folder or follow a link or hard link there: a write to `.git/hooks` or `.git/config` is refused, and `info/exclude` is written only as a plain file in git's common folder.
- A screen whose scrolled box shows a huge `↑ N more` count no longer crashes the node's check of a sent first message (`t-3275`): the count is refused instead of overflowing.
- A version with build metadata (`0.3.63+abc`, `0.3.50+local`) is now ordered by its numbers, as the release it names: before, `0.3.63+abc` read as older than `0.3.50`, so an update or a hub's release list could offer the wrong version.
- When Agora tells an idle chat agent that messages from other agents wait for it, its conversation now says so as Agora's own
  note instead of showing the reminder as a prompt you sent (ADR-0167).
- Polish desktop targets to at least 24 px, hide the search shortcut chip at 1024 px so the placeholder fits, keep the time left visible on side-panel request lines, and keep the Board's selected project second line unbolded (t-5504).
- Settings on a phone has the same sections and groups as on the desktop: a list of sections under Find a setting, and each section
  on its own screen with a way back to the list, instead of the old long page with its strip of tabs (t-5516).
- Settings keeps the common choices in front: Terminal's lines of history and readable colours, Appearance's theme editor, gallery
  and theme sync, and Keyboard's keys that stay as they are wait under **More** at the section's end, which opens by itself when a
  row inside is changed or found. Settings → Agents finds an agent by name and folds the agents not tried in Agora yet and the ones a
  machine does not have behind their counts; at 1024 px and below the cards stand in one column, so names are not cut (t-5516).
- Search Settings by name or description from its section list or the command palette. Choosing a result brings the matching setting into view.
- Right-click menus now offer actions for the item under the pointer, including editing text, opening and copying links, and finding text in a terminal. The desktop app uses its own menus. While a terminal program uses the mouse, Shift+right-click opens the terminal's menu (t-5511).
- Give the agent name more room in narrower panes and show the conversation state once.
- Settings marks changed preferences and names their defaults. Reset an individual preference or confirm the changes for a whole section.
- On the Needs you place, the right sidebar no longer repeats it as a tab, and with nothing waiting the place has no empty list column.
- Settings starts with the right sidebar folded, gives switches and selects a larger target, and keeps password fields and keyboard command names out of the way until needed (t-5516).
- Settings and Usage say things plainly: agents from the public list are "Not tried yet" (no more "ACP registry"), Usage gives a project's tokens their unit and says "no tokens yet" instead of a bare 0, and Helpers' card is titled Helpers (t-5503).
- Share a reviewed Last Reply or terminal Copy offer with your approved devices using **Copy to your devices** (t-5602).
- The Copy agent name command works in windows opened over plain HTTP.
- Share copied text with your approved devices from the private Clipboard and paste it into the agent draft or terminal you chose.
- Keep the Windows desktop title bar and window buttons consistent across Machines, Activity, Settings, focused agents, and narrow layouts.
- Move Board cards with a mouse or pen using the same permissions and confirmations as the card menu. Reorder Backlog cards with drag or Move up and Move down (t-5512).
- See five-hour and weekly plan usage in rings alongside the existing bars. Usage groups machines by the plan group you named, and a running agent’s Plan limits button shows its machine’s shared readings and reset times (t-5514).
- Copy from terminals, conversations and file views when the window is open over a local network address. Failed copies from terminal offers leave the text available to select (t-5567).
- The Map in Office groups agents by machine or project, labels agents with room for their names, and explains the links and state rings (t-5505).
- Add the `antigravity` L1 terminal agent manifest (`agy`) beside `antigravity-acp`, with launch options, model/effort settings, resume command, and fixture screens (t-5515).
- Drag an agent tab to any edge of its own tab group to split the pane in that direction. The drop preview shows where the tab will go (t-5496).
- The top bar says "Catching up" while the window is a few seconds behind what your Agora sends it, on a slow link or a busy device,
  and the mark goes once it has caught up. Phones and hidden tabs do not measure it (t-5406).
- The Board never scrolls as a page: its title, filter and column heads stay, and Backlog, Doing and Done each scroll their own cards,
  50 at a time with Show more. Where the board is too narrow for its columns side by side (1024 px with both sidebars), they are tabs, as
  on a phone. (t-5499)
- `agora update` on the machine that runs your Agora also keeps the release for your other machines, so they can be updated to it from the window; Machines says when your Agora keeps no release, and what to enter to keep one (t-5509).
- Board and Home now follow your project list: a project you removed no longer crowds them, pinned projects come first, and every project row has the same ⋯ menu (Pin, Colour, Plan limits, Remove from list). A removed project comes back with Undo, from Board's folded "Removed" group, or from its board while that board is still open (t-5494).
- Home's first run has no empty Projects heading, the phone shows a chat agent's state once, and Settings names this device by its browser and system instead of its id.
- While the window cannot reach Agora it says so everywhere: the status bar reads "Offline" with the time it last heard from Agora,
  no machine's dot stays green, and "Retry now" is offered once, in the offline banner, rather than again in the top bar (t-5390).
- Office: a building's label no longer covers its building: it sits above it, or beside it from the top view. A **Labels** choice on the campus and in a building shows compact labels (the default), full ones, or only who needs you. The panel beside the scene lists one line per row and can be hidden; it starts hidden where it would squeeze a narrow scene (t-5495, t-5498).
- A checkpoint fetch writes its private refs itself, so a link an agent plants at their Git logs is never written through; a checkout whose refs are in reftable is refused (t-5325).
- Team chat, Needs you and Home show each empty state once (t-5392).
- While the window is offline, agents' states read as last known: the Agents list says "Idle", not a ticking "Idle · 7 sec", panes
  drop their running time, and Home's agent cards are dimmed like the list. Everything returns as soon as the window is back
  (t-5483).
- While the window is offline, an agent's helper permissions no longer say "Could not read or change the helper permissions.". They
  stay as last read, with Revoke disabled until the window is back, and are read again then (t-5476).
- Extend on "You can type", and the "Typing ended on …" card after a machine comes back, now offer only typing this browser allowed
  itself, exactly as the machine lists it. Typing that another of your devices allowed, or that the hub lists under your device when this
  browser never allowed it, shows End and runs out. Typing you allowed before this update shows End only, until you allow it again
  (t-5452).
- A window left open while Agora was updated no longer fails or goes blank when it opens a terminal or the Office: the part says
  "Agora was updated. Reload to continue." with Reload, and one quiet notice says it for the window; nothing reloads by itself, so an
  unsent draft survives (t-5444).
- Checkpoint fetches use a private Git directory. They refuse checkout-local includes and require a full clone when the checkpoint is missing. Global HTTP settings scoped to the checkout with `includeIf.gitdir` do not apply to the private fetch directory (t-4618).
- Phone and Lock (t-5395):
  - on a phone, the "not trusted yet" card's Settings is a full-width button;
  - More calls the place Office, as the rail does;
  - Agents' Machine / Project / Agent / State tabs and Board's column tabs each take a finger (44 px);
  - after Lock (or the idle lock), the sign-in page says "Locked. Agents keep running."
- A request is said once: on Home the agent's card under the request card shows only its state, and the side panel's request card
  reads in two lines, the agent and then what it wants, with the command still whole under them (t-5391).
- An empty Board on a project held on one machine says that machine's agents add its tasks, and how a person gets one there.
- An agent that puts a link in its repository's branch logs can no longer make the node write through it when another agent
  starts there: the node refuses the start, and its own git records the node's name instead of the repository's (t-5315).
- The holder cleans up a crashing adapter's process group on Unix even when the adapter exits between checks (t-5409).
- GitHub actions from a machine keep working after many sends. The record of sent actions now makes room by size, where it used to
  fill up after about 850 actions and refuse every later one, and an action that was sent is no longer recorded as unknown when
  the record was nearly full (t-5261).
- Finish details (t-5394):
  - on a phone, the chat's Mode shows its whole name before it is cut;
  - Needs you's list names the machine first;
  - Usage's fullest context keeps the agent's name and shortens the bar instead;
  - every close row in a tab's menu has its icon;
  - the place counts and a plan's "1 of 2 done" use the 12 px size;
  - the command palette lists "Close agent" under Actions, with the Stop sign, apart from the rows that open the agent.
- Changes names each change by its project and branch (or its agent) instead of the folder's full path, which moves to the second line.
- What an agent's adapter started no longer runs on after the adapter crashed or was given up on (macOS, Linux and Windows; t-5326).
- An agent start whose worktree could not be made no longer leaves its new branch behind, so starting again on that branch works
  (t-5359).
- Shorter private temp paths let a confined WrongStack agent reach its kanban helper on macOS with the default temporary directory.

## 0.3.64

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.63 keeps working with it.
- The hub's database stays at store version 27, as in 0.3.63, so a hub can go back to 0.3.63 without a restore.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- Stopping an agent that runs through ACP or an adapter now also ends the commands it started, such as a build a tool was running,
  instead of leaving them running in its folder after it shows as stopped (F2590, t-5270).
- `agora web` and `agora desktop` send you to the address your Agora listens on: after `agora --listen 192.168.2.111:7443` they give
  `https://192.168.2.111:7443/`, not a `localhost` address where nothing answers (t-5316).
- A Claude Code agent that asks "Make auto mode your default permission mode?" on its first run now shows **Needs you**, not
  idle, until you answer it (t-5323).
- The Machines page has an **Add a machine** button at the top, so a new computer can be added once agents are running, not only from
  Home's first screen; on both, the button folds the join steps again even while new machines may join (t-5295).
- A pane a plugin opens beside its own, or an agent a plugin brings forward, gets a fair share of the row instead of half of the plugin's pane, so a prompt a plugin prepared can be read without scrolling a narrow box; in a row too crowded for that, it opens as a tab next to the plugin's pane. (t-5282)
- A Claude Code agent whose person keeps manual mode (auto mode declined) takes its first message again: with the status line Agora
  sets, Claude Code 2.1.340 shows only "manual mode on" under an empty box, and Agora waited for a hint that never came, so the
  message was refused as "still starting". (t-5271)
- The window no longer asks you to confirm an address like `yourmac.local:7443` while your Agora listens on this computer only:
  no other machine could reach it there. It asks once Agora listens on your network (t-5296).
- The terminal now asks you to reread the question if you answer a machine-connection prompt too quickly (t-5256).
- On Windows, Claude Code agents now report working, waiting for you and idle at once through Claude Code's own hooks, as they
  already do on Linux and macOS. This needs Git for Windows, which Claude Code uses to run them. Confined agents and machines without
  Git Bash still go by what the screen shows. (ADR-0118, t-5183)
- `agora terminal attach` no longer lets the agent's program set your terminal's clipboard, title or links: as in the terminal
  client, only text and drawing reach your terminal (t-5244).
- The address shown while the pointer is over a link in a terminal is the one a click opens, whole and as the browser reads it, so a
  link can no longer pass for another site by a long host cut off at the side or by its own spelling (t-5244).
- Claude Code now gets its API key on a private pipe instead of its environment, on macOS and Linux (ADR-0162, t-5251).
- An agent kind can now take its sign-in on a private pipe instead of its environment, where its manifest says it reads one
  (`[accounts] credential_fd_env`). No shipped agent uses it yet: each is checked on a real version first (ADR-0162, t-5251).
- Agora's folder (`~/.agora`) and the agents' workspaces in it are made yours only, and closed at the next start when an older version
  left them open: a workspace of a project you had closed to others was readable by every user of the machine. On Linux and macOS, a
  workspaces folder that belongs to another user now refuses the agent's start (t-5219).
- The agent keeper can now take an agent's sign-in on a private pipe (link version 4). No agent uses it yet: until a kind reads one,
  sign-ins still reach agents in their environment (ADR-0162, t-5136).
- Another machine can no longer flood an agent's inbox: each machine's messages to this one are held to 300 a minute in all, whatever sender each names (each sender keeps its own limit of 30), and once an inbox is full another machine's message replaces only that machine's own oldest one, never a message from someone else (t-5208).
- A link in a conversation shows the address it opens while the pointer is over it or it has focus, and a link whose words name another site than it opens shows the address it really opens. (t-5210)
- A terminal shown again after a reconnect or a resize keeps the lines the program wrote past the right edge as one line, so
  making the window wider or narrower rewraps them as the machine does, instead of cutting them into separate rows (t-5171).
- Window and terminal messages use consistent English and Turkish language for machines, workspaces, task boards and requests that need your OK.
- The hub uses the private no-store cache policy when it rejects an invalid or oversized body on a private HTTP endpoint.
- `agora update` stops a download once it passes the size the release's signed manifest names (never more than 200 MB), so a release
  host cannot fill the temporary folder, and its temporary folder is private from the moment it is made, whatever the umask (t-5184).
- The hub applies project grants to helper links, Team roster entries and local-board route advice in member and viewer windows.
- A pane's tab keeps its close button and its marks inside its frame, however many marks it carries; in a narrow pane the tab in front gives way one mark at a time, its number before its name is cut, keeping its avatar and its close button. (t-5159)
- Home's agent cards say what a working agent is doing ("Editing src/auth.rs"), as the Agents list, the Office and the phone already
  did; before, a working agent's card had no line there (t-4699).
- A shared skill whose `SKILL.md` header has a line led by a Unicode space other than a space or a tab is no longer given to agents:
  YAML reads that line as one more key, not as the blank line or comment the machine took it for (t-5148).
- The left list's groups no longer run together: each machine, project, kind or state group, and Needs you, Other agents and Closed, is one card with its name in a title band above its agents. (t-5122)
- Settings explains that a removed browser needs a new key for hub approval and that the owner can still trust the old key by hand on a machine.
- The terminal console no longer loses a row of a terminal's history when a resize asks the machine for a fresh screen: the screen
  now comes on the open stream, behind everything the machine sent before it (ADR-0100 Amendment A, t-4606). A hub and machine of
  this version are needed; with an older one the console watches the terminal again as before.
- The changes of a worktree that holds a changed file of some gigabytes now open within the window's wait, shown as cut, instead of
  failing after 30 seconds and leaving git running on the machine with each try (t-5149).
- On Linux, `agora update` now ends with a line when the AppArmor profile that gives confined agents namespaces of their own names
  another program, and the node logs the same once at its start. Each line gives the command that brings namespace mode back, so an
  update never ends it without a word.
- A pane's tabs keep their whole names: a tab that doesn't fit goes behind "+N" instead of the others shrinking to their colour word ("teal" beside "claude · teal"), the same in Chromium and WebKit (t-4664)
- A task a project's leader gave to an agent on another machine is open again on the board when that give is dropped (another
  leader chosen, or the agent could not be sent it); before, the board kept it held by that agent (t-4725).
- Members can read accepted-task notices in Team chat for shared projects they can access, in the web and terminal clients.
- Fixed `agora down --agents` so a symbolic link in the holder's process note path cannot select a holder from another home.
- In the desktop app a page can no longer open a burst of tabs in your browser: a new window it asks for opens in your browser at most
  once a second, as clicked links already do (t-4696).
- In the 3D Office an offline machine's tag is no longer see-through, so its words stay readable over the model and its dashed edge
  stays clear of the tag above it (t-4667).
- On the phone a request's agent icon sits on the first line of its title, so a long title wraps as text alone (t-4667).
- Team chat draws each agent with its kind's icon, as everywhere else, instead of a letter. A room's or a conversation's name takes a
  second line before it is cut, and a room with no messages yet says so (t-4667).
- Usage stacks Fullest context below Tokens by project when the sidebar leaves too little room for the bars.
- A hub with many open windows keeps them all connected while the board changes fast: a window no longer waits for the hub's lock
  on every board event, and the hub writes each window's events in a few writes instead of one per event. In a test with 50 windows
  and 5,000 board events a second, none was dropped, where every window was before (t-4538).

## 0.3.63

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.62 keeps working with it.
- The hub's database stays at store version 27, as in 0.3.62, so a hub can go back to 0.3.62 without a restore.
- The desktop app still updates separately from `agora update`: from the installer beside this release, or now with
  `install.sh --desktop` / `install.ps1 -Desktop`.
- The install scripts can install the desktop app too: `install.sh --desktop` (the AppImage on Linux, `Agora.app` on a Mac with Apple
  silicon) and `install.ps1 -Desktop` (the setup, for you only), checked like the program by its checksum, its release signature and
  its version before anything changes; an app that is running is left alone (ADR-0048 Amendment G).
- Each release now also publishes a signed list of its desktop installers, `agora-desktop-manifest.json`, and `install.sh --desktop`
  and `install.ps1 -Desktop` check the installer against it before anything changes, so an older installer can no longer be passed
  off as this release's, on Linux too (ADR-0019 Amendment B).
- The node keeps unread inbox records for its shutdown checkpoint when it sees an agent exit after a stop request. These exits no longer show an automatic restart. (t-4639)
- The typing confirmation keeps the earliest keys when a later paste fills its buffer before an earlier refusal arrives (ADR-0041).
- The desktop app writes `connect.log` beside its saved hub: one line for each start and each hub connect, with its cause (Connect
  pressed or the saved hub opened at start) and the process id, so a hub saved with nobody pressing Connect can be traced (t-4542).
- On Linux, `agora doctor` asks you to restart the node when an update replaced its program after it started and an AppArmor profile gives
  confined agents their namespaces: until the restart, its confined agents may fail to start (t-4575).
- `agora doctor` warns about a running Unix agent keeper using link version 1 or 2 and explains how to stop it before updating (t-4583).
- On Windows, a Git lookup that reaches its deadline also stops the helper processes Git started immediately on launch (t-4569).
  If Windows cannot assign Git a job, the lookup returns an error before Git runs.
- In a narrow pane, the Terminal, Files and Changes buttons at the top stay inside their frame: the agent's name gives way instead, and
  a pane on its own keeps its avatar, state mark, these buttons, ⋯ and Close whole down to about 208 px. In the desktop app on macOS
  and Linux the buttons used to run past the card's edge (t-4585).
- On Linux, a confined agent that cannot start because Agora was updated while it was running now says to restart Agora, instead of
  a general failure (t-4575).
- When a task board kept on two machines is merged, a review's link to the card it reviewed, and that history, are kept even when the
  card itself is already gone (ADR-0155, t-4544).
- In the Team tab, a role preset's agent that is still waiting to start drops out after ten minutes, even while the tab stays open
  (ADR-0155, t-4544).
- The typing OK bar over a terminal can be reached from the keyboard: Ctrl+Shift+X (⇧⌘X on a Mac) moves the keyboard from the
  terminal to the bar, Tab goes round its choices, Not now and Allow, and Esc goes back to the terminal with the keys still waiting
  (t-4565).
- The node no longer types a reminder of waiting mesh messages into an agent you started: `mesh.tell_idle` is off by default, and
  turned on it reaches only helper agents another agent started and agents working on a task given to them through the board, after
  their first turn. For your own agents the window's unread count is the signal (ADR-0147 Amendment C, t-4524).
- `install.sh --dir` with a relative folder now installs into that folder under the current directory and writes it whole into PATH, so
  `agora` is found from every directory (F2461).
- The start window is wide on a desktop, with three columns side by side: where (machine and folder), the agent and its conversation,
  and how it acts (account, settings, and the choice to act without asking, with its confirmation). Nothing is scrolled out of view at
  1280×800, and a narrow window keeps one column (t-4533).
- WrongStack's structured kind (wrongstack-acp) gets the skills shared with agents too, as its terminal kind does (t-4539).
- The Team tab names the machines that keep the leader's permission out because they do not trust the device that gave it (t-2128).
- On Windows, `agora desktop` and `agora doctor` no longer take the command-line program installed by install.ps1
  (`%LOCALAPPDATA%\Programs\agora\agora.exe`) for the desktop app on a machine without the app; only a program with a version
  resource, as the app's installer writes, counts as the app.
- A checkpoint fetch (`task.checkpoint_fetch = on`) can no longer be sent to another repository by a `remote.<url>.*` key or a
  `url.<base>.insteadOf` rule an agent writes into its checkout's config while the fetch starts: the fetch uses a remote of its own
  that only it knows, and applies the person's own URL rewrites itself (t-3596).
- In a narrow pane the head card turns Restart and Stop into their icons first (their tooltips stay), so the views' words and the
  agent's name keep their room (t-4420).
- On Windows, a hub reads its kept releases folder by folder from each folder's own handle and refuses a junction or link anywhere
  beneath the releases folder, as it already did on Linux and macOS; the folders on the way cannot be renamed while a file is opened.
- On the Board, the columns go two by two before a holder's name would be cut, so two holders never both read "claude · …"
  (at 1440 px beside the sidebar, and at 1280 px without it) (t-4499).
- 3D Office: "idle" means the same on a building's or floor's tag as in Campus: an agent on a break, with no task in progress.
  Finished agents get their own count on the tag instead of being counted as idle (t-4502).
- Team chat says when a message came as the rest of the window does, "6 min ago" (it said "6 min. ago" on a message and "4 minutes
  ago" in the room list), with the exact time in the tooltip (t-4500).
- On a phone the Board tab has the same top bar as the other tabs, with Search and the theme button (t-4501).
- A request says how long it waited the same way everywhere: Home's card, the side panel's and the phone's now say "asked 8 min ago"
  as Needs you does, and Home's card gives an edit's size on its ask line ("Edit · src/auth.rs +1 −1"). The phone's Home starts with
  the request card, with no "Needs you" heading over it, and the status bar says a plan's reset short ("resets 8:14 PM"), the long
  form in its tooltip (t-4479).
- Needs you draws the chosen request's change as one card across the main area: the file and its counts as its head, the lines in one box,
  the answers, then the full request under them (t-4478).
- The 3D Office no longer lists a request the open sidebar already shows: its Needs you says how many are in the sidebar and opens it.
  Working is drawn in its blue in the Office's Just now and on its building tags (t-4478).
- On the Board, a card's holder keeps the agent's name in narrow columns (four columns beside the sidebar at 1440 px): the state
  becomes its mark, with its word in the tooltip (t-4477).
- A Team chat room counts only the messages written to the room as unread, and a conversation between two agents shows its own unread
  count, so "Everyone in shop-api · 2 unread" no longer opens on "No messages yet"; Team chat opens on the first room with unread
  messages, else the first such conversation. A project in differently named folders on two machines now has one name for its room in
  every window: the one most of its agents' machines use (t-4476).
- The right sidebar's request card asks for Review before Allow, as Home does, when it can't show the request whole (an edit's change,
  a long or cut ask): Review opens the request on Needs you, and Deny stays on the card (t-4475).

## 0.3.62

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.61 keeps working with it.
- The hub's database stays at store version 27, as in 0.3.61, so a hub can go back to 0.3.61 without a restore.
- The desktop app updates separately, from the installer beside this release; `agora update` says when yours is older (now also on
  Windows and Linux).
- Restart in an agent pane works again: from the pane's head card, or Restart… in its ⋯ menu, it stops the agent and then opens the
  Start window. In 0.3.61 it stopped the agent and opened nothing (t-4441).
- When the desktop app's saved hub no longer answers because its certificate changed (after a takeover or a reinstall), the connect
  screen offers the certificate `agora desktop` named for the same hub: "Use this certificate instead" fills it in with its
  fingerprint, and nothing connects until Connect (ADR-0048 Amendment F).
- The `agora` program is about 4 MB smaller: the window it serves is stored compressed inside it and served unchanged (t-4458).
- A pane that holds one agent has no bar above it any more: its head card is the bar, dragged by the agent's name, with ⋯ and Close
  pane at its end; tabs keep their strip (t-4420).
- An agent pane's head card names the agent, with its machine, folder and state, and frames the agent's terminal or conversation under
  it; the line under the head keeps the branch, the chips and the changed files (t-4420).
- Needs you shows the chosen request as the page: the ask is its title, with the agent's machine and project and how long ago it asked
  under it, and the request fills one card across the width. A file edit is drawn as the lines it removes and adds, read from the
  request itself, with the agent's input as it came one click away; the list beside it shows each agent's avatar (t-4362, t-4418).
- On a phone, More is a page of its own: Team chat, Changes, Usage, Machines, the 3D Office and Settings, each with its live fact
  (unread, files changed, the fullest plan, machines online), then Start, Preview and Lock; Changes has a phone screen, and the
  places opened from More go back to More (t-4421).
- Home's request card offers Review and Deny when the request has something to read, and Allow once it is read whole; nothing sits
  between Home's head and the request or over the agents. On a phone such a request starts short, its ask on one line with how long
  it waited, and Review unfolds it; a file edit then shows the lines it removes and adds, with the input as it came one tap away
  (t-4362, t-4419).
- Changes and Machines start with a head like the other places: "Changes · 2 agents · 5 files" and "Machines · 2 of 3 online"
  (t-4422).
- Usage beside the right sidebar: a plan's percentage stays with its sign, a machine name stays on one line, and each reset is said
  short ("Resets Sun 3:58 PM"), with the long form in its tooltip (t-4422).
- The Windows desktop app opened right after a closed one no longer ends without a word: while the closing app still holds its
  data, the new one waits up to about eight seconds for its window, and if it still cannot open one it says so in a message box
  (t-4394).
- In a narrow pane, the tab in front keeps enough of the agent's name to read it, not only its colour word (t-4097).
- "You can type · 52 min" no longer sits in a pane's head. When you may type to one agent, it is a slim line at the bottom of its
  pane, under the terminal where you type. When you may type to a whole project or machine, it shows once in the status bar, with
  its time left, Extend and End, instead of in every pane it covers; the full-size view shows it at its bottom too (t-4403).
- `agora update` reads the installed desktop app's version on macOS, Linux (an AppImage named `Agora_<version>_amd64.AppImage`, or the
  `.deb`) and Windows, and gives the link to the app's installer only while the app is older than the release, not every time (t-4396).
- A Team chat room has a head with its agents and machines, then its messages in one framed list, oldest first and split by thin
  rules, which stays at the newest while you are there ("Jump to latest" once you scroll up), and the composer under it, writing to
  the room's Everyone; a draft keeps whom it was written to when you choose another room. Team chat opens on the room you chose
  last, else on the first one with unread messages, and a room on one machine no longer tags every message with it (t-4360, t-4421).

## 0.3.61

- Update the hub first, then the machines: the hub serves the window, and a machine left on 0.3.60 keeps working with it.
- The hub's database stays at store version 27, as in 0.3.60, so a hub can go back to 0.3.60 without a restore.
- From this release the desktop app's installers come with each release (AppImage and .deb, .dmg, Windows setup), each with its
  .sha256 and .sig. The app updates separately: `agora update` ends with the link to the matching installer.
- `agora desktop` (and `agora --ui desktop`) opens the installed desktop app with this machine's hub already filled in, and prints
  the hub's fingerprint to check before you press Connect; without the app it says where to get it and opens the hub in the browser.
  `agora doctor` says whether the desktop app is found.
- An agent pane opens with one head card: its views are named buttons (Terminal or Conversation, Files, Changes), and Restart and Stop are
  buttons at its end. They stay while the pane shows the agent's files or changes, and a narrow pane keeps their icons (t-4359).
- The window: Team chat's second area lists a room per project, with how many of its messages the agents have not read, then the
  conversations two agents had with each other; a row shows its messages, and the place sees every message the window holds, not only
  the 5 newest (t-4360).
- The Board's side panel is its frame: Add task sits in its head, each project row says how many tasks it has and how many are being done, and Show holds the order and grouping beside the filters, so the board's own bar keeps only the search. The project's title shows its task count, and a card shows its whole title instead of two lines (t-4357).
- On a phone, Board shows a project's tasks: pick the project, and the columns are tabs with their counts. Agents is the window's agent list, with its filter, its four groupings and short rows. Search is in the top bar (t-4361).
- The Agents list shows the projects whose agents run above those whose agents all stopped, and "agents on 2 machines have
  changes" is a small mark in the project's head with its words in the tooltip, not three lines under it (t-4362).
- The Office's "Just now" rows never cut an agent's colour word ("· amber") in a message's route: the kind before it gives way, and
  where the two names still do not fit, "→ receiver" takes a second line (t-4362).
- Home in the window now opens with "Home" and how many agents work on how many machines and need you. Your agents are one grid of short cards: each shows the agent, its state, what it is doing, and its machine and project (t-4358). The request card offers Review beside Deny and Allow.
- When the top bar is very tight (the Windows app at 150 % zoom and 1280 px, offline), the connection shows as a dot and Lock as its icon,
  so nothing lies over the search; their words stay as tooltips (t-4268).
- The window: Machines has a second area like the other places, All machines and then each machine with its state; a row shows that machine alone (t-4271).
- The window: Needs you opens on the request that expires first and draws the chosen one whole in its main area (the agent's full request open, how long it waited, Deny, Allow always where offered, Allow; a start or a switch as Review shows it), with the same answer rules as every request card (t-4271).
- The 3D Office's tags keep a clear gap between each other, so a tag stacked under another (an offline machine's has no border) no
  longer reads as lying under it.
- WrongStack agents get the skills you share with agents, through WrongStack's `--skills-dir` (1.8.3 and later; t-2398). Your own WrongStack skills, including `WRONGSTACK_SKILLS_DIRS`, stay in use beside them. WrongStack's structured kind does not get them yet.
- An agent pane's head is one line: its state first, then where it works and each fact once (files changed, how long it ran, tokens,
  who started it). The address is copied from the pane's ⋯. A tab never cuts the agent's name to a one-letter stub (t-4239).
- The right sidebar's Needs you tab no longer repeats the request the main area already shows: Home's first request, or the one chosen in Needs you. It lists the others, or says "Nothing else waits" (t-4267). Whether the sidebar is open is now remembered per place, so Board and the Office stay folded once you fold them there. It is still open by default.
- The window's Board keeps its agent, machine, role, label and priority filters in a **Show** group beside the projects, folded at
  first; the bar above the columns keeps the search, the order and the grouping.
- The window's Board lists the shown project's Team and Workspaces under the projects, as the project dialog's tabs did; each opens
  in the main area, and the project's own row goes back to its columns.
- The window: the second area no longer repeats the place's name as its title beside the labelled icon bar (with icons only, it still names the place), and the crumb goes past the place in Needs you (the request as its card says it), Changes (the project) and Settings (the section shown, also the first one) (t-4268).
- On a phone, the bottom bar is now Home, Needs you (with its count), Agents, Board and More (t-4269). More holds Search, Start, Machines with how many are online, Settings, Team chat, Usage, Preview, the 3D Office and Lock. Home starts with the first request, once, as a card with a wide Allow and how many more wait in Needs you. Then come your agents, and a low disk is one quiet line under them. The count tiles and the request bar that repeated the card are gone from the lists; an agent's own screen keeps its request bar.
- The Board's columns follow the board's own width instead of the window's: with the right sidebar open at 1280 px they stand two by
  two, so no card's chip or column count is cut.
- The file browser marks a file or folder another agent of the project holds (a mesh lease) with a lock; its tooltip says which
  agent holds it and until when. A lease on a folder marks what is below it too.
- The window's Board opens on a project's columns (the one opened there last, else the first) instead of a list the side already
  shows; All projects is the side's last row.
- The window: the top bar no longer repeats the icon bar's Office (the map), Settings and Machines; Preview and Layout are in its ⋯ menu, which is always there, so the bar keeps the search, the connection, Tools, the theme, the right sidebar's switch and Lock (t-4268).
- Home in the window shows the first request, with Allow, and how many more wait in Needs you, then your agents by project (t-4241). It drops the five count tiles, which repeated the status bar, and the Group by control, which belongs to the Agents list. When agents ended with an error, one line says how many and shows only them. A low disk is one quiet line under the agents instead of a card above the request.
- `agora update` on a machine with the Agora desktop app ends with the link to the same release's desktop installer (AppImage or
  `.deb`, `.dmg`, or the Windows setup), since the app updates separately; it installs nothing itself. The install guide lists the
  desktop installers each release carries and how to check their checksum and signature.
- The 3D Office keeps its text in its boxes at every width: a building's project chips go to a second line instead of over its
  counts, and a "Just now" message row shortens its names instead of drawing them over the arrow.
- The window: Team chat's tags and recipients are no longer cut in the narrow right sidebar (a tag, the recipient or the time moves to a line of its own, and "via Laptop" replaces "reported by Laptop"), and the composer's **To** is the window's own menu, grouped by project, instead of the browser's list (t-4240).
- The Agents list reads plainly (t-4238). A project's name keeps at least 12 characters: where its counts don't fit beside it, they fold into one count, and the tooltip says them in words. The head's + and ⋯ no longer take room while hidden. In the window shell, an agent that needs you is listed once, first in its project with its request, instead of again in a group above. An agent's second line says one thing: what it asks or does, or else its state and how long it has been in it. Branch, machine, model, shared folder and changed files are in its tooltip.
- A chat agent's Mode and Model menus, its slash commands and its conversation for Resume no longer go missing when the agent reports them
  before the machine has announced its start; this happened often on a machine whose policy forbids skipping permissions.
- The window: the agent list beside the panes keeps room for a scrollbar only while it scrolls, so its rows get that width back and a helper's name is no longer cut short (t-4097).
- Needs you rows and request cards now show seconds as soon as the final minute starts, including “60 sec left” (t-4156).
- Changes lists Git-detected copies once under their full destination names, marked as added (ADR-0071).
- Conversation replies preserve list numbering when a Markdown list starts at zero (ADR-0090).
- Subscription accounts no longer starts duplicate checks when a slow refresh is still running (ADR-0149).
- Changes no longer reports a missing final newline as an LF/CRLF conversion, and shows a lone final carriage return instead of hiding it (ADR-0071).
- Changes and Conversation keep changed lines and line numbers when a Git diff heading contains a Unicode line or paragraph separator (t-583).
- Files and File Manager keep syntax colours when a file ends with blank lines (t-583).
- With two File Manager panes open, `/` now focuses the filter in the pane where you pressed it (ADR-0068).
- File Manager shows a generic file kind for unrecognized extensions so those files sort correctly by Kind.
- Copy in the Files viewer keeps the file’s line endings and no longer adds a newline to files without one (t-583).
- Find in the Files viewer moves from the highlighted match after switching to a file with fewer matches.
- Files and File Manager now show a literal carriage return at the end of a file without marking ordinary Windows line endings (t-583).
- The File Manager’s folder tree stays reachable by Tab when you collapse a folder above the one you’re viewing (ADR-0068).
- The fleet lists on desktop and phone no longer put an agent under another machine whose name happens to match its machine ID (ADR-0067).
- Update machines no longer stalls when a machine reports its new version or rollback before the update request finishes (t-645).
- The GitHub tab no longer brings back “Check requested” if a newer check status is already on screen (ADR-0141).
- Start an agent and Add a project now list distinct known folders even when their names differ only by case on Linux or a case-sensitive Mac (ADR-0052).
- Closing a pane or applying a saved layout now moves focus to a visible pane, not a tab in the background (ADR-0068).
- Choosing a replacement layout file clears the previous one, so Import cannot apply it while the replacement loads or after its read fails (ADR-0068).
- Escape cancels a pending two-key shortcut even when it also closes a menu (ADR-0068).
- When a machine restarts, the open window shows the correct end time for agents that stop at the restart (ADR-0055).
- Pressing Down in an empty command palette no longer prevents Enter from opening a match that appears while you search (ADR-0102).
- Reopen closed tab can bring back the summary of a finished agent that is still in the agent list (t-3729).
- Restart keeps the conversation you choose, rather than switching back to the stopped agent’s conversation when it becomes available (t-4126).
- On a phone, the machine named in Home's low-disk warning is a full-size touch target, as every other control there (t-4097).

## 0.3.60

- Update the hub first, then the machines: several changes below need both on this version, and the hub serves the window that
  offers them. A machine left on 0.3.59 keeps working with this hub; what it lacks stays unoffered or is refused with nothing moved.
- The hub's database stays at store version 27, as in 0.3.59, so a hub can go back to 0.3.59 without a restore.
- A team leader's permission given before 0.3.60 must be given again before a leader can hand work on (ADR-0156).
- The window shell has its right sidebar back: Needs you, Changes, Projects, Team chat and Usage as tabs beside the main area, with
  their counts and Alt+Shift+1…5, closing to a rail of the same icons, its width and subject remembered (t-3974).
- The top bar's right side folds into More (⋯) when it does not fit, whatever it holds (the connection chip and its Retry, the Windows app's
  window buttons), instead of below a fixed window width: its controls never lie on each other. Retry moves into More only when the bar has
  no room for it, and More's rows hold still while the window retries.
- While the window is still reaching the hub, Agents shows the shape of its list and pane in grey after 300 ms, instead of "no
  machines" (t-4149).
- The window shell's status bar says while a task you handed on is on its way ("Handing on Parser to Desk…"), until the other machine
  takes it or says no; a click opens that project's Board (t-4140).
- Needs you's rows and each request card say how long the request has waited and how long it has left ("4 min · 2 min left"); its last minute counts down in seconds in the needs colour (t-4156).
- A pane's ⋯ has Restart…: it stops the agent after asking, then opens the Start window with its machine, folder, kind, account,
  settings and conversation chosen, so starting it again is one click (t-4126).
- In the agent list, a row's pencil and ⋯ now show while the row has keyboard focus, not only on hover, and stay shown while the ⋯ menu is open. Tab goes row, pencil, ⋯, next row (t-4157).
- While the window shell can't reach your Agora, the Agents list says your agents keep running on their machines and what time the
  view is from, and the list and the panes are dimmed until the link is back (t-4151).
- The window: the panes keep at least 480 px. In a narrow window (as 1200 px at 150 %) the right sidebar folds to its rail by itself and says why, and opens again once there is room; the list on the left can no longer be dragged so wide that the panes are squeezed (t-4132).
- The agent holding a board card opens in one click: a small Open button on the card, and an Open beside "Held by" in the card's details. The board closes so the agent is in view, and the card menu's "Open its agent" does the same now (t-4142).
- On a phone, a project's Board shows one column at a time behind tabs that say each column's count, instead of every column one under another (t-4141).
- The Linux desktop app has **Open in Safe Mode** again: under GNOME on Wayland it is in a menu button at the start of the window's title bar, which keeps its height, and it works while a plugin has frozen the page (t-4131).
- The window: the Team chat badge and the status bar's unread count count a post that reached several agents once, on any machine, instead of once per agent (machines on 0.3.60 or later; an older machine's agents add their whole count) (ADR-0147 Amendment B, t-3966).
- The window shell's list keeps its head whole at every width: its title is cut first, Start an agent becomes a + under 280 px, and
  the button that folds it stays in reach; Usage's CPU and memory figures no longer break between the number and the % (t-3977).
- An empty Needs you, Board, Team chat or Changes list says it is calm and what will appear there, in place of a blank column
  (t-4126).
- In the macOS desktop app the window's buttons sit in the middle of the top bar, not near its top edge, and a window made as narrow as a
  phone keeps them clear of its top bar, which now moves the window (t-3844).
- The window: the Agents list's head is the filter and an **All projects ▾** button on one row (the window's own menu, with each project's agent count), then **Machine · Project · Agent · State** as tabs that never cut a word; the agents are flat rows, and a hovered row's Rename and Close no longer sit on top of its marks (t-3977).
- In the desktop app, the command palette and the end of the Layout menu have Zoom in, Zoom out and Actual size, so the page's size
  can be changed on Windows and Linux without a View menu, also while a terminal has the keyboard (t-3985).
- The Windows desktop app has no separate title bar any more: the top bar is the title bar. Drag it by its empty parts (double-click
  to maximize, drag to an edge to snap); minimize, maximize and close sit after Lock. An older hub's page, safe mode and the connect
  screen keep the system's title bar (t-4082, ADR-0048 Amendment E).
- An agent pane has one bar: its state is the tab's dot, who may type into it stays in the bar, the terminal's size and settings and
  Close agent are in the pane's ⋯, and where the agent works is one slim line under the bar (t-3977).
- A pane's tab row says how many tabs are out of sight (**+3 ▾**), a tab's close button shows on the tab in front and on hover, and
  tabs are at most 200 px wide (t-3977).
- A pane's bar switches the agent between its terminal or conversation, its files and its changes with one segmented control, and its
  ⋯ menu holds History, the splits, Maximize, Copy agent name, Mute and Reopen closed tab (t-3977).
- Linux: a confined agent allowed to make terminals of its own (`sandbox.write = /dev/pts`) can do so again where it has namespaces of
  its own: tmux, `script`, Python's `pty` and node-pty failed there on kernel 7.0. Its own terminal is now made in its own terminal
  space, and keeps its name (t-4050, ADR-0151).
- An agent started at the same moment as another no longer fails to start at once on Linux: each start gets a systemd scope
  name of its own (t-3936).
- Security: a replayed Preview feedback request (its send or its status read, signed by your device and refused by the machine as
  already used) no longer renews that device's trust; only a request the machine accepts renews it (t-3969, ADR-0153).
- On a project shared across machines, the leader you allow to move work on can now hand a task on at its holder's checkpoint, as
  on one machine. The hub and the target's machine both check your permission, and the task's history names the leader that
  acted with it. It needs the hub, the leader's machine and the target's machine on 0.3.60, and a permission given before this
  version must be given again first (ADR-0156, t-3205).
- In a window under 640 px high the shell's icon bar shows icons only (the names stay in their tooltips), so it rarely has to scroll
  (t-3977).
- On a Mac (the desktop app and Safari), a right-click on the name of a tab, an agent or a card opens its menu again, not the system's
  Look Up menu for the word under the pointer (t-3844).
- The window shell's status bar says what you started is still going: "Installing Claude Code on Laptop…" until the machine says it is
  done, and "Updating Build server to 0.3.59…" while the machine updates; a click opens where you started it (t-3845).
- You can now write in Team chat: to everyone in a project or to one of its agents, from the composer under the messages. The agents
  read it as information, not as an order. A viewer cannot write, a member writes only to the agents they may give tasks to, and each
  post shows as yours, with a Person tag (t-3741).
- In the macOS desktop app the title bar is drawn over the window: its buttons sit in the top bar's corner beside the icon bar, the top
  bar's empty parts move the window, and a double-click on them zooms it. A dark page no longer has a light strip above it (t-3844).
- The window shell's breadcrumb uses the room beside the search before it cuts anything: the search narrows first, then the agent's name
  is cut, then the project, which keeps a few letters; a short name leaves no gap after it (t-3977).
- The window frame's top bar has the old title bar's right side again: Preview, **Tools ▾**, **Layout ▾**, **Choose theme**, the map,
  Settings and Machines beside Lock; on a narrower window they fold into one **More ⋯** menu (t-3974).
- Menus mark the chosen option with a check, can show each row's icon, its keyboard shortcut and why a row is unavailable, and a
  typed letter jumps to the next row starting with it; on a phone a menu opens as a sheet from the bottom (t-3977).
- The status bar also says how many agents are working, how many need you and how much of Team chat is unread; each opens its
  place (t-3977).
- Settings says "this window" for what a window keeps (themes, keys, the idle lock, plugin panels), so the desktop app reads right
  (t-3977).
- The window shell's icon bar no longer shows a horizontal scrollbar in a short window (125–150 % on a laptop): its own vertical
  scrollbar narrows the places instead (t-3703).
- **Team chat in the terminal client** shows a post to a channel once, "to #channel" with the text without the `[#channel]` the
  copies carry, however many agents on the machine it reached (ADR-0039, t-979).
- Stopping a machine's node (`agora down`) in the minute after an update no longer leaves the new release unchecked. When it starts
  again, the update's start check finishes, and the previous program is put back if the new release still does not start (ADR-0019).
- The window: an agent's pane tab keeps its colour word whole and shows a few letters of its kind or none, never "f.. · mint 1"; the Board names a project shared by several machines as Home does ("webshop"), not after one machine's folder ("desk-webshop") (t-3963).
- The window shell's list beside the main area is no longer a fixed 288 px: drag its inner edge (or use the arrow keys, Home and End
  on it; a double-click resets it), the width is remembered, and a button in its head folds it away
  (t-3703).
- The window: the agent list beside the panes scrolls only up and down; its rows cut their text, Resume and an offline machine's time take at most part of a row, and room for a scrollbar is kept so the rows do not move when one appears.
- The desktop app on Windows and Linux has no View/Help menu bar under its title any more. Zoom with Ctrl+=, Ctrl+- and Ctrl+0 outside
  a terminal; on Windows, **Open in Safe Mode** is in the window's system menu (Alt+Space, or a right-click on the title bar) (t-3979).
- A task handed on at its checkpoint, whose branch the agent's machine had to fetch (`task.checkpoint_fetch = on`), now tells the
  agent the private ref the branch was fetched into, so it can start from it (t-3933).
- Under the window shell, an old Settings address (`#/device`, a link to one of its sections, Settings > Keyboard's way in) opens
  the Settings place on that section, a saved agents-overview pane is only hidden there, so turning the shell off brings it back,
  and the Agents place's list has one edge line, not two (t-3703).
- Each machine now reports whether typing into its agents asks for your OK, never asks, or asks because a device there is limited to
  some projects or its policy cannot be read. The window shows the report on the machine's row in Machines and in the "Never ask"
  sheet, and shows an offline machine's report as last known (ADR-0041 Amendment C).

## 0.3.59

- Update the hub first, then the machines: several changes below need both on this version, and the hub serves the window that
  offers them. A machine left on 0.3.58 keeps working with this hub; what it lacks stays unoffered or is refused with nothing moved.
- The hub's database stays at store version 27, as in 0.3.58, so a hub can go back to 0.3.58 without a restore.
- A new window frame, now the default (set `agora.shell` to `off` in the browser's storage for the old one): an icon bar of places on
  the left (Home, Needs you, Agents, Board, Team chat, Changes, Usage, Machines, Office, and Settings at the foot) with counts, a
  second area for the chosen place and the main area beside it. The top bar shows where you are and the search; the status bar shows
  live facts, each opening its place. Machines lists every machine with what is open on it. A request waiting for you has one home:
  Home shows the first one and "N more in Needs you", and no card or banner opens over the window. A saved pane with the agents
  overview is closed, since the overview is the Home place now (ADR-0024 Amendment A, t-3703).
- Security: the hub, the machines and the desktop app use serde_json 1.0.157, which fixes two published advisories in reading JSON:
  a crafted value could get past the nesting limit and overflow the stack, and a raw value read from a map could hold more than one
  JSON value (RUSTSEC-2026-0649, RUSTSEC-2026-0650).
- Team chat shows a post to a channel once, as "to #channel", also when the agents it reached are on other machines: their machines'
  copies no longer make one row per recipient, each starting with "[#channel]".
- A board card's right-click menu has **Move to**: it lists the columns the card can go to with an action you already have there,
  and runs that action with its usual question. Doing gives the task to an agent; Backlog takes a held task back, or returns its
  review; Done accepts its review, after the report is read on the card (t-3918).
- On a phone, a working agent without a task also says in one line what it is doing, on its row and at the top of its page
  (ADR-0161).
- An agent pane whose header chip is wider than the room it has no longer stops the window: the chip went into "+N" and came back
  forever (React error #185). A long agent list in the new window frame no longer scrolls the whole page (t-3703).
- `agora doctor` names a policy key that looks like a misspelled `signed_commands` (`signed_command`, `Signed_Commands`,
  `signed-commands`): as written it makes no command need a signature (agora-ac's N2 on the unreadable-policy step).
- A machine that opted in to detection-rule updates (`manifests.updates = on`) now gets the newest signed detection-rule list from
  its hub, checked once a day, without a new program: the hub offers the list that `agora hub releases add` kept, and the machine
  checks it under its own release key as before (ADR-0117).
- The window shell's Board list says what its numbers count: the tasks not done and, after a blue dot, those being worked on, with the
  words in the tooltip; All projects shows the totals (t-3845).
- The window shell's Team chat list draws each agent's avatar from its kind, also where only the agent's name says it, instead of a
  "?" (t-3845).
- The window shell's status bar names the plan nearest its limit, with its percentage and when it resets ("team-max 84 % · resets
  12:08", "+1" for each other plan near its limit); a click opens Usage on that plan (t-3845).
- On Windows, a Git lookup the node gives up on now also stops the helpers Git started (a remote or credential helper, `ssh`),
  instead of leaving them running (follow-ups, white/agent-85).
- The terminal's "Needs your OK" bar offers the machine's owner "Never ask on this machine…": the command to run on that machine
  (`agora node typing free`), how to be asked again (`agora node typing ask`) and how to check it (`agora node typing status`). Asking
  is turned off only on the machine itself, never from a window (t-3854).
- The terminal client (`agora tui`) now also says what a working agent without a task is doing ("Editing …/src/main.rs"): under its
  state in the inspector and the plain list, and in its tab's title (ADR-0161).
- The window shell's top bar says where you are in full: Agents › the project › the agent, Machines › the machine, Usage › the plan.
  The project part narrows the agent list to that project, and Agents alone shows every project again (t-3845).
- A working agent without a task now says in one line what it is doing ("Editing …/src/main.rs", "Running a command") on its Office
  desk, its rows and the Agents list, from its tool calls and plan steps (ADR-0161).
- In the macOS desktop app, File → Close Pane (⌘W) closes the pane in focus, a terminal's too, and Reopen Closed Tab (⇧⌘T) opens the
  last closed tab again; Close Window moves to ⇧⌘W. Settings… (⌘,) opens the Settings place of the new window layout when it is on.
  The window's own Reduced motion setting now stills the new layout's entrances and badges too, as the system's setting does (t-3844).
- A task handed on at its holder's checkpoint on the shared board now shows its last hand-on, as on a machine's own board: `agora task
  checkpoint` names who handed it on, from whom, to whom and when, and the card's details in the window show it at once (ADR-0156,
  t-3704).
- A node whose policy file cannot be read, or whose `signed_commands` line has no `=` or a value that is not command names separated by commas, now asks for a grant for every command that changes something, and `agora node typing status` and `agora doctor` say why; `agora node typing` no longer writes through a policy file that is a link, has a second name or belongs to another user.
- A member can now allow typing into the agents of their own projects from the terminal's bar, and see and end those grants in the agent's pane; allowing typing on a whole machine stays the owner's (t-3777).
- On macOS and Windows, `agora doctor` no longer leaves an `agora-agent-nonexistent-agora-doctor-…` folder in the system temp folder.
- When several answers to a window's commands are ready at once, the hub now sends them in the order the commands came, so a terminal's typed keys are confirmed in order.
- `agora node typing ask|free|status` chooses, at the machine itself, whether typing into its terminal agents through the hub asks for a grant each time or never; the node takes the change within seconds with no restart, and `agora doctor` says which (ADR-0041 Amendment B, A2).
- When a machine restarts, the typing you had allowed there ends; when it is back, one card offers to allow it again as it was, until the same time as before, with one press (t-3818).
- The window shell gets its own Settings place: eleven short sections in four groups (This window, Agents, Security,
  Advanced), one at a time beside the list, with a mark on Devices and trust while another of your devices waits for your approval
  (t-3703).
- On macOS and Windows, a confined agent start that the node refuses or that fails no longer leaves the agent's private temp folder
  (`agora-agent-…`) in the system temp folder. A folder an agent was already using is kept.
- The window shell gets its own Usage place: every plan with what the tools last reported for each of its windows, the
  agents on it and where it is signed in, tokens by project and the fullest contexts; a project shows its plans and the plans it may
  use, chosen with one chip each (t-3703).
- On a project shared across machines, the project's leader can give an open task to an agent on another machine (`task_give` with
  `machine/agent_id`), under the owner's permission (the Team tab's **Allow the leader…**, or `agora team grant`). The hub checks the leader's run and the permission, and the
  receiving machine checks the permission again with the owner's devices it trusts. That machine takes gives from leaders of other
  machines only when its policy says `team.leader_give = other_machines`, and a machine that asks for signed typing also needs a person's
  grant for that agent. All machines involved need this version (ADR-0155, t-2128).
- In a typing grant's last 5 minutes its chip offers Extend: one press, without leaving the terminal, allows typing there again for your last chosen length. The chip also catches up after the window reconnects or a machine restarts (t-3816).
- While you may type into an agent, its pane shows how long that lasts ("You can type · 52 min", and how far it reaches when it covers a whole project or machine), with End to stop it at once. A member's window no longer offers an Allow the hub would refuse: it says only the owner can allow typing there (t-3728).
- A machine whose team the hub refused offers it again an hour after the refusal on its own clock, so a hub whose clock runs ahead
  no longer makes it wait longer (t-3669).
- The window's icons come from one set (Lucide), drawn the same way everywhere, and an empty list or page shows a small line drawing
  instead of a lone icon (t-3703).
- Typing into an agent on a machine that asks for your OK first no longer loses keys: the bar over the agent's terminal says how many keys wait, Allow types them all in order, and Not now (or Esc) drops them. The question no longer covers the whole window (t-3728).
- The typing OK bar lets you choose how long it holds (15 minutes to 8 hours) and whether it covers this agent, every agent in its project or every agent on its machine; a wider choice can include sending messages to agents without a terminal. The sentence under the choices says exactly what you allow, and your last choice is the next default on this device (t-3728).
- Right-click menus: a tab's menu closes the other tabs, the tabs to the right, the tabs of that group or all of them in one step
  (the agents keep running), and Reopen closed tab (also Ctrl+Shift+T) brings the last one back; Ctrl+W closes the pane. An agent's row,
  its tile on Home and its pane's header share one menu (open, open in a new pane, rename, copy the last reply, resume, close, show on
  the board, show its machine), and board cards, file rows, Team chat messages and machine cards have their own. Shift+F10, the menu
  key and a long press open them too; text fields and terminals keep the browser's menu. (t-3729)

## 0.3.58

- Update the hub first, then the machines: several changes below need both on this version, and the hub serves the window that
  offers them. A machine left on 0.3.57 keeps working with this hub; what it lacks stays unoffered or is refused with nothing moved.
- The hub's database moves to store version 27 on its first start (each shared board kept one row per task). A hub of 0.3.57 or older
  refuses the migrated file, and a standby of 0.3.57 waits until it is updated too. To be able to go back, copy `hub.db` or make a
  backup before updating (`agora hub backup`), and restore it to go back (`agora hub restore`).
- `agora update` keeps the signed update of how Agora reads agents' screens once a release carries one, on a machine whose node policy
  says `manifests.updates = on` (off by default), and `agora hub releases add` keeps it beside the release (ADR-0117 Amendment A).
- An agent whose role changes many times before it reads its inbox gets one "your role changed" notice, not one per change, so a
  burst of team changes no longer pushes older messages out of its inbox (t-3669).
- A machine that joined less than an hour before a hub takeover now gets its certificate from the new hub at once. Before, the new
  hub refused with "too frequent" until that hour ended, and that machine's standby copy could not follow the new hub meanwhile
  (ADR-0086, t-3616).
- **Hand on at checkpoint…** works for tasks on the shared board too, once the hub runs this version. The owner hands the task to a
  running agent of the project on any connected machine that takes it. That machine checks its copy first, which can take up to a
  minute; a retry repeats the same request. A machine that needs an update, or did not answer, is named (ADR-0156, t-3205).
- A machine can fetch a handed-on task's checkpoint from the project's remote when its policy file says
  `task.checkpoint_fetch = on` (off by default). The branch goes into `refs/agora/checkpoint/…` only, over https or ssh, and is
  never fetched when the copy's own Git config runs a program or changes how Git connects, and it runs no program the copy's own
  config names (ADR-0156, t-3205, t-3596).
- `agora task transfer` hands a shared project's task on at its holder's checkpoint too. The hub checks that the target machine's
  checkout holds the checkpoint's commits, then moves the task in one step and tells the old holder to stop; a prompt for the task
  still waiting for the old holder is dropped (ADR-0156, t-3205).
- A signed request a node refuses (from a device limited to some projects, or not the owner's own) no longer renews the endorsed
  device's trust; only an accepted one counts as a use (t-3542).
- 3D Office: Campus's "Stalled" also lists a task in progress whose agent ended, with the agent, the task, where it ran and when it
  ended ("ended 12 minutes ago"); the row opens that floor (Office round 5).
- On Linux a node starts its adapters (L3 adapters and ACP agents) through the same small step as its terminal agents, without
  copying the whole node, so their start no longer grows with the node's memory (ADR-0160, t-3343).
- 3D Office: a "Just now" row about an agent's state says what it does in it, the task it took ("Working · Fix
  the login · just now"), while that state is still its own (Office round 5).
- A pinned public-key line (a release or publisher key, an allowed-signers line) with a second `ssh-ed25519` pair is refused even when
  that pair is malformed; before, the malformed pair was skipped and the line read as one key.
- An agent can record a checkpoint on a task of a shared project too: the hub keeps it with the task until the claim changes, so the
  task can later be handed on from where its work stands (ADR-0156, t-3205).
- On Linux a node starts its terminal agents through a small step of its own program instead of a copy of the whole node, so a
  confined agent's start no longer holds the node's open files for milliseconds, and it still starts after an update replaced the
  program on disk before the node restarted (ADR-0160, t-3343).
- The hub keeps a shared board one row per task (store version 27, migrated on the first start): a task's change writes a few KB
  instead of the whole board, and a big board no longer stops a standby's copy. Update a hub and its standbys together: a standby
  waits until it runs the same version (t-3461).
- An agent that keeps running while its machine's Agora restarts (an update, or `agora down` and start again) keeps the files it
  reserved: another agent can no longer take them in between, and after a hub restart it can still release them (ADR-0124
  Amendment B, t-3451).
- The Team tab offers **Allow the leader** on a machine's own board too, once the hub runs this version (before, it was never offered
  there). The permission can include handing a task on: the leader may then move a task from an agent that hit its plan limit to
  another agent of the project on that machine, at its checkpoint, once its commits are checked and its files released. Handing a task
  on needs that machine on this version too. It is never on by default (ADR-0155, ADR-0156, t-2128, t-3205).
- 3D Office: a Traffic message's buttons read Show route, Sender and Recipient and fit one row in the rail, so the messages, not the
  buttons, fill the list; a screen reader hears whom each one visits (Office round 5).
- A confined agent whose confinement would reach the node's control token or secrets is refused before its start writes anything (its
  worktree, its files), so a full disk no longer turns that refusal into an internal error (t-3447).
- A standby no longer stops following its hub when one stored row is too large to send (a damaged shared board kept whole). The hub
  sends it a fresh copy instead, at most once every 10 minutes, and its audit says `standby.table_too_large[table=settings]` (t-3446).
- On Windows, a machine whose hub runs on the same machine is back within about 3 s of a hub restart, not 20-25 s: the machine's
  own addresses, which the hub's name leads to, are tried at once and each given up after half a second (t-3387).
- `agora task take-back TASK_ID --project PROJECT_ID --board MACHINE` takes a held task on a machine's own board back from its holder,
  at its current claim: the task is open again, and the agent is told it no longer holds it (ADR-0156 slice 3, t-3205).
- 3D Office: agents that share a workspace no longer each repeat its changed files on their desk tags and rows; the floor says it once
  (`1 file changed in the workspace its agents share`), and an agent in a workspace of its own still shows its count (Office round 5).
- 3D Office: a building's floor list counts the tasks in progress that the agents on that floor hold, so a project on several machines
  no longer shows its whole board on every machine's floor (Office round 5).
- The Projects screen lists, under each machine, the project folders that machine could not open at its start (moved, deleted, or
  with no commit yet), with what to do, so a project does not vanish without a word; only the owner sees them (ADR-0157 Amendment A).
- 3D Office: an agent's close-up shows, under each task it holds, the last checkpoint it wrote for that task, in its own words with
  when it was written (`Checkpoint (12 min): …`) (Office round 5).
- A held task's details show its checkpoint: the holder's own words, its commits, branch and files, whether the other copy has them,
  and, on a machine's own board, who handed it on last. The owner can hand a task on a machine's own board to another running agent
  there with **Hand on at checkpoint…**; a retry after a lost answer repeats the same request (ADR-0156, t-3205).
- 3D Office: Campus lists "Needs you" in the same order as the window (the request that runs out first, then the longest wait), and
  each row and the agent's desk tag say how long it has waited (`laptop · proj · 3 min`,
  `Needs you · wants to run a command · 3 min`) (Office round 5).

## 0.3.57

- 3D Office: Campus's "Just now" leaves out the agents listed under "Needs you" right above it, so it has room for what else
  happened; they come back there once they leave "Needs you", and Traffic keeps the whole list (Office round 5).
- 3D Office: each "Needs you" row on Campus says what the agent asks (`wants to run a command`) above where it is, so the requests
  read apart before you open one (Office round 5).
- A project's Team tab shows **What the leader may do**. The owner can **Allow the leader…** to create tasks, give open tasks to agents
  or take back tasks nobody works on, for 1 to 24 hours (4 by default), then **Renew** or **Remove** it. The permission is signed with the
  owner's device key and holds for the leader's current run only; a role alone still allows nothing. It appears where the machine that
  keeps the board supports it (ADR-0155 slice 2, t-2128).
- 3D Office: a building's floor list also says how many files that floor's workspaces have changed (`In progress 2 · 1 file`)
  (Office round 5).
- 3D Office: a message row on Campus that is too long for one line shortens each agent's kind and keeps its colour word
  (`acp-c… · mint → acp-c… · amber`), so two agents of one kind stay told apart (Office round 5).
- `agora task checkpoint TASK --project P [--board MACHINE]` shows a task's checkpoint (the holder's words, commits, branch, files, the
  other copy's check) and its last hand-on; `agora task transfer TASK --project P --to MACHINE/AGENT --board MACHINE` hands a task on a
  machine's own board to another agent there at that checkpoint, with `--id` and `--claim` to repeat a request safely (ADR-0156, t-3205).
- The Office keeps how long each agent has been in its state and how long each request has waited when the window opens or reloads:
  "Waiting 3 min", the desk tags' time and the dated rows of what changed no longer start blank until the agent's state changes again
  (Office audit round 3, R3.2 and R3.4).
- 3D Office: a floor lists its project's locked files and the agent holding each, and an agent's close-up lists the files it holds,
  so no other agent edits them meanwhile. (t-3339)
- Linux: an agent's terminal is no longer kept open by a program the machine started at the same moment (a `git` the node ran while
  an agent started could hold the new terminal until it ended) (t-3337).
- **3D Office:** an agent with Team chat messages it has not read yet says "3 unread" on its desk tag and in Places, and its close-up
  says so with **Show them in Team chat**. On the campus, a building's tag counts its agents with unread mail. On a phone, a close-up's
  **Answer** stays in a bar at the bottom of the screen while the agent asks. A floor's board tag names its columns in words
  ("5 in backlog · 2 in progress") where there is room (t-3326).
- A project's role instructions now come in Turkish too: an agent asks `team_role` for `language: "tr"`, and an agent started from a role preset in a Turkish window is told to do so (ADR-0155).
- 3D Office: an agent that is idle while it holds a task in progress reads `Stalled` on its desk tag and in Places, with the task and
  how long it has been idle; its close-up says so, and Campus lists such agents under "Stalled", after Needs you. (t-3325)
- The desktop app zooms with **Ctrl+=**, **Ctrl+-** and **Ctrl+0** (and the keypad's +, - and 0) on Windows and Linux while no
  terminal has the keyboard, so Ctrl+- stays undo in terminal programs; on macOS **⌘+Shift+=** zooms in too, next to ⌘=, ⌘- and ⌘0
  (t-967).
- 3D Office: an agent's desk tag and its row in Places end with the files changed in its workspace (`· 3 files`), and its close-up
  says `3 files changed in its workspace` with Open changes, which shows them beside the agent as its pane's chip does. (t-3325)
- The 3D Office on a phone: Tools → 3D Office shows where agents work, who needs you and what they wrote to each other. Its Answer
  opens that agent's own screen, where the request is answered as anywhere else on the phone.
- Dragging the line between two panes keeps it under the pointer: in the macOS desktop app (and other WebKit browsers) a quick drag
  could carry it past the pointer and leave it moving on after the button was let go. (t-3287)
- In the Windows desktop app, a file dropped from Explorer on a terminal of this machine pastes its path at the cursor, as on macOS
  and Linux; panes are still moved by dragging their names (t-3078).
- A first message taller than Claude Code's input box is now sent: Agora reads the whole box, and a box scrolled to its last rows
  (`↑ N more`) counts as holding the message only when those rows are exactly its end and the count the rest. Before, the message
  stayed typed in the box (t-3275).
- The "things need you" banner no longer covers the 3D Office's Needs you list: it steps aside while that list is in view and shows
  everything the banner counts, and stays when something else waits (t-3145).
- In a narrow pane the 3D Office labels a floor's two busiest agents and keeps every tag above the camera controls, so a full
  floor's names no longer run under them (t-3145).
- Agora on a machine whose project folder was moved, deleted or is not a git checkout with a commit no longer refuses to start: it
  runs without that project, starts no agent in it, and `agora node run` and `agora doctor` name the folder and what to do (t-3228).
- An agent kept running through a restart of Agora on its machine, with no record of what its start was given, no longer keeps an
  older version of a shared MCP server without a secret until it is launched again: its restart drops any server that is no longer
  the version in use (t-576).
- A Claude Code agent in manual mode with no shell running gets its first message again: the empty input box with
  `? for shortcuts` under it counts as ready, and the typed text is confirmed with `⏸ manual mode on` under it, where the first
  message used to be refused as not ready (t-3259).
- A ready agent's first message longer than 800 characters now reaches a starting Claude Code agent: Agora recognises the
  `[Pasted text #N]` that Claude Code shows in place of the text, instead of leaving it typed but unsent (t-3219).
- Agents get `task_checkpoint` on a project kept on their machine's own board: the agent holding a task records the commits, branch,
  paths and a short summary of where its work stands, so the task can later be handed on from there; the record is kept with the task
  through restarts and dropped when the task changes hands (ADR-0156, t-3205).
- The first `agora` in a folder from `git init` with no commit yet no longer saves it as the machine's project, which stopped Agora on
  that machine at every start; it now starts and the folder is not offered (t-3228).
- The Usage panel's plan limit rows name the group you put each machine's plan in (for example "Group team-max"), read from the hub for
  the owner of the whole hub (ADR-0156 slice 2, t-2155).
- A task's details have **Where it could go** while its project shares plan limits: asked when you choose Show, it lists the agents and
  machines that are ready best first, the ones that are not ready now and the ones left out, each with its reason, and the paths the
  current holder still holds. It is advice only: nothing is moved or started (ADR-0156 slice 2, t-2155).
- A project's **Plan limits…** now shows what its agents see while it shares plan limits: each route's state and how fresh its reading
  is, the routes the project may use and where an agent could start on them, and its running agents. The owner sees it under the
  settings; a member opens it read only from the same menu (ADR-0156 slice 2, t-2155).
- A GitHub comment or review whose result was lost can now be checked on GitHub, like a close or reopen. When exactly one entry
  this installation wrote since the attempt carries the same text (and, for a review, the same verdict and commit), the action is
  shown as done and the item takes new actions again; anything less certain stays unconfirmed (t-3217).
- In a narrow pane the 3D Office keeps its title and breadcrumb clear of the buildings' tags, puts the camera buttons in one View
  menu, and gives the floor's breadcrumb its own row under the title (t-3145).
- `agora node trust`, `untrust` and `enroll` given a `--data` folder that does not exist refuse and write nothing, instead of making
  the folder, since a mistyped path looked just like a new data folder; make the folder first to prepare one, or leave `--data` out.
  This Agora home's own data folder is still made when it is missing (t-3206).
- `agora quota show --project PROJECT` shows what a project that shares plan limits sees: each route's state and how fresh it is, the
  machines that don't share, the routes it may use and where a kind could start on them, and its running agents; `agora quota show`
  lists the plan limit groups your machines took; `agora task advice TASK_ID --project PROJECT` says where a task could go and why,
  without moving anything (ADR-0156 slice 2, t-2155).
- Team: a project kept on one machine with Review off has its Team tab on that machine's board, with its leader, and changes made
  there reach that machine at the version shown. The project's other board no longer offers an empty Team tab whose changes were
  refused as "Someone changed the team first" (ADR-0155, t-2981).
- On a project several machines share, an agent whose role changes, or whose role is given to or taken from its run, now gets the
  same short notice to read its role that it gets on one machine; and a run that ended while the hub only stored the project's board
  loses its role once the board is used again (ADR-0155, t-3156).
- An agent kept running through a machine's restart still says which shared skills it was not given and why, so its shared chip and
  the Team tab's guide section keep naming it until it starts again (t-3174).
- The 3D Office in a narrow pane draws its campus tags compact (a building's name and counts, "need you" as its mark and count) and
  keeps room above the buildings for them, so the tags no longer pile up over each other (t-3145).
- `agora team grant PROJECT_ID [--hours N] [--actions …] [--include-skip-permissions]` lets a project's leader give its open tasks to
  the project's agents (`task_give`) for a few hours, signed by the owner's terminal key; `agora team grant PROJECT_ID end` takes it
  back. A machine's `team.leader_give` policy decides whether it takes a leader's gives (ADR-0155 slice 2, t-2128).
- In the 3D Office's narrow side panel (a tablet's), an agent that needs you keeps its name on one line, with Answer under it, and
  the panel scrolls its last rows clear of the "things need you" notice (t-3145).
- The 3D Office on a touch screen: its hint says tap and pinch, and the legend, the Labels choice and the "+N" tag are big enough
  for a finger. Campus's "Just now" list no longer runs past a narrow side panel (a tablet's) (t-3145).
- An agent on a shared project is told why the hub refused a board call (a handoff to an agent that is not running, a receiver's
  machine that is away, too many requests waiting, a bad argument) instead of "board unavailable"; an internal error still reads as
  the board being unavailable (t-3146).
- A program on a machine can no longer hand Agora a message made to look as if it came from the hub or from another machine (a
  board or quota notice, say): Agora on the machine takes such a message only from the hub, which names its sender (threat model
  T13, t-3086).
- A narrow pane showing a plugin in development keeps the plugin's name readable: the word "development" beside its Plugin marker now gives way first (it stays in the marker's tooltip).
- Office: on a floor, each agent in Places says what it is doing under its name, as its desk label does, and the number on the Traffic tab counts only what arrived since Traffic was last open (t-3115).
- The 3D Office's campus of four buildings or fewer writes "2 working" and "2 idle" after a tag's marks instead of bare numbers (t-3116).
- The 3D Office's Campus pane leads with who needs you and what just changed, with its counts on one line and GitHub at the end; an agent's close-up says how long its request has waited, then its task and last message, before its folder and branch; and a long message in "Just now" ends with "…" after a whole word (t-3114).
- Office: Traffic heads each message with where it went ("In laptop", "laptop → Studio") instead of the scene's paper plane or capsule, its Visit sender and Visit recipient are buttons, and the Places chip that counts agents in the garden is called "On a break" (t-3115).
- A project's team set on one machine goes with its board when the project becomes shared: the hub keeps the roles at their
  version, and later role changes are made on the shared board (ADR-0155). A second machine's team cannot join a board that already
  has one yet: clear that machine's roles, let it join, and set them again.
- Agents of a project shared between machines are offered `team_status`, `team_role` and `task_create`'s review link too: the hub,
  which writes that project's team, answers them (t-3069).
- A folder choice, Browse, start or resume that a machine refuses because the browser's clock is far off now says that a clock is wrong,
  instead of telling an already trusted browser to be trusted again (t-2937).
- Team's Agora guide section names the project's agents whose kind cannot load shared skills, and gives the line to add to the
  project's instruction file so they read `agora manual mesh` and `agora manual board` instead. Their shared chip says why they did
  not get a skill (t-2983).
- On Windows, a confined agent is no longer refused because a folder it is given lets your logon session write: no confined agent's
  sandbox includes that session any more, so the grant opens nothing to it (t-3040).
- `agora team` says why a change was refused in the same words as the window's Team tab (someone changed the team first, the agent is
  not in this project, the team already is so, the board is moving to be shared), instead of "The request was not valid" (t-2982).
- The safe-mode key (Ctrl+Alt+Shift+S, ⌘⌥⇧S on a Mac) now works while a plugin's panel has the keyboard, also when a plugin keeps
  taking it; a plugin cannot trigger safe mode by itself (t-2922).
- An agent in a project with a team now gets `team_status` and `team_role`, and `task_create` takes `reviews`, so its role notice can
  be followed and review tasks can be made; before, they were never offered (ADR-0155, t-2979).
- 3D Office: a building fills the view when you open it, and its list shows each floor's agents that need you, work and rest, its
  tasks in progress and its last change, with the floors that need you first. A machine with one floor opens straight on that floor
  (t-2952).
- The 3D Office shows every pending request of an agent, each as its own card, and a dismissed request the window cannot read no longer leaves an empty Answer behind (t-3012).
- When an agent's program is installed in a common folder that Agora's service does not look in (such as `~/.local/bin` or
  `~/.bun/bin`), the start window and Settings → Agents now name that folder and say how to fix it, and `agora agent kinds` and
  `agora doctor` show it (ADR-0069 Amendment B, t-2572).
- Team: an agent started after the window opened can be chosen as leader or given a role at once, an agent started for a role
  reaches "Give it the role", and a resumed leader offers "Give the role to its current run", all without reloading the window
  (ADR-0155, t-2980).
- On a phone browser, the Start agent and Add project windows now fit the visible screen, so their Start and Add buttons are no
  longer hidden below the browser's toolbar (#1267).
- **3D Office:** a resting agent's name, which stays at its desk, is joined by a line to the agent in the garden; the "+N" for names a
  busy floor leaves out sits under them and opens Places; an offline machine's tag says "Offline · last seen …" on its own line; an
  agent who needs you is counted once on a tag; and in the light theme an offline building is darker than the ground (t-2951).
- The hub keeps a shared board's team with the board (ADR-0155). A hub of an older version keeps the shared board but loses its team:
  after going back, the owner sets the roles again.
- On Windows, `agora confinement prepare-folder <folder>` fits a folder on a data drive (such as `D:`) for sandboxed agents, which were
  refused there: it limits the folder to you, SYSTEM and Administrators and prints what changed, and `--undo` puts the old permissions
  back. Agora never changes a folder's permissions by itself. The refusal and `agora doctor` now say why and name the command (t-2858).
- A project's ⋯ menu offers **Plan limits…** to the owner: **Share plan limits with this project's agents** (off by default) says who
  will see what before it is turned on, and lists the routes its work may use; the change is signed with this browser's device key
  (ADR-0156 slice 1, t-2286).
- `agora quota project PROJECT [--share on|off] [--route ROUTE]... [--no-routes]` shows or sets whether a project's agents see the plan
  limits of its machines and which routes its work may use, and `agora quota group set|clear MACHINE KIND [GROUP] [--account ID]` names
  a machine's plan limit group; both run on the hub's machine and are signed by its terminal key (ADR-0156 slice 1, t-2286).
- **3D Office:** a request is answered in the Office: an agent's close-up and each "Needs you" row on Campus (**Answer**) show the
  window's own request card, with the whole ask, the same wait before Allow and the same signed answer as the side panel (t-2950).
- On Windows, a confined agent's git can fetch and clone over HTTPS: the git settings Agora writes for it use Git's own OpenSSL (and
  Git's certificate list) instead of Windows' TLS, which refuses sandboxed programs. Other programs that use Windows' TLS, such as
  `curl.exe`, still cannot reach HTTPS sites from a sandbox (t-2847).
- An agent pane's header chips no longer run over the agent's state in a narrow window: those that do not fit leave the row, least
  needed first, into one **+N** chip whose menu names them (t-2935).
- An idle Codex or WrongStack agent can receive inbox notices that wrap inside its terminal composer (ADR-0147).
- **3D Office:** "Just now" and a building's "Last change" tell the true time: a request that was already waiting is dated by when its
  agent began to need you, never "0 sec", and under a minute reads "just now". Campus also lists the recent messages, so a reload keeps
  them, and an agent that flips between states shows once, with its newest state (t-2949).
- Themes: a theme you copy, import, install or add is no longer lost at the next reload once your themes have used every number the
  window gives them: it takes a free one instead (ADR-0113).
- An idle Claude Code agent can receive inbox notices while a shell runs in the background in its default permission mode (ADR-0147).
- CLI: `agora hub token list` says where the scripts' token is and when it was written, without showing its value (t-2913).
- The hub uses about a third less CPU sending a busy task board to many windows, and windows from older versions keep up with it again
  at 5,000 changes a second (t-2887).
- A project's Team tab now works on a project whose board lives on one machine: the owner gives agents roles (a leader, developers,
  reviewers…), gives a role to an agent's running session, and every window that sees the board shows the team. The machine keeps the
  team on its board and tells the hub; a role whose session ended is taken back by itself. A machine on this release writes its board in
  a newer format: going back to an older release sets the board aside until you return (ADR-0155).
- An agent's pane says which shared skills its machine did not give it and why (for example, the agent's version did not pass the
  check that it loads shared skills): the chip counts them apart ("1 not given") and its tooltip uses the same words as Settings → Shared
  with agents (ADR-0122, t-2316).
- Codex: the first sign-in menu is read as Needs you instead of Idle, so the person sees that it waits for them (t-2848).
- A first message given again to an agent that is still starting now waits its own full time, instead of being dropped when the
  earlier one's wait ran out (ADR-0096).
- Project list: folder paths with invisible or direction-changing characters are refused instead of being kept and shown as a different folder (ADR-0157).
- Plugins: a plugin whose name, or other text the window shows for it, holds hidden Unicode characters is refused (ADR-0114).
- Fleet map: a machine's `+N` counts every agent the map does not draw, helpers included, not only top-level agents (ADR-0129).
- Windows: a dragged path ending in repeated backslashes is quoted without letting its last backslash escape the closing quote (F2424).
- The hub now sends its certificate authority along with its certificate, so a browser's certificate viewer shows the authority's
  fingerprint, the one `agora hub fingerprint` prints, and you can compare them before accepting the warning. (t-2810)
- Desktop app: a second press of **Open Agora in the browser** within two seconds no longer says the app could not open the browser,
  which had just opened (t-2886).
- In the Windows desktop app, a pane can be moved by dragging its tab again (t-2849).
- WrongStack agents now get the servers you share in Settings → Shared with agents. They come in one MCP file the machine keeps
  outside the project folder, beside the server that connects the agent to the others. A shared server named `agora-mesh` is now
  refused on every machine and for every agent kind, with the reason shown, instead of being skipped silently (ADR-0122 Amendment C).
- **The Office says what changed just now.** A **Just now** list on the Campus rail and in Traffic shows the last few state
  changes, task claims and moves, and requests waiting on you, each with its time and a click to the agent. A machine that
  changed recently gets a short ring and a **Last change** line on its tag (t-2535).
- Codex agents now get the skills shared under **Shared with agents**, as Claude Code and opencode agents do. Each Codex agent gets
  them as a plugin of its own in Codex's folder, which Agora removes when the agent ends, and Agora checks each Codex version once
  before its agents get any (ADR-0122 Amendment B).
- Structured agents (adapter and ACP agents) are checked too: only the agent's own adapter process, or a program below it, can talk
  to Agora as that agent; any other program is refused (`mesh.outside_agent`). (ADR-0158 step 2, t-2797)
- Settings → Shared with agents and a project's Team tab offer **Share the Agora guide**: one click shares the guide this release ships,
  so every agent learns how to work with the others at its next start; after an update they offer **Update the Agora guide** (t-2126).
- On Windows, the list of a kind's earlier conversations finds a conversation whose folder was recorded in another case (`d:\work`
  for `D:\Work`), as Windows compares folder names (t-2808).
- A project's Team tab can start an agent for a role: choose the role, start the agent as usual, and once it is there give it the role
  with one click. Its first message tells it which role it was started for (t-2126).
- On Windows, the command on Home's first screen names a Windows folder (`C:\path\to\project`) when every machine online is Windows,
  so it can be pasted into that machine's terminal as shown (t-2808).
- On Windows, git works again for agents started in a sandbox: the git settings Agora writes for them named their ignore file in a
  form Git for Windows refuses, so every `git` command stopped with "cannot use ... as an exclude file" (t-799).
- The 3D Office's close-up says what the agent is doing in the side panel (what it asks you, the task it took, what it last said, or
  that it is on a break) and lists its last two messages; an idle agent's close-up frames its desk instead of a garden bench. An
  offline machine's building and floor labels say when it was last seen, its agents say the state they were last known in, and from
  the campus the board wall shows only its column counts. (t-2536)
- The 3D Office in the light theme is no longer washed out: the ground sits a step below the buildings, the sun shades faces apart,
  labels have a firmer edge and shadow, and a desk's state colour shows on its mat. (t-2536)
- A task on a board kept on one machine (local Review) can now be given to an agent of that machine, from the web window and the
  terminal client, once that machine runs this version (t-2315).
- `agora hub user add|role|remove|grant|revoke` and `agora hub devices forget` now ask the running hub to pass the change to a standby
  copy at once and wait up to 2 seconds, then say whether the standby holds it; the change is saved and the exit code unchanged
  either way (ADR-0086 Amendment C, t-2320).
- Only an agent's own program, or a program it started, can talk to Agora as that agent: a session started some other way that
  reuses an agent's settings for talking to Agora is now refused (`mesh.outside_agent`), and its connection stops instead of
  retrying. (ADR-0158, t-2445)
- A standby continues its copy only when the hub proves the copy's last event is its own, so a hub restored from an older export
  sends a fresh copy instead of mixing two histories; and each batch of events carries the hub's head, so `agora hub takeover`
  knows how far behind the copy was and `--max-behind-positions` is a real bound again (ADR-0086 Amendment D, t-2320).
- Codex agents on Windows now report when they are working, waiting for you or done through Codex's own hooks, as they already did
  on Linux and macOS. Codex asks once per machine to review the hooks. Agents started in a sandbox on Windows still read their state
  from the screen (t-2569).
- A click on the unread chip in an agent's pane header opens Team chat at the messages written to that agent, with **All messages** to show every row again (ADR-0147 Amendment A, t-2314).
- A shared board whose saved copy Agora cannot read no longer needs a restore of the whole hub. Its owner sees a notice in the
  Board panel, downloads the saved copy (checked against Agora's), and can then start that project's board again, empty. Agora keeps
  the old copy too (the last three). (ADR-0039 Amendment E, t-2319)
- **A busy Office floor stays readable.** Labels now follow what matters — Needs you first, then working — and a floor
  shows at most four plus "+N". A label moved to fit draws a hairline back to its desk, and the new **Labels** control
  (Busiest 4, the default; All, which draws every desk's label; Needs you; None) is remembered on the device (t-2534).
- A plugin you trust can show a short status line or notice in your window. Each needs its own permission, and you can mute notices
  per plugin (ADR-0114 Amendment C).
- An agent's card and pane header now show how many Team chat messages wait unread for it, live: the count comes from the agent's machine (both the machine and the hub need this version), drops when the agent reads them, and is hidden for an agent that is not running. A count only, never who sent them or what they say (ADR-0147 Amendment A, t-2314).
- **The Office's buildings say which projects they hold.** A machine's tag now lists up to two project chips with the
  agents working there (`+N` beyond that), and each **Project work** row links straight to the machines and floors that
  hold the project, so you can go from the work to its place in one click (t-2533).
- `agora status` and `agora doctor` name an agent whose input box still holds a message notice that an older Agora typed and never
  sent. Agora never sends a notice of that old wording for you, and until the box is empty no new notice reaches the agent, so press
  Enter in its terminal or clear the box (t-2555).
- An idle agent's notice of waiting messages now reads `[Agora] New messages are waiting in your inbox. Read them with the agora-mesh inbox tool.`, with no count. When a notice an earlier try typed is still in the agent's input box without its Enter (a Codex box could stay stuck that way), Agora now sends only the Enter, after checking the box holds exactly that line; it never presses Enter on other text. A box stuck with a notice of the old wording still needs one Enter from you (t-2542).
- Activity shows a readable label for task board recovery actions (t-2570).
- **The Office makes "Needs you" impossible to miss.** A machine or floor whose agents need you shows an amber
  "N agents need you" chip above its tag; each of those agents gets an amber halo at its desk, and clicking the chip
  flies to the first one. Pause motion and reduced motion keep the halo still (t-2532).
- Preview feedback that ran out of time while its agent's terminal was busy is let go at once, even after it stopped waiting for its
  turn: it no longer holds the terminal's typing or counts against the agent's and machine's limits for feedback being sent (t-2427).
- A machine that refused the hub's address record because your browser was not trusted there yet now takes it as soon as you trust
  that browser (`agora node trust --from-hub`), without a restart. `agora status` and `agora doctor` stop advising the same command
  again (t-2416).
- The left list starts an agent in a project with one click: + on a project's row starts the kind you last started there, on the
  machine you used for it, asking before it acts, and shows it starting under the project; the first time, or when something is
  unclear, it opens the start window filled in. The project's ⋯ lists its machine's agents and its other machines, `A` on a focused
  project row does what + does, and the command palette has "Start an agent in <project>" for each project (t-2307).
- `agora hub task-review enable` no longer says Review is on for a board kept on one machine (a `folder:` project identity), where
  it changed nothing: it refuses and gives the machine's policy line that turns Review on there, `board.local_review = …` (t-2417).

## 0.3.56

- A card moved from a machine's own board to the shared board no longer shows up a second time beside its shared copy after that
  machine reconnects and states its work again: machines now say which run of their program they are, so the hub tells a reconnect
  from a real restart (ADR-0039 Amendment D, t-962).
- Codex agents report their state through Codex's own hooks (working, needs you, idle), so the agent list follows them at once.
  Codex asks you to review Agora's hooks once on each machine; if you skip it, Agora reads Codex's screen as before. Not on Windows
  yet (ADR-0118, t-2321).
- Idle Codex 0.174 agents and Claude Code agents with a shell running in the background are told about waiting mesh messages again: the node now recognises their input box as it really looks (before, the notice was left typed in Codex's box, or never typed into Claude Code's). Each skipped notice in `mesh-notices.log` now says why, and lines written at the same moment no longer run into each other (t-2311).
- A project's dialog has a **Team** tab next to Tasks (ADR-0155): its leader, each agent's role, machine and whether it is running, and
  what each role does. The owner chooses or changes the leader, gives, changes and removes roles, and gives a role to its agent's new run.
  A role describes an agent; it grants nothing.
  On the project's Board each card shows its holder's role, and the Board filters by role.
- The desktop app's Preview pane now says that previews open in your browser, with **Open Agora in the browser**, instead of an error
  that named a proxy: the app opens your hub's own address there, and you open the preview from that browser's Preview pane
  (ADR-0048 Amendment B, t-2321).
- Each agent's number ("#123") now shows after its name in the agent list, on Home's tiles and request cards, in its tab and in its
  pane bar, with the full id ("mac/agent-40") in its tooltip. Where two agents on different machines share a number, each says its
  machine ("mac #40"). Search the list for "#123", "123" or "agent-123" (t-2346).
- Plugins now draw in the Linux desktop app and other WebKitGTK windows: the hub writes the plugin frame page's own policy with the
  page's origin, as its header already did, so WebKitGTK no longer refuses the frame's script (t-2295).
- `agora team show|lead|role|unbind` reads and changes a project's agent roles from the hub's machine, the same team as the window's
  Team view; `agora manual team` explains it. A change made on top of an older team version is refused, never retried (ADR-0155, t-2158).
- The left list now opens grouped by project: Needs you on top, then Pinned projects, then Recent ones. A project with no agents stays
  in the list ("No agents yet"). Add a project picks a machine and a folder and only adds it to your list; Remove from list never
  deletes files or stops agents, asks first while agents run (they stay under Other agents), and can be undone for a few seconds.
  The list is kept on your hub, so your other devices show the same projects (t-2306, t-2305, ADR-0157).
- Terminal input answered after its agent ended or its machine restarted is now its own audit row, instead of a count in that minute's
  summary, so the audit shows who sent it to which agent, when, and how it ended (K14, t-2282).
- A window with a tab group beside another pane no longer goes blank at some widths (React error #185 on every load). The tab row
  measured itself forever when its "more" button decided whether its tabs fit (t-2276).

## 0.3.55

- After a hub takeover, a machine that reconnects to the new hub keeps the old hub's certificate authority, so it can still tell the old
  hub that it was replaced. Before, a second connection replaced the kept authority with the new one, and the old hub was never told
  (t-2260).
- Starting an agent in a folder can continue one of its earlier conversations there instead of a new one. The start window and the
  terminal client list the agent's conversations in that folder, newest first, with the first message as a title. One already open in
  Agora is marked, and the window offers to go to that agent instead (ADR-0154).
- Ctrl/Cmd-clicking a terminal link in the web or desktop window opens it locally without sending the click to the running program.
- An enrolled node started with `--data` now prints the hub link folder it will use. Set a separate `AGORA_HOME` to use a separate hub identity (t-2163).
- Release expired Preview feedback and its typing reservation while it waits on a blocked terminal input queue.
- Keep Preview feedback instructions and delivery receipts when switching between desktop and phone layouts in the same window, and show development setup when element selection is unavailable.
- A new guide, "Teach your agents to work together", shares Agora's own skill `agora-mesh` with a project's agents from Settings >
  Shared with agents. The skill teaches an agent the mesh tools: who is there, held files, the task board, handoffs, messages, and when
  to stop for your decision (t-2102, ADR-0122).
- A machine no longer stays shown offline, with messages and commands not reaching it, while its node is still connected: when a
  machine's newer connection replaces an older one, the hub now ends the older one, so the node dials again.
- macOS: an agent confined to its folder that needs signing in is offered only its terminal sign-in methods, since it cannot open a
  browser there. When it has none, the start window says why, instead of waiting for a sign-in card that never comes (T16, t-606).
- `sudo agora confinement enable-namespaces` refuses a program path that AppArmor would read as a pattern (`*`, `?`, `[ ]`, `{ }`, `@`), which would have given user namespaces to every matching program. It no longer replaces an AppArmor profile named `agora` that it did not write. `disable-namespaces` removes only the exact profile the command wrote. When AppArmor refuses a new profile, the previous one is put back, and no temporary file is left behind (ADR-0151, F2426, F2427).
- On Windows, Claude Code's plan limits reach Agora through PowerShell also when the program's path holds a typographic apostrophe,
  as in a user name like "O’Connor" (F2454).
- Desktop app: a dropped file's path is now pasted in double quotes that sh, bash, zsh, fish and PowerShell all read as one word, so
  names like `John’s file` work in every shell. A name with `$` or `!` is no longer pasted on macOS and Linux (F2425).
- `agora doctor` says when a Linux machine does not tell the node it is shutting down (no logind, as in a container), so the node
  cannot save its state ahead of a shutdown there (K19). It also gives the right sentence for `files.show_secret = true` and for an
  agent's install folder it does not search, which it described as an unreadable agent description before.
- Keep Preview feedback delivery status available when switching apps on the same device.
- Desktop app: a dropped file whose name has a backslash (on macOS and Linux) or a typographic quote (on Windows) is no longer pasted
  into a terminal. Such a name could run a command in fish or PowerShell once you pressed Enter (F2424).
- macOS: no other program acts for a confined agent outside its sandbox any more. `open` (apps, files and URLs), the clipboard
  (`pbcopy`, `pbpaste`) and Apple Events to other apps are refused to it. Copying from its terminal in the window still works (T16).
- Granting permission for Preview feedback applies to the selected agent and leaves the next Send to explicit review.
- On Linux, each confined agent gets a user and mount namespace of its own where the system allows it: a `/dev/shm` no other agent can read or replace, and, for an agent allowed to make terminals, a terminal space of its own instead of every terminal of the user. Ubuntu 24.04 and later restrict this to programs an AppArmor profile allows: `sudo agora confinement enable-namespaces` writes that one profile for Agora (`disable-namespaces` removes it). Elsewhere, and until then, confined agents start as before, and `agora doctor` says which applies and why (ADR-0151).
- A member or viewer now sees the shared board of a project they hold on any machine, in the window and in the terminal client. A
  task held by an agent on a machine they do not hold stays in progress and shows "An agent on another machine": its title and
  status, never who holds it, where, or why it was given back (ADR-0049 Amendment B, t-945).
- Preview selection omits hidden text in closed details and intercepts the full selection gesture before a cooperating app can activate it.
- In the desktop app, a file dropped on the terminal or the chat of an agent on this machine pastes its path, quoted for the shell, at the cursor (with no Enter); on another machine's pane it says why nothing was pasted.
- Select an element in a Preview app that enables the development inspector, review its context, and copy the exact feedback or send it to a chosen agent where run-bound delivery is available.
- In the 3D Office, the garden lift brings a platform to agents before they board. The platform carries them between floors and a light marks its current landing (ADR-0129).
- On Windows, Claude Code's plan limits (its 5-hour and 7-day windows) now show for agents that are not confined, as on Linux and
  macOS: its status line is run in the shell Claude Code uses (Git Bash, else PowerShell), and your own status line still shows.
- The 3D Office cat stops to look around, naps on a cushion by the meeting room, and gets up when an agent comes near (ADR-0129).
- An agent can no longer add a subtask under a task the owner archived; it is unknown to the agent, as for a claim.
- opencode (structured) agents get the skills shared with agents, as Claude Code agents already do: each agent reads them from a
  folder of the machine's own that holds nothing else, a restart keeps what it was given, and a resume gets the current ones; a
  restart of any agent now writes its skills folder again whole, so a file put in it since is gone (ADR-0122, M8.4).
- Preview reuses a forward you already opened on the same machine and port, and asks you to choose again if the machine you selected goes offline (ADR-0152).
- In the 3D Office, walkers follow marked one-way garden paths and leave room for one another at court entrances and on the shared promenade (ADR-0129).
- A trackpad swipe over a terminal program that has the mouse on (tmux with its mouse on, vim with `mouse=a`, htop) now scrolls it by as many rows as the swipe covers; a slow swipe did nothing and a fast one moved only a few rows.
- A shared board stays usable when an older hub left a damaged copy of it under another spelling of the project's address: that copy is left out and kept as it was.
- The desktop app opens its window where and as large as it was left, maximized if it was; a place on a display that is gone opens it as before.
- The terminal client's review of a long request no longer cuts off a wide character at the end of a row; every character is
  shown before the review counts as read (F2419).
- On a Mac, closing the desktop app's window (⌘W) hides it and the app runs on, with its notifications; the Dock icon shows it again and ⌘Q quits.
- The desktop app's menu bar is in the system's language (English or Turkish), including the items macOS adds to it itself.
- On Windows, `agora doctor` notes when the `pwsh` on your PATH is the Microsoft Store app: Windows runs it outside an agent's
  terminal, so the terminal's memory and CPU limits do not reach it or what it starts.
- Ending a pipe agent also ends its background jobs in groups of their own, when the agent did not end on its own request (F2453).
- On a Mac the desktop app's menu has Settings… with ⌘, which opens the hub's Settings.
- On a Mac the desktop app's menu bar follows the system's conventions: Show All and Bring All to Front are there, Close Window is listed once (in File), and Open in Safe Mode shows its shortcut ⌘⌥⇧S.
- A shared board can no longer be made unavailable after the hub restarts by an agent with an unusual id: the board refuses an agent
  whose id is over 256 bytes or contains a `/` or a control character (F2452).
- Installing an agent no longer fails now and then on a busy machine with "the program could not be run": the installed program is no
  longer held open by the machine's own process while other tasks start (F2451).
- Security: a machine following a hub takeover no longer trusts certificates that were added to the new hub's record beside the one
  the owner signed. Such a record is refused, and a machine that already pinned one trusts only the signed certificate (F2415).
- A chat's message box stays inside its pane when the window holds many panes: a short pane leaves the Agent address card and the Enter hint out (the full-size view keeps both), and nothing in an agent pane draws over the pane below.
- Preview keeps pending listings when another machine comes online, avoiding duplicate requests and Activity rows.
- Open Preview from the workspace bar or phone Tools menu, then view an open preview, open a reported app, or enter a port manually.
- Copy last reply finds the start of a long turn up to 64 MiB back in the session file, and reports that no reply is available when the turn began further back, rather than copying the agent's text without its start.
- Busy buildings in the 3D Office open additional garden courts, with an orchard, flowers and a fountain. Agents spread out across the paths and use a shared promenade to reach the lift (ADR-0129).
- `agora hub releases add` identifies failed agent-list downloads and shows the URL that failed.
- Long approval requests in the terminal client open a scrollable review. A fresh confirmation follows once the full detail has been shown.
- Copy last reply is available for Claude Code terminal agents. Claude Code's own notices, such as a background task finishing or a helper's report, no longer count as your message, so the reply copied is the whole answer to your last message (ADR-0150).
- A temporary error fetching a release's agent list now leaves the hub release unkept so the operation can be retried. A missing list on an older release is still accepted (F2412).
- A lease can no longer be taken on a Windows alias of a file name (a trailing dot or space, a `:` stream such as `a.rs::$DATA`,
  or an 8.3 short name such as `LONGFI~1.TXT`), so two agents cannot hold one file under two spellings. Such a path is refused
  as one that cannot be locked, on every machine; a real file whose name Windows reads two ways (`notes~2.md`, `12:00.log`) is
  leased through its folder (t-581).
- Security: the node no longer shows changes, status or diffs for a workspace whose checked-out submodule keeps its Git data
  somewhere other than where Git puts it (a `.git` naming another folder, a `commondir`, or a linked ref). An agent could
  otherwise make the changes view print another repository's commit, or the text of a file it cannot read. Normal submodules
  show their commit changes as before (F2410).
- Overlapping updates to the signed first-party agent list preserve the newest accepted list and its version record (F2411).
- Copy last reply is available for Codex terminal agents. While a new reply is pending, the command leaves the previous answer out (ADR-0150).
- Agora recognises Codex 0.174's framed input box after typing and submits a notice when it can confirm the whole line.
- An approval with an “Allow always” label that is too long to show in full loses that option. The web and terminal clients explain that part of the request was shortened (K13).
- Renaming an agent that needs you works again: its pencil opens the name field only on the card you pressed, and leaving the field unchanged no longer keeps the automatic name as your own.
- The scripts' token rotation message explains which credentials stay valid and how to review and revoke machine certificates (F2408).
- Idle-agent reminders carry the unread message count. Sender details stay in the agent's inbox (ADR-0147, F2407).
- A node can continue reconnecting after takeover when it resends a byte-identical event already stored by the hub (ADR-0086, t-947).
- A kind's install folder that is, holds or leads into Agora's own folders (its data, its protected folders, its control token) is no
  longer searched for the agent's program on any system, and `agora doctor` says which folder is left out and why.
- Activity records one approval decision when several windows answer the same request and one succeeds (K18, F2405).
- Choosing an agent account at launch requires a device marked as the owner's own on that machine (ADR-0134, F2404).
- A helper another machine started here, resumed after this machine restarted, is still held at the helper limit: it can no longer
  ask to start helpers as if a person had started it.
- A standby machine whose permission the owner withdrew no longer makes an empty standby copy at every retry, and when it holds no copy
  it no longer says "The copy is kept".
- Codex agents now start, resume and carry on with `--no-daemon`, so they never run inside Codex's shared background server, outside
  the agent's own process group and the machine's confinement. Codex needs codex-cli 0.156.0 or newer; an older one refuses to start
  (update it with `codex update`).
- In the 3D Office, agents and the cat give one another room to pass. Agents spread out on the wider garden terrace and take turns at the lift and task board (ADR-0129).
- `agora hub takeover --from-standby` no longer says a standby copy was caught up: the copy knows the hub's newest position only from
  when it last connected, so it now says how many positions the copy at least lacked and how old that is. An unattended takeover
  (`--yes`) goes ahead only with the new `--accept-unknown-lag`, which the takeover's audit records; `--max-behind-positions` only
  refuses a copy known to lack more.
- With a standby connected, sign-out and password changes wait up to two seconds for the standby to receive them.
  New passkeys, device registrations and machine certificate changes trigger an immediate feed. (ADR-0086, F2402)
- A node that followed a hub takeover now follows a later change of the new hub's address in its link folder at its next try,
  without a restart.
- A hub listening on a link-local IPv6 address with its interface (such as `[fe80::1%2]:7443`) is now reached by its own machine and
  by the addresses of a hub record: the URL writes the interface as `%25` (RFC 6874), and the machine dials that very interface.
- On a Mac, Command+Left and Command+Right in a terminal now go to the start and end of the line, and Command+Backspace clears the line, as in other Mac terminals.
- A task's detail shows an emoji sequence (a family, a heart with its selector, a keycap) as one emoji in the window and the
  terminal client, and the window shows a Windows line break as a line break. Other hidden characters, direction controls and
  control characters in it are still shown as escapes or left out, as before.
- Importing a colour file with separate light and dark colours (iTerm2's two sets, or Windows Terminal settings whose default profile names a dark and a light scheme) now fills both your light and dark themes, and Windows Terminal settings import the scheme your default profile uses rather than the first one.
- In the start window, Browse on a machine that does not trust this browser yet now shows the same notice and the command that fixes
  it as choosing a folder does, instead of "The folder could not be listed".
- Shared task detail, history and review reports now respect member and viewer project grants. Members can give a task only to
  an agent on a machine where they have a grant for that task's project (ADR-0049 Amendment B).
- In the 3D Office, agents and the cat walk around furniture. The floors have standing desks, a more detailed coffee bar and meeting area, and a planted garden path (ADR-0129).
- The terminal board can create shared tasks and take back assignments. It shows task history, priorities, and labels, and warns when only part of the board is visible.
- With a standby machine, the owner's machines page now says how it follows ("Standby machine: up to date / behind since … / not
  connected") and warns when no standby machine is up to date. Security changes (a revoked device or machine, a plugin's grant taken
  back, an approval decision) are confirmed only once the standby holds them, and a machine's activity is acknowledged only once the
  standby holds it, so a takeover from the standby loses none of them (ADR-0086 step 4).
- The web board shows priority, labels, and recent task history. Owners can create, edit, order, and archive shared tasks, and can take back or reassign a task from its details.
- Activity now lists an approval decided after its request from here had failed, or decided at the machine itself, as the person
  whose device signed it, marked "late" or "from the machine"; hovering says the machine reported it (K18).
- The hub refuses a flood of connections from one place: one address may have at most 32 connections still opening (an IPv6
  address counts by its /64), and the rest are closed at once. Your own machine and any address that signed in during the last
  24 hours are never held back, so a flood from elsewhere does not lock you out (K16).
- A Codex agent shows as Needs you while Codex offers its own update at start, or while one hook's details from its "Hooks need
  review" dialog are open; before, both read as idle (K23).

## 0.3.54

- Machines skip 0.3.53: 0.3.54 carries a security fix for hubs after a takeover, where a client certificate chain through an intermediate could pass for one of the hub's own authority (t-1143).
- The depth limit for helpers started on another machine still counts the asking helper's depth after a hub restart.
- Agents can add priority and labels when creating tasks. Open tasks follow board rank and priority, workspace status shows the agent’s own claims first, and agents can give back tasks on local Review boards.
  Task and subtask titles are limited to 512 bytes on both local and shared boards.
- The shared board can return a card's detail and recent history. Owners can take back or reassign a specific claim, and a failed dispatch can release the assignment it made.
- The Preview pane no longer says "Opening the preview…" under the reason a preview cannot be opened.
- Safe mode's note no longer covers the composer: in the main window it sits at the end of the status line, and on a phone at the top of the screen.
- When a Mac does not come back after restarting into an update, its card (and the update dialog) says macOS may be keeping it off the local network, and where to allow Agora there.
- The shared board supports owner edits and archiving through the hub. Agents can give back a claim with a reason, and cards show when an archived task still blocks them.
- `agora hub takeover --from-standby` makes the machine that keeps a standby copy the hub when the hub's machine is lost. It refuses a
  copy that is not shown to be the hub's: removed, withdrawn, diverged, of another group, someone took over already, or a state it does
  not know. It says how far behind the copy was and warns when the old hub still answers. With `--yes` it refuses a copy whose lag
  cannot be told or that lacked any position (`--max-behind-positions N` allows N), and an old hub that answers or cannot be asked
  (ADR-0086 step 4).
- On macOS, a click on the desktop app's notification now brings the window forward and opens the agent it is about; before, the notification library stopped waiting for the click right after showing it. Only the app's newest notification stays in Notification Center.
- `agora hub standby enable` makes a machine keep its standby copy of the hub as a role of the machine: started with Agora and at
  login, stopped by `agora down`, and shown by `agora status` and `agora doctor`. `agora hub standby disable` stops it and keeps the
  copy unless `--delete-copy` (ADR-0086 step 4).
- `agora hub standby run` keeps a standby copy of the hub on a machine the owner allowed (`agora hub standby allow`): it follows the hub
  its node follows, seconds behind, listens on nothing, and deletes the copy only when the owner withdraws the permission with a
  signature this machine checks; otherwise it keeps the copy and asks again (ADR-0086 step 4).
- A machine now also gets Agora's signed list of agents to install from its hub, once a day, when the hub keeps a release that carries one (`agora hub releases add`); the machine checks it under its own pinned release key exactly as a list from `agora update`, so a hub can delay a newer list but never forge or roll one back (ADR-0142 Amendment B).
- A release now carries Agora's own signed list of agents to install, signed with the release key for that use only. `agora update` keeps it and `agora hub releases add` keeps it beside the release; a machine whose owner added no list of their own offers installs from it, a list that does not check out never replaces the kept one, and `agora doctor` warns 30 days before it runs out (ADR-0142 Amendment B).
- The hub names a machine only from a client certificate sent alone. A chain through an intermediate certificate, which no Agora
  authority issues, no longer passes for a certificate of the hub's own authority after a takeover (t-1143).
- A shared board whose saved data cannot be restored refuses changes and keeps its saved copy for recovery (ADR-0148).
- The audit trail keeps terminal input as one row per terminal and minute ("Typed in a terminal 12 times") instead of a row for every keystroke batch, about a quarter of the rows a day; refusals, signed input and everything that waits for an answer stay their own rows, and `agora hub run` now stops cleanly on a stop request, writing the open minutes and ending its SSH tunnels (K14).

## 0.3.53

- Pasting text with a line break into a terminal now asks first when the program treats each line as Enter, with Cancel focused by default.
- In a window from 700 px up to the wide layout (a desktop app or browser at 120 % zoom or more), the side panel (Needs you, Changes, Board, Messages, Usage) now takes its own room and pushes the agent list and the panes aside instead of covering the terminal.
- `agora node trust --from-hub` lists a device that another of your devices approved as trusted on this machine for now, with when that ends, instead of as a device the machine does not trust yet.
- In the macOS desktop app, a link in an agent's reply now opens in your browser (a click did nothing), and after leaving full
  screen you can type at once, without clicking the page first (t-395).
- The new-machine controls tell the owner when the hub accepts direct connections on its own computer only, so they can allow local-network access or use a remote access address before joining another machine.
- SSH installation failures explain rejected release verification in the selected language and keep the remote tool diagnostics (t-969).
- The start window says the agent will work in an isolated copy of the folder, on a branch of its own, when "Create an isolated working copy" is checked, instead of saying it works in the folder itself.
- The task board removes the old local cards when their tasks move to a shared board.
- Team chat shows a message an agent sent to a channel of a project shared between machines once, to the channel, instead of once for each agent that got it.
- A machine reconnecting after a takeover must match its enrollment exactly (ADR-0086).
- A Claude Code agent now shows as Needs you for as long as its own question waits for you: a multiple-choice question it asks, the
  approval of a plan it wrote, or a confirm dialog such as a new MCP server. Before, it showed as idle a few seconds after the question
  appeared (t-1109).
- The terminal client's start panel lists under "Running now" only the agents that run, and an agent that ended with an error reads "Failed" instead of "Finished", as in the window.
- The desktop app on Windows no longer opens on a blank window: it shows the connect screen and the hub's page again, and still
  goes nowhere else (t-939).
- A node-local Review board can move to a shared project with Review enabled. The move preserves reports, subtasks, task-time anchors and file leases across reconnects and restarts.
- On **My machines** the owner can let a machine take over this Agora, or stop it, from the machine's menu; the browser signs it, and a card shows "Can take over this Agora…" while it may (ADR-0086 Amendment B).
- On a newly joined machine, saving the resume choice explains that it applies when Agora starts, including its first start. The guide explains how to sign in to that machine’s window.
- Requests to join, requests that need you, and address confirmation open one at a time. The open card stays in place and shows how many are waiting; the next opens after an answer or Later.
- The owner can allow a machine to keep a standby copy of the hub, and withdraw it, signed from one of their own devices: `agora hub standby allow|withdraw MACHINE | list` on the hub's machine; the hub checks and audits each one and never grants by itself (ADR-0086 Amendment B).
- On Linux the node now hears a shutdown before anything is stopped (it asks logind to wait a moment) and saves its agents' state first, so they come back to be resumed after the restart.
- The desktop app keeps its saved sign-in when a busy local port makes it use a temporary port: the next start tries the original port again (M2.5, t-967).
- The desktop app has Zoom In, Zoom Out and Actual Size in View, with ⌘=/⌘-/⌘0 on macOS. Windows and Linux keep Control keys available to terminal programs (M2.5, t-967).
- The desktop app signs in as "Desktop app" on its system, not as a plain "Browser"; the project filter says "1 machine", not "1 machine(s)".
- On a Mac, Option+Left and Option+Right in a terminal move a word again (they typed `;3D` in a default zsh).
- The audit trail is a hash chain: every row and its outcome are linked, and `agora hub audit verify [SEQ:HEX]` finds a row changed, removed or slipped in, and says whether a link seen before is still on the chain; the chain moves with an export and a takeover (ADR-0086 Amendment B).
- The node on the hub's machine reconnects after the hub's listen address changes, using its existing enrollment.
- Importing a Ghostty theme now uses its final foreground and background for cursor and selection colours that refer to them, regardless of line order (ADR-0113).
- Windows confinement (still off by default): a confined agent can no longer end the node, the holder, your shell or your other
  programs, nor take a name in your session that another program is about to use. Its token no longer holds your logon session; its
  own identity gets just what its programs need on your window station and desktop while it runs. Windows PowerShell 5.1 still does
  not start confined (`agora doctor` says why); a confined Shell runs cmd.
- `agora hub token rotate` replaces the hub's token for scripts; windows and scripts that used the old one are ended within a minute.
- A machine owner can enable a persistent local Review board and subtasks for selected projects, including while the hub is unreachable.
- A key the node holds no longer leaves the machine in the note an agent writes in a preview
  suggestion: the node replaces it, as it already did in messages and task titles (t-580).
- An idle agent is now told when messages from other agents wait for it: once their oldest is 20 s old, the node types one fixed line ("[Agora] N new message(s) for you … Read them with the agora-mesh inbox tool.") into a terminal agent whose screen it can read safely, or sends it as a prompt to a chat agent between turns; again only for new messages or 5 minutes later. It never carries a message's text. Turn it off with `mesh.tell_idle = false` in the node's policy, or limit it to some kinds; `agora doctor` shows the setting (ADR-0147).
- The window fixes from the 2026-12-03 real-machine runs: Activity gets fewer "Listed previews" rows (the window asks for
  previews only once the Preview pane is shown) and says a refusal in words instead of its code; the mode-switch card names a
  setting once ("Turbo", not "Turbo turbo"); two agents whose names read the same get their number, as in the terminal client
  ("shell · rose 2"); an agent stopped with its machine says so instead of "Finished", and a stopped chat agent's pane says Resume asks
  it to load its conversation; a request to join opens one dialog at a time and is said to be a machine's; the start window for a task
  chooses the project's folder by itself.
- A clipboard offer and **Copy last reply** keep emoji such as ✔️, ⚠️, 1️⃣, 👩‍💻 and 👍🏽 instead of refusing the whole text; any other invisible or direction-changing character still refuses it (ADR-0150, T106).
- **Copy last reply** in an agent's menu and the command palette (and Shift+R in the terminal client): the whole text of a terminal agent's last reply, read by its machine from the agent's own session file, shown before anything is copied (WrongStack first; ADR-0150).
- `agora doctor` says why an agent description in the manifests folder is not used: not valid TOML, a field that is not valid, or one made for a newer Agora ("needs a newer Agora (engine N)") (t-946).
- A machine's agent accounts are listed only to your own devices (the ones marked as yours with `agora node trust --from-hub`), as the default login already was; another person's trusted device is refused.
- The Usage panel opens with every machine at a glance: CPU busy, RAM used and the free space of one disk (the one running lowest,
  else the one holding the workspaces, else the fullest), each with a small bar. A disk running low or almost full says so in words and
  colour, an offline machine shows its last figures muted with when they were measured, and a row opens that machine on the machines
  page (ADR-0136).
- `agora down` no longer leaves the hub's SSH tunnels running, and a hub ended any other way has its tunnels ended at the next start, so the far machine's port is free again.
- A request whose words were too long to show whole is never offered "always": it can be allowed once or denied, and the card
  says that you see only its start (K13).
- A repository that carries a `.agent-project.json` is one project: the folder you typed `agora` in now uses the file's id, as a folder chosen in the window does, so it is listed once and a team member given it can start agents there.
- A machine that requires a signature for typing into its terminals now requires it for every way of typing into a terminal agent:
  `terminal.input`, a prompt and a dispatched task alike, and one grant for typing into an agent covers all three (ADR-0041
  Amendment A). A prompt to a chat agent is still gated by its own name.
- A machine can require that a single approval names what you read: with `approvals.signed_detail = required` in its policy it takes
  a single Allow or Deny only when the signature covers the request's action and words (`agora-approval-v2`), so a hub that shows
  other words makes the answer fail and the request stays waiting. The web window, the desktop app and the terminal client sign that
  way for a machine that says it checks it (ADR-0028 Amendment A).
- `agora status` and `agora doctor` say when this machine refused the hub's record because it does not trust the signing device as one of yours, which means it would not follow a move of the hub, and how to trust that device.
- In a structured agent's conversation, the line where a resumed conversation goes on (and where a fresh start begins) is a quiet divider, no longer a red "Something went wrong" box.
- A program in a terminal can offer a whole multi-line reply for the clipboard (OSC 52, up to 256 KiB): the window shows it in a
  wrapped, scrolling preview with its line count and a note that each pasted line runs as a command (and that a last line break
  runs it at once), and copies it only on Copy (#1263).
- `agora hub user projects`, `hub user list` and the "More than one project fits" choice name a folder reported for two projects (its checkout id and the id in its `.agent-project.json`) by each project's id, which grants it; before, both lines were identical and neither could be chosen by name.
- `agora --help` lists `agora hub fingerprint`, which the guides use to check a hub's certificate.

## 0.3.52

- WrongStack is found where its own installer puts it (`~/.wrongstack/bin`), even when the node was started from a service or a non-interactive shell whose `PATH` lacks that folder (#1262).
- The window refuses a layout file over 256 KiB before reading it, as the terminal client does, instead of loading it whole
  (t-832).
- `agora node enroll` keeps the hub's answer only when its certificate is for this machine's own key and node id and its CA is the
  one you gave; otherwise it says which check failed and changes nothing (t-832).
- In the desktop app, a link in a conversation, a terminal or Settings now opens in your browser, and the app window stays on
  the hub's page (ADR-0048, t-832).
- `agora hub import` and `agora hub takeover` refuse a hub database that holds a trigger, view, index or table the hub did not
  make, so a file edited to put back a removed device on every change cannot be brought in (ADR-0086, t-832).
- `agora hub import` and `agora hub takeover` now bring in the commits still in a hub database's write-ahead log. Before, a `hub.db`
  from a hub that stopped without closing it (a crash, a disk from a machine that died) could be imported with part or all of its
  state missing, while the import said it succeeded (ADR-0086, t-832).
- The install script checks that the program it downloads is the version asked for (by the release's signed manifest from 0.3.50), and does not replace a newer installed Agora with an older newest release unless you name that version (t-832).
- In the terminal client's plain view, an agent can no longer set your clipboard, the window title or links through its output when you open its terminal (t-832).
- `agora doctor` warns when the machine's policy asks for a signature to type into a terminal but not for the prompts and task dispatches that type into an agent's terminal too, and the recommended `signed_commands` line now includes them (ADR-0041).
- `agora node trust`, `untrust` and `enroll` refuse a `--data` folder that holds other things and none of a node's files, and say where the trust file went when they had to make the folder (t-621).
- A terminal agent's own state and plan-limit reports are now taken only from that agent's own processes, so another program on the machine can no longer speak for it (ADR-0118).
- In Settings → Agents, an agent under "Add an agent" that the machine's signed list offers now says "On this machine's list" and has its own Install button, which opens the same plan to read and sign.
- An agent that keeps running while its machine's Agora restarts (an update, a restart of the service) keeps the messages it had not read yet: they used to be lost with the restart.
- An agent on Linux or macOS can ask a Windows machine for a helper in a folder such as `D:\Projects\app` (and the other way round): the asking machine no longer judges the folder by its own system's path rules.
- Show each machine’s default Claude Code account in Usage for the owner.
- A long prompt for an agent that is not reading its input no longer holds up the machine: a person's prompt, a start's prompt and a helper's first prompt are typed in the background, in order, so the call answers at once and the other agents keep being supervised (seen on macOS, where a terminal takes about 1 KiB at a time).
- Show Claude Code’s five-hour and weekly subscription limits for each reporting Linux or macOS machine in Usage.
- On Windows, `agora doctor` says whether Windows Firewall lets other machines reach the hub when it listens beyond this machine:
  allowed, no rule (after Cancel or "public only" on the first-start prompt, which Windows does not show again, with where to allow
  it), or blocked by a rule.
- The Agents list shows each agent as a two-line card: its name on the first line, and on the second what it is doing and for how long, its worktree or branch, its machine, model and changed files. A "Needs you" section at the top lists the agents waiting for you, and each machine or project group counts the agents that need you and that are working. The second line also says what the agent is doing: what it asks you, the board task it holds, or a chat agent's latest line.
- Changes no longer lists an extra file with a shortened name when the diff is cut mid-header (ADR-0071).
- Deleting a theme no longer brings it back during sync when the deletion and last known edit have the same timestamp (ADR-0113).
- On a floor of the 3D Office, the board wall now has a label with the project board's name and how many tasks are in Backlog, In progress, Review and Done; click it to open the board.
- A hub that was taken over steps down as soon as a machine shows it the owner's newer record: it hands that record to the machines
  still on it, then serves nobody, and `agora hub record` says so. A machine finds the new hub's record only with its Agora's own
  key (ADR-0086 step 3).
- `agora hub takeover --from EXPORT` makes this machine the hub of your Agora from the old hub's last export, when that hub is gone:
  it makes its own new certificate authority, signs the move with this machine's terminal key (one of your own devices), names the
  machines that will have to join again, and writes the file `agora node follow` takes (ADR-0086 step 3).
- A machine follows its owner's takeover of the hub to another machine: it trusts the new hub's certificate authority, renews its own
  certificate there, and never goes back to the hub before it. `agora node follow FILE` does it by hand on a machine that cannot find
  the new hub, after the person compares its fingerprint; `agora status` says when a machine has not reached the new hub yet
  (ADR-0086 step 3).

## 0.3.51

- On macOS, giving a task to a terminal agent no longer keeps the window waiting when the agent's program is not reading its input at that moment; the task is still claimed and its prompt arrives as soon as the program reads.
- The 3D Office shows offline machines as closed buildings, with a padlock sign at the front, and gently pulses amber floor lights where an agent needs you.
- `agora hub record` prints, on the hub machine, the address record the owner confirmed: its name, addresses and certificate
  fingerprint, and the device that confirmed it (ADR-0086 step 2).
- The owner's window asks once to confirm the address of their Agora: its name, the addresses machines reach it on, and its certificate
  fingerprint. Confirming signs it with this device, so machines can find the Agora again at another address. The card comes back when
  the addresses change (ADR-0086 step 2).
- An agent's approval request keeps at most 512 bytes of its action and 4 KiB of its detail on the card, so a few very long requests can no longer push a waiting approval out of what a window receives.
- A window always connects, however full the shared board is. Long task titles and held paths that did not fit in its first message
  now follow right after it, so the board still shows all of them (G020).
- An agent's lease path is at most 1 KiB, the paths it holds at most 32 KiB together, and a task title at most 512 bytes, so no agent can make the hub's window snapshot too large for any window to open (G020).
- Activity and audit export now show separate approval decision rows, with the request kind, agent, machine, and whether it was allowed once, allowed always, or denied.
- Machines now keep your Agora's address record once one of the owner's own devices has confirmed it, each checking it itself; when the
  address a machine joined at stops answering, it reaches the hub at another address the record names. A machine never follows a record
  its owner's device did not sign, of another Agora, or older than the one it keeps. `agora status` shows the record a machine keeps.
  (Confirming the record from the window comes next.)
- Use `agora manual board` for the project task board, dispatch, Review, and the web and terminal controls.
- The terminal task board shows compact task context and subtask counts, expands held files on the selected task, and can filter and group by agent or machine.
- A machine now keeps which trusted devices are its owner's own (the hub's list of the owner's devices with a yes at the machine, or one
  added by hand), in a file beside the trusted devices so an older version still reads every device; another person's device trusted
  with `--include-others` is never marked. `agora node trust --from-hub` offers to mark an owner's device trusted before this, or
  approved from another device. Only marked devices will be able to confirm your Agora's address record.
- The web task board has compact cards, parent links, subtask progress, and quick agent and machine filters. Multi-machine projects can group tasks by machine.
- Shared task cards link to the saved conversation, workspace and Git commit recorded when the task was assigned.
- Agents are told how the board works: claim before you start, look at who else works and lease the files you change, report with a summary and refs, what Review then means, and how to pass on a task you cannot finish; a task given from the board says the same.
- An agent in a worktree the machine made for it shows its project's name, not the worktree's folder, so it reads as the same project as the others working on it (its own folder and branch stay on its card).
- Open a structured agent’s earlier saved conversation from its Start again notice or the terminal client’s command palette.
- Starting an agent from the window can choose which of the machine's accounts it uses (or the tool's own sign-in), for a kind the machine
  keeps accounts apart for; the choice is signed with the start, and an agent's pane names the account it runs under. A resumed agent
  keeps the account it started with.
- The 3D Office says what it shows: building and floor labels count the agents that need you, work, or rest, an offline machine says so, floor lights turn amber where an agent needs you, desk labels say what each agent is doing, a legend explains the pictures, and a floor and an agent up close are framed so their labels can be read (ADR-0129).
- On macOS, `agora join` says the Local Network permission is missing when the system refused its search's broadcasts even though one
  kind of send went out, and when the system refused the connection to the hub's address, instead of saying no hub answered or that the
  hub may not be running.
- `agora hub export FILE` and `agora hub import FILE [--replace]` move a hub's state to another disk or machine: the database's named
  tables only, never the CA key, the token or any other key; the import says what the machines need (the old CA carried by hand, or
  joining again) (ADR-0086).
- `agora join` without an address finds a hub that is open for new machines over IPv6 too (link-local multicast on each interface), and
  offers only the hub's address on the link it heard it on; the hub's fingerprint is still what the person confirms (ADR-0065).
- `agora join` without an address now says when the system refused its search for a hub (on macOS: allow `agora` under Privacy &
  Security > Local Network) instead of saying that no hub answered.
- `agora join` offers to trust the owner's devices right after the machine joins, with their fingerprints, as `agora node enroll` does
  (`--yes --fingerprint FP` for a script), so no `agora node trust --from-hub` needs typing afterwards (ADR-0065).
- When a machine asks to join while pairing is open, the owner's phone or chat gets a notice (ntfy or webhook): at most one a minute, with
  how many requests wait and a link to the machines page, never the number to compare or the machine's address (ADR-0065).
- A machine can update itself: `update.auto = stable` (or `preview`) in its policy file applies the newest signed release of the channel
  it follows that its hub keeps, an hour after its release and at a random moment within half an hour, with the same checks as an update
  from the window; `agora status` and the machine's card say whether it updates itself, why not when it is set, and its last update by
  itself (ADR-0019, t-645).
- Fixed: updating machines from the window no longer waits forever on the first machine: a machine back on the new version counts as
  updated, the machine says when its update was put back, and a put-back said later stops the rest of a whole-fleet update (ADR-0019,
  t-645).
- Updating machines from the window knows which machine also runs your Agora: the whole-fleet update takes it last, and only its
  dialog says that your Agora starts with the new version the next time it starts (ADR-0019, t-645).
- Shared task cards show the current owner’s workspace and branch and can open the agent’s conversation, workspace files, and Git history.
- The whole fleet can be updated from the window: **Update machines…** on the machines page lists every machine that can move with its
  versions and the hub's, then updates them one at a time, each at its own signed decision; the next is asked only when the previous
  runs its new version, and the first one that does not update stops the rest and says where (ADR-0019, t-645).
- A machine can be updated from the window: **Update to X** in its **More** menu (the owner, a machine that takes updates from its
  hub) says what will happen, signs this device's decision over exactly that release, and follows the update until the machine runs
  the new version or says why it did not (ADR-0019, t-645).
- A Windows node no longer answers a GitHub webhook delivery with "408 Request Timeout" when the delivery body arrives after the connection was accepted.
- File leases treat composed and decomposed Unicode versions of the same path as one lease.
- A browser the owner removed from their devices could never be approved again (its key stayed removed); Settings → This device now
  says so and offers to start again with a new key, which then waits for approval like any new browser.
- Looking at an agent's terminal on a machine that asks for a typing grant no longer asks "Allow typing?" on its own: the
  terminal's automatic replies (focus, cursor position, device attributes) are not typing. A key you press still asks.
- Verify existing SSH node binaries against the signed release manifest before running them. Reuse matching binaries and download verified replacements for mismatches.
- Verify official SSH installs with the built-in release key by default. A release key pinned on the hub still takes precedence.
- Apply the signed release manifest requirement to versions from 0.3.50 with build metadata such as `0.3.50+local`.
- SSH installs for releases from 0.3.50 verify the release manifest and check the downloaded binary's target, size and SHA-256 before running it.
- The changes view shows submodule updates as commit IDs, regardless of the repository’s diff format setting.
- The GitHub webhook receiver can accept several deliveries at once and closes connections that take too long to send headers.
- Busy GitHub webhook receivers write only the delivery being saved or forwarded, reducing journal write latency.
- Preparing GitHub actions reuses the repository’s read token while it is valid for the current connection.
- GitHub investigation reports from agents now reject hidden characters in the summary or draft and identify where they appear.
- GitHub investigation reports retry briefly when the node is busy.
- An owner can register local Git object stores so reference and shared clones work in the changes view and can create worktrees.
- For newly created worktrees, the node refuses Git requests if the repository’s alternate object-store settings change.
- File leases recognize alternate capitalization of the same path across machines. The board keeps the spelling supplied with the lease.
- The changes view shows files from the selected folder even when that folder is inside another agent’s Git checkout. If the Git directory changes while the view loads, the node discards the result.
- In `agora tui`, the review of an agent's changes can read a file the whole diff did not reach on its own: `n` and `p` pick one,
  Enter reads it, and q comes back to the whole review.

## 0.3.50

- An agent working in a folder that is its own Git repository can no longer make the changes view show files from elsewhere on your
  machine. Before, by pointing that repository's `core.worktree` (or a `commondir` in its `.git`) at another folder of yours, an agent could
  get the node to show that folder's files in the agent's diff. The node now pins its own git to the folder and refuses a `.git` that
  borrows another repository's data (a `commondir`, alternates, a link inside it) or names one outside the folder. Such a folder (a
  submodule, a separate git dir, a moved worktree whose link back is stale) is no longer read by the node: no changes, and it cannot be
  added as a project.
- An opt-in local post-commit hook can wake the machine's Git watcher early while confirmed pushes stay tied to GitHub evidence.
- Clear earlier tool output when an ACP agent updates it with an empty text block (ADR-0090).
- A machine joining a shared project no longer makes the board wait again for machines whose handover deadline already passed (ADR-0039).
- Restore distinct pane IDs when an imported layout repeats a very large numeric ID (ADR-0068).
- Keep layout menus within the visible area when the on-screen keyboard covers the button (ADR-0068).
- Preserve the relative widths or heights of imported panes when their split weights are large enough to overflow their total (ADR-0068).
- Clear terminal search highlights as soon as the search box is emptied.
- Discard touch movement made while the terminal program owns the mouse so it cannot scroll or send arrow keys later.
- Wheel notches in the web terminal move three lines even after a partial trackpad swipe.
- Reject unfinished block comments and invalid values split by comments when importing JSONC themes (ADR-0113).
- Import VS Code and Windows Terminal themes with line comments and carriage-return line endings (ADR-0113).
- Preserve an explicit Alacritty YAML colour when it appears before a merge with defaults (ADR-0113).
- A Helper preset's name and instruction lose every invisible character the window hides elsewhere (soft hyphens and zero-width spaces a paste carries among them), so one preset can no longer read as another in the picker (ADR-0057).
- Settings → Agents offers **Go back to X** for a version a machine keeps from an earlier install, when the list allows a range of
  versions: the machine switches back to it without downloading anything. Only versions installed by this release or later, from the
  list's current publisher, are offered.
- The terminal client's chat pane now scrolls back with the wheel, and at the top loads earlier messages from the machine's
  transcript, keeping your place (M3.3, ADR-0089).
- Confined agents on Linux can no longer change what your own git runs. Before, an agent confined to its worktree could write the shared
  `.git` folder of your checkout, its hooks and config included, and your next `git commit` or `git status` there ran what it planted,
  outside the confinement. It now writes only what a commit needs, as on macOS and Windows. So a confined agent on Linux can't delete a
  branch or tag, or change the shared Git config (`git push -u`, `git config`); run those from your own checkout. A hook or setting an
  agent wrote before this change stays: check `.git/hooks` and `.git/config` of checkouts agents worked in.
- The Agents list hides a helper’s “started by” note when the row is too narrow to read it. The row’s tooltip still names the parent.
- A resumed agent's conversation says where it goes on, and an agent started again says its earlier conversation is kept on the
  machine.
- `workspaces.log` now says `window` for a clean-up asked from the window, instead of `cli` (t-325).
- Terminal, chat and Shell agents have distinct monitors and desk equipment in the 3D Office, with live status indicators on their screens.
- Confined agents on Linux and macOS can no longer signal processes they didn't start. Before, an agent confined to its folder could end or stop the
  node, the terminal holder (and every agent it keeps), other agents, your shell, or every process of yours at once. On kernels with
  Landlock scopes (Linux 6.12 or newer) a confined agent now signals only what it started itself; a `kill` aimed at anything else, `kill -0`
  included, fails with "Operation not permitted". On macOS a confined agent likewise signals only its own processes. On Windows a confined agent already could not end or suspend a process it didn't start; that is now tested.
- A confined agent's private temp folder (macOS and Windows) is removed with its worktree, and on Windows it is private to you from the moment it is made
- A confined agent on macOS can no longer open the machine's serial ports (`/dev/tty.*`, `/dev/cu.*`: Bluetooth and USB adapters, the debug
  console), even with `sandbox.write = /dev/pts` in the node's policy (G014 review).
- A conversation keeps its whole history: "Load earlier messages" at the top reads older pages from the machine's saved transcript
  (ADR-0089).
- `agora adapter install` refuses a registry package holding a file name Windows gives a second meaning (a reserved device name such as `CON` or `NUL`, a name ending in a dot or a space, an 8.3 short name or a wildcard), on every system, as it already refused a colon
- Agent figures in the 3D Office cast soft shadows onto the floor and garden terrace as they move. Their feet meet the ground as they walk in the garden.
- `agora node trust`, `untrust` and `enroll` given the Agora home as `--data` now refuse and name the data folder inside it, instead of
  writing a trust file the node never reads and saying the device could answer approvals (t-673, from t-621).
- A tracking machine can receive verified GitHub App webhooks behind its HTTPS proxy and reconcile project items through its regular GitHub check.
- A shell opened on a phone no longer comes up blank: a repaint leaves out the blank end of each row, so a window narrower than the
  terminal keeps the prompt on screen when it shrinks.
- The 3D Office brings the camera closer when you select an agent. Up close, agents swing their arms and legs while walking, type at their desks, and gesture at the task board.
- After `agora update` (or an install) replaced the program while a node kept running, agents that node started on Linux got
  hooks and MCP settings naming `agora (deleted)` and failed to run them; the node now names the program where it is.
- The 3D Office frames the campus more closely, groups buildings into compact blocks and adds gardens along the perimeter.
- The 3D Office has a more detailed campus and furnished floors, with distinct robot silhouettes for different agent kinds.
- Windows confinement: `agora doctor` says that confined agents reach only the pipes and sockets they were given, and an AF_UNIX socket file listed in `sandbox.sockets` is opened to confined agents while they run (a named pipe listed there is ignored and named)
- The title bar's map icon now shows the 3D Office over the whole window (Back to the window or Esc returns), and desk labels on a
  full floor no longer cover each other.
- Git works again in confined agents on machines with a global ignore file. If you had `~/.config/git/ignore` (or
  `~/.config/git/attributes`, or set `core.excludesFile`), every git command in a confined agent stopped with "cannot use … as an exclude
  file". The node now gives each confined agent a copy of those two files, so your ignore rules apply and your home folder stays closed.
- Windows confinement: an agent whose program is named by bare name (found on `PATH`) can read the folder that program starts from and the files in it, and for an npm command shim the one package it runs, so a tool that loads files from beside its program, or an npm-installed tool, works confined
- Confined agents on Linux and macOS can no longer reach your other terminals. Before, an agent confined to its folder could read what you typed in
  another terminal (another agent's, or your own shell) and write into it. Each confined agent now gets its own terminal and the usual
  device files only. A program that makes a terminal of its own (`tmux`, `script`, `expect`) now fails in a confined agent unless you add
  `sandbox.write = /dev/pts` to the node's policy, which gives every confined agent all your terminals again; `agora doctor` warns about
  that line.
- The 3D Office stays smooth while agents change state: a change repaints that desk and its mark instead of rebuilding the whole
  campus.
- A map icon at the top right of the window opens the 3D Office in one click, from the window or any other page; the Map panel
  remembers whether you last used the map or the 3D Office.
- Agents can suggest a GitHub action with an investigation report. Project owners can review the linked draft in Projects.
- `agora tui` lists every changed file too: the Changes panel marks a file the cut diff does not reach "not read", and the review
  (`r`) lists those files with how they changed (ADR-0071).
- The review screen lists every changed file even when the changes are larger than 512 KiB: files with no lines on screen are
  marked "not read", the notice says how many, and each can be read on its own (ADR-0071).
- Settings → Agents offers **Go back to X** when a machine's signed agent list names a version below the one installed (a publisher
  withdrew a release): the machine plans it, the card says it is going back, and your device signs exactly that.
- `agora hub releases add VERSION | list | remove VERSION` keeps releases on the hub's machine for its nodes: a release is kept only
  when its signed manifest checks out against the release key and every binary is the one it names; the newest three of each channel
  stay (ADR-0019, t-601).
- `agora update` and `agora hub releases add` refuse a `--release-key FILE` that does not exist, instead of checking with the key
  the program carries: a mistyped path never means another release key (ADR-0019).
- Signing an ACP agent in from the window: a way that runs the agent's own sign-in in a terminal now runs it on its machine and shows
  that terminal in the card; when it ends well the agent starts (ADR-0092).
- The terminal client can clean up a machine's workspaces: "Clean up workspaces on a machine…" in its command palette lists what can go
  (nothing would be lost) and what stays and why, then removes those or only the build output, signed by this device. Owner only.

## 0.3.49

- An ACP agent that could not start because nobody signed it in on its machine now waits there for you: the window shows how it signs in, and choosing one signs it in and starts it, at your device's signature (ADR-0092).
- The project owner can draft reopening a closed GitHub issue by number and check the actual issue state after an unconfirmed close or reopen.
- The project owner can send a reviewed GitHub action with a trusted-device signature and check its delivery in the project.
- Settings → Agents shows **Install on this machine** on a machine that keeps a signed agent list: each agent with how it stands
  there, and Install or Update, which opens the machine's own plan (publisher, version, where it comes from and goes) for you to
  approve. Your device signs exactly what it shows, and agents already running keep their program.
- A machine can now install a coding agent's program when the window asks, from a signed list its owner keeps on it with
  `agora agent source add FILE`: the node plans the install itself, a person's trusted device signs exactly that plan, and only the
  hub's owner can ask. `agents.install = off` in the node's policy turns it off. The window's "Add an agent" card follows (ADR-0142).
- A message sent to Claude Code, Codex or WrongStack in its first two minutes is typed only once its input box shows, and sent only
  when the box holds exactly that text, so it can no longer answer a sign-in or "trust this folder" question by accident. Until the
  box shows, the message is refused with a reason ("still starting") and can be sent again (ADR-0145).
- Helper's first message, in the window and the terminal client, now also reaches Claude Code, Codex and WrongStack when they run in a terminal, on machines that wait for the agent's ready screen before typing it; elsewhere the start window still says it is not sent (ADR-0145).
- A confined agent can now use an agent account: the account's folder moves beside the node's data folder at the next start (Linux,
  macOS and Windows), and an account a confined agent used is refused to a less confined launch until `agora node account trust` (ADR-0134)
- The window shows how each agent is confined ("Confined to its folder", with "no network" where it is), and when its machine now confines that kind of agent more, that starting it again applies the stricter setting (ADR-0047).
- An agent that needs signing in names the command that signs it in only when it can show that command exactly; a longer or unusual one is no longer shown cut short (t-591).
- On Windows, a node's control channel and an agent's mesh endpoint keep their pipe name after a failed connection, so another local
  program cannot take the name over in that moment (t-582 review, W6).
- On Windows, an agent whose kind names its program by bare name now starts the copy its own `PATH` finds, as the agent's tools see
  it, instead of searching the node's or holder's `PATH`; a program on the agent's `PATH` only is no longer "not found" (t-582
  review, W3).
- On Windows, stopping an agent whose own program had already exited now also ends what it left running in its terminal's job, at once
  instead of when the terminal is let go (t-582 review, W4).
- An ACP agent that nobody has signed in on the machine no longer fails to start with a generic refusal: the window says it needs signing in
  there, lists the sign-in methods it offers and, for a terminal method, the command that signs it in (`agent.sign_in_required`).
- `opencode` run by hand in a Shell now shows its state (working, needs you, idle) from its own screen (M8.7)
- In the terminal client and the command line, an invisible or direction-changing character in text from an agent or another machine
  (such as a right-to-left override in a name) is shown as an escape like `\u{202e}`, as the web window already does
- `scripts/update-acp-registry.sh` brings the ACP registry's agents up to date for review: it converts the newest registry and lists new and
  removed agents, version bumps and changed download hashes, and refuses (exit 3) a hash changed without a new version.
- On Windows, an agent's terminal process is now in its job before it runs, so programs it starts at once are held to the agent's
  memory and CPU limits and end with it, instead of slipping out in its first moment (t-582 review, W2).
- The window's page may open WebSockets only to the address it was opened at (`connect-src`), not to any host, when the hub is reached
  by a name or address that is not a loopback one; behind a proxy that keeps `localhost` as the Host, and in the desktop app, the policy
  stays as it was.
- On Windows, resizing the window of an agent whose terminal had just ended no longer reaches the terminal's freed pseudoconsole; it is
  refused instead (t-582 review, W1).
- The file view and the review screen draw hidden and direction-changing characters in code as escapes (`\u{202e}`) and say when a file
  holds any, so a change cannot read differently from what it does ("Trojan Source").
- `agora update` and `agora hub ssh install` check that a downloaded release says it is the version it was fetched as before installing
  it, so a release host cannot pass off an older signed release as a newer one. An older version is installed only when asked for by
  name (`agora update --version X`), and the command says it is older.
- `agora hub ssh install` gives the new machine its one-time enrollment code on standard input instead of on the command line, where
  other users of either machine could read it from the process list and enroll a machine of their own first. `agora node enroll`
  takes `--code -` for this.
- A key the node holds no longer leaves the machine inside an agent's error output (an adapter's last lines), in the lines another
  machine's agent reads of a helper, or in a refused helper start's folder: the node replaces it, as it already did in messages and
  task titles
- `agora adapter install` refuses a package with a file name that holds a colon. On Windows such a name (`C:/...`, `C:x`) is a drive,
  so the file would have been written outside the adapter's folder; a stream name (`run:s`) is refused too.
- A token in a repository's remote address (`?private_token=…`) no longer becomes part of the project's id that the hub and every
  window see; such a project gets a new id without it once its machines run this release. If a Git remote of yours carried a token
  in its query, that token was sent to the hub and kept in its history: revoke it at your Git provider
- An agent asking to lock files with a pattern such as `src/*.rs` is now told it cannot, instead of getting a lock that protected
  nothing; it locks the files or their folder
- Error details that come from an agent's adapter (such as the end of its error output) are shown as text: control characters in
  them can no longer move the cursor, hide a line or set your clipboard in your terminal
- `agora agent list` now says when a running agent kept from before the machine's confinement was raised would be confined more
  by a restart, and when how it was confined is not known (ADR-0047)
- `agora node account remove` now refuses only while an agent that started with that account runs or waits to be resumed, not while
  any agent of its kind does; the node keeps the account each run started with in its session ledger (ADR-0134)
- An adapter that writes more than 64 MiB before its session starts is stopped and the start fails, instead of the node holding all
  of it; a resumed agent replaying a long conversation still starts as before
- On Linux, a shared MCP server's own child processes (such as the real server `npx` starts) now end with its launcher when the
  launcher is killed outright, as on macOS, instead of running on until their input closed
- A WrongStack agent waiting on its provider list (its saved model is no longer usable) or on its first-run setup menu now shows
  that it needs you, instead of no state (M8.7)
- An adapter that writes faster than the node can handle now waits for the node instead of filling its memory: the node holds at most
  64 events (8 MiB) of it at a time and reads on as it catches up, and nothing is lost
- With two projects or more, each project has a colour on its folder icon in the Agents list and an agent's header, changed from
  its heading's menu when the list is grouped by project; in the terminal client a project heading's name is drawn in it
  (ADR-0113)
- An agent can have at most 8 requests waiting for you at once; one more is refused without a card, so an agent cannot flood your
  windows with requests
- A manifest's screen rules are bounded (64 rules a list, 16 conditions a rule, 32 regexes, each within 256 KiB compiled), so a
  short manifest can no longer make the node use hundreds of MiB for each of its agents. A manifest of your own in the manifests
  folder past these limits (or with a regex as large as `\w{20}`) is no longer loaded after this update, and its kind is not
  offered: the node's log says which file and which field (`manifests: <file> is not loaded: manifest field is invalid: rules`),
  and `agora agent explain <kind>` and `agora doctor` name it too. The manifests this release ships are well within the limits
- With two machines or more, each machine has a frame colour: an agent's pane bar is underlined in its machine's colour, and a
  machine card's Frame colour row changes it on this device; in the terminal client the tab in front is marked in its machine's
  colour (ADR-0113)
- An agent's task list on a big board is answered in part instead of failing: open and claimed tasks first, finished ones newest first
  (with `status: done` paging back through older ones), and a note saying how many were left out
- An agent's board calls are bounded: at most 30 new tasks a minute, 64 paths in one lease, 256 paths held at once and 32
  dependencies per task, so one agent can no longer flood a project's board or send the hub tens of thousands of lease events in
  one call
- A screen a program drew inside a synchronized update it never ended, and then waited with nothing more (a question waiting for a
  key), now reaches the agent's state, a window that opens it and the terminal client within about a second; before, it stayed
  unseen until the program wrote something else
- Plugins run in the Linux desktop app: its webview (WebKitGTK) refused a plugin frame's own script under the hub's frame policy,
  which now also names the page's own address (ADR-0114)
- An agent whose program failed now says "Ended with an error (exit code N)" in the header of its own full-size view, as Home and its
  tab do, instead of "Finished" (RM-65)
- The project GitHub tab can preview an action draft against the latest item revision through its connected machine.
- The owner can clean up a machine's workspaces from the window: **Clean up workspaces** in the machine's More menu lists what can
  go and what stays and why, frees the build output alone, and removes only what loses nothing; a closed agent has Remove workspace… for its own (ADR-0064)
- Settings shows where you're signed in, with the browser, address and time of each session, and signs out any of them; while the hub is reachable from the internet through a proxy, every window says so on every screen (ADR-0067).
- The terminal client can start Helper: "Start Helper in a folder" in its commands starts the first agent the bundled preset
  suggests that the machine has installed, with the same signed start as any folder start, and sends a chat agent its first message
  once it is ready (ADR-0096)
- On Windows with confinement on, `agora down` now takes back the permissions of a confined agent it ends, instead of leaving them on
  the agent's folders until the node starts again (ADR-0050).
- Switching between light and dark (or following the system) now changes every row and button at once, instead of fading them for a
  moment in the other theme's colours
- Send a GitHub pull request or issue to the shared project board from the 3D Office. The Office shows the acknowledged task and traces its delivery to a board in the campus. Project owners can also prepare GitHub action drafts there.
- The hub owner can draft and discard GitHub actions from a project's GitHub tab before any action is sent.
- The Preview panel no longer stays blank when it is drawn before the hub's first answer about previews (ADR-0088).
- Project owners can add an open GitHub pull request or issue to the project’s task board and give it to an agent. Adding it again reuses the active task.
- The project board can be filtered (by title, parent task or agent), sorted (added, newest, A–Z) and grouped by column or by agent,
  in the window only: nothing is sent and no task changes (ADR-0096)
- On Windows with confinement on, a node that stopped while a confined agent ran no longer leaves that agent's permission record
  behind for good: the next node start takes back what was granted and removes the record, instead of retrying a folder it was never
  allowed to change (`System32`) at every start (ADR-0050).
- Codex agents get the MCP servers you share in Settings → Shared, as Claude Code agents do; a server that needs a secret still gets it
  only through Agora's launcher, never on the command line. Codex sessions started after a machine's update get them (ADR-0122)
- **Helper**: start an agent ready for chores (writing up or splitting tasks) from the command palette with **Start Helper**. It is one
  of your agents, started through the usual start window with its own sign-in and the usual approvals; the first one of WrongStack,
  opencode, Claude Code or Codex your machine has is chosen (the one you picked last on that machine next time), and an agent with a chat
  view gets Helper's first message once it is ready. "Give to an agent" offers Helper first, and says so and offers **Add an agent** when
  no machine of the project has an agent yet. Settings → Helper lets you add your own (agents in order, folder, model, effort, first
  message), kept in this browser. The board can now filter its tasks, sort them (added, newest, A–Z) and group them by column or by agent
  (ADR-0096)

## 0.3.48

- Visit a dedicated GitHub building in the 3D Office to inspect a project's pull requests, issues, and local commit history. Updates observed by the existing tracker travel to the machine assigned to that repository.
- A project's GitHub tab tracks open pull requests and issues, including draft and check status, on a configured machine. Check results stay available when that machine is offline.
- The 3D Office opens with a campus overview of agents who need you, active project work, and recent deliveries between buildings. Filter the scene to a shared project across machines, visit any of its floors, or trace a capsule route.
- `agora node account` makes agent accounts on a machine, each in a folder of its own, signs them in there and chooses the one a kind
  starts with; a chosen account is used or the start is refused, never swapped for another login (ADR-0134; for kinds whose
  description names their configuration folder)
- Follow agents from the 3D Office garden back to work, with directional trails, live arrival labels, and the task title when a delivery calls them in.
- Agora can read Claude Code's plan limits from its status line: the node starts it with a status line of its own that reports the
  five-hour and weekly windows and then shows your own status line as before. Ready, but off until it is checked on a real Claude Code
  version (ADR-0091)
- Claude Code agents report their state through Claude Code's own hooks (Linux and macOS): a prompt, a tool, a permission
  question and the end of a turn show at once instead of after the screen is read (ADR-0118)
- On macOS a shared MCP server no longer outlives its launcher when the launcher is killed outright: it ends with everything it
  started, as it already did on Linux
- Idle agents walk in 3D Office gardens and return to their floors when work arrives.
- An answer given in an agent's full-size view that a machine refuses (for one, a machine that does not trust this browser yet) now says why there, as Home does, instead of leaving the request as it was without a word.
- Walk through a 3D Office floor at eye level, with keyboard and touch movement and nearby desk and board inspection.
- On a machine that joined a hub elsewhere, plain `agora` opens the hub's window through this machine's node when its interface is
  the browser, as `agora web` does there, instead of only saying that Agora runs (ADR-0056)
- The Projects panel summarizes work across machines. Open any project to see its task board, workspace folders and locked files.
- `agora agent install` installs an agent whose release ships as a `.tar.gz`: only the one program the signed list names is taken out
  of it, and an archive with unsafe paths, links out of it or a missing or doubled program installs nothing (ADR-0087)
- A machine whose policy file exists but cannot be read starts no agents instead of starting them unconfined, says why in its own
  words, and `agora doctor` names the file (ADR-0047)
- Find and inspect agents in the 3D Office with campus search, top view, project boards and message routes.
- Typing into one terminal stays quick while other terminals in the same window flood output: the web window and the terminal
  client tell the hub how much they have read, and the hub sends no more than they can take, keeping the rest in turn per terminal
  (ADR-0139)
- Give the 3D Office distinct cutaway buildings, landscaped courtyards, detailed rooms and a central pneumatic sorting pavilion.
- Open 3D Office from Map to explore machines, project floors and agent desks, with live approvals, shared tasks, paper planes and pneumatic message capsules.
- A name you give an agent in the agent list is the same on your phone and your other browsers: the hub keeps it with your own
  settings, and clearing a name clears it everywhere (ADR-0140). With an older hub the name stays in that browser, as before
- On Windows with confinement switched on, an agent kept through a node restart whose process later ends is started again confined and still reaches the mesh, instead of losing it.
- A terminal you type into keeps showing your keys while other terminals in the same window flood output: the hub sends each
  terminal's output in turn instead of in one line, and when a window falls far behind it restarts only the terminal furthest
  behind, never a quiet one (ADR-0022)
- On macOS (and in any shell that does not export `HOSTNAME`) the terminal client names itself after the machine again: it
  registered as "Terminal on " with no name, so it could not be told apart when trusting devices
- A second agent program run by hand in the same Shell shows its state again: after the first one ended, a later `claude` or `codex`
  in that terminal was recognised but its state stayed unknown (ADR-0094, M8.7)
- WrongStack 1.7 is read again: its state (idle, working, needs you) shows whether it was started as an agent or by hand in a Shell,
  and its "Continue anyway?" question when started by hand counts as needing you (ADR-0094, M8.7)

## 0.3.47

- The Files pane no longer shows or opens git's own folder when it is reached by another name: on Windows its 8.3 short name (`GIT~1`), and on every system a link that leads into it.
- A task board merged from an older hub's boards for one project checks its agents' runs from the earliest point any of those boards was stored, so an agent started after one of them was stored never inherits that board's file leases or claimed tasks, whichever board is read first (ADR-0115).
- The terminal client's task picker skips machines that the hub reports cannot take tasks (ADR-0132).
- A node whose link folder is joined again under another name while it runs keeps connecting as the machine it is, with its latest certificate, and its log says to restart it to connect under the new name, instead of being refused by the hub on every try; the log says so again when that certificate nears its end and when it has ended.
- On Linux systems whose home folders live in `/var` (Fedora Atomic, Silverblue), and with a node folder in `/var/lib`, agents can be confined: the read grant on `/var` now leaves out the home and the node's folder instead of refusing every confined start.

## 0.3.46

- A node can confine only some agents: `sandbox.kind.<kind> = worktree` or `sandbox.project.<project id> = worktree` in its policy raise the level for that kind or project (they never lower `sandbox`), and a helper is never started less confined than the agent asking for it.
- The shared items page says why a machine refuses a server at an address that needs a secret (the address is not in its share.secret_urls, or it keeps agents off the network) instead of a bare "refused".
- On a Mac, a disk running low shows once (as `/`), not twice: the system and data volumes share one disk.
- The hub's audit trail names the forward and its port for each preview entry (`forward_id`, `port`).
- A machine's owner can allow previews of named ports below 1024 (`preview.privileged_ports = 80, 443`) and refuse previews of ports or ranges (`preview.denied_ports = 5432, 9000-9100`) in the node's policy file; the window says when the owner does not allow a port.
- The node keeps a record of every start of a shared server that needs a secret (`<data>/shared-items/launch.log`: when, which item, which agent, the outcome; never the secret).
- The phone's Home leads with a disk running low on any online machine, as the desktop's Home does.
- An agent kept running through a node restart without a record of what it was started with no longer gets shared servers or skills removed since then back when it crashes and restarts.
- On Linux and macOS, a confined agent whose kind reports its state through hooks now gets its hooks file too, read only, instead of keeping to what its screen shows.
- A shared skill whose name or file name Windows reserves (`con`, `nul`, `com1`, `aux.md`, …) or that ends in a dot is refused when it is published, instead of failing later on every Windows machine.
- On Linux, a confined agent is refused when one of the folders or files it is given leads into the node's own folders through a link (its keys, its data), except its installed agents and worktrees, also when the link is swapped in while the agent starts.
- On Linux, a confined agent is refused when a folder it may write lies inside the node's data folder (an owner's `sandbox.write` entry there, or a node started with `--worktrees` inside its data folder), since it could rewrite what the node keeps there for other agents.
- On macOS, a confined agent can read the shared skills and MCP servers it is given; before, confinement kept it out of them.
- In the narrowest agent list, a helper's row keeps at least eight characters of its name (its "started by" and machine move to the row's tooltip there), the row's ⋯ menu no longer takes room until it shows, and Tab onto a row the list scrolls into view keeps the bolt's tooltip open.
- In a very narrow window, a choice whose words do not fit (such as "Until its run ends" when another machine asks to start an agent) ends in an ellipsis instead of being cut at both ends, and the page no longer scrolls sideways.
- On Windows, a character typed with AltGr in a text field (such as `@` on a Turkish keyboard) stays text even when the browser does not report AltGr, instead of running a Ctrl+Alt shortcut.
- An agent restarted after a crash no longer keeps shared skills and servers the owner removed or replaced since it was launched.
- The chat composer's Send is a round button with an arrow up; while the agent works and nothing is typed it turns into a square that
  stops the turn, as in other coding tools. Typing turns it back into Send, which queues the message.
- A chat agent's tool calls have a new look: each group is a card whose header counts the steps, shows a red "1 failed" pill when
  calls failed and a thin strip with one segment per step; the steps stand on a timeline with round icons coloured by what they do
  (read blue, search violet, edit amber, run green, a failed call red), finished reads in a row fold into one "Read 3 files" row, a
  file shows as a dim folder and a bold file name, and what a failed command printed is shown open under its row (ADR-0138).
- An agent the holder kept running through a node restart still shows the shared skills and servers it was started with, instead of an empty list.
- A shared board the hub restores after it restarted no longer leaves an agent's old leases and claims with a new run that took the agent's id before the board was first used.
- Skills shared with agents reach Claude Code as the plugin `shared-with-agents` (`shared-with-agents:<name>`), not `shared`, which a person's own plugin could already be called.
- A held agent's terminal no longer stalls when the holder is slow to answer whether the agent ended: the node asks on a thread of its own and the terminal waits at most 50 ms for the answer.
- The node policy line `workspaces.build_output = dist, .venv` names more build output folders the node removes from a left-behind worktree it made, after the grace period, under the same guards as `target/` and `node_modules/` (a real top-level folder git ignores, holding nothing tracked).
- `agora hub` and the guides no longer tell you to trust the hub's own certificate authority to silence the browser's warning: accept the warning for the hub's address after checking `agora hub fingerprint`, and use `agora remote tailscale --serve` for a certificate browsers trust; a CA added to a device's trusted certificates would vouch for every site.
- An agent's `ask` to a `<node>/<agent>` address that is not on its own machine is refused at once with `mesh.recipient_remote` (questions are answered only on the asker's machine; send a message instead), instead of `mesh.recipient_unknown` for an id `agents_list` shows.
- A member now sees a shared-board handoff or message written by the hub when both agents are in a project they can see.
- Shared MCP server URLs now refuse malformed bracketed hosts instead of signing an unusable HTTPS address (ADR-0122).
- A shared remote MCP server URL with a missing, non-numeric or out-of-range port is refused when published.
- A shared remote MCP server URL with a username or password in the address is refused when published; credentials stay as `{secret:NAME}` references.
- On a shared board, an agent that ends and starts again as a new process no longer keeps the old process's claimed tasks and file leases, also when nothing used the board in between.
- A task an agent holds stays its own when its machine's node restarts while the agent keeps running, so no other agent can take it in between.
- A shared MCP server whose newer version the hub lists is no longer started at its old version, also before the newer one is fetched.
- An agent kept running through a node restart and later restarted (for example after its process ended) stays on the mesh: it is started again with its mesh configuration, as at its first launch.
- After a node restart, an agent the holder kept gets its shared MCP servers that need a secret back through the same launcher, once the node has read the hub's list again; before, the agent had to restart.
- In a text field AltGr types its character on Windows instead of running a Ctrl+Alt binding, and a key chord started elsewhere no longer takes a key meant for a terminal. A theme file that grows after its size was checked is no longer read whole.
- The terminal client draws the Files and File manager panels of a layout: the pane's agent's top folder, the entries holding changed files marked, and in the file manager each file's size and the folder's counts.
- The terminal client draws the Conversation panel of a layout, and a chat agent's pane that has not the keyboard shows its conversation instead of a hint.
- A theme pack forgotten in the same moment it was added now stays forgotten on the person's other devices.
- The terminal client's board has the owner's settings: `S` sets where accepted tasks are posted, whether whoever gave a task hears it was accepted, and whether idle agents take marked tasks; `m` offers a Backlog task to idle agents.
- The terminal client draws the Changes panel of a layout: the files the pane's agent changed, with their lines added and removed.
- The terminal client's team chat shows accepted-task notices among the messages: the owner's channel notices and the tasks you gave.
- In the terminal client, `e` on an agent lists what it may start without asking (its machine's helper grants and the standing grants other machines keep for it) and takes one back.
- The terminal client's board shows each task's handoff deliveries, and `u` acknowledges an unconfirmed one.
- The terminal client's board has the Review column: read an agent's report and, as the owner, accept it into Done or return it to Backlog; cards show parent tasks and accepted subtasks, and the board lists the files its agents hold.
- The terminal client draws the Shared tasks panel of a layout: every project's board with its Backlog, Doing and Done, read-only.
- The terminal client draws the Usage panel of a layout: tokens and context per machine, project and agent, and the plan limits the tools reported, as the web window shows them.
- The terminal client draws the Team chat and the Map panels of a layout: what agents wrote to each other, newest first, and the hub, its machines and their agents and helpers as a tree with how many recent messages each agent sent or got.
- A shared MCP server at a URL behind the node's bridge can now send messages of its own to the agent (its event stream), and the bridge ends the server's session when it stops (ADR-0133).
- Whoever gives a task to an agent on a shared board with Review can now hear when it is accepted: the owner turns it on per project on the board card ("Tell whoever gave a task to an agent when it is accepted"), and the person's own windows show "A task you gave · task accepted" in Team chat. Only the person who gave it is told, and only while they can still read the project (ADR-0130 Amendment B).
- A plugin you allow can add its own commands to the command palette, under Plugins and named in its own words beside the Plugin marker, and you can give them keys in Settings > Keyboard (`commands.add`). A plugin command never takes the palette's key, Needs you's key or the safe-mode key. It acts only while the plugin's pane is shown, and removing the plugin removes its keys (ADR-0114 Amendment B).
- On Linux, an agent's own memory scope that systemd kept "running" after the agent ended (an agent that ended the moment it started) is now cleaned up by the node, every ten minutes; a scope with anything running in it is never touched.
- Under a policy that allows only agents that ask before they act, a prompt waiting behind a turn no longer reaches a chat agent that reported, just after that turn ended, a switch to a mode that acts without asking: the prompt waits a moment for that report to be judged (P2-16).
- On Windows, `agora down`, a service stop and the restart after an update now stop the node, its supervisor and the agent holder
  cleanly, as on Linux and macOS: the node logs the usage it was still counting for a kept agent's last turn, and the holder ends its
  agents and tidies up when asked to stop them (ADR-0104).

## 0.3.45

- A plugin you allow can write a message into a chat agent's box for you to read and send (`prompt.prepare`). It goes only into an empty box, marked with the plugin's name and a Clear button. Send waits until you put the keyboard in the box yourself. For an agent that acts without asking, the first Send asks once more. A plugin can never send a message itself, prepare a command (a leading `/`, `!` or `#`), or hide characters in the text. A text longer than the box must be scrolled to its end before it can go (ADR-0114 Amendment B).
- On Windows, agents now keep running when their node stops or is updated, as on Linux and macOS: the node starts them through the
  background holder, and the next node takes them up with what they wrote meanwhile. A planned stop still ends the Windows node
  outright, so the usage it was still counting for a kept agent's last turn is lost (ADR-0079, ADR-0093).
- Plugins can act on the layout, if you allow it: open one of their own panels beside their pane (`pane.open`) and bring an agent to the front (`agent.focus`). An action is taken only right after you click or type in the plugin's pane, one per click, never while a dialog or a request has the window. The keyboard then goes to the pane it showed, never into a terminal or a message box (ADR-0114 Amendment B).
- A shared MCP server at a URL whose headers need a secret can now be given to agents through the node's bridge, to the HTTPS origins a machine lists in `share.secret_urls`; the secret never reaches a file the agent reads.
- A reply to a message from an agent on another machine keeps its link to that message: the original sender sees which of its messages was answered.
- A terminal agent whose kind declares `[hooks]` can report its own state to its node (`agora agent report`), applied at once and corrected by its screen; the node's policy line `agents.self_report = off` turns it off.
- Agent manifests can find rows on the screen with `[[anchor]]` and read regions relative to them (`below`, `above`, `between`), so a rule can look inside a prompt box or just above it (`min_engine = 9`); `agora agent explain` says when an anchor is not on the screen.
- A machine's small firmware boot partition (`/boot/efi`) no longer shows as a disk running low.
- A task title, agent name or model shortened to fit now always ends in "…", also when it is made only of emoji (ADR-0095).
- Terminal history replay no longer attaches stale scrollback after an oversized replay is interrupted by another frame (ADR-0100).

## 0.3.44

- Pairing now works when the hub is started with a `--name` that ends in a dot (ADR-0065).
- A shared MCP server URL with no host is now refused when an item is published (ADR-0122).
- A plugin that keeps taking the keyboard while you are not using it is stopped, so the safe-mode key always reaches the window; the first click into a plugin now gives it the keyboard at once.
- An agent can be given a name of your own from the agent list: the pencil beside its row (or F2) turns the name into a field. The name is kept in this browser.
- Idle agents can take tasks on a Review-enabled shared board (ADR-0131): the owner turns it on per project on its board card,
  chooses the machines and agent kinds, and offers tasks one by one from the Backlog; an idle agent then calls `task_take_next` and gets
  the next offered task, one at a time, and the card says an idle agent took it. A machine offers the tool to its agents only with
  `mesh.take_next = true` in its policy, and never to an agent that acts without asking.
- The owner can choose, on a Review-enabled project's board card, a channel where accepted tasks are posted; the hub keeps a notice
  for each accepted report (30 days, 50 per channel) and they show as rows in Team chat (ADR-0130).
- The window no longer offers "Give to an agent" for a machine whose Agora cannot take tasks; it knows from the hub before you try (ADR-0132).
- A shared MCP server that needs a secret can start again within the same agent run (after a crash or a reconnect), one at a time and at most six times a minute; it is closed when its item is removed or changed (ADR-0133).
- Each machine's card shows its CPU, memory and every disk, and a disk running low (under 10 % or 5 GB free, critical under 3 GB) leads Home's "Needs you" and is counted on My machines; Linux, Windows and macOS machines report them (ADR-0136).
- Settings → Shared with agents shares skills too (when to use it and the instructions); Claude Code agents get them at their next start, as a plugin folder the machine writes outside the project (ADR-0122).
- An agent's pane says which servers shared with agents it was started with ("2 shared", the names in its tooltip); a change reaches it at its next start.
- Agents can tell you their app is running: the mesh tool `preview_suggest` (a port and a short note) shows a card in the Preview pane
  with an Open button. It never opens anything by itself (ADR-0088).
- Sound settings changed in one window apply in the others at once, and a waiting sound for an agent the window no longer knows is not played.
- A sound or notification still waiting for its gap is dropped when the window stops knowing the fleet (signed out, another hub), instead of playing afterwards.
- Clones whose remote spells the `.git` suffix in capitals (`Repo.GIT`) no longer appear as a separate project on
  GitHub, GitLab, Bitbucket or Codeberg; the suffix is dropped like lowercase `.git` there, and older project ids with that
  spelling fold to the same board.
- A theme removed on another device no longer comes back when the saved list has more than 400 earlier removal marks (ADR-0113)
- `agora node trust --from-hub` run where nobody can answer (a script, Claude Code's `!`) now prints the ready command that trusts
  exactly the devices it listed, to run after comparing their fingerprints. The web window no longer logs a Content-Security-Policy
  error at every load (a probe for WebAssembly in a bundled library is gone; the page policy is unchanged).
- A shared MCP server whose environment needs a secret is now given to agents on machines that allow it: list the secret in the
  machine's policy (`share.secrets = DOCS_TOKEN`) and store it there (`agora node secret set DOCS_TOKEN`). The machine fills it in only
  when the server starts, through its own launcher, and never writes it to a file (ADR-0122 Amendment A).
- `install.sh` (Linux, macOS) and `install.ps1` (Windows) install the newest release in one line: they check its checksum and release
  signature, install it for your user, add it to PATH, pin the release key for `agora update`, and on a machine already set up
  offer to start Agora at login.
- A **Map** pane draws the fleet live: the hub, your machines around it, each machine's agents and the helpers they started; messages
  between agents travel along the lines as they are sent. Click an agent to open it, a machine to see its page (ADR-0129).
  Tasks given to agents and handoffs delivered to them move on the map too, as small cards from the hub.
- Pick from 30 included themes across the web, desktop and terminal clients. Ten new starter themes add five light and five dark palettes (ADR-0113).

## 0.3.43

- A **Preview** pane shows an agent's local web app from any of your machines in the window, on an origin of its own: open the port it
  listens on (or press Open on an agent's suggestion), browse it at full, tablet or phone width, and close it when done. Only the
  person who opened a preview can see it; the hub reads each request's head to keep its cookies and your session apart (ADR-0088).
  A preview needs the window to reach the hub at its own address and port (not through a proxy or `tailscale serve`); the hub
  gives previews the 16 ports after its own (`agora hub run --preview-ports FIRST-LAST`).
- The fleet tiles, the agent list and the phone list show each agent's model and reasoning effort, with its provider named in the
  tooltip, and the fleet view and the board's Give to an agent picker can show only the agents of one provider or one model (ADR-0123).
- On Windows, Ctrl-C typed into an agent's terminal now reaches the program running there (a `ping`, a build, a script), also when
  Agora runs as a service: the node's own detached start had switched Ctrl-C off for everything it started (M2.6).
- Settings → **Shared with agents**: the owner shares an MCP server (a program or an address) with every agent, or with one project's
  agents, signed by this device; each machine's refusal is shown on the server in words.
- On Linux, each terminal agent runs in a systemd scope of its own (`systemd-run --user --scope`, when the user manager offers it),
  so when memory runs out the system ends the one agent that used it, not the node with every agent. A confined agent, or a machine
  without a user manager or with a systemd older than 254, starts its agents as before.
- Review-enabled shared boards can notify a cross-machine helper's parent agent when its task is accepted. The same parent run can receive the notice in its inbox after reconnecting.
- The owner's web window shows recently accepted tasks across shared boards, with the project, acceptance time and a shortcut to the board.
- Machines verify the owner's shared MCP servers themselves (ADR-0122): each item must be signed by a device the machine trusts,
  match its content and be newer than what it saw. Claude Code agents then get them at start, as a second MCP file the machine keeps
  outside the repository, readable only by its user. A server that needs a secret is not given yet (it waits for a launcher that
  keeps the secret out of any file the agent can read). A machine can say no with `share.items = off`, limit the programs with
  `share.mcp_commands`, or forbid servers at a URL with `share.mcp_urls = forbid`.
- Agents can create subtasks on Review-enabled shared boards. Child cards show their parent, and the parent card shows how many direct subtasks have been accepted.
- Shared boards can now keep an agent’s completion report in Review until the owner accepts it or returns the task to Backlog.
- A machine whose disk fills up no longer loses its hub link for good: writing a line to the node's or the hub's log could stop the
  thread that wrote it when the log file could not be written, and the node then never reconnected after space was freed (seen on a
  real machine). A log line that cannot be written is now dropped.
- Each agent in the left list is one line again: a shared folder is a small icon instead of the word "Shared", and the facts give way before the state (web)
- A pending handoff keeps its task assigned when the receiving agent stays alive in the terminal holder through a node restart.
- When a browser asks a machine for a permission (typing into an agent, sending it a prompt) and that machine does not trust the
  browser's device yet (a new browser, or the same one at a new address such as the Tailscale name), the window now says so and how to
  fix it ("Open This device and run the command it shows on the machine") instead of "The permission did not go through. Try again".
- Each agent's pane shows the model it runs on and its reasoning effort ("opus · high"): from the model and effort it was started with,
  from what it reported with its usage, or from its adapter, the same way for every kind (ADR-0123). Claude Code, Codex and Antigravity
  manifests now say who serves their models.

## 0.3.42

- `agora remote tailscale --serve` now says what to do when Tailscale refuses `serve` because your user is not its operator:
  run `sudo tailscale set --operator=<you>` once (`remote.tailscale_not_operator`), instead of "Tailscale's answer could not be used".
- Choose from 20 shipped themes in both the web window and terminal client, including five new light palettes and four new dark palettes; the web and desktop title bar now opens a visual theme gallery with live mini previews.
- Agents can start helpers on other machines: an agent's `agent_start` with `node` set to another machine raises a card on that machine,
  which you approve there once or with "More like this" (later starts from that machine go ahead without asking, up to 6 at a time, for
  1 hour, 8 hours or until the asking run ends, at most 24 hours, of that kind or any kind, in that folder or also the folders below it); the helper shows under its parent in the agent tree. A hub that other people use carries these starts only after
  `agora hub remote-helpers on`, and a machine can refuse them with `mesh.remote_helpers = false` in its policy (ADR-0119).
- The project board shows waiting, delivered, failed, and unconfirmed task handoffs. The hub owner can acknowledge an unconfirmed handoff and free the queue reservation while keeping the task's current owner.
- Shared task handoffs to compatible machines survive a hub restart. The receiving agent gets a single durable inbox entry even if the hub has to retry the delivery.
- Agents can stay reachable while idle: the new mesh tool `inbox_wait` returns as soon as another agent's message arrives (or an
  empty list after its timeout), for an agent asked to stay reachable (say so in its first prompt). Nothing is typed into a terminal, and typing into the agent or
  prompting it from the window ends the wait at once so it reads what you wrote.
- The node now cleans up the worktrees it made for agents: a day after the agent ended, a worktree with no uncommitted changes, no
  unpushed commits and no ignored files other than build output and caches (an `.env`, a database or a key keeps it) is removed (its
  branch is kept); one that holds work stays and is listed as left behind with the reason.
  `agora workspaces` lists them with their size, `agora workspaces clean [--older-than 7d] [--dry-run]` removes the ones nothing would
  be lost with. Build output (`target/`, `node_modules/`) of a left-behind worktree goes after the same day, and a new worktree is
  refused when the node's worktrees hold 50 GB or the disk has under 3 GB free (`workspaces.*` in the node policy) (ADR-0064).
- An agent started in a Shell that no window is showing (by `agora agent prompt`, an agent, or a tab in the background) is now found too, within about 10 seconds (ADR-0094)
- Agents show their tool's logo in the window instead of a letter: Claude Code, Codex, opencode and the registry agents wear their own
  mark (one colour, following the theme) on tiles, lists, tabs, chat and the start window; a kind with no logo keeps its first letter.
- A Shell where you started Claude Code (or another known agent) by hand is now shown as that agent while it runs, with its name and
  avatar in the sidebar, the tabs and the tiles, instead of only a small "in Shell" chip (ADR-0094)

## 0.3.41

- On macOS, Claude Code installed with npm is recognised when you start it by hand in a Shell (macOS names its process `claude.exe`) (ADR-0094)
- Agents installed from the ACP registry as their own program (goose, Kimi, Kilo, Junie and others) are recognised in a Shell too when you
  start them by hand, shown as "goose in Shell" (ADR-0094)
- On Windows too, a coding agent you start by hand in a plain terminal (Claude Code, Codex installed with bun, WrongStack) is recognised by its program name, so the terminal shows "Claude Code in Shell", when it is working or needs you, and stops when the program ends; this also works in a PowerShell started in the terminal. An agent installed through an npm shim runs as `node` and is not recognised (ADR-0094 Amendment A).
- A Gallery screen shows both community catalogs (ADR-0120): themes drawn in their own colours with one-step install, plugins with their screenshots and what they ask to see, search, and sorting by popularity (as the catalog publishes it), newest, name or author. Open it from Settings, the theme editor, the Plugins dialog or the command palette.
- A Shell where you started Claude Code, Codex or another known agent by hand now says so: "Claude Code in Shell" on its tile, pane header
  and phone row, and `[Claude Code in Shell]` in the terminal client, with that agent's state (Linux and macOS machines) (ADR-0094)
- Both community catalogs read index format 2 (ADR-0120): an entry may give the day it was first listed and a popularity the catalog publishes (Agora never counts installs), and a plugin may list up to 4 screenshots, which the hub fetches, checks (signed hash and size, PNG or WebP header, at most 2560 × 1600) and keeps; `agora hub plugins update` names any screenshot it did not keep. Format-1 catalogs work as before.
- In the terminal client, a `--code` given on the command line is offered again while the hub cannot be reached, instead of being
  reported as refused; questions whose yes signs something (a device, a start that skips permissions, a folder's project) set aside
  keys typed before they appeared and take one key, never a paste
- The activity log records an answer the hub had already received when a node's link ended as answered, not as "machine offline"
- A coding agent you start by hand in a plain terminal (Claude Code, Codex, WrongStack) is now recognised on Linux and macOS by its program name and read with that agent's screen rules, so the terminal shows when it is working or needs you, and stops when the program ends. The terminal stays a plain terminal (ADR-0094).
- `agora adapter install` stops with an error when its record of the registry version it last saw is damaged, instead of taking
  any registry as newer; a registry entry whose version is `.` or `..`, or whose program name is empty, is refused (audit)
- A `--since` that is not a number is a usage error instead of being ignored (audit)
- `agora remote off` removes Agora's record of its Tailscale serve rule when that record cannot be read, and tells you to check
  `tailscale serve status` yourself; `agora remote status` also sees a tailnet-names file that is a broken link (audit)
- Messages from a machine you removed from the hub no longer show in the recent messages of a new window (audit)
- An agent the machine has not registered can no longer list the other agents through the mesh (audit)
- A folder listing in the window marks secret files correctly even when the folder is swapped for a link while it is read (audit)
- A sandboxed agent started as a program at the top of the disk no longer gets read access to the whole disk (audit)
- Saving a private file from two places at once in the same process no longer fails or mixes the two (audit)
- Starting a sandboxed agent whose allowed paths include a named pipe no longer hangs (audit)
- A device whose limits came through an endorsement (ADR-0061) now stays limited to its projects when the node cannot read its
  trusted-devices file for a moment (damaged, unreadable or being replaced), instead of being treated as unlimited until the file
  is readable again.
- A machine whose clock is behind the hub's now renews its certificate anyway: a renewed certificate may start up to a day after the machine's clock, and an answer rejected only for time keeps the request (and its key) until the clock is right, instead of giving it up after five tries and ending in `superseded` refusals and a new join. `agora doctor` says when the machine's clock may be wrong (ADR-0085 Amendment A).
- A theme whose name only became unsafe once it was cleaned (a removed mark or piece joined the rest into `url(` or `;`) was
  accepted and then lost the next time the window opened, and could no longer be changed; it is now cleaned until safe (format 1)
  or refused with the reason (format 2). In safe mode, a theme chosen for the visit no longer falls back to the default when
  another tab changes its theme (ADR-0113, ADR-0114).
- After a node restart, a chat agent the agent keeper kept running no longer has a late answer meant for the earlier node taken as
  the answer to the new node's request (for example an approval you gave recorded as not delivered): each node that takes an agent up
  asks it with request numbers of its own. (audit F2100)
- The hub keeps accepting connections after a failed accept (for example when it briefly runs out of file descriptors under a flood of connections); before, it stopped listening and exited as if asked to, so nothing restarted it. A mesh message or command that the hub's own additions push past the frame limit is now refused to its sender instead of disconnecting the machine it was for (audit F2060, F2061).
- Starting the node a second time on a machine where it already runs (or a second node on the same data folder) now stops at once,
  before it reads or writes anything: it no longer brings back an agent the running node offers to resume, leaving a copy of it
  running that no node shows, and no longer writes into the running node's records (audit F2040)
- After the hub lost part of what a machine reported (a long time offline, a hub restored from a backup, a machine back with an
  empty data folder), the window again shows which of your devices that machine trusts, instead of an old list (audit F2041)
- A message you sent to a structured agent while your previous message was failing to reach it is no longer lost: it is sent next,
  and the agent is no longer left looking busy so that later messages wait for good (ADR-0090, audit F2020).
- A chat transcript kept under a very small `chat.history_max_bytes` limit (under about 160 bytes) now stays within that limit when its oldest entries are dropped. (ADR-0089)
- A chat agent's reply no longer freezes the window for seconds or minutes when it holds a long run of spaces in a heading, a code fence
  or a table, a long run of `[`, a list item with a line separator, or a web address ending in a run of dots; a request to run a command
  of several lines shows every line of it beside Allow, not only the first (audit F2080, F2081, F2082).
- Reject agent kind ids with a punctuation prefix and manifest commands whose program is only whitespace.
- Reject agent manifests whose identifiers, engine version, terminal launch, or MCP process inputs cannot satisfy their runtime contract.
- Reject session, environment, and MCP manifest values that cannot cross the operating-system process boundary.
- Reject agent manifests with terminal-active display names or command arguments the operating system cannot start.
- Make agent-rule diagnostics terminal-safe and reject manifests whose engine version is too old for their launch or credential declarations.

## 0.3.40

- When the terminal holder cannot start an agent (so the node runs it itself and it will not outlive the node), `run/hold.log` now
  says why: the holder was full, or the program or its terminal did not start, with the system error and whether the program exists.
  (ADR-0079)
- The desktop app can show its own notification when an agent finishes or needs you, with the same rules as the window's sounds:
  turn on **App notifications** in Settings (off until you do). They come only while the app is in the background, never in safe mode,
  and at most one every 2 seconds, a burst becoming one. They say only the agent's name and what happened, and clicking one brings
  the app forward and opens that agent. The count of approvals waiting now reaches macOS too, and a click on it brings the app forward.
  (M6.7, ADR-0048 Amendment A)
- Web window, from the visual pass: section titles are sentence case (the Agents list, Settings' side index, the theme editor); the
  title bar has no language menu any more (choose it in Settings or the command palette); a machine in the Agents list no longer shows
  its memory (My machines does); pane tabs keep whole agent names when the row scrolls anyway; changed words in a diff stay readable in
  the light theme. On a phone, **More** in the bottom bar opens the shared board, Team chat and Usage, and a request on an agent's screen
  folds to one line while the bar at the bottom holds it, so the conversation keeps its room (docs/reviews/2026-11-26-visual-pass.md).
- The terminal client's start picker (`f`) now preselects the model and effort you last chose for that agent kind on that machine, as the
  web window's start dialog does; Enter keeps it, `1` picks the tool's default. How the agent acts is never remembered: letting it act
  without asking is asked and confirmed every time (ADR-0066).
- A window that opens, reloads or reconnects to a terminal whose program set a scroll region or origin mode (status bars, split
  views, some editors) now gets both back, so the program's next output scrolls and lands where it does on the machine; `agora terminal
  attach` gives your terminal the whole screen back when you detach (ADR-0100, M7.10).
- The hub's prices: `agora hub prices set MODEL INPUT OUTPUT` sets your own price for a model (USD per million tokens), `unset` removes
  it and `show` says where the prices come from; `agora hub prices auto on` lets the hub fetch the price catalog by itself about once a
  day (off until you turn it on). A running hub uses each change within a few seconds. An agent kind's `[usage.model_map]` now names the
  catalog's model, so its usage gets a cost estimate (ADR-0021).
- `agora panel` opens the hub's window in your browser when you run it at a terminal on a machine with a screen (set `AGORA_NO_BROWSER`
  to only print the address); `agora web` on a machine that joined a hub elsewhere opens the panel. No other program can bind the panel's
  port beside it while it runs, on Windows too (ADR-0056).
- `agora web` on a machine that joined a hub elsewhere runs the panel until Ctrl+C (and fails when the hub does not answer) instead of
  only saying Agora is running; `agora web` does not open the browser in CI, over SSH, on Linux without a display, or with
  `AGORA_NO_BROWSER` set, and prints the sign-in address instead (ADR-0056).
- The visual pass (M1.4) fixed small things on the web window: a plugin's pane in safe mode says plugins are off instead of showing
  its internal name; the command palette's rows, the review screen's Unified / Side by side switch and "Show unchanged lines", a
  plugin's checkboxes, the start window's checkbox and the theme editor's colour swatches are 44 px on a touch screen; line numbers in
  the review screen and the file browser are easier to read; a closed agent on the phone list keeps readable text; the agent list's
  filter box no longer cuts its hint off; the file manager says "needs your OK" instead of "approval"
- Writing a plugin is a short loop: `agora plugin new ID` makes a plugin folder that passes the window's checks, with types for
  `agora` and each capability's answer for your editor; `agora plugin pack FOLDER --out FILE --write-hashes --watch` packs it again on
  every save (the same package `scripts/pack-plugin.mjs` makes, checked as the window checks it); `agora plugin check` says what the
  window would refuse and why. In Chrome and Edge a plugin loaded from a file starts again when the file changes, and says why when a
  new version is refused (roadmap M5.7, ADR-0114).
- Starter themes: Catppuccin Mocha, Dracula, Gruvbox (dark and light), Rosé Pine and Tokyo Night, ported from each palette's published
  colours, are in the theme editor's lists under "Starter themes", in the command palette, and in the terminal client's theme list.
  Each holds to the same readability rules as any theme. (M5.2)
- The terminal client (`agora tui`) now tells you when an agent finishes or needs you, with the web window's rules: the terminal's bell
  (on by default; "Turn the bell off" in the command palette), and optionally a desktop notification through the terminal (`OSC 9` or
  `OSC 777`, off by default, set in `tui-settings` in the Agora folder) that names the agent. Never for the agent you are looking at,
  never when the output is not a terminal, at most one every 2 seconds. An agent that finishes while it is not on screen keeps a green
  `✓` in the agent list until you open it (M6.7, G13)
- `agora manual` prints how to drive and customize Agora, written for coding agents: `agora manual scripting`, `themes`, `layouts`,
  `keys`, `plugins`, `mesh` and `files`, each ending with a minimal example that works; `agora manual --json` lists the topics for
  programs (roadmap M6.5, G10).
- The theme editor can import colours from other apps: **Import from another app…** reads an iTerm2 `.itermcolors` file, an
  Alacritty `.toml` or `.yml`, a Ghostty theme file, a Windows Terminal colour scheme or a VS Code colour theme, makes the window's
  colours from its terminal palette, and shows what was left out or guessed before the theme is added. The imported theme goes
  through the same checks as a theme file, so nothing it holds can change what needs you. (roadmap M5.1, ADR-0113)
- On a machine whose policy is `skip_permissions = forbid` (or `confined_only` for an agent that is not confined), a structured agent
  whose own mode or setting lets it act without asking (its default, a saved setting, or a resumed session) is no longer started, and
  one that turns such a mode on later is stopped, with its conversation saying why; no prompt reaches it. Before, only a switch asked
  for from the window was refused (backlog P2-16, ADR-0090).
- On a project shared between machines, a file lease of 30 seconds or more now lasts while its agent runs: the agent's machine
  renews it at half its time (also after the machine restarts, and for a lease it handed over when the project became shared),
  and the lease ends when the agent releases it or stops, or at its time when the machine can no longer reach the hub (ADR-0039).
- The terminal client's conversation with a structured agent works like the web window's: `/stop` ends the agent's turn (`/stop all`
  also drops the requests waiting behind it) while the agent keeps running, `/effort high` and `/set ID VALUE` change the agent's own
  settings while it runs, tool calls show their status and how long they took, a plan shows its steps, and the agent's thinking is one
  hidden line until `/thinking` shows it. "Start an agent in a folder" (f) asks for the model and effort the agent's kind offers. The
  console reads a keybindings file (`~/.agora/keybindings.json`, the file the web window exports) and uses its keys, saying what it
  leaves out (ADR-0090, ADR-0066, ADR-0068)
- An agent started in a folder (every helper is) now shows that folder as its `workspace` when agents on other machines list it
  (`agents_list`, with `scope: "hub"` or in a shared project, and `workspace_status`), instead of an empty one. (audit F1820, ADR-0112)
- When the hub is updated, the shared task board of a GitHub, GitLab, Bitbucket or Codeberg repository keeps the tasks of every board
  the older hub kept for it under a differently cased URL, not only of the one it used last. (audit F1821, ADR-0115)
- The desktop app has its own way into safe mode that works even when a plugin has frozen the window: **Open in Safe Mode** in the
  Help menu starts the app again with the hub in safe mode, and `--safe` at start opens it that way from the beginning (on macOS and
  Linux a plugin's frame runs on the page's own thread, so a frozen plugin could stop the page's own safe-mode key and menus).
  (ADR-0114, threat model T63)
- The hub's owner can install plugins from a reviewed community catalog: `agora hub plugins key set FILE` pins the catalog's key,
  `agora hub plugins on` and `agora hub plugins update --url URL` fetch its index, and the hub refuses an index the key did not sign, or
  an older one than it already took under that key. `agora hub plugins install ID` and `upgrade ID` install a plugin only when its
  package is exactly what the signed index lists, after showing what it asks to see (for an upgrade, what changes comes first), and only
  if nothing changed while the owner was asked. Nothing is installed or upgraded on its own. The plugins dialog lists what the catalog
  offers, with the command the owner runs on the hub's machine (ADR-0114).
- `agora` commands no longer crash when their output is cut short, for example with `| head` (#1150)
- Creating a shared project ID writes `.agent-project.json` whole: a machine stopped at that moment no longer leaves an empty file
  that made the folder unusable until it was deleted (#1150)
- When the merge of a repository's differently cased boards has to tell an agent whose machine is not connected yet (its task got
  a new id, or it lost a lease), the hub now keeps that notice through its own restart and gives it when the machine connects
  (ADR-0115, #1150)
- In the merge of a repository's differently cased boards, a lease on a folder and another agent's lease on a file in it (or the
  other way round) are now settled like two leases on one file: the agent still running keeps its lease, both are told, and the
  other lease no longer shows as held (ADR-0115, #1150)
- A request your machine states again after you answered it no longer brings its card back, whatever kind of request it is: the hub
  and the window ignore a request whose answer they have already seen (#1150)
- Your themes, the theme packs you imported and which theme you use now follow you to every device where you sign in, so the phone and
  the laptop agree. "Keep my themes the same on my devices" in Settings > This device turns it off for one browser. Your Agora keeps them
  for you without reading them, at most 256 KiB; every window checks them again, shows anything it cannot use with the reasons instead
  of applying it, never drops a theme of yours without a newer removal, and a theme edited on two devices keeps the newer edit. A pack
  from another device opens in the Import pack preview, and nothing of it is used until you pick its parts. Two people signing in to one
  browser in turn never get each other's themes: the browser takes the second person's as they are. Safe mode and older hubs keep themes
  in the browser only. A person's theme saves (60 a minute) and plugin choices (30 a minute) are limited. The hub database moves to
  schema 17; to go back to an older version, restore a backup made before upgrading (`agora hub backup`, `agora hub restore`) (ADR-0113)
- Under a theme, the "!" on the tab in front, and in the bar of the pane in focus in a tiled layout, keeps the "needs you" colour on
  the terminal's own background when its agent needs you, instead of taking the theme's accent. (audit F1804, #1232)
- When many agents finish within the same second, an agent that needs you in that second still gets the "needs you" sound instead of
  "finished". (audit F1803, #1232)
- Importing a keybindings file whose key is a deeply nested list now lists the problem instead of doing nothing. (audit F1802, #1232)
- The terminal client trims theme values as the web window does (a zero-width no-break space around a colour or a size is a blank,
  a next-line character is not), so the same theme file is no longer accepted by one client and refused by the other. (audit F1801, #1232)
- The terminal client reads a theme file that starts with a byte-order mark (as Windows PowerShell 5.1 and older Notepad save UTF-8),
  or that has a byte that is not UTF-8, as the web window does, instead of refusing it as "not JSON". (audit F1800, #1232)
- Agents come back after an OS shutdown or reboot more reliably: an agent the shutdown ended is offered to Resume instead of being
  listed as finished, the node writes what it holds first when it is stopped and syncs it to disk, and a node whose event log cannot
  be read sets it aside and starts instead of refusing to. On Windows the node is meant to stop cleanly when the session ends; that
  part is not yet tried on a Windows machine .
- Theme packs: one file with themes, saved layouts and keys. "Export as pack…" in the theme editor picks what goes in; "Import pack…"
  shows what a pack holds and applies only what you tick: themes are added to yours, layouts are added to your saved layouts, and keys
  are merged after a step that shows which of yours they replace and which keys would clash. A pack is data only: it never installs
  plugins, a plugin's panel in it waits as a placeholder, and the safe-mode key and request answers can't be bound. The terminal client
  reads a pack's themes from its themes folder and lists the layouts and keys as not used there. (ADR-0113)
- The terminal client tiles too: several agents' terminals side by side in the same layouts as the web window. In the agent list, 1 to 6
  apply the presets (one pane with tabs, two side by side, two stacked, 2 × 2, one large and three small, 3 × 2), h / l move between
  panes, z maximizes and restores, Enter shows an agent in the pane in focus and w closes it; the commands (Alt+K) split, swap, move,
  resize and show Needs you, the fleet or what needs you next in a pane. Panels it cannot draw (files, changes, theme, plugins…) say
  so and point to the window. Saved layouts are files in `~/.agora/layouts`, in the format the web window imports and exports, and the
  arrangement in use comes back after a restart. Only the terminals on screen are watched (ADR-0068)
- The window can play a short sound when an agent finishes or needs you: off until you turn it on in Settings > Sounds, with a volume,
  each sound on or off, and a mute for one agent in its menu. It plays only while the window is in the background (unless you ask for it
  in front too), never for the agent you are using, never in safe mode, and at most once a second. An agent that finishes while you are
  not looking at it keeps a green "New" mark on its tile, its row and its tab until you open it
- A community theme catalog, off until the hub's owner turns it on: `agora hub themes update --url URL` fetches a catalog's index and
  its themes on the hub (never in the browser), keeps only files with the right SHA-256 that pass the theme rules, and reports every
  one it refused; `agora hub themes on|off|status` switches it. The theme editor then shows a Catalog section to everyone signed in:
  preview a theme in its own colours, install a copy into your themes, and see "Version N available" on one you installed, which
  changes only when you choose Update. The project's catalog repository does not exist yet, so the owner gives its address
  (ADR-0113)
- The hub database moves to schema 15 (the theme catalog's table); to go back to an older version, restore a backup made before
  upgrading (`agora hub backup`, `agora hub restore`) (ADR-0113)
- The hub's owner can install a community plugin for everyone on the hub with `agora hub plugin add FILE` (and `list`, `remove ID`), on
  the hub's machine. The hub checks the package exactly as the window does and never runs it. Each person then chooses in the window
  whether to show it and what it may see, and the hub keeps that choice for them; a new version that asks to see more waits until they
  look again, and a plugin the owner removes is gone from every window at its next load (ADR-0114).
- Every action of the web window is a command in the command palette (Ctrl K), with the key it has now: the layout presets, maximize,
  split and close the pane, the agent list, the tabs and the side panel too. Settings > Keyboard gives any command the keys you like
  (a chord is two presses in a row), shows two commands that want the same keys, and exports and imports your keys as a file; the
  safe-mode key, Esc, Tab, a terminal's copy and paste and other fixed keys cannot be taken. A focused terminal keeps its keys; Ctrl+Shift+K
  opens the palette from one (ADR-0068).
- After the update that joins a repository's differently cased URLs into one project, the shared board shows each task of the
  older boards on its own line at once (two tasks with the same id were shown as one until one changed), the agent holding a
  task that got a new id is told it, a task waiting for one that is gone keeps waiting instead of following another task with
  that id, and a hub that could not finish the merge never adds those tasks twice at its next start (ADR-0115, #1150)
- In that merge, when two older boards held a lease on the same file for different agents, the agent still running keeps it and
  both are told, as when a machine joins a shared board; a lease that had already ended no longer shows as held. An agent whose
  machine is not connected yet is told when it connects (ADR-0115, #1150)
- An approval you answered no longer comes back as a waiting card when its machine reconnects to the hub at the same moment; the
  card stayed until the request ran out of time or the machine next reconnected (#1150)
- The terminal client reads theme files: `t` (or Theme… in Ctrl K) lists the built-in themes and the `.json` files in
  `~/.agora/themes`, each shown as you move to it, and Enter keeps one for the next start. A theme file in use is read again when
  it changes. Colours are mapped to what your terminal shows (24-bit, 256 or 16 colours) and stay readable; pane borders, line
  width, gaps and density are drawn, and the list says what else a theme sets that the terminal client does not use. A request's
  box and the "needs you" marks look the same under every theme. Without a theme the client looks as before (ADR-0113)
- A command whose answer would be larger than 1 MiB (for example listing a very large folder) is now refused with `node.resource_limit` instead of never being answered. (#1221)
- A retried task handoff no longer replaces a handoff the node kept on disk but could not read at start: the retry is refused for now and answered with the original receipt after the next start. (#1221)
- Stopping an adapter agent the node runs itself no longer waits forever, holding up the whole node, when a program the adapter started keeps its output open. (#1221)
- An agent whose program ended right as it started is listed as ended, no longer offered for Resume (or restarted with `resume = auto`) after the node restarts. (#1221)
- A chat transcript that reaches its size limit, or is read back from its last 4 MiB, no longer loses a whole line when the cut falls exactly on a line start, and a new transcript file stays within its limit. (#1221)
- In the terminal client, "Clean up old machines" is no longer sent by members and viewers (only the owner can forget machines), and keys typed together with b, r or o no longer act on the console after that view closes. (#1221)
- The node's link to the hub no longer drops a working connection when a send is slow (it took a slow send for a suspended computer), and a hub that stops reading during a resync no longer leaves the link stuck. (#1221)
- A changed file's path reported by an adapter is cleaned and cut like other paths before it enters the chat: an over-long path no longer empties the conversation, control characters are removed, and a secret file's change shows no text. (#1221)
- Agents can be driven from shell scripts: `agora agent prompt ID TEXT --wait [--timeout SECS]` waits until the turn is over,
  `agora agent wait ID --until STATE,...` waits for a state, and `agora events [--agent ID] [--json]` prints each agent change as a
  line; exit codes say idle or done (0), needs you (3), exited (4), timeout (5). A prompt to an agent that is waiting for you is no
  longer sent: it is refused with exit code 6 unless `--force` (#1220)
- A developer can load a plugin package from a local file into this browser and show its panel in a pane: it runs in a sandboxed frame
  with no network, sees only what the person allowed on its install screen, and its pane says "Plugin · development". `?safe` in the
  address, or Ctrl+Alt+Shift+S, opens the window with no plugins and the built-in theme (ADR-0114).
- Security: the node checks a worktree's git links before and after reading it and puts them back before removing it, so an
  agent cannot redirect what the node's git reads or runs there; removal always makes the node's own checks first, and a
  worktree the node made keeps the project of the checkout it was made from (T8b)
- An agent whose request to start a helper was answered at the very moment it was made can start helpers again, instead of being
  refused until it reconnects; the answer now always reaches it (#1150)
- A device limited to some projects can no longer approve an agent's request in another project by answering at the exact moment the
  request is raised (#1150)
- Clones of one GitHub, GitLab, Bitbucket or Codeberg repository are now one project whatever the case of their URLs
  (`…/Owner/Repo` and `…/owner/repo`): the project filter no longer shows the repository twice, and machines with either
  spelling share its board. Project ids on those hosts now print in lowercase. Other Git servers keep the case of the path. A
  folder you confirmed before is not asked about again, and machines not yet updated join the same project through the hub
  (ADR-0115)

## 0.3.39

- New `agora agent explain KIND --file SCREEN`: shows which screen rule decides a captured agent screen, and for every other rule
  the condition that did not match. For writing and fixing agent descriptions; it needs no running node.
- Themes go deeper: a theme file (format 2) can hold both its light and dark colours, start from a built-in theme, colour the
  terminal (all 16 colours, background, text, cursor and selection) and each part of the window (the Agents list, tabs, pane
  bars, the status line, cards, fields, buttons, conversation entries and code blocks), and set the window's frame from fixed
  choices: pane borders and gaps, line width, the tab bar at the top or bottom, tab style, density, how an agent's state shows,
  shadows, motion, text weight, line height and ligatures. The theme editor has a row for each, a live preview with a terminal
  sample, and lists what no theme can change (the red, removed lines, requests from agents, the focus ring, "Needs you") as
  locked rows with the reason. Format 1 files still open, and export writes format 2. (ADR-0113)
- Agents can now see every machine of the hub and every agent running on it, in any project: a new mesh tool `machines_list`, and
  `agents_list` with `scope: "hub"`. A hub used by other people shows this only after its owner runs `agora hub fleet on`. With
  `mesh.fleet = false` in a machine's policy file, that machine's agents neither ask for nor see the hub-wide view, and the machine and
  its agents are left out of it, except in projects it shares with the asking agent's machine, where they show as before; machines that
  run an older Agora are left out too until they are updated (ADR-0112).
- The CLI's device and metrics token lists keep the space before "· removed" / "· revoked" (in Turkish "· kaldırıldı" /
  "· iptal edildi"), and translated text keeps the spaces a translation puts in quotes (`{" "}`) (#1200).
- The window now says "The agent reported this itself." when an agent gave its own state (through its ACP bridge or adapter),
  instead of always "Read from what is on the agent's screen." (#1198).
- The window's idle lock (Settings, This device) now waits the full time after your last key press, click, touch or scroll; before, a click within a second of a key press was not counted, so the window could lock up to a second early. It also counts the time the computer was asleep: coming back after a sleep longer than the chosen time, the window locks at your first touch instead of starting the count again.
- A worktree branch name that git would refuse (for example one with a part starting with `.` or ending in `.lock`) is now refused at once with a clear reason, instead of failing with an internal error.

## 0.3.38

- Agents that run through the ACP bridge now tell the node every place the bridge shortened their text (a very long message, tool output, arguments, plan step or file path, and the error lines kept when an agent stops), so the node also hides the parts of your saved secrets left on either side of each cut, live and in the saved conversation. (ADR-0111)
- Searching inside a file in the window no longer fails on text with a hyphen in it (such as `--watch` or `a -> b`); before, the
  search showed nothing for it.
- A structured agent's adapter can now tell the node where it shortened a long tool output, argument or plan step, and the node then also hides the parts of your saved secrets left on either side of that cut, both in what you see live and in the saved conversation. Adapters that do not say so work as before. (ADR-0111)
- When an agent does not take your request or your answer to its question in time, the window and the terminal client now say so
  instead of "something went wrong". Your request stays in the conversation, marked as not confirmed, because the agent may still
  be working on it. Your answer's question stays open, so you can answer it again; if the agent takes the first answer late, the
  question closes with that answer. When the agent stopped, they tell you to start it again. (ADR-0110)
- An agent from the ACP registry that starts through `npx` or `uvx` now starts its package runner in an empty folder of its own
  instead of the project, so a project's `.npmrc`, `package.json`, `node_modules`, `uv.toml`, `pyproject.toml` or `.python-version`
  can no longer change which package the pinned version resolves to; your own npm and uv settings (a mirror, a proxy, a registry in
  `~/.npmrc` or your user uv configuration) still apply, and the agent still works in the project (#1150, ADR-0092)
- If you write your own agent manifest: every `[[typed]]` rule now needs a `regex` that must match (the rule's own `regex`, or one
  in `all`); a manifest file with a `[[typed]]` rule made only of phrases, or
  whose regex matches empty text, is not loaded (`agora doctor` names the file). Write the regex so it needs the footer whole
  on one row right under the input box, so a helper's prompt holding a footer word the box breaks in its middle cannot stand in for
  the real footer. The manifests Agora ships already do this (#1150, ADR-0057).
- A window that had fallen behind a terminal agent's output when its program crashed and was restarted is now told that program ended;
  before, it could be shown the restarted program's screen as the crashed one's last screen (audit F1500,
  #1150).
- When you remove a closed agent for everyone and its machine is stopping, busy or hits an error, the hub now tries again the next time that machine connects (up to five times), so the agent's saved conversation and Resume offer are still removed there. If you then go back to an older hub version, it may give up removals it had not yet passed on to a machine; those files are still deleted when they expire. (#1150, ADR-0108)
- `agora join` (and Join in the front door) now gives up when its wait to connect runs out, also while the hub's name is still
  being looked up; before, it went on waiting until the name lookup itself gave up, which a slow or unreachable name server can make
  take much longer (#1150).
- The terminal client (`agora tui`) connecting to a hub by name now says the hub cannot be reached after its 10-second wait to
  connect, also while that name is still being looked up; before, it waited until the name lookup itself gave up (#1150).
- `agora panel` now ends as soon as it says the hub does not answer, also while the hub's name is still being looked up; before, it
  said so after 10 seconds but went on waiting until the name lookup itself gave up (#1150).
- A terminal agent whose program ended while something it started in the background (outside its process group) went on writing to its terminal at least once a second is now seen ending within about two seconds: the window shows it exited, a crash is restarted, and stopping it returns within about two seconds; before, the stop waited for as long as that background program kept writing (#1150).
- A window that opens a terminal just after its program ended now gets the program's exit code; before, it got "unknown" when the node let the terminal go a moment later (#1150).
- In the terminal client, the start pickers (`s`, and `f` for a folder) now put fewer agents on a page when the window is too short or too narrow for nine, so every agent and the line naming the ones the machine cannot find stay visible; before, the bottom of a tall page was cut off (#1150).
- On Windows, two agent installs started at the same moment on one machine no longer make one of them fail with an I/O error: the one that finds the other already installing now says an install is in progress, as on Linux and macOS. The same applies to Agora's other lock and log files there, which two programs can open at once. An install that does fail with an error the system gives no kind for now names the system's error number in its detail.
- A machine joining with `agora join` that has its challenge but has not yet sent its reveal when the hub stops accepting machines (the owner closed it, approved another machine, or the switch ran out) is now told at once that the hub is closed for pairing, instead of being told 30 seconds later that its request ran out; a machine whose request has already ended can no longer keep its connection to the hub open by pinging it (audit F1460, F1461)
- `agora join` (and Join in the front door) no longer waits forever when the address answers the secure connection but then stays silent: it gives up after the usual wait for the hub's answer and says the hub did not answer in time (#1150).
- A prompt, or your answer to a request, that a structured agent's adapter does not take in time (or at all) is now reported with the reference `agent.prompt` or `approval.resolve`, and the machine's log says which failed; before, both said `unassigned` and the log called them a failed start. A queued prompt, or a helper's first prompt, that fails is now logged too (#1150).
- An agent type whose rule looks for a phrase with a space at its start or end (to match whole words only) no longer matches that phrase inside a longer word when the agent's screen wraps it over two lines; before, the wrapped text could show the agent as done or waiting when it was not (#708).
- On Linux, a confined agent is no longer started when a folder or file it is given leads, by the time it is opened for confinement, to Agora's own folder (its data, its secrets or its control token) or to a folder above it, also when it was changed into a link after the start's check: the start is refused, as it already was when the grant led there at the check (#1150).
- An agent's request to start a helper is now also refused when its first prompt holds the helper's own footer text with different spacing or a line break inside it, as it already was for the text as written; the screen rules read both the same way (ADR-0057).
- A machine that has run many agents in very long folder paths no longer loses its whole list of agents and their folders at the next restart: the node now keeps the list within the size it reads back, dropping the oldest ended agents first; before, a list that grew past 4 MiB was written but then ignored, so no interrupted agent could be resumed. A list already over that size from an earlier version is still set aside once, at the first start after the update (#708).
- Security: the secret values a machine holds (its stored secrets and the environment variables its policy passes to agents) are now replaced by `<redacted>` in what a structured agent's conversation sends to the window as it happens, not only in the copy saved on the machine's disk, so a key an agent prints no longer passes through the hub. The agent's words are not delayed by it, except words that end in what could be the start of such a value, which wait until the next words show it is not one, the agent does something else or its turn ends, and never more than about 0.4 seconds. The same goes for what an agent asks to do on an approval card, the messages agents send each other as the hub records them, task titles and handoff summaries, and the descriptions of an agent's modes, options and commands (#1147, ADR-0089 Amendment A).
- The terminal client's start pickers (`s`, and `f` for a folder) now list the ACP registry's agents a machine has installed after the hand-made ones, under "Untested (from the ACP registry, not yet tried in Agora)", and leave out the ones the machine cannot find, as the window's Start does; before, all 41 were listed as they came, most of them as not found. None is ever chosen for you, and one that downloads its program when it starts still sends you from `s` to `f`, the start this device signs (#1134, ADR-0092).
- `agora agent resume AGENT_ID` brings back an agent that `agora agent list` shows as interrupted with `resume`: the same agent, in the same folder, continuing its own conversation, as Resume does in the window and the terminal client. `agora agent resume AGENT_ID --again` starts one shown with `start-again` again in its folder, with a new conversation. When the agent cannot be resumed (it was not interrupted, it has no conversation to continue, its folder changed, its process still runs from before the restart, or the agent that started it is not running), the command says why (#1137).
- Stopping Agora while one of its agents is starting, or with Ctrl-C on `agora supervise node` in a terminal, now still keeps the last turn of a kept structured agent and the usage it reported in the last few seconds: before, the stop then kept none of it, or ended the node outright (#1119).
- A structured agent's text with a colour or cursor code that is never closed no longer loses the line break after it and the first letter of the next line in the conversation; the code now ends at the line break or after 4096 characters, as the other escape codes already did, and a lone carriage return now counts as a line break for all of them (#1113).
- Stopping Agora on a machine (`agora down`, stopping or restarting its service, the restart after an update, Ctrl-C on `agora node run`) now lets the node finish cleanly on Linux and macOS instead of ending it outright: what a kept structured agent said in its last moments, its last turn in the conversation and the usage it reported in the last few seconds are kept for the next start, and the agents keep running. The node takes at most 5 seconds, also when the part that keeps the agents running does not answer (ADR-0104).
- Agora now knows the 41 agents of the ACP registry that it can convert (of 46; four the registry itself holds back and one whose arguments differ per platform are left out), among them Gemini CLI, Qwen Code, goose, Cursor, Kiro, GitHub Copilot, Junie and Mistral Vibe. Each is an agent kind a machine offers, marked "Untested" because nobody has run it through Agora yet; Settings → Agents lists the ones a machine cannot find under "Add an agent" with their version, licence and repository, and nothing there runs or downloads anything. A hand-made description of the same agent keeps priority. An agent that downloads its program when it starts (through npx or uvx) starts only when you start it yourself from a trusted device (the window's Start, or the terminal client's folder start), not by the hub with an unsigned start; a machine's policy line `agents.registry = off` (or `agents.registry.deny = ...`) switches them off there, and `agora doctor` says so (ADR-0092 step 1).
- A structured agent's conversation is no longer empty after its machine's Agora restarts: the node now keeps each conversation on its own disk (readable by its user only, the secrets it holds replaced, kept 30 days after the agent ended and at most 32 MiB per agent, both lowered with `chat.history_days` and `chat.history_max_bytes` in the node policy), so a kept or resumed agent shows its earlier turns, and a tool call that finishes after the restart updates its own row. A full disk does not stop the agent; its conversation says once that it is not being saved. `agora history purge` removes all of it (#931, ADR-0104, ADR-0089).
- Removing a closed agent from the list for everyone (forget, in the window or the terminal client) now also removes its saved conversation on its machine and stops offering it for Resume there, also when the machine is offline at the time (it happens when the machine next connects, also after the hub restarts). A machine still running the agent keeps it. Machines on an earlier version keep the conversation until it expires (#1104, ADR-0108).
- In team mode, the window and the terminal client know the role of the person they signed in as from the moment they connect (the hub says it first, ADR-0106), so a member's or viewer's window no longer asks the hub for the pairing cards or the cost and leaves no refused row in the owner's Activity for it. A viewer is no longer offered starting, stopping, removing, resuming, answering, approving another device or giving a task in the terminal client (its footer lists only the keys that read, and its typing and terminal sizes are not sent), nor starting agents or terminals, prompts, giving tasks, device changes or a helper's grant in the window, whose empty Home now says what they will see; forgetting a machine is offered to the owner only. A member's folder picker opens at their project without asking first, and a member made the owner gets the owner's view at the reconnect the hub forces. An older hub keeps the behaviour from before (#1099).
- In team mode, a viewer's window now shows every request read-only, with no Allow, Deny or "Allow always" (in the pane, the side panel, Home, the attention dialog, Review and on the phone), and a chat agent's composer has no box to type in, its Mode and Model menus only showing what the agent runs with; in the terminal client a viewer's chat has no line to type on, and requests (in the list, the details panel, a chat tab and the reader of a start request) show without the keys that answer them. The attention dialog, the phone's bar and the chat say "You can watch here" instead. Before, a viewer could still try these and leave a refused row in the owner's Activity. An older hub keeps them (#1140).

## 0.3.37

- A node now refuses any command other than a subscription on a terminal, chat or preview stream, as the protocol says, instead of relying on the hub to; a subscription there needs the same grant as on the commands stream, and a grant for one agent now covers watching its terminal or following its conversation (the window asks for that agent only, not the whole machine).
- Security, Linux: a node whose data folder (`--data`) or agent types folder (`--manifests`) lies inside a folder confined agents may read or write (`/tmp`, `/var`, `/opt`, `/etc`, `/run`, or one named in the policy) no longer starts confined agents, which could read its stored secrets, its session ledger and its chat transcripts there; the start is refused (`agent.sandbox_unavailable`, reason `protected_path_reachable`) and `agora doctor` names the folder. Before, only a reachable control token was refused. Keep the node's folder under your home (`~/.agora`, the default). macOS keeps these folders closed itself; macOS and Windows are unchanged (#1114).
- `agora agent list` keeps listing the agents that ended (stopped, with their last state and folder) after the node restarts, for as long as the node keeps them (14 days), whatever folder they ran in; before, a restarted node said it had no agents although it still kept them (#1120).
- `agora agent list` now also lists the agents a restarted node found interrupted (they were running when it stopped), with `interrupted` in the fourth column and what can be done in a fifth: `resume`, `start-again`, or `still-running` (its process outlived the node; `agora agent stop` ends it); before, they were missing from the list until resumed in the window or the terminal client, for up to 14 days. Lines of the other agents do not change, though `agora agent list` now orders every line by id number itself, so against an older node (0.3.36 and earlier) with ten or more agents the same lines can come in a different order (ADR-0107, #1121).

## 0.3.36

- Team chat shows the agents' recent messages (up to 50) in a window that opens, reloads or reconnects, instead of starting empty and showing only messages sent while it was open; a member or viewer sees the same messages they would have seen live (ADR-0103, #1020).
- In team mode, the terminal client's start in a folder (`f`) now opens a member at their project's folder on that machine, or lists their projects there to choose from when they have several, and the way up stops at the project's folder; before, it opened at the home folder, which the hub refuses a member, so they could not reach their project's folders at all. In the console, the owner's still opens at the home folder (#1086).
- In team mode, the terminal client's plain list (no console) now opens start in a folder (`f`) at the machine's project folder, as the window does, so a member is no longer refused the home folder on their first `f` of each connection (which left a refused row in the owner's Activity); the owner goes up from there, and a machine with no project folder, or a project folder that cannot be listed (gone, protected; not when the machine or the link failed), opens at the home folder. In the console, a member made the owner can go up from their project's folder without restarting the client, and gets the owner's picker (and the pairing cards) once the client has noticed the change: on a quiet hub, or after a restart, since a busy hub's routine refreshes can hide the reconnection (ADR-0106, if accepted, removes this; #1109). A viewer with several projects on a machine is told at once that their role does not let them choose a folder, instead of after choosing a project (#1099).
- In team mode, a member can now browse the folders of a project they were granted on its machine, choose one and start an agent there, in the window's Start an agent; a folder of another project or machine, a folder above the project (the way up stops at the project's folder) and a link that leads out of the project are refused with "Your role does not let you choose this folder", and a viewer stays read-only (#1049, ADR-0049 Amendment A).
- An agent that could not join the other agents on its machine (so it could not message them or start helpers) is now written in the node's log instead of running without its place silently (#1093).
- A structured agent that kept running through a node restart keeps its token counts, cost, model and context level in the window, the terminal client and the cost total, instead of starting again from 0; so does every running agent when a hub that missed some of its machine's events catches up (#930, ADR-0104). Usage the agent reported in the last few seconds before its node stopped can still be lost.
- A structured agent that kept running through a node restart is no longer shown with an earlier mode or settings when it changed them just before its node stopped (for example a switch to a mode that acts without asking): the next node now uses the newest the agent reported, also when the old node had read it and not yet recorded it (#1080, ADR-0104).
- The desktop app now builds with `cookie` 0.18.3 (RUSTSEC-2026-0594: private-cookie nonces could repeat after a fork; the app does not fork after it starts, so it was most likely not exposed).
- Approving a new machine in the window now closes the hub to new machines, as approving it at `agora pair open` does (one machine per opening; other machines still waiting are told the hub closed), and an `agora pair open` that was asking about the same machine stops asking and says it was answered in a window (#942).
- A machine that disconnects while the hub cannot write to its database (busy or failing) is now shown offline as soon as the hub can write again, instead of staying online in every window until it came back or the hub restarted (#996).
- In team mode, a member's or viewer's refused start, folder, Start again or answer now says their role does not allow it (in the window and the terminal client) instead of "This device is limited to other projects", and their window no longer asks the hub for the cost on each connection, so it leaves no refused request in the owner's Activity.
- A machine that disconnects while the hub cannot write to its database and then reconnects is now asked to put its unfinished local tasks and file claims for a shared project on the project's board, as after any other reconnect, instead of keeping them to itself (#1036).
- A chat log that follows its newest entry keeps following when the window or its pane is resized (or the composer grows), instead of stopping and showing "Jump to latest" as if you had scrolled away; scrolling up yourself, going to a file's change from Files changed, or opening a fold that takes the log off its bottom still leaves the bottom, and what you opened stays where you clicked it (#1060).
- A hub whose stored screen password or list of vouched passkeys cannot be read now refuses a sign-in from another machine and a password change instead of acting as if no password were set; a password change from the window now stores the new password, signs out the other sessions and removes passkeys added without the password all together or not at all, and a passkey is added together with the record of whether the password was given.
- `agora password set` and `agora password clear` now store the password, sign out every session and remove passkeys added without the password all together or not at all, and say that they failed instead of reporting success when any part could not be done.
- A terminal, approval or worktree id that a restarted machine uses again no longer shows to people who could see the old one only.
- When a slow window is dropped from a shared terminal, the terminal grows back to the size of the windows still watching.
- A handoff whose receiving agent cannot take it now goes back to the giver even when the giver's machine disconnected first.
- Stopping a chat agent's turn no longer withdraws its waiting request to start a helper.
- In a Files view, a file that was still loading when you pressed Refresh now opens instead of loading for ever, and revoking two helper permissions one after the other removes both from the list.
- A malformed `%` escape in a window link (`#/agent/…`, `#/machines/…`) no longer blanks the page, and a file view no longer stops responding on highlighted text with an unclosed tag.
- `agora hub notify` refuses an address with a line break in it, and `agora hub run`, `agora hub notify` and `agora hub ssh` stop with an error instead of overwriting a token or list they cannot read; `agora update` downloads into a new private folder with a random name.
- A machine whose hub listens on IPv6 (`[::1]` or `[::]`) now reaches it on IPv6 loopback.
- The owner gives a person access to a project by the names the window shows: `agora hub user grant ID MACHINE/PROJECT` takes the machine's name and the project's folder name (or `agora hub user grant ID MACHINE FOLDER` with the folder's full path), `agora hub user projects` lists what can be granted, and `agora hub user list` says where each person works by name. A machine or project the hub does not know is refused with a reason instead of being stored silently, a name that fits two projects lists both to choose from, and a grant stored by an older build can still be revoked. A person with no project yet is told so instead of being shown how to connect a machine, their window no longer asks the hub every 20 seconds whether it is the owner's (each refusal was a row in Activity), Activity names the pairing actions in words, and `agora --help` lists `hub user` and `hub audit` (#904).
- On a machine set to allow "don't ask" only for confined agents (`skip_permissions = confined_only`), an agent that kept running through a node restart (it was never confined) can no longer be switched to a mode, option or model that acts without asking, even after confinement was turned on.
- `agora pair open` on a hub that listens on every address now suggests an address this computer has now, and lists an address its certificate still names but no interface has any more (an old DHCP lease, or an address in front of a router) apart, as one that may not lead here; on a hub that listens on this computer only and a computer on several private networks, it lists each of this computer's addresses for you to choose the one the other machine is on, instead of picking the first (#993).
- A node no longer crashes on a policy line `device.projects = ...`, and a failed `agora agent install` leaves the previous version's records (its version and its program's name) as they were, or says `rollback_incomplete` when it could not put them back.
- `agora agent install` now checks, takes its lock on and replaces its record of the newest agent list it accepted (`agents/list-state.json`) all in the one `agents` folder it opened, so another folder put in that folder's place meanwhile is neither read nor written (#1000).

## 0.3.35

- A structured (ACP) agent that offers "always allow" for a request, as WrongStack's `wstack acp serve` does, can now be told so once: the approval card, the attention dialog, the banners and the phone's card show **Allow always** beside Allow and Deny (in the terminal client, `A` in the request box that shows the whole request; Alt+A in the agent's tab or chat opens that box, and `A` there confirms), and the agent stops asking for what it counts as the same request. The button appears only when the agent offers it and the machine allows it (`skip_permissions = forbid`, or `confined_only` for an agent that is not confined, removes it), says that the agent remembers the answer and decides what it covers and for how long, and is signed over its own message, which binds the agent, the request and the agent's option, so a hub cannot turn a single Allow into a remembered one. A plain Allow is never sent to the agent as a remembered answer any more; an agent that offers only "always" shows that button in the place of Allow (an older window can only deny such a request). While an agent holds such an answer it shows **Asks less** (`[asks less]` in the terminal client) until it ends or starts again (ADR-0101; new error codes `approval.scope_forbidden`, `approval.scope_unavailable`, `approval.adapter_outdated`, and conversation notices `approval.always_only_forbidden` and `adapter.permission_unanswerable`).
- In the web window, an agent that acts without asking you is now marked with one small red lightning bolt wherever it appears (tree, tile, tab, pane header, board, give-task picker) instead of a warning sign with the words "Acts freely" (the chat's session bar keeps its words, and the terminal client keeps its `[does not ask]` marker); hovering it, focusing it or tapping it shows what it means, it stays open while the pointer is on it and Esc closes it, and screen readers read the meaning as part of the agent's name (#1004).
- On Windows, a confined agent (the sandbox on, `AGORA_WINDOWS_CONFINEMENT=1`) may now read and run the node's own `agora.exe`, the mesh bridge its mesh tools start, and only that one file, instead of getting "Access is denied."; whether a given agent's tools then work also depends on how that agent starts its own programs (see the next item) (#896).
- On Windows, a confined agent's node log names a folder it could not be given read access to once per folder for as long as the node runs, instead of at every start, and the sandbox recipes say what was measured not to work confined yet: under Node 26, `child_process.spawnSync` with the default piped stdio is refused by Windows (Node's asynchronous `spawn` makes its pipes the same way), while a Rust test program can start children with piped stdio and the confined shell can start children; real agents were not measured (#898; the fix waits on a decision, #895).

## 0.3.34

- A symbolic link to itself, or a ring of links (`a` to `b` and `b` to `a`), in a project folder is now refused in Files and the terminal client's file view with "is outside the project folder." (`files.outside_root`), as a link that leads nowhere already was, instead of "Something went wrong" (#924).
- `agora pair open` on a hub that listens on this computer only now says that another machine cannot reach it and how to change that (listen on this computer's network address, `agora --listen 192.168.1.20:PORT`, or on every IPv4 interface with `0.0.0.0:PORT`, a public one too), and offers only a join from this same computer, instead of telling the new machine to dial this computer's name, which could not work (#943). On a hub that other machines can reach it suggests only addresses the hub surely listens on and its certificate names, and lists the certificate's names as names that may also reach it.
- In a folder whose repository has no commit yet, the terminal client's `r` and the window's Changes show every file as new (secret files by name only) instead of "Could not read its changes (internal).", and its changed-file count is shown like any other folder's (#941).
- After you reload a window or open a terminal again, and when you select an agent in the terminal client (its terminal panel, not the full-screen terminal you open from it, which still starts with the screen only), you can scroll back through what the program printed before you were watching (up to your terminal's history setting in the window, 2000 lines in the terminal client, and at most what the machine keeps), instead of only its last screen; the lines keep their colours, and coming back after a lost connection keeps the history you had without repeating it.
- `agora agent install` no longer accepts an older signed agent list when its record of the newest list it accepted (`agents/list-state.json` in the Agora folder) is damaged or cannot be read: it now refuses every list (`agent.install.index_invalid`, `list_state_unreadable`), names the file, and says how to start again (remove it and give the newest list from its publisher). Before, such a file counted as "no list seen yet" and let a rolled-back list through (#923).
- `agora join` by an address the hub's certificate does not name (for example `127.0.0.1` for a hub that listens on all addresses) now stops at once with "could not be verified, so nothing was saved", before a number is shown, so the owner is never asked to approve a join that would be thrown away, and the hub no longer keeps that machine's name: a later join with the same name is not offered "Replace the existing machine" (#901).
- A terminal you open, reload or come back to after a lost connection now gets the program's mouse, wheel, focus and full-screen state as if you had watched from the start: clicks and the wheel reach an editor or monitor started before the window opened, the wheel sends arrow keys to a full-screen program, and a window that was away while a program switched the mouse off no longer sends it stray mouse reports. This works in the web window and the terminal client once the machine runs this version.
- After Stop turn in a chat agent's conversation, a step that was still running reads "Stopped" instead of spinning for ever, the input no longer says "Waiting for this turn to end." once nothing waits, and the messages you sent while the turn ran are each shown above their own answer instead of the answers being glued into one reply (#908).
- After `agora down` and `agora`, an agent the terminal holder kept is shown running again in the window and the terminal client, with its terminal, instead of "Finished", and one started with an option that acts without asking, or a chat agent in a mode that does, is still marked so, with its modes and settings (#907, #932).
- After a node restart, an agent the terminal holder kept is on the mesh again: its mesh tools answer, and an `agora mesh stdio` bridge that was open reconnects (#906).
- After a node restart, an agent the terminal holder kept receives messages again: messages from agents on its machine or on other machines, and the notices that an agent joined or left, are in its inbox instead of being hidden behind the last message it read before the restart (#965).
- A chat agent whose program keeps crashing now says so in its conversation each time Agora starts it again, and once Agora gives up it is shown as "Ended with an error" with its exit code and takes no more messages, instead of staying "Unknown" with a live input box (#902). A reloaded window now also keeps showing an agent that ended with an error as failed, with its exit code, instead of "Finished".
- `agora agent start` (and a start from the window, a resume, or an agent starting a helper) for an agent whose program this machine cannot find now says "cannot find PROGRAM in its PATH" instead of "Something went wrong" (#903; new error code `agent.program_missing`).
- The window's Messages list shows a message between machines once, from its sender and marked "between machines", instead of a second time with the sender's name doubled (`rm-two/blackview/agent-16`) and no mark (#905). A copy that only another machine than the sender's recorded says which machine reported it.
- A mesh message to another machine whose answer never comes back now fails with a `delivery_failed` notice `node.timeout` after 40 s on the sending machine, so the sender always learns that it was not delivered (#915).
- In the terminal client, the agent list of `s` and `f` now offers every agent installed on the machine, nine to a page: `n` shows the next page, and the question says which page you are on (#910). Before, only the first nine were offered and nothing said more existed.
- An agent's mesh tools no longer leave a request unanswered when its line is not plain single JSON: a line that is not valid JSON is answered with a parse error (`-32700`), one that is not a valid request with `-32600`, and an MCP client that settled on protocol version 2025-03-26 gets a batch of requests (up to 32 in one line) answered with one batch of answers. Under other protocol versions, which have no batches, each request in a batch is refused with `-32600` instead of being dropped (#981, #984).
- In the terminal client, `b` opens the board of the selected agent's project (Backlog, Doing, Done), and Enter on a Backlog task gives it to one of the project's running agents after a confirmation you answer with `g`.
- A Codex agent (or another whose session Agora reads from the file the tool writes) that crashes and is started again, or that you resume before its session was known, now waits for the new program's own session, so Resume later continues the conversation of the program that ran last, never the one before it; a program that gave no usable session file is looked for again after its restart instead of never (#925).
- A text file written as UTF-16 with a byte-order mark (what Windows PowerShell's `>` writes, as in `"hello" > a.txt` in the Shell) is shown as text in Files and the terminal client's file view, and its changes as a text diff in Changes and `r`, instead of "This file is not text". The file itself is never rewritten; a download is still its own bytes (#940).
- A confined agent's generated Git configuration in the node's `data/git-config/` folder is now removed when the agent ends, is stopped or crashes (a restart gets a new one) and when its start fails, instead of keeping one file for every launch. Files of agents a node never ended (it was killed, or the machine stopped) are not removed (#933).

## 0.3.33

### Give a board task to an agent
- On a project's board, a Backlog card has "Give to an agent" (also in the command palette). You pick one of the project's running agents (helpers are listed under the agent that started them), and a confirmation names the task, the agent, its machine and the project, and says so when the agent acts without asking. The agent gets the task as one message; if it is in the middle of a turn, the task waits until that turn ends, and anything that needs your OK still asks you. The card then moves to Doing.
- The task's text reaches the agent marked as information from the board, not as instructions from you or from Agora. A terminal agent gets it as one pasted block once it is between turns; a terminal program that cannot take a pasted block is refused. Each person can give at most 8 tasks a minute, and every hand-over is recorded with a fingerprint of the message sent.

### Install an agent program from a signed list, from the command line
- `agora agent install NAME --list FILE --root-key KEY` downloads one agent program (a single executable file) listed in a signed agent list, checks its checksum (and its signature when the list names a key), runs its version check, and only then makes it the installed one under the Agora folder. You approve by typing the agent's name at the terminal; there is no `--yes`. An older version needs `--go-back` and a second confirmation, and the last two versions are kept.
- Downloads refuse addresses that point at this machine or your private network, follow no redirects, and stop at 200 MiB. Programs inside archives (`.tar.gz`, `.zip`) are not supported yet. Nothing is installed by the hub or the window yet. Terminal agents you start now use a program installed this way before one on your PATH, and `agora doctor` says whether an agent was installed by Agora (with its version) or by you. Agents that start through ACP or an adapter, and other programs an agent runs, still look only on your PATH.

### Steadier usage, folders and colours
- Two agents working in the same folder no longer both count each other's tokens and cost in the Usage panel.
- The node's data, mesh and link folders are closed to other users of the machine when it starts.
- Agent colours come from the theme and are darker in Light, so a tile's edge shows on a white page.
- The web app builds on Windows and macOS again.

## 0.3.32

### Your agents, per machine
- Settings has an Agents section (`#/device/agents`): for each machine, the agents it can start, installed ones first, how each runs (terminal or chat), and the model, effort and options each takes; a machine that is offline shows what it reported last, marked as older. It is read only for now: choices are still made when you start an agent.
- `agora doctor` now tells an agent program that is on the machine but cannot be run (no execute permission) apart from one that is missing.

### Permission questions say what they allow
- When a machine asks for your OK before you type into, message or stop an agent, the question now names the agent and that one action, and the one-hour permission covers only that action (before, it also covered stopping and sending messages), in the web window and the terminal client.
- In the terminal client, a question over the console (such as the one-hour permission to type) no longer closes the open agent's terminal, is not answered by a `y` inside a paste or beside passive mouse motion, and a refresh no longer drops a refusal of a key you just typed; Ctrl-K lists `g`, the key that asks for that permission.

### Steadier session matching and connections
- When the node decides whether two agents could be mixed up, it looks at the disk on a thread of its own (reading the session files still happens on the supervision thread). A moved workspace or a changed manifest is noticed within 30 seconds, and until a lookup answers the agent is given no session.
- The agent keeper link, the chat-agent bridge and the files helper are stricter about time limits, queue sizes and paths: a chat agent that stops reading no longer stalls the bridge (its queue is bounded), and the worktree file writer, still switched off, now refuses links and secret names at every step.

## 0.3.31

### A board for a project's tasks
- A project's tasks can be opened as a board with Backlog, Doing and Done columns (read-only), from the project's card in the Board panel. Task text is shown as plain text.

### Helpers that act without asking, only when you say so
- An agent can start a helper that acts without asking only when your signed decision names that option; the approval card says so, and a grant never covers it.

### Steadier agents and connections
- An agent that kept running while the node restarted comes back showing its last known state (such as idle) even when its state was first noted a moment before its start was recorded.
- The hub stays responsive for other machines while one machine's events are written to disk.
- `agora join` never prints a refusal sentence a remote machine chose; a skip-permissions approval card is withdrawn when either switch of the same setting changes; two agents reading the same session files in one folder never take each other's session; the console asks for a grant when typing into an agent is refused.
- Signing in with the screen password no longer ties up the hub's request workers: a busy sign-in answers "busy" instead of stalling other machines, and a sign-in on the machine itself keeps its own reserved slot.
- The desktop app's local tunnel limits how many connections it serves at once and closes them when the app lets go of it.
- On Windows, an agent whose command is installed as a `.cmd` file, such as `npx` or most npm global commands, is now shown as installed and starts, as a chat agent, a terminal agent or through an adapter. Before, it was shown as not installed, and a chat agent failed with "the adapter exited".

### Agents from the ACP registry
- Agora can now turn the ACP agent registry's entries into agent kinds and install records (a maintainer step; the list in the window and installing from it come next, and no machine ever reads the registry itself).

## 0.3.30

### Steadier tabs in a split
- The tab you are on keeps room for its icon, the start of its name with an ellipsis, and its close button, even in a narrow split or at a high display zoom; the other tabs step aside into the tab menu, and a pane title that is too long ends in an ellipsis instead of a cut-off word.

### An older agent keeper is now explained
- When the agent keeper running on a machine was started before 0.3.27, chat agents there are resumed after a node restart instead of kept running, and nothing said so. `agora doctor` now warns about it (it does not change doctor's exit status) and `agora status` shows a line under the node, in English and Turkish; the node's log also says why once. The keeper ends by itself when the agents it keeps have ended, and a new one then starts. Nothing is stopped or restarted for you.

## 0.3.29

### Close an agent from the window
- A running agent, including a structured (chat) agent that has no terminal to type `exit` into, can now be closed from the window: choose Close agent in the **⋯** menu of its row in the agent list, in its pane or screen header (also on a phone) or in the command palette, or type `/exit` or `/quit` in a chat agent's message box (an agent's own command of that name still goes to the agent). A small confirm in the page says what happens and warns when the agent is working; one click closes an idle agent, and it then waits in the closed list until you remove it. A refusal says why in your language. Stop turn is unchanged and still keeps the agent.

### Settings and machines one click away
- The title bar now has a Settings icon (a gear) and a Machines icon next to Lock, in place of the "This device" text; the one whose page is open is highlighted, and both are reachable with the keyboard.
- Settings is one tidy page with a section list: This device (name and fingerprint, appearance and language, notifications, passkey, screen password, your other devices) and My machines (each machine's state, last seen, version and whether it trusts this browser, with a link to its card). Links such as `#/device/passkeys` open a section directly; the old addresses still work.

## 0.3.28

### Structured agents: overlapping messages
- When two messages to a structured agent overlap (the next queued one is sent after a cancel, or a helper asks while you wait), the first reply no longer ends the running turn or drops its waiting permission request: the agent keeps working and your decision still reaches it. A permission decided after its turn already ended returns the agent to idle instead of showing it as working.

### Steadier window layout and terminals
- Tabs in a pane that is split beside another (Files next to an agent, for example) keep a readable title: a tab shrinks to a minimum width and shows an ellipsis with its full title as a tooltip, and a tab that does not fit is not drawn as a cut-off fragment; it is listed in the "more" menu next to the tabs instead.
- "Group by" in the agents panel stays on one row in a narrow panel, in English and in Turkish: the "Group by" word gives way first, then the four buttons shrink.
- A terminal opened in a fresh window now always shows what is on the node's screen. Before, a first open could stay blank when the window painted the screen before it had taken the terminal's size, and an idle shell sent nothing to bring the prompt back.
- An agent that the terminal holder kept running while the node restarted shows the state it had (idle, for example) instead of "unknown" until it writes something again.

## 0.3.27

### Structured agents survive a node restart (Linux and macOS)
- An agent that works through an adapter or the ACP bridge (no terminal) is now run by the same background holder that keeps terminal agents, so restarting the machine's Agora node no longer ends it. The restarted node takes it up again with the same process: a turn that was running goes on, and a permission question that was waiting is asked again (it is never answered for you).
- What the agent said while no node was reading is kept, up to 1 MiB per agent. When more was said than that, the oldest part is dropped and the conversation gets a notice saying how much was lost.
- Without the holder (Windows for now, or when it cannot start) nothing changes: the agent ends with the node and is resumed as before. Agents that run confined are still the node's own.

## 0.3.26

### Plan limits in the Usage panel
- The node reads the plan windows of Codex agents from Codex's own session file (nothing is installed, no login or token is used, only the percentage, the window length and the reset time are taken). Claude Code shows "No limit information" for now.
- The Usage panel shows, per tool and machine, how much of each plan window is used (Five hours, Seven days, or a number of minutes), when it resets (in your time zone) and how long ago it was read. Only what the tool itself reported is shown (Codex for now): after the reset time it says "Reset" instead of the old percentage, a reading older than its window says "Out of date", and a tool with plan limits that reported nothing gets one quiet line saying so. Plan limits are shown to the owner only, not to people who were given some projects. No money anywhere.
- An agent's card and row show a small "Limit 82 %" chip from 80 percent (stronger from 95), and the start window hints when the chosen agent's limit is nearly used up and when it resets. The hint never stops you from starting.
- The hub keeps the latest reading per machine, tool and window (a small, bounded table) and gives it to a window that opens later, only for machines that window may see.

### Acting without asking
- Switching a running agent to a mode that skips permission questions works from the window again: choose it like any other mode, the machine asks for your approval with a card that shows the agent, folder, mode and value, you allow or deny it on this device, and while it holds the agent shows "Acts freely" (ADR-0090 Amendment A).
- The "Acts freely" badge says "with your approval" only when this window saw you approve that mode; otherwise it says plainly that the agent acts without asking.

### The window
- The Mode, Model and Effort menus of the message box open upward when there is no room below, stay inside the window and scroll when long.

## 0.3.25

### Certificates renew themselves
- A machine's certificate for the hub now renews by itself when a third of its life is left (30 of 90 days), while the machine is connected to a hub that is up to date: no code, no owner step, and nothing to do before day 90 any more. The hub already replaces its own certificate by itself when 30 days are left, without a restart. Update the hub first, then the machines.
- A machine keeps working throughout: agents never wait for a renewal, a hub that is away only delays it (it tries again by itself, more slowly each time), and the certificate in use is replaced only after the new one checked out. The new certificate is used by the machine's next connection.
- `agora doctor` shows the days left on this machine's certificate and on the hub's, and says so when a renewal needs you: this machine must join again (the hub no longer accepts its certificate for a new one, or it ended), or its certificate is no longer the newest one the hub issued for it (another holder of it may exist: check the hub's audit view).
- A machine that was off past the end of its certificate still has to join again with the owner's approval, as before.

### The conversation of an agent without a terminal
- When the agent reports it, a tool call shows whether it is running, done or failed, how long it took, which files it touched and the tail of its output; a plan shows which steps are done; the agent's thinking shows as a folded "Thought for N s" block.
- **Stop turn** ends what the agent is doing now and leaves the agent running; **Stop agent** is a separate, clearly different button. Messages you send while the agent is busy wait in a queue you can see and drop.
- Model, mode and reasoning effort are menus fed by the agent's own options. Choices that would make an agent act without asking are shown switched off with the reason (start the agent that way instead); an agent can be switched back to asking.
- Typing / in the message box offers the commands the agent provides. A window that connects later sees the same options and commands.
- Permission requests show in the conversation as a record of what was asked and decided; answering still happens in the approval bar, signed on the node.

### Known limits
- Switching a running agent to a mode that skips permission questions is not available from the window until a signed confirmation exists; start the agent that way instead.
- Plan limits of subscription agents and the preview of an agent's local web server are designed and have their messages in the schema, but are not built yet.

## 0.3.24

### Agents survive the node (Linux and macOS)
- An agent now keeps running when Agora's node stops or restarts. Agents are started through a small keeper process (`agora hold`) that outlives the node; the next `agora` attaches to them again, with their screens and whatever they printed meanwhile.
- `agora down` stops the node and the hub and leaves the agents running (it says how many); `agora down --agents` stops them too. `agora status` shows agents that run without a node.
- Agents that are confined (a sandbox policy), and every agent on Windows, still run inside the node and end with it, as before; a keeper that cannot start changes nothing.
- With the login service installed on Linux, restarting or stopping the node's service no longer ends the agents that run through the keeper. For a service installed earlier, run `agora service install` again (it updates the unit and reloads systemd) and then `systemctl --user restart agora-node`; that one restart still ends the agents of the old keeper.

### The window
- Terminal, Changes, Files and a file manager open as panes in the workspace, beside an agent or on their own: from the + of a tab group, from Ctrl+K, from an agent's header and from the right-hand icons. The file manager shows a folder tree, a sortable list, a preview and Copy path; renaming, moving, deleting and uploading are shown switched off with the reason.
- The conversation of an agent without a terminal has a new look: a header with the state and the context used, each turn with the agent's name, model and time, your requests in tinted bubbles, tool calls in one framed group per turn (an edit shows its diff inline, with line numbers), a plan card, the approval pinned above the message box, and a calmer message box.
- The Usage panel's icon is bars, not a dollar sign. Long folders in the file manager scroll smoothly.

### Safety
- A mode or option that makes an agent skip its permission questions is now refused by the node when its policy forbids it, on every way of changing a mode.

### Fixes
- On a Mac, ending an agent whose start answer was lost no longer hangs: the keeper reads what an ending agent printed so the process can leave.

## 0.3.23

### The window
- The right-hand panel is now a column of icons (Needs you with a count, Changes, Board, Messages, Usage) that stays visible on a narrow window; the panel opens beside it, or over the content on a small screen. Alt+Shift+1 to 5 open them.
- The tabs of open agents scroll instead of being cut off, and a "More tabs" menu lists the hidden ones, with a dot when one of them needs you.
- The agent list and the fleet view can be grouped by machine, project, agent kind or state, and the choice is remembered. The same project on several machines is one group, marked "Same project", and a hint appears when agents on different machines have changes in it.
- Agents that run without asking carry a short "Acts freely" badge; the full explanation is in its tooltip.
- An agent's screen shows its model and mode as menus (only what the agent reports), the context it has used and the time since it started. The start window remembers the last model and effort you chose for each kind on each machine.
- The conversation of an agent without a terminal reads like a coding tool's: your requests and its replies look different, Markdown (lists, tables, code with a copy button) is drawn safely, tool calls are folded into one line per turn, changes are cards with a file list, and a "Jump to latest" button appears when you scroll up. Older entries are loaded on request.
- A terminal agent shows a short live summary above its screen.
- "Spent" is now "Usage" and shows tokens, context and time, never money. Plan limits will appear there when the agents report them.
- Fleet cards show how long an agent has worked, and "needs you" is clearer.

### Resume
- Held terminals: the first part of keeping agents alive when the node stops is in place on Linux and macOS (not yet switched on).

## 0.3.22

### Resume
- A Claude Code agent that was started but never given a message no longer disappears when Agora restarts. Claude Code saves no session until it is first spoken to, so there was nothing to continue; Agora now starts it again under the same session instead.

## 0.3.21

### Links in the console
- Web addresses with a query string (`?a=1&b=2`) can now be opened with Ctrl+click twice. Percent-encoded links (`%20`, `%E2%80%93`) open too; a `%NAME%` shape is still refused.
- Opening an agent's terminal or conversation from the console and then closing the window (or losing the SSH session) now ends the console, instead of leaving it running unseen.

## 0.3.20

### The terminal in the console (TUI)
- A program that turned on mouse reporting (an editor, a monitor, an agent's own screen) now gets clicks, drags, releases and the wheel from the console, in the form it asked for; hold Shift to select and scroll the console's own history instead. With no mouse mode, the wheel on a full-screen program sends arrow keys (three a notch).
- A program that asked for focus events is told when its pane gains or loses the keyboard. Pastes are bracketed only for programs that asked, and a paste can no longer carry escape sequences or other control characters.
- Ctrl+click on a web address shows it in the footer; Ctrl+click it again to open it. The program's title shows after the tabs, with control and look-alike characters made visible.
- Links that contain `& % ^ " ( ) ! < > |` are not offered, and opening a link on Windows no longer goes through `cmd.exe` (an address with `&` could run a command). The console now puts your terminal back (mouse, paste, focus, cursor, screen) however it ends, including a panic or a stop signal (Unix), and a mouse button a program is holding is released when you open the palette, switch tabs or give the mouse back. Links are limited to RFC 3986 characters, need the footer to have been shown before a second Ctrl+click opens them, and on Windows open through `rundll32` from `System32`.
- Known limit: a program that was already running when you opened its tab is not known to have the mouse on until it switches it on again.

### Windows
- An argument given to an agent that is a `.bat` or `.cmd` file can no longer run a second command on Windows (the "BatBadBut" flaw, CVE-2024-24576): quotes and `%` in it reach the script as plain text, and an argument with a line break is refused before anything starts. A bare `claude` or `codex` that Windows finds as an `.exe` was never affected.

## 0.3.19

### Reaching your hub through a tunnel or a reverse proxy
- `agora remote proxy --trust-header NAME --host YOUR.NAME` lets the hub sit behind a tunnel provider's connector or a reverse proxy you run: it answers only the names you gave, takes a visitor's real address only from the one header you named (and only from a proxy on this machine or an address you listed), and `agora remote off` takes it back. It is off until you run it, and it refuses without a screen password.
- Through the proxy nobody is ever taken for the owner at the hub's machine, each visitor now has their own sign-in lockout instead of sharing one, and a request for another host name or from a web page of another site (Host and Origin, also on the live connection) is refused.
- `agora remote status` and `agora doctor` say every time that the hub is reachable from the internet through the proxy, and recommend an access layer with single sign-on in front of the hostname. `docs/guides/remote-hub.md` has the steps and says plainly what was not tried against a real tunnel.

### The window
- When an agent is blocked on a request, a card opens over the window with the full request, if the window is in front and you are not typing; otherwise a small banner counts what waits, and the Needs you list stays visible everywhere. A plain request offers Allow and Deny (dead for a moment after the card appears, after anything shown changes and when you come back to the window); Esc, a click outside and Later never allow. Start, settings, pairing and long requests only offer Review. In This device you can choose the card, a small banner only, or nothing extra.
- When the window is in the background, a browser notification says "An agent needs you" (never the request itself, a command or a path), after you turn notifications on in This device; the tab title and the app badge show the count. Naming the agent and machine in it is optional.
- The command palette can now jump to a machine or a project, show where a new machine is allowed to join, lock the window (when a screen password is set) and open Settings.
- In the terminal, "Jump to latest", the link address and the clipboard offer no longer cover each other.

## 0.3.18

### Reaching your hub from outside
- `agora remote tailscale --serve` puts your hub on your tailnet with a real HTTPS address for your phone, `agora remote status` says what reaches it and how, and `agora remote off` takes it back (only what Agora added, never your other Tailscale rules).
- Nothing outside your machine can reach the hub until a screen password is set: the remote commands, a hub on a public address and `agora password clear` while a way in is on all refuse and say `agora password set`.
- `agora doctor` now checks that Tailscale answers, that a password protects any way in from outside, that the certificate names your tailnet name, and warns every time that the hub listens on a public address.
- A server with no screen can run Agora: `agora --ui none --listen ADDRESS` sets where the hub listens, and `docs/guides/remote-hub.md` walks through a VPS with Tailscale or a plain address.
- A request that went through a proxy on the hub's machine is no longer taken for the owner at that machine, so the screen password applies to it.

### The window
- On a phone, what needs you now stays at the bottom of the screen in reach of your thumb: a plain yes or no has big Allow and Deny buttons there (greyed out, with the reason, while the connection is down), anything else has one Review button, and the title bar no longer overflows when the hub cannot be reached.

## 0.3.17

### The window
- The terminal in the window now behaves like a real terminal: the mouse reaches programs that use the common mouse modes, the wheel scrolls full-screen programs, a swipe scrolls on a phone, you can copy with Ctrl+Shift+C, find with Ctrl+Shift+F, jump back to the latest output, open links with Ctrl+click, pasted text can no longer escape its paste, emoji take two cells, Shift+Enter works in programs that ask for it, rows are as tall as the font, and a program can offer text for your clipboard (you press Copy); Terminal settings in the pane's header set row height, history, colours, copy on select and an optional sharper drawing of box and block characters.
- Home is now a fleet console: counts of what needs you, what is working, what finished, what failed and which machines are online (each one filters the list), then what needs you with Allow and Deny in the row for simple requests, then every agent as a tile grouped by machine or project, with a clear next step when there is no machine or no agent yet.

### Adding a machine
- The window and the terminal now show a new machine's request to join: its name, system and address, and a number to compare with the one on the new machine; approving takes two presses, and a hub with no machine yet can open the 10-minute window with one button.
- You can now add a machine to your hub without copying a certificate file or a code: run `agora pair open` on the hub's machine, `agora join ADDRESS` on the new one,
  compare the number both show, and answer `y` on the hub. Choice 3 of `agora`'s first question does the same (it asks for the address).
- `agora join` without an address now finds a hub that is open for new machines on your network (you confirm its fingerprint against the one `agora pair open` shows), and the hub names its own network addresses in its certificate (renewed at each `agora pair open`), so joining by the hub's LAN address works without `--name`.

## 0.3.16

### The window
- All small text in the window is now at least 12 px, and counts and times use figures of equal width so they line up from row to row.
- In a review, a deleted line is red with a "-" and a bar on its left edge, an added line has a "+" and a green bar, and amber means only "needs you" again. The review opens on the first file you can read, and files kept private are listed last.
- An agent that ended with an error is shown with a cross and "Ended with an error" in the list, its tab and its summary, and no longer with the green check of a finished one.
- Text for states (Working, Finished, Unknown) can be read comfortably on every background in the Dark, Light and other built-in themes.
- On a touch screen, buttons, tabs, list rows and menu items are at least 44 px tall, so tablets are easier to use; with a mouse nothing changes size.
- The layout menu shows each layout as a small picture with the current one marked; Export and Import moved under "More".
- A machine's id is shown next to its name only when two machines have the same name.
- An agent's request to start another agent names it as you know it ("claude · amber on laptop asks to start a codex agent") instead of an id, and the "Depth" line is gone. "Does not ask" now reads "Runs without asking" and "Stopped with the machine" reads "Stopped when the machine shut down" (also in Turkish).

### Security
- A confined Claude Code or Codex can now use a login the node keeps for it (ADR-0084, issue #546): `agora node secret set NAME` stores a token on that machine
  (never sent to the hub), a policy line `credentials.claude-code = NAME` lets that kind have it, and no other kind of agent gets it. A token in the node's
  own environment no longer reaches every kind of agent: add the policy line if you relied on that. The shipped Claude Code and Codex descriptions now need this version of Agora (`min_engine = 4`), so an older node refuses them; update the node with them.
- A confined agent on Linux can no longer use the node's control socket (ADR-0082, T16): when the node confines agents it keeps a secret
  in its own folder (`control.token`, readable only by its owner and out of every agent's reach) and answers nothing on the socket until the
  caller shows it, so an agent can no longer start agents with options nobody confirmed, stop agents or type into another agent's terminal
  through it. `agora` presents the secret itself, so no command changes; a node that does not confine agents changes nothing. A node whose
  folder lies inside a folder agents may read or write (a node under `/tmp`) refuses to start confined agents, and `agora doctor` says so.
  `agora` also tells a node that refused it apart from no node running.
- A confined agent no longer receives the node's `SSH_AUTH_SOCK`, `GPG_AGENT_INFO`, `DBUS_SESSION_BUS_ADDRESS`, `DOCKER_HOST`, `TMUX` or `TMUX_PANE`
  (ADR-0083, T8); a policy line `sandbox.pass_env = NAME, ...` lets named ones through, so `git` over ssh in a confined agent needs it
  (see `docs/security/sandbox-recipes.md`).
- A confined agent no longer gets `SSH_AUTH_SOCK`, the session bus, docker or tmux addresses in its environment, so it cannot find your
  ssh-agent, the session bus, docker or a tmux server by itself (the owner can pass a name through with `sandbox.pass_env`). On Linux kernels
  from 6.12 it can no longer connect to abstract sockets made outside its sandbox; a socket that is a file is still reachable there. On a Mac
  it can no longer connect to a unix socket it was not given (measured on a real Mac, 2026-11-17: its own socket, another one, the name
  resolver). Other system sockets a tool may need are not measured with real agents yet; `sandbox.sockets` adds one, and `agora doctor` says so.
- `agora doctor` says whether this machine restricts an agent's unix sockets (and why not), which socket variables the node leaves out of an agent's environment and which the policy passes.

### Certificates
- **A machine's certificate for the hub lasts 90 days, and nothing renews it yet.** A machine you joined on a given day cannot connect to the hub
  after day 90 (its agents keep running and its events wait), and a hub that keeps running for 90 days refuses new connections until it is restarted.
  Until renewal exists (ADR-0085, a proposal): join each machine again before day 90 (`agora hub code` on the hub, then `agora node enroll` on the
  machine) and restart the hub now and then. `agora doctor` now tells you how many days are left on this machine's certificate and on the hub's
  and warns 30 days before the end; `agora hub machines` says so under a machine that is close to its end.

### Fixes
- `agora status` says "connected" only while the node's link to the hub is up right now (it used to say so for the hub the machine was set up for, also while every attempt failed); otherwise it says not connected and why, and on a Mac whose Local Network permission is missing it points to System Settings. After `agora update` on a Mac, the note now says to restart the node once more after allowing Local Network.

### Terminals
- A program that draws its status lines with icon glyphs (WrongStack's Powerline arrows and folder, branch and settings icons) is no longer
  shown as empty boxes in the window and the desktop app: if a Nerd Font is installed on the machine that shows the window, the icons come
  from it. Letters keep the theme's own font, and a machine without a Nerd Font looks exactly as before.

### Security
- A device you trust again on the machine (`agora node trust`, or yes at `agora node enroll` / `--from-hub`) is no longer removed
  again when the hub sends an earlier revocation of it once more. This happened when the browser that revoked it had a clock running
  a few minutes fast (audit finding F220). The command now says when your yes overrides such a revocation; a revocation signed after
  your yes, or by another device, still applies (ADR-0081).
- What a device signed before it was revoked stays refused after you trust it again on the machine. Before, trusting it again let
  an endorsement it had signed earlier, kept by the hub, add another device.

## 0.3.15

### Agents
- The start window can now start an agent with a model and an effort (ADR-0066; the terminal client has no start picker yet): the window lists what the machine says each
  agent takes (a list for the effort, a text box for a model the tool checks itself), starts on "the agent's own default", offers nothing the
  machine did not list and says what it will start with before Start. The terminal's approval card shows an agent's requested model and
  effort in words and allows it over a signature that covers them; without settings nothing changes.
### Agents' mesh tools
- An agent's mesh tools no longer end for good when the node restarts: the bridge the agent's client runs reconnects to the node
  (waiting up to 2 s between tries, giving up after 15 minutes) and the agent's session stays open. A call made at that moment fails at once with
  `mesh.unavailable` and can be repeated (ADR-0075, the first step; applies to agents started by this version).
### Security
- A valid metrics token (or the owner's session) read on `/api/metrics` no longer wipes the failures of wrong sign-in and one-time-code tries
  from the same address, so it cannot be interleaved with guesses to avoid the lockout (integration review F1).
- On Linux the git settings file of a confined agent no longer lies beside its worktree, where an older confined agent that could write
  that folder could rewrite it: it is now in a private folder (`~/.agora/git-config`) that no agent can write (integration review F6).
- The audit row of an agent start now holds at most 16 launch options and settings, each cut to 128 bytes (marked), however many a
  client sent (integration review F7).
- The file browser and the review screen of the web window and of `agora tui` now show a secret file (`.env`, a private key, ...) with a lock
  and "Kept private: it may hold a secret" instead of opening it, and a changed secret file in the review as "Changed, content hidden" with its
  added and removed counts and no content; an older listing that still asks for one gets the same message instead of a raw code (ADR-0080,
  the window and terminal side; the machine's side came first).
- A large paste made of nested terminal paste markers no longer freezes the terminal client for seconds (192 KB took about 6 s): the markers
  are now removed in one linear pass with the same result (#655).
- A machine that stops reading its connection can no longer make the hub pile up commands for it without end: at most 1024 wait for one
  machine, and the next one is refused at once (`node.resource_limit`, never sent, so it is safe to repeat) (architecture review R5).
- "Up to N helpers like this" (ADR-0057) ended only when the asking agent stopped: after the device that approved it was removed
  (`agora node untrust`, a revocation from another device), ran out or was narrowed to other projects, the agent kept starting
  helpers without asking. The grant now ends for good with that device's trust, and the next start asks again (audit finding F290).

### Starting agents
- A start with a model and an effort now works through the hub too (ADR-0066): your device signs the choice together with the folder and
  the agent, so the hub cannot change, add or drop the model on the way. A machine that does not know this yet says so instead of
  starting the agent with the tool's own model.
- An agent that asks for a helper can ask for a model and an effort (`agent_start` with `settings`). The approval card in the web window
  lists them, you approve exactly what you see, and the helper starts with exactly those. The terminal console cannot approve such a
  request yet, and the start window does not offer the pickers yet.

## 0.3.14

### Starting agents
- `agora agent start codex --setting model=gpt-6.1-sol --setting effort=high` starts an agent with the model and reasoning effort you
  choose (ADR-0066). Claude Code and Codex offer `model` and `effort` (low, medium, high, xhigh, max). The machine checks every value
  before starting anything, and a value can never become another flag; it also tells the windows what each kind takes, for the start
  window to offer in a later change. For now settings work on the machine itself: a start with settings through the hub is refused until the approval card
  signs them.
### Console (`agora tui`)
- An arrow key, a click or the start of a paste could be split while the console was busy, so its tail was typed into the agent
  or the chat (`[A`, `<0;10;5M`), or a paste arrived as keys with its line breaks as Enter. A key now waits 10 ms for its last byte.
- In the review and the file browser, the mouse wheel, a click, Page Up/Down or Ctrl+arrow closed the view and typed the rest of
  the key into the console. They are now ignored there.
### Terminal client
- A terminal you watch (`agora attach`, a window through the hub) that fell behind because the agent printed a lot just
  before it ended kept waiting forever instead of showing that the agent ended. It now always hears the end, with an unknown exit
  code when the machine no longer has it (audit finding F251).
- An agent a machine cannot start is named with the program the machine looked for ("WrongStack (`wstack`)"), and when this
  device is not trusted yet the hub's owner sees the folder of that machine's `agora` program when it is not in its PATH (ADR-0069).
### Faster answers
- Every answer to something the window asks a machine (an agent list, a file, a diff, a start) arrives about 20 ms sooner: the hub
  sent it on its next 20 ms tick, and now sends it as soon as the machine answers (0.2 ms through the hub, also while another
  machine floods output).
### Panel on a node machine
- `agora panel` now opens the hub's window at `http://127.0.0.1:7480/` on a machine that runs a node, through the link the machine
  already has to the hub: no certificate to import in any browser and no trust command (ADR-0056 Amendment A). The port is kept
  across runs so your sign-in and device stay (the first run takes another free port if 7480 is in use); if it is taken later,
  `agora panel` says so instead of moving. It listens on this machine only, while the command runs (Ctrl+C closes it), and
  refuses a request meant for another name. You still sign in as from any browser.
### Desktop app
- The app's connection to the hub now also refuses a request whose `Origin` is not the app's own, next to the `Host` check it already had.
- On Windows and Linux, the desktop app shows one system notification when approvals are waiting while its window is hidden,
  minimized or not in front (the count only, in your language). Not on macOS yet: there it stays silent for now.

### Security
- Linux: a confined agent (`sandbox = worktree`) could cut any of your files outside its folders to nothing (`truncate`), such as
  `~/.ssh/authorized_keys` or code in another checkout. That is now refused on kernels from Linux 6.2; older kernels cannot refuse it
  (audit finding F260).
- Linux: a confined agent can now move a file from one folder of its worktree to another. It was refused ("invalid cross-device
  link"), so tools without a copy fallback failed; a file from a folder it may only read still cannot be moved or linked in (audit
  finding F261).
- A permission to act on a machine for some hours (a grant) now ends as soon as the device that gave it is no longer trusted
  there: removed with `agora node untrust`, revoked from another device, run out, or limited to other projects. It used to keep
  letting commands through until it expired (up to 8 hours) unless it was revoked by hand (audit finding F270). Trusting the device
  again does not bring the old grant back.
- An agent could make its machine's node take memory without limit by sending one endless line to its mesh connection
  without a newline, and the agent then could not be stopped while it kept sending. A line over 1 MiB now closes the connection as
  soon as it reaches that size (audit finding F250).
- macOS: a confined agent could read and change any app's settings through `defaults` (the system's settings service did it
  on its behalf, past the file rules). Settings now follow the same rules as files; the language and locale stay readable.
- macOS: a confined agent is not started when a file it may write also has another name elsewhere (a hard link made outside
  confinement), or when a save copy next to it (`state.json.tmp`) is such a link, since writing it would change that other file too; the message says to remove the link or put a copy in its place
  (#571). Such links inside a folder it may write are not looked for at each start.
- Team mode: a machine could show its own agents and folders to a member granted only a project on another machine, by naming
  that other machine in what it reported, and the hub then let that member's commands reach them. A member now sees an agent or
  folder only as part of the machine that reported it (audit finding F282).
- `agora node untrust` that fails partway (for example a full disk) now leaves the device trusted, so you can run it again;
  before, the device was removed but not remembered as revoked, and the hub could trust it again on its next reconnect.
  `agora hub devices forget` on a device that is not revoked no longer deletes what endorses it.
- A passkey added from another machine before the screen password was set now goes away when the password is set, also when it
  was added under the name (credential id) of a removed person's passkey. It used to take over that old passkey's place among the
  ones added at the hub's machine or with the password, so it stayed and kept signing in from elsewhere without the password
  (audit finding F211).
- Someone who can reach the hub's address can no longer stop passkey sign-in: asking for many passkey sign-ins without finishing
  them threw away everyone else's waiting one, so the owner's passkey sign-in failed and adding a passkey was refused. One address
  now keeps at most 4 waiting and only loses its own (audit finding F210).
- A connected machine can no longer speak for another one. Before, it could show another machine's running agents as done and
  give back their tasks, show that machine online or offline, change its numbers, list its own agents, folders and terminals on
  it, or hide one of its agents from every window. The hub now refuses such a message and closes the sender's connection.
  A history written before this check is read the same way: what a machine reports (that it started or left, an agent, a terminal, a folder, its
  numbers) counts for that machine only, and only the hub can hide an agent.
  A window that reconnects to a hub holding such an old record is given a fresh snapshot instead of the stored events, so it
  never applies one (and one that did before is corrected).

### Starting at login
- An agent that was in the middle of a task when its machine or Agora stopped now carries on by itself when it comes back: Agora tells it
  that its session was cut off, to check the state of what it was doing first, and to go on where it stopped. Only for an agent that was
  working, only when Agora brought it back by itself (not when you pressed Resume, and not for one that was waiting for you), once for each
  interruption, for Claude Code and Codex. `resume.continue = off` in the node's policy file turns it off.
### Console (`agora tui`)
- A paste that held pieces of the paste markers could end the paste early and type the rest as keys; it now always arrives as
  one paste.
- Dragging a selection after the window shrank so the terminal had no rows left closed the console; the drag is now ignored.
- A request for your answer that arrived while the console was waiting for something else (opening files, a review) was not
  announced; it is now.
- A debug build could stop with an arithmetic error while the inspector was hidden and an agent asked to start another.
- Esc pressed quickly before Enter, Ctrl+C, Tab or Backspace (or both arriving together over SSH) lost the second key; both
  keys now arrive.
- On a terminal that sends Latin-1 or Windows-1254 letters (`ç`, `ğ`), the keys typed after such a letter waited until more
  were typed; they now arrive at once.
### Agents working together
- A task's title, detail and summary are limited to the same size as a message (16 KiB). They used to take about a megabyte each,
  kept forever and sent to every agent that listed the tasks; an oversize text is now refused (`mesh.body_too_large`, audit
  finding F603).
- A file lock that ran out of time while another agent asked for a lock is now recorded as ended. It used to vanish without a
  trace: the history never showed it ending, and the shared board and the windows kept showing the path as held (audit finding F602).
- A task can no longer be handed to an agent of another project: it used to end up claimed by someone who could neither see
  nor finish it, stuck until its lease ran out. It is refused (`mesh.recipient_unknown`) and stays with its owner (audit finding F601).
- After the hub restarted, a file lock kept from before stayed held when the agent holding it ended or its machine restarted, so
  the other agents of a shared project could not take that path until the lock's time ran out (up to an hour). It is now freed then,
  like any other lock (audit finding F280).
- When the hub and a machine both restarted (an upgrade, say), the machine's new first agent could take over the tasks and locks
  its old first agent had held, because it got the same name: it could finish a task it never took, and others were told the task
  was taken. They now go back to the board (audit finding F281).

### Machines
- On Linux and macOS, a folder that failed while it was being read (a disk or network error) was shown as complete, or as empty; the
  machine now reports that it could not be read (audit finding F262).
- An agent started in a folder now always keeps that folder in the machine's record. When another agent ended or reported its
  session at the moment it started, the record lost the folder, and after a restart the agent could be neither resumed nor started
  again there (audit finding F271).
- A machine's control connection no longer keeps everything it receives: when a read ended in the middle of a message (the usual
  case), the part already handled stayed in memory, so a console watching a busy terminal, or the machine serving it, grew by every
  byte of output for as long as it stayed connected (4 MB streamed held 4 MB). It now holds at most one unfinished message, and
  reading got faster too (audit finding F240).
- A terminal resized to one column stopped its machine's screen for that terminal: a wide character (Chinese, Japanese,
  an emoji) crashed it, and narrowing a screen holding one never finished. A terminal's screen is now at least two columns.
- Asking for the changes of one file whose name contains `[`, `*` or `?` now returns that file only: the name was read as a pattern, so
  `pages/[id].tsx` also brought `pages/i.tsx`. Nothing outside the workspace folder was ever reachable this way (audit finding F402).
- The number of changed files a machine shows for a folder is now right when the folder holds new files: a new folder with three files
  counted as one, and as none if the repository's own settings said not to show untracked files (the repository is written by the
  agent). The count and the review screen's list now agree (audit finding F401).
- Windows: looking at changes (a diff, the changed files) no longer opens and closes a window for every `git` the machine runs,
  and no longer takes the focus. A structured agent (opencode, WrongStack, Antigravity) no longer keeps a window open for its
  whole life.
- A program can no longer make a terminal use unbounded memory with an endless title or other "operating system command". One that never
  ended was kept whole (16 MiB sent held 32 MiB), and a long title was copied thousands of times by a title-stack request. The
  parts past 1024 bytes are now left out; the sequence still ends where it ends (audit finding F704).
- On macOS a busy node could lose its control socket: a second start while the first one's queue was full took it for a dead
  leftover, deleted its socket file and bound its own. Each socket now has a lock file beside it (`<socket>.lock`, left in place,
  harmless) held for as long as it is served; a second start finds it taken and stops (audit finding F202).
- Accents and joined characters are no longer dropped from what a machine reads off a terminal: a name typed as `cafe` plus a
  combining accent, a variation selector or an emoji joiner lost its extra part in the detected text and in snapshot lines (audit
  finding F703). The terminal's own repaint still drops them.
- `agora doctor` now warns when the manifests folder holds an older description of an agent than the one built into the program.
  Such a copy (made for an older release) replaces the built-in one for good: on a real machine it kept every Claude Code agent from
  coming back after a restart. The warning names the file to remove; the shipped descriptions are built in, nothing needs copying.
- An agent that died in the middle of a screen update no longer leaves the machine's view of its terminal frozen. After a
  "synchronized update" started and never ended, everything the terminal printed afterwards was held back; it is now let go
  after 150 ms, at the next output (audit finding F702).
- Windows: a machine could stop updating its agents (memory, state) for good when a process's leftover parent id pointed back
  into the agent's own processes. Walking an agent's processes now visits each one once.
- `agora hub machines` (and `hub devices`, `hub audit`, `hub fingerprint`) on a machine that does not run the hub
  now says so and where to run it, instead of "unable to open database file".

### Backup and restore
- `agora hub restore` keeps the database it replaces as `hub.db.before-restore` so a wrong restore can be undone, but after the hub
  had crashed or been killed that copy could miss its newest events: they were still in the database's write-ahead log
  (`hub.db-wal`), which the restore deleted. The log now moves with the kept copy (`hub.db.before-restore-wal`; to undo the restore,
  move both back), so the copy holds everything the replaced database held (audit finding F232).

## 0.3.13

### Starting at login
- After a restart of the machine or of Agora, the agents that were running come back on their own and carry on in their own conversations. At most 8 start at once, the rest 5 seconds apart. The first time, Agora asks once (the default is yes); `agora --resume ask|auto` changes it. The node's own policy file always outranks the flag.

## 0.3.12

### Known issue (Windows)
- Microsoft Defender may flag `agora.exe` shortly after `agora service install`. It was seen on one machine with the 0.3.12 release
  file, whose checksum and signature `agora update` had checked (`Behavior:Win32/Execution.A!ml`, a guess from what the program does,
  not a known-malware match). Defender then quarantined the file, ended the supervisor and the node, and removed the `agora-node`
  login task, so the machine went offline and `agora` no longer ran. What you can do is in getting-started ("Windows Defender").

### Hub
- A machine whose certificate is revoked while it is connected (for example, another machine enrolled under its name) is shown
  offline at once. Its connection already ended, but every window kept showing it online until the hub restarted.
- `agora hub run --metrics` lets the hub's owner read its own numbers at `/api/metrics` (Prometheus format): events stored, how long
  each one held the hub, machines online, windows following, slow windows let go, approvals waiting and resyncs. Off unless asked for.

### Security
- macOS: a confined agent (`sandbox = worktree`) can no longer reach the node's own files and sockets: the whole node home is closed to it (trusted devices, policy, ledger, identity, logs, hub folder, manifests, adapter trust files, the node's control socket and the other agents' mesh sockets), except its own worktree and mesh socket; the home cannot be renamed away, and no socket can be bound there before the node's own. Before, it could connect to the control socket (Seatbelt checks unix sockets as network, not as files), and with a node home under `/tmp` it could read and write the node's data (#475). Its own mesh socket stays open. Its worktree is given back only while it is still a real folder: an agent that leaves a link in its place is not started again, and says why. A node home that cannot be found stops confined agents from starting instead of leaving the home open, and your own home folder is never taken for the node's. A confined agent that replaces a file or folder it may write with a link (to `~/.zshrc`, to your home) is not started again: before, its next start could write where the link pointed, also when another agent swapped the link in while it started (#545). The message says to check that link and remove it if you did not make it; a file you keep there as a link yourself (a dotfiles link) is refused too. A folder named in the policy through `/System/Volumes/Data/...` is now closed or opened as named; before, such a rule matched nothing.
### Machines (ADR-0073)
- A machine not seen for more than a day is shown as **old**: on the Machines page in its own folded section, and no longer offered
  for new agents. **Clean up…** forgets all old machines in one dialog, and **Forget…** forgets one offline machine. Forgotten
  machines leave every window, while their history and costs stay; one that connects again comes back. A box also refuses them if
  they connect again, for a lost or retired machine. `agora hub machines` lists machines as online, offline or old, and
  `agora hub machines forget NAME` or `forget --old` does the same from the hub's machine. Only the hub's owner can forget machines.

### Starting at login
- `agora service install` makes this machine's Agora start when you log in: for you only, with no administrator rights, and it
  says what it registers first. `agora service status` says whether it is set up and whether it runs now; `agora service remove`
  stops it and removes it. On Windows (a logon task) and on Linux with systemd (a user unit in `~/.config/systemd/user`, no root;
  to start it at boot without logging in, run `loginctl enable-linger` yourself, which Agora never does), and on macOS (a
  LaunchAgent in `~/Library/LaunchAgents`; macOS may say "Background Items Added" and lists it under Login Items, where switching it
  off is shown by `status` and only you can switch it on again). A login entry of the same name that Agora did not write is left
  exactly as it is, and `status` says it is not Agora's. The service gets only the full-path entries of your `PATH`.

### Getting started
- A hub or node started by `agora` that crashes is started again 30 seconds later, at most 5 times in 10 minutes; one that
  stops right after starting (a port taken, a wrong setting) is not retried and its log says why. `agora status` shows a restart
  in progress, the restarts of the last 10 minutes and a give-up. `agora down` and a killed supervisor never leave a hub or node
  running behind them. A hub or node started by an earlier version stays as it is until `agora down` and `agora`.
- Agents come back by themselves after a restart (ADR-0062): when this machine's Agora starts again, the agents that were running
  continue their own conversations in their folders, 8 at once and the next 8 a few seconds later (at most 16; any more wait for
  Resume in the window). The first run asks once ("Bring agents back by themselves after a restart? [Y/n]", Enter is yes); with a
  no, the window still offers to bring each one back. A machine set up with an earlier version is asked once at the next `agora` in
  a terminal and changes nothing until then. `agora --resume ask` or `--resume auto` changes it for one start, and with `--save`
  from the next start on. A `resume` line in the node's own policy file always wins. An agent that cannot continue its own
  conversation, or that was brought back by itself in the last 10 minutes, is never started again by itself. Run by hand,
  `agora node run --resume auto` does the same.

### Shared board
- A change to a shared project's board (create, claim, complete, lease, release, handoff) is answered as done only once the hub has
  stored it. If the hub cannot write it (a full or locked disk), the agent gets an error and the board stays as it was, so a claim an
  agent was told it has can no longer vanish when the hub restarts.
### Hub
- A window or terminal client that comes back after a long time away (more than 10 000 events or 8 MiB behind) gets a fresh snapshot
  instead of replaying everything it missed. Its return no longer holds up the hub for every machine and every other window while
  the backlog is read (100 000 events behind took about 155 ms of the hub's time; now well under a millisecond).
### Terminal client
- The terminal client's wheel scrolls an agent's tab back through what it showed, with how far back at the top; typing goes back to the bottom.
- Text dragged over in a tab scrolled back is the text shown there, earlier lines included, and that is what is copied (before, the
  highlight and the copy were taken from the live screen).

## 0.3.11

### Terminal client (ADR-0063)
- `agora tui` is drawn with ratatui: machines and their agents on the left, the agents you open as tabs with their live terminal in the middle (what you type goes to the agent; Ctrl-] or F12 comes back to the list; Alt+1…9 picks a tab), and the selected agent's details and the request it waits on on the right. The mouse works: click a row to select it and again to open it, click a tab, drag the dividers; `m` releases the mouse so the terminal can select text. A chat agent opens as a tab too: its conversation, and a line to type a request into (Enter sends it; `/mode` and `/model` switch, as before). Ctrl K opens the commands, N goes to the next agent that needs you, and the letters of the earlier console stay (y / n answer, s start, f folder, x stop, u / U resume, d remove). A request to start an agent can be allowed only once all of it was on screen, in the details or in the reader that y opens. Their questions (which agent to start, allow this machine, stop its helpers too, approve a device) open in a box over the console instead of clearing the screen. In a window of 80–140 columns the agent's terminal now gets the room: the details panel shows itself only when the terminal keeps at least 60 columns (i shows or hides it at any width), the footer shows whole keys with Ctrl K first, and Ctrl K also lists every letter's action (start, stop, allow…). Dragging over an agent's terminal selects text and copies it to the clipboard (OSC 52, over SSH too). Colours follow the terminal: 16 colours where `TERM` has no 256, the 256-colour palette without `COLORTERM=truecolor` (macOS Terminal), and "needs you" in an orange that reads on light and dark backgrounds. Inside a tab, Alt+K opens the commands, Alt+M takes or releases the mouse, and Alt+Y / Alt+N answer the request of the agent in front. r shows what the selected agent changed: its diff, coloured, scrolled with the arrows and Space. o browses its files: a folder's entries, Enter into a folder or a file, ⌫ up. Typing in a chat never answers a request (Alt+Y / Alt+N do, and the draft is kept); the diff, the files and the readers follow a resized window and say when a new request arrives; and `agora tui` ends when its terminal closes.
- A chat agent's tool calls read as words, as in the web window: "Command cargo test", "Read src/auth.rs", "Search TODO", instead of the raw `{"tool": …}` text.
### Machines
- A machine gathers an agent's usage reports for 5 seconds and sends one. A busy agent used to send one after every model call:
  on the maintainer's hub that was 96% of all events, and the hub reads all of them again each time it starts. Totals are unchanged,
  the window shows usage at most 5 seconds later, and the hub's start stays fast for years of use instead of months. When a
  machine's node is stopped or restarted, up to the last 5 seconds of usage are not counted.

### Machines
- `agora doctor` says who may make this machine act: which commands sent through the hub need a signature from one of your devices
  (and a note when none do, since whoever controls the hub could then send them), how many devices the machine trusts and how many
  of them may act in every project, whether agents may skip their permission questions, and any policy line the node did not
  understand.
- After the hub restarts a machine that has not come back is shown offline, with "last seen" from when the hub last heard
  from it. Before, a machine that was connected when the hub stopped abruptly (killed, power loss) stayed online until it
  redialled, or forever if it never did.

### Getting started
- `agora --version` prints the version.

### Terminals
- A terminal open in two windows at once (say a laptop and a bigger screen elsewhere) now fits both: it takes the size of the
  smaller window, the bigger one shows it at its top left with a thin line where it ends, and it grows back as soon as the smaller
  window closes it (ADR-0072). Before, the window that resized last won and the other one was cut off.

### Agents working together
- An agent asking who is in its project (`agents_list`) now sees the project's agents on your other connected machines too, not
  only the ones on its own machine, named the way it messages them (`<machine>/<agent>`). Agents of projects only another machine
  has are never shown. When the hub cannot be reached the list still answers with this machine's agents and says that others may
  be missing (`partial`).

### Reviewing changes and files
- Changes larger than 512 KiB say how many files were read and at least how many are not listed, in the review screen and in the
  file browser, so the "files changed" count never silently disagrees with the list.
- For an agent working in a folder inside a repository, every changed file in the review is named from that folder, so opening a
  changed file, its own diff or its unchanged lines works. Before, files git already tracked were named from the repository's
  top, and showing one of them alone found nothing.
- For an agent working in a folder inside a repository, the "files changed" count covers only that folder, like its list of
  changes. Before, it also counted files changed elsewhere in the repository.
- A very long change shown whole ("Show all") and switched to side by side no longer holds the page for seconds: only the rows in
  view are drawn.
- Files in a folder whose name contains " b/" keep their real path; lines that changed only between LF and CRLF are noted as such;
  finding in a file marks the right characters after letters such as `İ`.
- The file tree works from the keyboard as one Tab stop: arrows, Right and Left to open, enter, leave and close folders, Home and End.

## 0.3.10

### Machines
- On macOS a machine no longer keeps a CPU core busy while anything stays connected to it: each idle connection to the node (from the terminal client, an agent's bridge or the command line) spun at 100%. A connection accepted from the node's listener now waits for data as it should.

## 0.3.9

### Themes (ADR-0068, rung 2)
- The window can be restyled with themes: Dark, Light, High contrast, Large text, Slate and Sand are built in, and **Edit theme**
  (command palette, or This device → Appearance) opens the theme editor beside your agents. Customize a built-in theme to change
  its colours, fonts, text size, spacing and corners and see the whole window change as you edit; a change that would make text
  hard to read (below WCAG AA) is listed and not applied. Choose one theme for light and one for dark and follow the system to
  switch between them. Themes are kept in this browser, and export and import as a JSON file (`docs/ux/themes.md`, version 1;
  a file with an unknown or invalid token, or unreadable colours, is refused with the reasons).

### Devices
- The hub keeps a list of each person's devices (ADR-0061): a browser or the terminal client registers its key and name when it signs
  in, and `agora hub devices` lists them with the fingerprint people compare, the person, and when each was registered and last used.
  The list is only a list of candidates: a machine trusts none of them because the hub lists it. A device can ask another device of
  the same person to approve it, and the hub carries the signed approval (an endorsement) or removal to the machines, which verify it
  themselves; machines report which devices they trust, so the window can show it.
- Trusting your devices on a machine is one step (ADR-0061). `agora node enroll` now lists the devices registered on the hub, each as
  name · fingerprint · when it was registered, and asks on that machine's terminal "Trust these devices on this machine? [y/N]"
  (a script or any terminal that cannot answer is a no). `agora node trust --from-hub` asks the same on a machine that is already
  enrolled, and `--yes --fingerprint FP` (repeatable) trusts exactly the devices with those fingerprints without asking.
  `agora node untrust ID` stops trusting a device at once. `agora node trust ID KEY` works as before, and a newly trusted device
  is used without restarting the node.
- A machine accepts an approval of a new device (an endorsement) only from a device it already trusts, for that machine, signed and
  not expired: it lasts at most 90 days, is renewed each time the device is used there, and never outlasts the device that approved
  it. A removal signed by a trusted device takes effect at once and an older approval cannot bring the device back. Each one the
  machine applies or refuses is written to `<data>/device-trust.log`. The trusted-devices file keeps its format (owner-only, one
  device per line; lines add `since=`, and an approved device's line `expires=` and `via=`).
- What the machine shows before you say yes cannot be faked by the hub: names are shown without control, escape, bidi or hidden
  characters and cut at 40 characters, and each device's fingerprint (now 96 bits, `f947-3cb5-e304-81be-ecf2-64cd`) is computed on
  the machine and printed on its own line; `--fingerprint` takes the whole fingerprint. Only devices registered with their own
  signature are offered, only the hub owner's by default (other people's need `--include-others` and their fingerprints), and a
  device whose id the machine already trusts with another key needs `--replace`. Removing a device also removes the devices it
  approved; approvals are at most two deep and never outlast the approving device; a removal the hub sends again never undoes a
  newer approval or `agora node trust`; changes to the trusted-devices file wait for each other across processes.
- A device limited to some projects on a machine (`device.<id>.projects`) can approve only a device limited to the same projects,
  and can remove only itself or such devices. A removal signed right after an approval always wins, even if the approval was dated
  a few minutes ahead, and approvals or removals dated in the future are refused. A machine is offered only the devices of the
  people who may work on it. A machine's policy can narrow such a device's limit but never widen it, only the device that
  approved a device can renew that approval (keeping its limits), and approvals reach only the machines their person works on.
  Limiting or narrowing a device on a machine limits the devices it approved too, at once; the device that approved a device can
  renew it even after it ran out; another trusted device can take it over only if it is at least as wide as the device and the
  one that approved it, and only with an approval signed after it ran out
  (by the machine's clock). Approvals a device signed before it was removed stay refused, even if it is trusted again.
- The window registers this browser with the hub when it connects. "This device" shows its fingerprint, which machines trust it,
  "Ask another device to approve" for the ones that do not (the command to run on the machine stays as the fallback), and your
  other devices with their fingerprints, where they are trusted, and Remove. On a device the machines already trust, a card shows
  a device waiting for approval with its name, fingerprint and the machines it would be trusted on; Approve signs it with that
  device's key. The start window offers "Ask another device to approve" when a machine does not trust this browser and another of
  your devices could approve it there.
- The terminal client registers its key too, shows its fingerprint when a machine does not trust it, asks another device to
  approve it with `a`, and with `v` shows a device waiting for approval (name, fingerprint, machines) and approves it with `y`.
- `agora node untrust` says what happened in a sentence and no longer prints its raw log line; the record stays in
  `<data>/device-trust.log`. `agora doctor` says the node reads its policy file only when it starts and warns when the file changed
  after the node started. The window says an approval for a project this device may not answer for is refused for good instead of
  "Try again", and shows each device with the end of its id (`Chrome · Windows · 3f2a`) so two browsers of the same kind can be told apart.

### Starting agents
- When a machine does not trust your browser yet, the start window now shows the exact command to run on that machine, with a Copy button, instead of pointing to another page. The same folder spelled several ways on Windows (`D:\x`, `D:/x`, `\\?\D:\x`) is listed once.
- A device limited to some projects on a machine can now start, resume, inspect and browse folders inside its own projects there (folders the machine already knows for them, and folders inside those); elsewhere it is refused, as before, and the window now says the device is limited to other projects instead of "The folder could not be selected".

### Machines
- A machine that goes quiet without its connection ending (a laptop that slept, a stopped process, a Wi-Fi switch, a NAT that forgot the connection) is shown offline within about 25 seconds, with when it was last seen, in the machine list, its tooltip, the Machines page and the terminal client. When it is back it is online again by itself, and its agents are untouched: offline is not finished (ADR-0070). Nodes ping the hub every 10 s, drop a hub that stopped answering after 25 s, give up a connection attempt that hangs after 25 s and reconnect at once after the machine wakes from sleep. The window pings the hub every 15 s and reconnects when nothing comes back within 10 s. Older nodes and windows keep working with a new hub, and a new window with an older hub shows machines as before.
- After the hub restarts, machines and the open window are back within about a second and a half, so something that happens right after the restart (a new agent) shows up at once instead of up to 16 to 30 seconds later. Machines retry a hub that is away at most every 1.5 s for its first five minutes (then up to every 30 s), and start over after each good connection; a machine dialling a hub on the same machine gives each attempt half a second, so on Windows a refused attempt no longer takes two seconds; the window retries at most every 1.5 s (5 s after about five minutes) and no longer says "Connecting to your hub…" while it is connected and nothing new has happened.
- Connecting to a hub at `localhost` no longer waits about two seconds on Windows: nodes, the terminal client, the desktop app and the hub's notifications try `127.0.0.1` first for a loopback name and `::1` only after it.
### Getting started
- Plain `agora` now opens the browser window by default on a desktop. The terminal client is the default only when there is no screen (an SSH session, or Linux with no display); `--ui tui` and `--save` still choose it.
### On a phone (ADR-0067, rung 2)
- On a phone the window is one column: what needs you first, with Allow and Deny one tap away (signed by the phone's device key and
  checked on the machine, as everywhere), then each machine with its agents; tapping an agent opens its terminal or conversation
  with Back at the top and **Next** to the next thing that needs you. Held sideways it works the same. Tablets and desktops keep
  the full window.
- On a touch screen every terminal has a key bar: Esc, Tab, Ctrl (for the next key), the arrows and Paste, sending what a program
  expects (arrows follow the program's cursor mode; Ctrl+c is `0x03`). The touch keyboard stays open while you press them.
- Every control on a phone is at least 44 px; the window keeps out of the notch and the home indicator and stays above the touch
  keyboard. Installing it to the home screen gets PNG and maskable icons and an iOS icon.
- With the hub's `public-url` set, a notice about an agent that waits or finished links to that agent; an approval's link opens the
  agent that asks. See `docs/ux/phone.md`.

## 0.3.8

### Getting started
- Type `agora` and it works (ADR-0062, first rung). The first time it asks one question (start Agora here, just this machine, or join; joining from here comes later) and keeps the answer in `~/.agora/machine.toml`. Then it starts this machine's hub and node in the background when they are not running, connects the node to the hub by itself (no code to copy), and opens the terminal client signed in. `agora web` opens the browser signed in; `agora --ui web|tui|none` opens that for one run, and with `--save` makes it what plain `agora` opens. Closing or killing the window leaves the hub, the node and the agents running. `agora status` shows what runs and where its logs are (`~/.agora/logs`), `agora down` stops it. `agora --help` prints the usage. See `docs/getting-started.md`.

### Signing in
- A browser stays signed in: the session token is kept for 30 days (it was 12 hours and was forgotten when the tab closed) and every use extends it, so you are not asked for a code again each time you open the window. Signing out ends it at once.
- A screen password (ADR-0067): `agora password set|clear|status` on the hub's machine, or This device in the window. A sign-in from another machine then needs its code and the password; the browser on the hub's own machine is never asked, and a passkey replaces the password on its device. Wrong codes and passwords are limited per address and for the whole hub with a lockout that grows up to an hour (never more than a minute on the hub's own machine), and every attempt is in the Activity page with its address and browser. Setting or changing the password signs out every other window.
- **Lock** in the title bar signs the window out; agents keep running. This device can also sign the window out the same way after 5 to 60 minutes idle (off by default). Adding a passkey from another machine needs the screen password too, and setting or changing the password removes passkeys added from elsewhere without it. See `docs/ux/screen-password.md`.

### Layouts (ADR-0068, rung 1)
- The window's centre is a layout you arrange: several terminals and chats side by side. The Layout menu in the title bar gives one pane with tabs, two side by side, two stacked, 2 × 2, 3 × 2 and one large with three small, filled with the agents you watch; panes split right or down, resize by dragging their dividers (or with the arrow keys), drag onto each other (beside, or as a tab), swap and move from the pane menu, and maximize and restore. A pane can show an agent, follow what needs you next (each such pane shows a different waiting agent, oldest first) or follow the agent selected in the list, or show Needs you, Changes, Shared tasks, Messages or Spent. Layouts are saved by name, exported and imported as JSON (`docs/ux/layout.md`, version 1; one from a newer version is refused with a message), and kept across reloads; the tabs you had open become the first layout. Only panes on screen hold a terminal stream; on a phone the panes are tabs of one group.

### Agents
- Agents know who else is here. A new mesh tool, `workspace_status`, tells an agent how many agents work in its workspace and project, on which machines (other machines through the hub when the project is shared; marked partial when the hub cannot be asked), who is working, waiting for approval or idle, what each is doing in a few words (its claimed task, or the kind of its latest step, or its state; never its prompt or screen), how many files each has changed, who holds which paths and which tasks are open, with a one-line summary. `agents_list` rows carry the same facts. When an agent on the same machine starts or ends, the other agents of the project get a short `presence` note in their inbox (at most 10 a minute). Agents are told to check `workspace_status` when they start and before editing shared files.
- A machine now remembers its agents across its own restart (ADR-0060): kind, folder, project, the agent that started it, its own session id once it reports one, and whether it ended. The record stays on that machine, readable by its owner only, holds no prompts, terminal contents or secrets, and forgets an agent after 14 days. An agent id is never given twice, so an agent that was running when the machine stopped keeps its place in the window.
- After a machine restarts, the agents that were running on it are reported as interrupted and can be resumed under the same id, in the same folder and project, continuing their own conversation (`agent.resume`, signed by a trusted device like a start). Claude Code gets a session id chosen by the machine at start (`--session-id`), Codex's is read from its own session file when that cannot be confused with another one, structured agents report theirs. An agent without one can be started again in its folder. A resume is refused when the folder is gone or changed identity, and a helper comes back only while the agent that started it runs, without its old grants. A machine's owner can let agents of chosen kinds in chosen folders come back by themselves (`resume = auto`, `resume.kinds`, `resume.folders` in the node's policy file); the default is to ask.
- The window lists agents that stopped with their machine under that machine ("Stopped with the machine") with **Resume** (continue its conversation) or **Start again** (a new one in the same folder); the closed-agent page says what happened and offers the same. In the terminal client such an agent's row says so, `u` resumes it and `U` starts it again.
- An agent whose process kept running after its machine's node was killed is shown as still running from before the restart: it can be stopped, and only then resumed, so two processes never continue one conversation.
- Codex waiting for approval to run a tool of an MCP server ("Allow the agora-mesh MCP server to run tool …?", codex-cli 0.169.0) is shown as needing you, not as idle (manifest rule `mcp_tool_approval`, from a screen captured on macOS).
- A machine whose node runs inside a Claude Code session no longer passes that session's markers (`CLAUDECODE`, `CLAUDE_CODE_*`) to the Claude Code agents it starts, which made them save no transcript.
- A new machine offers every shipped agent (Claude Code, Codex, WrongStack, opencode, Antigravity) without copying any file: the `agora` program now carries the shipped agent descriptions built in. A file in the node's manifests folder with the same kind replaces the built-in one, a new kind adds one, and a file that cannot be read is named by `agora doctor` while the built-in kind stays. A Shell (your own shell: `$SHELL`, or `%ComSpec%` on Windows) is built in too, so `agora agent start shell` and the start window work on a fresh machine. `agora doctor` lists every agent with where it came from (built in or the folder) and the program it looks for, and says when this machine cannot find that program in its PATH.
- The start window and the terminal client say why an agent is greyed out: the machine cannot find its program in its PATH, so install it there or start the node from a terminal where it runs. The terminal client now lists those agents too instead of leaving them out.

### Trust
- The command that makes a machine trust your device says what to do when `agora` is not found on that machine (a downloaded release is not on PATH): run it in the folder of the agora program (`./agora`, or `.\agora.exe` on Windows). `agora node trust` no longer tells you to restart the node: the node picks the change up by itself.

### Launch options (ADR-0059)
- Agent manifests can declare launch options (`[[launch.option]]`, manifest engine 2), such as a flag that lets the agent act without asking. The shipped manifests declare the flag of the version it was checked on: Claude Code `--dangerously-skip-permissions` (2.1.323), Codex `--dangerously-bypass-approvals-and-sandbox` (0.167.1), WrongStack `--yolo` (1.6.0) and Antigravity's `agy acp --dangerously-skip-permissions` (1.5.6). The protocol carries the choice (`launch_options` on `AgentStart`, `AgentLaunch`, `AgentKind`, `AgentStarted` and the agent snapshot) and the error `agent.option_forbidden`; the node does not use them yet.
- Machines: the node starts an agent with the launch options its start chose, on the agent's command line (terminal agents) or on its ACP server command (structured agents), for the agent's whole life, restarts and resumes included. The owner decides per machine in the node's policy file with `skip_permissions = forbid | allow | confined_only` (default `allow`; any other value forbids; the hub cannot change it); a start the policy refuses is refused before anything starts (`agent.option_forbidden`), and `confined_only` needs the agent's confinement (`sandbox = worktree`). Through the hub only a signed `agent.launch` may carry options and its signature covers them (`directory-action-v3`), so the hub can neither add nor remove one; a routed `agent.start` with options is refused and a grant never covers one. Agents an agent starts (`agent_start`) never get an option. The hub keeps the options in the agent snapshot and audits every start with one that skips permissions; nodes offer the capability `agent.launch_options` and the hub sends options only to nodes that offer it.
- Windows: the start window lists the agent's launch options under "How it acts". "Ask before acting" is always the default and "Don't ask" is never preselected: choosing it asks "Let the agent act without asking?" first, with Keep asking as the main button, and the browser signs the choice with the start (with the ids you confirmed as a separate signed list, which the machine requires; ids that are not `[a-z0-9-]` are not offered). An agent started that way carries a "Does not ask" badge in the tree, on its tile and in its pane header for as long as it is listed. The terminal client asks the same two questions when it starts an agent (any key but `y` keeps asking) and shows "does not ask" on the agent's row, in the split view's tree and in its title.
- The node itself decides which launch options skip permissions: the ids the user confirmed are sent and signed as a separate list (length-prefixed, `directory-action-v3`), the node refuses an unconfirmed one (`agent.option_unconfirmed`) and any id outside `[a-z0-9-]{1,32}` (`agent.option_invalid`), so a hub that shows it to the window as harmless cannot get it signed unknowingly. A policy file line the node does not understand (a typo such as `skip_permission = forbid`), or an existing policy file it cannot read, forbids such options and is reported at start (`node.policy_not_understood`); quoted values (`"forbid"`) are read as unquoted ones. A manifest that declares a known skip flag (`--dangerously-*`, `--yolo*`) without `skips_permissions = true` does not load.

### Machines
- `agora agent start` in a folder whose project identity changed (after `agora project init`) says so and names `--accept-project-id-change`, instead of "The request was not valid (field: directory.identity_changed)".
- `agora node trust` no longer tells you to restart the node: the node reads its trusted devices again when the file changes.

### Window
- After a hub outage the window comes back within 5 s of the hub (it waited up to 30 s between attempts, and an attempt made while the hub was frozen or asleep could hang for a minute after it was back: an attempt that has not connected within 8 s is now given up and tried again), sooner when the browser is back online, the tab becomes visible or the window gets the focus, and the "Hub unreachable" banner has a "Retry now" button.

### Agents
- A `delivery_failed` notice for a message to another machine names the message that failed: its `reply_to` is the `message_id` that `send_message` answered with, so an agent with several messages in flight knows which one did not arrive. Nothing is resent.

## 0.3.7

### Agents
- When a structured agent fails or says nothing in a turn, the notice carries the lines of its stderr that name an ERROR, FATAL or WARN level or a failing HTTP status (opencode 2.x logs a failure only that way) when there are any, so an agent that also logs at INFO (opencode) no longer buries the reason under routine lines. A structured agent now has 30 s to initialize and 60 s to open a session (it was 10 s each; opencode 2.x needs up to 12 s, which ended the start as a bare `internal` error).

### Machines
- A machine whose node ran before it was enrolled now links to the hub. Before, the node sent the hub the events it had recorded under the name `local`, the hub dropped the connection without a word, and the node only logged "connection reset", forever. Now the node sets those events aside whenever it starts under another name than the one its log was recorded under (enrolled after running as `local`, enrolled again under a new name, or running un-enrolled again) (the old log is renamed to `events.<old name>.<time>.log` beside the new one, never deleted, and the node says so when it starts), and a hub that refuses events naming another machine closes the connection with the code `protocol.producer_mismatch`, which the node logs (`hub link: Refused("protocol.producer_mismatch")`).
### Modes and models
- A confirmation to let an agent act without asking stays with the agent it was opened for: switching to another agent closes it, and "Switch anyway" can no longer reach a different agent (two machines' `agent-1` included).
- A mode or model the agent did not report as current shows "Not reported" instead of preselecting the first one in the list.
- Asking the owner for a grant to switch an agent's model asks for that agent only, as for its mode (it asked for the whole machine); the terminal client asks for the same grant.

### Agents
- Agents started in structured mode (ACP agents through the bridge, and adapter agents) now get the mesh: the node passes each its own mesh server when its session starts, restarts or resumes, so they can message other agents, use the board and leases, appear in other agents' lists and start helpers (with your approval) like terminal agents. Before, they started with no MCP servers at all.

### Agents
- A structured (ACP) agent that is not confined keeps the user's temporary folder (on Windows it no longer drops temp files in the profile root); a confined one gets its own private one. A terminal resized to the size it already has is left alone, which stops a fresh Git `sh` on Windows from sometimes losing the first key typed.

### Agents
- Agents started in structured (ACP) mode now find their own configuration and login: the node passes on the variables that name the user's folders (`HOME`, `USERPROFILE`, `APPDATA`, `XDG_*`, language and terminal settings) and still passes no API key or token. Before, they ran with only `PATH`.

### Activity
- Each row on the Activity page names the session that did it (`session 6ee82d`), so two windows or devices of the same person can be told apart. The sign-in row has the same id, so you can see how that session signed in.

### ACP agents
- The ACP bridge no longer ends a failed turn as a silent success: a turn the agent answered with an error, stopped itself (for example a refusal), or ended without saying anything carries a reason code (`adapter.turn_failed`, `adapter.turn_stopped`, `adapter.turn_empty`) in its closing state and in a log line. Showing it in the conversation still needs a protocol addition.
- An ACP agent that exits is reported with the stage it was in, its exit code and a short tail of its error output with secrets removed (`adapter.agent_exited`). One that dies before it is initialized answers the node's `initialize` with that reason instead of just ending.
- The running cost an ACP agent reports (`usage_update`) becomes a usage report of how much it grew, with the agent's model; the bridge declares `usage`.
- ADR-0058, protocol and node: those reasons now reach the conversation as notices (a code and parameters, rendered by the clients in your language). An ACP agent that dies or refuses while starting makes `agent start` fail with that reason (`adapter.agent_exited` with the step, exit code and a short, secret-free tail of its errors; `adapter.agent_refused`) instead of "Something went wrong". The modes and models an agent offers are recorded, and a node switches between them on `agent.set_mode` / `agent.set_model` (only ids the agent offered; never sent to a node or agent that cannot). Usage reports carry how full the agent's context is and its own cost, which the cost view uses in place of an estimate.
- ADR-0058, windows: a chat agent's conversation shows those notices in your language (a failed or empty turn, the agent stopping with the end of its error output). Above the conversation, the agent's mode and model can be switched among what it offers, a mode in which it acts without asking needs a confirmation first and is never chosen for you, and the bar shows how full its context is and the cost it reported. The terminal client shows the notices and the mode, model and context, and switches with `/mode <name>` and `/model <name>` (a mode that does not ask needs the same line twice).
- A failed or empty ACP turn's notice carries what the agent wrote to its error output during that turn (an expired login, a provider's refusal); `opencode-acp` now asks opencode for those errors (`--print-logs --log-level ERROR`). Error output no longer shows your home folder's path even though the bridge runs without `HOME`: any `/Users/<name>`, `/home/<name>`, `/root` or `C:\Users\<name>` becomes `~`.

### Approvals
- An agent shown full size now shows what it waits on with Allow and Deny right there; before, it said "Needs you" and the answer could only be given from the window.

### Agents
- New `opencode-acp` and `antigravity-acp` kinds start opencode and Antigravity (`agy acp`) as structured (ACP) agents. Both were written from the programs' own `--help` and still need a run against the real programs.

### Machines
- `agora panel` on a machine that runs a node says where the hub's panel is and which certificate to trust, so the panel is reachable from every machine of the hub (ADR-0056). You still sign in with a code from `agora hub login`.

### Agents working together
- An agent connected to the mesh is now told what the mesh is for: who it can see (`agents_list`), how to message and ask others, share tasks and hand work over, and lease files before editing them. It is also told it cannot start other agents from there.

### Agents that start agents
- An agent can ask to start a helper agent for a piece of work (ADR-0057). Nothing starts until you approve the request, which shows the asking agent, the kind, the folder and the whole first prompt. You can allow a few more helpers of that kind in that folder while the agent runs, and revoke that permission at any time.
- The asking agent can wait for its helper and read the last lines of its screen. A helper works only in its parent's folder (or a worktree of it) unless you approve another folder.
- Limits: 3 running helpers per agent; by default a helper cannot start helpers of its own.
- On a machine that offers this, an agent's mesh instructions tell it about `agent_start` instead of saying it cannot start agents. A helper's first prompt is typed only once its screen is idle, never into a trust or permission question, and a prompt that would run a command in the agent itself (`!`, `/`, `#`) is refused. No "more like this" permission is offered for a shell.
- The web window and the terminal client show helpers under the agent that started them ("started by …"); the web window lists what an agent may still start without asking, with a Revoke button. In the terminal client, stopping an agent with helpers asks whether they stop too.

## 0.3.6

### Audit
- A command whose client disconnected before the answer still gets its outcome in the audit trail.

### Closed agents
- A closed agent is shown as finished the same way whatever its exit code; before, one stopped while the window was open (which leaves a non-zero code) showed the orange "Needs you" mark until the next reload. The summary states the exit code ("Ended with exit code 143") instead of calling it an error.

## 0.3.5

### Machines
- After a machine resynchronizes, its agents that still run keep the tasks and files they had taken on a shared board.

### Closed agents
- A closed agent is always shown as finished; before, one that ended while it was waiting kept a spinning orange mark and counted as waiting for you.
- The ✕ on a closed agent in the list and **Clear closed** now remove it for everyone when the hub can (ADR-0053). If the hub refuses (a permission, or the agent is running again) the reason is shown and nothing is hidden; only a hub that does not know the command hides it in this browser. What you cleared stays hidden only while the agent is closed.

### Starting agents
- The start window picks up a machine that comes online after it was opened, instead of leaving nothing selected and no folders to choose from.

## 0.3.4

### Terminal client
- In `agora tui`: **f** picks a folder on a machine (step into folders, Git projects marked) and starts an agent there; **d** removes a closed agent for everyone, and a refusal says why in words. Every folder action is signed with the terminal's own device key.
### Machines
- A machine that was offline too long, or every machine after the hub is restored from a backup, reconnects on its own and shows its current agents (ADR-0054); before, it never reached the hub again. The events from the lost window are recorded as missing, and the owner's Activity page lists it.
### Fixes
- A folder listing answers the first 500 folders by name, not the first 500 the file system returned, and never reads more than 50,000 names.
- An MCP connection that drops no longer leaves its agent's unanswered questions behind; they are cancelled with it.

## 0.3.3
### Machines
- A machine that was cut off from the hub for a long time sends what it saved much faster when the link comes back.


### Starting agents
- **Browse folders:** the start window can list a machine's folders (ADR-0053): click **Browse folders**, step into a folder or up one, see which are Git projects, and use the folder you are in. Only folder names are listed, protected folders never show, and each listing is signed by this device. A machine that has not been updated keeps the typed path.

### Closed agents
- **Remove for everyone:** a closed agent's summary can ask the hub to forget it (ADR-0053): it disappears from every window, the TUI and the desktop app. Its earlier events stay in the hub's record and its tokens and cost still count. An agent that still runs cannot be forgotten. "Remove from this list" still only hides it in this browser.
### The window
- Drag the dividers to resize the agent list and the details panel (or focus a divider and use the arrow keys; Shift for bigger steps). The widths are remembered in this browser.
### Safety
- A confined agent cannot be started in a folder that holds a secret folder (such as `~/.config`, which holds the `gh` and `gcloud` sign-ins).
- Review in a folder that is part of a larger checkout shows only that folder's changes.
- An answer to a request that comes after the request expired tells the agent "denied" instead of leaving it waiting.
- Removing a working copy whose commits are on no branch is refused instead of losing them, unless forced.

### Agents and machines
- Stopping an agent that runs through an adapter also ends the adapter's program; before, it kept running unseen.
- A resume that fails no longer leaves the stopped agent reachable by other agents.
- When the hub confirms events older than the ones a machine kept while it was offline, the machine keeps the rest instead of deleting them (or stopping its link).

### Terminals and adapters
- Opening a terminal that is already running shows its later output in the program's own colours, and paste and arrow keys work as the program expects.
- An adapter that stops reading its input no longer freezes its machine; the request to it times out.
- An ACP agent that prints a line that is not text no longer looks closed.

### Hub and agents' messages
- A machine that reconnects is no longer shown offline when its old connection ends late, and terminals opened through the old connection close so the window opens them again.
- A file request that fails keeps the files the agent already held; an answer waiting for an agent is kept until it reads it; giving back an older hold no longer frees a file taken again since.

## 0.3.2

### The window
- The tabs you opened, the one in front, one-or-side-by-side and the panels you hid are kept when you go to Full size, Machines or This device and back, and across a reload (in this browser).
- Agents that have closed no longer sit among the running ones. They wait in a **Closed** section (when they ended, newest first) until you clear them: one by one (✕) or **Clear closed**. Opening one shows what it left behind instead of a dead terminal: how it ended (exit code), when and for how long it ran, the folder and branch, the files it changed (with Review, History and Files), what it used. Clearing is this browser's; the hub keeps its record.

### Terminal client and desktop
- `agora tui` is a client of your hub: machines (with the agents' memory) and their agents on the left, the selected agent's live terminal on the right in its own colours (16, 256 and 24-bit, bold, italic, underline, wide characters, box drawing), a status line, and answers to approval requests.
- A terminal you open keeps its colours on the first screen and the node tells its size. The desktop app's title follows the hub's page, and CI builds an unsigned Windows installer for testing.
### Fixes
- Listing a folder or watching files cannot be pointed outside a worktree by swapping a folder for a link while it runs.
- Windows shows a folder once in the start window. A node that cannot reach its hub writes why in its log.

## 0.3.1

### The window
- **Your hub and machines** (status bar, or "Machines" in the command palette): the hub in the middle and every machine around it with live links: online or not, system, the version it runs, agents and terminals, memory, cost, when it was last heard, and its agents as chips that open them.
- Terminal text size buttons (A−, A+), remembered in this browser. Programs' colours that would be unreadable on the pane are lifted to a readable contrast.
- An agent waiting for your OK shows Allow and Deny right above its terminal, as well as in Details. A machine's row shows the memory its agents use (from the machine, every 30 s at most when it changes a lot). "Needs you" counts an agent once.
- Choose the colour scheme in the title bar: follow the system, dark or light. It is remembered in this browser, and terminals repaint at once. Terminal colours are readable in both schemes.
- Machines, This device and Audit share the window's title bar. Alt+1…9 picks a tab, Ctrl/⌘+B hides the agent list. A long "shared folder" label no longer pushes an agent's name out of the list.
- The window is laid out like an editor: the agents as a tree on the left (machine, folder, agent), the terminals you watch as tabs in the middle (or side by side), details in tabs on the right, a status bar at the bottom. Search and commands are one click or Ctrl+K from the title bar.
- Starting an agent is one window: pick the machine, then a known folder in one click (or type a path), then the agent; the resolved folder is shown before anything starts.

### Starting agents
- A start that fails after creating a separate working copy cleans up that copy and its unchanged branch. Branches with new commits or another working copy stay available; starts in existing folders preserve those folders.

## 0.3.0

### Agent state
- Claude Code and Codex folder-trust prompts are recognized at 24x20 as well as 120x40. Short Codex terminals may still hide the dialog's options; enlarge the terminal to see them.
### Interface language
- Choose Türkçe, English or your browser's language on sign-in, Home or a focused agent. The choice is remembered in this browser; switching keeps terminals and unfinished forms open.
### Shared board
- When a project starts being shared by a second machine, the tasks and file leases its first machine kept locally move to the shared board: no file has two holders, and each moved task's owner is told its new id (ADR-0039 amendment B).
- After a hub restart, incoming local work preserves the shared board's saved tasks, dependencies and live file leases.

### Selected-folder fixes
- Machines sharing a host name stay distinct, shared-project counts use enrollment IDs, and agent panes expose their real copyable routing addresses.
- An isolated copy preserves a selected untracked/ignored subdirectory and refuses restored symlinks that could select another folder. Workspace diffs stay inside the selected directory.
- Nested integration files stay out of Git status/staging; resumed/restarted agents become visible as running again with their current state and session.
- Registered project names win over same-named local folders. Filtered panes stay hidden when closed, and a disappearing project filter clears itself. Turkish help lists the complete identity workflow.

### Working folders
- Start agents in a chosen machine/project/folder; Git and separate working copies are optional. The CLI defaults to its current folder (`--cwd` to choose another, `--worktree` for isolation).
- Several agents can share a folder with separate sessions and integration files; shared changes appear once.
- Explicitly create `.agent-project.json` (`agora project init --cwd PATH`) and carry it across machines to group project copies. Source files are not synchronized.
- New directory launch needs an unrestricted owner device trusted on the node. Older clients keep their existing worktree launch behavior; fixed-file MCP manifests need explicit worktree mode.

### Machines
- Matching project folders selected on machines that are already online use one board for new tasks and file leases.
- A hub, a Linux node, a macOS node and a Windows node ran together on one network: terminals of all three in one window, and agent-to-agent messages in every direction (`docs/backlog/lan-test-findings.md`).
- The desktop app checks the hub against the certificate you gave it before remembering it, says why it cannot connect, and reaches a hub by its IP address; a bundled macOS app can now reach a hub on the local network. `agora tui` reaches a hub by IP too.
- A project is found by its id before its name, and a name two projects share is refused.

### Shared project boards
- Distinguish same-named projects by their full identity and expandable machine/folder details. Leases from selected-folder sessions appear on their project's board.

### Confining agents
- macOS: a confined agent can read the folders it was given (it could not read its own worktree before).
- macOS and Windows: a confined agent gets a temp folder of its own (`TMPDIR`, `TEMP`, `TMP`). `sandbox.read` and `sandbox.write` accept `~/`.
- A confined launch in a filesystem root, the home folder, a secret folder (`.ssh`, `.aws`, ...) or the node's own folder is refused.
- Recipes for the folders real tools need (git config, cargo, npm, compilers): `docs/security/sandbox-recipes.md`.
- Windows confinement is written (ADR-0050) and tested on real Windows, but switched off: a real-machine check showed the first design lets a folder with a broad group permission through, and a replacement design is being measured.
- Codex's "trust this folder" screen is now shown as needing you.
- macOS: `sandbox = worktree-offline` works: no internet or DNS, but localhost and the agent's own mesh socket stay reachable. Linux and Windows still refuse that level.
- Known gap: a confined agent can still connect to unix sockets it can name (a tmux server, the SSH agent); see `docs/security/threat-model.md`.
- The shared task board no longer vanishes when one of two machines drops: while it holds unfinished work the other machine keeps using it, and a machine that restarts does not inherit its dead agents' claims.
- A refused lease says when the holder's lease ends.
- A manifest added while the node runs is listed and can be started without restarting the node.

## 0.2.1

### Security fix
- A team member could add a passkey and then sign in with it as the owner. Passkeys now belong to the person who added them. If you use team mode with 0.2.0, update, and review `agora hub audit export` for `sign_in` rows with `passkey` from people you did not expect. A hub with no team members was not affected.

## 0.2.0

### Teams
- A hub can have several people. `agora hub user add NAME --role owner|member|viewer` gives each a sign-in code and a role; a viewer can only
  read, a member works in the projects they were given (`agora hub user grant ID NODE/PROJECT`), the owner sees everything.
- A member never receives another project's snapshot, events or terminals, and the hub refuses their commands about anything else.
- A machine can limit what a person's device may sign (`device.<id>.projects = a, b` in its `policy` file); the hub cannot change it.
- An append-only audit trail of every routed command, sign-in and change to the team: read it in the app (Activity) or with
  `agora hub audit export`. The owner sees it; nobody can edit or delete a row.
- Upgrading a hub keeps its data: the database is migrated in place (tested from the 0.1.0 schema).

### Safer agents
- Agents can be confined (`sandbox = worktree` in a machine's `policy`): they write only in their worktree, its git folders and a temp
  folder, and read only the system, their program and what you list. Linux (Landlock) and macOS (Seatbelt); a machine that cannot
  confine refuses to start the agent rather than run it unconfined. `agora doctor` says whether a machine can.
- Agent packages can ask for extra folders; the machine's owner decides per kind (`sandbox.trust_manifest`).

### More places to use it
- Windows machines run agents in real terminals (ConPTY) with a process view.
- The web app installs to a phone's home screen, and a notification for a waiting approval links straight to it.
- A terminal client (`agora tui`): machines, agents, terminals, conversations, approvals, starting and stopping.
- A desktop app (Tauri shell, `apps/desktop`): it trusts only the hub's own CA, which you confirm once by its fingerprint
  (`agora hub fingerprint`). Built in CI; unsigned until it has signing accounts.
- The web layout mirrors for right-to-left languages (no right-to-left translation ships yet).

### Adapters and updates
- `agora adapter install|update|list|remove`: signed adapter packages from a registry, checked against a root key you pin.
- `agora update`: replaces the program from a signed release. It does not yet hand running agents to the new process.

### Fixes and tests
- Real-browser end-to-end check (sign-in, terminal, chat agent, approval) and visual regression baselines for the shared components.

### Known limits
- Windows agent confinement is not available (proposed in ADR-0050); a Windows machine with a sandbox policy refuses to start agents.
- `worktree-offline` (no network) is always refused: network rules are not built.
- Per-person limits on a machine bind what is signed; commands the owner leaves unsigned rely on the hub's checks.

## 0.1.0
First public release: nodes, hub, web app, mesh, approvals signed by the person, usage and cost, SSH install, backup and restore.

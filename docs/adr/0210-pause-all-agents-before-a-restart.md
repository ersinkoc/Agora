# 0210. A person pauses all agents before a restart, and they go on afterwards
Status: Accepted 2026-12-24 (the maintainer, in agent-305's window); built after the other records accepted that day
Date: 2026-12-23

Proposed by ersins-macbook-air/agent-36 for card t-13855, from the maintainer's request and their four answers of 2026-12-23. It adds
messages to the schema, so it needs their explicit OK (AGENTS.md). Nothing of it is built before that.

**The maintainer's four answers.**

1. "Go on by themselves after a restart" is a setting of the machine, **off** by default, and can be changed for one pause. Otherwise
   the agents wait, shown as Paused, for **Resume all** or for a Resume one by one.
2. The scope is all agents of one machine, a project's agents on one machine, or a project's agents on all its machines.
3. When the time is over and an agent still works, the person is asked: wait longer, or stop anyway. Nothing is stopped by itself.
4. The person restarts the machine. Agora does not.

## Context

What happens today, read in the code of `main` on 2026-12-23 (`5af0d40f2`) and then measured with 20 test agents on one machine (t-13857,
blackview, nine runs with everything ended at once):

| The person does | What becomes of the agents |
| --- | --- |
| restarts the machine | They are *interrupted* (ADR-0060). With `resume = auto` the node brings back at most 16 (`AUTO_RESUME_TOTAL`), 8 at a time, none it brought back in the last 10 minutes. The rest wait for Resume. No agent is told before. |
| stops each agent first | Each is *ended* with `end = request`. Nothing automatic brings it back; a person may, one at a time (ADR-0060 Amendment C). |
| `agora down --agents` | The node and the keeper end, and the agents with them. |

What the measurement showed beyond the table:

- With `resume = ask` none of the 19 interrupted agents came back by itself; each needed its own Resume. With `auto` the 15 that had a
  conversation came back in it, 8 and then 7 five seconds later. After a second restart within 10 minutes all 15 waited for a person.
- **Lost without a word, after a restart and after a stop by hand:** an agent's unread messages, also when it comes back in the same conversation (the node's
  start deletes the inbox of a run nobody took up; the sender is not told; follow-ups, t-13642), and the cards and claims of a project on
  one machine (F518958, ADR-0125 Amendment D). Locks go back, as the mesh's rules say.
- A terminal agent that was working gets its "carry on" sentence under `auto`, never at a person's Resume. **A chat agent that was in a
  turn comes back idle, with nothing said**, since no chat kind sends the sentence.
- After an interruption a chat agent's open question goes on standing in its saved conversation until a Resume (under `ask`); a stop by
  hand withdraws it at once.

Not measured there: a helper with its parent, prompts waiting in the queue, a project on several machines, another boot id, a power cut.

An agent whose run ended *by itself* is treated better: its inbox is kept for 7 days and its tasks go on with its next run
(ADR-0167 Amendment B, `carried_since` in the hub). A pause needs what that case has, with a person's stop as the reason.

## Decision

### 1. What a pause is

A **pause** is one request of a person to one machine. It has an id, a scope (all agents of the machine, or those of one project), a
message to the agents, a time, and what happens after a restart. The machine's node runs it and keeps it in its own ledger. It needs the
hub only to be asked and to show the state.

- **A project on several machines** is one request per machine, each signed for that machine. The window shows them together. A machine
  that is offline or too old is named as "not paused" and never counted as paused.
- **Project scope** is the agents of that project on that machine, and the helpers they started there, whatever project those are in. A
  helper on another machine goes on; the preview names it.
- One pause at a time in a scope: a second one that overlaps is refused (`agent.pause_open`).

### 2. The steps

| Step | What happens | What the person sees |
| --- | --- | --- |
| Preview | Nothing changes. The node lists the scope. | Who will pause; who has no conversation to continue and can only start again; which plain terminals close and do not come back; the running jobs that end; whether Agora starts by itself on this machine after a restart |
| Tell | The node puts the message in each agent's inbox and holds new work off (section 3). | Per agent: **Wrapping up**, **Ready**, **Needs you** |
| Wait | Up to the time the person chose; 5 minutes is proposed. | The time left, **Stop now**, **Cancel** |
| Ask | The time is over and an agent is not ready. The node waits. | "2 agents still work": **Wait 5 more minutes**, **Stop them anyway**, **Cancel** |
| Stop | When all are ready, or on the person's word. Helpers first, then the agents that started them. | Per agent: **Paused** |
| Paused | Every process of the scope has ended and the ledger is on disk. | "You can restart this machine now." |
| Go on | After the restart, by the setting or by **Resume all**. | Per agent: back, or why not |

- **Ready** means: the agent's turn has ended or it waits for mail (next point), no prompt waits in its queue, no question of it is open,
  and its helpers in the scope are ready too. It must hold for 10 seconds. An agent that starts working again is no longer ready.
- **An agent that waits for mail** (`inbox_wait`) is in a turn for hours and is never idle. The pause message ends that wait, as any mail
  does. Once the agent has read it and waits again, with nothing else open, it is ready, and the stop ends the turn it waits in. The node
  knows this from its own mesh server, never from the screen.
- **Jobs** (ADR-0197) do not count for ready, or a dev server or a watcher would hold the machine for ever. A job that the agent's own turn
  waits for holds it, through that turn. The preview and the rows name the jobs that will end. They are not started again after the
  restart in this version.
- **Nobody is stopped before everybody is ready** (question 3). An agent that finished early may still be needed by one that has not.
- **If nobody answers** the question at the end of the time, the machine goes on waiting and Needs you shows it. After one more hour the
  pause is cancelled, so new work is not held off for ever. No agent is stopped by that.
- **Cancel** ends the pause at any time before the stop. The agents run on and get one more item: the pause was cancelled.
- **A node that starts again before the stop** has no open pause any more. Kept agents run on; the window says the pause did not happen.

### 3. Telling the agents

- **The words are the person's.** The window and the CLI fill in a text from `locales/` that the person can change: "This machine will be
  restarted. Save your work, write down where you stand, and start nothing new." The node adds no text of its own.
- **There is no second delivery path** (ADR-0192). The node files it as it files a message to everyone: provenance the person's, one item
  per agent. It is information for the agent, not authority.
- **Who is woken for it.** An agent that works reads it as it reads any mail, at the latest when its turn ends. An idle agent is not
  woken: its turn is over and its conversation is saved, so waking it only costs its plan. It counts as ready (question 1).
- **Nothing is typed into a terminal that shows a question.** Such an agent is **Needs you** until the person answers it or stops it.
- **While the pause is open, no new work starts in the scope.** A start, a helper, a leader's give, a dispatch, a pickup, a flow's step
  and a wake for mail are refused or left waiting with `agent.pausing`. A person who starts an agent gets the same answer and may cancel
  the pause. An agent that was starting already joins the scope.
- **The agents of the scope may still write to each other** while they wrap up, and hand tasks and locks over. Such mail ends a wait and
  reaches an agent that works, but it wakes no idle one. What is unread at the stop is kept (section 7).
- An unread pause message is taken out of the inbox at the stop, so nobody reads "save your work" after the restart.

### 4. What is written, and in which order

1. For each agent the node first writes the mark to the ledger and flushes it to disk. Only then does it end the process. If the write
   fails, that agent is not stopped, and the window says so. A machine with a full disk therefore never loses who was paused. A chat
   agent's session is closed properly before its program ends, as a stop does today, so its last turn is on disk.
2. The entry is written as a stop on request (`ended`, `end = request`) with four new fields: the pause's id, what happens after a
   restart, whether it was in the middle of something when it was told or stopped, and the machine's boot id. An agent that only waited
   for mail was not in the middle of something.
3. **An older node that reads the file** knows only the stop. It brings nobody back by itself, and a person can still resume each. That is
   the safe side. A new word for `end` would be worse: an older node reads an unknown word as empty and refuses even a person.
4. A paused entry is not dropped by age (14 days) or by count (512) until the person resumes, starts again or removes the agent.

### 5. Who may bring a paused agent back

- **Only a person, or the setting that person turned on.** Not mail (ADR-0167), not a give, not `resume = auto` or `--resume auto`, and not
  a start of the node alone. ADR-0060 Amendment C stays true: a stop is a no to anything automatic. A pause is a stop whose person said in
  advance, with their signature, when it ends.
- **"The machine restarted"** means that the boot id differs from the one in the entry:
  - Linux: `/proc/sys/kernel/random/boot_id`, which the ledger reads already.
  - macOS: `kern.bootsessionuuid`. It is there on the one Mac looked at (Darwin 27.2); the older releases Agora supports are to
    be checked. `kern.boottime` moves with the clock and is not used.
  - Windows: the counter of successful boots, the number `BootId` under `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory
    Management\PrefetchParameters`. It is readable without elevation, and Microsoft names it in
    [a hardware guide](https://learn.microsoft.com/en-us/windows-hardware/design/device-experiences/oem-hvci-enablement). On one Windows
    11 machine it agreed with the system log for two boots. **Another number means that the machine restarted; the same, a smaller, a
    missing or a malformed one means "not known".** Expected and still to be tested (build step 1): a Restart counts one more; sleep and
    hibernation do not; for a shutdown with Fast Startup, which is often on, nothing is documented. The boot time worked out from the
    uptime moves with the clock and is not used.
  - **The accepted worst case** is a boot id that looks the same after a restart, for example on Windows after a shutdown with Fast
    Startup, or one that cannot be read. Then the agents stay Paused and wait for the person, as they do with the setting off.
- **A node restart, an update, or a keeper restart while agents are paused** changes nothing. They stay paused.
- **No restart after all:** Resume all and Resume work at any time, on the same boot too.
- **The setting is kept by the node**, not by the hub. "Do this after every pause on this machine" in the dialog saves it, inside the
  signed request. A line `resume.after_pause = off` in the machine's policy file forbids it whatever a window asks.

### 6. Going on

- **All paused agents come back**, in groups of 8 with 5 seconds between groups (`AUTO_RESUME_MAX`, `AUTO_RESUME_GAP`).
  `AUTO_RESUME_TOTAL` and the cooldown do not apply, because the person asked for exactly these agents.
- **Each is tried once by itself.** The try is written before the start. If the machine fails in the middle, an agent that was tried
  follows today's rules, with the cooldown. So a pause cannot make a restart loop.
- **Order:** an agent before its helpers, as today (by id). A helper whose parent did not come back stays paused with that reason.
- **Everything a person's resume checks is checked:** the folder and its project (ADR-0052; ADR-0209 if accepted), the policy, the
  confinement, the account. The launch mode comes back as ADR-0060 Amendment B says; the machine's policy wins. Grants are not restored.
- **Resumed on the same boot or by hand** uses the same path, so no agent can be brought back twice.
- **"Check where you stopped, then carry on"** (Amendment A, the kind's own sentence from its manifest, off with
  `resume.continue = off`) goes once to an agent that was in the middle of something (section 4), on Resume all and on going on by
  itself. One that was asking a question does not get it, and neither does a single Resume, where the person is there. An agent that
  finished everything in the wrap-up gets it too; the sentence asks it to check first.
- **A chat agent gets it too.** ADR-0060 Amendment A already says how: the kind's sentence as a `session/prompt` right after its
  conversation is loaded. No kind does so today. It is built with this step, for each chat kind whose manifest has the sentence; the
  conversation shows it as sent by Agora, not by the person. A kind without the sentence comes back idle, and its row says that it was in
  the middle of something and waits for a message.
- **An agent with no conversation to continue** is not part of Resume all. It keeps its row with **Start again**.
- **A question still open** when the person stops all the same is withdrawn with the stop, as at a stop by hand, so nobody can answer a question
  whose agent is gone.
- **An agent that does not come back** stays Paused and shows the reason: the code of the refusal, in the words ADR-0205 proposes.
  Resume all tries only those that are still paused.

### 7. Tasks, locks and mail

- **Tasks stay claimed** by the paused agent and go on with its next run. The hub treats it as it treats an agent that mail may resume
  (`carried_since`). The card says "Paused". A person can give the task back as today. A flow whose step a paused agent holds stands
  still; it does not hand the step to another.
- **Locks are kept for 2 hours** after the stop, then they go back (question 2). The node cannot renew them while it is down, so the hub
  keeps the end time. The files are half done, so another agent should not take them during a restart; a machine that stays off must not
  block the others for a day.
- **Mail is kept** for the agent, up to the inbox's usual size and for 7 days, as for an ended agent today (`DORMANT_KEEP_MS`). The sender
  is told once that the agent is paused. This also answers, for a pause, the question in t-13642 of who may read it: only the next run
  that this node itself starts from the same ledger entry. After 7 days mail and tasks go back; the agent stays Paused.
- **Prompts that wait in an agent's queue** (ADR-0090) are sent before the agent counts as ready. On "Stop
  them anyway" what is still waiting is shown as not sent in the conversation, as a stop does today, and the window names the count first.

### 8. Who may ask

| Who | May |
| --- | --- |
| The owner, on a device the machine trusts | pause and resume; the machine's scope needs a device that is not limited to projects |
| A member, or a device limited to projects | a project they may act in, on machines that trust their device |
| `agora agent …` on the machine itself (owner-only socket) | everything on that machine |
| An agent, a leader, a viewer, the hub | nothing; a leader can ask the person |

- **The pause and Resume all are signed**, as a resume is, because they start processes later (ADR-0020). The signature covers the
  machine, the scope, the hashes of both texts, the time, what happens after a restart, an end at most 5 minutes ahead and a single-use nonce.
- **Waiting longer, stopping now and cancelling are not signed**: a stop needs no signature today either, and none of the three can start
  a process. A hub that misbehaves can stop agents early, which it can do today with `AgentStop`. It cannot turn "wait for me" into "go
  on". Each is in the activity log with the person.
- Threat model: a new row for this, with the residual risk that a stolen trusted device can pause a machine until it is revoked.

### 9. What each version shows

| Too old | What happens |
| --- | --- |
| Node | Without the capability `agents.pause.v1` the machine cannot be asked. The window says it must be updated first and does not fall back to stopping agents one by one. |
| Hub | Offers no pause. `agora agent pause` on the machine itself still works; tasks and locks go back as after a stop today. |
| Window | Shows the agents as stopped, with Resume, since the entry is a stop a person may take back (`restartable`, `resumable`). |

### 10. Where it is

- **Machine page:** "Pause all agents…" next to Restart, then a panel with the live rows. While paused: "12 agents are paused", **Resume
  all**, and the setting. **Project page:** the same with a choice of machines. **Phone:** the same panel, one column; **Stop them anyway**
  asks once more.
- **The window may lose the machine it is served from.** When the hub's own machine is in the scope, the dialog says so: after the restart
  the window comes back when that machine does.
- **CLI:** `agora agent pause --all | --project ID [--minutes N] [--after-restart go-on|wait] [--yes]` and `agora agent resume --paused`. It
  is `agent`, the group that exists, not a new `agents`. The TUI shows the state and Resume; its own dialog can follow.
  As built: the command follows the pause and asks when the time is over; `--yes` answers only the first question. `agora agent pause
  --cancel PAUSE_ID` cancels, since a machine may have no window at hand.
  The TUI says "paused" on the agent's row and in its details; `u` resumes one agent and `U` starts it again. It has no Resume all.
- **Words** (en / tr), in `locales/`:

| English | Turkish |
| --- | --- |
| Pause all agents… | Tüm ajanları duraklat… |
| Wrapping up / Ready / Needs you / Paused | Toparlıyor / Hazır / Sizi bekliyor / Duraklatıldı |
| Wait 5 more minutes / Stop them anyway | 5 dakika daha bekle / Yine de durdur |
| You can restart this machine now. | Bu makineyi şimdi yeniden başlatabilirsiniz. |
| Resume all | Tümünü sürdür |
| Go on by themselves after a restart | Yeniden başlatmadan sonra kendiliğinden devam etsinler |

## Schema (append-only)

Free on `main` on 2026-12-23, and not asked for by another proposal: ADR-0206 asks for request 239 and answer 115, ADR-0205 for
`AgentSnapshot` 72 and 73, ADR-0190 Amendment E for one more there (74 is left for it), and the follow-up of ADR-0083 for `NodeSnapshot` 37.

| Item | Fields |
| --- | --- |
| `CommandRequest.agents_pause_preview = 240` | `project_id` (empty: the machine) |
| `CommandRequest.agents_pause = 241` | `pause_id` (chosen by the asker, so a repeated request is one pause), `project_id`, `message` and `off_message` (1 to 4096 bytes each), `wait_ms`, `after_restart` (default, wait, go on), `save_setting`, `authorization` |
| `CommandRequest.agents_pause_change = 242` | `pause_id`, `change` (wait longer, stop now, cancel), `wait_ms` |
| `CommandRequest.agents_resume = 243` | `pause_id` (empty: every paused agent of `project_id`, or of the machine), `project_id`, `authorization` |
| `CommandOk.agents_pause_preview = 116` | the rows, `starts_by_itself`, the machine's setting, `go_on_refused` |
| `CommandOk.agents_pause = 117` | the state below; the answer to 241, 242 and 243 |
| `Event.agents_pause_changed = 149` | `pause_id`, `project_id`, `phase`, `ends_at_ms`, `after_restart`, `person_id`, one row per agent (`agent_id`, `state`, `code`), at most 512, `person_name` (the hub fills it; see below) |
| `AgentExited.paused = 5`, `.pause_id = 6` | says the stop was a pause |
| `AgentSnapshot.paused_at_ms = 75`, `.pause_id = 76`, `.pause_code = 77` | cleared by the next `AgentStarted` |
| `NodeSnapshot.agents_pause = 38` | `repeated`, at most 8: the machine's open pauses and the finished ones whose agents still wait, for a window that opens later; filtered to the projects its person may see |
| Capability `agents.pause.v1` | node and hub |
| Error codes | `agent.pausing`, `agent.pause_open`, `agent.pause_gone` |

`authorization` is the existing `DirectoryAuthorization` (device, nonce, end time, signature), signed under the new names
`agora-agents-pause-v1` and `agora-agents-resume-v1`, so a signature for one agent's resume can never stand for these. If another change
takes a number first, the next free one is used.

**`AgentsPauseChanged.person_name = 8`** (2026-12-25; the maintainer's yes, passed on by agent-305): the display name of `person_id`, so the
window can say who asked for a pause. A machine knows only the device that signed and never names a person: the hub drops what a machine
sends there before it stores the event, and fills the name from its own list of people each time it hands a pause to an owner's window, so
a changed name is right at once and nothing about it is kept. A person limited to projects gets neither the id nor the name. An older hub
sends no name, and the window then says nothing of who asked.

## Build order

1. **Boot id** in `agora-platform` for the three systems, with a real reboot, a shutdown and power-on, and a sleep on each. Windows with
   Fast Startup on and off. If Windows has no dependable answer, going on by themselves is not offered there; the rest is.
2. **Ledger**: the four fields, the write before the stop, no dropping by age or count. An older node's reading as a test.
3. **Schema** with golden fixtures.
4. **Node**: preview, tell, hold off, ready, ask, stop, resume. CLI. From here a machine can be used without a window.
5. **Hub**: routing and rights, tasks and locks of a paused agent, mail, the snapshot.
6. **Window**: machine, project, phone; both themes; rows in `scripts/reachable.json`.
7. **Manual, threat model, a rehearsal** with a real reboot on Linux, macOS and Windows.

## Tests

With `agora-fake-agent`, never real accounts:

- 20 agents paused and all 20 back; each tried once, also when the node is killed between two groups.
- An agent that waits for mail: ready after it read the message and waits again; no "carry on" for it later. A job that never ends does not
  hold the pause.
- The time over with one still working: asked, not stopped. No answer: cancelled after the hour, not stopped.
- Mail, a give, `--resume auto`, a node restart and an update on the same boot: nobody comes back. A changed boot id with the setting on:
  they do. An unreadable one: they do not.
- An agent at a permission question: nothing typed. A helper started during the wait: refused. Helpers stop first and come back last.
- A full disk at the stop: the agent is not stopped. Killed between the mark and the stop: one state, never two processes.
- Tasks kept and carried, a lock given back after 2 hours, mail read by the next run, the pause message not.
- A forged, replayed, late or other machine's signature; a hub that changes "wait" into "go on"; a device limited to another project.
- An old node, an old hub and an old window, each beside new ones.

## Changes since acceptance

Two changes of the schema below, found while the node's part was written. The maintainer accepted both on 2026-12-25 (in agent-305's window).

- **`agents_pause` carries a second text, `off_message`.** The record says that the agents are told when a pause is cancelled or runs out,
  and also that the node adds no words of its own, so the person's request must bring them. It is 1 to 4096
  bytes, an empty one is refused, it is signed like the first text, and it goes only to agents that read the first one; from the others
  that one is taken back.
- **`NodeSnapshot.agents_pause` is `repeated`, at most 8.** Two projects of one machine can each have a pause, as the decision above says,
  and a single field could not show both.

Written with the schema step (2026-12-25), nothing of them changes a decision:

- **The machine is `target_node` of the request**, as for a folder action; the signature names it.
- **The preview also says `go_on_refused`**: why "go on by themselves" cannot be chosen there (section 5: the policy file, or a system that
  does not say whether it was restarted). Without it a window would offer a choice that the machine refuses.
- **`phase` has a last value, done**: nobody waits in the pause any more. Without it a window that got the pause by an event would show it
  until its next snapshot.
- **`agent.pause_gone`** also answers a resume of a pause that has nobody left.

Written with the node's step (2026-12-25):

- **A pause is open for at most 12 hours in all.** Waiting longer is not signed and can be said again and again, so without a bound a hub
  could keep new work off a machine for ever. At the end it is off as one that nobody answered; no agent is stopped by that.
- **Windows' boot number after a shutdown with Fast Startup** (section 5 left it open): on one Windows 11 machine whose log goes back to its
  installation, `BootId` is 68 beside 61 cold boots, 63 boots with Fast Startup, 67 returns from hibernation and 274 wakes. So a Restart
  counts, and none of the others does. There "Shut down" and switching on is as frequent as a Restart, and after it the paused agents wait
  for Resume all: the dialog and the manual have to say it.
- **A helper that could not be stopped keeps the agents above it running**, each said as not stopped: a helper nobody listens to would be
  worse than one agent more that runs. **The ledger's file may be held for a moment** by a scanner or a backup (Windows): its write is tried
  again for up to 2 seconds for an agent and 10 for the whole pause, and only then is the agent not stopped.
- **Resume all of a project** brings back whom its pause stopped, by the parents in the ledger. A helper whose parent the ledger forgot
  meanwhile no longer counts as the project's: the machine's Resume all, or a resume by hand, brings it back.
- **A pause that still waits is not written down**, so a node that restarts or is updated in the middle of the wait forgets it: nobody is
  stopped, and new work starts again. Agents that had read the message are not told; the person who looks sees them run. The node says no
  end of it, so **the hub drops, when a machine's announcement begins, every pause it knows of that machine**, and takes those the
  announcement says again.
- **The node knows the device that signed, not its person.** It says `owner` for the owner's own devices; for another one its device id.

## Notes from the hub's step (2026-12-25)

- **The pause ends nothing on a shared board.** The hub goes on with the agent's run instead of `carried_since`: that mark is for a claim given
  while an agent was dormant, and a paused agent's claims are older than its stop. The next run that its own machine starts takes the
  place of the paused one.
- **The two hours are written into the locks once**, when the hub hears of the stop, by the hub's clock. A resync that says the stop again
  does not begin them anew. A hub that ends between the two leaves the locks their old, shorter end.
- **The seven days of a claim** are counted from the time the machine gave the stop, and looked at when the board is next used.
- **On a machine's own boards the node does the same** (kept with a review or without one): the paused agent's cards stay its own for 7 days, also
  over a restart of the node, and its next run goes on with them; a person who stops or forgets it gives them back at once. Its locks end 2 hours
  after the stop, or with the node's process: they are kept in memory, and after a restart of the machine nobody else of it runs either.
- **A role in the project's team ends with the run**, as at any stop: a person or the leader gives it again.
- **Mail is kept the way ADR-0167 keeps it for an agent whose run ended by itself**, not in ADR-0211's list of interrupted agents: mail that comes
  during the pause has to be filed as well. The kept inbox is that of the run that ended. A resume that is refused after the agent had
  joined the mesh puts it back into the pause with its mail and cards. A sender hears `reason=paused` once.
- **Not tried: a real restart of a machine** with paused agents, on any of the three systems. Step 7 does it.

## Notes from the build plan (2026-12-24)

Read beside the code of that day, agreed with agent-305. The decision above stands; these say how it meets the code, and what it left open.

- **The mark comes before the stop, and only a pause does it in that order.** A stop today ends the process first, then marks it, and goes
  on when the mark cannot be written. A pause has its own call that returns the result of the write; the stop stays as it is. A pause's mark
  is the mark of a stop asked for (t-14149) with the four fields beside it, so a node that ends in between leaves one state: the next one
  ends the process and records the agent Paused.
- **One open pause per scope, so there can be several on a machine**: two are refused together (`agent.pause_open`) only when they cover the
  same agents, that is for the same project or when one of them is the whole machine. An agent belongs to one pause. `NodeSnapshot.agents_pause` is
  therefore `repeated`; the table first showed a single one. A finished pause stays there until each of its agents went on or was
  stopped by a person, and counts towards the 8; a ninth is refused before anyone is told. One that was cancelled or not answered leaves
  at once.
- **A person's own stop wins**, before, during and after the pause's stop: that agent is stopped, not Paused, and Resume all leaves it out.
- **An agent that ends by itself while its mark is on the way** counts as Paused, whatever its exit code: the person asked for exactly that
  end, and for it to go on later.
- **A person's own prompt** to an agent of the scope is allowed while the pause is open; the agent is then not ready. Once the stop has
  begun it is refused with `agent.pausing`, never dropped without a word.
- **What is never dropped is bounded.** The ledger holds 512 agents and 4 MiB. At most half of each is kept for paused agents, so there is
  always room for the ones that run. A pause that would go above is refused before any agent is told.
- **A paused agent keeps its folder and its history.** The clean-up of workspaces and of saved conversations counts it as it counts an
  interrupted one, not as one that ended.
- **Mail:** the end of a run removes its inbox at once, so a pause must keep it there first. How long it is kept is then one more case of the
  rule of ADR-0211: 7 days for a paused agent, not 24 hours. Who may read it is ADR-0211's decision, unchanged.
- **Cards of a project on one machine** (ADR-0125 Amendment D): a paused agent waits, it is not gone, so its cards stay its own.
- **The hub** gives back claims and locks at any stop asked for. It must not when the stop says `paused`. Until the hub knows of pauses, the
  preview and the CLI say that in a project shared between machines they go back.
- **Why an agent did not come back:** ADR-0205 says it for an interrupted agent. A paused one is not interrupted, so it keeps its own
  `pause_code`, shown in the same words.
- **The hour** after which an unanswered pause ends is counted by a clock that a change of the time does not move.
- **Order:** the schema lands after steps 1, 2 and the first half of 4 (everything but the stop) have run privately, so a field that is missing
  is found before the numbers are used. Step 4 is then split: the stop and Resume all by hand first, with the CLI; going on by themselves
  and the "carry on" sentence after that.
- **The chat agents' sentence** is `[resume] continue` alone in a chat kind's manifest (engine 53). It goes only when the agent loaded the
  conversation it was asked for. One that opened a new conversation has nothing to carry on and stays idle. The conversation shows it as
  the notice `agent.told_to_carry_on`; the adapter gets it with source `INPUT_SOURCE_MESH`, as every prompt of the node's own. A single
  Resume by a person never sends it.

## Relation to other decisions

- **ADR-0060** gains this case: `resume = auto` and Amendments A to C stay as written. Amendment D (proposed) covers a stop that could not
  be written; section 4 avoids that case for a pause.
- **ADR-0079:** the keeper stays, with no agent of the scope in it. **ADR-0124** covers a run that lives on; this one covers a run that ends
  and is followed by another. **ADR-0192** gives the way a message is filed.
- **ADR-0205** (proposed) says why an *interrupted* agent did not come back. If it is accepted, both use the same words. Neither needs the
  other. **ADR-0209** (proposed) decides which folder changes a resume accepts.
- `agora down --agents` stays as it is. Its output may name `agora agent pause` when agents run.

## Questions for the maintainer

1. **Should an idle agent be woken to write down where it stands?** Recommended: no. Its last answer is in the conversation, and waking
   every idle agent costs a turn of each plan. Yes would tell all of them, as first asked.
2. **How long do a paused agent's locks hold?** Recommended: 2 hours. Longer protects half-done files over a night; shorter frees them for
   other machines.
3. **May nobody be stopped until everybody is ready?** The plan you read said: whoever is ready stops at once. Recommended: wait for all, up
   to the time you chose. An agent that is stopped early can no longer answer one that still works, and a helper's result would find
   nobody. The cost: agents that are done keep their memory a few minutes longer.
4. **May the pause cancel itself when nobody answers for an hour after the time is over?** Recommended: yes. Otherwise the machine refuses
   new work until somebody looks.
5. **Is the schema above accepted?**

## Alternatives

- **Restart the machine from Agora.** Refused by the maintainer's fourth answer. It would also need administrator rights.
- **Use `resume = auto` for this.** It has a limit of 16, brings back agents nobody asked for, and does not tell them before.
- **Freeze the processes instead of ending them.** A restart ends them anyway, and their connections to the model would be gone.
- **Let the window drive it, with one stop per agent.** A closed laptop would leave half the agents stopped and nobody would know which.

# 0060. A node keeps a session ledger and offers Resume after a restart
Status: Accepted
Date: 2026-11-13

Accepted: 2026-11-13 (maintainer's explicit approval in chat: "0059 ve 0060 kabul"). Decisions the maintainer gave (first to the Windows agent, then confirmed here): `resume = "ask"` is the default (a Resume button, nothing automatic); the other open questions (paths and session ids in the owner-only ledger, 14 days): the proposed answers stand.
Origin: the maintainer asked (via the Windows agent, 2026-11-13) what happens to agents when a machine, hub or node restarts, and whether ids are tracked.

## Context
Measured on Windows (main 47aba11) and true on every platform: when a node stops, its agents die with it (Job object / process group), and after `node run`
again the node "has no agents". Nothing about agents is written to disk: the agent list, native session ids (`claude --resume {session_id}`,
`codex resume {session_id}`, the ACP session id from `session/reported`) and helper lineage are memory only. `Supervisor::resume` exists but only tests
call it. A hub restart is fine (event store, `Resume` handshake), but there is nothing to resume on the agent side after a node restart.
Agents ending with the node is intended (nodes are autonomous, but agents are processes of the node); what is lost is the *conversation*, which the
agent tools themselves keep and can resume.

## Decision
1. **A session ledger on disk**, in the node's data folder, owner-only: per agent id, kind, folder/worktree, project, parent agent id, native session id
   (when reported), launch options (ADR-0059), start time, last state, and whether it ended cleanly. Written when an agent starts, when its native session id is reported,
   and when it ends; never terminal contents, prompts, or secrets. Size-limited, old ended entries pruned.
   (2026-12-25, F518981: a change of the last state is also written by itself, at most 5 seconds after it; changes within that time share one write.)
2. **After a node restart the ledger entries that did not end cleanly are reported as "interrupted"** (new agent state/flag in the snapshot and an event),
   shown in the window under the machine with **Resume** (same agent id, same folder, same project; the node runs the manifest's `[resume]` argv or ACP `session/load`
   with the native session id). An entry without a native session id offers **Start again** (new session in the same folder) instead.
3. **Resume is a command**, `AgentResume { agent_id }` (new command, capability `agent.resume`), a signed decision like a start (ADR-0020), subject to the same node policy
   (including ADR-0059's) and folder checks (ADR-0052). The hub cannot resume anything by itself.
4. **Optional node policy** `resume = "ask" | "auto"` (default **ask**): `auto` resumes interrupted agents after a restart only for kinds and folders the owner listed in the node's configuration.
5. **Helpers** (ADR-0057) are resumed only when their parent is, and their approvals/grants are not restored (grants end with their parent; they are asked again).
6. **The node itself starting at logon or boot** is a packaging matter, not part of this ADR: per platform (systemd user unit, launchd agent, Windows scheduled task/service in the installer),
   as a follow-up of ADR-0056's `agora service install`.
7. The hub shows interrupted agents from the node's report and keeps them in the closed list with the usual "finished" wording until resumed; closed-agent summaries (ADR-0053) keep working.

## Notes from the macOS review (2026-11-13)
- **Claude Code's native session id (L1)** comes from its transcript (`~/.claude/projects/<folder>/<session>.jsonl`). With `CLAUDE_CODE_CHILD_SESSION` in the node's environment
  Claude Code writes no transcript, so there is no session id and nothing to resume: the environment a terminal agent is started with matters for Resume (check it before building).
- **Autostart on macOS** is a user LaunchAgent (`~/Library/LaunchAgents`, `RunAtLoad`, not a system daemon), so it runs as the user with their home and keychain. Risk to
  test first: macOS local-network privacy may refuse a launchd-started CLI that connects to a LAN hub without a prompt (seen with the unsigned desktop app,
  `NSLocalNetworkUsageDescription`).
- **The ledger file** is mode `0600` in a `0700` folder on macOS and Linux and is written atomically (temp file and rename in the same folder), like the event log.

## Open questions (answers as decided above)
- Default `resume = "ask"` (proposed) or `auto` for trusted folders?
- Is it acceptable that the ledger stores folder paths and session ids on disk in the node's data folder (owner-only)? (Proposed: yes; no prompts or terminal contents.)
- How long should an interrupted entry stay offered? (Proposed: 14 days.)

## Consequences
Schema: `AgentSnapshot.interrupted` + native-session fields, `AgentResume` command, `AgentInterrupted` event or state, capability `agent.resume`; node ledger (agora-node), supervisor wiring of the existing `resume`; clients (Resume / Start again); audit; threat model row (the ledger's contents; resume of a folder that changed).

## Note from the implementation (2026-11-13): an agent that outlives its node
Found on a real Mac: after the node is killed (`kill -9`) a terminal agent can keep running (it leads its own process group; `codex`
stayed with PPID 1), and Resume then started a second process on the same conversation. The ledger therefore also records each
agent's pid, process group and process start time (read in `agora-platform`: `/proc/<pid>/stat` on Linux, `proc_pidinfo` on macOS;
not needed on Windows, where the agents' job object ends them with the node). At the next start an interrupted entry whose pid still
runs with the same start time is reported `still_running`: Resume is refused (`agent.still_running`) until the owner stops it
(`agent.stop` ends exactly that process, its group when it leads one) or leaves it. A pid whose start time differs belongs to another
process and is never touched; neither is one whose boot (Linux `boot_id`) or program name (`comm`; until Amendment E) differs from the recorded one, so
a ledger written by someone else cannot point a stop at another program. A node dropped in-process (tests, an embedding) ends its
agents itself. `agora node` had no signal handler when this was decided; since ADR-0104 O2 it catches `SIGTERM` (Unix) to record and write what it
held, and still ends no agent: under systemd's default `KillMode=control-group` its agents die with it anyway; a plain `kill` of the
node process leaves terminal agents running, and they show as still running at the next start.

## Amendment A (Accepted, 2026-11-15): an agent that was working carries on after an automatic resume
Accepted: 2026-11-15 (the maintainer's explicit message in the merger chat, accepting the ADRs listed by number (#613 ADR-0060 Amendment A, #614 ADR-0078, #615 ADR-0080, #616 ADR-0079): they accepted all of them). The open questions' proposed answers stand.
Origin: the maintainer, about restarts: "these agents should go on with what they were doing, without a break, as if they had never
dropped". Measured on `win` (0.3.13 release, `resume = "auto"`): after the node was killed, a Claude Code agent came back by itself in
its own session and remembered what it had been told, then **sat idle**. A task cut off in the middle does not go on until someone
types "continue". The ledger already keeps each agent's `last_state` (decision 1), so the node knows which agents were in the middle
of something.

**Change:**
1. When the node brings an interrupted agent back **by itself** (`resume = "auto"`, or `node run --resume auto`, ADR-0062 item 4) and
   the ledger's `last_state` for it was **working**, the agent is given one message that the session was cut off by a restart and that
   it should first check the state of what it was doing, then carry on where it stopped.
2. **Never otherwise.** It is not sent when the last state was *needs you*: text typed into a terminal that shows a permission prompt
   could answer it. It is not sent for idle, finished or unknown. It is not sent when a person pressed Resume, because they are there
   and can say what they want. A helper (ADR-0057) follows decision 5 and gets it only on the same terms as any other agent.
3. **The node's own policy decides; the hub cannot.** A policy line `resume.continue = on | off` in the node's policy file, default
   **on** wherever automatic resume is on. No command or protocol message carries it or its text, so a hub can neither turn it on nor
   change what is said (ADR-0020: the hub cannot widen node policy).
4. **The words are data, not code.** A kind says how it is continued in its manifest, under `[resume]`:
   - `continue_argv`, the resume command with a first message, for tools that take one (`claude --resume {session_id} "{continue}"`,
     `codex resume {session_id} "{continue}"`);
   - or, for an ACP kind, a `session/prompt` right after `session/load`.

   `{continue}` is a sentence in the manifest's `[resume] continue`. A kind without either is resumed as today and gets no message.
   No such text lives in node Rust.
5. **Once per interruption.** The ledger records when the message was sent, and it is never sent twice for the same interruption.
   The existing rule that an agent brought back by itself in the last 10 minutes is not brought back again also keeps a crash loop from
   repeating it.
6. **Nothing is skipped.** The message is ordinary input to the agent. Every approval and the node's policy apply as they did before the restart. Amendment B updates the following launch rule. Launch
   options (ADR-0059) are not carried by a resume: the node does not pass a "Don't ask" option again (ADR-0062 decision 4,
   `ledger.rs`). This does not by itself make the resumed agent ask: a structured agent can restore its own permission-skipping
   mode; under a `skip_permissions` policy that refuses it the node refuses such a resume (`agent.option_forbidden`) before the agent can take this message, and stops an agent that comes back so after a restart, with a notice (backlog P2-16); under `allow` it runs on unasked. The message shows in the agent's own terminal and conversation like any prompt,
   and the node's log says it was sent.

## Amendment B (Accepted, 2026-12-16): restore the last explicit permission mode

The maintainer accepted this change on 2026-12-16, as relayed by the project leader: “bir makine kapanıp acılınca gelen ajanlar yolo yada neyse işte karşılığı modda gelmiyor ... hepsi permissions skip modda geri gelmiyor, bunu geri getirmek lazım yine hepsini işte son ne ise aynen gelmeli”.

1. On a cold resume of a saved session, the node revalidates the explicit launch option IDs and permission-skip flag that it recorded at the last start. The current manifest supplies the arguments. Runtime mode reports and hub or mesh messages cannot establish an explicit choice. A helper's launch choice remains subject to its own authorization and the grant rules in decision 5.
2. The node's current local policy and the new process's confinement decide what can be restored. If they forbid the saved permission-skipping choice, the node omits it, resumes in an asking mode, and reports a stable reason that the window translates. The existing refusal for a structured agent that independently loads a forbidden mode still applies if the node cannot establish an asking mode.
3. The window shows the effective launch mode on the resumed agent with the existing “Runs without asking” indicator. The fallback reason describes the choice the node omitted.
4. The owner can set `resume.restore_permissions = false` in the local node policy to disable this restoration. It defaults to enabled. Resume eligibility, the survivor check, and the explicit approval needed for a new launch keep their existing rules.
5. These rules apply to terminal and structured agents.

**Amendment B scope (Accepted, 2026-12-16).** The project leader confirmed how to apply the maintainer's request, “son ne ise aynen gelmeli”, to a kind that gave the node no native session id. When the owner presses “Start again” for an interrupted agent with no recorded native session id, the new session can use the owner's previously confirmed launch option under the same ledger, manifest and current policy checks. That prior confirmation applies to this agent and requires no second confirmation. The window shows the effective mode or why the saved choice was omitted. Automatic resume still requires a native session id. Choosing to start a new session when the old id is known uses regular launch authorization.

**Consequences:** a manifest field (`[resume] continue` and `continue_argv`, `docs/specs/agent-manifest.md`), a ledger field (sent at),
a policy line, the node's automatic-resume path, tests with `agora-fake-agent` (working → message; needs-you, idle, a person's Resume
and `off` → none; at most once), and a threat-model row: *a message no person sent carries on a step that was half done* (a
migration, a push). The row's mitigations are only working agents, the text asks to check the state first, approvals still apply,
an off switch per node, and once per interruption. No schema change.

## Note (2026-12-17): a resume goes on under the id the node chose (ADR-0118 Amendment D)

From manifest engine 41, a kind's `[resume] fork_args` make a native resume continue under a new id the node chose, forked from the
held one. Claude Code needs it: a plain `claude --resume <id>` goes on under an id of its own, which the node never learned, so the
next restart resumed the conversation as it was one restart earlier. The session ledger keeps the new id and the one it was forked
from (`fork_session`, `fork_of`). A resume of an id whose program wrote no conversation under it yet continues the id it was forked
from instead, never an empty one. See [ADR-0118 Amendment D](0118-a-terminal-agent-can-report-its-own-state-through-its-mesh-socket.md).

## Amendment C (Accepted, 2026-12-19, t-11374): a person can restart an agent they stopped

Proposed by ersins-macbook-air/agent-14 for the project leader. **The maintainer accepted it on 2026-12-19, schema included, as relayed by the project leader: “evet, şema dahil”.** The maintainer hit this: he stopped an agent, then wanted it back,
and `agora agent resume` answered `agent.not_interrupted`. Build order: the node's branch and the CLI first (no schema), then the schema step for the window's Restart, then the window.

**Today.** `AgentResume` (decision 3) accepts a ledger entry only when it is *interrupted* (the node stopped under it, decision 2), and,
for the node's own resume for mail (t-6322), one whose run ended by itself (`end = self`). Every other ended entry is refused with
`agent.not_interrupted`, and a stop's entry (`end = request`) is deliberately never resumed by anything automatic (t-6413: "a person's no").
The ledger keeps ended entries 14 days (`KEEP_MS`) with the folder, the native session id and the launch options, so what a restart
needs is there; only the rule refuses it.

**Proposal.**
1. A **person's** `AgentResume` (the signed command of the window and the terminal client, or `agora agent resume` on the machine's
   own socket, ADR-0082), with `for_mail = false`, also accepts an **ended** entry whose `end` is `request` or `self`, for as long as the
   ledger keeps it (14 days) and the agent was not forgotten (ADR-0108). It brings the agent back under the same id, folder and project
   with its own session (**Restart**), or with `new_session` a new one (**Start again**), exactly as for an interrupted one.
2. Nothing else relaxes. The node's automatic resume (`resume = auto`) and the resume for mail keep today's rule: a stop stays a no to
   anything that is not a person's command. `end = resume_failed` stays refused (its folder or kind is gone; the same error would
   follow). A helper whose parent is not running is still refused (`agent.parent_not_running`); the folder check (ADR-0052), the node
   policy and the confinement (ADR-0047, ADR-0059) apply as for any start, and Amendment B's permission restore applies as for a resume.
3. An entry still running (`still_running`) or held by the supervisor as a live agent is refused as before.
4. Wording: `agent.not_interrupted` keeps its code; its text says "was not stopped or interrupted, or is no longer offered" (en and tr).
   The window's closed-agent row and the CLI call the action **Restart**; the list gives `resume` for such a row.

**Open question (schema).** The window must know that a closed agent is restartable. If `agent.list` / the hub's snapshot already carries
the ended ledger entry with its end reason and session state (`AgentSnapshot` fields 40-4x), the window needs no schema change. If it
does not, one additive field (`AgentSnapshot.restartable`, or a new `AgentEnded` detail) is needed, which requires the maintainer's
explicit OK (AGENTS.md). I will check which before building and say so.

**Risks.** A stopped agent that was stopped *because* of something (a policy end, a grant's end, an approval refused) comes back at a
person's explicit request, which is the point: the signature is the person's decision, as for any start (ADR-0020), and policy is
re-checked. A restart of a helper's entry needs its parent running. No new secret is kept; the ledger already held these fields.

**Consequences if accepted.** `resume_agent_as` gains one branch (a person's call, `end` in {request, self}); the ledger's `resumable`
filter and the re-check under the supervisor's lock (ADR-0108) take the same branch; CLI `agora agent resume` and the window's closed row
(**Restart**); error text and manual (en/tr); tests with `agora-fake-agent` (stop, restart under the same id; a stop stays refused for
mail and for `auto`; forgotten, expired and `resume_failed` stay refused; the helper without its parent).

**Built (2026-12-19).** Node and CLI first (`0f2a98175`): only a person's `AgentResume` takes an ended entry (`end` `self` or `request`). Then the
schema step, additive: `AgentExited.restartable = 3` and `resumable = 4`, set by the node when it says the exit from what its ledger holds
(`resumable`: it holds the agent's own session id; a kind that cannot resume one answers `agent.session_missing`); `AgentSnapshot.restartable = 71`,
reusing `resumable = 41`, which the hub sets from the exit and clears at the agent's next start or interruption. The hub's checkpoint layout
changed with it (`FORMAT` 4). No capability: a node that does not say it offers no button, and the CLI works on any node that has the rule.
The window calls the action **Resume**, as it does for an interrupted agent (its pane and the agent menu), and offers it only when the agent
has a session of its own to continue; **Restart…** stays the existing start of a new agent from a closed agent's plan, and Start again for an
ended agent is that, not a second button.

## Note (2026-12-20, t-11702): a stop ends the agent's own scope too

A person's stop ends the agent and, by default on Linux, what is left in the agent's own scope after two seconds (helpers that left its process
group), as ADR-0079's note says. What the ledger records for the stop, and what resume and restart do, are unchanged.

## Note (2026-12-24, t-14149): a stop is written down before the node waits for the agent to end

A chat that does not answer takes up to 6 seconds to end. The ledger learned of the stop only after that, so a node that ended within
those seconds left an agent that went on working, or that `resume = "auto"` brought back. The stop is now in the ledger first
(`stop_asked`). The next node does not take the agent up or bring it back. It has the holder end an agent that the holder kept, which
knows its own child whatever its program is called now, and ends any other process only if it still is the recorded one under its
recorded name. Then it says the agent stopped. A process outside the holder that runs under another name is left and stays listed as
still running, as this ADR says.

Stopping an agent whose process outlived its node leaves the same mark. Until the next node start both Resume and Start again are
offered, as before. After it the agent is a stopped one: Resume, and Start again where the machine offers it (Amendment C). An older
node ignores the mark and does as before. This carries out Amendment C's rule that a stop is a no to anything automatic; no decision
changes.

## Amendment D (Accepted, 2026-12-25, t-13332): an agent whose last state could not be written is not brought back by itself

Proposed by gmktec-ubuntu/agent-69 on 2026-12-22. Accepted by the maintainer on 2026-12-25 (in agent-305's window). Built (t-15507).

**What happens today.** Shown on 2026-12-22 on a small file system of its own (build of `c2ccd1305`, one run): 14 agents ran, a person
stopped 11 of them while the node's disk was full, the node was killed, and there was room again. The ledger on disk still had all 14
running, so a start with `--resume auto` brought all 14 back, the 11 stopped ones among them. This breaks the rule of Amendment C that a
stop is a no to anything that is not a person's command. A failed ledger write that is tried again by itself (t-13332, no decision
changed) ends this once there is room before the node dies. It does not help a node killed while its disk is still full.

**Proposal.** One sentence is added to decision 4:

> An agent whose last state the node could not write is not brought back by itself, not by `resume = auto` or `--resume auto` and not for
> mail; it is offered with its Resume button, and the node's log says why.

1. **The node says that its ledger is late with something that should need no room.** Beside the ledger it keeps a small file made while
   there is room. When a ledger write fails it renames that file (`ledger-kept` to `ledger-late`), and renames it back once the ledger
   is written.
2. **Only `ledger-late` means something.** When neither file is there, nothing is late: so the first start after an update, when no such
   file was ever made, does as today.
3. **The mark is on each agent, not on one start.** A node that starts and finds `ledger-late` marks every agent its ledger has as not
   ended. The mark is kept in the ledger, or the next start would bring back what this one did not. It goes when a person resumes,
   starts again or clears the agent.
4. **Resume for mail obeys the mark** as `auto` does. A person's Resume does not ask about it.
5. **If the rename fails too**, the node goes on as today and its log says that the ledger is late. The case stays open there.

**What it costs.** After a node died with a full disk, a person who has `auto` on resumes the agents by hand once, also those that really
ran. In every other case nothing changes.

**Open question.** Does the rename work with no free block and no free inode on ext4 and btrfs? It is not measured: it needs a mounted
file system of that kind, which needs root. On tmpfs it can be measured without. If it fails on one of them, point 5 applies there.

**Not chosen.** A reserve file that is given up when the disk is full would also save the events waiting in memory, but it takes space on
every machine, and another program can take the room it gives up first.

**Notes from the build** (t-15507); none changes the decision.

- The two files are `data/sessions/ledger-kept` and `ledger-late`, both empty. The mark is `state_late` in the ledger. It also goes when the
  agent is found running in its keeper.
- The log names the agents it left. The window shows them like any interrupted agent, without a reason: the reasons of ADR-0205 are words of
  the protocol, and a new one would be a schema step.
- "Resume all" of a pause (ADR-0210) is a person's command and does not ask about the mark. A paused agent has ended and gets none.
- The open question: on a full 24 MB image the rename works on APFS and HFS+ (macOS, measured 2026-12-25). ext4 and btrfs are still not
  measured: mounting an image of theirs needs root.

## Note (2026-12-26, t-15523): an end just before Windows' session end is offered, never brought back by itself

A build note beside Amendment D; it changes no message and no crate border, and it only widens an offer the person already gets
(agent-305, 2026-12-26).

- **What happened.** An agent whose program ended by itself (code 0) in the moments before the node heard of a log off, a shutdown or a
  restart was recorded as ended (`end = "self"`): not offered at the next login (F518467, t-13371). Windows may end a program before
  the node hears, though the node asks to be told first (shutdown level 0x3FF).
- **What the node does.** When the session's end is certain (Windows: `WM_ENDSESSION` saying it ends, or a log off or shutdown at the
  console handler; never a query that may still be called off, a console's closing or `agora down`), the node takes back every end
  by itself it recorded in the 10 s before, on the clock its end event carried (kept in memory, as the take-back runs in the same
  node; `updated_at_ms` is moved by other writes too). An end the clock puts after the session's end, or longer before, takes nothing
  back. Such an entry is not ended, and its `end` is `session`: the next start offers it as interrupted, and it
  is never brought back by itself, not by `resume = auto` and not for mail, as with Amendment D's mark (nobody knows whether the person
  closed it). A stop someone asked for, a pause and an end asked for are never taken back. A new run clears the word.
- **The one case it gets wrong.** An agent the person closed in its own screen (`/exit`) less than 10 s before signing out is offered once
  more. It is only an offer.
- **Windows only.** macOS and Linux tell their programs of a shutdown in another order, and the loss was not seen there.
- **An older node** keeps only the `end` words it knows, so it reads such an entry as a plain interrupted agent; after a downgrade, and
  under `resume = auto` only, it would bring it back by itself.
- Not seen at a real log off: what Claude Code and Codex exit with when Windows closes their console, and Windows' real order. Both wait
  for one real sign-out with the person's yes.

## Amendment E (Accepted, 2026-12-25, t-14062): Stop ends an agent's process also when its program's name changed

Accepted by the maintainer on 2026-12-25 (in agent-305's window). Built (t-15508).

**What happens today.** The implementation note above says that a process whose program name (`comm`) differs from the recorded one is
never touched. A launcher can replace itself with the agent's program after the node wrote the name down: the pid, the start time and
the boot stay the same, only the name changes. When such an agent outlives its node, it is listed as still running and its Stop is
refused with the process number. The person has to end that process on the machine by hand before they can resume the agent.

**Proposal.** For a process the ledger recorded, `agent.stop` compares the pid, the start time and the boot, not the name. It reads what
the process is now and ends exactly that one (its group when it leads one). If one of the three differs, or cannot be read, nothing is
signalled, as today.

**What gets less strict.** The name was a second guard against a ledger written by someone else that points a stop at another program.
Without it, such a ledger has to give the pid, exact start time and boot of a running process. Whoever can write the owner-only ledger
as this user can already read those values and end the user's processes themselves, so the name keeps out no one who has that access.

**Why a reused pid is still told apart.** The start time belongs to the process and does not change when it replaces its program.

| System | Start time | Boot |
|---|---|---|
| Linux | clock ticks since boot (normally 1/100 s) | `boot_id` |
| macOS | microseconds, wall clock | in the start time |
| Windows | 100 ns units, wall clock | in the start time |

On Linux a wrong match needs the pid to come round again within the same tick. On macOS and Windows a clock set back would also have
to land on the same microsecond or 100 ns unit.

**Shared items and jobs** follow the same rule since 2026-12-26: a shared server that replaced its own program keeps its binding, so no
second one starts beside it, and a job's end reaches a helper that changed its program between the look and the end.

**From the build** (t-15508). The window and the CLI keep their words for the refusal with the process number: a machine with an earlier version
still answers with it.

## Amendment F (Proposed, 2026-12-31, t-18203) — The same after a crash of the agent alone

This amendment awaits the maintainer's decision. Amendment A still stands as written.

**Today.** When only the program fails, the supervisor can start it again under the same agent id.
In eight local board trials with the fake agent (ordinary assignment or flow give, terminal or chat,
fresh or resumed), the person still saw the same holder in the board data. The card gained no restart
entry. Chat kept the earlier exchange and showed `adapter.restarting`. The terminal started again.
The replacement received no task prompt or task mail. Advancing the flow clock left it waiting for
a report until its grant expired. The leader then heard about expiry. Even at 24 hours the card
remained claimed. The trials verified the resume command or loaded session id, not a provider's memory.

**Proposed decision**

1. Apply Amendment A to an automatic restart after failure when the node permits automatic resume and
   `resume.continue`, the last reliable state **before** the failure was **working**, and the same
   conversation resumes. Capture that state before the exit clears it. Ownership alone proves nothing.
   Never send for idle, needs you, finished, unknown, a deliberate stop or a person's restart.
   Do not send while the agent or project is paused (ADR-0210). Immediately before delivery, recheck
   permissions, run and any assignments held at failure. If a card was taken back, released or passed
   on, or ownership cannot be verified, skip the sentence. The hub cannot opt in.
2. Use the manifest's one `continue` sentence. Reword it in the five manifests that name a machine
   restart so it fits both interruptions, including recovery after a node restart. A fresh start,
   a fallback or uncertain continuity gets **no input**, including a card number or title. A title can
   contain instructions and the agent lacks the earlier context. Never resend the work, release the
   claim or advance a flow on a restart.
3. On a native terminal resume, use only `continue_argv`. The old program's input box died with it.
   Never type into the replacement terminal or append to a person's words (t-18075). In chat, wait
   for a confirmed load and queue the prompt behind anything the person already sent. Drop it on a
   question, another turn, a stop or loss of eligibility. An unsent draft stays in the window. The
   node cannot see it and a queued prompt leaves it alone.
4. Send at most once per interruption. Today `AUTO_RESUME_COOLDOWN_MS` guards automatic node recovery
   (`daemon/workers.rs`). The supervisor instead defaults to five retries after 1, 2, 4, 8 and 16 seconds
   (`supervisor/mod.rs`). Keep those retries. Share a ten-minute exclusion for the **sentence** across both
   paths. Reserve it durably before delivery, skip on uncertain writes, and count consecutive failed starts
   as one interruption until genuine work resumes. A timer alone never sends a message.
5. The card stays as it is. No `TaskHistoryKind` in `events.proto` means a restart. A checkpoint
   would claim the holder reported progress and a dispatch failure would deny delivery. A new history
   kind and capability need separate approval. This amendment changes no schema or command.

**Remaining gap.** Without a sentence a flow can still wait until expiry. A separate option is to
tell the local project's leader once per interruption through `flow_notice` for a still-held flow card.
That needs a new cause. The ten-minute notice in `flow_stand.rs` covers an ungiven card. The local
driver skips shared boards, whose writer cannot infer this crash from a waiting step.

**Tests if adopted.** Replay both delivery paths with working and nonworking agents, a fresh fallback,
a question, queued input, policy off, a pause, a transfer, a crash loop and a node restart inside ten minutes.
Count actual inputs and check that the board still tells the truth.

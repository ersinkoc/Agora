# 0079. A terminal holder keeps agents alive when the node stops
Status: Accepted; Amendment A Accepted 2026-12-25, built; Amendment B Accepted 2026-12-25; Amendment C Accepted 2026-12-25
Date: 2026-11-15
Accepted: 2026-11-15 (the maintainer's explicit message in the merger chat, accepting the ADRs listed by number (#613 ADR-0060 Amendment A, #614 ADR-0078, #615 ADR-0080, #616 ADR-0079): they accepted all of them). The open questions' proposed answers stand.
Built (Linux service unit): the node's `agora service` unit has `KillMode=process`, so stopping or restarting it signals only the supervisor and the holder and its agents keep running (the hub's unit keeps `control-group`); `agora service install` rewrites a unit Agora wrote earlier (and reloads systemd, never restarts); the service uses it after `systemctl --user restart`.
Origin: the maintainer, after agents came back by resume on `win` (2026-11-15): "even if Agora closes, the agents opened in it must
not die, and when it comes back we must attach to the agents' screens again".

Refines ADR-0060 (resume), ADR-0062 item 8 (the supervisor) and ADR-0075 (update in place). It supersedes ADR-0075 decision 9 for
Windows. Whether it also replaces ADR-0075's exec in place on Unix is an open question below.

## Context
An agent's processes and its terminal belong to the node today:
- **Windows:** each agent runs in the node's kill-on-close job and on a pseudoconsole (`HPCON`) the node created. When the node ends
  for any reason (a crash, `agora down`, an update, the supervisor giving up), the job closes and the agents die. A pseudoconsole
  cannot be handed to another process (ADR-0075 decision 9).
- **Unix:** an agent leads its own process group and can outlive a killed node (ADR-0060's implementation note), but its PTY master
  was the node's. A restarted node cannot reach that terminal: the agent is reported `still_running` and can only be stopped.
- **What survives today:** a closed window or a hub restart never touches agents, because nodes are autonomous (ADR-0002) and windows
  reattach. Resume (ADR-0060, ADR-0062 item 4, #613) brings an agent's *conversation* back after its process died. It does not keep
  the process, its screen, a build running in its terminal, a shell, or a kind with no `[resume]`.
- **What nothing can keep:** a machine reboot ends every process. Resume is the only answer there, and it stays.

ADR-0075 keeps agents across an *update* on Unix by re-executing the node in its own process. It does not cover a crash, a stop or
the supervisor's restart, and it leaves Windows on restart-and-resume, because a Windows handoff "needs a separate design: a small
long-lived terminal holder process per node that owns the pseudoconsoles and the job". This is that design. Since the holder is not
the node, it also answers the crash and the stop, and it does so on every system.

### Measured on Windows 11 (WHITE, 2026-11-15)
A throwaway program played the roles. A *holder* created the pipes and a pseudoconsole and started a child that printed a counter
every second and echoed what was typed. A *reader*, standing in for the node, got the holder's pipe ends by `DuplicateHandle` and read
and typed through them.
- **Killing the reader** (`TerminateProcess`) left the child running. Its pseudoconsole stayed open, because the holder still held
  `HPCON` and its own pipe ends.
- **With no reader**, the holder read the output pipe itself and buffered it (ticks 6–10), so the child never blocked on a full pipe.
- **A second reader** got duplicates of the same pipe ends, read on (from tick 11 or 12), and typed a line that the child received
  and answered. Then it was killed too, and the child still ran.
- **In one run, one line went to the holder's own read** that was still in flight when the second reader attached. A handover has
  to end the holder's read first and hand its buffer over (decision 4).
- **The supervisor's job allows breakaway.** `spawn_bound` sets `JOB_OBJECT_LIMIT_BREAKAWAY_OK`, so a process started with
  `CREATE_BREAKAWAY_FROM_JOB` (as `spawn_detached` already does) is not ended when the supervisor's job closes.
- **Under Task Scheduler (measured 2026-11-16, a temporary task, as `agora service` runs `agora-node`):**
  - A task's process is in a job of Task Scheduler's own, which forbids breakaway: `CREATE_BREAKAWAY_FROM_JOB` from the task's
    process fails with error 5 (access denied).
  - A process that joins a kill-on-close job allowing breakaway (as the supervisor does) and then starts a child with
    `CREATE_BREAKAWAY_FROM_JOB` succeeds. The child leaves the inner job and stays in Task Scheduler's.
  - **`Stop-ScheduledTask` ended only the task's own process.** 30 s later the child that broke away from the inner job was alive,
    and so was a child started plainly in Task Scheduler's job.
  - So a holder the supervisor starts with breakaway outlives both the supervisor's job and a stop of the task. Signing out still
    ends it, since `agora-node` is a logon task.
  - **One rule follows:** `spawn_detached` falls back to starting *inside* the job when breakaway is refused. The holder must never
    take that fallback, because inside the supervisor's kill-on-close job it would die with the supervisor. It refuses to start
    instead, and the node runs its agents itself as today.
  - **Clarified 2026-11-27 (the maintainer):** the rule means a *kill-on-close* job. Task Scheduler's own job does not kill on close
    (limit flags 0), and a holder that broke away into it is fine. Re-measured on Windows 11 Pro 26300 with the same results as above.

## Decision
1. **One holder per Agora home** (`agora hold`, the same binary). It owns, for every agent of that home:
   - the terminal: the pseudoconsole and its pipes on Windows, the PTY master on Unix;
   - the agent's process: the holder starts it, so the holder is its parent and keeps its exit status;
   - on Windows, the kill-on-close job the agents run in.

   The node keeps everything else: the ledger, policy, approvals, detection, the VT state, mesh, hub link and every decision. The
   holder never decides anything. It starts, resizes, signals and stops agents only on its node's request, and keeps their terminals.
2. **Lifetime.**
   - The holder outlives the node. On Windows it leaves the supervisor's job (`CREATE_BREAKAWAY_FROM_JOB`). On Unix it is started
     in its own session and is not bound to the supervisor's death.
   - **What ends it:** `agora down --agents` (wording for the maintainer, open question 2), which stops the agents through it; a node
     that attaches and finds no agent left; or a machine reboot.
   - **It keeps what a node has not collected** (added in review, after acceptance). An agent that ends while no node is attached
     leaves its exit status and its buffered output in the holder. The holder keeps them, and keeps running, until a node attaches
     and takes them; only then does a holder with no agents left end. A holder with nothing but ended agents is one idle process.
   - *Note, 2026-12-23 (F518966):* a holder that never had an agent and has had no node for 60 seconds ends by itself. Started just as
     everything was stopped, it stayed for good with nothing to keep, and no command named it. The decision above is unchanged: it protects
     agents and what they left, and such a holder has neither.
   - **Plain `agora down`** stops the node and leaves the agents running in the holder. The next `agora` start reattaches. The
     `agora down` output and `agora status` say how many agents keep running.
3. **Attach without a hop on the hot path.** When the node attaches, the holder gives it duplicates of each terminal's pipe ends
   (`DuplicateHandle` on Windows, `SCM_RIGHTS` on Unix). The node then reads and writes the terminal directly, exactly as it does
   today, so no byte passes through the holder while the node is attached. The holder keeps its own copies. It does not read while a
   node is attached, and does not write.
4. **Detach and reattach.**
   - The holder watches its node, through the process handle on Windows and a pidfd or `kqueue` on Unix. When the node is gone, the
     holder starts reading each terminal into a bounded buffer: proposed 1 MB per terminal, the oldest dropped first. That way no
     agent blocks on a full pipe, and output written while no node was there is kept.
   - **On reattach,** the holder first ends its own read (`CancelIoEx` on Windows, a non-blocking read loop on Unix), then hands over
     the pipe ends and the buffer. The node feeds the buffer to the terminal's VT and gives each terminal a resize nudge (ADR-0075
     decision 3), so full-screen agents redraw. A buffer that starts in the middle of an escape sequence is only a few bad cells
     before the redraw.
   - **The screen of a quiet terminal** (added in review, after acceptance; see the note at the end):
     - **On a clean stop** (`agora down`, an update), the node hands each terminal's screen to the holder, in this order:
       1. It stops reading the terminal first. Output it has not read stays in the pipe, and the holder reads it into the
          buffer once the node is gone.
       2. Then it takes the terminal's VT snapshot. That is the emulator's whole state, not only the visible cells: cursor
          position and visibility, current text attributes, the saved cursor, the scroll region, the alternate screen and the
          modes the agent set (keypad, mouse, bracketed paste, wrap). With it, later output is read exactly as it would have been.
          `agora-vt` serializes and restores that state.
       3. It hands the snapshot to the holder and exits.

       The next node restores the snapshot, then feeds it the buffer, so every screen comes back whole.
     - **After a node crash** there is no snapshot. The new node has only what was written after the crash. A full-screen agent
       redraws on the nudge, but a quiet shell, or a tool waiting for input, shows a blank screen until it writes again (a key
       press, Enter at a prompt). Its process and its state are untouched.
       The agent's state is untouched too: the node takes up the state the ledger last knew (source `Screen`, so a rule that matches
       replaces it), and shows `unknown` only when the ledger knew none. Before this, a quiet agent stayed `unknown` until it wrote.
       (Since t-13437 the nudge leaves time between its two sizes; before, a program that compares them drew nothing. ADR-0183, note.)
     - This is a v1 limit (Consequences). Keeping a periodic snapshot in the holder is open question 5.
   - **Windows clients** take a fresh snapshot, as after any reconnect (ADR-0075 decision 7).
5. **The node-holder link.**
   - An owner-only local endpoint in the home's `run` folder: a named pipe with the owner-only security descriptor on Windows, a
     `0700` unix socket on Unix.
   - The holder accepts one node at a time, and only the node that holds this home's role lock (ADR-0062 item 8), checked by the
     peer's pid and start time against the lock.
   - Messages: start an agent (the launch the node already decided), resize, signal, stop, list, and attach (hand me the
     terminals). A small versioned format private to Agora, not a protocol message (`schema/` is for the wire), with golden
     fixtures like the ledger's.
   - **A node that does not speak the holder's version** does not attach. It restarts the holder only when no agent runs; otherwise
     it reports the agents as running in an older holder (they can be stopped, and resumed after) and changes nothing.
6. **Confined agents and security.**
   - The holder can start programs, so it is at least as sensitive as the node's control socket. Its endpoint lives in the home,
     which confined agents may not reach (#475, ADR-0047, ADR-0050), and it admits only the lock-holding node. A confined agent must
     not be able to open it: that is the T16 lesson, and it gets a test on each system.
   - The holder starts an agent with exactly what the node passes: the confinement token or profile already built by the node's
     `winconfine` / Landlock / Seatbelt path, the environment and the folder. It adds and widens nothing.
   - **Threat-model row:** a holder's endpoint reached by another local process; a holder that kept running with no node, in which
     case its agents keep running unsupervised (approvals still need a node, since the holder never answers a permission prompt).
7. **Updating.** Updating the node no longer touches agents on any system: the node stops, the new node starts and attaches. The
   holder itself is small and changes rarely. A new holder version is taken only when no agent runs, or at the next reboot. An
   `agora update` that brings a new holder version says so.
8. **When the holder dies** (a crash, or killed by hand), its agents end. This decision was made explicit in review, after
   acceptance (see the note at the end).
   - **Windows:** the holder's kill-on-close job closes, and its agents end, as with the node's job today.
   - **Unix, with a node attached:** nothing tells a child its parent died, and the node holds copies of the PTY masters, so the
     terminals do not hang up by themselves. So the node watches its holder: the link closes, and the same pidfd or `kqueue` watch
     as decision 4. When the holder is gone, the node:
     - closes its copies of the masters, so each session gets the kernel's hangup (`SIGHUP`) once no copy is left;
     - **lists each agent's group members first**: every process whose process group is the agent's, found on Linux through
       `/proc` and on macOS with `proc_listpids(PROC_PGRP_ONLY)`, each recorded with its pid and start time;
     - sends `SIGTERM` to each recorded member, then 5 s later `SIGKILL` to each one still running.

     Signals go to each recorded member by its pid after its start time is checked again, never to the group id. So a member that
     outlives its leader is still ended, and a group id reused by someone else is never signalled. An agent's group is found from
     its leader as ADR-0060's ledger identifies it (pid, start time, boot). A leader that is not the recorded process yields no
     members.
   - **With no node attached, Linux and macOS:** nothing is guaranteed to end every process.
     - On Linux the holder starts each agent's first process with `PR_SET_PDEATHSIG(SIGHUP)`. Only that process is told; it can
       ignore the signal, and its children do not inherit it.
     - On both systems, the kernel's hangup on the last master reaches the terminal's foreground process group.
     - A process that ignores `SIGHUP`, or runs outside that group, can keep running. The next node lists the agent's group members
       as above, reports the agent `still_running` (ADR-0060) while any member runs, and can stop them.

     This is a v1 limit (Consequences). A crash-proof end on Linux (a cgroup per agent) is open question 6.
   - **Resume** (ADR-0060 and its Amendment A) then brings the conversation back, as after a reboot.
9. **The ledger** records which agents are held, and by which holder (pid and start time). A node that starts and finds its holder
   alive attaches instead of reporting the agents as interrupted. Only agents whose holder is gone are interrupted.
   (t-13472: a holder that is alive but silent while the node starts hands nothing over; its agents show as interrupted, still running.
   When it answers later, the node leaves it and them alone and runs new agents itself, and its next start takes them up. Before, the
   next start of an agent ended them.)

## Alternatives considered
- **ADR-0075's exec in place, Unix only.** It keeps agents across an update, but not across a crash or a stop, and it does nothing
  for Windows. With a holder, an update is an ordinary stop and start.
- **tmux, screen or WSL as the holder.** They are not on Windows, they are an outside dependency with their own versions and
  security, and they put every byte through their own terminal emulation.
- **The holder relays every byte.** That is simpler, but it adds an IPC hop for every terminal byte and every key on the hot path
  (ADR-0022). Handing over the pipe ends avoids that while the node is attached.
- **Only resume.** That is what exists today: the conversation survives, the process, its screen and its work in flight do not.

## Consequences
- **`agora-platform`:**
  - Windows: pseudoconsole and job creation callable from the holder, `DuplicateHandle` into the node, breakaway start, and a
    cancellable read of a pipe.
  - Unix: PTY masters passed by `SCM_RIGHTS`, a session of its own, and a pidfd or `kqueue` watch of the node.
- **`agora-node`:**
  - the spawner and supervisor start, signal and wait for agents through the holder;
  - "interrupted" holds only for agents whose holder is gone;
  - attach on start.
- **`crates/agora`:** `agora hold`, the supervisor starting the holder before the node, `agora down` and `agora status` wording, and
  `agora update` refusing to replace a holder that holds agents.
- **ADR-0075:** decision 9 is superseded for Windows. Whether decisions 1–6 (exec in place on Unix) are still worth building is open
  question 1.
- **Performance:**
  - attached, the hot path is unchanged (the same pipes, read by the node);
  - detached, one reader thread per terminal in the holder.

  A benchmark (ADR-0022) checks that attach adds nothing per byte, and measures the time to reattach 16 agents.
- **Tests with `agora-fake-agent` on Linux, macOS and Windows:**
  - kill the node: the agent's pid is unchanged and its terminal answers after reattach;
  - output written while detached arrives after reattach;
  - `agora down` keeps agents and `agora down --agents` stops them;
  - a second node is refused while one is attached;
  - a confined agent cannot open the holder's endpoint;
  - a holder version mismatch changes nothing;
  - `agora down` and then a start: a quiet shell's screen comes back from the snapshot, and the cursor position, text attributes
    and modes it set carry over too;
  - output written between the node's last read and its exit reaches the next node;
  - an agent that ends while no node is attached: its exit status and output reach the next node, and only then does the holder end;
  - kill the holder:
    - on Windows the agents end;
    - on Linux and macOS with a node attached, the node ends every recorded member of each agent's group, including one that
      outlived its leader, and never signals a group the ledger does not identify;
    - with no node attached, an agent whose first process ignores `SIGHUP` is reported `still_running` by the next node, which
      can stop it.
- **v1 limits:**
  - after a node *crash*, a quiet terminal's screen is blank until the agent writes again; its process is untouched (decision 4);
  - with no node attached when the holder dies on Linux or macOS, a process that ignores `SIGHUP` can survive until the next node
    stops it (decision 8).
- **Threat model:** a row for the holder (decision 6).

## Open questions for the maintainer
1. **Unix:** should the holder replace ADR-0075's exec in place (one mechanism everywhere, proposed), or should both be built?
   Answered 2026-11-30 (the maintainer, in the merger chat: "evet", answering the recommendation list): the holder replaces it; ADR-0075's exec in place is closed.
2. **Stopping:** should plain `agora down` keep agents running (proposed), with `agora down --agents` stopping them too? Or the
   other way round?
3. **Buffer:** 1 MB per terminal while no node is attached (proposed), or more?
4. **Order:** this touches `agora-platform`, `agora-node` and `crates/agora` on three systems. Proposed: Windows first (where agents
   die today), after the easy-setup work that holds those crates now.
5. **A screen that survives a crash** (added in review, after acceptance): should the node also hand the holder a screen snapshot
   every few seconds while attached, so that a quiet terminal's screen survives a node crash too? Proposed: later, after a
   benchmark (ADR-0022), since it costs a snapshot per terminal every few seconds.
6. **A crash-proof end on Linux** (added in review, after acceptance): should each agent run in a cgroup of its own, so that a
   holder dying with no node attached still ends every process (`cgroup.kill`)? Proposed: later. It needs a delegated cgroup
   (systemd user slice), which not every Linux machine gives a user. macOS has no equivalent.

**Note on the review changes (CodeRabbit on #616, two rounds, after acceptance):** these fill gaps the review found:
- decision 2: the holder keeps an ended agent's status and output until a node takes them;
- decision 4: the quiet-screen rule, the read order and the full VT state on a clean stop;
- decision 8: the per-system outcome, members that outlive their leader, and the no-node limit;
- the matching tests, the v1 limits, and questions 5 and 6.

None of them changes a decision the maintainer accepted. **Confirmed 2026-11-16 by the maintainer's own message in the merger chat: "ADR-0079'daki inceleme eklerini onaylıyorum"** (the review additions to decisions 2, 4 and 8, the tests and limits, and the proposed answers to questions 5 and 6: later).

## Amendment A: a damaged or missing ledger does not cost the running agents (2026-12-24)

Status: Accepted 2026-12-25 (the maintainer, in agent-305's window). Built (t-15506); see the notes at the end of this amendment.

Decision 9 lets a starting node take up exactly the agents its ledger names, and decision 4 ends every other held agent, because nobody
would read or answer it. So one damaged `data/sessions/ledger.json` ends every agent of the machine at the node's next start, and its
chat agents can no longer be resumed. Shown on the 0.3.99 release build on Windows with fake agents.

**How likely.** Agora's own writes do not leave a damaged file: each is a new file, synced and renamed over the old one, so a power loss
or a full disk leaves the old file or the new one, whole. A file that cannot be read at the moment (locked by a scanner) is an error, and
the node does not start; the agents stay with the holder. What is left is a file changed by a failing disk, another program or a hand
edit, and a file that is **gone** (a scanner's quarantine, a clean-up), for which the node today starts an empty ledger. Rare, but the
loss is everything that runs.

**Decision.**

1. **A second copy**, `data/sessions/ledger-last.json`, private and written like the ledger itself, right after the ledger was written:
   - when an agent starts, when a stop is asked for, when an agent is forgotten, and when the node stops cleanly (so an update's down and
     up always has a fresh one);
   - else when the ledger was written and the copy is older than five minutes.

   None of these is on a hot path. The cost is one more small synced write each time.
2. **When it is used.** Only when `ledger.json` was read and is not a ledger, or is missing while the copy is there. A ledger that reads
   is always the one that counts. The damaged file is set aside as today. A copy that does not read either: as today.
3. **What counts from it.** An agent is taken up from the copy only when all that decision 9 asks for holds **and** the copy names the
   very process the holder reports: the same pid, start time and boot. Today a terminal agent is matched by its id and its holder, which
   is enough for a ledger that is up to date and not for a copy. So these are **not** taken up, and end as today:
   - one that was started again since, under the same id (another process);
   - one whose entry names no process;
   - one a stop was asked for.
4. **Ids.** The next agent id is above every id of the copy and above any the node can have given until now, as for a damaged ledger today.
5. **Nothing is removed on its word.** After such a start the node does not count its ledger as complete, also when the file was missing
   and no damaged one lies beside it, so no clean-up takes an agent it does not know for a forgotten one.
6. **The version rule.** `version` in the ledger is 1 since the first build. A node that meets a newer one sets the file aside, and its copy
   too, so a step back after a raised version would end all agents. It is raised only together with a way back: the older format is still
   written beside it for as long as a release that reads only that one can be put back.

**What may be old in the copy.** Launch mode and confinement belong to one run, so the same process has the same ones. The session id, a
conversation that moved and the last state may be up to five minutes old: the terminal and its process are the right ones, and at worst
a later Resume offers the conversation before. A structured agent is bound to its run already (t-9709). Entries that had aged out may
come back once and are removed again.

A **start grant withdrawn since** is read from the grants' own file and should therefore still count as withdrawn. That is to be shown by a
test before this is built further. If it does not hold, an entry with a start grant is not taken up from the copy.

**What is still lost.** Agents in a copy that is damaged or missing as well, and an agent whose start was cut off between the two writes.

**Beginning anew on purpose.** Someone who removes only `ledger.json` gets their agents back from the copy. To begin anew: stop the agents
and the node (`agora down --agents`), then remove both files. The manual's page on files says so once this is built.

**Not chosen.** Leaving unknown agents running in the holder: nobody could see, answer or stop them, which decision 4 prevents. Telling
the person in the window what happened needs new words and perhaps a schema field; the node's log says it, and the rest is a step of its
own.

**Tests.** A damaged ledger and a missing one, with a terminal agent and a chat agent running: both are the same process after the start,
and a stopped chat agent can still be resumed. A stop asked for before a crash; the same id with a new process; a forgotten agent; a
withdrawn start grant; both files damaged; a clean-up that removes nothing afterwards. On all three systems.

**Notes from the build** (t-15506); none changes a decision.

- The copy is written at once whenever a write of the ledger changed which process an agent is, its holder, its run, or whether its stop was
  asked for or done. That is decision 1's list, and it also covers an agent's own end. A copy that cannot be written stops nothing: the log
  says it once and it is tried again.
- An entry read from the copy says so in the ledger (`from_copy`) until its agent is taken up or started again. A node that ends before it
  took the agents up therefore leaves decision 3's condition in force for the next one.
- A ledger made from a copy says `"partial": true` from then on, so decision 5 holds at every later start too, not only at the first. Only the
  sweeps that need a whole ledger stay off; an agent known to have ended is cleaned up as before.
- t-19518: a start that finds the ledger lost notes the boot in it (`lost_boot`). What is kept under an agent the ledger does not list is
  left alone within that boot, since that agent may run on in a keeper that did not answer, and is swept as usual after it.
- A withdrawn start grant still counts as withdrawn (`start_grants.rs`, a test of its own), so such an entry is taken up like any other.
- `version` in both files is still 1.

## Amendment B: a new holder starts beside an old one (2026-12-25)

Status: Accepted 2026-12-25 (the maintainer's yes, relayed by agent-305, told of the risk of going back to an earlier version by hand;
agent-305 read this text). Built with t-15499.

**The problem.** Decision 7 takes a new holder version only when no agent runs. The holder does end with its last agent, and the next start
makes one from the program in place; but every new agent goes into the holder that runs, so on a machine that always has an agent the
old holder never ends. Its agents, and every new one, then miss what a later link version brought: below version 9 an agent that runs
through a restart of the node no longer reports its own state. The one way out is `agora down --agents`, which ends every agent, and a
person has to know it.

**Decision.**

1. **Two places.** A home has two places for a holder: `run/`, as today, and `run/2/`, with the same files (socket, key, `hold.pid`,
   `hold.link`) and the same rights. Each holder has its own key and proof (ADR-0137) and admits only the node with the role lock, as
   today. No frame of the link changes, and an old holder is not asked for anything new. A Unix socket's path may have at most 104
   bytes on macOS (108 on Linux): when the longer one does not fit there is no second place, and agents start in the holder that runs, as
   today. No start is refused for it.
2. **Where an agent starts.** A holder is *current* when it speaks the newest link version this node speaks. A new agent, and one that is
   resumed or restarted, goes to the current holder; when there is none and a place is free, one is started there, `run/` first. An older
   holder gets no new agent. It ends with its last one, as today, and its place is free again. No agent is moved or ended for this.
   The choice is made under one lock, so two starts at once make one new holder. A holder that is just ending with its last agent is
   given no new one: the start then takes the next choice, once.
3. **Not while the update can be put back.** Until the node has said that it started (`run/node.version`), its supervisor may put the
   previous program back by itself. Until two seconds after that (the supervisor looks ten times a second) new agents go to the holder
   that runs, as today. The node goes by its own note, so a supervisor from an earlier version, which goes on over the update, will do.
4. **The node's start** takes up the agents of both places. The ledger already names each agent's holder by pid and start time, so an
   agent is taken up only from the holder that has it. What a node does not take up is ended as today, judged for each holder alone.
5. **One holder in trouble is not the other's.** A late answer (ADR-0202) or a failed link counts for that holder and its agents: when the
   old one is late, agents still start in the new one. *Note, 2026-12-25 (agent-305's review of t-15499):* an agent that was in a holder
   whose link failed, its process running on, starts again only once that holder was taken again and ended its copy; the others do not
   wait for it ([holder-link.md](../specs/holder-link.md)).

**A third version while both places are in use.** No third place is made. New agents go to the holder with the newest link version of the
two, as they do today with the only one, and doctor and the window go on saying that it is older. When either holder ends with its
last agent, a current one is started in its place at the next start.

**Going back to an earlier version by hand.** An earlier version knows `run/` only.

- The agents in `run/2/` keep running in their holder, which reads their terminals as it does whenever no node is attached. The earlier
  version does not see that holder, so it ends nothing in it.
- It shows them as interrupted with their process still running, and refuses to resume one (`agent.still_running`, ADR-0060) or to forget
  one while the process it recorded (pid, start time, boot) runs. So a conversation is not started twice. This rests on the ledger's
  line, which the current version writes as before.
- **Tried with the released 0.3.101** (Linux, 2026-12-25; a scratch home, two chat agents and a terminal agent of `agora-fake-agent` and a
  shell, their holder's files moved to `run/2/` between two nodes). Its start, twice, ended none of them and gave none of their ids
  away; `resume = auto` for their kinds and folder tried both chat agents and was refused (`agent.still_running`), as was a resume by
  hand; a new agent got a holder in `run/` and an id of its own. A stop by hand ended the one agent it named, which could then be
  resumed. Tried again with the build itself, a keeper of link version 8 in `run/` and one of 9 in `run/2/`, two agents each: the same;
  0.3.101's `agora down --agents` ended the two in `run/` and left the other two, and the new version's ended those.
  *macOS and Windows, the same day:* a keeper of the released 0.3.92 (link version 8) in `run/` and one of the build in `run/2/`, two agents
  each (terminal agents on macOS; terminal agents, then a terminal and a chat agent on Windows), 0.3.101 in between, and a node killed instead
  of stopped, 0.3.101's on both systems and the build's on Windows: the same, with every agent's process unchanged throughout. Not tried:
  `agora update` itself between these versions, and the desktop app.
- Until the current version is back, nobody can type to them from Agora, and that version's `agora down --agents` does not end them (a
  stop of the single agent does). The current version, once back, takes them up again.
- It happens only when a person asks for it: `agora update --version` with an earlier version, or a program put in place by hand. The
  command says, before it changes anything, how many agents run in `run/2/`, that the earlier version cannot open their terminals or end them all, and
  that installing the current one again brings them back. Doctor counts them too. That holder ends with its last agent and a new one
  prefers `run/`, so the state passes; how long that takes depends on the agents.

**`agora down --agents` with two holders.** Each place is proved alone, as the one is today: the holder by the pid and start time in its own
`hold.pid`, checked again right before the signal (a pidfd on Linux); a holder that never answers by ADR-0202 decision 2, where only the
agents whose ledger line names that very holder are ended, each proved by its own process. A place whose holder cannot be proved is
named and left alone, the other one is still ended, and the exit code is 1. `agora down` and `agora status` count the agents of both,
and doctor names each holder that is older.

**Cost.** One more small process while old agents run out. Nothing on a machine whose holder is current.

**Alternatives.** *Only saying it* (slice 1 of t-15499 does): the person still has to end every agent. *Moving an agent to the new holder*: the
holder is the parent of its agents and has their exit status, and Windows cannot hand over a pseudoconsole. *Two holders on one socket*: an
earlier version would reach either, by chance.

**Tests.** On all three systems, with a holder that speaks an older link version: a new agent starts beside it and both sets answer; the
old holder ends with its last agent and no agent changes its process; a restarted node takes up both sets; no second holder before
the release is recorded as started; two starts at once make one; a start while the old holder ends with its last agent; a home whose path is
too long for the second socket; a third version starts none; an old holder that is stopped (`SIGSTOP`) does not hold up a start;
`agora down --agents` with one holder silent, and with one that cannot be proved; and the last released program started on a home with
both places: it ends nothing, resumes nothing that runs, and the current one takes everything up after it.

## Status of the build (2026-12-13, t-6778)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- The holder is built on all three systems: Linux and macOS (`agora-platform/src/unixhold.rs`), and Windows (`winhold.rs`, `e996d5dc6`; its structured agents on pipes, `9c36948f8`, ADR-0093 step 3). The earlier "Built" line above names only the Linux service unit.
- Decision 5 (a node that does not speak the holder's version does not attach) holds, but the link is negotiated now, not one fixed version: a node speaks the newest version the holder does, of 1 to 5 (`LINK_VERSION*` in `crates/agora-node/src/holder_link.rs`: pipe agents 2, ADR-0093; the holder's proof 3, ADR-0137; a login passed on a descriptor 4, ADR-0162; terminal agents 5).
- Open question 6 (a crash-proof end on Linux): each agent runs in a systemd scope of its own on Linux (`a3c5aaea8`, `in_own_scope` in `crates/agora-platform/src/linux.rs`). Whether those scopes end an agent when the holder dies with no node attached is not verified here, so the question stays open.
- Open question 6, in part (t-11702, 2026-12-20): a person's stop now ends what is left in the agent's own Linux scope, not only its
  process group. A helper that left the group (setsid, a double fork) stays in the scope the node named for the agent; after the stop and
  two seconds' grace the scope's `cgroup.kill` ends it (`systemctl --user kill` where the kernel has none). What a person may notice:
  anything the agent started that is still in its scope, such as a dev server started with `setsid` or `nohup` that the person hoped
  to keep, now ends with the stop; a process started in a unit of its own (`systemd-run --user`, a container) is not touched. Only the scope named
  `agora-<that agent>-…` under the user's own manager is touched, and only on a stop: a node that detaches its held agents, and an agent
  that ended by itself, are not. Windows already ends the agent's whole job; macOS has no scope, so a helper that left the tree there
  is still not found. Whether a scope ends its agent when the holder dies with no node attached stays open.
- Shared helpers (t-11976). The Linux cleanup above is the default. A kind with `[process] end_own_scope = false` skips
  the final scope cleanup while shared helpers move to independent ownership outside the agent's scope. A stop still ends
  the agent normally, including its whole job on Windows.
- The same for structured agents (t-11732, 2026-12-20): an adapter the node does not confine now starts in a scope of its own too
  (`agora-<agent>-…`, by the node or its holder), so memory pressure ends that agent alone and a stop ends what is left in its scope
  after the same grace. Its clean environment gets the two variables `systemd-run --user` needs to reach the user's manager
  (`XDG_RUNTIME_DIR`, `DBUS_SESSION_BUS_ADDRESS`). Decided: an unconfined adapter's own environment, and its tools', now carries these
  two names, since `systemd-run --scope` runs the adapter in place with its own environment. Neither is a secret, and it is no new
  power: an unconfined process of the user reaches the same runtime folder and bus at their usual paths, and a terminal agent already
  had both. A confined adapter stays outside a scope and gets neither, as a confined terminal agent does. Checked with an adapter
  started through the holder too (`hold_node_pipes`): the pid the holder reports is the one in the scope, so the stop finds it.
  A scoped adapter start whose process failed before its session opened (`systemd-run` failing when the user manager went away
  after the node checked it) makes the node check the scopes at once, there on the start's failure path; only when they no longer
  work is the start tried once more outside a scope in the same call (t-11854), so the person's start does not fail where a terminal
  agent's would have been restarted. When they work the failure was the adapter's own, and it is not started a second time (a
  second start may repeat what it did: a prompt, a file, a token's use); a start that was never in a scope is never tried twice.
  The check runs the helper the node's way (t-11894): its own environment, no unit name. A start differs from it only where the
  adapter's own environment (its manifest's, its secrets) sets `XDG_RUNTIME_DIR` or `DBUS_SESSION_BUS_ADDRESS`, which the node then
  does not replace; the unit name is always valid and new (agent ids are `agent-N`, and the name carries the time, the node's pid and
  a count), and an adapter's scope has no properties. So such an adapter is not put in a scope at all
  (`agora_platform::OWN_SCOPE_VARIABLES`): whether its way reaches the manager is not known, and a check made the node's way would
  take its failure for the adapter's own at every start. No shipped kind sets either variable. A terminal agent follows the same
  rule (t-11894's terminal half): its scope is decided last in its launch (`plan_terminal_once`), once its environment (its kind's,
  its start's, its logins) is made, and one that sets either variable is not put in a scope, else a start failing there would be
  restarted in a scope again and again, the check saying yes each time.

## Amendment C: a second copy that names no process yet (2026-12-25)

Status: Accepted 2026-12-25 (the maintainer's answer to agent-305's question, whether Agora should also look at its own start record when the
second list does not say which program a just started agent is: "Evet, baksın"). Built with 0.3.102.

**The problem.** Amendment A decision 3 ends an agent whose entry in the second copy names no process. On Linux with a user manager an
agent starts through its scope's helper (`systemd-run`), which becomes the agent's program in place a moment later. Until then the node
writes the agent's holder and leaves its process to the next turn of its loop. A node that stops in that moment leaves both files without
the process. The list itself is enough to take the agent up; if it is then damaged or gone, the copy is not, and the agent that had just
started was ended. Found by ci.yml before 0.3.102, and repeated at will with a slow `systemd-run`.

**Decision.** For an entry of the copy that names no process (whether it names its holder already, or neither holder nor process), and only
then, the node asks its own spawn record (`spawned-processes.json`), where each start writes its process before it is answered. When a row of that agent holds the same pid, start
time and boot as the process the holder reports, read now, the agent is taken up. Without such a row it ends, as Amendment A says. An entry
that names a process is judged by it alone. One a stop was asked for, or one of another holder, still ends.

The proof stays the one Amendment A asks for, the very process; only where it is read from is new for this case. The log says of each agent
a start ends why it was not taken up.

**When a row goes (t-15661).** A row of the spawn record goes only once a second copy that was written names the same pid, start time
and boot, never on what the ledger holds in memory: a full disk that refuses the copy keeps the row, and a later stop with a damaged
list still finds it. The rows of agents a start took up stay as well, until such a copy names them. A copy that failed, or one that
names an older process, proves nothing, and a failed copy never stops a start. The rule above is not widened: a row is read only for an
entry that names no process.

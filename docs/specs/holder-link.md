# The holder link (ADR-0079 decision 5)

Status: built for Unix in W2 step 1 (`crates/agora-node/src/holder_link.rs`, the server in `crates/agora/src/hold.rs`) and used by the node in
W2 step 2 (`crates/agora-node/src/holder.rs`, see "How the node uses it" below). Windows (M2.6) uses the same frames over a named pipe,
with a held terminal handed over inside the frame ("Terminals inside the frame" below).

The link is **private to Agora**: a node and its own terminal holder (`agora hold`) talk over it on one machine. It is not a protocol message
(`schema/` is for the wire between nodes, hubs and windows), and nothing outside this machine speaks it. It is versioned, small and has
golden fixtures (`crates/agora-node/tests/fixtures/holder-link/*.hex`, one frame's payload each; a fixture is added, never edited).

## Endpoint and who may connect
- A unix socket `<home>/run/hold.sock`, mode `0600`, in the `run` folder (`0700`). Windows: a named pipe with the owner-only descriptor.
- The holder reads who connected from the kernel (`SO_PEERCRED` on Linux, `getpeereid` and `LOCAL_PEERPID` on macOS): the peer must be
  the same user, and either its pid is the pid in `<home>/run/node.lock` (ADR-0062 item 8) with the lock's start time, read now, or
  (step 2) it is a **direct child of the live lock holder named `agora`**. The lock names the node's *supervisor*, which runs the node
  as its only child, so the real node is the second case. An agent is never a direct child of the lock holder (the node's or the
  holder's child), so no agent is admitted by it; the name only keeps a lock held by something else from admitting what it started.
  Any other peer is closed without an answer and without reading a byte from it.
- One node at a time. A second connection while one is attached is answered `Refused(Busy)`; one whose process ended has lost its place.

## Frames
`length: u32 BE` (of what follows, 1 to 4 MiB), then `tag: u8` and the body. Integers are big-endian; text is `u32` length and UTF-8; an
option is a flag byte (`0`/`1`) and the value; a list is a `u32` count (never more than the bytes left) and the items. A frame with
bytes left over, an unknown tag or a cut field is refused (`Malformed`) and the link is closed.

**Frozen for every version:** the frame, `Hello` (tag 1: `version: u16`) and `Refused` (tag 65: `code: u8`, `holder_version: u16`), so two
builds can always tell each other that they differ. A message changes only by a new tag.

Node to holder: `Hello`(1), `Attach`(2), `Start`(3: agent, argv, cwd, env, env_remove, cols, rows, cpu_seconds, memory_bytes),
`Resize`(4), `Signal`(5: interrupt, terminate, kill, hangup), `Stop`(6: `force` is `SIGKILL`, else `SIGTERM`, to the agent's group),
`List`(7), `Release`(8).
Holder to node: `HelloOk`(64: version, holder pid, holder start time), `Refused`(65), `Ok`(66), `Started`(67), `Agents`(68),
`Terminal`(69: agent, pid, state, buffer-dropped flag, buffer), `AttachDone`(70: count).

## Order
1. `Hello`. A different version is `Refused(VersionMismatch)` and changes nothing: the node does not attach; it restarts the holder only
   when no agent runs, and otherwise reports the agents as running in an older holder (decision 5).
2. `List` may come at once. Everything else but `Attach` is `Refused(NotAttached)` until `Attach`.
3. `Attach`: for each agent the holder **first ends its own read** (it waits for the reader thread), then sends one `Terminal` frame
   with the PTY master attached (`SCM_RIGHTS`) for a running agent, and `AttachDone`. A running agent's buffer is forgotten **only after
   its frame was sent**, so a link that breaks mid-way loses nothing (what was sent into a socket nobody reads is the one unavoidable
   loss); an ended agent's status and buffer are sent without a terminal and **kept** until the node sends `Release` (it may die
   between the two). Terminals are never read by the holder while a node is attached, and it never writes to them.
4. `Start` returns `Started` with the new terminal attached. The launch is the node's: the holder adds and widens nothing. An agent id
   that is empty or longer than `MAX_AGENT_ID` (256 bytes) is `Refused(BadRequest)` and nothing starts (#929), so every reply that names
   an agent fits a frame (below, "Limits of the holder itself"). A holder that already keeps `MAX_HELD_AGENTS` agents (15,251, terminal
   and pipe agents together) answers a `Start` or `StartPipe` for a new id `Refused(Failed)` and starts nothing (#983). (The
   confinement a node builds is not carried yet; a later step adds it as a new tag.) `Refused` is frozen and carries no reason, so a
   start refused with `Failed` is logged on the holder's stderr (`run/hold.log` when a node started it; an operational line, not shown
   to a person): the agent id, the step that failed (full; the terminal or the program; the copy of the terminal for the node), the
   error's kind and number, and whether the program (and the folder, when one was asked for) exists at that moment. The program's
   arguments and the environment are never logged.
5. **The holder reads a terminal only once the node's process has ended** (a pidfd on Linux, `kqueue` on macOS, else the start time): it
   then reads each terminal into a 1 MiB buffer (oldest dropped first), so no agent blocks on a full terminal. A link that drops while
   the node's process still runs does **not** start the reads: the node still holds its own copy of each master and reads it itself,
   and a terminal two processes read cannot be read without blocking (the master is shared by `dup`, so the holder cannot make its
   copy non-blocking without making the node's one non-blocking too). The holder watches that process and starts reading when it
   ends; a node that comes back first (same process or another that holds the lock) simply attaches, and no byte is read twice.
   A node that drops the link and stops reading its terminals while it lives lets the agents fill them, as a node does today.
   One exception, for an agent being **ended** (a `Stop` was sent, or the holder itself was told to end) that is still not reaped 200 ms later: no node read its terminal
   (a start whose answer was lost, or a node that stopped reading), and on macOS a process that exits with unread terminal output stays
   in the exiting state until that output is read. The holder then reads what waits in that terminal (non-blocking, into the agent's
   bounded buffer) so the agent can exit. It never does this while a node whose link dropped still runs (that node may read it), nor
   for an agent that was not asked to end, nor within the grace: a node that reads its terminal lets an ending agent go by itself.
   A holder that has killed an agent and waits for it does read, whoever else may (F517804): what comes is thrown away, and on macOS the
   agent could not end otherwise. It waits at most 5 s; one that has not ended by then is collected later, on a thread of its own.
   The wait was seen on a real Mac (#776). From the XNU source, and measured on a Mac (2026-11-26: kept when read 0.5 s after, gone at 0.7 s), it is bounded at the **last** close of the
   terminal's program side (no other process of the agent keeps it open): output still unread 0.6 s after that close is discarded
   (`ptsclose` drains with a 60-tick timeout, then flushes), where Linux keeps it readable on the master (tested). So on macOS, what an
   agent wrote last before it ended is kept only when someone reads the terminal within that time: its node, or the holder, which
   starts reading a tick (50 ms) after it sees the node's process end.
6. `Release` of an ended agent forgets it. A holder that held agents and has none left ends (decision 2).

A running agent gets `SIGHUP` when the holder dies (Linux `PR_SET_PDEATHSIG` on its first process; the kernel's hangup on the last
master) and nothing guarantees more: decision 8.

A terminal is read in exact sizes (the length, then the payload), so the descriptor sent with a frame's first byte is never taken for the
next frame's.

## Limits of the holder itself
- Connections are checked and closed (a peer that is not the lock holder gets no answer and no read) at most 16 per pass of the holder's
  loop, and the node is served first in every pass, so a flood of connections from the same user slows the node by those checks at
  most. A peer that is the lock holder and starts a frame then stalls holds the holder for up to `FRAME_TIMEOUT` (5 s): once a frame
  has begun each receive waits at most `WRITE_SLICE` (1 s) or what is left of the 5 s, and a frame whose last bytes come later is
  refused (tested, also when the receive that completes the frame returns after the deadline: the read's clock is given, #1089); sends have a write timeout of the same length, so a node that never reads cannot hang the holder.
- **Agent ids** are at most `MAX_AGENT_ID` (256 bytes; the node's own are `agent-<n>`, at most 26), refused on `Start` and `StartPipe`
  (#929). Before, an id of a few MiB still fitted its `Start`, but every later `Attach` reply (the id and up to 1 MiB of buffer) was
  larger than `MAX_FRAME`: the holder could not send it and dropped the node on every try. With the bound a `Terminal` frame (one id and
  the whole 1 MiB buffer) and a `PipeData` frame (one id and everything kept) always fit (checked at compile time and tested), and one
  agent costs at most `MAX_LIST_ENTRY` (275 bytes) in `List`.
- **The number of agents** is at most `MAX_HELD_AGENTS`, as many as one `List` reply (one frame naming every agent) can carry:
  `(MAX_FRAME - 5) / MAX_LIST_ENTRY`, 15,251 (#983; checked at compile time and tested). Every agent the holder keeps counts: terminal
  and pipe agents, running ones and ended ones not yet released (`Release` frees the place). A `Start` or `StartPipe` for a new id
  past it is `Refused(Failed)` before anything starts (an id it already keeps is still `AgentExists`), so `List` is never larger than
  a frame and is not paged. Before, nothing bounded the count: a holder holding more could not send `List` (`write_frame` refuses a
  frame larger than `MAX_FRAME`) and dropped the node on every try. The bound is far past what a machine runs (every terminal agent
  is a PTY, every pipe agent two threads of the holder).
- A holder agent starts with **exactly** the environment in `Start` (the holder runs it with an empty environment plus that list, and a
  default `TERM`, on Unix and on Windows; the holder's own environment is a stale snapshot of whoever started it and is never passed on). `env_remove` is therefore redundant for
  the holder and kept only for the format.
- The terminal master, the listener, the wake pipe, the lock files and the pidfd are all close-on-exec; an agent sees none of them
  (tested with an agent that lists its own descriptors). Neither does it see what the **holder was handed at its start** (a pipe of its
  starter, a log): `agora hold` closes every descriptor but 0, 1 and 2 first thing, and the child of each started agent marks all of
  them but 0, 1 and 2 close-on-exec before `exec` (marked, not closed, so the pipe std uses to report a failed `exec` still works).
  Both are tested, the first with a holder started with extra non-close-on-exec descriptors.
- A write to a node that does not read gives up after `FRAME_TIMEOUT` (5 s in all, each blocked send waits `WRITE_SLICE`, 1 s, or what
  is left of the 5 s when that is less, and is given at most 2 KiB, one kernel buffer even at the smallest `SO_SNDBUF`, so it
  waits only once). `write_frame` sets the stream's write timeout to `WRITE_SLICE` itself, so the bound holds whatever the caller set (none, or a longer one; tested). In the frame's last two `WRITE_SLICE`s a send is first waited for with `LocalStream::wait_writable` (`poll(2)` on Unix, rounded up to a millisecond, at most a slice and what is left), so the frame ends at `FRAME_TIMEOUT` and not when a late socket timer fires after it (a 1 s send timeout fired 24-27 ms late on Linux; the late-timer case is reasoned, not reproduced by a test); earlier sends are not polled, since `poll` reports room only once three quarters of the buffer are free and that halves a large frame's rate. On Windows the pipe is not polled (the call returns at once); the write timeout bounds each send instead: a pending pipe write is cancelled at it, and while a timeout is set a send writes at most 16 KiB, because only a write no larger than the pipe's buffer is sure to have sent nothing when cancelled (measured, #1089; a larger one can be partly taken and still report 0). A receive on a stream whose peer has already shut the connection (macOS refuses a new read timeout with `EINVAL`) goes on without the timeout, decided in `LocalStream::set_read_timeout_or_closed`, which takes `EINVAL` for that case only when `poll(2)` shows the stream hung up; every other failure of that call, and `EINVAL` on a stream still open, fails the read. The holder drops that node: a node that stops reading, or takes a frame bit by bit, cannot hang it (tested).
- `agora hold` refuses to start (it exits 1, `hold-failed`) when it cannot become a session leader (`setsid` fails with `EPERM` in a
  process-group leader); it never runs on in its starter's session.

## How the node uses it (W2 step 2)
- **Where:** `agora_node::holder` (`HolderHub`, `HolderSession`), `Supervisor::launch_held`, `Supervisor::adopt_held`, and
  `agora_platform::held_pty` (the terminal of a held agent as a `Pty`). Unix and Windows (`agora_platform::HOLDER_BUILT`); elsewhere
  nothing here runs and the node runs its agents itself.
- **Stopping on Windows (M2.6):** a supervisor, a node and the holder hear a stop request there as they hear `SIGTERM` on Unix, so a
  planned stop is the clean stop of ADR-0104 O2 on every system. The request is an event named for the process: `Local\agora-stop-<pid>`,
  in this logon session's namespace, manual-reset, made once per process by `agora_platform::catch_stop_requests` with the owner-only
  descriptor of the holder's pipe (`D:P(A;;GA;;;OW)(A;;GA;;;SY)`: the owner and SYSTEM). `terminate_process` sets it when the process
  has one and ends the process with `TerminateProcess` when it has none. A thread waits on it, then sets `stop_requested` and passes
  the request on to the process `forward_stop_to` names (the supervisor's node), and `end_as_stopped` ends with code 1, what
  `TerminateProcess` gave, so a supervisor that was not asked itself starts its node again as it does after `SIGTERM` on Unix.
  `wait_unreaped` waits on the child's handle, so the pid a request is passed on to stays that child's.
  - Ctrl+C and Ctrl+Break in the process's console are the same request (t-19321). Their handler only marks it and returns, so
    nothing else in that console waits. For a node and a hub, a key within one second of the first request, by key or event, is that
    request again; a later one is left to Windows, which ends the process at once. A supervisor, `standby run` and the holder pass
    every key on and do not end by it. A process without a console, or started with Ctrl+C turned off, hears no key.
  - A confined agent's token is restricted to its own SID, `Everyone` and `Users` (t-817), never this
    user, so it cannot set the event, nor make one of that name before the process does: the session's `Local\` namespace lets none of
    those make objects in it (measured). Should such an event be there all the same, `terminate_process` never sets an event
    labelled below Medium, or one whose label it cannot read: it ends that process outright, as before. A process that cannot make its event, for any reason (the name taken by an event, a
    mutex or anything else, or an event it may not open), is not stopped from starting; it catches no request and is ended outright.
  - Tested: a process that catches requests is asked and ends by itself (`windows::stop_request_tests`); with a real confined token a
    thread can neither open a stop event to set it nor take any name in the session namespace (a mutex, an event only it may open, a
    stop event under another process's name), so each of those processes makes its own event and is asked through it
    (`winconfine::stop_event_tests`);
    `wait_unreaped` lasts as long as the child (`wait_unreaped.rs`); `agora down` keeps the usage the node was still gathering, and
    `agora down --agents` lets the holder end its agents and remove its file (`front_door.rs`, `hold_node.rs`).
  - Limits, plainly: a process of this user that is not confined can set the event, as it can end the process with `TerminateProcess`
    anyway; one that makes the event first under another process's name makes `agora down` wait its 10 s and report the stop failed.
    A confined agent can still take names ahead of processes that do not exist yet, which turns their stops back into kills (what every
    stop on Windows was before). `agora down` run from another logon session (an SSH session) finds no `Local\` event there and ends
    the process outright.
- **Waiting:** a start that needs the holder holds the supervisor while it connects (`Busy` for at most 1 s) and while a holder it
  started comes up (at most 3 s); when it cannot be had the node does not try again for 30 seconds. The supervision tick reads the
  holder's identity without waiting for a start.
- **Starting the holder:** by the first agent that needs one, never at the node's start (a node that starts nothing leaves no idle
  holder): `agora hold --home <home>` through `spawn_detached`, whose child calls `setsid` before `exec` (a start where `setsid` fails
  is an error and means "no holder here"; never `spawn_bound`). The node connects (retrying `Busy` for a few seconds, never reading it
  as a second node), sends `Attach` (a new holder has nothing to hand over), then `Start`. A holder that started but cannot be used (it
  does not admit this node, a different version) is sent `SIGTERM` and the node runs the agent itself; the node does not try again for
  30 seconds. `agora node run` only uses a holder when its own process would be admitted (the lock names it or its parent): otherwise
  a holder it started would refuse it and idle.
- **A new holder** tries for up to a second to listen while its socket is in use: a process forked from a holder that just ended keeps that
  holder's lock until it runs its own program (F518965). One that never had an agent and has had no node for 60 seconds ends by itself
  (F518966). One that had an agent stays, as ADR-0079 decides.
- **What goes through it:** only an agent the node does not confine (`cfg.sandbox` is `None`). A confined agent (Landlock, Seatbelt) is
  started by the node as before: the holder does not carry a confinement yet, and `Start` is unchanged. A start the holder refuses
  (`Failed`: the program is not there, or the holder is full; `AgentExists`) is the node's own start's to report: on `Failed` the node
  runs the agent itself, so an agent past `MAX_HELD_AGENTS` still starts, it just does not outlive the node.
- **Agent ids:** the node sends no id the holder would refuse (`holder_link::agent_id_fits`): an agent whose id is longer than
  `MAX_AGENT_ID` (none the node makes; a resumed agent keeps its id from the ledger, which takes up to 4 KiB) is run by the node itself, terminal or adapter, never refused.
- **Environment:** the node sends the complete environment `spawn` would have given the agent (its own, minus the removed names,
  plus the kind's and the node's additions). The link carries text: when a variable is not UTF-8 the agent is **not** started through
  the holder (the node runs it itself), never with a smaller environment than the node's own start gives it.
- **An ambiguous start:** when the link fails after a `Start` was sent, the holder may have started the agent. The node asks the holder
  (`List`) before anything else: an agent it has under that id is ended (stop, wait for the exit, `Release`) and only then is another
  start made, so two copies never run. If that cannot be settled and the holder's process is alive, the start fails; if the holder's
  process is gone the node starts again. When the link failed with anything but a reply that timed out (end of stream, a broken
  pipe, a reset, or `EPROTOTYPE`, which macOS can give for a send to a socket whose peer is closing), the holder is given up to a second
  for its process to end, and the node goes on only once it has: a holder ends right after it answered the `Release` of its last agent, so
  the restart of an agent that crashed, whose end the node collected first, can meet a holder that is closing but has not exited yet.
  Once it has, the node starts a new holder and the restart succeeds (#951: before, that first restart failed and one crash cost two
  restarts from the give-up budget). The same applies to a pipe agent (below).
- **A link that failed while the holder runs on** (ADR-0079 Amendment B): the holder may still run every agent this node had there or asked
  it to start. None of those starts anywhere, in either holder or in the node, before that holder was taken again and its copy ended. The
  node takes it again on a thread of its own. A restart waits for it and spends no attempt; a start asked by a person waits up to three
  seconds and is then refused (`agent.keeper_late`). An agent that was never there does not wait for it while the other holder can take it.
- **After the start:** the node reads and writes the master it received itself; nothing passes through the holder per byte. Its copies
  of the master and of the link are close-on-exec. Resize and the foreground process use the master directly; a signal and the agent's
  end go over the link (`Signal`/`Stop`, `List` then `Release`). A terminal's exit is polled (the actor looks about once a second,
  idle or not, and at the end of the terminal), one `List` round trip each, put on a thread of its own: one question at a time per
  agent, and the actor waits at most 50 ms for the answer and otherwise takes it at its next look, so a holder that hangs never
  stalls the terminal's output.
- **When the node stops cleanly** (`Supervisor::shutdown`): each held terminal is let go (`PtyControl::detach`: its reader ends, its
  copy of the master closes, its drop no longer kills) and the link closes, so the next node attaches at once. Each subscription to a
  terminal let go ends with a close frame, never an exit (t-12083): a window told the process ended would never subscribe again, and
  kept its last screen with no output after the next node took the terminal up. When it is killed the
  kernel does the same, and the holder starts reading when the process has ended (item 5 above).
- **When the next node starts:** it attaches to the running holder before it calls anything interrupted. For each running agent whose
  ledger entry names this holder (pid and start time, written by the node's tick, `Entry::holder_pid`/`holder_started`) it restores the
  agent, builds its terminal from the master, feeds it what the holder buffered, then clears the interruption
  (`Ledger::reclaim`) before binding the inbox and registering the mesh endpoint at the same path. It nudges the size (one row
  less, then its own) so full-screen programs redraw where the screen did not come over whole (a whole one hears of no size).
  An exit confirmed before reclaim leaves the terminal agent interrupted and subject to the usual resume policy, while an exit
  confirmed after reclaim is an ordinary end. The ledger is written
  once, after the last agent (t-13860): a node that ends before that leaves them "interrupted", held by this holder, and the next node takes
  them up the same way. The mesh endpoint is made
  through the launch hook, so the hook is set before the agents are taken up (#906: it was set after, and a kept agent's socket was never
  served again, so its open `agora mesh stdio` bridge got `mesh.unavailable` for good). The new broker's ids (messages, tasks, leases,
  handoffs) start above every id an earlier run handed out (reserved on disk first, `MeshServer::reserve_ids`, see mesh-tools.md "Message ids"), so the
  `inbox` cursor the kept agent carried over still shows what arrives for it (#965: they started over at `m-1` and every new message,
  presence notice and message from another machine was hidden behind it). After the node's `NodeOnline` (which tells the hub
  that everything the node ran before is gone) and its `CheckoutDiscovered`, each agent taken up is said up again as a resync
  announcement says it: `AgentStarted`, `AgentStateChanged` (the state the ledger knew), `AgentSessionReported` when the ledger has a
  session, and `TerminalOpened` (`EventSink::agent_taken_up`, re-stated, so the ledger does not learn it again). Without them the hub, the
  window and the terminal client showed the kept agent finished (#907). `AgentStarted` carries the launch options the agent was started
  with and whether it acts without asking (ADR-0059), from the ledger (`Entry::launch_options`, `skips_permissions`, recorded from its
  first `AgentStarted`; `Supervisor::set_kept_launch`): it is the same process. An option this node's manifest marks as skipping, or no
  longer lists, counts as skipping too. The options' arguments are not known again, so a restart after a crash runs without them, as a
  resume does, and the restarted agent is shown without them. An agent that ended while no node was attached is released and
  stays interrupted (offered for resume); its status and output are not replayed.
  **Nothing is left attached and unread:** `Attach` made the holder stop reading each terminal and forget its buffer, and the node drops
  a master it does not take, so a running agent left like that would block on a full terminal for good. Every held agent the node does
  not take up (the ledger does not know it or names another holder, no project is known for it, or taking it up failed) is ended
  through the holder (stop, wait for the exit, `Release`). If one cannot be settled the holder is not used for new agents for 30
  seconds, and the next attempt ends it first. The same happens when a new session finds agents its own broken link left behind.
- **The project of a kept agent** (t-13820) is the one the ledger recorded when the agent started, in a picked folder as in a worktree the
  node made. The start reads no Git history for it: 14 folders read one after another held one machine's node up for more than two
  minutes, and a read that failed ended a running agent. So a folder whose project changed while the agent ran (`git init`, another
  `.agent-project.json`) keeps the agent in its old project until it is started again, where the full check runs (ADR-0052). Only a record
  that names no project is looked up at the start. Nor does the start ask whether the folder is there (t-13863): a running node ends no
  agent for a folder that went away, a drive not mounted yet answers like a deleted folder, and the project, which decides who may see the
  agent, is the recorded one either way. A new start in a folder that is not there is refused as before.
- **When the holder dies:** a terminal whose holder cannot be asked reports the agent's end with no status; the supervisor's
  restart rule then applies (a new holder is started on the next start, or the node runs it). The group-member listing of decision 8
  (`SIGTERM` then `SIGKILL` to every recorded member) is **not built**: the node closes its copies of the masters (the kernel's hangup)
  and nothing more.
- **Two holders (ADR-0079 Amendment B):** a home has two places, `run/` and `run/2/`, each with its own `hold.sock`, `hold.key`, `hold.pid`,
  `hold.link` and `hold.log` (the second holder is `agora hold second`). The node keeps a session per place (`HolderHub`). A new agent
  goes to a holder of the newest link version this node speaks; when none runs and a place is free, one is started there, `run/` first. An
  older holder gets no new agent and ends with its last one. A holder is started beside another only from two seconds after the node wrote
  `run/node.version`, so never while its supervisor may put the previous program back, and only where the second socket's path fits a
  Unix address. With an older holder in each place, new agents go to the newer of them. At the node's start each holder's agents are taken
  up or ended by the ledger's lines that name that holder. A late or failed holder counts for its own agents only. `agora down --agents`
  proves and ends each holder alone; the counts of `agora down` and `agora status` are of both.
- **`agora down`:** stops the node and hub as before; the holder keeps running. The holder writes `run/hold.pid` (`pid start agents`)
  whenever the number of running agents changes; `agora down` says how many keep running and `agora status` counts them while the
  node is down. `agora down --agents` sends the holder `SIGTERM`: it asks every agent's group to end, kills what remains after 3
  seconds, and ends. The front door opens the note beneath the home without following a link in place of `run` or `hold.pid`.
  The signal goes only to the process the note names by pid and start time (`agora_platform::terminate_if_started`:
  on Linux through a pidfd opened before the start time is compared, so a pid given to another process meanwhile is never signalled;
  elsewhere the check, then the signal), and `agora down` stops the node's lock holder the same way.
- **A holder that answers late (ADR-0202 decision 1):** when no byte of an answer came within 10 s the node keeps the link and remembers
  which answer it is owed (`LinkError::Late`, `HolderSession::late`). A thread of its own (`held-late`) waits for it; it never opens a
  second link. Every other request meanwhile is answered "late" at once and not sent, so there is never more than one owed answer. A
  start, resume or stop of a person is refused with `agent.keeper_late`; an automatic restart waits and spends no attempt; a helper that would end with its parent runs on and
  stays listed. A pause (ADR-0210) first asks the holder and says of an agent whose holder is late that it was not stopped; for a
  holder that goes silent between that question and the stop, the agent's end is owed and it counts as paused. No agent is
  run in the node because its holder is late. What the owed answer is about is settled when it comes, before the link is used again: the agent of
  a start or `Keep` (already reported as failed) is ended and released, the lines of a `PipeRead` go to the agent's reader before any
  later ones, and a `PipeWrite` counts as given or not. An end that could not be asked is then carried out, and the last window size sent. A pipe
  agent's reader and writer wait; a line whose answer is owed is never sent twice. The agents are lost only when the holder's process
  ended, the link closed or failed inside an answer, or the holder says it does not know them. A node that ends meanwhile closes the
  link; the next one takes the agents up, and ends a late start's agent, which no ledger line names. The request itself must have gone
  out: a frame that does not within 5 s still costs the link. So the node asks for 1 MiB of send buffer on its side when it connects
  (Unix), and a start with a large environment goes out whole to a holder that reads nothing.
- **A holder that never answers (ADR-0202 decision 2):** when it is still there 10 s after that signal, `agora down --agents` itself ends
  the agents the node's ledger names in this holder (`agora-node/src/keeper_end.rs`). An agent is proved by its recorded process (pid,
  start time, boot); its process group is listed first, each member is asked to end, and after 5 s each one still running is ended by
  force, checked again right before each signal and never by the group's number. The groups are read again after each round, for a
  process made in between. Then the holder is ended the same way. It names each agent it ended and each it could not prove, which it
  sends nothing (exit code 1); that one still loses its terminal as the holder ends (a hangup; on Windows its job ends it). Windows has no process groups: the agent's process, then the holder, whose job ends the rest. Nothing but
  the person's own command does this.
- **Known limits:** (1) a selected folder is checked to be in place right before and right after the start, but the holder changes
  into the *path*, not into the handle the node holds (the node's own start uses `fchdir` on the handle): a swap within that window is
  possible, and the agent is ended at once if the check after fails; carrying the folder handle needs a new tag. This is narrowed
  for a confined terminal started through the holder (link version 7, `StartStep`, ADR-0160 Amendment A, t-6584 step 8): its folder
  travels as a held descriptor with the step's plan and the step changes into it (`fchdir`), as the node's own start does. A confined
  adapter through the step takes its folder by path, as the node's own adapter start does. macOS's `StartConfined` carries the folder
  by descriptor too (t-6584 step 7). (2) Under `agora
  service` on Linux the node's unit has `KillMode=process`: stopping or restarting it signals only the supervisor, which passes
  `SIGTERM` on to the node (as `agora down` does); the holder and the agents are in sessions of their own and keep running, and the
  new node attaches to the holder. systemd logs "left-over process" for them: expected. The hub's unit keeps `control-group`. A unit
  written by an earlier version is rewritten by `agora service install` (a unit Agora wrote and whose text would now differ; one
  without Agora's first line is never replaced), which reloads systemd but never restarts the service: the running node keeps
  `control-group` for the holder it has until `systemctl --user restart agora-node`, and the restart itself ends that old holder once. Logging out without lingering still ends the user manager
  and with it everything left in its cgroup. macOS needs nothing (`AbandonProcessGroup` false, agents in their own sessions). (3) macOS is compile-checked only; Windows
  has no holder yet. (4) A node whose holder link breaks while the holder lives counts the agents ended (it can no longer reach
  them) and ends them in the holder when it next connects. (5) A different holder version is refused and the node runs its agents itself; the "agents running in an older
  holder" report of decision 5 is not built.

## REQUIRED of step 2 (the node's side; found in the independent review of #760): done in step 2, as described above
1. **Environment:** the node sends the complete environment of each agent (what `spawn` would have built from the node's own
   environment, minus `env_remove`, plus its additions), because the holder passes nothing of its own.
2. **Starting the holder:** the node (or the supervisor) starts `agora hold` through a path that guarantees `setsid`: detached, and not
   as a process-group leader (a fork once, or `spawn_detached`). A start where `setsid` fails refuses, and the node must treat that as
   "the holder is not available" and run its agents itself, as today. Never `spawn_bound` (it would tie the holder to its starter).
3. **Descriptors:** the node's link descriptor and every master it receives stay close-on-exec, so no agent the node (or the holder)
   starts inherits them (`recv_with_terminal` sets it).
4. **Busy after a drop:** when a node drops the link and connects again at once, the holder notices the old end of file one pass (50 ms)
   later and answers `Refused(Busy)` until then. `Client` users retry on `Busy` for a few seconds (the tests do) and treat it as "try
   again", never as "a second node exists".
   **How often it looks** (t-19229): while a node is connected and nothing is under way, the holder waits up to 250 ms for a request
   before it looks again for an ended agent (whose token it then forgets), a stop and a new connection, so each of these may be seen a
   quarter of a second late. A request and the end of the node's link wake it at once (so it still reads an agent's last output within the
   0.6 s macOS keeps it), and before it answers it looks at its agents. It looks every 50 ms while a start is not kept yet, a node that
   left may still read, an agent was asked to end, an ended one's output is still read, or no node is connected.
5. **Dropping the link** while the node process keeps running does not make the holder read (item 5 above): a node that wants the
   holder to buffer for it must close its copies of the masters (or end).
6. **A different node process taking the lock while the old one still runs:** admitting it clears the "departed" watch of the old
   node (item 5 above), so the holder would not read, but both processes could then read the same master. The old node must close its
   masters, or end, before the new node attaches.
   Step 2: a clean stop closes the masters before the link (`Supervisor::shutdown`); a node that is alive and not stopping while another
   takes the lock (not a case `agora` produces: its supervisor ends the old node first) is not handled.

## Pipe agents (ADR-0093, link version 2)

Appended, as the spec is: nothing above changes. Status: built for Unix in ADR-0093 build-order steps 1 and 2 (`crates/agora/src/hold.rs`,
`crates/agora-platform/src/held.rs` and `unixhold.rs`, `crates/agora-node/src/holder_link.rs`, `holder.rs`, `supervisor/`,
`crates/agora-adapters/src/host.rs`). Windows joins in step 3 with the same frames over the named pipe.

A **pipe agent** is a structured agent: an adapter or an ACP bridge, a program with a pair of pipes (stdin and stdout) and no terminal. The holder
starts it, keeps both pipe ends across a node restart, reads its output into a bounded buffer whether or not a node is there, and lets the
next node take the output over. **The holder never parses what the agent writes**: a line is bytes up to a newline, and what is in it (ACP's or
the adapter's JSON-RPC) is the node's to understand. The holder knows nothing of ACP, approvals or chat.

### Version negotiation
The frame, `Hello` and `Refused` are frozen, so version 2 is reached without a new frame: a node says `Hello(2)`. A holder that speaks 2
answers `HelloOk(2)`; a holder built before ADR-0093 answers `Refused(VersionMismatch, 1)`, and the node says `Hello(1)` on a new connection
(`Client::connect`; `Client::version` says what was agreed). **Version 2 is version 1 plus the tags below** and nothing in version 1 changes:

- A holder speaks 1 and 2 (`version_spoken`). To a node that said `Hello(1)` it never sends a new tag, and it answers a new request with
  `Refused(BadRequest)`. This is what lets a node built before this version keep working with this holder.
- A node never sends a new tag to a holder that answered 1: an older holder closes the link on a tag it does not know, which would cost the node
  its terminals (decision 5 above: `Request::decode` failing is "not served"). `HolderSession::pipes` says whether the holder keeps pipe agents; when
  it does not, the node runs a structured agent itself, as before.
- A different version from both is still `Refused(VersionMismatch, 1)` (the holder's own base version) and changes nothing.

### New frames
Node to holder: `StartPipe`(9: agent, argv, cwd, env), `AttachPipes`(10), `PipeRead`(11: agent), `PipeWrite`(12: agent, line).
Holder to node: `PipeStarted`(71: agent, pid), `PipeData`(72: agent, pid, state, `dropped: u64`, `eof: flag`, `seen: lines`, `fresh: lines`).
A line list is a `u32` count (never more than the bytes left) and, per line, `u32` length and bytes. A line is sent without its newline.
`Ok`, `Refused`, `Agents` and `AttachDone` are as before. Golden fixtures for the new frames are in `tests/fixtures/holder-link/` (`start-pipe`,
`attach-pipes`, `pipe-read`, `pipe-write`, `pipe-started`, `pipe-data`, `pipe-data-exited`, `hello-v2`, `hello-ok-v2`).

The framing of the link itself is the length prefix per frame; **a line is one length-prefixed item inside a frame**, so a line is never split by the
frame and the node never has to find a newline in the link's bytes. Limits as for every frame (1 to 4 MiB): a frame that is empty, larger than
`MAX_FRAME`, has an unknown tag, a cut or trailing body, a count that lies or a flag that is not 0 or 1 is `Malformed` and the link is closed
(tested with the real holder, `crates/agora/tests/hold_pipes.rs`, and for every cut of a frame in `holder_link_pipes_format.rs`). A line a node
wants to write that cannot fit one frame fails that write on the node's side, before anything is sent: the link stays whole.

### Order and meaning
1. `Hello(2)`, then `Attach` and `AttachPipes`, as for terminals (everything but `List` waits for `Attach`; `AttachPipes` is `NotAttached` before it).
2. `StartPipe` runs `argv` in `cwd` with **exactly** `env` (as for terminals: the holder passes nothing of its own), stdin and stdout piped, stderr the
   holder's own (its log), in a session of its own (so a process group of its own, as a terminal agent). Every descriptor beyond 0, 1 and 2 is
   close-on-exec. The launch is the node's: it is sent the complete environment `Adapter::spawn` would have given (`Adapter::held_env`); a variable that
   is not UTF-8 means the node runs the adapter itself. `Failed`: the program is not there (the node's own start says why); `AgentExists`: the id is in use;
   `BadRequest`: the id is empty or longer than `MAX_AGENT_ID`, as for `Start`.
   `argv` and `env` are the node's launch, never ACP: the holder cannot tell an adapter from any other program.
3. **Output.** A thread per agent reads stdout into a buffer of at most 1 MiB (`HELD_BUFFER`) of whole lines, oldest dropped first. A line longer than
   1 MiB (`HELD_LINE_MAX`) is dropped and counted. Empty lines are nothing. A last line without a newline is a line when the output ends.
4. **Dropped bytes.** Bytes pushed out of the buffer *before any node was given them* are counted, and `PipeData.dropped` says how many since the last
   hand-over, once. This is the explicit "dropped N bytes" marker. Kept bytes plus dropped bytes are every byte the agent wrote (tested exactly, with 3 MB
   written to a holder nobody read). The node tells the person (`adapter.output_dropped`, a notice with the count in `bytes`, after the replay).
5. **Taking over.** `PipeRead` answers the lines no node has had (`fresh`) and marks them given. The holder **keeps lines it has given** until 1 MiB of newer
   ones pushes them out. `AttachPipes` answers, per pipe agent, **all** it holds: the lines an earlier node was given as `seen` and the others as
   `fresh`; then `AttachDone`. A line is `fresh` once: what a node was given is never `fresh` again. Delivery is at most once, as for terminals ("what was
   sent into a socket nobody reads is the one unavoidable loss"): a reply that is written to a node that dies before using it is lost. `eof` is true when the
   agent's output has ended; with the agent's state `Exited` and no line left, nothing more will come.
6. **Input.** `PipeWrite` queues one line (the holder adds the newline) for a thread of its own, up to 256 lines, so an agent that does not read never holds
   the holder. A full queue, a closed input or an agent whose end the holder collected is `Refused(Failed)`; an unknown agent `Refused(UnknownAgent)`. `Resize` of a pipe agent is `BadRequest`.
7. **Ending.** `Signal`, `Stop`, `List` and `Release` work on pipe agents as on terminals (a pipe agent is in `List`). `Release` of an ended agent forgets it;
   a running one is `BadRequest`. A holder with no agent left ends (decision 2). `SIGTERM` to the holder (`agora down --agents`) ends the pipe agents too.
   If the holder dies, the agent's stdin reaches end of file (nothing guarantees more; there is no `PDEATHSIG` on pipe agents).

### How the node uses it
- **Where:** `HolderSession::start_pipe`, `pipe_io`; `Supervisor::launch_adapter` (through `launch_held_adapter`), `adopt_held_pipe`; `Adapter::attach_held`,
  `Adapter::detach`; `agora_node::daemon::take_up_held`. Unix only; elsewhere nothing here runs.
- **What goes through it:** an adapter the node does not confine (`sandbox` is `None`), also when the node restarts it after a crash or resumes it. A
  confined adapter is the node's own, as the confined terminal agents are.
- **Reading and writing:** the adapter host's reader reads a stream that polls the holder (`PipeRead`, every 2 ms after a line, backing off to 40 ms when
  idle: a line waits at most about 40 ms; after a minute in which neither side wrote, 250 ms, until the agent writes or is written to, so only the first line
  after such a quiet time, a question or a request for permission too, or the agent's end, comes up to a quarter of a second late); its writer writes lines to the holder (`PipeWrite`). The host, its JSON-RPC and everything above it are unchanged.
- **When the node stops cleanly** (`Supervisor::shutdown`): a held adapter is let go (`Adapter::detach`: reading and writing stop, the process is not ended);
  any other adapter ends, as before. **When it is killed** the link closes and the holder keeps buffering.
- **When the next node starts:** `take_up_held` attaches, then attaches the pipe agents. For each running pipe agent whose ledger entry names this holder
  (pid and start time) and is interrupted, it restores the agent (`restore`), reads the adapter's session id and capabilities the old node wrote to the ledger
  (`Entry::adapter_session`, `adapter_capabilities`; the node cannot ask the adapter again; t-9709: only when `adapter_run` names the entry's run and
  the run of the process the holder reports, a held run's id being its process's; an entry with no `adapter_run` only a node from before wrote, and
  is taken up as then), starts a new adapter host over the holder's pipes (**no
  `initialize` and no `session/start`: the adapter still has its session**), makes the mesh endpoint again at the same path, and clears the interruption.
  It is said up again to the hub after `NodeOnline` as a terminal agent is (above), with its launch options, without `TerminalOpened`, and then with what
  it last reported of its session: `AgentSessionOptions`, `AgentSessionConfig`, `AgentCommands` (#932). The adapter does not report them again by itself,
  so the node keeps the last ones it recorded for each adapter agent in `<data>/sessions/kept-<id>.pb` (beside the ledger, owner-only; a report larger
  than the hub keeps, 64 KiB encoded, is not kept). The file goes when the agent ends or is interrupted (also when only the file has it), when an agent
  that runs restarts after a crash (a resume, which follows an end or an interruption, keeps what its new process reported before its start was recorded),
  and at every start for each agent not taken up, with any unfinished write. A failed removal keeps the report unavailable for the
  lifetime of the node and is retried on the next kept-session change or a clean flush. A new node rebuilds those marks when its
  startup sweep cannot remove a report for an agent it did not take up. The file has only what the old node recorded, and a
  report it had read (the holder counts it given) but not yet recorded when it stopped or was killed is not in it (#1080). So on
  take-up the newest `session/options`, `session/config` and `session/commands` of the agent's session (`Entry::adapter_session`, or a
  report that names no session) among the `seen` lines replace the file's copy of that kind; a kind with no report there keeps the
  file's (ADR-0104 decision 1). Only the adapter's own reports set these and each replaces the last, so the newest one the holder still
  has is at least as new as the file's. The node puts the reports back on the agent (bounded and judged again as a report is) and
  re-states them from the supervisor's copy (`Supervisor::session_events`), which also records them in the file again, so the
  window's badge matches `skips_permissions_now`. A resync announcement re-states them after `AgentStarted` too. A mode or config
  option in use that makes the agent act without asking (switched to after the start, by the person or by the agent) is so shown and checked
  (`skips_permissions_now`) until the agent reports new ones. Its `AgentStarted` says `same_process` (ADR-0104 decision 2), so the hub and the
  window keep its tokens, model, context level and own cost (#930); usage the old node was still gathering (up to 5 s) is lost only when it was
  killed: a clean stop logs it first (below).
  Its turn goes on too (t-17018): its state is the newest `state/update` of the session among the `seen` lines, else the ledger's, and
  while that is working or blocked a prompt sent to it waits behind the turn, as it did under the old node. In any other state a
  prompt waits up to 3 s: the old node may have sent one the agent has not said `working` to yet. For those 3 s the agent does not count
  as free, so no Inbox notice and no flow's give reaches it either. All of this only for an adapter that reports its turns. A turn the old
  node ended by the cancel's grace alone (the agent never said that it stopped) counts as open again, until the agent says something else
  or the person presses Stop once more.
  Its earlier conversation is shown again (ADR-0104 C1, #931): before the node reads anything new from the holder, it fills the agent's chat
  ring from the end of the transcript the old node wrote (`<data>/transcripts/<id>.jsonl`, ADR-0089), numbers on after the file's highest
  id, rebuilds the tool calls and the plan that change in place, shows a permission entry still pending there as cancelled (the request is
  asked again under a new id, below), and queues again the prompts that waited behind its turn, from their own file (t-17018,
  `docs/specs/protocol.md`); a prompt still queued in the transcript that this file does not have is dropped. The transcript is
  written in batches at most a second apart (while the node holds a secret value, the agent's newest words in a turn wait for what
  follows or the turn's end), so a kill loses at most those (a clean stop writes them all first, its end masked as an edge, below):
  they were shown live, are not in the file,
  and their ids may be given again by the next node (each window holds the next node's snapshot by then). Chat lines a killed node had read
  from the holder (the holder counts them given) and had not yet recorded are lost too, as before.
- **A clean stop (ADR-0104 O2, Unix):** `agora node` catches `SIGTERM`, `SIGINT` and `SIGHUP` (`agora down`, a service stop or restart, the
  restart after an update, Ctrl-C), so a planned stop is no longer a kill. From then on control commands (local and the hub's) are refused
  with `node.offline`, the node resumes no waiting agent and starts no helper (#1119), and the supervision loop takes nothing more; each
  adapter the holder runs is let go (`Supervisor::let_go_held`: its reader stops asking, hands over the lines it already had and ends).
  That needs the supervisor's lock, which a start or a resume holds while it launches an adapter (up to 30 s): it is waited for at most
  1 s (`LOCK_WAIT`); past it, the transcript's last batch, the usage and the ledger are written at once, and the lock is tried again until
  2 s into the stop. Still busy then, nothing is let go: the held adapters see the link close, as at a kill (#1119). A call still waiting
  on a let-go adapter for its answer (a prompt, a queued prompt being sent, a person's decision being delivered) whose line was written
  was given: it is answered `Detached`, and it is recorded as sent or decided, never taken back, dropped or recorded as not delivered. One
  whose line was not written yet when the reader ended is answered `Exited` (not delivered) and its line is never written; one being
  written is answered when that write returns (#1119). The commands already running and the loop's last round are
  waited for (at most 1 s, `LOOP_WAIT`), and what the adapters had read and the node had not recorded is recorded as the loop would
  (states, options, config, commands, usage and chat; a waiting request is not, the next node asks it again from `seen`). Then the transcript's last batch, all the usage still being gathered and the ledger with the
  kept session files are written, and the process ends as the signal would have ended it (so its supervisor sees the same end). No agent
  is ended: the holder's run on, and the node's own are left as a killed node leaves them (ADR-0060); no other thread is waited for. The
  readers are waited for at most 2 s (`DRAIN_WAIT`; a read of a holder that does not answer waits up to the link's frame time, 5 s) and
  the whole stop at most 5 s (`NODE_STOP_DEADLINE`), after which the process ends anyway; both are under `agora down`'s 10 s wait and
  systemd's `TimeoutStopSec=25`. A request before the node is up (still starting), and a second request, end the process at once, as
  before; a signal the node was started ignoring (`nohup`, a background job) stays ignored. A request less than 1 s after the first is
  that first one reaching the node again, not a second (#1119): Ctrl-C on a foreground `agora supervise node` signals the node and its
  supervisor (one process group), and the supervisor passes its own on as `SIGTERM`. `agora down` and the systemd unit
  (`KillMode=process`) signal the supervisor only. launchd, from its documentation (`launchd.plist(5)`; not measured on macOS), stops the
  job with `SIGTERM` and `SIGKILL` after `ExitTimeOut` (the page does not say whether to the job's process, the supervisor, or to its
  whole process group), and with `AbandonProcessGroup` false kills what is left of the job's process group once the job died, which is
  after its node. Either way the node gets one request. An adapter that really ended just before the stop, whose end the loop had not taken, is let go like the others and its end is
  not recorded (the stop cannot act on it): the next node finds it ended in the holder, does not take it up, the holder lets it go, and
  the ledger offers it for Resume (#1119). Windows stops the same way, through the node's stop event or Ctrl+C or Ctrl+Break in its
  console ("Stopping on Windows" above).
  An agent the node does not take up (unknown to the ledger, another holder, ended, no project known for it, no session recorded) is ended through the holder.
- **Rebuilding what waited on the person (decision 3):** the `seen` lines are read once (`agora_adapters::host::replay`, which also gives the newest
  reports above; `pending_approvals` is its requests), which keeps an `approval/request` unless a later
  `state/update` shows the agent went on (a state other than `blocked`); the `fresh` lines are read as if they had just arrived. A kept request becomes an
  `ApprovalRequest` event exactly as a new one, so the person is **asked again**: the node never answers it, and no line of the replay is a decision. A
  request the old node had already shown and the person had already answered shows the agent going on and is not asked again; one that cannot be told apart
  (a holder that kept less than the turn) can be shown after it was answered, and the answer then reaches an agent that no longer waits (the adapter answers
  with an error), never the other way round.
- **Without a holder:** unchanged. A structured agent is the node's own, ends with it, and is resumed (ADR-0060).

### Limits, plainly
- A request the old node had read, before it was killed and with fewer than 1 MiB of output after it, is rebuilt. A request more than 1 MiB of output back is not
  (the agent waits and the person can cancel the turn).
- Lines in flight to a node that dies are lost (at most once). What a killed node had *not yet turned into an event* is lost with it, except what
  is taken from `seen` (a waiting request, and the newest options, config and commands). A clean stop records it first (above), except what a
  reader still waiting on a holder that does not answer is handed after the stop stopped waiting for it: the holder counts those lines given,
  so they are lost as with a kill.
- Mode, model, configuration and command lists come from the kept file and the newest report in `seen` (ADR-0104). A report the old node read and did
  not record, when 1 MiB of newer output then pushed it out of the holder, is not known until the adapter reports again. Chat, usage and state are
  never taken from `seen` (they append, so reading them twice would show or count them twice): those a killed node read and did not record are lost.
- "Kept" against "continued" in the window (ADR-0093 decision 4) is **not built**: the snapshot has no field that says it without a schema change (`still_running`
  says the process runs, not that it survived a node). Left for build-order step 4.
- **Delivered is forgotten as new.** A line is marked given when the holder takes it for a reply, before the reply is written. A reply that then
  fails (the link broke) loses those lines as `fresh`; they stay available as `seen`, from which only `approval/request` lines and the newest
  options, config and commands are taken. Anything else in them (chat, state, usage) is lost to the next node.
- **Evicted but delivered is not counted.** `dropped` counts only bytes pushed out of the buffer before any node was given them. An
  `approval/request` that a node had been given and that 1 MiB of newer output then pushed out is neither rebuilt nor counted. (Counting it would
  need a new field in `PipeData`, a new tag; not done.)
- **The bound is on encoded size** (each line costs its bytes plus 4), so everything kept, as `seen` and `fresh` together, fits one `PipeData` frame
  whatever the lengths of the lines (a flood of one-byte lines is tested).
- **An ended agent's group:** when a pipe agent has ended, the holder sends `SIGKILL` to what is left of the agent's process group **before it
  collects the agent's end** (`waitid` with `WNOWAIT`: until then the ended agent keeps its pid, so the group's number is certainly still the agent's),
  and only then collects it, so a crashed adapter cannot leave processes running that hold its output open. Only an end counts (the
  child exited, or a signal killed it, by `siginfo_t.si_code`): a stopped agent (`SIGSTOP`, a debugger) is not ended. `waitid` with only
  `WEXITED` reports no other state on Linux or macOS, so this is a defence, not a fix of an observed case. On Linux it also ends what is left of the agent's **session** (what the agent moved into process groups of their own: job control,
  `setpgid`); elsewhere only the group. A process that left the session (`setsid`) is not found and can keep the output open: the node then
  counts the agent ended after a short grace without output.
- **A node that went back to link version 1** still sees pipe agents in `List` (they are agents of the holder) but does not end them: a version 1 node ends only
  what `Attach` handed it, and `Attach` never lists pipe agents (a `Stop` it sent by name would work, but it never knows the names); they run until the
  holder gets `SIGTERM` (`agora down --agents`).
  A node of this build never does this to itself.
- Confinement (ADR-0093 decision 6) is as for terminals: a confined adapter is the node's own.
- Windows (M2.6): the same, with the pipe agent a `HeldProcess` on pipes, in a kill-on-close job of its own.

### Telling the person about an older holder (ADR-0093 "Build status")
A holder started before link version 3 keeps running until every agent it keeps has ended or the machine restarts. A node of this build
refuses it (t-6783) and runs its agents itself: a node restart ends them (automatic resume brings them back). `agora doctor` and
`agora status` are not the node, so the holder does not answer them (admission above) and they never connect to it. Instead the node writes
what its own `Hello` agreed to `<home>/run/hold.link` (`version pid start`, owner-only, replaced atomically; `agora_node::holder_note`).
For a holder it refused as too old it writes the version the holder said, under the pid and start time the holder wrote itself in
`run/hold.pid` (checked against the running process; nothing is written when they do not match), and logs it once per holder. The reader
checks that the process ID in the note still has that start time. For version 1 or 2, `agora doctor` prints `holder-refused` (a warning,
exit status unchanged) with the process ID, the version and the number of agents it keeps (from `run/hold.pid`), which run on unseen,
and says to run `agora down --agents`, then `agora`, to end them; `agora status` prints the same in a line under the node. On Unix `agora doctor` also
prints `holder-link-legacy` for version 3 once a kind gets its login by descriptor ("Passing a login" below), with the process ID, version
and upgrade instructions (ADR-0137). For any other holder below version 9 it prints `holder-no-tokens` (t-12464): it takes no report token,
so after the node's next restart the agents it keeps no longer report their own state and a host run is not woken, also one started since;
where no second holder has room, `mesh-host-restarted` then says that a new start does not last (`mesh-host-restarted-keeper`). Each of
these lines says that new agents get a new holder and the old one ends by itself, or, without that room (`beside` = `no`), what to run. On macOS the node also notes a keeper that answered the confined-start probe `NotHere` (one from before step 7) in `run/hold.nostep` (`pid start`), and `agora doctor` prints `confined-held-no-step-keeper` for it while that process runs. These checks only read the notes.

**An older holder and an update (t-15499).** `agora update` says before it replaces the program that agents run in a holder older than
the new program, how many, and that the holder ends by itself with its last agent. It asks the downloaded program, after its signature
checked out, with `agora hold link-version`: no environment, 5 seconds, and only a number is an answer. A release without that command
gives none, and the holder is then compared with the program that runs the update; such a release does not know `run/2/` either, so when
agents run there the command says instead that the release cannot open their terminals or end them all and that installing this version again brings them back. A node offers `node.keeper.older.v1` while an older
holder keeps an agent, compared with its own newest link version, and the owner's window says so on the machine and in **Update to X**.
The window's node cannot know before the download that a later release speaks a newer link; the machine says it after the update.

## Terminals inside the frame (Windows, M2.6)

Windows has no `SCM_RIGHTS`, so a held terminal cannot travel beside a frame. There it travels **inside** it as a reference to handles the
holder duplicated into the node (ADR-0079 decision 3: `DuplicateHandle`). `agora_platform::TERMINAL_IN_BAND` says which way a build goes:
true on Windows, false on Unix. The link version does not change: no older Windows holder exists, and a Unix holder never sends these frames.

### Frames
Holder to node: `StartedRef`(73: agent, pid, `terminal: bytes`) and `TerminalRef`(74: agent, pid, state, buffer-dropped flag, buffer,
`terminal: bytes`). They are `Started` and `Terminal` with the terminal reference as one more field.
- On Windows a frame that hands a terminal over is always one of these. `Started`(67) is never sent there. `Terminal`(69) goes only
  without a terminal: for an ended agent (as on Unix), and for a running agent whose terminal the holder could not duplicate (as on Unix,
  where its frame then carries no descriptor; the node cannot take that agent's terminal).
- A node whose terminals travel beside the frame (Unix) refuses 73 and 74 as `Malformed`, as it would an unknown tag, and closes the link.
- `terminal` is opaque to the link: 1 to `TERMINAL_REF_MAX` (64) bytes, refused as `Malformed` before anything reads it when empty or
  longer. Its layout is the platform's own. On Windows it is a version byte (1) and the two handle values in the node (the input's write
  end, then the output's read end), each a `u64` big-endian: 17 bytes.
- Golden fixtures: `started-ref`, `terminal-ref`.

### Handles on every path
- **Who answers.** A Windows pipe name is global, so another user could create the holder's pipe first. Right after `HelloOk`, before
  anything else is trusted, the node asks who serves the endpoint (`LocalStream::server`: `GetNamedPipeServerProcessId`, the kernel's
  peer credentials on Unix). It goes on only when that is the process `HelloOk` names and, on Windows, its token is this user's, not restricted,
  not an AppContainer and at the node's integrity level or higher, so a confined agent cannot pass (`LinkError::NotHolder` otherwise;
  on macOS a holder that answers and closes at once fails as an I/O error instead, since the kernel no longer names a closed peer:
  refused either way), then pins that process by its start time (`ProcessWatch`) and runs the token check on that handle, never on a
  second open of the pid. The answer to `Hello` is read before any of this, so it is decoded without taking anything it names: a
  `StartedRef` or `TerminalRef` there is `Malformed` and is never imported, so a squatter cannot make the node take, or close, handles
  it holds for something else. Threat model T79.
- **The holder** duplicates both ends into the node through the handle it opened and checked by start time when it admitted that node
  (decision 5; `TerminalHandle::export_to`). If the frame does not go out (a send fails, the link drops first), it closes both duplicates
  in the node again (`DUPLICATE_CLOSE_SOURCE`), so nothing of an undelivered frame stays there. Once the frame went out, they are the node's.
- **The node** imports a reference only after checking it: the exact length and version, two nonzero and different values, both of them
  pipe ends of one way, as they are used: the input may be written and not read, the output read and not written (`GetFileType` and the
  handle's granted access; `TerminalHandle::import`). That refuses a socket (which `GetFileType` also calls a pipe), a two-way pipe and
  the ends the wrong way round. Both checks read only the handle table: a question asked of the pipe itself (`GetNamedPipeInfo`,
  `PeekNamedPipe`, `getsockopt`) waits behind a read pending on the same pipe, and a node whose link only dropped still reads its own copy
  of the terminal it is handed again, so such a check would hold its attach until the agent next wrote. A reference that fails is
  `Malformed` and closes the link. Nothing of it is closed, since its values
  may name handles the node holds for something else; a wrong reference is a holder fault, and the holder was admitted by pid and start
  time.
- **What can still be lost:** a frame that went out but that the node never reads, from a node that keeps running (it closed the link
  first). Then the two handles stay in the node until it exits: two per terminal and per attach, never more. A node that ends takes its
  handles with it.
- **Resize** never reaches the pseudoconsole through the node's copy (an `HPCON` stays in the holder). The node sends `Resize`(4) instead.

## Proof of possession (ADR-0137, link version 3)

The server and token checks above take the holder's word for its pid and start time; a process that can serve the endpoint and name an
unrestricted process of this user could pass them (ADR-0137 Context). Version 3 makes the holder prove it can read the home's `run` folder.

- **The key.** A holder makes 32 random bytes when it starts and writes them, owner-only, to `<home>/run/hold.key` (`key_path`) once it
  listens (a second holder of the home fails to listen first and so never replaces the serving holder's key; a node that connects in between
  waits for an answer that comes only after the write), replacing a key an earlier holder left. It keeps the key in memory and removes the file
  when it ends. Only an unconfined process of this user can read the `run` folder (T47, ADR-0050; on Windows `winsandbox.rs` shows a confined
  process reads nothing outside its grants).
- **Frames.** Node to holder: `Challenge`(13: `nonce`, 32 bytes, no length before them), sent right after `Hello(3)` on the same connection.
  Holder to node: `HelloOkProof`(75: version, holder pid, holder start time, `proof`, 32 bytes), the answer to `Hello(3)` in place of
  `HelloOk`. A field of the wrong length is `Malformed`. Golden fixtures: `challenge`, `hello-ok-proof`.
- **The proof** is HMAC-SHA256 under the key over the bytes `agora-holder-v1` (ADR-0137's label) and a zero byte that ends it, the nonce, the holder pid (`u32` BE) and the
  holder start time (`u64` BE) (`holder_proof`). The node opens `hold.key` without following a link in its place and checks the file type on
  that handle. The key must be a regular file of 32 bytes (the read is bounded). The node compares the proof in constant time (`proof_matches`).
  A key it cannot read, of another length, or a proof that does not match is `NotHolder`, before anything the answer names is
  used; the server and token checks then run as before, as a second layer.
- **Order.** The node sends `Hello(3)` and its `Challenge` together; a failed `Challenge` write is not an error, since an older holder may
  already have refused and closed, and the answer is read all the same. A holder that speaks 3 reads the `Challenge` (closing a connection whose
  next frame is not one, without an answer) and answers `HelloOkProof`. A `HelloOk` to `Hello(3)`, or a `HelloOkProof` to an older hello, is
  `Malformed`. After the hello a `Challenge` is `Refused(BadRequest)`, as a second `Hello` is.
- **Older holders.** A holder of version 1 or 2 answers `Hello(3)` with `Refused(VersionMismatch, 1)` and never reads the `Challenge`. On
  Windows (`agora_platform::HOLDER_PROOF_REQUIRED`) the node then does not take the endpoint (`NotHolder`): there is nothing else to go on, and
  no older Windows holder exists. On Unix the node took it with `Hello(2)` or `Hello(1)` for one release; since t-6783 (ADR-0137,
  "Decided") it is refused there too (`TooOld`, with the holder's version): no `Hello(2)` or `Hello(1)` is sent. The holder and its agents
  run on; the node notes it for `agora doctor` and `agora status` (below). Versions 1 and 2 are unchanged on the holder's side: a holder
  speaks all three, so an older node is still admitted.
- **Tested:** the frames keep their form; a proof matches only its key, nonce, pid and start; a running holder whose `hold.key` is replaced is
  `NotHolder` and is taken again with the right key; a second holder of the home exits and leaves the key alone (seen failing with the key
  written before listening); a version 2 holder that refuses and closes at once is refused after the `Hello(3)`: `NotHolder` on Windows, `TooOld(2)`
  on Unix (t-6783), with no lower hello.
- **Limits, plainly:** an unconfined process of this user can read the key and so pass, as it can already do anything the user can (T79). The
  key is read from disk on every connect; a holder that loses its file (deleted by hand) can no longer be taken, and the node runs agents
  itself, as when the holder cannot be used, until that holder ends.

## Passing a login (ADR-0162 (b), link version 4)

A login a kind reads from an inherited descriptor (ADR-0162 (b)) travels to the holder **beside** a start frame (`SCM_RIGHTS`), as a
terminal travels back beside `Started`; it never travels inside a frame, and the holder never reads it.

### Version negotiation
Version 4 is version 3 plus the two tags below; nothing of 1 to 3 changes, and a holder speaks all four. A node says `Hello(4)` with its
`Challenge` (the proof is asked as for 3); a holder of 1 to 3 answers `Refused(VersionMismatch, 1)` without reading the `Challenge`, and the
node greets it again as before (`Hello(3)`, then 2 and 1 on Unix). A new tag from a node that said less than 4 is `Refused(BadRequest)`.

### New frames
Node to holder: `StartPassing`(14: the fields of `Start`, then `pass_env: text`) and `StartPipePassing`(15: the fields of `StartPipe`, then
`pass_env: text`). Each is the version 3 frame's bytes under its own tag with the name at the end. Golden fixtures: `hello-v4`,
`start-passing`, `start-pipe-passing`. Answers as for `Start` and `StartPipe`.

### The holder's checks
All of them run before anything starts, and a refusal (`Refused(BadRequest)`) closes the descriptor and starts nothing:
- a descriptor came with the frame (none is a refusal; the read keeps the first and closes any others);
- `pass_env` is a variable's name (not empty, no `=`, no NUL);
- the descriptor is the read end of a pipe: `fstat` says a FIFO and its access mode is read-only (`agora_platform::pass_received`; a write
  end, a file or a socket is refused).
The agent is then started as the node's own start does it (ADR-0162 (b) step 1): the variable names the descriptor's number in the agent,
that one descriptor from 3 stays open across its `exec`, and the holder's copy is closed when the start returns. A descriptor beside any
other frame is closed once the frame has been handled (a plain `Start` with one starts as before). A refusal is logged on the holder's
stderr by its code only (`pass_kind`, `pass_name`, no descriptor), never with a byte of what the pipe holds. On macOS `recvmsg` cannot
make the descriptor close-on-exec itself, so it is marked just after the receive. No start of the holder's inherits it meanwhile: the
holder receives and starts on one thread, and every program it starts marks every descriptor from 3 close-on-exec before its `exec`
(`cloexec_from(3)`).
A start whose program already ran and then fails at a later step (its terminal cannot be handed over, its pipes cannot be wired) is
`Refused(Failed)` only without a login. With one, the program may have read it, so the holder ends the link instead of answering, and
the node fails the start as for an ambiguous one (below).

### How the node uses it
- The node sends a **copy** of its read end (`PassedFd::share`) and keeps its own until the agent runs: a start the holder refuses never
  touched the pipe, so the node's own start (`Failed`, `AgentExists`) still passes every byte, and a retry sends another copy. A start
  whose copy could not be made or whose frame could not be written whole never reached the holder (`NotSent`): it is tried again, and
  after the last try the node's own start passes the pipe. Once a held agent runs, the node closes its copy; one whose terminal the node
  then cannot take is ended and the start fails.
- A link that fails after the frame was sent (an ambiguous start) ends whatever the holder has under that id and **fails the start**: the
  agent may have read the login, which is never passed twice.
- **The route is chosen first.** The node knows the agreed version from the hello, so it picks how the login goes before it makes a pipe
  (`holder::login_route`): version 4 or later on a descriptor where one can travel (`agora_platform::PASSES_DESCRIPTORS`: Unix),
  anything older, and every version on Windows, in the environment. No pipe is made only to be read back.
- **A holder below version 4** (one kept alive by its agents across an update) is still used, as before ADR-0162: the start is a plain
  `Start` with the login in the environment under the kind's own variable, and the agent stays held (never moved onto the node, which
  would end it at the node's next restart, ADR-0079). The first start that takes this route logs `holder.pass_by_env` (no value;
  `Supervisor::login_route`, ADR-0162 step 2), and `agora doctor` says it (`holder-link-legacy`) once a loaded manifest declares
  `credential_fd_env` (`doctor::descriptor_logins_in_use`: before that no kind uses a descriptor, so a version 3 holder loses
  nothing). T29 names this window. A pass that
  meets such a holder all the same (replaced between the choice and the start) fails the start: the agent never runs without its login.
- Windows passes no descriptor (t-4728): its holder answers 14 and 15 `Refused(BadRequest)`, and the node never sends them there (the
  route is the environment whatever version the holder speaks).

### Tested
The frames keep their form (and are version 3's bytes plus the name); a passing start, terminal and pipe, hands the agent exactly its bytes
and leaves no descriptor of that pipe in the holder or the node; a write end, a bad name, no descriptor and a link below 4 are refused with
nothing started and nothing kept; a plain `Start` with a descriptor beside it starts and closes it; through the real holder a version 4
holder hands the login on the descriptor, and a holder at version 3 is never sent a passing start and keeps the agent with the login in
its environment; the route follows the version and the platform (`login_route`); a node of version 4 takes a running holder of version
3 (refused `Hello(4)`, then `Hello(3)` with its proof) and passes it nothing; a start with a login that fails after its spawn ends the
link and one without stays `Failed`; a passing start that never reached the holder is `NotSent` and leaves the pipe whole; and every
answer to a passing start maps to try again, the node's own start or fail (`after_passing_try`).

## Terminal agent cleanup (December decision 2(a), link version 5)

Version 5 adds `StartAgent` (tag 16). It takes the existing `Start` fields followed by `pass_env: option<text>`. If the option
is present, a login descriptor travels beside the frame under the same rules as `StartPassing`. The holder refuses a descriptor
without its variable name and refuses a request with a name but no matching descriptor. The reply is the existing `Started`.

The node offers version 5 with the holder proof. An older holder can refuse it with `VersionMismatch`. The node then offers
version 4 and continues the existing version fallback. A node uses `StartAgent` for terminal agents on a version 5 link. A
person's Shell and starts on older links use the existing requests. A holder accepts all previous versions and keeps the
lifecycle each terminal started with when another node takes it up.

On Linux, when the agent's leader exits, the holder signals its process group and the members of its session with `SIGKILL`
before collecting the leader. The unreaped leader keeps its PID as the session ID throughout cleanup. The same wait is used
after a forced group kill. Jobs started with job control, `nohup` or `disown` are covered while they remain in the session.
A job that creates a new session with `setsid` remains outside it. A person's Shell retains its existing process-group behavior.
macOS also retains group-only cleanup for terminal and pipe agents. Windows already supervises held terminals with job objects.

## Terminal handoff (ADR-0183, link version 6)

The node offers version 6 with the holder proof, falling back through version 5 on a version mismatch.
Only a version 6 connection uses the following tags. A node with a live held terminal records its initial
size, each parser input, resize and synchronized-update timeout in memory. Replaying these operations on the
same backend restores both screens, scroll region, cursor, pen, modes and partial escape sequences. There
is no file, hub transfer or event-store entry. The recording stops and is discarded above 1 MiB, 64 resizes
or 65,536 cells per screen. Ordinary terminals do not record.

When the recording is gone at a clean drain and mouse tracking is active, the node prepares the
usual redraw with a fresh VT01 recording at the current size, within the same cell limit. It starts
with a blank terminal and sets the active screen, mouse tracking and mouse encoding before buffered
output runs. A program that enables the mouse only at startup can then redraw without losing it.
No discarded output is replayed. Screen contents and partial escape sequences still depend on a
full recording, so a mode change split across this boundary can be lost.

The node stops its reader and drains its queue through disconnection. The last byte consumed by this actor
is the boundary. All subsequent output stays on the PTY or in the holder's ordinary detached buffer.
The worker shares the existing shutdown drain deadline with held adapters. A failed transfer never stops
the held process.

- Request 17 (`SaveVt`) and reply 76 (`LoadVt`) carry the agent id as text, live pid as u32, recording length
  and byte offset as u32, SHA-256 of the entire recording as 32 bytes and a length-prefixed chunk. Each
  chunk is 128 KiB except possibly the last. Parts are consecutive from offset zero. The holder answers
  `Ok` only after a complete, verified transfer on the attached link for that process.
- During `Attach`, the holder sends the saved parts immediately before the corresponding `Terminal`.
  It consumes the snapshot once. Ending, releasing or replacing the run discards its state. An overflow
  in detached output, missing or invalid snapshot, or older peer uses the ordinary redraw path.
  The node replays the buffered suffix once, then starts the live reader.
- The recording begins with ASCII `VT01` and the initial columns and rows (two little-endian u16s).
  Each record is a byte tag followed by its fields. Tag 1 holds a little-endian u32 byte count and that
  many parser bytes, tag 2 another size, and tag 3 ends a timed-out synchronized update. Unknown tags
  or a truncated record discard the entire snapshot.

## Confined start (ADR-0160 Amendment A, link version 7)

A confined agent survives its node's restart only if the holder is its parent ([ADR-0160 Amendment A](../adr/0160-a-confined-agent-starts-without-forking-the-node.md),
card t-6584). Version 7 adds the frames for that. Step 1 of [the plan](../reviews/2026-12-12-confined-agents-survive-a-node-restart-plan.md)
adds the frames, their encoding and the negotiation. Step 2 is the holder's half on Linux: it runs `StartStep` and keeps the agent
starting until `Keep` (below). The node sends `StartStep` only from step 4. macOS's `StartConfined` is step 7 (below): a macOS holder runs it; a holder
anywhere but Linux answers `StartStep` `NotHere`, and one anywhere but macOS answers `StartConfined` `NotHere`. The design notes are
[2026-12-16-t6584-step-1-link-version-7.md](../reviews/2026-12-16-t6584-step-1-link-version-7.md) and
[2026-12-16-t6584-step-2-holder-starts-the-step.md](../reviews/2026-12-16-t6584-step-2-holder-starts-the-step.md).

### Version negotiation
Version 7 is version 6 plus the tags below. Nothing of 1 to 6 changes, and a holder speaks all seven, on every system.
- The node says `Hello(7)` with its `Challenge` (the proof is asked as for 3).
- A holder of 1 to 6 answers `Refused(VersionMismatch, 1)`, and the node greets it again with 6, then down the chain as before.
- A new tag on a link of less than 7 is `Refused(BadRequest)`.
- A new tag before `Attach` is `Refused(NotAttached)`.

### New frames

| Tag | Direction | Name | Body | Beside the frame |
| --- | --- | --- | --- | --- |
| 18 | node to holder | `StartStep` (Linux) | `agent: text`, `mode: u8` (0 terminal, 1 pipes), `cols: u16`, `rows: u16` | terminal: the node's image, the step's socket, the master (3); pipes: the image, the socket, stdin, stdout, stderr (5) |
| 19 | node to holder | `StartConfined` (macOS) | the fields of `StartAgent`: `Start`'s, then `pass_env: option<text>` | the held folder, the master, the slave (3), then the login's pipe when `pass_env` is present (4) |
| 20 | node to holder | `Keep` | `agent: text` | terminal: the final master (1); pipes: none |
| 77 | holder to node | `Spawned` | `agent: text`, `pid: u32` | none |

- **`StartStep` carries no plan, argv or environment.** The plan travels on the step's socket, as for the node's own confined start.
- **An agent id longer than a held agent's** (`StartStep`, `Keep`) and a mode other than 0 or 1 make the frame `Malformed`.
- **A new refusal code, `NotHere` (8).** It answers a confined start that this holder cannot do here: another system's start, or one
  not built yet. It promises that nothing ran, so the node may start the agent itself, confined and not held. It is only ever sent in
  answer to a tag of version 7, so no older node meets the number.

Golden fixtures: `hello-v7`, `start-step-terminal`, `start-step-pipes`, `start-confined`, `start-confined-passing`, `keep`, `spawned`,
`refused-not-here`.

### Descriptors
A frame may carry up to five descriptors (`agora_platform::MAX_BESIDE`), in one `SCM_RIGHTS` message with its first bytes. A sender
refuses more before anything goes.

The reader keeps every descriptor that comes with the frame's receives, in the order sent and close-on-exec, but never more than six
between receives: the rest are closed as they come. Within one receive, the kernel installs what one message carried before they are
counted, at most what the 64-byte control buffer holds (12 on Linux, more is cut off and refused), and the excess is closed before
the next receive. A peer that sends descriptors with every piece of a large frame cannot make the holder hold more than that. A
descriptor that cannot be marked close-on-exec fails the receive, and every one that came is closed.
Every frame of versions 1 to 6 keeps its old rule: the first descriptor is taken, the others are closed.

A confined start must come with exactly the number its tag and body say (`StartStep`: 3 or 5; `StartConfined`: 3, or 4 with a login).
Any other number, six included, is `Refused(BadRequest)`. Every descriptor that came is then closed, and the link serves the next
request. The kind of each descriptor (an executable image, a Unix stream socket, a terminal, pipes in the right direction, a folder)
is checked before anything runs, in steps 2 and 7.

### Starting, then kept
`Spawned` answers a confined start that ran. From then until `Keep`, the agent is starting:
- it is in no `List`, `Attach` or `AttachPipes`;
- a `Stop` or `Release` for it ends its group and forgets it;
- a link that closes before `Keep` does the same, so nothing the node did not check is kept.

`Keep` comes once the node checked the agent (`NoNewPrivs`, the namespaces, or the sandbox). It makes the agent a held terminal or
pipe agent, and the master that comes with it replaces the one sent with the start. The answer is `Ok`. `Keep` for an agent that is
not starting is `Refused(UnknownAgent)`. A `Keep` whose descriptors do not fit (a terminal's one master, a pipe agent's none) is
`Refused(BadRequest)` and leaves the agent starting. A starting agent that ends by itself (its step refused the plan) is reaped on the
holder's next tick and forgotten; its id is free again. These rules are built on Linux from step 2.

### The holder's start (Linux, step 2)
The holder answers a `StartStep` in this order, and runs nothing on any refusal (every descriptor that came is closed):
1. The checks of every confined start above: version 7, attached, the descriptor count.
2. A full holder (`MAX_HELD_AGENTS`, starting agents included) is `NotHere`: nothing ran, so the node starts the agent itself.
3. The kind of each descriptor is `BadRequest` when wrong:
   - the image is a regular file with an execute bit;
   - the socket is a Unix stream socket;
   - the master answers `TIOCGPTN`;
   - the pipes are FIFOs open for writing (stdin) and reading (stdout, stderr).
4. An id the holder keeps or is starting is `AgentExists`.
5. It runs the image by its path `/proc/self/fd/N` as `agora start-step`:
   - the socket on standard input, standard output and error on `/dev/null`, as the node's own start does;
   - an empty environment, but for `AGORA_GIVEN_FILES` when the holder raised its limit on open files (t-13471): the soft limit
     the step sets again before it becomes the agent, whose own environment is the plan's alone;
   - every descriptor from 3 close-on-exec;
   - the parent-death signal `SIGHUP`, as a held terminal gets, with the holder's end caught by `getppid`.

   The step makes its own session in both modes. AppArmor's profile attaches through `/proc/self/fd/N` as it does through `execveat`
   ([the plan's measurement](../reviews/2026-12-12-confined-agents-survive-a-node-restart-plan.md#measured-the-profile-attaches-through-execveat-gmktec-2026-12-12)).
6. The answer: `Spawned` once the step's `exec` happened, `Failed` when it did not.

A terminal's master that came with `StartStep` is closed at once; the agent's final one comes with `Keep`. A pipe agent's three ends
are kept for `Keep`, and what it writes on stderr goes to the holder's own stderr, as for a pipe agent the holder starts itself.

### How the node uses it (Linux, step 4)
The node sends `StartStep` only for a confined agent (a terminal agent here; an adapter from step 6, below), only when the owner's
policy holds confined agents (`sandbox.hold`: on with no line, the default since the default-on commit; `off`, or any value but
`on` or `off`, turns it off), and only to a holder of link version 7. Everything
else starts as before: an older holder, an id the link cannot carry, a Shell, and every other system. The start is the node's own confined start with the
step's spawn handed to the holder (`agora_platform::spawn_confined_through_holder`):
1. **The plan as for its own start.** The node builds its plan: the ruleset, the held folder, the namespace plan, the terminal pair
   and the login's pipe. It sends `StartStep` with its own image (`/proc/self/exe`), the step's end of the socket and a copy of the
   master, then closes its copies of them.
2. **The answer:**
   - **`Spawned`:** it converses with the step on its own end (`linuxstep::converse`).
   - **`NotHere`:** the same start runs the step itself with the same plan. The login's pipe is taken once, so this is never a
     second start.
   - **`AgentExists`:** an earlier run of the id is ended with `Stop` and `Release`, and only once both answered is `StartStep`
     sent once more. When that end fails, the start fails with no second ask, and what the holder may hold is reconciled as for a
     lost answer (below).
   - **`Failed`, any other refusal, or a link that fails:** the start fails, and what the holder may have started is ended.
3. **The check.** Before it trusts the agent, the node reads `/proc/<pid>/status` once, for the pid `Spawned` named. Its parent must
   be the holder and `NoNewPrivs` must be 1. When namespaces were planned, its user and mount namespaces must not be the node's. Its
   start time is read before and after, so a reused number is never trusted.
4. **`Keep`.** It carries the final master: the agent's own when the step made one, else the node's. The node then reads the agent
   as every held terminal agent, with the master for its output and the holder for its status and signals.
5. **Failures:** a failed check, a `Keep` refused, or a terminal the node cannot read sends `Stop` and `Release` (ending a starting
   agent, which no `List` shows) and fails the start.
6. **A link that fails** (not an answer that is only late, ADR-0202 decision 1, above; say one lost after the holder made a `Keep`) breaks the node's session, and the node closes
   that link at once, not when the session's last user lets it go. The holder sees its node gone and ends what was starting. The
   node's next session attaches and ends what the holder still keeps that this node no longer tracks, as for any agent of a broken
   link. A debug build can lose every `Keep` answer on purpose (`AGORA_TEST_LOSE_KEEP_REPLY`) for the test that proves it.

`agora doctor` says which way confined agents start (`confined-held`, `confined-not-held`, Linux).

### macOS: `StartConfined` (step 7, t-9888)
macOS has no exec of a descriptor, and a program path an update replaced would give the skew `StartStep` avoids, so the holder does
not run a step there. The Seatbelt profile is already in the argv the node builds (`sandbox-exec -p <profile> -- <program>`), so the
holder runs that argv itself. Terminal agents only: a confined adapter stays the node's own start on macOS (`HolderSession::runs_step`).

**The frame.** `StartConfined` carries `StartAgent`'s fields (argv, the whole environment the start gives, the terminal's size, the
limits; no folder path, no `env_remove`: the node sends its complete environment) and `pass_env`. Beside it, in this order: the held
folder, the master and the slave of the terminal the node made (the profile names the slave's path), then the login's pipe when
`pass_env` is set. A request larger than a frame is not sent: the node starts the agent itself (as for `NotHere`).

**The holder's checks, before anything runs** (`agora_platform::confined_descriptors_fit`; every descriptor is closed on a refusal):
1. The checks of every confined start above, then a full holder is `NotHere` (nothing ran).
2. An empty argv, an id the link cannot carry, or a `cwd` is `BadRequest`.
3. The folder is a directory; the master answers `TIOCPTYGNAME`; the slave is a terminal that is not a master and is the very
   terminal the master names; a wrong kind, pair or count is `BadRequest`.
4. An id the holder keeps or is starting is `AgentExists`.

**The start.** In a process of its own (`start_confined_in_holder`, run under the spawn lock as every start is): no environment but
the one that came, the slave as standard input, output and error, `fchdir` into the held folder by its descriptor, every descriptor
from 3 close-on-exec (but the login's, named by `pass_env`), a session of its own with the slave as its controlling terminal, and
the limits. The holder applies nothing else: the confinement is the argv's, which the node checks. No parent-death signal exists on
macOS: when the holder ends, the master it holds closes, and the agent gets its hangup as every held terminal agent does. The answer
is `Spawned` once `exec` happened (a `Failed` when it did not); the master that came is closed, and the agent's final one comes with
`Keep`, which on macOS also asks that it is a pseudo-terminal master (`TIOCPTYGNAME`).

**The node's check** before it reports `Confined` (`agora_platform::confined_as_planned`): the pid `Spawned` named has the holder as its
parent, the system says it is sandboxed (`sandbox_check(pid, NULL, SANDBOX_FILTER_NONE)`), and its start time is the same before and
after, so a reused number is never trusted. `sandbox-exec` applies its profile and then runs the program, so a process not yet
sandboxed is asked again for up to 5 seconds; one that never is, or ended, fails the start (`Stop` and `Release`). The ledger records
`confined_by = "seatbelt"` (Linux's is `"step"`); a node takes up as confined only the word of its own system, and a record of another
word counts as unconfined, as does one that no longer checks out. A node from before the word reads it as no record: unconfined,
the strict side.

### How the next node takes it up (Linux, step 5)
A node that attaches to the holder takes up the agents it kept as before. For one the holder started confined it does three more
things (`daemon/workers.rs`, `take_up_confinement`):
1. **The record.** The node that started the agent wrote in the session ledger how the holder confined it, next to the level
   (`confined_by = "step"`, `namespaced`, `git_config`; the node's private file, not protocol). An entry from before has none of
   them. A reader from before ignores them, and drops them when it writes the entry again.
2. **The check.** The level is kept only when the record says `step` and the process still checks out:
   - it is the process the ledger recorded (pid, start time, boot);
   - its parent is the holder and `NoNewPrivs` is 1, read as at the start (step 4's check);
   - when namespaces were planned, its user and mount namespaces are not the node's.

   Anything else with a level other than `off` counts as unconfined from then on: the level becomes `off` and the record goes (ADR-0160
   decision 5, the strict side). The agent runs on either way. A debug build can fail every check on purpose
   (`AGORA_TEST_TAKE_UP_UNCONFINED`) for the test that proves the `off` side.
3. **The Git file.** For the very process the ledger recorded, the file of its launch is taken over (`LaunchFile::take_over`), so
   it goes when the agent ends here, is stopped, or is replaced by a restart's own. Only a name the node writes (`agent-` and 32 hex
   digits) directly in the node's own `git-config` folder is taken, and only while it is a regular file there.
   - The folder is opened without following a link, and the file and its companions are opened in it the same way. All of them stay
     held open.
   - The removal takes a name only while it is still the file held open (device and inode) in the folder held open. A link or
     another file put there since stays, and no path is looked up again.
   - **The limit:** the check and the removal are two calls (`fstatat`, then `unlinkat`), so a name renamed between them could be
     removed. Only someone who can write in the node's `git-config` folder can rename there, and that someone can remove the name
     anyway. The folder is the node's own, kept to its user (`ensure_private_dir`, `0700`). A confined agent is never given it: a
     launch writes no Git file into a folder its agent may write or read (`Sandboxes::git_config`), and the agent may only read its
     own file. The holder is the same user's process. So the race grants nothing that this writer does not already have.
   - A process that is not the recorded one takes no file: it stays where it is.

### Adapters (Linux, step 6)
The one switch, `sandbox.hold`, covers adapters too: a confined adapter asks the holder to run its start step in pipes mode
([design note](../reviews/2026-12-16-t6584-step-6-adapters-through-the-holder.md); `supervisor/launch.rs`,
`launch_held_confined_adapter`). An unconfined adapter is held as before (`StartPipe`, ADR-0093).
1. **One start.** `Adapter::spawn` and `Adapter::spawn_through_holder` build the adapter's start in one place (its environment, its
   program, its sandbox). `agora_platform::start_piped_through_holder` makes the plan as the node's own start through the step does,
   then sends `StartStep` with `mode = 1` and five descriptors: the image, the step's end of the socket, and the holder's ends of three
   new pipes (it writes the adapter's input, and reads its output and its error).
2. **The answer**, as for a terminal: on `Spawned` the node converses with the step and hands it the adapter's ends; on `NotHere`
   nothing ran, those pipes are dropped, and the node starts it here with the same plan, as its own child with its own process
   group (`Here(Child, ChildTree)`, the same cleanup as `Adapter::spawn`); `AgentExists`, `Failed` and a link that fails as above.
3. **The check, then `Keep`.** Its parent is the holder, `NoNewPrivs` is 1, the same process throughout (an adapter has no
   namespaces of its own). Then `Keep` with no descriptor, and the node reads it through the holder as every held adapter
   (`pipe_io`). A failed check, a refused `Keep`, a lost answer or pipes it cannot read end it there and fail the start.
4. **How it was launched:** `Confined`, so the sign-in plan and `skip_permissions = confined_only` count it as confined. Its error
   output goes to the holder's, as every held adapter's does, no longer to the node's.
5. **The record and the take-up** are step 5's, with one change of order (agent-246): the next node checks the run
   (`confined_take_up`) *before* it adopts it, and adopts it with that result, so the skip policy judges it once, as what it is.
   Its Git file is taken over only after the adoption succeeded, the recorded process checked once more then. One that does not
   check out is adopted as unconfined and its level becomes `off`.
6. **Taken up before its first tick (t-9709):** a pipe agent is taken up only when the ledger names this holder and a session
   bound to its run. Right after a held adapter's `AgentStarted`, before its start answers (and after an automatic restart's), the
   node writes in one write what the tick would: the holder, the process, the session and capabilities with `adapter_run`, the
   level and how the holder confined it, all from one supervisor snapshot and only while that run is the entry's. The tick's
   own writes for a held adapter take the run of the snapshot they were read in and are dropped once the entry's run is another; a
   new run's `AgentStarted` clears the earlier run's session. **The limit:** an adapter whose node is lost between the holder's start
   and that write (its start had not answered) is ended by the next node; a failed write is logged and the tick writes it again.
   Node-run adapters are not in the spawn record (t-6472's fallback is for terminal agents only).

`sandbox.hold` is on by default since its own commit, after the plan's real-run proofs and the maintainer's decision;
`sandbox.hold = off` in the node's policy turns it off (read at the node's start, as every line).

### Tested (step 6)
- **The platform** (`start_step_piped_held.rs`, the real start step):
  - the five descriptors are the image, a socket, and pipes the right way round;
  - on `NotHere` the program runs here confined, seeing what the node's own start through the step gives it, and ending its tree
    ends what it started below it;
  - an ask that fails runs nothing;
  - every copy of what went beside the ask is closed once the call returns;
  - an unconfined start is never asked.
- **The real node** (`node_start_step.rs`, the fake agent's adapter):
  - a held confined adapter is the holder's child with `NoNewPrivs`, its session open, and the ledger's record;
  - it outlives its node, and the next node takes it up still confined: in `bypassPermissions` under
    `skip_permissions = confined_only` it is not refused;
  - a prompt reaches it and its states come back after the take-up;
  - its stop ends it and removes its Git file;
  - with the check failed by the seam, its level becomes `off`, the record goes, and it is refused as an unconfined adapter is;
  - a lost `Keep` answer fails the start and leaves nothing running.
- **Red proofs:** each test is seen failing with its piece removed: the holder never asked, the take-up classified as unconfined at
  the adoption (the order before agent-246's read), the `off` write for adapters, and the end after a lost `Keep` answer.

### Tested (step 5)
- **The real node** (`node_start_step.rs`):
  - a node takes up the held confined agent the node before it started;
  - the level stays `worktree` with the record;
  - the Git file is kept while the agent runs and removed when it is stopped;
  - with the check failed by the seam, the level becomes `off` and the record goes, while the agent runs on and its Git file
    still goes with it.
  - a held confined agent given the mesh (`[mcp]`) reaches it through its own `agora mesh stdio` bridge, started from inside its
    confinement: before its node stops, not with no node there, and again after the next node took it up. In CI's namespace job
    this also runs inside the agent's own namespaces.
- **The ledger:**
  - the record is kept through a restart, and an entry from before reads as before;
  - a word, name or folder the node does not write is dropped;
  - a reader that knows none of the keys reads the rest of the entry as before (same version, unknown keys ignored).

  By hand, a 0.3.80 node read a ledger this version wrote: it listed the agent, then wrote the entry again without the keys.
- **`take_over`:**
  - other names, another folder, a path that goes up and back, and a link in the file's place are all refused;
  - after the check, a link, or another regular file put in the file's or a companion's place, is not removed;
  - the folder swapped for a link after the check removes nothing outside.
- **Red proofs:** each test is seen failing with its piece removed: the link check in `take_over`, the removal through the files
  held open, and the `off` write at a take-up
  that does not check out. A data folder named by another spelling than its real path also left the Git file behind; this was
  found and fixed while building.

### Tested (step 2, `crates/agora/tests/hold_step.rs`, Linux, a real holder)
- **The step and its descriptors:** the step runs from the image as the holder's child. Its environment is empty
  when the holder keeps its limit on open files. When the holder raises it, the step gets only `AGORA_GIVEN_FILES`
  with the original soft limit. It holds nothing of the holder's beyond its socket and `/dev/null`.
- **Listing:** it is listed only after `Keep`, and its id is taken meanwhile.
- **Refusals and endings:**
  - a step that refuses runs nothing and leaves no zombie;
  - a starting agent ends on `Stop`, on `Release` and when the link closes;
  - a step outlives no holder (the parent-death signal);
  - a pipe agent is kept and its output reaches the node;
  - descriptors of the wrong kind start nothing.
- **Admission:** a program the step started is refused on the holder's link, because it is not the lock holder's child (a
  `python3` client).
- **Red proofs:** each test is seen failing with its piece removed: the parent-death signal, the reap, the end on detach and the
  kind check. The `cloexec_from(3)` in the step's start is a second guard: the holder already closes what it inherited when it
  starts.
- **Full holder:** `hold::tests` checks that a full holder answers `NotHere` before looking at anything.

### Tested (step 1)
- **The frames:** each new frame encodes and decodes back and matches its fixture, and damaged frames are refused.
- **The descriptor counts:** each start says how many descriptors it needs.
- **Descriptors on the wire:** three and five travel in order and arrive close-on-exec, six are refused before anything is sent, and
  the single receive closes all but the first. A frame whose every byte carries five is read with six kept.
- **The holder** (`hold::tests`): with the right count it answers `NotHere`; with two, or six sent in two receives, `BadRequest`; on a
  link of version 6, `BadRequest`; and `Keep` with nothing starting, `UnknownAgent`. After each refusal the link serves the next
  `List`.
- **Negotiation:** a node of version 7 is taken by a holder of every older version through the chain, and a holder of 7 takes a node of
  every version.

## Kept confined start (Windows, link version 8)

A confined agent on Windows survives its node's restart when the holder starts it ([ADR-0160 Amendments C and D](../adr/0160-a-confined-agent-starts-without-forking-the-node.md),
card t-11636). Version 8 adds the two frames for that. Slice 2 added the frames, their encoding and the holder's refusals, without
speaking the version. Slice 3 is the Windows holder's start, and from it every build speaks version 8: a node greets with 8 first, and a
holder anywhere but Windows answers `StartKept` `NotHere`. The node's use of it (slices 4 and 5: the start, the take-up after a node restart, and the sweep of grants no kept job needs) is
on since the card's step D (a real node restart on WHITE, 2026-12-21), wherever Windows confinement is on.

### Version negotiation
Version 8 is version 7 plus the tags below. Nothing of 1 to 7 changes.
- The node says `Hello(8)` with its `Challenge` (the proof is asked as for 3).
- A holder of 1 to 7 answers `Refused(VersionMismatch, 1)`, and the node greets it again with 7, then down the chain as before.
- `StartKept` on a link of less than 8 is `Refused(BadRequest)`, and before `Attach` it is `Refused(NotAttached)`, in that order.
- A holder anywhere but Windows answers `StartKept` `NotHere` (nothing ran).

### New frames

| Tag | Direction | Name | Body | Beside the frame |
| --- | --- | --- | --- | --- |
| 21 | node to holder | `StartKept` | `mode: u8` (0 terminal, 1 pipes), then the body of `StartAgent` (mode 0: `Start`'s fields, then `pass_env: option<text>`) or of `StartPipe` (mode 1), then `token: u64` | none |
| 78 | holder to node | `SpawnedKept` | `agent: text`, `pid: u32`, `process: u64`, `job: u64`, `job_name: text`, `terminal: bytes` | none |

- **Every handle number names a handle in the receiver's own table**, put there by the sender with `DuplicateHandle`: the node puts
  the token in the holder, and the holder puts the process, the job (and a terminal reference's two pipe ends) in the node. The
  receiver checks each value's kind before it uses it; a value of the wrong kind is `Malformed`, and nothing it names is closed
  (Amendment D decision 6).
- **`terminal`** is a terminal reference as `StartedRef` carries (mode 0), at most `agora_platform::TERMINAL_REF_MAX` bytes, or empty
  (mode 1). The frame does not carry the mode, so the codec cannot match them: the node, which knows the mode it asked for, refuses a
  `SpawnedKept` whose `terminal` is empty for mode 0 or not empty for mode 1, and closes both its copies (slice 4). An agent on pipes is read and written after `Keep` through `PipeRead`, `PipeWrite`, `PipeData` and `AttachPipes`,
  unchanged.
- **`job_name`** is the kept job's name: exactly `Local\agora-keep-` and 32 lowercase hex digits (`kept_job_name_fits`). Any other
  name, which might open another object, makes the frame `Malformed`.
- **An agent id longer than a held agent's, or empty**, a mode other than 0 or 1, and (in `SpawnedKept`) a reference past its bound
  make the frame `Malformed`.
- **`SpawnedKept` decodes only where terminals travel inside the frame** (Windows), as `StartedRef`; elsewhere it is `Malformed`, as an
  unknown tag is.
- **`Keep` (20) is unchanged**: once the node's check passed, the holder resumes the agent and answers `Ok`. Until then the agent is
  starting, in no list, and a link that closes first, or the holder's timeout, ends it with its job (`TerminateJobObject`).

Golden fixtures, each a new file: `hello-v8`, `start-kept-terminal`, `start-kept-pipes`, `spawned-kept-terminal`,
`spawned-kept-pipes`. No published fixture changes; `Spawned`'s stays as it is.

### The holder's start (Windows, slice 3)
The holder answers a `StartKept` in this order (`crates/agora/src/hold.rs`, `start_kept`):
1. **The token's kind** (decision 6): the value must name a primary token in the holder's table (`agora_platform::KeptToken`).
   Anything else closes the link, and nothing the value names is closed. From here the token is the holder's, closed once on every
   way out: after the process exists, or on any refusal below.
2. The id and argv (`BadRequest`), the id free (`AgentExists`), room (`Failed`). A `pass_env` is `BadRequest`: no descriptor can
   come beside a frame on Windows.
3. **The start** (`agora_platform::SuspendedStart`): a new kept job (`Local\agora-keep-` and 32 random hex digits, kill-on-close,
   no breakaway, a terminal's limits), the agent created suspended in it under the token. A terminal agent gets a new pseudo-console
   and the command line, environment and folder every held terminal gets (`conpty::command_line`, `held_environment`, `wide_cwd`).
   An agent on pipes gets its input and output pipes, the holder's standard error (none when the holder has none, as a `StartPipe`
   program's `Stdio::inherit`), and no window (`CREATE_NO_WINDOW`, as `StartPipe`'s).
4. **`SpawnedKept`**: the process duplicated into the node with query and wait access only, the job with `JOB_OBJECT_QUERY` only
   (neither can end the start), and for a terminal its two pipe ends as a reference. A start whose handles cannot be duplicated is
   `Failed`. A frame that cannot be written closes the node's copies, ends the start and drops the link.

Until `Keep` the agent is starting: in no `List`, counted toward the holder's room and its id. A `Stop` or `Release` (answered as for
a step start), the link closing, the holder's end, or 30 s without `Keep` (`KEPT_START_TIMEOUT`; Amendment C says only "a short
timeout", and the node's check is local and quick) ends it with its job (`TerminateJobObject`), whatever copies the node still holds.
The holder serves one request at a time, so a `Keep` being served is never timed out.

`Keep` resumes the agent (its thread must have been suspended exactly once), then it is an ordinary held agent (a terminal, or a pipe
agent read and written through the pipe frames), then `Ok`. A resume that fails ends the start and is `Failed`. A kept agent outlives
the link like every held agent. Until the node records the kept job's name (slice 5), the node reads a kept agent's use from its
process tree, not from its job (ADR-0197's section 1 on Windows names jobs `agora-job-<pid>-<creation time>`, which a job made before
its process cannot be).

For slice 4 (the node, built in 4a below): the node refuses a `SpawnedKept` whose `terminal` does not fit the mode it asked for, and
closes its process and job copies right after decision 2's check (on a pass as on a refusal or a failed `Keep`). A node that kept the
job's copy would keep a job whose holder died alive until the node let go (agent-249's S1 N4); slice 5 reads the job by its recorded
name and needs no copy.

### The node's request and check (Windows, slice 4a)
Not called by a node's start yet (slice 4b records the start and grants the hook settings; slice 5 takes it up). Terminal agents
only: a confined adapter does not start on Windows at all yet, so the node never sends mode 1 (`docs/backlog/follow-ups.md`).
- **The token** (`agora_platform::HolderToken::push`): made from the holder's primary token, and duplicated into the holder through
  the handle the link pinned by the holder's start time, after that start time is read again through the same handle. The copy has
  `TOKEN_ASSIGN_PRIMARY`, `TOKEN_DUPLICATE` and `TOKEN_QUERY`, the least a real kept start was seen to run with. Until the whole
  `StartKept` frame is written the copy is the node's to close in the holder (a link below 8 is sent nothing and the copy is closed);
  once it is written the copy is the holder's, which closes it on every path, and the node never closes it again.
- **The answer** (`Client::start_kept`): `process` and `job` are imported by kind (`agora_platform::KeptCopies::import`): the process
  value must be a process whose id is `pid`, the job value a job that process is in, and a `pid` that is the holder's or the node's
  own is refused before either is read (the node holds handles to both). A value that fails is `Malformed` and the link closes; the
  node closes exactly the values it verified (a passing process value), never one that failed, which may name another of its
  handles. A `SpawnedKept` for another agent, with no terminal reference, or with one that does not import, is `Malformed` too: the
  node closes both verified copies and sends `Stop` for the agent it asked for before the link closes. A job name that is not a kept
  job's does not decode, so nothing of that frame is closed.
- **The check** (`KeptCopies::check`) is decision 2's on those copies; they are closed when dropped, right after it, on a pass as on a
  refusal. `Keep` of a kept start carries nothing beside it (`Client::keep_kept`): the holder holds the console.

### Tested (slice 4a, Windows)
- `crates/agora/src/hold.rs` (`kept_tests`), the node's client against the holder in one process: a kept terminal start is pushed a
  token, answered, checked, kept, and its exit code listed, its process and job copies closed right after the check; a start whose
  check fails is ended with `Stop` and a later `Keep` is `UnknownAgent`; a token whose frame never went out is closed in the holder;
  against a faked holder: an answer for another agent, without a terminal, or with one that does not import closes the verified copies
  and sends `Stop`; a bad job name closes nothing; a job value that is no job of the process closes the process copy only, a bad
  process value closes nothing, and a handle the node holds for something else, given as either, stays open; a token whose frame went
  out is not closed by the node after a refusal. `winkeep`: an answer naming the holder's pid or the node's own closes nothing.
- Red controls on WHITE: without the job's `IsProcessInJob` check, without closing an unsent token, without the agent check, and
  without the pid rule, the test that covers each fails.

### Tested (slice 3, Windows)
- `agora-platform` (`winkeep`): only a primary token is imported, and a refused value is not closed; the node's copies cannot end
  the start (`TerminateProcess`/`TerminateJobObject` on them fail with `ERROR_ACCESS_DENIED`), and decision 2's check passes on
  exactly those copies; an export that is not delivered leaves nothing in the node; an unkept start ends when dropped; a kept agent
  on pipes and one on a real pseudo-console run only once resumed, and their output and exit codes are read.
- `crates/agora/src/hold.rs` (`kept_tests`): a kept agent on pipes runs once kept, its output comes through `PipeRead`, and it
  outlives a closed link; a kept terminal agent carries a reference and its exit code is listed; an unkept start ends on a closed
  link, on `Stop` and at the timeout, each time freeing its id; a starting id is taken; a token that is none closes the link; a
  `SpawnedKept` that cannot be written ends the start; a `Keep` after the timeout is `UnknownAgent`; the token is closed after a start,
  after `AgentExists` and after a refusal for room, and a value that is no token is never closed.
- Red controls on WHITE: with the link close keeping unkept starts, with no timeout, and with the process copy duplicated at the same
  access, the tests that cover each fail.

### Tested (slice 2)
- `crates/agora-node/tests/holder_link_kept_format.rs`: each fixture both ways. Each request is also composed by hand from the
  published `start-agent` and `start-pipe` fixtures, and each reply from its fields, so the order of the fields is pinned. Every cut,
  a trailing byte, mode 2, ids and references past their bounds, job names of any other form, and each bound itself (Windows) are
  tested.
- `crates/agora/src/hold.rs` (`a_kept_start_is_refused_in_order_and_the_link_kept`): `BadRequest` on link 7, `NotAttached` before
  `Attach`, `NotHere` after it, for both modes. The link serves the next request after each, and nothing starts.

## Report tokens (ADR-0118 Amendment E, link version 9)

A run taken up by the next node keeps its report token (ADR-0118 decision 2 and its Amendment E, t-12359). The node gives the token
to the holder after a start the holder made; the holder keeps it in memory with that agent and hands it back only with that agent's
terminal, on the answer to `Attach`. Nothing of version 8 changes; a holder speaks versions 1 to 9.

### Version negotiation
A node sends `Hello(9)` first. A holder of version 8 or older answers `Refused(VersionMismatch, v)`, and the node greets it down the same
chain as before (8, 7, …). On such a link nothing below is sent or taken, and a taken-up run is read from its screen until its next
launch, as before the amendment.

### New frames
| Tag | Direction | Frame | Body |
| --- | --- | --- | --- |
| 22 | node to holder | `RunToken` | `agent: text`, `pid: u32`, `token`: 32 bytes (no length before them) |
| 79 | holder to node | `TerminalToken` | `agent: text`, `pid: u32`, `token`: 32 bytes |

The 32 bytes are the token the node puts in the agent's environment (`AGORA_REPORT_TOKEN`, their 64 hex digits). A frame with a cut or
extra byte, or an agent id that is empty or longer than `MAX_AGENT_ID`, is `Malformed`. Neither frame's `Debug` names a byte of the
token (`ReportToken`), so no log line made from a frame holds one. Golden fixtures: `hello-v9`, `run-token`, `terminal-token`.

### The holder's rules
- **Keep.** `RunToken` is answered `Ok` and kept only when the link speaks version 9, this link started that terminal agent (`Start`,
  `StartAgent`, `StartPassing`, or a confined start it kept with `Keep`) as process `pid`, the agent is held and has not ended, its
  process is `pid`, and it has no token yet: the first one wins. Anything else is `Refused(BadRequest)` and nothing is kept, so no
  link can plant a token for a run another link started, and a retry cannot change it.
- **Hand back.** In the answer to `Attach` on a link of version 9, right before a running agent's `Terminal` (or `TerminalRef` on
  Windows), the holder sends `TerminalToken` with the token it keeps for that agent's process. It sends none for an ended agent, one
  whose terminal cannot be handed over, or on a link of version 8 or older; it keeps the token for the next take-up.
- **Forget.** The token is forgotten (its bytes overwritten, best effort) when that agent's process ends, on a `Stop` that names it
  (also a `Signal` that ends it), and when it is released or a new agent of the id is started. It is never written to a file or to
  `hold.log`.
- **No core.** On Linux the holder makes itself not dumpable (`PR_SET_DUMPABLE`) right before it keeps its first token, and stays so,
  so a crash writes no core holding one. A holder that keeps none is as before. Its agents get their own setting back when they run
  their program.

### How the node uses it
- After each start the holder made (and kept), the node sends `RunToken` with the run's token, on the session it holds then; a
  refusal is logged without the token (`holder: … keeps no report token`) and the run is read from its screen after a take-up. A
  host-mode run's token is given too (ADR-0190 Amendment D); its mode is in the node's ledger, never on this link.
- In `Attach`, a `TerminalToken` is taken only when the next frame is the `Terminal` of the same agent and pid, with its terminal; any
  other next frame drops it. The take-up then gives it to the run's terminal (the report token only, not the open-URL token of ADR-0196)
  when self reports are on and the agent's kind gets a token at launch (`[hooks]` or `[status_line]`, or for a `[host]` kind when the
  ledger also has the run's mode); otherwise it is dropped. The
  link it came on is one whose holder proved itself (ADR-0137).
- The last accepted sequence is not passed on: the run's reports start above the take-up's wall-clock time in microseconds, the hooks'
  own default sequence, and the first `stale` refusal of a run is logged once.

### Tested
- `crates/agora-node/tests/holder_link_token_format.rs`: each frame against its fixture and composed by hand from the table above;
  cut, extra-byte and empty-id frames refused; a token printed through `Debug` names no byte; a token reads back from its hex and
  nothing else does.
- `crates/agora/src/hold.rs` (unit, Unix): a token is refused for another pid, an agent not held and a second time (the first wins),
  taken for the run this link started, sent right before that run's `Terminal` on two take-ups in a row, refused from a link that did
  not start the run, and forgotten on `Stop`; a link of version 8 neither gives nor gets one; an ended run keeps none.
- `crates/agora-node/src/holder_link.rs` (`token_attach_tests`): the node keeps a token only for the same agent and process, with its
  terminal; a `TerminalToken` on a link below version 9 fails the attach.
- `crates/agora/tests/hold_step.rs` (Linux, a real holder): a run kept through `Keep` (the confined start) refuses a token before
  `Keep`, takes it for the pid its `Spawned` named, and the next node's `Attach` gives it back with that terminal.
- `crates/agora/tests/hold_node.rs` (Unix, a real node and holder, the agent a stand-in that keeps the hooks file it got at launch):
  after a node restart the taken-up run has the token it was launched with, a report numbered 1 is refused `stale`, the launch's own
  hook command reports, and no file under the node's home or the agent's folder holds the token. Red on the build before this
  version: the report was refused (`disabled`). A confined run keeps its token the same way, and a second confined start after
  the holder keeps a token still runs in it; both need namespaces of the agent's own, so they skip on blackview and gmktec (Ubuntu's
  user-namespace restriction) and run, never skipped, in CI's `linux-namespaces` job. On Linux the holder's `/proc` entry belongs to
  root (not dumpable) once it keeps a token, and to the user before.
- Mutants seen red: the node dropping the token, the holder never handing it back, a token taken from any link, `Stop` keeping it,
  no sequence floor, and the holder left dumpable.
- By hand on blackview: a node of this version with a holder of 0.3.90 (version 8) starts and takes up the run as before, and the
  run's report is refused `disabled`, as before the amendment.

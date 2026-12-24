# A machine that restarts with 20 agents: who comes back, with what, and what is lost

2026-12-23, blackview/agent-313, t-13857 (findings F519170 to F519189; one taken, F519170, below), on the binary of 9833acc1d
(190930b74 and the hub team retry), a debug build. It does not hold 6b38cc7ad and 488ff6992 (t-13820: a start no longer runs Git for
kept agents), which change how long a start takes, not who comes back. The facts under
[ADR-0210](../adr/0210-pause-all-agents-before-a-restart.md) (Proposed).

**How it was tested.** Scratch homes only (`AGORA_HOME` under the tester's cache), each with one hub on its own port and one node on the
same machine, both started by the front door (`agora`, `ui = "none"`); the agents' one project lives on this machine only. Agents of four
fake kinds: `k` (structured, the fake adapter), `probe` (a terminal kind with a session id and `[resume]`), `nosess` (a terminal kind
without a session id), `bsess` (a real `bash` with a session id, `[resume]`, a `continue_argv` and `continue`, and a `[[rules]]` line that
reads "esc to interrupt" on its screen as `working`; the commands typed into it act on the mesh as that agent), and the built-in `shell`.
The restart was played as a reboot plays it: TERM at once to the hub's and the node's supervisors, the keeper (terminal holder) and every
agent's process and process group, KILL to anything left after 10 s (nothing was left in any run), and `agora` again 2 s later, so the
machine was away about 15 s. A pid is signalled only when its command line or environment names the scratch home. No real machine and
no real agent was touched. The policy is the person's switch in `machine.toml`: `resume = "ask"` or `resume = "auto"` (the front door
passes `--resume auto`); the node's policy file has no `resume` line, so under `auto` every kind and folder is covered.

The 20 agents, in id order: 1 to 4 `bsess` (1 claims a card and sends 3 a message, 2 holds a lease, 3 has that message unread, 4 claims
a card and holds a lease; the leases are for 7200 s); 5 `k` after one answered prompt; 6 `k` idle; 7 `k` with an open permission
question; 8 `k` stopped by the person before the restart; 9 to 12 `probe`; 13 and 14 `nosess`; 15 and 16 `shell`; 17 and 18 `k` idle;
19 `bsess` at work; 20 `k` in the middle of a turn (the fake turn stays open up to 60 s).

Runs, each in a fresh home: with the agents running, `ask` twice (h5, h11) and `auto` three times (h6, h7, h12), each `auto` run
followed by a second restart within 10 minutes; with every agent stopped by hand before the restart, `ask` twice (h8, h13) and `auto`
once (h9); and 20 `k` agents under `auto` for the limit (h10). h5 and h6 had an idle `k` as agent 19; h11 to h13 also follow the
unread message through the inbox folder at each step and read the sender's inbox, and h11 resumed agents 1, 3, 7 and 19 by hand.

## The table

| | `resume = ask` | `resume = auto` |
|---|---|---|
| Comes back by itself | none: 19 interrupted, "not covered 19" | 15 of 19: every one with a session id (`k`, `probe`, `bsess`); 8 at once, the other 7 five seconds later |
| Same id, folder, conversation (session id) | yes, on Resume (h11: 1, 3, 7, 19) | yes for all 15 |
| Without a session id (`nosess`, `shell`) | offered as Start again | offered as Start again ("no session 4"): a new conversation |
| Stopped by the person before (agent 8) | stays stopped | stays stopped |
| Open permission question (agent 7) | **stays pending** in its conversation while the agent is interrupted; it becomes cancelled only at a Resume (h4, h5, h11; see F519170) | cancelled as the node resumes it, then idle; it does not ask again |
| A terminal agent at work (agent 19) | a person's Resume carries no message, as the manifest spec says (h11) | resumed with its kind's one carry-on sentence, received whole as the last argument (h12; h7 the same, sentence not captured) |
| A structured agent in a turn (agent 20) | interrupted, "working" | back by itself, idle; no carry-on (no structured kind has one) and nothing says the turn was cut |
| Claims (agents 1 and 4), project on one machine | gone, with the cards | gone, with the cards |
| Leases (agents 2 and 4, 7200 s, ~15 s away) | gone | gone |
| Unread message (agent 3) | gone at the node's start, also after a Resume | gone at the node's start, though agent 3 came back by itself |
| The sender (agent 1) | told nothing | told nothing |
| What the window has to say | each interrupted agent with Resume or Start again (the node's list: `interrupted resume` / `interrupted start-again`) | the 15 running, the 4 offered Start again |
| The node's count line | `resume: 19 interrupted at start, 0 to bring back (not covered 19, no session 0, in cooldown 0, over the limit 0)` | `resume: 19 interrupted at start, 15 to bring back (not covered 0, no session 4, in cooldown 0, over the limit 0)` |

Every run of a column gave the same rows. The front door's start after a restart took 1.0 to 2.0 s.

**The limits.** The second restart within 10 minutes under `auto` (h6, h7, h12): `20 interrupted at start, 0 to bring back (no session
5, in cooldown 15)`: the 15 that came back by themselves the first time stay offered (`AUTO_RESUME_COOLDOWN_MS`, 10 minutes); the fifth
without a session is the observer shell started in between. With 20 `k` agents under `auto` (h10): `20 interrupted at start, 16 to
bring back (over the limit 4)`: agents 1 to 16 came back (9 running after 5 s, 16 after 10 s), 17 to 20 stay offered with Resume
(`AUTO_RESUME_TOTAL`, 16, in id order). In the mixed set of 20 the limit never binds: 15 have a session.

**Stopped by hand before the restart** (h8, h9, h13): every agent is `stopped`, nothing is interrupted, nothing comes back by itself
under either policy (`0 interrupted at start`), and the node's list shows them as `done stopped` with no action word; a person's Resume
of a stopped agent works (agent 3, same session). The stop itself ends what the restart would have ended: the claims and leases go back
at the stop, the open question is cancelled at the stop (h8, h9), and the unread message is gone at the stop (h13: in the inbox folder
before it, gone after it), since a person's stop is a `request` end and such a run is not kept for mail. So stopping first loses the
same things, earlier and by the person's own hand; what it adds is that nothing comes back by itself.

## Lost without a word

- **The unread message.** In the inbox folder after the kill, gone after the node's start (h11, h12: one file holds it after the send
  and after the kill, none after the start and none after the Resume). This is what the spec says: a run's inbox file "goes when the run
  ends, and a file of a run nobody takes up goes at the node's next start" ([mesh tools](../specs/mesh-tools.md), "An agent kept across a
  node restart keeps its inbox"). The keeper ends with the machine, so no run is taken up, and every inbox goes. The sender had its
  message id, and its own inbox holds nothing about it (h11, h12); the receiver never sees it.
- **The turn of a structured agent at work.** It comes back idle; its conversation shows the half turn, then only "The conversation goes
  on here; what is above is from before it was resumed." The carry-on sentence (ADR-0060 Amendment A) is a terminal kind's
  `[resume] continue_argv`; no structured manifest has one.
- **Cards and claims of a project on one machine**: the node keeps that board in memory, so `task_list` is empty after the restart, the
  cards themselves too. Known: F518958, [ADR-0125](../adr/0125-review-a-task-before-accepting-it.md) Amendment D (Proposed today) keeps
  them. A project shared across machines (the hub's board) was not tried.

Leases going back at a restart are said by the spec: a node that starts again ends its agents' board role unless the keeper kept the
run, and here none was kept.

## F519170: an interrupted agent's permission question stays open

Under `ask`, agent 7's question (`PERMISSION_OUTCOME_PENDING`) is still pending in its saved conversation after the restart, in all
three `ask` runs (h4, h5, h11), while the agent does not run and nothing can answer it. Control: stopped by hand, the same question is
cancelled at once (h8, h9); and under `auto` and at a person's Resume it is cancelled as the conversation is loaded again (h6, h11). The
schema's word for it is `PERMISSION_OUTCOME_CANCELLED`, "the turn was cancelled, or the agent went away, before anyone decided". From
reading: pending questions are cancelled when a transcript is seeded (`chat/entries.rs`, `Transcript::seed`), which happens only for an
agent taken up or resumed; an agent left interrupted at the start is never seeded, and the window's older pages of it come from that
file (`ChatBoard::history`). The window draws a pending entry in the "needs you" style with its waiting words. Red test:
`crates/agora-node/tests/session_resume.rs` `an_interrupted_agents_open_question_is_cancelled_in_its_conversation` (red twice: pending
after 10 s). The fix seeds every interrupted agent's conversation at the node's start, as a take-up does, which cancels its open
questions and drops its queued prompts.

## Not tried

The first three rows are card t-13898; the first two were run since (2026-12-23, evening).

- **A helper with its parent** (run through the ledger's own record of a helper, `make_helper` in
  `crates/agora-node/tests/session_resume.rs`; a window's `agent_start` answer was not used). On `auto` a helper comes back after its
  parent by the agents' numbers (agent-9 before agent-10). A helper whose parent did not come back by itself (no session of its own, or
  in its cooldown) stayed offered for good, even after the person started the parent again (F519171). Now it waits for that parent for
  an hour from the start and comes back with it, link by link in a chain, under the resume setting as it reads then (e4bfc51b5).
- **Prompts waiting in an agent's queue** (run). The first try went straight to the fake adapter because it did not report its turns;
  the node queues only for an adapter that does (`--turns`). With a turn held open and a prompt queued behind it: on `ask` the prompt
  leaves the conversation and one notice says it was not sent (`adapter.queue_dropped`), and the next start reads nothing in; on `auto`
  the agent comes back by itself, the prompt is not sent to it, and the conversation says so once. Tests
  `on_ask_a_prompt_queued_at_the_restart_is_dropped_once_and_said` and `on_auto_a_prompt_queued_at_the_restart_is_not_sent_and_said_once`.
- **What the window shows**, as pictures (run once, 2026-12-23 evening: a scratch hub with two nodes, the added node stopped as
  `agora down` stops it and started again; a shell and a chat agent with a session that had asked a question; both themes; kept
  outside the repository). The list shows both under their machine as stopped, with Start again and Resume; the agent's page says
  "Stopped with its machine" with both buttons. But its conversation still showed the question as waiting for the person: the start had
  written it cancelled into the agent's file (F519170), but the restarted node answered the window with `agent.not_found`, so the window
  kept the lines it held.
  Taken again on 2026-12-24 with main at b422602ba, where a node reads an ended agent's conversation from its file (t-13973): the
  question reads "Not answered", in both themes. The shell's page says that its output is no longer available. The full page of one agent
  (`#/agent/…`) offered neither Resume nor Start again at desktop width; since t-14151 it does, as the Agents place and the phone. The
  agents over the limit were not looked at in pictures.
- **A project shared across machines**: claims and leases there go through the hub's board, another path.
- **Another boot.** The agents' identities hold the boot id (`/proc/sys/kernel/random/boot_id`) and there is no test hook for another
  one; every process was gone, so no identity could match anyway. A same-boot run does not show a wiped runtime folder or tmpfs, or pids
  reused by the new boot.
- **A power cut** (KILL at once, nothing written at the end): not run here; the Windows review of 2026-12-22 has it.
- **`resume = auto` in the policy file** with kinds and folders, the other path: only the front door's switch was run.
- **Real agents** (Claude Code, Codex): none started.

Once (h4) the first `agora` after the restart ended with exit 1 and started no node; the hub's log has "Another process (process
109828) already looks after the Agora service on this Agora folder; this supervisor ends.". It did not happen again in 27 restarts
(h5 to h14, 15 of them in a loop with 20 agents running). agent-36 made it on demand on macOS: when the front door's synced write of
the supervisor's pid into the role's lock takes longer than the supervisor's 5 s hand-over wait (`HANDOFF`, `supervise.rs`), the
supervisor gives up naming the front door's own pid, the front door then sees its supervisor gone and exits 1 before the node. h4 ran
while blackview's disk was 89 % full under two builds; the hub lines after it are the next `agora`'s, which started the hub itself. A
start at boot that ends so brings nobody back; the fix is F518964 (agent-36). In h3 the restart had missed the hub's supervisor (the
tester's fault); h3 and h4 are not in the table.

The scripts are in the tester's cache (`t857/run.py`, `reboot.sh`, `mkhome.sh`, `table.py`, `mesh.py`), with the ledger, lists,
inbox traces and logs of every run.

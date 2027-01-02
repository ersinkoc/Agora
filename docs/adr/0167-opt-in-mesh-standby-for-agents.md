# ADR-0167: Opt-in Mesh standby for agents
Status: Accepted (the maintainer explicitly approved ADR-0167); Amendment A Accepted 2026-12-10; Amendment B Accepted 2026-12-11; Amendment C Accepted 2026-12-19; Amendment D Accepted 2026-12-24

## Context

`inbox_wait` wakes a client that is already waiting. When the client finishes its turn or loses its connection, its node keeps the
Inbox but the waiting call ends. The leader currently has to infer reachability from a reply. ADR-0147 Amendment C keeps the unread
count for agents a person works in and limits the optional typed notice to eligible helpers and dispatched tasks.

On Blackview an agent received a leader's test message inside `inbox_wait` and returned to standby. The same test sent to a different
machine first needs an ordinary Mesh message and a reply, because `ask` is local. A delivered message and an agent's confirmed
receipt are distinct observations.

## Decision

1. The owner can enroll a specific running agent in standby, subject to the node's local policy. Enrollment is off by default and
   bound to the current run. A stopped agent stays stopped. The hub and the project leader have no authority to enroll agents on
   the owner's behalf.
2. An open `inbox_wait` is the first route. When it ends because the client's turn ended, the node retains the Inbox and its read
   mark. A supported runtime may offer a node-bound way to request a fresh Inbox-reading turn outside terminal input. The node
   sends a fixed instruction to read the Inbox. The runtime receives Mesh message bodies only through its own Inbox tool, with
   their existing provenance.
3. Coalesce unread direct messages and handoffs for the opted-in run into one wake. A project broadcast, presence change or empty
   timeout does not start a turn. Require an idle runtime and defer while a person is entering input or an approval or task prompt
   is pending. Recheck the run and its consent immediately before initiating the wake. Keep the read mark on failure and bound
   retries so a quiet project and an unavailable runtime consume no recurring model turns.
4. Report whether a run is in `inbox_wait`, has only an unread count, or supports a wake under the owner's opt-in. The leader can
   correlate that status with a direct acknowledgement. Keep ordinary replies and task assignments under existing Mesh rules.

ADR-0147 Amendment C remains in force. A runtime with only a terminal input path keeps the existing Inbox and unread-count
behavior. Node-local delivery and the Inbox remain available when the hub is unreachable.

## Verification before implementation

First confirm which supported runtimes can open the same run's next turn without writing to its terminal or impersonating the
person. Use a disposable agent and test cross-machine delivery, handoff coalescing, a simultaneous person prompt, stale enrollment
after a restart, unsupported runtimes and reconnect with unread messages. Measure model turns with no messages and with a burst.
Any wire changes need their own schema review and explicit maintainer approval before coding.

## Amendment A (Accepted 2026-12-10, proposed the same day): an idle terminal agent is woken under the owner's machine policy

Status: **Accepted** 2026-12-10 (t-5977), default `leader`, by agent-224 on the maintainer's word to agent-224 the same day: "evet iki
kartı da aç" (yes, open both cards: this wake and t-5974) and "varsayılan blackview'da açık olsun" (the default is on on blackview).
Written on blackview (Claude Code, agent-225) at agent-224's request; the owner's consent is a machine policy as well as the per-run
command, so no command is needed per run. blackview's node policy is set to `mesh.wake_terminal = leader` once the node step lands.

**Why.** A terminal agent that cannot wait on its inbox (its client has no `inbox_wait`, or its turn ended) stays unread until a
person looks: on 2026-12-10 the terminal agent agent-221 (wrongstack) showed "unread" all day while its leader waited for answers.
Decision 2 above reaches only a runtime with a route outside terminal input, so `agora agent standby` refuses a terminal agent
(`unsupported`). The node already types a fixed notice into terminal agents for ADR-0147 (`mesh.tell_idle`), but Amendment C of
ADR-0147 keeps it out of every agent a person started, after a notice and its Enter landed in a session the maintainer had just
opened.

**Decision.**

1. **Consent.** A terminal agent counts as enrolled when the owner enrolled its run (`agora agent standby ID on`, as before), or
   when the machine's node policy line `mesh.wake_terminal` covers it:
   - `off`: only per-run enrollment;
   - `leader`: direct items from the project's leader;
   - `any`: any direct item.
   The node policy file is the owner's own file, so the consent stays the owner's: the hub, the leader and other agents cannot set it.
   The default is `leader`. Any other value, and a policy file the node cannot read, is `off`. A per-run enrollment, or `off` for the
   run (`agora agent standby ID off`), takes precedence over the machine line for that run.
2. **Who can be woken.** Only a terminal agent of a kind whose manifest has `[[ready]]` and `[[typed]]` rules (ADR-0145's startup rule),
   since only those let the node see an empty input box and check its own text before Enter. Any other terminal kind keeps the unread
   count and `inbox_wait` (`unsupported`, unchanged).
3. **What wakes it.** Direct items only, as decision 3: a message, an ask, a reply, a handoff or a task acceptance whose `to` is the
   agent. A channel post, a presence notice or a timeout wakes nothing. Under `leader`, the item's sender must be the project's leader
   as this node knows it (ADR-0155: the run bound to the Leader role in the local team, or in the hub's kept team statement), by its
   node and agent. Items from anyone else wait for the person or the agent's own read. A project with no bound leader wakes nothing
   under `leader`, so an owner who runs no team sees no change from the default.
4. **How.** The same fixed notice (`mesh.inbox_notice`) by ADR-0147's terminal route, never a message body. It is typed only when the
   screen reads idle with the kind's empty input box (`[[ready]]`), and Enter is pressed only after the box shows exactly the notice
   (`[[typed]]`); otherwise nothing is entered (`typed`, `not_ready`, `narrow`, as today).
5. **The person at the prompt.** All of ADR-0147 Amendment C's reasons hold, and these gates answer them:
   - never before the run's first finished turn (Amendment C point 3), so a session a person just opened is never touched;
   - never within 120 s of the last input any client typed into the agent's terminal (the node keeps it per terminal);
   - never while the box holds text, the person's own included (point 4);
   - never for a `#project` post or a presence notice, which caused the reported case (point 3).
   Residual risk: a person reading an idle agent's screen without typing for 2 minutes sees the fixed notice typed and entered when a
   direct item arrives. A window does not tell the node which pane has focus; that signal would be a schema step.
6. **Bounds.** Unchanged from decision 3: a 20 s grace that coalesces items, one try in flight and at most one a minute, 20 wakes a
   run an hour (`skipped reason=budget`, `agora doctor`), a consent re-check under the supervisor lock right before the notice is
   typed (the run's enrollment, or the machine's line as the node holds it and the run not declined; `skipped reason=consent`; the
   node reads its policy when it starts, as for every line), and read marks never moved by the node.

**Status and audit.** Decision 4's report says which route a run has: `inbox_wait`, a wake (per run or by the machine line), or only
the unread count. `agora doctor` names the machine line's value. Every try is on the existing audit line.

**No schema change.** Enrollment, the policy line, the leader check and the route are node-local. Agents running on another machine
are woken by their own node under that machine's policy.

**Other options.** (b) Default `off`, with the maintainer's machines set on by their policy files: the safest default for other
owners, with one more step for each. (c) Per-run enrollment only, as ADR-0167 stands with only the terminal route added: rejected by
the maintainer's answer.

## Amendment B (Accepted 2026-12-11): mail to an agent whose session ended resumes it, or its sender is told

Status: **Accepted** 2026-12-11 (t-6322), on the maintainer's words relayed by agent-224 the same evening: "every kind of agent must
be nudged somehow when mail comes, even if its session ended", and, on the cards that followed, "do whatever is needed; this is no
joke; agents must always watch their mailbox over the Agora mesh". agent-224 gave the defaults below as the recommended ones and asked
for the text as Accepted. Written on blackview (Claude Code, agent-225). [ADR-0175](0175-every-agent-stays-on-the-mesh.md) decision 3
takes this amendment as its route for ended runs; its decision 6 (delivery states, the sender's notice) is the notice of point 6 here.

**Why.** Amendment A wakes an idle terminal agent; nothing reaches an agent whose session ended. When its process ends (its own
`/exit`, the end of its session, a crash the node gave up restarting), the node takes the agent off the mesh: the broker drops its
inbox, and a message to it is refused (`mesh.recipient_unknown`) or, from another machine, comes back as `delivery_failed`. The
sender learns only that the address is gone, not that the agent could be brought back, and the mail is lost. On 2026-12-11 the lead's
assignments to agents on gmktec and WHITE sat unanswered for over an hour; some of those sessions had ended.

**Decision.**

1. **Consent.** The node policy line `mesh.wake_resume = off | leader | any`, default `leader`: an ended agent of this machine is
   resumed for a direct item from its project's leader (`leader`, the leader known as in Amendment A, including the hub's board's
   own answer, t-6321), or from anyone (`any`). Any other value, and a policy file the node cannot read, are `off`. The owner's file,
   so neither the hub, the leader nor another agent can set it. `agora agent standby ID off` keeps an agent out, as for Amendment A.
2. **Which agents.** Only an agent whose last run **ended by itself**: its process exited, or the node gave up restarting it. The node
   records why each run ended in its session ledger: a person's stop (a window's, the terminal client's or `agora agent stop`), a
   stop by the node's own policy (ADR-0090's refused settings, a start grant's end, the node's shutdown), or the run's own end.
   Never an agent a person stopped, one the node stopped by policy, a forgotten or closed agent, or one whose folder or worktree is
   gone (ADR-0060's resume refuses it the same way). Only kinds the node can resume (ADR-0060: the kind's own session resume, or a
   fresh process in the same folder).
3. **Mail is kept, not refused.** While an agent may be resumed under the line, the broker keeps its address and its inbox *dormant*
   (registered as ended, no connection) instead of dropping them, for at most 7 days after the run ended and within the inbox's
   usual capacity. Direct items are accepted into it as for a running agent. Forgetting or closing the agent, a person's stop, or the
   line turned `off` (at the node's next start) drops the dormant inbox; items then are refused as today.
4. **What resumes it.** A direct item (a message, a reply, a handoff or a task acceptance addressed to the agent) the line covers,
   after a 20 s grace that coalesces several items into one resume. A channel post, a presence notice or a timeout resumes nothing.
   The node resumes it as ADR-0060 does (`agora agent resume`): the same agent id, the kind's own session where it has one, in the
   same folder. Once it is back on the mesh, the items are in its inbox, and the agent is told the way it is reached:
   - an agent that waits on its inbox (`inbox_wait`) or reads it at its start sees them itself;
   - a terminal agent gets Amendment A's fixed notice (`mesh.inbox_notice`) once its screen shows the kind's empty box. For a run the
     node itself resumed for mail, Amendment C of ADR-0147's "never before the first finished turn" does not apply: no person opened
     that session. The other gates hold: never within 120 s of a person's input, never while the box holds text, the typed check
     before Enter.
   Never a message's text, as everywhere in this ADR.
5. **Bounds.**
   - at most 3 resumes per agent an hour, and at most 10 per machine an hour;
   - never while the agent's plan limit (ADR-0156) for its kind and account says `critical` or `exhausted`;
   - one resume in flight per agent; a resume that fails (the folder gone, the start refused) is not tried again for the same items;
   - each try is a line of `mesh-notices.log`: `resumed`, or `skipped reason=<why>` (`resume_budget`, `machine_budget`,
     `plan_limit`, `stopped_by_person`, `not_resumable`, `failed`).
6. **Otherwise, the sender is told.** When a direct item reaches an ended agent that the line does not cover, or that the bounds keep
   from resuming, its sender gets one notice for that item: origin `hub`, from `wake`, a JSON body `{"agent", "unread", "reason"}`
   (`ended` with the reason word of point 5, or `stopped_by_person`), the same notice t-6321 gives for a running agent that could not
   be woken. Data only; the words are the reader's. An item to an agent that cannot be resumed at all is refused as today
   (`mesh.recipient_unknown`, `delivery_failed`).
7. **What the window and the tools say.** The agent's reach (decision 4, `agents_list`, `workspace_status`, the reach file) says
   `resume` for an ended agent the line covers, and `ended` for one it does not, so a sender sees before writing whether its mail
   will bring the agent back. `agora doctor` names the line's value and the agents held at a budget.

**Security.** Mail from another agent can now start a process on this machine. The owner's line consents to it, by default only for
the project's leader; the bounds cap how often; a person's stop always wins; and only the agent's own resume runs, in its own folder,
with its own confinement and settings, never a command or text from the mail. A threat-model row goes with the build.

**No schema change.** The line, the end cause, the dormant inbox, the audit words, the reach words and the notice's JSON body are node
data on existing messages. If the build finds otherwise, it stops and asks.

**Build order** (each step to agent-224):
1. the session ledger's end cause (built: `ledger::Entry::end`, `self` or `request`, only `self` resumable);
2. the broker's dormant inbox, and what drops it (built: kept through a restart of the node; a local handoff held for it, given back
   through the board when it is dropped, its senders told (2b-2a); the node takes a cross-machine handoff or task acceptance for
   the run that ended and carries that run into the next one, no ADR-0109 record rewritten (2b-2b, node); the hub holds a
   shared-board task for a dormant agent its node said `resume` for, delivers to it, and carries the claim into the resumed run
   (2b-2b, hub));
3. the resume on mail, with its gates, bounds and audit (built: `mesh.wake_resume`, `crate::mail_resume`, `resume_agent` `for_mail`;
   the plan limit read per kind from the windows the node last sent; Amendment C's first turn waived for that run's notice);
4. the sender's notice, shared with t-6321's (built: ADR-0175's `delivery_waiting` notice, `notice=gone route=resume`, the reason
   word as audited, `ended` when the line does not cover the items);
5. the reach words, `agora doctor`, mesh-tools.md (built: a dormant agent is listed `ended` with reach `resume`, no word for an ended
   agent that is not dormant; the window's line for `resume` is t-6332's; doctor's `mesh-wake-resume-*`, `mesh-resume-last`,
   `mesh-resume-held`);
6. an end-to-end check with `agora-fake-agent`: a run that ended by itself is resumed by its leader's message and reads it; a run a
   person stopped is not, and the sender is told (built: `--test mesh_notice` for the resume, the stopped agent and the gone notice;
   `a_bound_leaders_message_resumes_an_ended_agent_and_a_developers_does_not` for `leader` on a real node; hub_dial for another
   machine).

**Other options.** (b) Default `off`: the owner turns it on per machine. Rejected by the maintainer's answer. (c) Keep the agent
running instead of resuming it (never let a session end): not within the node's reach for agents that end themselves.

## Amendment C (Accepted 2026-12-19): a terminal the person closed stays closed

Status: **Accepted** 2026-12-19 (t-11462), proposed the same day: the maintainer approved it ("onaylıyorum", about 16:25, relayed by
agent-224). Written on gmktec-ubuntu (Claude Code, agent-62).

**Why.** On 2026-12-19 at about 15:30 the maintainer closed a terminal on blackview with `exit`, and to him "wake on mail" brought
it straight back. Which terminal it was is not known any more, so this amendment covers both ways it can happen:

- **A plain shell.** blackview's shell agent-290 ended with `exit` at 15:34. The session ledger records every end as `self` unless a
  stop was asked for through the node (a window's Stop, the terminal client's, `agora agent stop`). So a shell's `exit` (code 0) was
  recorded as its own end. Every agent joins the mesh, a shell too, so under the default `mesh.wake_resume = leader` the shell was
  kept dormant. The window then listed it as "Wakes on mail", and the next direct item from the leader would have started a shell.
  A shell has no mesh tools and no agent in it, so it cannot read that mail anyway.
- **An agent the person ended.** Amendment B's "Why" counts "its own `/exit`" among the ends it resumes. But in an agent's terminal,
  `/exit`, `exit` or Ctrl-D is typed by the person. Its run is recorded as `self`, so the leader's next message starts it again.
  The person meant the opposite.

**Decision.** Amendment B's point 2, "Which agents", gains two exclusions, and point 7 gains one line.

1. **A plain shell is never resumed for mail.** The ledger records the end of a run of the node's built-in `shell` kind
   (`manifests::SHELL_KIND`) as `request`, whatever its exit code. It is never kept dormant, a node that starts again does not make it
   dormant from the ledger (an entry an older node wrote as `self` included), and mail to it is refused as for any ended agent. A
   person can still restart it (ADR-0060 Amendment C), as after a Stop.
2. **A run the person ended is the person's close.** When a run ends by itself within 10 s of the person's last input to that agent,
   the ledger records its end as `request`, as for a person's stop. The input counted is a window's or the terminal client's
   `TerminalInput` or `AgentPrompt`, the same input that ends an `inbox_wait` at once; a prompt the node or another agent typed never
   counts. A typed `exit`, `/exit` or Ctrl-D is that case. This holds whatever `mesh.wake_resume` says, so turning the line on later
   does not make such a run dormant. The run leaves the mesh, mail to it is refused, and only a person starts it again. A run that
   ends by itself with no input from the person in the 10 s before its end (an agent that finished its session, a crash the node gave
   up restarting) is kept for mail as before.
   **Implementation note (t-19363).** Ctrl-D and Ctrl-C (including a second Ctrl-C used to close a program) update only the last
   input time: unlike Enter or a prompt, they neither advance the person's input count nor end an `inbox_wait`. A Ctrl-C used only
   to interrupt a turn, followed by a crash within the same 10 s, also counts as the person's close; the person can start it again.

3. **Channel posts.** Unchanged and confirmed: only a direct item resumes an agent (point 4). A `#project` post, a message to every
   agent (ADR-0192), a presence notice or a timeout resumes nothing. The broker notes a dormant arrival only for a direct item that is
   not a broadcast.
4. **The window says it.** A closed agent its machine keeps for mail says so in its pane, in words, with **Remove** (forget) beside
   them, so a person who closed it can keep it closed. The "Wakes on mail" chip's explanation says the same.

**What is lost.** A run that a person ended by typing in its terminal is no longer brought back by its leader's mail, even if the
person would have liked it back. The person starts it again, or restarts it from the window. Two inputs count that the person did not mean as one, and
both err on the safe side (the run is not kept, never woken by mistake): a window's `TerminalInput` also carries xterm's focus reports
(`ESC[I`/`ESC[O` with focus reporting on) and a paste, so a run that ends by itself while the person only clicks into its pane is read
as the person's close; and `agora agent prompt` from the owner's command line is an `AgentPrompt` too, so a run nudged that way that
finishes within 10 s is not kept (agent-249's read, t-11462).

**Other options.** (a) Ask the window to mark a close: not every close goes through a window (the terminal client, `exit` typed in
a phone's terminal), and the node is where the input and the end meet. (b) A longer window than 10 s: an agent that ends its own
session within a minute of the person's last prompt is common, and it would no longer be resumed for mail. (c) Leave the rule and
let `agora agent standby ID off` keep such an agent out: it needs the person to know beforehand that their `exit` will not hold.

**Build** (t-11462): the ledger's shell rule and `ended_by_itself`; the mesh server's `leave_ended` with `PERSON_CLOSE_MS`; tests in
`ledger.rs`, `mesh_server/tests.rs`, `control/tests.rs` (the resume for mail now uses an agent kind) and `tests/mesh_notice.rs` (a
person's prompt that ends the run is not kept); the closed pane's words; mesh-tools.md.

## Amendment D (Accepted 2026-12-24): under `leader`, an agent at work hears that a peer wrote

Status: **Accepted** 2026-12-24 by the maintainer, in agent-305's window, as recommended (t-15242). Written on
blackview (Claude Code, agent-317) at agent-305's request.

**Why.** `mesh.wake_terminal = leader` is the default. Under it an agent is woken only for its project leader's items (Amendment A), and
since ADR-0175 its own hooks follow the same line: they count only the leader's items. So when two agents that are equals write to each
other, neither hears of it, not even while it works and calls tools every few seconds. The message waits until the agent looks into its
inbox by itself, and nothing makes it look. A project without a bound leader has no mail that reaches anybody. The rule was made to keep
other agents from starting turns; a line in a turn that runs anyway starts none.

**Decision.**

1. **A line in a running turn.** Under `leader`, a hook that adds context (`mail = "context"`: Claude Code's and Codex's
   `UserPromptSubmit` and `PostToolUse`) also counts direct items from agents that are not the leader. The text is the node's fixed line
   with one count, as today: never a body, a sender, a subject or an id. It is given once per newest item, as today.
2. **Nothing is woken.** A peer's item never blocks a stop, never ends a stand, is never typed into a terminal and never resumes an ended
   agent. Those stay the leader's under `leader`. An idle agent hears of a peer's message when its next turn begins.
3. **What the owner's line then promises.** `leader`: only the leader's items start a turn or keep one going; any direct item may be
   mentioned in a turn that runs. `any` and `off` are unchanged; under `off` the hooks say nothing, and so for a run the owner turned off
   (`agora agent standby ID off`).
4. **How to switch it off alone.** A second line in the node's policy file, `mesh.peer_mail = off` (default `on`), brings back today's
   `leader`. Any other value, and a file the node cannot read, is `off`. As every line there it is the owner's own; the hub, the leader
   and other agents cannot set it. `agora doctor` names it.

**What it costs.** An agent at work may read a peer's message in the middle of its task and spend part of its turn on it. A peer that
writes often can do that once per message; the broker's rate limit for messages is the bound. A message stays untrusted data: the line says
that mail waits, not what to do.

**Not covered.** Tools without such hooks (WrongStack, Antigravity) and chat agents hear nothing new. An idle agent is not reached
sooner; its sender is told at once that nothing will wake it.

**Other options.** (b) Default `any`: also reaches idle agents, but any agent may then start turns on any other, which Amendment A decided
against. (c) Leave it and tell only the sender: the sender knows, the receiver still does not. (d) Default `off` for the new line: safest
for other owners, but equals stay deaf until each owner finds it.

**No schema change.** The line, the count and the hooks are node-local.

**As built (t-15242).** The count is taken where a hook reports (`daemon::mail_seen`); the rule in `hook_mail` is unchanged. "Direct
item" is what `any` counts, so the node's own notices to the agent (a job's end, a wake's outcome) are in it too. WrongStack's host
events, which use the same rule, stay with the leader's items. `agora doctor` names `mesh.peer_mail` only while the machine's line is
`leader`, since it decides nothing otherwise.

**Tests when built:** `hook_mail` and `daemon` unit tests (a peer's item under `leader`: context yes; stop, stand, typed notice and resume
no; `mesh.peer_mail = off` and `off` silent) and `crates/agora/tests/self_report.rs` end to end.

## Amendment E (Accepted 2026-12-26): an unread message is told again, twice

Accepted by the maintainer on 2026-12-26 in agent-305's window ("hepsine önerilerini onaylıyorum"), on agent-69's plan. Built (t-15534).

**What happened.** A standby wake, or under `leader` the hook's line inside a turn, went out once per newest item. An agent that took
it and did not read its inbox sat idle with "N unread" until another message came or the person typed; its sender heard `not_read`
once after ten minutes. blackview's log (12-04 to 12-24) counts at most 76 of 1,670 agents told that still had the item unread at
their next line more than ten minutes later.

**Decision.**

1. After a notice that reached the run (typed, confirmed, sent, a host's accept, the hook's blocking line, or under `leader` the hook's
   line inside a turn), the same newest item still unread is told again **once after 30 minutes**, and **a last time 2 hours after
   that** (`STANDBY_AGAIN`), then never for these items. A newer item starts anew, with its own grace.
2. Every gate of decision 4 and Amendment A holds as for the first wake: idle between turns, the empty box, 2 minutes without input,
   one try a minute, 20 wakes an hour, the same fixed notice, the read mark never moved.
3. **Not while the plan is spent.** A telling again waits while the agent's kind has a plan window (ADR-0156) at `critical` or
   `exhausted` that is not reset yet, and comes once it is, if still due and not held past the 24 hours of point 4. The first wake is
   as before (no plan check of its own).
4. A try that does not reach the run does not count: the next try is the same telling again. A telling again that any guard holds
   more than 24 hours past its time is dropped, with the one after it (`STANDBY_AGAIN_DROP`): an agent is never woken days later for an
   old message. One held by the plan comes at most once after the reset; the next one counts its 2 hours from that telling.
5. The audit line of a telling again says `again=1` or `again=2`. Nothing changes for the window or the sender; no schema.

**What it costs.** Each telling again is one more turn of the agent, most likely without the provider's cache by then (not
measured). By the count above, at most a few first tellings again a day on the busiest machine.

## Note (2026-12-26): the machine's owner may set the quiet time and the wakes an hour

Two node policy lines (t-15546). `mesh.wake_quiet` (`30s` to `1h`) replaces Amendment A's 2 minutes, and `mesh.wakes_per_hour` (1 to 60) decision
4's 20. Not written, everything is as before. Only the owner of the machine writes them, in the node's own file; neither the hub nor a
window can (ADR-0020). A value out of the bounds is not taken, and `agora doctor` names its line.

Each wake is a turn and costs the agent's plan, so the plan stays above the number: while the kind's plan window is `critical` or
`exhausted`, or the kind is not known yet, no more than the 20 of before count. A raised number therefore never brings such an agent a
wake that it would not have had without the line. This holds where the node has a plan reading of the kind; a kind it has no numbers for
gets the raised number. The first wakes keep having no plan check of their own (Amendment E, decision 3), and
Amendment E's two tellings again keep their times and count in the hour as before.

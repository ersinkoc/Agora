# Evidence audit: unread-mail notices to the sender (t-6459)

Date: 2026-12-12. Baseline: `2e124f430`. Machine: blackview, Linux x86_64. The auditor (agent-235) did not write the feature (t-6332,
agent-227). A fresh read-only reader made the first hunt from the contract and the code, and a candidate counts only once it was
reproduced on the baseline.

## Scope

ADR-0175 decisions 5 and 6 as built by t-6332, and f4ce0b133 (t-6452):
- the broker's record of what an agent's hook said (B1);
- the unread-mail notice to a sender on the same machine (B2) and on another machine (B3, `MeshPost.node_notice`, `mesh.notice.v1`);
- the hub keeping reach (`mesh.reach.v1`, slice C), and the node's `AgentReachChanged`;
- "gone" kept for a sender on another machine until the hub link carries notices (t-6452).

Read against ADR-0175, ADR-0167 Amendment B, `docs/specs/protocol.md`, `docs/specs/mesh-tools.md` and the threat model.

## Method

Finding numbers start at F2680.

- **Proofs:** each ran on the baseline with a control and printed `PROBLEM CONFIRMED` in two runs before any change.
  - F2680 is a broker unit case.
  - F2681 and F2682 are node cases on a `MeshServer` with its durable inboxes open, as a node opens them. The run's end goes through
    `go_dormant`, the function `leave_ended` calls. The resume binds a new run id, as the run hook does for a resumed process
    (`process_run_id`).
- **Fixes:** each regression test was seen failing on the baseline, then passing three runs in a row.
- **Setup:** an export with its own target folder. No real agent or account was used.

## Findings

### F2680: a sender is told every minute, not once, when 65 or more senders wait on one recipient (Medium)

- **Contract:**
  - ADR-0175 decision 6: an item still unread after 10 minutes "tells its sender once".
  - `protocol.md`: "once per sender, coalesced".
- **Root cause:**
  - A recipient kept at most 64 "told" marks (`NOTICED_SENDERS_MAX`).
  - `mark_noticed` dropped the lowest one even while that sender's items still waited.
  - At the next look, that sender read as untold, so it was told again and marked again. Its mark was again the lowest, so it was
    dropped again, every minute until the mail was read.
- **Reach:**
  - A machine names each post's `from_agent` itself, so one machine can make 65 senders within its post rate.
  - Each repeat is a `delivery_waiting` that can push an older item out of a full inbox. It also ends the sender's `inbox_wait`.
- **Proof** (64 senders as the control, 65 as the case; the three looks a minute apart):
  - control: told at the three looks `(64, 0, 0)`;
  - case: `(65, 1, 1)`.
- **Fix:**
  - A sender keeps its mark only while an item of its still waits for that recipient. The marks are pruned at each look.
  - The bound is the senders of unread items, at most the inbox's room plus the durable handoffs.
  - A sender with nothing left loses nothing: anything it sends later has a higher number than its mark.
- **Test:** `every_one_of_many_senders_is_told_once` (broker):
  - 64, 65 and 200 senders on one machine are each told once across four looks, and once all is read no mark is kept;
  - 70 senders named by one other machine are told once.

### F2681: mail that comes while an agent is dormant is never told of after the agent is resumed (Medium)

- **Contract:**
  - ADR-0175 decision 6, "Delivery is reported, not assumed".
  - The floor in `protocol.md` is for a node restart: "Items the inbox held when the node took the run up again are never told of,
    so a restart repeats no notice".
- **Root cause:**
  - A resume starts a new process, so a new run id is bound. The durable store has no file for it and puts back nothing.
  - `restore_inbox` still raised the notice floor to the newest item of the merged inbox, which held the mail kept while dormant.
  - That floor existed because `leave` dropped the agent's marks. Without it, items told of before the end would be told again
    after a resume.
- **Proof:** a1's run ends and b1 writes to the dormant a1. a1 is resumed as a new run, and the item is still unread (checked).
  - control: a1 running throughout, b1 told once;
  - case: the look past ten minutes tells nothing, `(0, [])`.
- **Fix:**
  - `leave_dormant` keeps the agent's marks with its kept inbox and read mark. `forget_dormant` and `unregister` drop them.
  - `restore_inbox` floors only what the durable copy put back. A node restart still repeats no notice: the case
    `items_held_across_a_restart_are_never_told_of` passes unchanged.

### F2682: mail left unread when a run ends by itself is told of only after seven days (Medium)

- **Contract:**
  - ADR-0175 decision 6 (ten minutes, once).
  - ADR-0175 context cause 4, "an ended session is unreachable, and nobody is told".
- **Root cause:**
  - `overdue` walked registered agents only.
  - `leave_ended` → `go_dormant` does nothing for the mail the inbox already holds.
  - The resume round acts on arrivals only, which `file()` notes for new items.
  - So the senders of held mail heard only when the agent was dropped (`DORMANT_KEEP_MS`, seven days), or never, once F2681's floor
    covered them.
- **Proof:** b1 writes at t0, a1's run ends by itself, and nothing resumes it.
  - control: a1 running, b1 told at ten minutes;
  - case: the look at eleven minutes tells nothing, `(0, [])`.
- **Fix:**
  - `overdue` also looks at dormant agents, with the same ten minutes.
  - The node tells the sender `notice=unread … route=resume reason=ended`. This was the lead's choice (A): it is true, changes no
    resume behaviour and spends no plan.
- **Test:** `a_dormant_agents_mail_is_told_of_at_ten_minutes_and_never_twice` (node, both findings):
  - mail held at the end is told of once;
  - a sender told `gone` while a1 is dormant, and one told `unread`, are not told again after a resume;
  - a later item that came while a1 was dormant is told of at its ten minutes in the resumed run.

## Lows, recorded

- **A "gone" kept for a sender on another machine is still sent after the agent came back and read the mail** (t-6452). The kept
  notice is not dropped when the recipient registers again. mesh-tools.md accepts a delayed send, so this is a stale notice, not a
  broken rule. Not proved; in `docs/backlog/follow-ups.md`.
- **A burst of notices past the hub's 64 open posts per machine link is refused with `node.resource_limit`.** A refusal is not
  retried (only `node.offline` and `node.timeout` are). An unread notice keeps its told mark and a gone notice is dropped. This is a
  documented gap ("any other refusal ends it"). Not proved; in `docs/backlog/follow-ups.md`.
- **A durable task acceptance from `hub/board` makes the node post a notice to node `hub`.** The hub most likely refuses it. It costs
  one wasted request per item. Not proved.

## Found sound

- A node cannot speak for another: the hub writes `origin`. The notice words are checked at the hub, at the receiving node and at the
  broker (`WaitNotice::parse`).
- Reach is keyed by the producing node. It is cleared on exit, start, forget and `NodeOnline`. The 5 s feed compares at every look,
  so a last change inside the window goes at the next look.
- Channel posts are never told of (`is_direct`). A notice in flight when the link drops is retried (`Posts::drop` fails it with
  `node.offline`).
- The ten minutes use `>=` with `saturating_sub` on the receiving node's clock, looked at every 60 s.

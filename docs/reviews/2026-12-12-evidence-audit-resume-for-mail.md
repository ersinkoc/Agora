# Evidence audit: resume for mail (t-6413)

Date: 2026-12-12. Baseline: `40e96d470` for the proofs; the fix is on `5f199a792`. Machine: blackview, Linux x86_64. The auditor
(agent-235) did not write the feature (t-6322, agent-225). A fresh read-only reader made the first hunt from the contract alone,
without the commit messages, and every candidate it named was reproduced on the baseline before it counted.

## Scope

ADR-0167 Amendment B ("resume for mail") as built by t-6322: `5600bd44f`, `125bccd56`, `83a9d396a`, `a8c64d683` and `1a2f63835`. It is
read against the amendment, `docs/specs/mesh-tools.md` ("Resume for mail") and the threat model. The code:

- the session ledger's record of why a run ended (`agora-node::ledger`);
- the dormant inbox (`agora-mesh::broker`, `mesh_server::server`: `leave_ended`, `go_dormant`, `restore_dormants`, `forget_dormant`);
- the resume round (`daemon::workers::mail_resume_round`, `mail_resume`);
- the stop path (`control::execute`, `AgentStop`);
- standby (`mesh_standby`, `daemon::workers::look_for_notices`).

## Method

Finding numbers F2633 and F2634 are this audit's; its next round uses F2650 and up.

- **Proofs:** a real in-process node (`crates/agora-node/tests/mesh_notice.rs`'s harness) with a fake terminal agent of kind `once`,
  which ends by itself after its first prompt. Each proof has a control and printed `PROBLEM CONFIRMED` in two runs before any change.
- **Fixes:** each regression test was seen failing on the unfixed tip, then passing three runs in a row.
- **Setup:** an export with its own target folder. No real agent or account was used.

## Findings

### F2633: a person's stop of a dormant agent is lost at the next restart (Medium, consent)

- **Contract:** ADR-0167 Amendment B decision 2 ("Never an agent a person stopped") and decision 3 ("a person's stop … drops the dormant
  inbox; items then are refused").
- **Reachability:** an agent's run ends by itself, and it is kept dormant for mail. A person stops it (`agora agent stop`, the window).
  The stop dropped it in memory only:
  - a stop of an already-ended agent writes no `AgentExited(STOPPED_ON_REQUEST)`;
  - the ledger keeps `end = self` for an ended entry.

  At the next node restart (any update), `restore_dormants`, which trusts the ledger, made it dormant again, and a message resumed it
  on the user's plan. After a restart the supervisor no longer holds it, so a stop then answered NotFound and could not drop it.
- **Proof** (`evidence_t6413_f1_…`, temporary): "dormant after the restart: true; resumed by mail: true", twice.
- **Fix:** the ledger keeps the owner's no. `Ledger::end_by_request` marks an ended entry `end = request`, which `restore_dormants` and
  the resume's own ledger check refuse.
  - A stop of an ended agent writes it and drops the dormant inbox (`forget_dormant`: its held tasks go back and its senders are told).
  - A stop of an agent the node keeps dormant but no longer runs (after a restart) does the same and answers done.
- **Regression tests:**
  - `a_persons_stop_of_a_dormant_agent_holds_across_restarts`: a stop before a restart, and one after; neither comes back across two
    restarts, and mail to both is refused. Red on the unfixed tip ("the stop held across the restart"), then green 3/3.
  - `ledger::tests::a_no_after_its_own_end_is_kept_as_a_stop_asked_for`.

### F2634: `agora agent standby ID off` does not keep a dormant agent out (Medium, consent)

- **Contract:** ADR-0167 Amendment B decision 1 ("`agora agent standby ID off` keeps an agent out"); `docs/specs/mesh-tools.md` (the
  owner's per-run off "keeps an agent from going dormant or drop[s] it").
- **Reachability:** an `off` whose run is not live (a dormant agent) only removed a binding and recorded no decline, and the node
  answered `off`. `mail_resume_round` never looked at declines, so the next covered item resumed it.
  - From reading (F2b): a decline is also dropped once its run is no longer live, so a declined run that ended by itself was made
    dormant at the next restart.
- **Proof** (`evidence_t6413_f2_…`, temporary): the node answered `off`, then "resumed by mail: true", twice.
- **Fix:**
  - The off for a dormant agent writes the ledger's no and drops it (`look_for_notices`, which now gets the ledger).
  - A declined run that ends by itself writes it too (`leave_ended`).
  - `mail_resume_round` checks again right before any resume (the ledger's word and the decline), and drops the agent if either says
    no.
- **Regression test:** `standby_off_drops_a_dormant_agent_for_good`: the off drops it, its mail is refused, and a restart does not
  bring it back. Red on the unfixed tip ("it is dropped" never came), then green 3/3.

## Candidates not proved in round 1

These were round 2's, in the lead's order:
1. **A node's restart resets the resume bounds and opens the plan gate.** The 3 per agent and 10 per machine counts, and the plan
   readings, live in memory only, so after a restart three more resumes per agent are allowed in the same hour, and an exhausted kind
   passes until a new reading. This one spends the user's plan.
2. **A failed resume leaves the agent dormant and accepting mail.** Senders get a new gone notice per item, and failed tries are not
   bounded.
3. **Tasks held for a dormant agent are given back at a restart without a word.** agent-225's 2b-2b hub part moves `restore_dormants`
   before the release of unadopted claims; re-check after it lands.
4. **More than 16 senders crowd the leader's item out of the dormant inbox's sender list,** so a covered item does not resume it and
   the leader is told it is gone.

## Round 2

Baseline: `73cc14643`. The candidates are in the lead's order. Finding numbers start at F2650 (agent-227's t-6181 uses F2640–F2649).

### F2650: a node's restart resets the resume bounds and opens the plan gate (Medium, it spends the user's plan)

- **Contract:** ADR-0167 Amendment B point 5: "at most 3 per agent and 10 per machine an hour", and "never while its kind's plan says
  `critical` or `exhausted`".
- **Reachability:** the bounds (`MailResume`) and the plan readings (`Notices::plan_windows`) lived in memory only, made afresh at each
  node start. Any restart within the hour (an update) gave every agent three more resumes. Until a new reading arrived, an exhausted
  kind passed the plan gate.
- **Proof:** three resumes, then a fourth item held (`skipped reason=resume_budget`), then a node restart within the hour: the next
  item resumed the agent, "resumes in the hour: 4", twice.
- **Fix:**
  - The session ledger keeps each agent's resumes for mail of the last hour (`mail_resumes_ms`, at most three); `MailResume::seed`
    counts them again at the node's start.
  - The plan windows' last numbers are kept in `<data>/plan-windows` (owner-only; kind, percent, reset time, when kept). They are read
    back at start and count until their reset time, or for an hour when they have none.
- **Regression tests:**
  - `the_resume_bound_holds_across_a_restart` (red on 73cc14643, then green 3/3);
  - `a_kept_plan_limit_holds_the_resume_across_a_restart` (an exhausted reading, a restart, then an item held as `plan_limit`; red,
    then green 3/3);
  - unit tests `resumes_for_mail_are_kept_within_the_hour_through_a_restart`, `seeded_resumes_count_against_the_bounds` and
    `kept_plan_windows_hold_the_gate_across_a_restart`.

### F2651: a failed resume leaves the agent dormant and accepting mail (Low-Medium)

- **Contract:** `docs/specs/mesh-tools.md`: "A failed start takes the agent off the mesh (its kept inbox goes), and mail to it is
  refused from then on."
- **Reachability:** a dormant agent whose folder is gone (or whose kind cannot be resumed). The try failed (`skipped
  reason=not_resumable`), but the agent stayed dormant. Its mail was still taken for up to 7 days, each newer item tried again and
  told its senders again, and failed tries do not count against the bounds.
- **Proof:** "dormant: true; second message refused: false", twice.
- **Fix:** after the failed try is audited and its senders told, the agent is taken off the mesh (`forget_dormant`), and the ledger
  records `end` `resume_failed` (a word of its own, not a person's no), so a restart does not make it dormant again.
- **Regression test:** `a_failed_resume_takes_the_agent_off_the_mesh` (red, then green 3/3).

### Not taken up in round 2

- **Tasks held for a dormant agent given back at a restart:** agent-225's 2b-2b hub part (`3f1d8e0cb`) moves `restore_dormants` before
  the release of unadopted claims, and the broker's `release_orphans` spares dormant owners. Left for a check on that code.
- **The 16-sender crowding of the leader's item:** left for a later round (Low: it denies a resume and gives no access).

## Checked and sound

- **The policy line:** `wake_resume` is read at start, and anything unknown reads as `off`; under `off` nothing goes dormant or is
  restored.
- **Other stops:** a node-policy stop and a shutdown never go dormant.
- **Forget:** forget drops a dormant agent, and a forget racing a resume is refused by the ledger check under the supervisor lock.
- **Senders:** local senders' provenance is the node's own; remote ones are `<origin>/<agent>` with the hub's origin, and a name with
  `/` is refused; person posts are `hub`/`person:…`; channels skip dormant agents.
- **The gone notice** carries words and a count only.
- **Expiry:** wall-clock, swept every second, and skipped at restore.
- **The resume round** runs on one thread, one try per agent at a time, with no lock held across the resume. No panic path was found.

## Validation

In the fix's commit message.

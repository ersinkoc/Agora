# ADR-0156 slice 2 acceptance: plan limits seen by a project, with fake agents on four machines (t-2155)

Date: 2026-12-06
Author: blackview/agent-192, for agent-191's card t-2155.
Scope: the ADR's "Acceptance flow", steps 1 to 7, against slice 2 as it is on `main` at 696218ef7 (the view, the advice, the
agents' tools, the `quota_changed` notice, the CLI). Step 8 (a start on C's other account through the person's approval) and step 9
(slice 3's checkpoint transfer) are not part of slice 2 and were not run.

## How it was run

- `scripts/demo-quota-routes.sh`, which runs the ignored drill `crates/agora/tests/quota_demo.rs` by itself and keeps its transcript.
  The drill registers the owner's terminal key in the hub's store, as `agora tui` leaves it, and only Rust can do that.
- Real processes in scratch homes under the run's own `TMPDIR`:
  - one `agora hub run`;
  - four machines, `mach-a` to `mach-d`, each running `agora node run` on its own clones of one portable project P;
  - a second project Q on C, which never shares with P.
- The agents are `agora-fake-agent` processes of a fake terminal kind `fake-cc`:
  - The kind's manifest has `[status_line]` (one window), `[accounts]` and an MCP file given by flag.
  - Each run reports through the real `agora agent statusline`: the node starts it with its settings file, and the fake agent runs
    that file's status line command with a Claude Code shaped JSON on standard input. Each report is let go by a line typed into
    the agent (`agora agent prompt`), so the drill decides when it is sent.
  - The agents' own tools (`quota_status`, `task_route_advice`, `inbox`, `task_create`, `task_claim`, `lease_acquire`) are called on
    their mesh sockets through the fake agent's relay (ADR-0158, `--relay-config`).
- The owner works on the hub's machine:
  - `agora quota group set` for each machine's named account;
  - `agora quota project P --share on --route solo --route team-max`;
  - `agora team lead`;
  - `agora quota show [--project]` and `agora task advice` to read.
- No real account is reached. The accounts are the nodes' own named accounts (ADR-0134) of the fake kind, with made-up labels
  (`LABEL-SECRET-…`). The percents are fractional (96.37, 40.73, …) so that a scan cannot mistake a port or a time for one.

### Where the build narrows the ADR's flow

These are differences between the flow as the ADR wrote it and slice 2 as built and accepted. Each is shown as it is, not hidden.

- **Default logins.** "A and B in `team-max` (default login)" is run with named accounts. As built, a default-login reading is
  `mixed` (`agora_node::quota_routes::DEFAULT_LOGIN = false`, implementation note 9, Q-B of t-2154): the node has no identity of its
  default login yet. So:
  - A's run, B's leader and C's run are launched with accounts the owner mapped to `team-max` and `solo`;
  - D's run, on the default login with no group, is D's own entry `mach-d/fake-cc`, `mixed`, as the flow's "coupling unknown" wants.
- **Five hours.** There is no clock to move. Step 4 uses C's kind's own short window (`minutes = 4`, so `minutes:4`), and the hub
  ages a reading by the same rule as for five hours (`quota_view::state`: older than its window, capped at 1 h). The five-hour and
  cap boundaries are unit-tested in `crates/agora-hub/src/quota_view.rs`.
- **Step 5's reset.** A's 100 % report carries a reset about 10 minutes ahead, chosen when the run starts. The hub looks once a
  minute and tells a route's change at most once in 5 minutes (`NOTICE_EVERY_MS`), so `critical`, `exhausted` and `reset` are told
  about 5 minutes apart. The whole run takes about 12 minutes (721 s).
- **"B is excluded (same group exhausted)".** Decision 7, which binds, lists the same group as an exhausted holder **apart, not
  ranked**, and the advice does exactly that (`listed`, reason `same_group_exhausted`). The flow's "excluded" says it loosely.
- **Access.** Decision 7 says "access per `team.leader_give`", and an agent's own `give` is `no_grant` (note 15). So when an agent
  asks, running agents are excluded with `no_access`, and C is a candidate as `would start`. When the owner asks, running agents are
  candidates too: step 3 reads the owner's `agora task advice`.
- **Step 6's Codex file.** The Codex rollout-file source was not driven here. It is covered by `agora-node`'s `quota_routes` tests:
  - a file reading with a named account of the kind is `mixed`;
  - with none, it is the default login, which is `mixed` too while `DEFAULT_LOGIN` is off.

## What it showed (run of 2026-12-06 on blackview, base 696218ef7: 50 checks passed in 721 s)

Every line below is a `PASS` of the drill. The transcript prints each answer and notice in full.

**Setup.**
- The owner's `agora quota show` lists each machine's account and its group: `mach-a: fake-cc (account acct-…) is in group
  team-max.` This is the owner's own listing and the scan's positive control. It is never shown to the project.
- An agent's node lists `quota_status` and `task_route_advice`, because its hub agreed on `usage.quota_view.v1`.
- A's run creates t-1, claims it and leases `src/a.rs`.

**Step 1.**
- After A's 96.37 %:
  - `team-max` is `fresh`, `critical`, from A's reading (B is in the group and has no reading of its own);
  - `solo` is `unknown`, `never_observed`;
  - D is in `not_shared`.
- At the hub's next look, A's run (the holder of t-1, on `team-max`) and P's leader on B each get one `quota_changed` notice. Its body
  is `{"kind":"fake-cc","level":"critical","reason":"","resets_at_ms":…,"route":"team-max","state":"fresh","window":"five_hour"}`.
- After A's 100 %, `team-max` is `exhausted`. The owner's view says `team-max (fake-cc): used up (five_hour seen 0 min ago on
  mach-a, resets in 8 min).`

**Step 2.**
- After C's 40.73 %, `solo` is `fresh`, `ok`, from C.
- `quota_status` shows the three lists apart: `routes`; `allowed`, with `would_start_on`; and `agents`, each with its route and role.
- `task_route_advice t-1`:
  - C (`would start`, route `solo`, another machine) is ranked;
  - A and B are listed apart with `same_group_exhausted`;
  - C's running agent is excluded with `no_access`, since the asker holds no give grant;
  - the holder's lease `src/a.rs` is shown with its expiry.

**Step 3.**
- D's key is turned on: its policy is written and its node restarted. D's run reports 10.58 % and the hub receives
  `QuotaRouteObserved { route: "", kind: "fake-cc", window: "five_hour", level: "ok", percent: None, …, attribution: "mixed",
  source: "statusline" }`.
- D's run is excluded with `route_not_allowed`.
- The owner adds `mach-d/fake-cc`. The owner's advice then reads:

  ```
  Best first:
  mach-c/agent-1 (fake-cc, solo), on another machine
  Start fake-cc on mach-c (route solo)
  Not now:
  mach-b/agent-1 (fake-cc, team-max), on another machine
  because it shares the holder's used-up plan
  mach-d/agent-1 (fake-cc, mach-d/fake-cc), on another machine
  because its plan is unknown
  …
  ```

- D is never above a known group. Its route is shown as not grouped. At the end, the view says
  `mach-d/fake-cc (fake-cc): seen 9 min ago on mach-d, but not tied to one account, so not counted as capacity.`

**Step 6.**
- B's second account, mapped to `solo-b`, reports 30.44 % through its run. The hub's event from `mach-b` carries route `solo-b` and
  holds no account id or label in its bytes.
- In P's advice, that run is excluded with `route_not_allowed`. `solo-b` is not one of P's routes, and its state is never shown.

**Step 5, first part.** C moves from 40.73 % to 45.21 %. The level is still `ok`, and after a full look of the hub nobody is told.

**Step 4.**
- About 4 minutes after C's last report, `solo` is `unknown` with reason `aged`, and no percent is shown. The view says
  `solo (fake-cc): unknown, the last reading is too old (9 min).`
- C is no longer ranked.

**Step 5.**
- A's reset time passes and `team-max` is `reset`; A and B are listed, not ranked.
- A's run and the leader each get the `reset` notice, about 5 minutes after `exhausted`, which was told 300 s after `critical`.
- B's leader reports 20.66 %, and B is ranked again with its fresh reading.
- In all:
  - A's run got exactly three notices, `team-max` `critical`, then `exhausted`, then `reset`;
  - the leader got the same three for `team-max`, plus `solo`'s two (`fresh` when C first reported, `unknown` when it aged);
  - the bystander on A, which holds no task and is not the leader, got none.

**Step 7.** The drill keeps every answer the project was given:
- the owner's `agora quota show --project` and `agora task advice`;
- every tool result;
- every notice.

It also reads every byte the hub and the four nodes wrote to their logs. In all of that:
- no account id and no account label appears;
- none of the reported percents appears;
- no project answer or notice holds a `percent` field or a `%`;
- nothing names Q, by its id or its folder.

## Residuals

- **A machine's own entry had no `would start` candidate** (fixed in t-3290, the same day). The advice built `would start`
  candidates from the owner's group words only, so an allowed `node/kind` route got none, although the view's `allowed` list said
  `could be started on mach-d`; D showed in the advice only through its running agent. Now an allowed own entry is a `would start` on
  its machine when that machine shares (listed apart while its reading is `mixed` or unseen), and the drill's step 3 checks it: the
  agent's advice lists `would start` on mach-d (`unknown`), and the owner's reads `Start fake-cc on mach-d (route mach-d/fake-cc)`
  under "Not now". The drill's run on the t-3290 tree passed 51 checks in 781 s.
- The flow's "excluded (same group exhausted)" wording against decision 7's "listed apart" is noted above. The code follows decision 7.

## Verdict

Slice 2 does what ADR-0156 steps 1 to 7 ask, within the narrowings above, each of which follows the accepted decisions and notes.
Step 6's file source is covered by unit tests, not driven here. Step 8 and slice 3 are out of scope.

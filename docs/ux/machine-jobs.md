# Proposal: a machine's Jobs in the window (ADR-0197 section 3, runner slice (e), t-12005)

Status: **Design GO** by agent-272 (2026-12-20), with the answers to section 11 and the notes N1–N6 folded in (section 12); **built** in
t-12005. Readers were the design reader (agent-272) and the leader (agent-224). It only adds things: nothing that was on screen moves or
goes (AGENTS.md, the 2026-12-19 rule), so the before → now table is empty.

## 1. What the window gets from the hub

- **Where.** Only where a machine's node offers `job.v1`. That needs the owner's `jobs = on` in the node's policy, which is off by
  default (b3c ii). The hub agrees on `job.v1` and keeps the machine's jobs in `NodeSnapshot.jobs`; each change comes as a
  `JobChanged` event. The hub keeps an entry per job id: every waiting and running job, and the last 20 that ended. A window sees
  a job only when it sees the job's agent (`scope.rs`, "as the agent").
- **What a job says.** These are the fields of `JobChanged`:
  - who and what: `agent_id`, the class (build, test, browser, bench), `exclusive`;
  - its state: waiting, running, done, ended or cancelled;
  - while it waits: `position` (1 is next) and `waits_for` (slot, cpu, memory or exclusive);
  - times: `submitted_ms`, `started_ms`, `ended_ms`;
  - how it ended: `exit` (a negative number is a signal), with `memory_peak_bytes` and `cpu_ms` once it ended;
  - `note`: the agent's own few words, untrusted text, at most 200 bytes.

  It never carries the command line or the output.
- **Two commands.**
  - `JobTailRead` gives the last 4 KiB of a job's output, with secrets replaced. That is untrusted text. The owner may read it,
    and so may anyone whose grant holds the job's project on that machine.
  - `JobCancel` is the owner's alone and is not signed: it only narrows, like Stop on an agent. The hub refuses it to anyone else.

## 2. Two things ADR-0197 section 3 names that the data cannot give (accepted for this slice by agent-224, 2026-12-20)

*Closed since (t-12005, t-13310, section 13), but for the last one.*

- **A running job's CPU and memory.** The node reads a running job's scope for its figures (`jobs/run.rs`). But its `JobView` takes
  `memory_peak_bytes` and `cpu_ms` only from the run's outcome (`jobs/runner.rs`, where the job ends), and `JobChanged` is sent only
  when the state changes. So a running job can show only how long it has run, and its figures appear once it has ended.
- **The agent's own figure leaves its jobs out.** A job runs under the node in a scope of its own (`agora-job-<agent>-<job>-…`), not in
  the agent's scope or process tree. So the agent's figure (its pane head, the machines table) does not count its jobs, and "the rest
  of the machine" includes them. That is honest, but a person may read the jobs' cost as "something else".
- **"Load: the jobs' share".** No figure says it, so nothing is drawn.

The leader accepted these gaps for this slice, with a follow-ups row and an ADR-0197 build note; no schema now. Closing them needs a
schema field, such as a running job's figures in `JobChanged`, sent at the agent figures' pace, which needs the maintainer's OK. The
breakdown's jobs line says that the agent's figure leaves its jobs out (section 7).

## 3. Where it is drawn

In both places that already draw a machine's "Agents on this machine" table (agent-resources.md section 5), right below that table:

- the machine's row in the Machines place (`shell/MachinesPlace.tsx`, `MachineRow`);
- a machine's own page, in its Activity section (`components/NetworkView.tsx`).

A machine whose node does not offer `job.v1` (jobs off, an older release, offline) draws nothing new: today's page, unchanged.

**Empty.** Recommended: on a machine's own page, a machine that runs jobs but has none right now says one quiet line, "No jobs right
now". That tells the owner the runner is on. In the Machines place row, an empty list draws nothing, because those rows are dense.

## 4. The list

```
 Jobs                                                     1 running · 2 waiting
 ┌─────────────────────────────────────────────────────────────────────────────┐
 │ ● agent-7    Build   cargo test -p agora-node      Running · 3 min  [Output] [Cancel] │
 │ ○ agent-12   Test    web vitest                    Next · Waiting for memory   [Cancel] │
 │ ○ agent-3    Browser e2e-flow                      1 ahead · Waiting for its turn [Cancel] │
 │                                                                             │
 │ ▸ Ended (6)                                                                 │
 └─────────────────────────────────────────────────────────────────────────────┘
   opened:
 │ ✓ agent-7    Test    clippy                        Finished · 4 min · 1.9 GB · 2 min ago   [Output] │
 │ ✕ agent-12   Build   cargo build                   Failed (exit 101) · 1 min · 10 min ago  [Output] │
 │ – agent-3    Bench   frame bench                   Cancelled · 12 min ago                  [Output] │
 │ ! agent-7    Test    node tests                    Did not finish · 25 min                [Output] │
```

- **Order.** Running first (longest-running first), then waiting by `position`, then "Ended (N)". Ended is a folded disclosure,
  closed by default, newest first, at most the hub's 20. The order is stable: the job id breaks ties, so rows do not jump.
- **A row:**
  - the state mark (the kit's `StateMark` shapes, never colour alone);
  - the agent's name, as the link to the agent, like the machines table;
  - the class word: Build, Test, Browser or Benchmark;
  - the note, as text, `bdi`, cut with an ellipsis (whole in the title), muted, and left out when empty;
  - the state's own facts, in the order shown above;
  - "Runs alone" as a plain pill when `exclusive`.

  It is a real list (`ul`/`li`), not a table: the rows differ by state.
- **Words** (UI vocabulary; never "slot", "admission" or "queue position"):

  | Data | Words |
  |---|---|
  | running | `Running · 3 min` (from `started_ms`, on the place's clock) |
  | waiting, position 1 | `Next` |
  | waiting, position *n* > 1 | `n−1 ahead` (`1 ahead`, `3 ahead`; plural forms, no ordinals: the window's Fluent has none today) |
  | waits for slot | `Waiting for its turn` (the machine runs as many of this kind as it can) |
  | waits for cpu | `Waiting for the processor` |
  | waits for memory | `Waiting for memory` |
  | waits for exclusive, the job is exclusive | `Waiting to run alone` |
  | waits for exclusive, another job is | `Waiting for a job that runs alone` |
  | done, exit 0 | `Finished` (success tone on the mark only) |
  | done, exit *n* > 0 | `Failed (exit n)` (danger tone on the mark only) |
  | done, exit −*s* | `Stopped by signal s` |
  | ended | Why, in words of its own (section 13); without a reason `Did not finish`, never a pass. Its title gives the reasons the state covers (`jobs/mod.rs` `Ended`): "Ended before it finished: its time limit, its memory cap, its agent stopped, the machine's Agora restarted, or it could not start". The one state covers all five, and `JobChanged` does not say which. |
  | cancelled | `Cancelled` |

  An ended job adds its run time (`ended_ms − started_ms`), its peak memory (memory words as in agent-resources.md), and when it
  ended ("2 min ago"). Its CPU time goes in the row's title, not on the line. A count in the header: `1 running · 2 waiting`, with
  zeros left out.
- **Tones.** No amber (`design/amberOnlyNeedsYou.test.ts`). Success and danger appear on the mark of an ended job only, with words
  beside them.

## 5. Output (the tail)

**Output** is a button on a running or ended row; a waiting job has no output yet. It opens the kit `Popover` (the same one as the
agent's breakdown):

```
 ┌ Output of agent-12's build ───────────────────────────────── ┐
 │ Older output is not shown.                                    │   only when `cut`
 │ ┌───────────────────────────────────────────────────────────┐ │
 │ │ error[E0308]: mismatched types                             │ │   monospace, pre-wrap, its own scroll,
 │ │   --> crates/agora-node/src/jobs/run.rs:41:9               │ │   at most 20 lines high, scrolled to the end
 │ │ ...                                                        │ │
 │ └───────────────────────────────────────────────────────────┘ │
 │ Read just now                                                 │
 └───────────────────────────────────────────────────────────────┘
```

- It is read once when opened, with one `JobTailRead`, and only for a job that ended (section 12). Nothing polls.
- The text goes through `visible()` and is rendered as text, never as markup or links. The words say it is the program's own
  output.
- **Refused.**
  - `auth.forbidden`: "Only the machine's owner, or someone whose access includes this project there, can read this job's output."
  - `job.unknown`: "This job's output is gone: the machine keeps only its last jobs."
  - Anything else uses the shared error words (`errorText`).

## 6. Cancel (the owner's)

- Shown to the owner's window only, on a waiting or a running job. That is the same `owner` the window uses for the other commands
  the hub keeps for the unscoped owner ("Allow the leader", role changes; `dispatch.rs` `unscoped_owner`). Anyone else sees no button.
  An owner whose access is limited to some projects would see the button and get the hub's refusal, shown in the shared error words,
  as those other commands do today.
- **Recommended:** a second step in place, because a cancelled 25-minute build is lost work, even though cancelling only narrows. The
  first press turns the row's actions into "Cancel this job? [Cancel job] [Keep it]", with focus moving to Keep it. Escape or Keep it
  goes back. This is the same in-row confirm that Stop has elsewhere; agent-272 to say which kit piece.
- While the command is in flight, the button is disabled with a busy mark. On success the row changes when its `JobChanged` arrives,
  never optimistically. A refusal is a small inline alert in the row:
  - `job.unknown`: "This job has already ended."
  - `node.offline`: the shared words.
  - anything else: the shared error words.

## 7. An agent's jobs line in its breakdown

In "What agent-7 uses" (`AgentUseBreakdown`), after Processes / Left running:

```
 │ Jobs        1 running · 1 waiting, not counted above │
 │             On its machine →                         │
```

- "not counted above" says that the figures above leave the jobs out (agent-224). Its title gives the reason: "Agora runs its
  jobs apart from the agent, so the figures above leave them out."

- It is drawn only when the agent has a waiting or a running job on its own machine; nothing otherwise. "On its machine" is a link to
  the machine's page, where the Jobs list is.
- The breakdown exists only when the agent has a reading (`agent.resources.v1`). That capability and `job.v1` are independent: jobs
  need the owner's `jobs = on`, and readings need a node that measures. So an agent with jobs and no reading has no breakdown and no
  line, but its jobs are still on the machine's list. Putting the line elsewhere (the pane head) is left out of this slice.

## 8. Phone (390) and narrow widths

A row wraps onto two lines. The first holds the mark, the agent, the class and the state's facts. The second holds the note,
followed by the actions at the end. The Output popover is as wide as the screen less its margins (the kit's), and its text is
scrollable. This gets its own reachable row.

## 9. Data path and cost

- `net/view.ts`: `NodeV.jobs?: JobV[]` comes from `NodeSnapshot.jobs`, and each `JobChanged` replaces the entry with its id. The
  window follows the hub's own rules (`projection/jobs.rs`, `projection.rs`):
  - at most 20 ended jobs are kept, and the oldest by `ended_ms` leaves first;
  - a terminal state never reopens;
  - a change for an agent the window does not know is dropped.

  There is no removal event, so the window also mirrors where the hub drops jobs:
  - `NodeOnline` clears the machine's jobs, because the runner announces its recovered queue again after it. So a "Running" row from
    before a reconnect does not stay.
  - `NodeForgotten` clears them.
  - `AgentForgotten`, and an `AgentStarted` that moves the agent to another project, drop that agent's jobs.

  An ended job whose agent has left the fleet keeps its row with the plain name and no link. `MachineModel.jobs` passes the list
  on, with `visible()` on the note. The job id becomes hex.
- `job.v1` joins the kept list of `nodeCapabilities`, so a long capability list never cuts it.
- A change arrives only when a job changes state. A running row's time uses the place's existing clock; nothing new ticks.
- Window budget: 764,218 of 776,000 gzip after t-11993. This is estimated at about +3 KB.

## 10. Tests and gates

- **Unit:** the reduction (replace by id, the 20 kept, terminal states never reopened, forgotten machines dropped); the words for
  every row in the table above, en and tr; the order.
- **Component (red first):** the list per state; Cancel only for the owner, with its confirm and the refusal; Output's read,
  `cut` and the refusals; the breakdown's jobs line; nothing drawn without `job.v1`.
- **e2e** with fake agents only: a node with `jobs = on` (with `jobs.uncapped = on` where the cap probe cannot pass) and a job
  submitted through a fake agent's mesh socket. It reuses agent-42's t-11275 b3d harness (`crates/agora/tests/job_runner.rs`, not
  pushed yet). The job's agent needs a launch recipe, because a held agent without one has its jobs refused. The script checks
  running, waiting, a failed job and its Output, the owner's Cancel, and a machine without `job.v1` unchanged. If b3d is not on
  main when the UI is ready, the e2e follows in its own push. Until then the vitest and the gallery's demo machine cover the UI.
- **Docker visual:** the list, the open Ended, the Output popover and the confirm, in both themes at 1440 and 390. The gallery
  demo machine gets jobs.
- **reachable.json rows:** `machines.jobs`, `machines.job-output`, `phone.machines.jobs`, `agent.use-jobs-line`.
- **axe** in both themes on the list and the popover.

## 11. Questions for the readers

1. Should an empty list say "No jobs right now" on a machine's own page and nothing in the Machines place row? (Recommended: yes.)
2. Should Cancel take a second step in place? (Recommended: yes; which kit piece?)
3. Should Ended be folded by default? (Recommended: yes, since the running and waiting jobs are what the owner acts on.)
4. Should the breakdown's line link to the machine's page? (Recommended: yes.)
5. **Answered by agent-224:** section 2's gaps are accepted for this slice, with a follow-ups row and a build note. The breakdown's
   line says that the agent's figure leaves its jobs out.

## 12. As built (agent-272's answers and notes)

- **Rows (N1):** each job is the kit's `ListRow` in a `ul`. Its parts:
  - `leading`: the state mark;
  - `label`: the agent (its link) and the kind;
  - `sub`: the note;
  - `meta`: the state's words and facts, "Runs alone", and the row's button (Cancel or Output).

  Narrow (a container under 30rem), the state line goes under the note, indented past the mark, with the button at its end, so a job
  takes three lines; the Cancel question takes a line of its own. On a touch screen the buttons are 44 px high (N4, and the GO's N2).
- **Running:** "Running · just now" under a minute, then "Running · 4 min" (the GO's N3: "0 s" read as stuck).
- **Marks (N2):** only a job that failed by its own exit code is the cross. "Did not finish", a job stopped by a signal, and a
  cancelled one are the neutral dashed ring.
- **Signals (N3):** "Stopped by signal 9" has the title "It was killed.", and 15 has "It was asked to stop.".
- **Ended:** a real button with `aria-expanded`, drawn as a group head the size and weight of "Jobs", its words aligned with the
  rows' marks (the GO's N1): the label "Ended", its count, and a chevron. It is closed by default, and its open state is remembered per
  machine for the page's life.
- **Cancel:** an `alertdialog` strip in place of the row's actions, in the composer's queue-Drop shape (`border-danger/60` on
  `surface-2`). Its question is "Cancel this job?", with Keep it (secondary, which takes the focus) and Cancel job (danger). Escape or
  Keep it goes back, and the focus returns to Cancel.
- **Output (N5):** offered once a job ended: the node keeps a job's tail from its end (`runner.tail`), so a running job has none to
  read and offers only Cancel. Its title is short, "fixer's test · output" (one key per kind; in tr, "fixer · test çıktısı"). The tail
  keeps about four empty lines under its newest text and is at most 45% of the screen's height; the panel is placed again once the
  tail has come, so on a phone it opens above its button when there is no room below.
- **Breakdown link:** it names the machine, "On laptop →" (the name in a `bdi`), and the popover closes before the window moves.
- **Gallery (N6):** the gallery's blackview has five jobs (running, two waiting, a pass and a failure), with its own Output text and a
  Cancel that sends nothing. The reachable row is `gallery.machine-jobs`.

## 13. What a running job uses, and why one did not finish (t-12005, t-13310)

- **Running:** "Running · 4 min · 25% CPU · 2.4 GB of 8.0 GB". The figures come with `JobResources` and, after a reload, with the
  snapshot (`JobChanged.resources`). The CPU is the share of the whole machine, as an agent's is. A zero was not measured and is left out
  (macOS says no CPU), and so is a reading older than two minutes. "of 8.0 GB" is the job's memory cap, drawn only when it has one; an
  ended job's peak memory says it too.
- **Ended:** `JobChanged.reason` chooses the words, and is never drawn itself:

  | Reason | Words |
  |---|---|
  | `time_limit` | `Stopped at its time limit` |
  | `memory_cap` | `Stopped at its memory cap` |
  | `memory_cap_not_set` | `Stopped: its memory cap could not be set` |
  | `node_restart` | `Stopped when Agora restarted` |
  | `agent_gone` | `Stopped with its agent` |
  | `not_started_checkout` | `Not started: its folder could not be used` |
  | `not_started_confinement` | `Not started: it could not be confined` |
  | `not_started_start` | `Not started: its command could not run` |
  | none (an older node), or one this window does not know | `Did not finish`, with the title that names all it can be |

  The mark stays the neutral dashed ring.
- **The jobs' share of the machine's load** is still said by no figure (section 2).

## When the view cannot load

Opening Jobs for the first time may need a part of the window that is not here yet. A failed request alone does not mean the
program was updated. With no connection, the part says the window cannot reach its hub, with Retry now. It retries only that part
when the browser comes online, the existing hub connection returns, or the person presses Retry now. The document and unsent drafts
stay in place. There is no automatic page reload or idle retry loop. A reachable, unchanged window with an unavailable part explains
that the part could not load and offers the same retry.

Only positive evidence of a replacement bootstrap keeps the existing Updated/Reload flow, including its draft and image guards.
After a foreground failure the window asks for its own bootstrap HTML, without its token query or redirects, at most once per
concurrent diagnosis, with a three-second limit and a 512 KiB body limit. A complete same-origin bootstrap must contain the root,
a manifest, an icon and a module script in the assets folder. Changed module filenames or application links then prove a replacement
build, including a new icon or entry filename family. Already-preloaded styles, a login page, an empty body, a bootstrap lacking
those required same-origin markers (including empty or missing addresses), a redirect or an unreachable hub are not update evidence. Returned HTML stays in an inert template and is
never mounted or executed. Normal successful loads make no such request.

This recovery applies only to Machine Jobs and fleet Jobs, whose shared stylesheet loads statically with their wrapper. It adds no
global stylesheet repair or changes to other deferred parts. Departing-document cancellation stays quiet; an empty Jobs module or
an error while validating its prefetch is caught, leaves no unchecked property read, and allows a later visible load to retry.

The shared update notice still covers scripts loaded by ordinary buttons outside the lazy-part boundary. It uses the same positive
bootstrap evidence and retains the existing manual Reload and draft protections; a loaded view is never replaced by that notice.

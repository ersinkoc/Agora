# When does the node stop accepting v1/v2 holder links on Unix? Facts for t-6783

gmktec-ubuntu/agent-42, 2026-12-17, on agent-224's word. This page gathers facts for the maintainer's decision; it decides nothing.

[ADR-0137](../adr/0137-the-node-proves-it-reached-its-own-holder-by-a-key-in-the-run-folder.md) (Accepted 2026-11-28) added the
holder's proof (link version 3). It kept taking up a version-1/2 holder on Unix "for one release", and left "how long" open. t-6783
asks when that ends; its options are:

- **A.** Drop v1/v2 on Unix in the next minor release.
- **B.** Keep them until a measured count of machines on an old holder is zero.
- **C.** Keep them for good and amend the ADR.

## The release history

| Link version | First release | What it added |
| --- | --- | --- |
| 1 | before 0.3.27 | the holder (ADR-0079) |
| 2 | v0.3.27 | pipe agents (ADR-0093) |
| 3 | **v0.3.45** (2026-11-28, `25f79d2d8`) | the holder's proof (ADR-0137) |
| 4 | v0.3.64 | logins on a descriptor (ADR-0162 (b)) |
| 5 | v0.3.68 | terminal-agent starts |
| 6 | v0.3.74 | VT snapshots (ADR-0183) |
| 7 | v0.3.81 | confined starts through the holder (ADR-0160 Amendment A) |

The latest tag is v0.3.82 (2026-12-17), and 38 tags contain the v3 commit. "One release" lapsed at v0.3.46, 37 releases ago.

## What the code does today

The node side is in `crates/agora-node/src/holder_link.rs`:

- `Client::connect` greets 7, then 6, 5 and 4. A holder that refuses 4 goes to `connect_below_passing`, which greets 3.
- A holder that refuses 3 is:
  - refused as `NotHolder` where `agora_platform::HOLDER_PROOF_REQUIRED` is set, which is `cfg!(windows)`;
  - on Unix, greeted with 2 and then 1, with no proof asked (`proof_asked(v)` is `v >= 3`).

The holder side is `agora hold`, in `crates/agora/src/hold.rs`. It uses the **same** `version_spoken` to accept a node's `Hello`, so
a holder of today still admits a node that speaks only 1 or 2 (a node from before v0.3.45). Removing 1 and 2 from `version_spoken`, as
the card's "after the answer" says, would change both directions:

- the node would no longer take up an old holder;
- a new holder would no longer admit an old node, for example after a downgrade below v0.3.45.

Changing only the node is the Unix branch of `connect_below_passing`.

What a person sees:

- **`agora doctor`** (t-4583, `crates/agora-node/src/doctor.rs`, `holder_checks_with`) warns `holder-link-legacy` on Unix for a running
  holder below version 3. With logins on a descriptor, the bar is version 4. The warning names the process and the version and says
  to run `agora down --agents` at a quiet moment. It reads the node's note `run/hold.link` (version, pid, start time), never the holder.
- **`agora status` and `agora doctor`** also say `holder-old` (ADR-0093) for a version-1 holder only: its chat agents are resumed, not
  kept, across a node restart.

## How long an old holder can live

From [ADR-0079](../adr/0079-a-terminal-holder-keeps-agents-alive-when-the-node-stops.md) decisions 2 and 7, a holder ends at:

- `agora down --agents`;
- a machine reboot;
- a node that attaches and finds no agent left.

A new holder version is taken only when no agent runs. So a v1/v2 holder still running today was started before v0.3.45 (2026-11-28),
and since then its machine has neither rebooted nor had a node start at a moment with no agent running.

## What option A would do to such a machine (read from the code, not run)

- At start the node's `attach_existing` gets `Why::Other` from `open`, so nothing is taken up. Every new agent's `session()` gets
  `None` too, retried every 30 s (`BACKOFF`), so new agents run in the node itself. They are not kept across the node's restarts, and
  confined starts through the holder (version 7) are not offered.
- The old holder and the agents it keeps go on running: nothing ends them (`start_and_open` ends only a holder it started itself). They
  are out of the window's view until the person runs `agora down --agents` or reboots. The ledger keeps their entries as they were.
- The card says "the agents of such a holder end with it". **That is not what the code would do** without a further change:
  - either the node ends a refused Unix holder (it can: same user, the pid and start time are in `run/hold.pid` and the note);
  - or the doctor line must say that those agents run unseen.

## Machines (2026-12-17)

| Machine | Link version agreed (`run/hold.link`) | Holder started | Agora |
| --- | --- | --- | --- |
| gmktec-ubuntu (Linux) | 6: the holder is older than 0.3.81, kept because agents have run since (ADR-0079 decision 7) | 2026-12-16 | 0.3.82 |
| blackview (Linux) | 3: a holder from v0.3.45 to v0.3.63, kept 12 days by agents that never all stopped (agent-248's read) | 2026-12-05 | 0.3.82 |
| mac (macOS) | not known: asked on #project, no answer yet (agent-1 had not read it) | | |
| WHITE (Windows) | not affected: a holder below 3 is refused there since 3 shipped | | |

- **How long a holder lives.** blackview's holder is 12 days and some 37 releases old. A holder outlives many releases on a machine
  whose agents never all stop.
- **No v1/v2 holder on these machines.** Neither Linux machine runs one, so option A would refuse nothing here today.
- **No count anywhere else.** There is no hub-side count: the note stays on its machine, and option B would need a new report.

## Stale items on the card

- **The ADR text items are already done.** The card's "ADR-0137's text (L25's NUL in the proof prefix, L39's Windows flip, both
  stale)" was corrected by "Status of the build (2026-12-13, t-6792)" in ADR-0137.
- **What option A touches.** The work left is in these places:
  - the code: `version_spoken` or `connect_below_passing`;
  - the tests: the v1/v2 rows in `holder_link.rs`'s tests, `crates/agora/tests/hold_pipes.rs`'s `holder-link-legacy` test, and the
    `holder-old` note tests in `holder_note.rs`;
  - the words: `doctor-holder-link-legacy`, `doctor-holder-old` and `status-holder-old` in `locales/`;
  - `docs/specs/holder-link.md` and a changelog fragment.

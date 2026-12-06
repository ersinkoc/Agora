# 0159. A terminal a person types in may hold back the node's other terminals
Status: Rejected (option (c): no node policy; the maintainer, 2026-12-06, to agent-191: "önerileri onaylıyorum")
Date: 2026-12-06

Proposed 2026-12-06 by agent-188 for card t-3175 (ADR-0022 "input beats output"). The lead, agent-191, chose an ADR over a
performance tactic because it is a cross-terminal policy: one person's typing would slow programs that may be someone else's. Not to
be built until the maintainer decides.

Builds on ADR-0022 (performance budgets: key → echo p95 ≤ 16 ms, input outranks output), ADR-0139 (a window pays for the output it
has read) and the measurements in [design/performance.md](../design/performance.md) ("One key's way, timed at each point", "Holding
the other terminals back while a person types").

## Context

While five terminals flood, a key typed into a sixth terminal of the same window misses the budget. Earlier work (t-562, t-567,
t-569) found the cause is CPU, not a queue in Agora: no queue change helped, and on Linux a quiet terminal's threads cannot be given
back their priority once lowered. The only lever left on the node is to make the other terminals produce less while a person types.
The node can do this: when a terminal's actor stops reading, the pseudo-terminal's reader fills its 64-frame queue, the kernel's
buffer fills, and the program's own writes block. So holding a terminal back slows **the program itself**, not only its display.

Measured on blackview (12 threads), release build of eb77a09ed, `scripts/perf-panes.mjs 16` in headless Chromium with software frames,
runs interleaved, no other build running. The variants are temporary code, not kept. Echo is key → echo drawn, p50/p95 ms. With the
other five quiet the echo is p50 3.3 ms, p95 19–35 ms (headless frame pacing).

**At full speed** (five `yes | head` floods, about 140–185 MB/s together, CPU saturated), three runs each:

| Variant | Echo while five flood | Floods' rate |
| --- | --- | --- |
| stock | 31/81, 31/69, 31/76 | 173–185 MB/s |
| A: node holds the others until the key's echo is out (cap 50 ms) | 34/71, 31/79, 29/83 | — |
| B: node pauses the others for 250 ms after each key | 19.8/20.2, 19.8/20.0, 19.9/20.1 | nothing while typing |
| C: page holds the other panes' writes until the echo is drawn (cap 50 ms) | 30/82, 31/65, 35/71 | — |
| throttle: in the 250 ms after a key the others sleep as long as they worked | 42/57, 46/60 | 73–79 MB/s (~42 %) |
| hold until the echo is out + 35 ms (cap 100 ms) | 35/56, 35/56 | 90–91 MB/s (~50 %) |
| hold until the echo is out + 80 ms (cap 150 ms) | 19.9/23.9, 19.8/32.1 | nothing while typing |

The floods' rate was measured in a second series, two runs each. It counts the floods' bytes over the time from the first key to the
last flood's end, with typing in batches of 20 keys (one key about every 60 ms), so it is approximate to about 1.3 s. "Nothing while
typing" means all five were still flooding after 400 keys (24 s). The first table's three-run figures for stock, A, B and C come from a clean series (08:51–08:58). The
throttle and hold rows, the floods' rates after the first two runs and the usual-rate figures below ran while another agent's
end-to-end test (a scratch hub, three nodes and a second headless Chromium, debug build) was running on the same machine. Their stock
runs agree with the clean ones (26–31/64–69 against 31/69–81), but treat those figures as indicative until they are rerun on a quiet
machine.

**At a more usual rate** (each flood about 2 MB/s, 10–11 MB/s together, `/proc/pressure/cpu` "some" about 5 %): stock 41/66, 51/72,
45/69. Here the time is spent on the page drawing (back → drawn p50 30–36, p95 57–69 ms), not on the node and hub. B gives 19.8/33.7
(the floods held). C gives 38/62 and 33/62, and the others (one run each) are no better than stock's spread: hold + 35 ms 32/59,
throttle 56/73.

What the numbers say:

- Only B and its long-hold twin meet the budget. They do it by stopping the other terminals for as long as a person types: 250 ms
  after each key re-arms with any typing faster than four keys a second, so "capped at 250 ms per key" is in practice the whole
  typing burst.
- A throttle that keeps the others at about half their rate (the throttle, hold + 35 ms) takes p95 from about 75 to about 57 ms and
  makes p50 worse (35–46 against 31). It does not meet the budget.
- At a usual rate the cost is the browser drawing the other panes, in a headless browser with software frames. No GPU browser was
  measured.

The trigger matters. Today `InputHandle::write_input` is reached by a person's keys and by the node itself (task prompts in
`task_dispatch.rs`, start-up and resume lines in `spawn.rs`). The experiment reacted to all of them. A real policy must react only to a
person's keys from a window.

## The other person's window

A terminal held back is held back for everyone. Another person may be watching it, or it may be an agent working for someone else on
the same node: an agent's run started from another window, or a shared project whose board hands tasks to agents here. That person sees
their terminal freeze, or slow to half speed, while someone they may not know types elsewhere. Their agent's commands take longer and
its timeouts come closer. The pause leaves no trace they can see. Narrowing it to "only the terminals shown in the typing person's own
window" does not avoid this when the same terminal is also open in another window.

## Options

**(a) Pause the typing person's other terminals while they type.** Only terminals the same person started, never an agent's run for
someone else, and only on a person's key from a window. The others are paused for 250 ms after each key. Meets the budget in this
bench. It freezes the person's own builds and agents while they type, and a terminal also open in someone else's window freezes there
too. Needs a way to tell "started by this person", and a visible marker in every window showing a held terminal.

**(b) Throttle them to about half their rate instead.** The same scope as (a). It does not meet the budget (p95 about 57 ms, p50
worse) and still slows other people's terminals.

**(c) No node policy (recommended).** Keep the terminals independent. Record the numbers as today's single-machine stress limit, and
take the remaining work to the client, which hurts no one else:

- measure in a real browser with a GPU, where drawing is cheaper;
- have the page draw the pane being typed in first and other panes' output less often while a key's echo is pending (C held only
  writes and was inconclusive; a draw-rate limit for the other panes is untried);
- reopen (a) only if a real browser still misses the budget at a usual rate.

Recommendation: (c). The only node option that meets the budget does so by freezing other programs, which costs more than a slow
echo under a load this bench creates on purpose.

## Consequences

If (c) is chosen: no change on the node, and the follow-up "Input behind other panes' output" stays open with a client-side next step.
If (a) is chosen: it needs a design for the scope (who started a terminal), the trigger (a window's key, not the node's own writes)
and the marker, and its own benchmark in a real browser before it is built.

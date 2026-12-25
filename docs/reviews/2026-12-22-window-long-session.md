# Long sessions in the web client, 22 December 2026

## What repeated

Four fresh sessions completed 200 rounds each without page errors. Neither engine showed steady heap growth after warm-up in both runs. The increase in visible rows tracks the closed agents that the person can still reopen or remove. Chromium took longer to echo a key at the end in both runs. A new window on the same hub showed the same variation. These runs give no evidence that age itself slows the window.

## After collection

C is Chromium and W is WebKit. Each row samples the Agents view with one shell pane after four collection requests. Heap is MiB of V8 used heap or JavaScriptCore snapshot node sizes. Compare within an engine. Elements are attached to the document. CDP columns count native DOM nodes and event listeners in Chromium. JS counts live registrations through addEventListener excluding once handlers. Detached counts removed element roots still reachable through weak references and disconnected at sampling time. This does not count every native detached descendant.

Every sample had one open or connecting WebSocket, seven intervals, no attached canvas, one live canvas context and zero WebGL contexts. Timers include the seven intervals. The Office view mounted a canvas during the rounds.

| Run | Round | Heap | Elements | CDP nodes | JS listeners | CDP listeners | Detached | Timers |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| C1 | 0 | 15.6 | 890 | 1105 | 292 | 400 | 0 | 9 |
| C1 | 25 | 27.1 | 1006 | 2418 | 435 | 695 | 1 | 9 |
| C1 | 50 | 28.4 | 1026 | 2449 | 435 | 699 | 1 | 9 |
| C1 | 75 | 29.4 | 1046 | 2480 | 435 | 703 | 1 | 9 |
| C1 | 100 | 30.2 | 1085 | 2540 | 435 | 711 | 1 | 9 |
| C1 | 125 | 30.5 | 1106 | 2573 | 435 | 715 | 1 | 9 |
| C1 | 150 | 30.6 | 1126 | 2606 | 435 | 850 | 1 | 9 |
| C1 | 175 | 30.3 | 1146 | 2635 | 435 | 723 | 1 | 9 |
| C1 | 200 | 30.6 | 1185 | 2695 | 435 | 731 | 1 | 9 |
| W1 | 0 | 31.2 | 890 | — | 292 | — | 0 | 9 |
| W1 | 25 | 37.4 | 1003 | — | 435 | — | 1 | 9 |
| W1 | 50 | 42.9 | 1026 | — | 435 | — | 1 | 8 |
| W1 | 75 | 42.6 | 1046 | — | 435 | — | 1 | 9 |
| W1 | 100 | 59.6 | 1085 | — | 435 | — | 1 | 9 |
| W1 | 125 | 41.7 | 1106 | — | 435 | — | 1 | 9 |
| W1 | 150 | 35.7 | 1126 | — | 435 | — | 1 | 9 |
| W1 | 175 | 38.9 | 1146 | — | 435 | — | 1 | 9 |
| W1 | 200 | 38.9 | 1185 | — | 435 | — | 1 | 8 |
| C2 | 0 | 15.5 | 890 | 1105 | 292 | 400 | 0 | 9 |
| C2 | 25 | 27.7 | 1004 | 2424 | 435 | 694 | 5 | 10 |
| C2 | 50 | 28.4 | 1026 | 2449 | 435 | 699 | 1 | 9 |
| C2 | 75 | 30.0 | 1046 | 2480 | 435 | 703 | 1 | 9 |
| C2 | 100 | 30.3 | 1085 | 2540 | 435 | 711 | 1 | 9 |
| C2 | 125 | 30.6 | 1106 | 2582 | 435 | 715 | 5 | 10 |
| C2 | 150 | 30.0 | 1126 | 2604 | 435 | 719 | 1 | 9 |
| C2 | 175 | 30.7 | 1146 | 2635 | 435 | 723 | 1 | 9 |
| C2 | 200 | 31.4 | 1185 | 2695 | 435 | 731 | 1 | 9 |
| W2 | 0 | 31.3 | 890 | — | 292 | — | 0 | 9 |
| W2 | 25 | 44.2 | 1004 | — | 435 | — | 1 | 9 |
| W2 | 50 | 57.8 | 1026 | — | 435 | — | 1 | 8 |
| W2 | 75 | 41.3 | 1046 | — | 435 | — | 1 | 9 |
| W2 | 100 | 54.4 | 1085 | — | 435 | — | 1 | 9 |
| W2 | 125 | 48.3 | 1106 | — | 435 | — | 1 | 9 |
| W2 | 150 | 34.1 | 1126 | — | 435 | — | 1 | 9 |
| W2 | 175 | 41.0 | 1146 | — | 435 | — | 1 | 9 |
| W2 | 200 | 46.2 | 1185 | — | 435 | — | 1 | 9 |

Round zero precedes lazy loading and the two extra chats. Compare rounds 50 and 200 at equal language and theme. In the three runs with a per-section inventory (C2, W1, W2), all 159 net additional elements were in navigation. Eight more list items match eight agents stopped between those checkpoints. The closed section in `Explorer.tsx` retains those rows until removal under ADR-0053. Chromium counted 32 more native listeners in both runs. The spike to 850 in C1 and the five detached roots in C2 both subsided.

## Idle cost and local shell echo

Each pair goes from start to finish. CPU is the sum of browser process user and system ticks in the test unit over eight seconds, as a percentage of one core. Bringing a blank tab forward did not hide the page in either headless engine. The hidden column exercises the application's visibility handler with document.hidden and visibilityState overridden and visibilitychange dispatched. It includes the blank tab and cannot measure operating system background throttling.

Each echo sample uses 50 synthetic keydown events in the focused terminal. DOM measures to the first observed increase in terminal row text. Frame measures to the following animation callback, which precedes display. This quiet shell is separate from the 16 flooding panes in the performance backlog.

| Run | Visible CPU % | Simulated hidden CPU % | DOM p95 ms | Frame p95 ms |
| --- | --- | --- | --- | --- |
| C1 | 0.37 → 2.5 | 3 → 3.62 | 10.4 → 16.6 | 13.3 → 22.8 |
| W1 | 3.62 → excluded | 2.12 → excluded | 14 → excluded | 29 → excluded |
| C2 | 0.25 → 2.37 | 2.87 → 3.87 | 12.1 → 19 | 13.9 → 24.5 |
| W2 | 4.12 → 3.87 | 2 → 2 | 14 → 14 | 29 → 29 |

Release preparation overlapped W1's last timing interval. Only W2 supplies a quiet WebKit pair.

## Repeating the workload

On blackview, use the production web build and release binaries for `agora` and `agora-fake-agent` at `56a1a14d6`. Run the browser harness on a disposable local hub and node. Open a shell alongside ten fake chat agents. Add two more chats in the first split. In each round split right, alternate between those chats, visit Changes, return to chat, close the split, open and dismiss the palette, visit Office and Settings → Appearance, then return to Agents. Send a prompt every fifth round starting at one. Switch English/dark and Turkish/light every five rounds. Stop and replace one other chat every 20 rounds. Restart the hub and wait for the live indicator at rounds 25, 75, 125 and 175.

Sample after 1.5 seconds of settling every 25 rounds. Track removed elements with a MutationObserver and weak references. Track timers, listeners, contexts and sockets before page startup. Use Runtime.getHeapUsage and Memory.getDOMCounters on Chromium and sum the size field of Heap.snapshot on WebKit. Keep only aggregates. Repeat from scratch in each engine.

## Same-hub control

A fifth 200-round run in Chromium completed with no page errors. The local shell frame p95 rose from 14.9 to 16.5 ms and visible idle CPU from 0.25% to 2.75%. For repeated trials after Ctrl+U the observer counted occurrences of the typed character because clearing a line can leave its total padded length unchanged.

The old window stayed frozen while a second page in the same context showed the same 13 running and 10 closed agents. The browser process totals include that extra page. Renderer task time is the change in CDP TaskDuration divided by elapsed time, expressed as a percentage. It excludes other processes. After closing the fresh page we resumed the original one, then used Clear closed on the disposable hub.

| Window | Closed | Browser CPU % | Renderer task % | DOM p95 ms | Frame p95 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original | 10 | 2.00 | 1.01 | 17.0 | 20.1 |
| Fresh | 10 | 2.00 | 0.58 | 22.5 | 29.8 |
| Fresh again | 10 | 2.75 | 0.33 | 12.4 | 13.8 |
| Original resumed | 10 | 1.12 | 0.53 | 19.8 | 25.1 |
| Original cleared | 0 | 1.25 | 0.68 | 20.2 | 29.9 |
| Original cleared again | 0 | 0.87 | 0.50 | 20.6 | 29.9 |

The 14–30 ms spread includes both extremes in the fresh window alone. Removing closed rows did not reliably lower the tail. A separate ten-key CPU profile sampled input, the socket callback and frame handling. It did not isolate a single expensive application function. The profiler and the observation script add work, so that trace is excluded from the timing table.

## Idle rendering

In a 31 second idle Chromium profile, 98,514 of 99,245 samples were idle. Inclusive sample counts included App (68), tiles (33), approvalList (18), ExplorerRows (16) and TabStrip's measurement callback (14). These counts overlap. A separate React DevTools hook counted function component fibers marked as having performed work in each commit, skipping shared child subtrees. These counts estimate render work, not pixels painted.

| Sample of 31 s | Commits | Commits with broad component work | Function components in each broad commit |
| --- | ---: | ---: | ---: |
| Original, 10 closed | 18 | 11 | 519–532 |
| Original, closed cleared | 20 | 11 | 386–398 |

In both samples, work clustered around seconds 6 and 21. The 15 second timers were the connection probe, the Console clock and the device directory refresh. Pairing polled every 20 seconds and usage every 30. A session poll at 60 seconds also fired once in the first sample. The timers alone do not identify which updates reached App. The next check is to trace state changes and distinguish unchanged replies from fresh readings with 40 agents.

## Tracing 40 agents

On the web tree at `eb2ae1222`, a disposable release hub and node ran a shell and 39 fake chat adapters. Headless Chromium displayed Agents with the shell in front. In private production builds before and after the change, a test hook labelled React state setters and counted function components at commit. A second probe recorded only the kinds of incoming events. Each sample measured CPU for 62 seconds, with a further 0.9 seconds of settling included in the commit and renderer counts. Both runs completed without page errors. The same simulated visibility change described above was used for the second half.

| State | Browser CPU % | Renderer task % | Broad commits | Device list and proofs | Pairing | Usage | Console clock | Live data |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Visible before | 1.90 | 0.886 | 19 | 8 | 3 | 2 | 4 | 2 |
| Visible after | 1.00 | 0.315 | 6 | 0 | 0 | 0 | 4 | 2 |
| Simulated hidden before | 1.39 | 0.796 | 23 | 8 | 3 | 2 | 4 | 6 |
| Simulated hidden after | 0.56 | 0.278 | 8 | 0 | 0 | 0 | 4 | 4 |

In both visible samples 40 agent resource events produced two commits in App. Each simulated hidden sample also received one node resource event and one reach change. React batched these differently. A Console clock commit involved 844–845 function components and the other broad commits involved 856–857. The clock feeds panel state and the inspector. Resource updates carry fresh history. Neither path changed.

The recurring work came from four device polls and four follow-up updates of fingerprints and registration proofs, three unchanged pairing replies and two identical usage reports. No broad commit came from the connection probe on its own. Reusing the previous state for unchanged replies removed all 13 repeat commits in each sample. Changed replies still update immediately. A transient device check failure retries after 15 seconds while the directory remains current. A negative verification result stays negative. The before and after values describe one pair on this machine, with the probes enabled.

## Streaming chat with 1, 10 and 40 agents

These measurements used fake agents. In a private production build on blackview, a test relay repeated a fake adapter's chat append five times per second per agent, with staggered starts and one usage report per second. It held each turn open. The window displayed one chat and the list of agents. No terminal output drove this workload. After warm-up, each 15 second sample received three usage events and one resource event per agent. A separate initial run counted App calls, including renders that did not commit.

In a Chromium profiling build, 23 commits containing only usage reports accounted for 3,887 calls to Icon with unchanged props. Icon took 7.4 ms of self time in total. CloseConfirm and CloseAgentMenu took 4.7 and 4.2 ms. Their agent prop changed identity even when their controls stayed the same. The date separator took another 3.5 ms. App and ExplorerRows accounted for 60.7 and 18.5 ms respectively, including work that depends on the new figures.

The first change reuses unchanged glyphs, actions and chat day labels. It still reads permissions and team actions from the current agent, listens for language and theme changes, and mounts confirmation state only for the requested agent. The update schedule and agent projections are unchanged.

Each duration in the table is wall time in ms from App entering render through React's commit hook, including any scheduling delay. The probes exclude the component profiler. Counts are broad commits with App work. Renderer CPU sums user and system ticks for renderer processes in the isolated test unit, as a percentage of one core. Values can exceed 100% on multiple cores. WebKit uses WPEWebProcess here. Its initial CPU filter found no process, so the WebKit cost rows use a repeat that counted it. P95 uses nearest rank and can equal the maximum in short samples.

| Engine | Agents | Initial App calls/s | Commits before → after | Before median / p95 / max | After median / p95 / max | Renderer CPU % before → after |
| --- | ---: | ---: | ---: | --- | --- | ---: |
| Chromium | 1 | 0.27 | 4 → 4 | 10.5 / 11.8 / 11.8 | 10 / 10.8 / 10.8 | 6.86 → 6.80 |
| Chromium | 10 | 1.73 | 24 → 23 | 11 / 13.3 / 13.5 | 7 / 12.8 / 13.3 | 11.46 → 11.66 |
| Chromium | 40 | 1.93 | 29 → 29 | 13.1 / 26.3 / 28.5 | 11.1 / 24.3 / 24.9 | 24.65 → 24.39 |
| WebKit | 1 | 0.27 | 4 → 4 | 11 / 13 / 13 | 11 / 14 / 14 | 62.37 → 56.37 |
| WebKit | 10 | 0.93 | 13 → 14 | 9 / 15 / 15 | 10 / 13 / 13 | 125.34 → 108.42 |
| WebKit | 40 | 1.07 | 15 → 12 | 15 / 32 / 32 | 13 / 27 / 27 | 129.40 → 121.27 |

In a separate run a local shell was in front with 40 fake adapters behind it. Each row pools five groups of 50 synthetic keystrokes, with Ctrl+U between groups. Times in ms run to the DOM change or following animation frame as above. Each pair compares the original build with the first change.

| Engine | Background | DOM p95 | Frame median | Frame p95 |
| --- | --- | ---: | ---: | ---: |
| Chromium | Idle | 33.8 → 33.4 | 19.2 → 18.2 | 36.6 → 35.9 |
| Chromium | Streaming | 31.4 → 34.1 | 29.9 → 29.9 | 42.5 → 44.1 |
| WebKit | Idle | 14.0 → 14.0 | 28.0 → 28.0 | 29.0 → 29.0 |
| WebKit | Streaming | 16.0 → 16.0 | 28.0 → 28.0 | 35.0 → 34.0 |

These single runs measure this workload on one machine. The commit counts vary with event batching. The idle controls help show how much key timing varies independently of streaming.

At 40 streaming agents the p95 for a broad commit fell in both engines, but remained above 15 ms. The two frame p95 results moved in opposite directions. There is no consistent improvement in key timing here. The second profile still showed 760 action menu renders over 19 usage-only commits because team actions changed identity on every one.

## How much work did the echo observer add?

Reading `innerText` in the observer can force the browser to update style and layout. A Chromium trace on `7a428bef3` repeated the 40-stream test with that read, then with `textContent`, which also counts text in hidden descendants. Both runs detected all 250 echoes. The frame endpoint is the next animation callback after detection. It does not measure display presentation.

The private trial moved the working symbol's opacity animation from the SVG to its sidebar wrapper and applied `contain: layout style` and `will-change: opacity` to that wrapper. The terminal host already has strict containment. Each row compares the same observer and engine, in milliseconds.

| Engine and observer | DOM p95 baseline → trial | Frame median baseline → trial | Frame p95 baseline → trial |
| --- | ---: | ---: | ---: |
| Chromium, innerText, untraced | 34.1 → 29.2 | 29.9 → 30.0 | 44.1 → 37.9 |
| Chromium, innerText, traced | 31.7 → — | 29.9 → — | 44.7 → — |
| Chromium, textContent, traced | 17.4 → 13.9 | 30.0 → 29.9 | 40.6 → 36.5 |
| WebKit, innerText, untraced | 16 → 17 | 28 → 28 | 34 → 35 |

Changing the observer reduced the apparent DOM delay much more than the frame delay. In the baseline textContent trace, the slowest 13 keys averaged 25.4 ms overlapping UpdateLayoutTree and 0.7 ms overlapping Layout. The other 237 averaged 14.8 and 0.2 ms. Trace events can nest, so these durations should not be added. Only four Layout events exceeded 2 ms. Their root was the document, with 166–279 dirty objects out of about 2,245. UpdateLayoutTree exposed no element count. A separate 50-key trace recorded 10,208 animation invalidations on working state SVGs. This count motivated the trial but gives no duration per invalidation.

Chromium frame p95 fell in both comparisons. The five untraced trial groups ranged from 31.9 to 51.1 ms at p95. The slowest 13 keys in the traced trial still averaged 27.8 ms in UpdateLayoutTree, against 14.7 ms for the others. WebKit showed no frame gain. With this spread and no clear reduction in style time, the trial CSS stayed out of the product.

## Does moving the working symbol's animation still help?

On 25 December 2026 on blackview, I repeated the private opacity trial on `9c41d943c` with the production web build and matching debug binaries. Both browsers used an untraced MutationObserver reading `textContent`. A local shell had focus while 40 fake adapters each sent five chat updates and one usage report per second. The sidebar showed 40 working rows with 40 rings at the start and end of every sample. Only one working symbol matched the trial selector. Its computed `breathe` animation moved from the icon to the wrapper. The rings kept their own animation.

Each condition ran once, with five groups of 50 synthetic key presses separated by Ctrl+U. Chromium 156 ran the baseline first and WebKit 27.2 ran the trial first. All 1,000 keys echoed with no page errors. Times in milliseconds run from keydown to the DOM change or the next animation frame callback. Each pair shows baseline → trial. The first three columns pool all 250 keys per condition using nearest ranks. The last shows the range of the five group p95s.

| Engine | DOM p95 | Frame median | Frame p95 | Group frame p95 range |
| --- | ---: | ---: | ---: | ---: |
| Chromium | 26.4 → 21.8 | 30.2 → 30.1 | 49.9 → 50.7 | 42.2–57.2 → 41.1–66.5 |
| WebKit | 23 → 22 | 28 → 28 | 47 → 46 | 40–55 → 36–53 |

The repeat showed no consistent difference in frame delay. In both engines the spread between groups exceeded the change in frame p95. This comparison says nothing about the cost of the rings. The product CSS stays unchanged.

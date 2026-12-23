# The hub on a slow disk

22 December 2026 · t-13504 · Linux x86-64, gmktec-ubuntu

The main browser runs compare debug builds based on `8dde7e609`, without and with the node link change; both precede the session-access wait. Each setting ran once, so the numbers describe these runs rather than a repeatable speedup. The 23 December t-13529 comparison at the end uses separate before and after builds, also one run per cell.

## What the delay measures

Each run starts a loopback hub, two local nodes with separate data folders and a fake adapter
on each side of the same project. Chromium opens the real window. A terminal subprocess
echoes a numbered marker for each key. The test measures the matching WebSocket frame and
the next animation frame after the marker appears. The adapter on the first machine asks
for an approval. A second session signs in with a new one-use code. Mesh latency includes
reading the matching message through the other fake adapter.

Only the test hub sees the delay. A test library checks the descriptor path against that
run's temporary hub directory, waits before each fsync or fdatasync there, then calls the
real system call. The wait ends at the 60-second cutoff. The node event buffers, browser,
personal files and other processes have no injected delay. All times are wall times.
The two nodes' local event acknowledgement files are sampled every 50 ms. An advance
shows progress. The gap between advances includes time with no new events.

## Where a sync can hold up a window

| Call | Execution and lock | What can wait |
| --- | --- | --- |
| `stream_events` → `NodeEvents::write` → `persist_events` | One admitted event writer uses a blocking task. The node link awaits that task. | On the original link even a ping behind an event has to wait for the batch. |
| `Hub::ingest` → `NodeSession::event_stored` → `SqliteStore::append_inner` | The writer holds the hub state mutex and then the store connection mutex. | A foreground WAL sync can delay other users of either lock. |
| `checkpoint::run` | The checkpoint thread uses its own SQLite connection. Its extra `held_pass` at 8,192 frames takes the shared connection mutex. | An ordinary passive pass can sync the WAL and database without owning the hub state mutex. |
| Replay checkpoint | The replay checkpoint thread syncs its temporary snapshot and the parent directory. | The sync trace distinguishes these from SQLite writes. |

SQLite uses WAL with synchronous NORMAL. A commit need not issue its own sync. The hub
acknowledges committed events subject to the existing standby position rule. The test
does not simulate a power failure.
## Results

A held SQLite connection no longer prevents a node from getting a pong or relaying
terminal frames while its batch waits. **A key from a real window still waits for the
hub's disk.** All ten keys in the first burst waited in both builds at each injected
delay. Neither node logged a lost link. The other node's acknowledgements and a new
window could still wait several seconds.

The builds are debug builds of `8dde7e609` without and with the node link change.
Both ran the same fake agent. A 2.1 s pause let the background checkpoint finish
before the first cross-machine message. The first burst began about 25 ms after that
message was submitted. Each burst of ten keys waited for the matching numbered echoes
before another could begin. A burst was due every 5 s. A 6 s wait therefore skipped
one burst. These are single runs per setting, too few to claim a speedup without delay.

All columns after the key count are milliseconds. Keys show median, p95 and maximum
from browser keydown to WebSocket echo. The remaining operations show their maximum.
Window means opening a signed-in tab through two animation frames after its start
action appeared. Approval includes making a request, choosing Allow and waiting for
the button to disappear. Sign-in is one submission to HTTP 200. Ack shows the first
observed advance on each node. Recovery gives the completion time of the first new
burst after the cutoff, relative to the cutoff.

| Delay | Build | Keys | Key echo | Mesh | Window | Approval | Sign-in | Ack A / B | Recovery |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | before | 120 | 13.8 / 24.7 / 29.3 | 30 | 1553 | 2378 | 52 | 152 / 203 | 94 |
| 0 | after | 120 | 10.8 / 16.6 / 19.7 | 30 | 1584 | 2384 | 71 | 152 / 203 | 79 |
| 300 | before | 120 | 9.2 / 320 / 323.3 | 239 | 2838 | 1878 | 363 | 405 / 454 | 89 |
| 300 | after | 120 | 8.3 / 316.7 / 318.5 | 30 | 2790 | 1951 | 367 | 403 / 454 | 52 |
| 1000 | before | 120 | 12.0 / 1019.7 / 1024.7 | 30 | 1582 | 1588 | 50 | 1106 / 1155 | 66 |
| 1000 | after | 120 | 12.2 / 1018.9 / 1023.1 | 30 | 1564 | 1657 | 59 | 1106 / 1156 | 71 |
| 6000 | before | 110 | 6.8 / 6020 / 6023.7 | 3035 | 5613 | — | 3019 | 6134 / 6185 | 85 |
| 6000 | after | 110 | 10.4 / 6029.3 / 6033.3 | 3054 | 5629 | — | 3036 | 6179 / 6179 | 64 |

The six-second runs displayed the approval, but the test waited for one specific
card. A separate 12-second repeat selected the visible Allow button and measured
4,933 ms before and 4,789 ms after for the first round trip. All sign-ins returned
HTTP 200. The longest delivery to the second agent was 3,054 ms. No burst overlapped
the next one. These numbers include browser scheduling and the time it took the
test to find and press a button.

With an additional fake ACP agent on the same machine, its row first showed
“Running a command”. All ten keys typed half a second into a six-second delay
waited 5,569–5,577 ms on the changed build. This trial establishes that the agent
was working. It does not establish which individual activity frames were in flight.

## What changed in the node connection

The hub keeps polling the one pending write while it answers pings and forwards
terminal traffic. It can hold another 16 events up to 64 KiB with the existing
one-frame lookahead. It stops reading at the bound or at a frame that depends on
the write. It can still send queued commands. A terminal input or resize reply
can reach the requester before the event is stored. Control frames that depend
on the write stay ordered behind it.

When one test node stops reading, a large command fills its pipe. Another node
still gets its event acknowledgement before that pipe drains. The hub keeps
polling the writer while making the send so a queued acquisition of the writer
permit cannot keep it from other machines. A link ending during an admitted
write waits for settlement. The replay test found one copy of each event.

## Two sources of delay on a real key

Two further diagnostic runs logged wait times above 40 ms and captured the
test hub's stack at the foreground sync. These runs identify calls. They were
outside the quiet timing window.

- At 2.1 s after a warm key, the next input passed the session check in under
  1 ms. The same millisecond or the next, `forward_command` called
  `Audit::record_target` for the individual sent row. SQLite synced the WAL in
  the commit on the window's task. The command had been routed. The window
  could not read its echo or the next keys. All ten echoes took 6,008–6,028 ms.
- At 6.2 s, after the five-second state check for counting inputs together,
  all ten session checks took under 1 ms. The sync came from
  `Hub::ingest_locked` → `NodeSession::event_stored` → `SqliteStore::append_inner`.
  The writer acquired the view in under 1 ms and held it for 6,001 ms.
  `Hub::audit_rollup_answered` waited 6,001 ms for the view and `Hub::hub_record`
  waited 4,037 ms. Nine echoes arrived in 3.8–16.9 ms. The last took 6,004 ms.

The timing of the first sync matters. In a separate run without the initial
pause, all six-second WAL syncs were on the checkpoint thread and the maximum
echo was 33 ms. The node link fix leaves the audit write and these view waits
open. It changes neither session checks nor audit durability.

## Reading two published facts during a node append (23 December)

The next change makes the hub record and existing last-change positions available
only while storing a decoded node event that cannot change an agent's state. It
shares the existing map and a copy of the record under the view lock. The slot
closes on every return from storage, before publishing. A missing position still
requires checking the view. A state change or node start keeps the old order.
No permission decision uses the slot.

On the previous build a reader timed out after two seconds with the view held.
The regression test now blocks an actual append at the store mutex, reads the
record and counts a successful input before releasing the writer. It also checks
that a restart invalidates that candidate. A second test excludes starts from
the shortcut.

The two diagnostic trials above were repeated in a quiet window on the same
machine with timers at both reads. Each row describes the first ten keys of one
trial. The previous runs were outside the quiet window. The sync can fall between
different keys, so these are traces of where the time went, not throughput estimates.

| First sync | Previous echoes (ms) | With shared facts (ms) |
| --- | --- | --- |
| Individual audit write at 2.1 s | All 6,008–6,028 | All 6,024–6,032 |
| Node append at 6.2 s | Nine 3.8–16.9, one 6,004 | One 3.4, nine 6,012–6,025 |

In the second trial ingest held the view for 6,009 ms. During that sync the
answer check took 3 µs and the record read took 7 µs, one observation each,
down from waits of 6,001 and 4,037 ms. The next read of standby grants still
waited 1,876 ms. Previously all ten session checks finished before the sync.
This time two had finished. The third waited 6,008 ms for the store in
`SignIn::access`. The two shorter reads give no guarantee of a shorter echo.
The individual audit write still waits for disk.

## Many short writes

A separate 60-second run delayed 108 syncs by up to 60 ms each. Ten keys
every five seconds gave 120 echoes with median 10.1 ms, p95 69.4 ms and
maximum 74.3 ms. Both nodes had one generation-one link opening and no
subsequent down or reconnect event in the hub log before shutdown.
The fake adapters attempted a message every 50 ms when idle. Thirty arrived
and 1,161 attempts hit the mesh rate limit. This limited the write load.
The experiment did not reproduce the simultaneous disconnects observed during
release testing. It delayed only the test hub's syncs and did not impose
system-wide I/O pressure.

## When a slow disk takes a machine offline (t-13529, 23 December)

A different rig: a loopback hub with nodes and no browser, debug builds before and after t-13529. Every sync of the hub waits as the row
says, or, in the last row, every disk call of the hub. A drop is a link that ended, on two
machines together; silence is the longest time a node heard nothing
from the hub.

| Delay on the hub's disk | Drops before | Drops after | Longest silence before | Longest silence after |
| --- | ---: | ---: | ---: | ---: |
| 12 s for each sync | 0 | 0 | 16.1 s | 10.0 s |
| 40 s for each sync | 2 | 0 | 25.0 s | 13.0 s |
| A mix of short and long syncs | 0 | 0 | 24.2 s | 14.0 s |
| 4 s for every disk call | 8 | 0 | 25.0 s | 19.5 s |

One run for each cell, so the seconds show an order of size, not a speedup. Before, each link asked the store on its own task whether its
certificate was still valid; it could not answer while another write held the store. The rig does not reproduce the
drops seen on blackview, so it does not show what caused those.

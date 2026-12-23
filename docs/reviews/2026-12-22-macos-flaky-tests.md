# macOS flaky tests under load, 2026-12-22

For t-13495, on Apple silicon running macOS 27.2.1 at `8dde7e609`, each invocation ran one exact test
from a prebuilt debug test binary in its own temporary directory. Four low-priority CPU workers ran
throughout each batch. Times in seconds include process startup and teardown.

| Test | Concurrent copies | Passed | Median | p95 | Longest |
| --- | ---: | ---: | ---: | ---: | ---: |
| `a_standby_started_again_in_the_outage_does_not_take_over` | 6 | 200/200 | 4.06 | 4.35 | 6.60 |
| `a_flickering_screen_is_said_idle_once_under_the_gate` | 8 | 200/200 | 9.98 | 11.39 | 11.64 |

## Standby restart during an outage

The original `hub_takeover_standby` failure occurred at `hub standby enable` after a fresh build alongside
three other suites. Its log was lost. All repeats kept the existing 20 s startup limit and verified that
the restarted standby did not take over while disconnected. The timeout did not recur under this load.
The original cause remains unknown.

## Input box flicker

On 2026-12-04 the ungated control in `detection_gate` missed all seven 150 ms appearances of the box.
The screen check can back off to 200 ms after four unchanged checks. The current fixture shows the box
for 350 ms each time. In every repeat the control reported idle more than once and the agent with the
600 ms confirmation interval reported idle exactly once. The historical Windows failure is tracked
separately in t-13511.

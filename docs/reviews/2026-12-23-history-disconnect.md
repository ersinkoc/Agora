# Usage, Activity and history across a disconnect (t-13980)

2026-12-23, Linux, Chromium. Two windows in one signed-in browser context, one scratch hub and two local nodes.
Only `agora-fake-agent` ran on the nodes. The narrow window was a 390 × 844 viewport. No physical phone or provider account was used.
See also [Two windows](2026-12-22-two-windows.md).

## Controlled readings

A temporary page mounted the web client's quota cards and Activity list. It supplied readings, a clock and a delayed list loader.
These checks cover rendering and filtering. The 238 rows came from the action labels in the English locale, without performing
238 operations on the hub. Each run checked both the expected text and the position of its numbered actor.

| Input | What appeared in English and Turkish, light at 1440 × 900 and dark at 390 × 844 |
| --- | --- |
| One login on two machines. At 23:50 UTC, 82% resets at midnight and the newer 84% resets two seconds later. | One card at 84%. The remaining 10 min 2 s rounded up to “Resets in 11 min” and “11 dk içinde sıfırlanır”. Both showed 02:00 GMT+2. |
| 00:10 UTC, before a fresh reading | Two cards. Both five-hour windows said they had reset and had no new reading. Neither repeated 84%. The seven-day window still showed 40% on the machine that reported it. |
| Fresh readings of 4% and then 5%, resets at 05:00 UTC and two seconds later | One card at 5%, with 4 h 51 min left. |
| Activity, actors p900 through p663, one minute apart | 238 entries in order in each run, including four terminal inputs in one row, a late denial and a machine-reported approval. |
| Search for slow, then p900. The second answer took 10 ms and the first took 1.25 s. | One row for p900 remained in all four runs after the old answer arrived. |

## The last lines in an open window

On main `9d574d4db`, two windows watched the same terminal on Harbor. The program printed a marker, 140 more lines
and a final word, then exited normally. One window stayed on Terminal. The other switched to Conversation and showed
the marker in its scrollback. Both said Finished. Terminal still showed the last word. Conversation lost the marker
and displayed an empty terminal even after two seconds. Two separate agents gave the same result.

Focus removed the history view on exit and mounted a new terminal. By then the node had dropped the terminal.
The regression test failed at the first check after exit. Focus now keeps the open history and its search.
When it has lines from an ended agent, it disables refresh and keeps those lines across reconnects.
This changes no storage on the node. Reloading the window discards the local view.

## Two windows, one machine away

The live checks used the candidate on `ef9e4199a`. Atlas stayed online while the Harbor node was suspended until the hub
marked it away. Each window had a different agent on Harbor open. The quota and Activity checks above used the web
changes from t-13780 and t-13705 before they landed.

| Action | Observed |
| --- | --- |
| Leave History open on four messages. Search for Violet while Harbor is away. | The prompt and echo matched. The echo was selected at 2 / 2 and stayed selected when Harbor returned. |
| Filter the other agent's Conversation for SUNFLOWER before it exits. | KEPT SUNFLOWER 308 remained visible after exit, while Harbor was away and on reconnect. Refresh was disabled. The note warned that the last output might be missing. |
| Reload that terminal while Harbor is away again. | The page named Harbor. On reconnect it said the output was no longer available, as expected for this node. |
| Reload the chat while away and open an empty History. | It named Harbor. The open dialog still showed the waiting message after reconnect. Closing and reopening after another prompt showed all six messages. See the repeat below. |
| Search the palette for Usage, then Settings for scrollback. | Settings: Accounts opened `#/usage`. Enter on scrollback opened `#/settings/terminal/terminal-history` with Lines of history kept. |
| Filter two tasks on Atlas by supply. | One result, Üsküdar SUPPLY sentinel. The dialog had the correct number and title. Its detail request failed. See the local board check below. |
| Stop the scratch hub with the same conversation open at 1440 and 390 pixels. Restart it and send Dawn 188. | Both windows showed the question and its echo once each. Neither document was wider than its viewport. |

## Empty History and the local board

On `04a910864`, the chat was reloaded with Harbor away and History was opened before any messages arrived.
Twice, the chat behind it had the question and its echo again for over three seconds while History still said
“Shown when Harbor is back” and showed 0 / 0. Reopening gave 2 / 2. History had frozen the empty list and its
reason for being empty. It now follows the connection state until the first messages arrive, then holds them
in place. A history that already has messages keeps its position as before.

The Atlas card had a distinct detail field in the repeat. Its title and number were right. The request for
details failed even before the first disconnect, during both disconnects and after both recoveries. Only Atlas
had that project. This matches the [local board case in ADR-0206](../adr/0206-which-board-can-read-a-task.md). That decision is proposed.

With the fix, the same open dialog went from 0 / 0 to 2 / 2 and showed the expected echo without reopening.
A second control gave Harbor the Atlas project as well. Filtering the shared board for supply found the same
title. Its detail text and creation record were visible before the disconnect, while Harbor was away and
after it came back.

# Window layout review, 2026-12-22 (t-12960)

## Coverage

A scratch hub and fake agents supplied empty, single and crowded lists. The first pass captured 832 screenshots at 390, 768, 1280 and 1920 CSS pixels in English and Turkish, with light and dark themes. It covered Home, Needs you, Agents, Projects, the board, flows, Team, Machines and its tabs, Usage, Settings, terminals and conversations. A second pass added 152 captures with long names, a pending request, forms and pane headers. The 390 and 768 runs emulated touch in Chromium. A separate mouse pass checked the Agents list from 768 up.

To repeat the narrow cases, use the browser harness with a long machine name, start 14 fake agents with long names, and ask a fake adapter for approval. Compare a single machine with All machines after the data arrives. Check the first row of content under each tab as well as the buttons themselves. For touch, inspect the element under each point along the centre of a button. A transparent extension can be clipped by an ancestor even when its computed size looks right.

## Changes checked

| Place | Before | After | Evidence |
| --- | --- | --- | --- |
| Home, agent cards | Long names and numbers could overlap or leave their card. | The name yields space to the number and both stay inside the card. | `7a3769139` |
| Navigation | Counts covered part of the icon. | Counts sit at the corner, clear of the icon, with or without labels. | `7f06c1eb3` |
| Task filter | The examples ran out of the field with both sidebars open. | A short hint fits a narrow field. The full hint stays in the title and accessible description. Wide fields keep the examples. | `8d0ee7969` |
| Agents, empty project | The list gave no next step. | An empty list explains its state and offers Start an agent where available. | `cc4556a23` |
| Home, Needs you | A long timer could leave just two letters of the name. | The name has its own line. The machine and request share the next line with both times. The title keeps the full machine and request. | `83194b17c` |
| Agent pane | System prompt was a 16 px link. Compact buttons were 22 px wide. | A transparent touch area extends each control to 44 px high. Adjacent buttons share the 2 px gap evenly for a width of 24 px at 768. | `e237a551b` |

## Other findings

- In the 768 px touch sidebar the three action buttons crowded the names out of the Agents list. The approved layout left the arrow in place, moved Rename and the original menu into its expanded row and placed the number beside the facts. The first 12 letters of the sample took 74 px in 109 px of space. The menu retained conditional actions including team roles. The maintainer approved this move in t-13138.
- Machines placed Update all agents on its own row for one scope, moving every tab. The approved layout put it next to Add machine in the header. The top of the tabs stayed at 156 px at 768 and 153 px at 1280 and 1920. On phones the approved layout gave Manage a full line above the two other controls. The maintainer approved both moves in t-13138.
- The plugin screenshot timed out once in light mode. The full repeat matched all 28 screens and 30 more light draws passed, including a late font and CPU slowdown. The observation is in [Follow-ups](../backlog/follow-ups.md) (`41febe7de`).
- The phone test assumed every system fallback was narrower than the shipped font. WebKit on CI drew wider text. The test now supplies both bundled subsets at 90% while the normal files are held (`bbbfc6963`). At 390 px the Turkish project tabs grew from 391 to 424 px. A separate 115% trial shrank from 472 to 424 px. Both engines kept the selected tab visible and respected manual scrolling.

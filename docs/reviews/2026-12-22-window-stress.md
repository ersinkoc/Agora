# The window with long names and large text

22 December 2026 · t-13301 · Linux, Chromium, web sources at `d9de4dd6a`

## What the existing checks see

The [reachability list](../../scripts/reachable.json) contains 184 routes and actions. Its 109 desktop, 71 phone, three tablet and one empty entry include different ways to reach the same view. A passing row says the expected element appeared. Its text can still be cut off.

The [visual check](../../scripts/visual-regression.mjs) has 28 reference images. These are the only default reference views, with short English sample text in both themes.

| Reference views | Desktop | Phone |
| --- | --- | --- |
| Gallery, Home, Settings gallery, sign-in | Yes | Yes |
| Empty pane, plugin panel, themed cards, pack export, import and keys | Yes | No |
| Project tabs, machine tabs, map, usage, chat, clipboard, side panels, agent actions, command menus | No dedicated image | No dedicated image |

## How to repeat the checks

Use demo data in the development window. Keep the existing IDs for the linked samples. Extend the arrays to 12 machines and 40 agents with distinct IDs. Give each machine, agent and project a 60-character name with no spaces. Keep a machine with a nearly full disk. For the empty pass clear the arrays for machines, agents, boards, projects, messages and approvals.

Use 1440 × 900, 1024 × 768, 820 × 1180 with touch, 390 × 844 with touch and 844 × 390 with touch. The last two use the phone frame. Repeat in English and Turkish, light and dark. For large text keep the same viewport and set the root font size to 200% (32 CSS pixels). This scales rem sizes. Media queries and fixed pixel sizes can behave differently under browser zoom.

Open the addresses for Home and its queue, Agents, Projects and each project tab, Changes, chat, usage, Machines, Map and Settings. On phones include More, clipboard, individual agents and the four machine tabs. On larger screens visit all Settings sections and the theme editor. An address can redirect, especially with no matching item. Check the actual heading before counting a view.

Measure document width against viewport width. Inspect truncated text without a title, controls beyond the viewport and controls with another control at their centre. Check flagged items against screenshots and scrollable ancestors. For example, a row partly below the phone navigation bar can scroll into view. A task list with four pixels of visible height cannot show even one line.

In the demo Start dialog, delay the kind list by 2.7 seconds. Choose a directory and inspect the dialog after one second and again after the promise resolves or rejects. For desktop sizes open the demo dialog at phone width, then resize before choosing the directory.

## Observations

| Impact | Where | Reproduction |
| --- | --- | --- |
| Task cards cannot be read | 844 × 390, Projects → Tasks | At normal text the first two lanes had 4 px each for 154 and 266 px of content. At double text each had 8 px and the board clipped its frame. |
| Copy controls extend beyond the card | 390 × 844, Machines → Permissions | The Flow instructions set the grid's minimum width. The document exceeded the viewport by 10 px in Turkish and 13 px in English, rising to 408 and 415 px with double text. |
| Details controls outside the window | 1440 × 900, double text | A 528 px inspector occupied a 320 px column. Hide, Clipboard and Usage lay beyond the right edge. Programmatic scrolling exposed them by shifting the whole shell. |
| Disk warning extends beyond the page | 390 × 844, Machines, double text | A critical disk value kept on one line added 148 px in Turkish and 47 px in English. |
| Map labels cut vertically | All five sizes, double text | In a Turkish pass the label contents exceeded their boxes at all five sizes. At 844 × 390 this affected 10 of 10 labels, compared with zero of six at normal text. The legend could be scrolled into view in all ten checks. |

The address pass recorded 604 observations per data condition (long names, long names with double text, empty), 1,812 in all. Only the two machine pages above widened the document. The inspector illustrates why checking document width alone misses failures. A separate local hub with fake agents and a 60-character machine name reached 184 of 184 entries in Chromium. That pass covered the job output, card actions, image inputs and other live controls absent from the demo. It used the reachability script’s English labels. The full size and language matrix covered the demo addresses, not every live-only action.

With empty data, Home offered to connect a machine, project addresses explained that there were no projects and a missing agent offered a return to the list. The map said no machine was connected. The demo has independent usage samples, so this pass cannot establish the behaviour of an empty usage history. In Start, all 40 delayed reads showed a loading message. The 20 rejections showed the failure and suggested retrying. The 20 successes populated the list. These results cover the kind list only.

## Phone changes

The project controls can scroll away when the phone is short. Columns still scroll their own cards. In the demo check the first lane at 844 × 390 measured 117 px at normal text and 181 px at double text. Adding 2,000 px of content left its height unchanged. Machine names, permission actions, disk paths and values wrap when they run out of room. WebKit also needed the English takeover action to wrap at double text.

Run `node scripts/e2e-window-fit.mjs` with the browser setup used for the phone frame check. Repeat with `E2E_ENGINE=webkit`. Set `AGORA_SCREENSHOTS` to a directory to save each view. These checks exercise existing controls. The reachability list keeps their existing entries.

## Details, map and notices

In the small demo at 1440 × 900 the text of all 13 visible map labels ran outside its box at double text. With label dimensions scaled before placement, seven labels fit. Extra names count toward their group, and the symbols remain. The details panel now fits the available width. The test checks the Close control and six subject tabs against both panel and viewport edges.

The separate English live pass also found a machine notice on the list and Updates pages. The confinement warning included a 60-character name. It widened the 390 px page by 379 px. The demo needs `?demo-agent-namespaces` to show the same warning. Its title now wraps.

For a stale machine address, opening the laptop's Permissions after clearing the list showed the machine list, 0 of 0 online and Add a machine. The page gave no explanation for the missing target. The phone now explains that the machine is no longer listed and links to All machines once connected. Offline entries keep their details. During reconnect the page waits before reporting an absence. The regression checks cover the missing link and the return to Machines in both languages and themes.

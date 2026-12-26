# One machine loses its connection (t-13925)

On macOS I ran one loopback hub, two local services and three fake chat agents. Alpha had one agent and Beta had two.
Both checkouts used one project ID. The programs were built from 488ff6992 with the version set to 0.3.97.
The browser used the same sources plus the update dialog fix F519197. The 0.3.97 release commit 30ca81ddc made
no further changes under crates, apps/web or docs/manual.

I closed both sides of a loopback TCP relay on Beta's connection, refused new connections for 107 seconds,
then let the same service reconnect. I repeated the cut four times. Alpha and the browser stayed connected to the hub.
The service PID on Beta and all three fake agent PIDs stayed the same. No process restart or real network outage was involved.

## Where the English and Turkish pages needed changes

| Finding | How to see it on the release | What the pages now say |
| --- | --- | --- |
| F519198, team | Both introductions imply the project board keeps working without a connection. With Beta offline, ask its agent for `task_list`. It returns `board.unavailable` while Alpha can still read and move a task. | Local work continues. Read the shared board again after reconnection (ADR-0039). |
| F519199, team | In Team chat open **To** or **Alıcı**. The offline developer option shows **Developer: Offline** or **Geliştirici: Çevrimdışı** directly. It has no dashed role chip to hover over. | The menu spells out the status. The machine page gives the last known time and count. |
| F519200, mesh | The directions put **Projects** and **Projeler** on the right. In both languages the navigation button started at x = 3.5 in a 1440 px window. | Use the navigation bar. |
| F519201, team | Send two filtered broadcasts to Beta within a minute. The second returns `rate.limited` even with `--keep 5m`. Neither page gave the limit. | One a minute, six an hour across the owner's windows and CLI (ADR-0192). Only the minute limit was exercised. |

## What happened to each action

| Check | While disconnected | On return |
| --- | --- | --- |
| Team status | `agora team show` changed the developer from `bound` to `offline`. Machines showed **last seen 24 seconds ago** and **2 agents were running**. Later the Turkish page showed **son görülme: 1 dakika önce** and **2 ajan çalışıyordu**. | The same developer returned to `bound`. |
| Prompt | **Send** and **Gönder** were disabled. Enter left a draft in the box. A prompt sent locally on Beta still got an answer. | The local turn appeared once. The retained draft waited for Send and got one reply. |
| Approval | The second agent asked before the cut. Allow warned that the answer might have arrived. Its local state was still `blocked`. | The pending card remained. One explicit retry with **İzin ver** produced one approval and the agent became idle. |
| Direct Team chat | The sender saw a warning in both languages to check before trying again. | No offline attempt appeared in the recipient inbox. A fresh online control reached one agent once. |
| Project room | The window counted one recipient. Alpha got one copy. | Neither Beta inbox received the room post later. |
| Board | Moved t-1 from Backlog to To do on the shared board. Beta's agents were absent from the assignment choices. | Beta read one open t-1 with `stage: todo`. The Turkish board showed one card under **Sıradaki**. |
| Direct Mesh | Two sends each way returned IDs. Each sender received two `delivery_failed` notices with `node.offline` and distinct matching `reply_to` values. A local message between Beta's agents succeeded. | No failed message was retried. Two fresh direct sends arrived once each in order. |
| Owner broadcasts | With `--machine beta --keep 5m`, each accepted send reported zero immediate agents and one waiting machine. Retried the rate-limited second broadcast after the minute passed. | Both Beta inboxes showed 01 then 02, once each, before the online controls. Both cursors returned empty after the next reconnect. |

The observations establish order within these inboxes in this run. They do not establish an ordering across channels.
One draft was empty after changing the language and reloading during the first outage. Later drafts survived navigation,
reload and reconnect. The test did not establish the cause of the first observation. Keep a separate copy before reloading.

Added on 2026-12-26: a likely cause. The language is changed in Settings, which takes the chat off the screen, and in 0.3.97 only the
chat on the screen kept its words over a reload. A reload made in Settings loses them in 0.3.97 and keeps them since 0.3.98 (t-13750),
run in a test of the message box. Whether that reload was made in Settings was not written down.
One narrow way stays, by reading: a message box drawn while the window does not know the agent's folder loses its words when it is left.

With different checkout names the project room and the posted row used different names for one project (F519161).

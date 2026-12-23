# When an agent needs the person (t-13718)

2026-12-23, agent-169 (WHITE). The question: when an agent needs the person, do they learn it once, in time and in the right place?
The table below is every event that may call the person, against where the person is. **Read** means the code was read and not run;
**run** means a test or a run in this round showed it. No real phone and no real desktop app were used; the desktop app is read only.

## What tells the person what

| Event | Window in front | Window in the background | A second window of the same browser | Phone page | Desktop app (read) | No window open |
|---|---|---|---|---|---|---|
| A request waiting (approval, a start or skip to allow) | card after 600 ms of quiet, banner, title count and waited time, app badge; a sound only with "also while in front" (read) | browser notification if turned on, generic or with names; sound if on; title and badge (run) | one computer tells once (F519083, run) | title and badge; no card, no banner; background notification as in a browser (read) | the app's own notification, always with the agent's name (its hint says so); its own on/off (read) | nothing: the hub's other channels only (read) |
| An agent waiting in its terminal | as above, without the card (read) | as above (run) | as above (read) | as above (read) | as above (read) | nothing (read) |
| The same request still unanswered | reminder at 10, 30, 70 and 150 minutes by default (5, 10, 15, 30 or off): sound if on (run) | reminder notification, same tag, replaces the last (run) | one window reminds (F519083, run) | as a browser (read) | reminders go to the app's notification (read) | nothing (read) |
| An agent finished | sound if on; a "New" mark until seen (read) | sound if on; no browser notification (read) | one window sounds (F519083, run) | mark (read) | the app's notification if "finished" is on (read) | nothing (read) |
| An agent failed, or was stopped or interrupted | nothing: no sound, no mark, no notification (read); see "Decisions asked for" | nothing (read) | nothing (read) | nothing (read) | nothing (read) | nothing (read) |
| A machine asks to join | its card (read) | notification with generic words; no sound (read) | each window (read) | title (read) | not sent to the app (read) | nothing (read) |
| A limit (quota) reached, a machine offline, a message to the person, a task in review, a flow waiting | shown where it lives (Quota, Machines, Team chat, the board, Flows); none calls the person (read) | nothing (read) | nothing (read) | nothing (read) | nothing (read) | the hub's notifier knows offline machines; budget and task triggers are dropped before delivery (read) |

What the settings promise, and do:

- **Background notifications**: Off / Without names / With names, asked for only when chosen; a browser that refuses leaves it Off and says
  why (read). Inside the desktop app: on or off only (read).
- **Sounds and "Tell me when"**: needs you, finished; off by default; per agent "Mute this agent's sounds", which holds sounds only (read).
- **Remind me about waiting requests**: every 5, 10, 15 or 30 minutes, then twice as long each time, four times at most (run).
- **Not in the settings at all**: quiet hours and a mute per project. The settings do not promise them.

## Faults

| | What happened | Now |
|---|---|---|
| F519080 | With the computer's clock set back a day while a request waited, its next reminder came a day late. F517952 had fixed the notification, the sound and the card for a clock set back, not the reminders. | The waiting requests' starts move back with the clock, by as much as it moved beyond the time that passed (a steady clock tells that), so each keeps its real waiting time; a request that comes later is new. Tested: `useReminders.test.tsx`, `attentionClock.test.tsx`, `attention.test.ts`. |
| F519081 | A browser notification stayed after the request was answered on the phone or in another window, until it was clicked. | It is taken away once nothing waits; it stays while something still waits. Tested: `attentionLayer.test.tsx`. |
| F519082 | A window opened or reloaded in the background while a request had waited 15 minutes sent two notifications at once, a reminder and then the plain one over it (run in the layer: both at the first moment). | A request the window sees for the first time counts the reminders whose time has passed as given; the next one comes at its own time. The same holds for a link that comes back. Tested: `useReminders.test.tsx`. |
| F519083 | Each window decided alone: with one window in front and another in the background, the one in the background notified and sounded while the person looked at the first; two in the background both sounded (run: red tests in the layer and in the sounds). | One computer tells once, with the browser's Web Locks: while a window of the same hub and person is in front, the others in the background say nothing; of several in the background one does, and the next takes over when it closes. A window takes part only while its link is live and it is not in safe mode; a request it was not to tell stays untold there and is looked at again once no window is in front (gone to the background, closed or crashed) or the telling passes to it. No locks, or no answer within a second: every window tells, as before. Tested: `tellOnce.test.ts`, `AttentionLayer.test.tsx`, `agentAlerts.test.tsx`. |
| F519084 | The background notifications' choice, the attention mode and the reminders, and the desktop app's notifications, were kept in each window's memory: turned on in one window, they stayed off in another until it was reloaded. The sounds already followed (#1232). | They follow the browser's storage event in every window. Tested: `prefsElsewhere.test.ts`. |

## Left as it is, and why

- **A clock set forward** counts as time that passed: one reminder for the slots it skipped, then the next on time; a day ahead uses all
  four. A browser cannot tell it from a sleep (the steady clock stops while a Mac sleeps), and a reminder too many is better than every
  reminder held back after a real sleep (the project leader's decision).
- **Two browsers on one computer** (say Chrome and Firefox) cannot be joined by the browser's own means; each tells.

## Decisions asked for (the maintainer's list)

- The desktop app offers no "Without names": its notifications name the agent on a lock screen whenever they are on.
- Should "Mute this agent's sounds" also hold that agent's notifications in the app? Its words would change with it.
- A failed agent tells nothing. Proposal: one that ends with an error, not on the person's request, tells like "finished" (sound, the app's
  notification, a red mark until seen), with a third box "failed" under "Tell me when", on where "finished" is on; a stop the person asked
  for, or a machine going away, tells nothing.
- Before → now, for the list: a notification left on screen after the request was answered elsewhere → taken away (F519081); two
  notifications at once after a reload → one (F519082); two sounds from two windows → one (F519083).

## Not done yet in this round

- The walk on a hub with two nodes, fake agents and a recorded Notification in a headless browser.
- Hub away and back, 30 requests at once, a computer that slept, permission refused, Turkish.

# A phone in daily use (t-13424)

2026-12-22, agent-36 (Mac). The question: a person has only a phone with them, on a train, for a day. What do they want to do, and where
does the window let them down? A scratch hub and node with stand-in agents, at 390 × 844 with touch, in Chromium and in Playwright's
WebKit. **No real phone was used**: a real one's keyboard, its text selection, its way of dropping pages and its battery are not covered.

"Tested" names the check in the tree that covers the row. "Looked at" means it was run by hand in this round and is right, with no test
of its own from it.

| What the person wants | Before | Now |
|---|---|---|
| Send a message while the link breaks | **told it failed; sent again, the agent got it twice** (F518530) | tested: `e2e-phone-link.mjs` |
| Find the words again after the phone dropped the page | **gone** (F518531) | tested: `reloadDrafts` tests, `e2e-phone-link.mjs` |
| Close Files with Back | **left the page** (F518532) | tested: `phoneBack.test.tsx` |
| Allow something while the link breaks | **said it failed, though it may have arrived** (F518533) | tested: unit tests; the answer itself is checked by the node as before |
| Close whatever is open with Back | **14 of 17 dialogs, sheets and menus left the page** (F518534) | tested: `backCloses`, `agentSheet` and `phoneBack` tests; all 17 looked at |
| See whether an agent still works when its laptop sleeps | **lists said "Idle · 25 sec"** (F518535) | tested: `e2e-machine-away.mjs`, `machineAway.test.tsx` |
| Read what needs them, answer it, open an agent, use the key bar | right | tested: `e2e-phone.mjs`, `e2e-phone-frame.mjs` |
| See what changed, open files | right | tested: `e2e-phone-changes.mjs` |
| Turn the phone while writing | right, the words stay | looked at |
| Write with the keyboard open (430 and 330 px left) in the chat, the terminal and Start an agent | right, the box and its button stay in view | looked at; the keyboard was a shorter window |
| Type into a terminal whose link went silent | right: "Not connected. What you type is not sent" | looked at |
| Open a notification's link while signed out | right, the agent after sign-in | looked at |
| Use it in Turkish at 390, 360 and 320 px | right, nothing runs over | looked at, Chromium only |

F518530 to F518535 are in 731a65f85, 7ae58f195, 2f2331ce5, 2f99b4ccb and 4f2e4526e, all after 0.3.93.

## What is left

- Built since: a draft of a chat the person already left (t-13750), images waiting to be sent (t-13424), and the words of a task outlive
  a dropped page.
- At the time a silent link left a text send unexplained for about 10 seconds. The composer now explains the wait after 1.5 seconds (t-15404, `e2e-phone-link.mjs`). A real phone check remains open.
- `e2e-phone-link.mjs` runs by hand until it has its step in CI.
- Everything here on a real iPhone and a real Android phone.

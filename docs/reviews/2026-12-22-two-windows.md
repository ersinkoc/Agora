# Two windows open at once (t-13484)

2026-12-22, agent-36 (Mac). A person leaves Agora open on the computer and uses the phone. Do the two windows ever tell different stories?
A scratch hub and node with stand-in agents, a computer's window (1280 × 860) and a phone's (390 × 844, touch), both signed in as one
person and both trusted. **No real phone was used.** Rows were walked in Chromium; "both" means in Playwright's WebKit too.

| Done in one window | What the other shows | |
|---|---|---|
| A request answered | the buttons are gone after about 45 ms, the conversation says "Permission given" (both) | right |
| The same request answered in both at once | the second: **"The request was not valid (field: approval_id)"**, on every page after it (both) | F518660 |
| A request answered while the phone has it unfolded | it folds away, the page stays (both) | right |
| A request open | the count on Home, the bar and the tab's title go up and down in both (both) | right |
| A draft in each window, sent together | each keeps its own words; both messages arrive, in one order in both. The agent took them as one turn | right |
| The phone opens a terminal the computer shows | the terminal is 38 × 44 in both while the phone has it, 49 × 158 again 2.5 s after it leaves | as decided (ADR-0072) |
| An agent stopped while the phone writes to it | the phone says Finished at once; the box is gone, and the words typed there with it | right, but the words are lost |
| An agent stopped while the phone has its Files open | nothing changes until Files is closed | right |
| An agent renamed | the other window, left open, had the old name 15 s later; it asks when it comes back into view or its link returns | as built |
| An agent finished and was looked at | the phone keeps its own "New" mark | as built; shared since t-13484 |
| A closed agent cleared from the list | it stays in the other window's list | as built; shared since t-13484 |
| The phone's device removed | its answers are refused, but **it stays signed in and its message reached the agent; the question before removing did not say so** (both) | F518661 |
| The removed phone answers a request | **"does not trust this device yet", with the command to trust it** | F518662 |
| The phone signed out | its sign-in page after 1.4 s, the same place after signing in again; its unsent words are gone (both) | right |
| Two tabs of one browser, each with a draft, both loaded again | each has its own words (both) | right |

| "Allow always" given on the computer (Chromium) | the phone's buttons go at once, both say "Permission given; the agent remembers it" | right |
| The owner and a member answer one request together (Chromium) | the later one is told that it was already answered and how | right, with F518660 |
| A project taken off the list | **the phone kept opening on it, also after a reload, though it had the mark** (both) | F518664 |
| A project taken off the list while its agent asks (Chromium) | the request stays on Home in both, the phone answers it, the agent stands under Other agents | right |

## Fixed

- **F518660.** The second one is told that the request was already answered, and whether it was allowed or denied. The words stay where
  they were said. They do not name another window: a second tap after this window's own answer whose confirmation was lost gets the same
  refusal.
- **F518661.** The question says that the device stays signed in, and where to sign it out.
- **F518663.** An Allow on a phone that had just been removed did nothing now and then: no answer, no word. It was refused, and the
  explanation was taken away at once, since the window's list of trusted devices, 68 ms behind in the run that was logged, still named the
  phone. The explanation now stays until the trust is really back. Seen in WebKit in 4 of 26 runs of the window before; after it 8 of 8
  were right with one tap, and a unit test has the order of events.
- **F518664.** The phone's Projects place did not read the person's list. It opens on a project that is still listed, keeps the others
  under Removed in its choice, and offers Put back on one that is open. The mark reaches a window when it is looked at again.

`scripts/e2e-two-windows.mjs`, both engines, red against the window before. By hand until it has its step in CI.

## Right as it was, over an hour

- A phone-sized Chromium window was stopped for 62 minutes (every process of it, seen stopped; the page counted a gap of 3,722 s) while a
  message was answered and a request came. Half a second after it ran again the conversation and the request were there. The words left in
  its box before the sleep were still there, its Allow reached the desk's window in 46 ms, and it had no page errors.

## Waits for the maintainer

- **F518662.** A removed browser says that it was removed and leads to a new key. It takes the trust command and "Ask another device" off
  that card.

## Decisions

- Should "New" marks and cleared agents be the person's, on all devices, instead of each window's? Yes (2026-12-25); built in t-13484.
- Should removing a device end its sign-ins too? The hub does not know which sign-in belongs to which device today. [ADR-0203](../adr/0203-removing-a-device-signs-it-out.md)
  proposes how.

## Not tried

- A machine renamed or gone (gone: `e2e-machine-away.mjs`, one window).
- Two people beyond the one request above. (One person's rights were changed while they worked, in Chromium: given a project, made a viewer, the
  project taken, removed. Their window followed within 3 to 4 s each time and said why.)
- A real phone asleep. The hour below is a stand-in: a phone-sized browser on the Mac whose processes were stopped.
- Theme and language across two windows, scrolling in one of two chats, Lock in one of two tabs (the try did not press it).

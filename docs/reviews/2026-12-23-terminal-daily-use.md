# A terminal in the window, used every day

23 December 2026 · t-13780 · Windows 11 (WHITE), Chromium 1260 and WebKit 27.2

What a person does with an agent's terminal in the window on an ordinary day, tried case by case. Two walks:

- **A**: the real terminal view (`TerminalView`, xterm) on a page of its own, fed by a source in memory. There is no hub, node or
  agent, and every key, paste and pointer move is synthetic inside a headless browser. Run in both engines.
- **B and C**: a scratch hub and node through `scripts/browser-harness.mjs` (own homes and ports, `agora-fake-agent`'s manifests,
  no real agent or account). The hub and node are the 0.3.96 binary, and the window is this tree's web. Chromium only.

## Walk A: the terminal itself

All of these were right in both engines.

| Case | What was seen |
| --- | --- |
| Typing while 60 lines of output flood in | Every key went out once, in order. |
| Turkish letters (ğüşİıöç ĞÜŞÖÇ), an emoji, a wide character | Each went out once; the cursor and width were right. |
| AltGr on Windows (Ctrl+Alt with the printed key: @ € \ { \|) | The printed character went out, not a Ctrl or Alt sequence. |
| An input method (IME) composition (Chromium only: WebKit has no way to drive one here) | Nothing went out while composing; the committed word went out once. |
| A 200 kB single-line paste | No question was asked; one send of 200,000 bytes. |
| A bracketed paste with the end marker, BEL and colour codes inside | The escape characters and BEL were dropped, and the paste stayed whole. |
| Copy over a line the screen wrapped | No line break where the screen wrapped. |
| A selection while output runs | It stays drawn. |
| Find a word 120 rows back; then a word that is not there; then Esc | It was found. "No match" was said, and Esc gave the keyboard back. |
| Scrolled up while output runs | The view stays put; "Jump to latest" shows and goes to the end. |
| The alternate screen in and out | Scrollback is kept (find still finds the early word). |
| 390 px wide | No overflow of the page; 43 columns. |

## Walk B: with a hub and a node

| Case | What was seen |
| --- | --- |
| Two windows of different size (1280 and 390 px) on one terminal | Both had 49 columns while the small one was open, and 173 once it closed: the smallest window decides, as [ADR-0072](../adr/0072-a-shared-terminal-takes-the-smallest-windows-size.md) says. |
| The link to the hub lost while typing | "Not connected. What you type is not sent." The keys did not arrive, as it said. |
| The machine's node stopped while typing | "What you typed last may not have reached this machine. Look at the screen before you type it again." |
| The agent ends | Its terminal stays readable with all its output, and the header says Finished. |
| Started again | A new agent, on its own page. |
| **The page reloaded after the agent ended** | **Wrong (F519130):** the ended Shell opened as an empty conversation, "Nothing said yet. Tell it what to do below.", above "This agent has ended, so it cannot take a request." Its output was not shown. |

### F519130 and its fix

The hub's snapshot lists only open terminals, so after a reload the window no longer knew that an ended agent had one, and took it for
a chat. The fix decides in one place (`net/agentSurface.ts`) what an agent is:

- a terminal it has seen on this page;
- a chat, if it runs, has a chat session, or its kind runs as a chat or an adapter;
- a terminal, if its kind runs in a terminal or is Shell;
- otherwise **unknown**.

An ended terminal agent then shows its terminal history, read only, with "This agent has ended. Only the lines its machine still kept
are shown; earlier output may be missing." An ended agent the window cannot tell first asks for its conversation and shows it, read
only, when the machine kept one, and otherwise the terminal history. That choice is made once for the page: a list of kinds that
arrives later does not swap what is shown. With its machine away the page says "Shown when <machine> is back." and asks nothing.

The machine refuses a terminal it no longer has (`agent.not_found`). The window now hands that code on, so the history says at once:
"This agent's output is no longer available on its machine." Today's node keeps no output of an ended terminal, so after a reload
this is what an ended terminal agent shows. Keeping that output for a while is written up for the maintainer, and with it the
history would show without a change in the window.

## Walk C: the fix through the whole window

Two ended agents: a "Fake chat agent" (an adapter kind) that was told one thing, and an agent of a terminal kind the window cannot
tell without its machine (not Shell). The window was reloaded on each page, the node was stopped so that the window had no list of
kinds for it, and then the node was started again.

| Case | Full size (1280 px) | Phone (390 px) |
| --- | --- | --- |
| The ended chat agent, its machine there | Its conversation, read only, with "This agent has ended, so it cannot take a request." | Its summary: "Its terminal is gone; this is what it left", with Start again. |
| The other agent, its machine away and no kinds | Its terminal history with "Shown when <machine> is back."; nothing asked. | Its summary, as for every ended agent on a phone. |
| The same once the machine is back | "This agent's output is no longer available on its machine.", no invitation to write. The list of kinds arriving later did not change the page. | Its summary. |

Not this change, and wrong: an ended chat agent whose machine is away, or whose node restarted, opens as "Nothing said yet. Tell it
what to do below." above "This agent has ended, so it cannot take a request." Its conversation is not shown, and the window invites
a request it then refuses. Fixed in t-13964: the chat never invites an ended agent, says when its machine is back,
and reads its conversation from its machine's file once the machine answers with nothing.

## Walk D: an interrupted agent on the phone (t-14000)

Until t-14000 the phone had no Resume, Start again or Stop it for an agent its machine's restart interrupted, so a person with only
the phone could not bring it back. The phone now has the wide window's buttons, through the same code. This walk checks them at
390 px with a scratch hub and node and four "Fake chat agent"s. One was stopped; for the other three the node was stopped, the fake
agents it ran were ended, and the node was started again, so they came back interrupted. Repeat it when the ended page changes.

| Case | What was seen |
| --- | --- |
| An ended agent that can be resumed, dark and light | Start again and Resume, each once, every button 44 px high. |
| Its machine away, Resume pressed | "That machine is offline. Try again when it is connected." |
| An interrupted agent after the restart | "It was running when its machine stopped. …", with Resume and Start again, 44 px. |
| Resume pressed | The page becomes the running agent by itself (the same agent), its conversation above "The conversation goes on here; what is above is from before it was resumed." |
| Start again pressed | The same agent runs a new session; the page shows it at once ("Started again as a new session. The earlier conversation is kept on the machine."). Nothing to follow: the agent keeps its id. |
| The window's own hub away, Resume pressed | The same words as with the machine away: it never ends in silence, though it names the machine, not the hub. |

## Not tried

- Dead keys on a real keyboard layout: a headless browser has no layout, and synthetic events would only prove themselves.
- The input method's candidate window, and an input method in WebKit.
- An image pasted into a terminal.
- A font size or theme change while output runs.
- The machine coming back after its node restarted, for a terminal that still runs.
- The typing grant asked, given and ended while typing: its walk runs on Linux and macOS only.

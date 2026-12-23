# One agent's chat in daily use (t-13750)

2026-12-23, agent-169 (WHITE). The question: what the person writes in an agent's chat always arrives, once, and the answer stays
readable. A private hub and node with `agora-fake-agent --acp` (it answers with what it is sent; `slow` holds a turn), headless Chromium
at 1440 × 900 and 390 × 844. **No real agent and no real phone were used.** What was known before this round (docs/ux/agent-chat.md,
follow-ups.md, the reviews of 2026-12-22) is not walked again; its tests are named.

"Walked" means run by hand in this round and right, with no test of its own from it. "Tested" names the check that covers it.

| What the person does | Before | Now |
|---|---|---|
| Writes a long text (a log, over 64 KB) while the agent works | **refused with "It did not go through. Try again."; trying again failed the same way** (F519100) | the box says it is too long to wait for the turn to end and what helps; the text stays. Tested: `richChat.test.tsx` |
| Writes while the agent works: the message waits, "1 queued", sent when the turn ends | right | walked; tested: `e2e-chat-rich.mjs` |
| Reloads with a message waiting behind the turn | right: "1 queued" is there again, and it is sent once | walked |
| Reloads with a draft; goes to another agent and back while typing | right | walked; tested: `reloadDrafts` tests, `e2e-chat-draft-width.mjs` |
| Reloads with a draft in another agent's chat | **lost** (follow-ups.md, "a draft of a chat already left"; F519101) | it comes back: the last ten chats left, each kept whole up to 100,000 characters, this tab only, gone with the session. Tested: `leftDraftReload.test.tsx` |
| Sends, and the link is lost before the answer | right: once (F518530) | tested: `e2e-phone-link.mjs` |
| Pastes 200 KB of text while the agent is idle | right: in the box in 28 ms, shown 120 ms after Send, once | walked |
| Pastes two images, a text file and a 9 MB file that is no image | the two images are added; **one line gave the first reason only and named no file** (F519102) | the line says how many were left out and which (three names at most), then each reason once. Tested: `composerImages.test.tsx` |
| Presses Enter while an input method composes (Japanese) | right: nothing is sent, the text stays | walked; tested: `composer.ts` tests |
| Reads further up while a long answer (code, a table, links) comes | right: the place holds; "Jump to latest, 2 new" | walked; tested: `e2e-chat-follow-resize.mjs` |
| Sends a long answer of their own while scrolled up | right: the chat goes to the end, as a sent message does | walked |
| Copies an answer | right: the whole answer as written (Windows gives CRLF line ends) | walked; tested: `chatTouch.test.tsx` |
| Writes in an ended agent's chat | as decided (agent-chat.md F6, M4): one line, a draft stays readable | walked |
| Uses it at 390 px, in English and Turkish | right: nothing runs over (0 px), the box 20 px from each side | walked, Chromium only |

F519100 to F519102 are in the commits that land with this file.

## Not features yet (the maintainer's list)

- **Take back or change one waiting message.** Today only "Drop the queue" (all of them, and it stops the turn).
- **Find in the chat itself.** Only History has a search; the live chat has none.
- **Steer** (a message that goes into the running turn) does not exist; a message waits for the turn to end.


## Not walked

- A real image over 8 MB (the window makes it smaller; tested: `attachImage.test.ts`), a light theme screenshot, an agent started again
  from its closed summary (tested: `restartAgent.test.tsx`), a machine away (tested: `e2e-machine-away.mjs`).

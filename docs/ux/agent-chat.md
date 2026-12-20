# Proposal: the agent chat view, a polish pass (t-11614)

Status: **Proposed**, design first. Nothing here is built. The request (the maintainer, 2026-12-19): "our ACP client chat screen is bad,
the input area etc., when will it be polished?" Readers: the design reader (agent-272) and the leader (agent-224), then the maintainer for
the before → now list in section 5. It covers the chat of an ACP agent (`PromptBox.tsx`, `ChatEntry.tsx`) and the same view for a
terminal agent's Conversation (ADR-0168, ADR-0186), which draws through the same components. No feature goes; what moves is listed.

## 1. Today

Shots of today's main (d33e7810f) on a real hub and node with `agora-fake-agent --acp` only (its `rich`, `plan`, `ask`, `fail`, `slow`
and `hold` turns, and a Markdown answer it echoes), plus the gallery's two chat samples. Every shot exists in light and dark. They live on
blackview under `~/.cache/agt-279/shots-11614/` (`today/`: the agent's full page at 1440 × 900 and 390 × 844; `today2/`: a pane in
Agents at 1440 and short, 1280 with a request, the "/" menu at 390, an ended agent, the gallery). What they show:

| # | Where | What is wrong |
|---|---|---|
| F1 | Composer, 390 | At rest the composer is about 230 px of 844: two empty text rows, the expand button on a row of its own, and four setting chips on two rows. With the header the conversation keeps under half the screen. |
| F2 | Composer, every width | The box starts at two rows and an empty line under the placeholder; Send sits on the chip row, apart from the text. |
| F3 | Composer, a pane (1440, Agents) | "Enter sends, Shift+Enter starts a new line." wraps to its own line under the chips (the hint is hidden by the viewport width, `md:`, not by the pane's). |
| F4 | Composer | "Sent." stays in green until the next send, long after the message is in the conversation. |
| F5 | Full page, 1280 and 1440 | The "1 thing needs you · Review" banner (AttentionLayer) sits over the composer's Send button. |
| F6 | Ended agent | An empty, disabled text box, its placeholder and a disabled Send stay; only a small line at the end says the agent has ended. |
| F7 | Header, a pane | Three bars stack before the first entry: the pane head, its meta row (branch, model, time, usage) and the chat's own bar (state, usage, History), about 130 px. The usage button is in two of them. On the phone the chat bar repeats the top bar's usage button too. |
| F8 | Your messages | The time sits inside the bubble under the text, so a one-word prompt is a two-line bubble. |
| F9 | Steps | A group's summary is in the past tense while its call still runs: "1 step · Ran a command" next to a spinner. |
| F10 | Plan | The node keeps one plan entry per conversation and updates it in place (ADR-0090, `upsert_plan`), so turn 2's plan rewrites the card that sits in turn 1, far up, and turn 2 shows none. That is the design, but nothing near the composer says where the work stands. |
| F11 | Working | "Working…" says nothing of what: the current step's words are known (`currentStep`) but not shown there. |
| F12 | Empty | "Nothing said yet. Tell it what to do below." is one small line in the top corner of an empty page; the agent's own commands, which the "/" menu has, are not offered. |
| F13 | Replies on a touch screen | Each reply's Copy is drawn on a row of its own under it (#1073), one extra row per reply on a phone. |
| F14 | A request | While the person looks at this agent's chat with the request pinned above the composer, the floating "Needs you" card still opens over the whole page. (AttentionLayer; a question, section 7.) |

What works and stays: the turn layout (avatar, name, model, time; replies as text, not bubbles), Markdown with tables and code blocks
with Copy, the folded thought, a call that changes in place, the plan's checklist, diffs paired with their edit, the queue strip with
"Drop the queue" and its question, the pinned request, the "/" menu, the follow-the-tail rules and "Jump to latest", History and the
earlier conversation, the plugin's prepared text and its guard, the desktop drop note.

## 2. What is on screen today, and where it goes

| Today | Where it is | In the proposal |
|---|---|---|
| Text box (`form textarea`, `aria-label` "What should it do?") | composer | Same element. Starts at 1 row (44 px with padding), grows to 8, then scrolls; Expand still gives 12 rows. |
| Expand (`prompt-expand`), length count when expanded | composer, row 2 | Same place, row 2 start. |
| Session controls: Model, Mode, Effort, More settings (`SessionBar part="controls"`) | composer, row 2 | Same chips where the composer is at least 560 px wide. Narrower (a phone, a narrow pane): one chip with the current values ("Fake 1 · Default · Medium"), opening a menu that holds the same menus. Section 5, M1. |
| "Don't ask" tag (`NoAskBadge`), "asks less" chip (`AsksLessChip`) | composer, row 2 | Same place; narrower, inside the one chip's menu and as a dot on the chip. M1. |
| Image button (t-11708, agent-272, not built) | — | Reserved: row 2, right after Expand. Thumbnails above the text, inside the frame, as docs/ux/image-paste.md section 5 says. |
| Send / Stop turn (`[data-send]`, `[data-stop-turn]`, title "Ends this turn…") | composer, row 2 end | Same round button, same element and words; it moves into row 1 at the text's end when the composer is one row (F2), and is in row 2 when the text has grown. M2. |
| Hint "Enter sends, Shift+Enter…" (`data-prompt-hint`) | composer, row 2 | Shown when row 2 has room for it in one line (a container query on the composer, not the viewport). Otherwise it is Send's title and the text box's description (`aria-describedby`), so a screen reader still hears it. M3. |
| "Sent." / "Queued" / failure words | composer, row 2 | "Sent." and "Queued" fade after 4 s; failures stay until the next send, as today. |
| Machine away line, watching line, ended line | composer | Machine away: as today. Viewer and ended: the frame holds one line ("This agent has ended, so it cannot take a request." / "You are watching…") and the session chips as plain read-only words; the empty disabled box and the disabled Send go. M4. |
| Plugin's prepared text, its line and its question | composer | Unchanged. |
| "/" menu | above the composer | Unchanged; on a phone it keeps the composer's width and a max of 5 rows. |
| Queue strip: "1 queued", the prompt, "Sent when this turn ends", Drop the queue | above the composer | Unchanged. |
| Pinned requests (`[data-pinned-approvals]`) | above the composer | Unchanged. |
| Chat bar: state, usage (`AgentQuotaButton`), History | top of the chat | State and History stay. Usage stays where the surrounding frame has no usage button of its own (the full page); in a pane and on the phone the frame's own one is it. M5. |
| Your message: text, time, Copy, Waiting / Not sent | log, right | Time beside the bubble's foot on one line with Copy, outside the bubble; a one-line prompt is one line high. Waiting and Not sent as today. |
| Agent turn: avatar, name, model, time; replies, thought, steps, plan, diffs, notices, permission records | log | Unchanged, apart from F9's words (a running group says "Running a command"). |
| Files changed (`[data-files-changed]`, Review changes) | log end | Unchanged. |
| "Working…" (`role=status`) | log end | Says the current step when there is one: "Running a command · 12 s"; else "Working…". |
| Jump to latest / "N new" | over the log | Unchanged. |
| Empty conversation line | log top | Centered in the log: the agent's avatar, "Tell {name} what to do", and up to three of the agent's own commands as chips that put "/command " in the box (nothing is sent). |

New, added only: a **plan strip** (F10). While the latest plan has steps not done, one quiet line sits right above the composer:
"Plan · 1 of 2 · fix the bug". Pressing it scrolls the log to the plan's card (opening the turn it sits in). It goes when every step is
done or the agent's turn has been over for a minute. On the phone it is the same line, truncated.

## 3. Sizes and tokens

- Composer frame: `rounded-l`, `border-line`, `bg-surface-1`, `shadow-card`; padding 8 px (10 px today); focus: `border-accent`, as today.
- Row 1: the text, 1 row at rest (line height 1.5, 15 px), min 44 px including padding; Send (32 px, 44 px on a touch screen) at its end
  while the text is one row.
- Row 2: 32 px high, chips `ide-chip` h-7 as today. It stays on a phone too (Expand and the one settings chip), so nothing hides
  behind typing.
- Composer at rest: 1440 about 96 px (today 108); a pane about 96 px (today 128 with the wrapped hint); phone about 100 px (today 230).
- Bubble foot: `text-xs text-muted`, 4 px under the bubble, aligned to its end.
- Plan strip: 28 px, `text-xs`, `text-muted` with the step's words in `text-ink`, the plan icon; no colour fill, no border bar.
- Empty state: avatar 40 px, `text-sm`; command chips `ide-chip`.
- No new colours. Amber stays Needs you's alone.

## 4. Turkish, keyboards, readers

- Every new word in en and tr: `chat-steps-running-*` (one per action, present tense, plural forms), `chat-plan-strip`,
  `chat-empty-title`, `prompt-settings-summary`. Turkish runs about 30 % longer: the one-chip summary truncates with its full text as the
  title; the plan strip truncates the step.
- Keyboard: unchanged order (text, Expand, image, settings, Send). The one settings chip is a menu button (`aria-haspopup="menu"`),
  its menu holds the same menus, Escape returns focus to it. Enter/Shift+Enter and the input-method rule (`composer.ts`) do not change.
- axe in both themes on the composer, the empty state and the plan strip.

## 5. Before → now, for the maintainer

| | Before | Now | Still reachable? |
|---|---|---|---|
| M1 | Narrow composer (phone, pane under 560 px): Model, Mode, Effort and More settings as four chips on two rows | One chip "Model · Mode · Effort" opening a menu with the same four | Yes, one tap more |
| M2 | Send on the chip row | At the end of the text row while the text is one row; on the chip row once it grows | Yes, same button |
| M3 | Hint text always shown above md width (wrapped in a pane) | Shown when it fits in one line; else Send's title and the box's description | Yes, as a title and for screen readers |
| M4 | Ended agent / viewer: empty disabled box and disabled Send | One line and the settings as words | Nothing usable was there |
| M5 | Usage button in the chat bar and in the pane's meta row (and the phone's top bar) | Once per frame | Yes, the frame's one |

## 6. Slices, each pushed alone

1. **Composer** (F1–F6, M1–M4): `PromptBox.tsx`, a new `ComposerSettings` (the one chip), `app.css`, en/tr; the AttentionLayer banner
   keeps clear of the composer (F5). Agreed with agent-272 first, since t-11708 adds its image button and thumbnails to the same form.
2. **Header** (F7, M5): the chat bar takes `usage={false}` from frames that draw their own.
3. **Log** (F8, F9, F11, F13): `ChatEntry.tsx` bubble foot, running words, the working line, touch Copy in the reply's last row.
4. **Plan strip and empty state** (F10, F12): added only.

Each slice: tsc, vitest (the chat tests: `richChat`, `chatFocus`, `chatTouch`, `chatSteps`, `chatTranscript`, `chatHeaderOnce`,
`chatKeptOffline`, `terminalChatSwitch`, `conversationHistory`), the build and the window budget (about 757.6k of 776k on main now; the
four slices are estimated under 2 KB together), i18n-lint, docs, the Docker visual (the gallery's two chats and any baseline holding a
composer will move; each read crop by crop), e2e-reachable with new rows (the composer's settings chip, Send, Stop turn, the plan
strip, the empty state's command chip, at 1440 and on the phone), and the e2es that drive the composer: `e2e-chat-rich` (sending and
stopping a turn with the fake ACP agent), `e2e-chat-touch`, `e2e-chat-follow-resize`, `e2e-chat-history`, `e2e-terminal-chat`,
`e2e-offline-conversation`, `e2e-machine-away`, `e2e-plugin-prepare`, `e2e-phone-frame`, all with axe on. Shots at 1440 and 390 in both
themes go with each slice.

## 7. Questions

1. **F14:** should the "Needs you" card stay closed for a request already pinned in the chat the person has open in front of them? It
   is AttentionLayer's rule, not this view's; recommended yes, as a separate card.
2. **M1's width:** 560 px of composer (not of the window), so a narrow pane on a wide screen gets the one chip too. Recommended.
3. **Steps' kind strip** (the coloured line under "1 step"): keep as it is, or draw it as the status marks only? Recommended: keep;
   it is out of scope here.

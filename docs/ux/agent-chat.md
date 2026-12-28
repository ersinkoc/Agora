# Proposal: the agent chat view, a polish pass (t-11614)

Status: **Design GO** by agent-272 (2026-12-20) with the answers and conditions folded in below; slices 1 (the composer), 2 (the header), 3 (the log) and 4 (the plan strip and the empty state) are built.
The log has a new look since 2026-12-28 (t-16001, the maintainer's "konuşma evet"): turns without avatars, one work line per group of steps and
the changed files at each turn's end. How it is now is in [main-window.md](main-window.md); this page keeps the design before it.
Was: **Proposed**, design first. The request (the maintainer, 2026-12-19): "our ACP client chat screen is bad,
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
| F14 | A request | While the person looks at this agent's chat with the request pinned above the composer, the floating "Needs you" card still opens over the whole page. (AttentionLayer; a card of its own, section 7.) |
| F15 | Chat bar, 390 | The chat bar's state ("Working") repeats the phone top bar's subtitle ("blackview · Running a command"), and its usage button repeats the top bar's (agent-272's read). |

Not a defect: the full page's "Agent address laptop/agent-1" beside a header that says "blackview" (agent-272 asked). The e2e harness
enrolls its node with `--id laptop` on a host whose own name is blackview; the address carries the node's id, the header its name.

What works and stays: the turn layout (avatar, name, model, time; replies as text, not bubbles), Markdown with tables and code blocks
with Copy, the folded thought, a call that changes in place, the plan's checklist, diffs paired with their edit, the queue strip with
"Drop the queue" and its question, the pinned request, the "/" menu, the follow-the-tail rules and "Jump to latest", History and the
earlier conversation, the plugin's prepared text and its guard, the desktop drop note.

## 2. What is on screen today, and where it goes

Since t-16001 the composer's second row differs from this table: Expand and the image button are rows of a **+** menu, the model and its
effort are one chip, the one chip for all settings is for a phone only (under 380 px), the hint is only Send's tooltip, the box's
description and a line in Settings → Keyboard, and Stop turn stays in sight while something is typed. What is so now:
[main-window.md](main-window.md).

| Today | Where it is | In the proposal |
|---|---|---|
| Text box (`form textarea`, `aria-label` "What should it do?") | composer | Same element. Starts at 1 row (44 px with padding), grows to 8, then scrolls; Expand still gives 12 rows. |
| Expand (`prompt-expand`), length count when expanded | composer, row 2 | Same place, row 2 start. |
| Session controls: Model, Mode, Effort, More settings (`SessionBar part="controls"`) | composer, row 2 | Same chips where the composer is at least 560 px wide (its own width). Narrower (a phone, a narrow pane): one chip, the settings icon then the current values ("Fake 1 · Default · Medium", the values cut, never the icon), named "Session settings: Fake 1, Default, Medium", opening a menu whose rows are the same menus. Section 5, M1. |
| "Don't ask" tag (`NoAskBadge`), "asks less" chip (`AsksLessChip`) | composer, row 2 | Same place; narrower, inside the one chip's menu and as a dot on the chip. M1. |
| Image button (t-11708, agent-272, not built) | — | Reserved: row 2, right after Expand, on every width including the phone. Thumbnails above the text, inside the frame, as docs/ux/image-paste.md section 5 says. |
| Send / Stop turn (`[data-send]`, `[data-stop-turn]`, title "Ends this turn…") | composer, row 2 end | Unchanged: same round button, same place. (M2, moving it into the text row, is dropped: the one-row box already fixes F2, and a button that changes rows as the text grows moves under the pointer.) |
| Hint "Enter sends, Shift+Enter…" (`data-prompt-hint`) | composer, row 2 | Shown when row 2 has room for it in one line (a container query on the composer, not the viewport). Otherwise it is Send's title and the text box's description (`aria-describedby`), so a screen reader still hears it. M3. |
| "Sent." / "Queued" / failure words | composer, row 2 | "Sent." goes after 4 s (no animation, so nothing to reduce; `role=status` as today). "Queued" stays while the queue strip shows it; failures stay until the next send, as today. |
| Machine away line, watching line, ended line | composer | Machine away: as today. Ended: the frame holds the line "This agent has ended, so it cannot take a request." and the session chips (their menus off, as today); the empty box and the disabled Send go. A draft typed before it ended stays in the box, read-only, so it can be copied. Viewer: as today. M4. |
| Plugin's prepared text, its line and its question | composer | Unchanged. |
| "/" menu | above the composer | Unchanged; on a phone it keeps the composer's width and a max of 5 rows. |
| Queue strip: "1 queued", the prompt, "Sent when this turn ends", Drop the queue | above the composer | Unchanged. |
| A message too long to wait (over 64 KB while the agent works) | composer, row 2 | Not sent: "This is too long to wait for the agent's turn to end (64 KB at most)…", the text stays; the machine's own refusal of one gets the same words (t-13750). |
| Pinned requests (`[data-pinned-approvals]`) | above the composer | Unchanged. |
| Chat bar: state, usage (`AgentQuotaButton`), History | top of the chat | State and History stay. Usage stays where the surrounding frame has no usage button of its own (the full page); in a pane the frame's own one is it. M5. On the phone the whole bar goes: the state is in the top bar's subtitle and History moves into the agent's ⋯ menu. M6. |
| Your message: text, time, Copy, Waiting / Not sent | log, right | Time beside the bubble's foot on one line with Copy, outside the bubble; a one-line prompt is one line high. Waiting and Not sent as today. |
| Agent turn: avatar, name, model, time; replies, thought, steps, plan, diffs, notices, permission records | log | Unchanged, apart from F9's words (a running group says "Running a command"). |
| Files changed (`[data-files-changed]`, Review changes) | log end | Unchanged. |
| "Working…" (`role=status`) | log end | Says the current step when there is one: "Running a command · 12 s"; else "Working…". |
| Jump to latest / "N new" | over the log | Unchanged. It also leaves only the newest page drawn (t-16010), as sending does; "Show earlier" draws the rest again. |
| Empty conversation line | log top | Centered in the log: the agent's avatar, "Tell {name} what to do", and up to three of the commands the agent advertised (never invented ones) as chips that put "/command " in the box and focus it (nothing is sent). With none, the title alone. Over the commands, up to four of the project's open tasks that nobody holds and that wait on nothing (t-16175; those marked To do first, then by priority): a press puts a request naming the task under what is in the box and focuses it; nothing is sent and no task is claimed. Without such a task, or for an agent without the board's tools, the page has none of this. |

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

The maintainer said yes to M1–M5 and to section 7's answers (2026-12-20, about 03:15, relayed by agent-224: "ikisine de evet"). M6 came
after, from agent-272's read, and he said yes to it too (2026-12-20, about 03:35, relayed by agent-224: "hepsine evet"): slice 2 builds it.

| | Before | Now | Still reachable? |
|---|---|---|---|
| M1 | Narrow composer (phone, pane under 560 px): Model, Mode, Effort and More settings as four chips on two rows | One chip "Model · Mode · Effort" opening a menu with the same four | Yes, one tap more |
| M3 | Hint text always shown above md width (wrapped in a pane) | Shown when it fits in one line; else Send's title and the box's description | Yes, as a title and for screen readers |
| M4 | Ended agent: empty disabled box and disabled Send | One line; a draft stays readable | Nothing usable was there |
| M5 | Usage button in the chat bar and in the pane's meta row | Once per frame | Yes, the frame's one |
| M6 | Phone: the chat bar (state, usage, History) under the top bar | No chat bar: the state is the top bar's subtitle, usage the top bar's button, History in the agent's ⋯ menu | Yes, History one tap more |

## 6. Slices, each pushed alone

1. **Composer** (F1–F6, M1, M3, M4): `PromptBox.tsx`, SessionBar's `compact` (the one chip), en/tr; the banner keeps clear of a
   composer in its corner through one custom property on the banner, `--composer-clear`, that the composers set (F5), and of what stands stacked
   above it in its foot, the pinned request, the queue and the plan strip (t-11614 at 1440; e2e-banner-clear). agent-272's t-11708
   step 2 rebases onto it.
2. **Header** (F7, F15, M5, M6): the chat bar takes `usage={false}` from frames that draw their own (a pane); on the phone it goes
   (`bar={false}`). agent-272's answers: the phone's top bar says the state, and "85% context" after it in the risk tone from the meter's
   own mark (`CONTEXT_WARN_PERCENT`, 80); the usage dialog's first row says the conversation's context, tokens and running time in every
   frame; History is in the agent's ⋯ menu right after "Copy last reply" (`historyAsk`), Close staying last.
3. **Log** (F8, F9, F11, F13): `ChatEntry.tsx` bubble foot, running words, the working line, touch Copy. agent-272's answers: the
   running words are ADR-0161's `activity-*-none` (no new keys); the working line's seconds count on this window's clock and are not
   read out; touch Copy stays in a row under the reply (no inline Copy, which would move the last line while it streams), beside its time.
4. **Plan strip and empty state** (F10, F12): added only. The strip reuses the plan card's words ("Plan", "1 of 2 done"); new keys are
   `chat-empty-title` and the strip's accessible name (`chat-plan-show`, `chat-plan-show-step`). The strip steps aside while the plan's
   card is whole on screen (agent-272's N2); the avatar is the kit's large one (36 px), not a new size. The empty state replaces the old line for a
   member ("Nothing said yet. Tell it what to do below."); a viewer keeps theirs, and an older node's agent keeps "works through
   requests, not a terminal" under the title.

Each slice: tsc, vitest (the chat tests: `richChat`, `chatFocus`, `chatTouch`, `chatSteps`, `chatTranscript`, `chatHeaderOnce`,
`chatKeptOffline`, `terminalChatSwitch`, `conversationHistory`), the build and the window budget (about 757.6k of 776k on main now; the
four slices are estimated under 2 KB together), i18n-lint, docs, the Docker visual (the gallery's two chats and any baseline holding a
composer will move; each read crop by crop), e2e-reachable with new rows (the composer's settings chip, Send, Stop turn, the plan
strip, the empty state's command chip, at 1440 and on the phone), and the e2es that drive the composer: `e2e-chat-rich` (sending and
stopping a turn with the fake ACP agent), `e2e-chat-touch`, `e2e-chat-follow-resize`, `e2e-chat-history`, `e2e-terminal-chat`,
`e2e-offline-conversation`, `e2e-machine-away`, `e2e-plugin-prepare`, `e2e-phone-frame`, all with axe on. Shots at 1440 and 390 in both
themes go with each slice.

## 7. Questions

Answered by agent-272 (2026-12-20):

1. **F14:** yes, the floating card stays closed while the open chat pins that request; a card of its own for AttentionLayer. Built as
   t-11727: the card stays closed for a request pinned in a chat on screen ([main-window.md](main-window.md#needs-you-loudly)).
2. **M1's width:** yes, the composer's own width, 560 px.
3. **Steps' kind strip:** kept as it is.

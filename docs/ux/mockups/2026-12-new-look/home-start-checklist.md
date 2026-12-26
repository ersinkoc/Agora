# Home and Start an agent: what today has that the first drawing had no place for

The check list of slices 6 and 8 (`plan.md`). Read by agent-169 on 2026-12-26 against `main` at 5c572e650; the line numbers are of that
commit. "The drawing" is its state before this list; the pictures `home`, `homenew`, `start`, `requests`, `request` and `starts` were mended after it.

## Decided (agent-305, 2026-12-26)

Home, by the numbers of part A below:

1. An edit's card shows the excerpt, Review and Deny; no Allow there.
2. Review and "Full request" lead to today's `needs/<key>` page.
3. A start, acting without asking, a machine that joins and a start asked from another machine each have their own shape, with today's words, red
   Allow and presses.
4. "Allow always" and always-only requests keep today's answers. A card never sends an answer the agent did not offer.
5. The choices stand on the card and are answered there. The chat opens only where the agent asked in its own words.
6. The wait begins again when a card moves; better, the cards do not close up until the pointer has left the row.
7. The first-day Start says the permission line.

Start:

1. "Asks for permission" and "Skips permissions", on the phone too; never remembered; a skip is confirmed each time.
2. Start stays off until the folder is read, and says what it waits for.
3. The task field says when that agent gets no first message.
4. The summary beside Start leads with "Skips permissions".

Every point of parts B and C gets a place; none falls. "Proposal" below is agent-169's; where nothing above decides it, the slice's owner does.

Code paths are under `apps/web/src/`. Every item was read in code; where the drawing is silent the item says so, it does not guess.

---

## Home

### A. CHANGES WHAT AN ACTION MEANS (decide first)

1. **Allow on an edit card, read from a three-line excerpt.** On Home today an edit is allowed only on the single-request page,
   which draws the whole change (`EditDiffView`, up to 400 lines, `net/editDiff.ts:16`, with "replace every occurrence" and several
   parts; `shell/NeedsRequest.tsx:79`). Home's "All" page shows every request as a card (`components/Inspector.tsx:239-240`), and
   there `ApprovalCard` gives Allow only where `decidableInline` holds (`net/fleet.ts:104-113`: one plain line, no `{`, at most 120
   characters), else Review and Deny (`components/ApprovalCard.tsx:283-287`; `PlainRequest` `readFirst` 142-145, 197-203); an edit's
   input never passes. (The banner above an agent's terminal, `components/ApprovalBanner.tsx:58`, has no such rule: it draws the ask
   whole with Allow; it is not Home's.) The drawing puts Allow and Deny under a three-line `pre.df` excerpt of `write.rs`
   (`more.js:25`), and README's jobs table counts "Home: Allow a request 1", so one-press Allow is meant; README keeps today's rule for
   the Agents list ("only what today allows it for; everything else says Review") but does not say it for Home. Proposal: Home's cards
   follow the All page's rule; an edit card shows Review + Deny, and "Whole request" is the way to Allow.

2. **The single-request page is where read-first cards lead.** Today `needs/<key>` on Home is where the side panel's cards send Review
   (`components/Console.tsx:638`, `onRequest → goPlace('home', homeNeedsItem(id))`; `Inspector.tsx:240`) and where Home's All page
   sends it (`HomeQueue.tsx:195`); "what needs you next" goes there (`App.tsx:1804`), and Home opens on it by itself
   (`net/homeQueue.ts:60-65`, written to the address in `shell/HomeQueue.tsx:179-184`). (A card drawn without `onReview` falls back to
   opening the agent, `ApprovalCard.tsx:286`.) The drawing has three cards and no chosen request; "Whole request" (`more.js:25,27`) does
   not say where it leads. If the page goes, the side panel's read-first cards (edits, long or structured asks, "always"-only asks)
   lose the place they are read whole and allowed. Proposal: "Whole request" opens today's `needs/<key>` page, unchanged, and that page stays the
   target of Review everywhere.

3. **Start, switch and machine-join requests have no drawn shape, and the one drawn shape has Allow.** Today each has its own form
   and guards: a start shows folder (and worktree), each setting, "how it acts" in red when it skips permissions, "outside its folder"
   in red, the whole prompt, the Once / More-like-this grant with its nested and remote scope, and a second confirm before a
   skipping helper (`components/StartApproval.tsx:121-174`, danger Allow 134); a switch to acting without asking has a danger Allow
   behind a "Read it first" dwell bar (`components/SkipApproval.tsx:28-58, 129-137`); a machine asking to join takes two presses
   after comparing a number, with "replace" and "also trust" (`components/PairRequest.tsx:13-18, 25-28`). Home draws them via
   `NeedsRequest.tsx:48-50` and `HomeQueue.tsx:208-214`. A start asked by another machine's agent names both machines in its title
   (`StartApproval.tsx:34-36`); the drawn card's "name · project · machine" line (`more.js:24`) holds one. The drawn card (`more.js:24`) has only title, body, Allow, Deny. Proposal:
   on a card, start and switch show their summary with Review + Deny (as `ReviewCard`, `components/ReviewRequest.tsx:68-74`) and a
   join shows Review only; draw one card of each before the slice lands.

4. **"Allow always" and "always only" are gone from the card.** Today `AnswerButtons` draws Deny, then "Allow always for this
   session" where the request offers it, then Allow; a request that offers only "always" has it in Allow's place
   (`components/ApprovalRequest.tsx:95-116`), with the note that the agent keeps the answer and the agent's own label under it
   (`components/AllowAlways.tsx:19-35`; `NeedsRequest.tsx:86, 95`). The drawing has Allow and Deny only (`more.js:25,27`). A drawn
   Allow on an "always only" request would send an answer the agent did not offer. Proposal: cards keep `AnswerButtons` as is; draw
   the three-button card.

5. **"Answer · opens its chat" merges two different things.** Today a request with choices is answered in place: its names are listed
   and the line above the buttons says which one Allow sends ("Allow answers: …", `components/ApprovalCard.tsx:96-106`;
   `NeedsRequest.tsx:89`). An agent waiting in its terminal without a request is a row that opens the agent and answers nothing
   (`HomeQueue.tsx:105-108`). The drawn question card (`more.js:26`) lists the choices and offers "Answer", "opens its chat". If it is
   the first, the in-place answer and the "Allow answers: X" line are lost; if it is the second, the list of choices has no source.
   README itself says the opposite of the drawn button: "Allow takes one of them (`AskChoices`), so they are drawn as a list".
   Proposal: two drawn cards: a choice request keeps Allow with "Allow answers: X"; a waiting agent says "Open" and nothing else.

6. **Three Allow buttons side by side that reflow.** Today Home shows one request at a time; its dwell (600 ms) restarts whenever
   another request is shown, because the card is keyed by the request (`HomeQueue.tsx:202-204`; guard
   `NeedsRequest.tsx:55`, `useAnswerGuard`). The drawing lays up to three request cards in a row (`more.js:36`, `.rqs`). Question for
   the designer: when one is answered, does the next move into its place under the pointer? If so, proposal: each card restarts its
   dwell when its position changes, and an answered card leaves a "Sent" placeholder rather than closing the gap at once.

7. **First day: Start from Home without what the agent may do.** Today the first-run Start opens the Start dialog (preselecting the
   machine when exactly one is online, `components/FleetConsole.tsx:380`), where permissions are chosen and confirmed. The drawn first
   day (`more.js:43`) has a prompt field, Agent, Machine and Folder ("Choose…") and Start, no permission line and no model; on the
   phone only Agent. Proposal: the first-day form says "Asks for permission" on it (today's only default, see Start A1), and anything
   else opens the Start page.

### B. NO PLACE DRAWN

8. **What else the request carries.** Today, beside the ask: every file it changes (`AskFiles`, `ApprovalCard.tsx:81-92`), the other
   fields it holds such as env or folder (`LeftOut`, 50-67; reachable row `gallery.approval-field-words`), "the agent did not say what it
   wants" (`SaysNothing`, 109-111), "part of the request was shortened, allow once only" (`CutNote`, 115-120), and "Full request"
   (`FullRequest`, 21-29); all on `NeedsRequest.tsx:80-84, 96`. The drawn card shows the excerpt only. Proposal: on the card, every one
   of these lines that applies is shown above the buttons (they are one line each); "Whole request" keeps the rest.

9. **When it runs out.** Today the page says "asked 8 min ago" and the time left, in the needs colour in its last minute
   (`NeedsRequest.tsx:65-73`), and the queue is ordered by what runs out first (`net/homeQueue.ts:19-22`). The drawing shows only an
   age (`more.js:24`, `age(t)`). Proposal: the card's corner shows the time left where there is one, else the age, and cards are
   ordered by it.

10. **Open the asking agent.** Today a chevron in the page head opens the agent (`NeedsRequest.tsx:75`). The drawn card has no control
    for it. Proposal: the avatar and name on the card open the agent.

11. **A refused answer's fix and the answer's state.** Today an answer refused for an untrusted device shows the trust command on the card
    (`ApprovalTrustNotice`, `components/TrustHint.tsx:102-108`; `NeedsRequest.tsx:94`); "Sent" after an answer (88); with the link down
    the buttons are off and a line says why (87). None drawn. Proposal: one line under the card's buttons for each, as today.

12. **A report decided on Home.** Today choosing a report opens `BoardReview` on Home (`HomeQueue.tsx:144-160, 216`): the report is read
    first, and Accept and Return to Backlog send only once it is loaded (`components/BoardReview.tsx:108`); it says when Accept waits
    for a task the report builds on (ADR-0195). The drawing lists "Ready for review" with "Open" (`more.js:32`)
    and does not say where Open leads. Proposal: Open shows the report in place on Home as today (`review/<task>`), not on the Board.

13. **Machines asking to join.** Today they are rows in Needs you, counted in its number (`HomeQueue.tsx:80, 100-103`), and open the
    join card (208-214). Not drawn on Home or in the bar's count. Proposal: a join card among the request cards, with Review only
    (see A3).

14. **"All" (every request as a full card on one page).** Today the Needs you group's "All" opens `#/home/needs`
    (`HomeQueue.tsx:80-83, 191-196`; row `home.needs-all`). README moves it to the bar's "Needs you" row; not drawn as a page. Proposal:
    the bar's row opens the same page, and the row `home.needs-all` is rewritten to start from the bar.

15. **Stopped or idle, and the folded "Needs you" group, on the Overview.** Today the Overview groups agents as Working, Needs you (when
    the list is folded), Finished or failed (unless shown beside), Stopped or idle (`FleetConsole.tsx:506-514`; `net/fleet.ts:37`).
    The drawing has Working now only, and README places Changes and Finished below; Stopped or idle has no place. Proposal: a
    "Stopped or idle" line with its count under Finished, linking to Agents filtered to it.

16. **Phone Home loses reports, messages and warnings when someone needs you.** The drawn busy phone Home (`more.js:37`) has requests
    and Working now only; `hside()` (reports, messages, Worth knowing) is drawn only on the calm phone page (`more.js:46`). Today the
    phone Home's agent rows also say "N unread" (`phone/Phone.tsx:458`, row `phone.home.unread`); the drawn phone cards (`wcard`) do
    not. Proposal: `hside()` below Working now on the busy phone Home too, and the unread count on a card.

17. **First-run variants.** Today the first page has: Add a machine with the join steps (`agora hub code`, `agora node enroll … --ca`,
    the way-in note and the 10-minute pairing window, `FleetConsole.tsx:319-334, 383, 386`); the CLI line
    `agora agent start codex --cwd …` (385); "every machine is offline" (378); a viewer's page (364-372); a guest's page (390-398); no
    machine yet with join steps and a link to Machines (399-407); connecting skeleton and offline with Retry (352-363). The drawing has
    one page that assumes "Laptop is connected" (`more.js:43`). Proposal: draw the no-machine and offline pages; Add a machine stays a
    button on the first page; viewer and guest keep their own words.

18. **The open window for new machines and the machines that just joined.** Today the Overview shows the pairing window's control while
    it is open and the list of recent joins (`FleetConsole.tsx:495-496`, `PairWindowControl`, `PairRecentList`). Not drawn. Proposal:
    a row in "Worth knowing" while the window is open, with its Close.
19. **Notices above the page.** Today `state.notice` as an alert and the refused-give cards sit above every Home view
    (`HomeQueue.tsx:185-188`), and an offline link shows "showing what was last seen" with Retry (`FleetConsole.tsx:546-551`). Not drawn.
    Proposal: one row under the head for each, as today.

### C. Smaller

20. Row and tile menus: request rows carry the agent menu (`HomeQueue.tsx:91, 107`) and tiles their Close confirm (137-138); the drawn
    cards have no ⋯. Proposal: right-click and a ⋯ on each card open the same agent menu.
21. Head facts: today "N agents on M machines · N need you", the last a link to the first request (`FleetConsole.tsx:489-493`; rows
    `home.overview-needs-link`, `-opens`). For the drawn "5 finished since this morning" (`more.js:35`) no count was found (searched
    `apps/web/src` for "finished today", "since this morning", `startOfDay`). Proposal: drop it or add the count with its own rule; the head's "Three agents need you" scrolls to the first card.
22. New messages: today rows are rooms and conversations with their unread count, the latest five, then "Open Team chat"
    (`HomeQueue.tsx:115-119`); the drawing shows single messages with their text (`more.js:33`). The count must stay Team chat's
    (`teamUnread`), and the text is agent text (`visibleText`). Proposal: keep rooms as rows, last message as the second line.
23. Review count: only reports this window may decide are listed (`HomeQueue.tsx:53-57`, `reviewMayDecide`); the drawn "6" must use the
    same rule.
24. Working now: today an "N away" note beside the count (`HomeQueue.tsx:134`); not drawn.
25. Who asks without an agent: the row falls back to the machine or the action with a bell (`HomeQueue.tsx:92-93`); the drawn card always
    has an avatar. A viewer's window shows requests with no answers (`ApprovalCard.tsx:262-264`); not drawn.

### Rows of `scripts/reachable.json` whose way in changes (22 rows mention home or needs; `plan.md` says 21)

- `home.empty-overview` expects the list's Overview row (`[data-home-queue] [data-overview]`): Home has no list in the drawing.
- `home.needs-all` (`#/home/needs`): way in becomes the bar's Needs you (item 14).
- `home.overview-needs-link`, `home.overview-needs-link-opens`: the head link becomes the first card (item 20).
- `home.sidebar-open`, `home.side-quiet`, `home.side-subjects`: the right panel is closed by default and Changes and Finished move
  below on Home (README); these need rewriting with slice 2.
- `status.working-count-opens-agents`: the status line moves to the bar's counts (slice 2).
- `phone.home.unread`: see item 16.
- Unchanged if the markers stay: `place.home`, `home.overview`, `home.needs-address`, `home.working-card`, `home.working-card-plan`,
  `home.working-card-opens`, `phone.home`, `phone.needs`, `phone.needs.home`, `gallery.approval-field-words`.

---

## Start an agent

### A. CHANGES WHAT AN ACTION MEANS (decide first)

1. **"May: Ask before changes" and remembered first values.** Today the choice is "Asks for permission / Waits for your answer where
   it needs permission" or "Skips permissions / Never asks: every permission check is off" (`components/StartAgent.tsx:719-726`;
   `locales/en/web.ftl:1897-1900`). "Ask before changes" says less: it reads as if commands ran unasked. Today the choice goes back
   to Ask on every machine or agent change (`StartAgent.tsx:200-208`), is never remembered (`components/ProjectStart.tsx:3-5`), and a
   skip asks a confirm every time (`StartAgent.tsx:738-739`; skipping card is red, `components/StartCards.tsx:7,13`). README says
   first values are "the last choice for the project". On the phone the May control is not drawn at all (`rest.js:11`, `ph?'':…`).
   Confinement is not chosen in today's start window (searched the six Start files, `LaunchSettings`, `launchChoice`,
   `launchSettingsModel` for confin/sandbox/restrict): the machine's policy decides, and a refused skip says "only while it is confined
   to its folder" (`App.tsx:235-238`, `web.ftl:1912`) in the error row. Proposal: today's two words; the permission is never among
   remembered values; the confirm stays; May is on the phone page; the confined-only refusal keeps its row (B13).

2. **One press Start before the folder is read.** Today Start is off until the machine has read the folder
   (`StartAgent.tsx:421-444`, ADR-0052): the resolved path, its branch and, for a portable identity, the project id are shown
   (639-646), and a changed project identity or a folder of another project for a task must be answered first (676-681, 748). The
   drawn Start (`rest.js:11`) is pressable with the project preselected (`rest.js:10`); README's audit table says "Starting takes five
   presses → one, with the first choices". Proposal: Start reads the folder first and,
   where anything needs an answer, stays off and shows it in place; the chosen project row shows the resolved path and branch.

3. **The task field is a new first message that some agents never get.** Today's start window (`StartAgent.tsx`) has no free first
   prompt; it passes a first message from `firstMessageFor` (537), which is sent only to an agent with a conversation or a terminal
   agent whose machine waits for its ready screen, and for a Helper the window says when it was not sent (`StartAgent.tsx:534-538,
   700`; `web.ftl:4670`). The drawn field (`rest.js:7`, with "Add an image" and "Take a task") looks sent for every agent. Proposal:
   the field says on it when the chosen agent cannot take it, before Start; "Take a task" keeps the task's rules (item 14).

4. **What Start will start, read beside the button.** Today the foot shows "Will appear as codex · …" and a summary (machine · folder
   · isolated copy · conversation · each setting), led by a bold "Skips permissions ·" when skipping
   (`StartAgent.tsx:741-743`; step head risk 707). The drawn foot is the dropdowns and Start (`rest.js:11`). Proposal: one summary line
   left of Start, starting with "Skips permissions" in the danger colour when chosen.

### B. NO PLACE DRAWN

5. **Phone page.** The drawn phone form hides Model, May and More choices and shows three agents and two machines (`rest.js:8-11`,
   `ph` branches). Today the phone has the same three steps as the desktop (`StartAgent.tsx:62-66, 540`). Proposal: the three controls
   in one row under the task on the phone.
6. **New or earlier conversation.** Today "New conversation", "Continue one" (with the list of earlier conversations, its refresh and
   "Go to it" for one held by a running agent) (`StartAgent.tsx:495-500, 689-693, 711-714`; row `agents.start-session-elsewhere`).
   Not drawn. Proposal: a "Conversation" choice in More choices, the list opening in place.
7. **A plain terminal.** Today a "Terminal" card ("A plain terminal, without an agent") with the Windows note
   (`StartAgent.tsx:499, 692`), and `initialKind: 'shell'` for New terminal (129-130). Not drawn. Proposal: "Terminal" as the last agent
   card, or New terminal opening without this page.
8. **Account.** Today an account list per agent kind for the owner (`StartAgent.tsx:715`, ADR-0134). Not drawn. Proposal: More choices.
9. **System prompt from the shared library.** Today `PromptChoice` with a role's suggestion (`StartAgent.tsx:716-717`). Not drawn.
   Proposal: More choices.
10. **Harmless launch options.** Today the options that do not skip permissions are checkboxes under Permissions
    (`StartAgent.tsx:727`). Not drawn. Proposal: under May.
11. **Agents the machine cannot find, and finding an agent.** Today a "not found" tab where each row says why (ADR-0069), the untested
    registry group, pins, and a search from six agents (`components/StartKinds.tsx:83-84, 89-119, 28`). The drawing has five cards and
    "6 on this machine" (`rest.js:8`). Proposal: the count opens the full list with these tabs and search.
12. **Folder answers.** Today "Create a shared project identity" before choosing (`StartAgent.tsx:672`), "Associate this folder with
    its changed project identity" (680), the note that says whether the agent works in this folder or an isolated copy (647), and
    "Change folder" (640). Only "Work in its own copy" is drawn (`rest.js:10`). Proposal: the identity line under "Another folder…"; the
    note under the toggle; the other two shown when they apply.
13. **Errors and the untrusted device.** Today a refused start says why, names a missing program, and for a machine that does not trust
    this device shows the command and "ask another device" (`StartAgent.tsx:733-735`); kinds loading, failed, none (696). Not drawn.
    Proposal: one row above the foot, as today.
14. **Starting a Helper or for a task.** Today a Helper has its title and intro, "no agent here" with Add an agent, and notes when its
    first message cannot be sent (`StartAgent.tsx:584, 609, 629-634, 699-700`); a task start has its banner, offers agents only and
    refuses a folder of another project (610, 676, 374). Not drawn. Proposal: the banner above the task field; the notes under Agent.
15. **One-click start from a project row.** Today the + on a project row starts at once with the usual choices or opens this page, a
    card says it is starting or why it failed (with dismiss), and an offline usual machine offers "Use X" (`ProjectStart.tsx:161-192`).
    The drawn bar's project rows have no + and no such card (`lib.js:15-17`). README keeps only the row's menu start lines
    (`ProjectStart.tsx:196-235`). Proposal: a + on hover on each project row in the bar, and its card under the row.
16. **No machine online.** Today "No machine is online yet" replaces the page (`StartAgent.tsx:608`). Not drawn.
17. **Start again.** Today it preselects the agent's account, settings and conversation, never its launch options
    (`StartAgent.tsx:142-145, 203-212`; row `agent.restart-record`). Not drawn. Proposal: same page, with a line saying what was kept.

### C. Smaller

18. Model and effort as one "Opus · high" dropdown (`rest.js:11`); today each setting the machine lists is its own field, a model may be
    typed, and none chosen means the agent's own default (`StartAgent.tsx:718`; `web.ftl:3447`).
19. Agent card status ("Signed in", "Own key", `rest.js:2`) has no source in `KindChoice` (`StartAgent.tsx:51`); the plan warning today
    is shown for the chosen agent only, with its reset time (`components/Quota.tsx:59-67`).
20. "Work in its own copy" is offered today only for a git checkout and is off while continuing a conversation
    (`StartAgent.tsx:679`); README's "off unless it was on" remembers it, today it starts off each time (403).
21. Changing the machine resets the folder to that machine's first known one (`StartAgent.tsx:404`); the drawn machine "Does not have
    this project yet" (`rest.js:9`) must say what happens to the project.
22. Known folders: the owner's Forget and the "missing" tag (`StartAgent.tsx:664-670`). Machines that share a name are shown with their
    id (518); OS icons (89).
23. Keyboard: Enter in the folder field takes or looks (651, 362); arrow keys in the radio groups and the picker; Escape closes only an
    inner form or list (600); focus goes back to the opener (594-599); a touch keyboard folds the page (565-582).
24. While a start is on its way Close and Cancel are off (`StartAgent.tsx:590, 606, 744`).

### Rows of `scripts/reachable.json` whose way in changes

- `agents.start-folder-choice` expects `[data-start-columns]`: one page has no columns.
- `agents.start-session-elsewhere` uses `.start-path input`, `.start-path button` and `[data-start-card=continue]`: folder behind
  "Another folder…" and Continue not drawn (item 6).
- `agents.private-draft` uses `.start-path` and `[data-start-column=how]` (the system prompt draft): columns and the folder field go
  (item 9).
- `layout.phone-machine-actions` expects "Start an agent here"; the drawn phone row says "Start" (`more.js:14`, slice 7).
- Unchanged if the dialog stays a dialog: `agents.empty-start`, `agent.restart-record`, `phone.more.start`.

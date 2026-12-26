# Team chat and Usage: what today has, and where the new pages put it

The check list of slices 9 and 10 (`plan.md`), read by agent-38. No code before the maintainer has chosen the look.

## Decided (agent-305, 2026-12-26)

By the numbers of "Open points" below. Where a later row says something else, this holds. The pictures `chat`, `message`, `everyone`,
`menus2`, `usage` and `usage2` were mended after it.

1. A copy whose delivery is unknown says so. See and Dismiss stay; opening it sends nothing again; numbers only from a real receipt.
2. "Everyone in [project]" stays in the button while typing. The row Everyone keeps its three filters, its warnings, the limit, and wake off
   at first; it keeps today's eight times, from 5 minutes to 24 hours, 1 hour at first.
3. "All messages" keeps its own folder, on the phone too. Every fallback stays. The open composer is never behind the Write button.
4. No extra press: From me, Needs a reply, Show activity and Mark all read stay in the open; Mark unread stands beside Reply and Archive.
   "Archive read messages" is not built: it is a new power, for the maintainer some day.
5. "Since each agent's start" stays the label of the tokens. Project totals are visible; a project's detail is 1 press.
6. Everything behind the numbers stays. A missing reading is said as missing, never read as paying by use.
7. The page, the side tab and the pane stay three ways. The phone's list keeps More, Connect and All messages.

---

# The list

Read on 2026-12-26 against main at `5c572e650` and the drawings beside `plan.md`. This expands t-15616 with the second set of pictures (`menus2`, `everyone`, `message`, `beside`, `usage2` and the phone's More). It is a source comparison. No browser run.

## Open points to settle before building

1. **Delivery can be unknown.** The drawing says “Sent to 11 of 23” after a disconnect. The interrupted copy in Team chat has a target and text. Even the same text in history establishes only a possible match. Show the uncertainty, keep See and Dismiss this copy, and never retry on opening. Use counts only from a real receipt. A machine waiting for delivery is different from an agent that received a message.
2. **Everyone has two scopes.** Keep “Everyone in [project]” in the recipient button even after typing hides the placeholder. The separate Everyone row reaches across projects. Keep its three independent filters, offline warning, audience limit, wake off by default, cost warning and delivery history. The drawing offers 7 and 30 days. Today the choices are 5, 15, 30 minutes and 1, 3, 6, 12, 24 hours, initially 1 hour. Keep today's choices.
3. **A folder and a filter serve different purposes.** All messages must still open its own mailbox, including on a phone. Keep named channels, the last valid room or conversation, the current project fallback, explicit addresses and the All messages fallback. Preserve which conversations allow writing. A new Write button cannot hide the open composer.
4. **Several actions would take an extra press.** The room menu puts From me, Needs a reply, Show activity and Mark all read behind ⋯. The reader needs a direct Mark unread alongside Reply and Archive. Keep the one-press actions visible. “Archive read messages” in the room menu would affect more than today's single-message Archive. It needs a separate decision.
5. **Tokens have a start time.** `usage2` says “last 7 days”. Today's amounts run from each agent's start. Keep that label and the per-agent contribution to each project. Project totals are visible without opening a selector. A project detail takes one press today. The two-press example in the README cannot replace either path.
6. **Keep the controls behind the numbers.** The project selector leaves plan search, All plans, the selected plan, project limits and the plan warning's exact destination unclear. Keep account grouping choices, all reported windows, reset times, offline and missing readings, and default logins on the page, phone and side panel. A missing reading alone cannot establish that a plan is pay-as-you-go.
7. **Keep the entry points distinct.** A right-side tab, a free pane and a page have different destinations. The second drawings restore the tab strip, Tools, palette and More. Also show the path to More from the phone's chat list, Connect on that list, the All messages folder and the return from a message. The phone room alone does not cover these states.

## How to read the tables

Nothing may disappear. Any increase in presses needs agent-305's approval first. The right number is the target to preserve unless explicitly marked open. A proposed location without a picture is marked “keep” or “add”. A press is one click, tap, selection or key chord. Counts start in the named view, with any stated condition already present. A direct address or visible fact costs 0. Typing body text is excluded. The four search letters in the palette are counted individually.

The last column names an existing `scripts/reachable.json` row or a proposed one prefixed with +. Existing rows often stop when a choice appears. The proposed checks below also cover what selecting it does. They are proposals only.

## Entry points shared by both slices

| Today's control | New place | Presses today → target | Reachability row |
|---|---|---|---|
| Team chat page | Named bar → Team chat | 1 → 1 | place.chat |
| Usage page | Named bar → Usage | 1 → 1 | place.usage |
| Team chat tab from Agents | Open right panel → Team chat tab | 1 → 1 | sidebar.chat |
| Usage tab from Agents | Open right panel → Usage tab | 1 → 1 | sidebar.usage |
| Open a closed panel and select either tab | Head button → tab. Keep it open across pages | 2 → 2 when closed | + sidebar.chat-usage-reopen |
| Alt+Shift+4 | Same key, including with panel closed | 1 → 1 | key.sidebar-4 |
| Alt+Shift+6 | Same key for Usage | 1 → 1 | + key.sidebar-6 |
| More → Tools lists Team chat and Usage | Bar ⋯ → Tools, Open as a pane | 2 → 2 | top.tools-panes |
| Select either tool | Open an independent pane in the layout | 3 → 3 | + top.tools-open-chat-usage |
| Ctrl/⌘K then pane, Team chat result | Search or do → Team chat pane | 5 → 5 | palette.pane-messages |
| Ctrl/⌘K then pane, Usage result | Search or do → Usage pane | 5 → 5 | palette.pane-usage |
| Choose a matching result | Open that pane, preserve the current page | 6 → 6 with click | + palette.open-chat-usage |
| Phone Team chat tab | Bottom bar → Team chat, selected state stays | 1 → 1, selected 0 | phone.bar.chat |
| Phone chat → More | Keep global ⋯ on the folder list, separate from room actions | 1 → 1 | phone.more-from.chat |
| Phone More shows Usage | More → Look at → Usage, including live plan summary | 0 → 0 on More | phone.more.usage |
| Phone chat → Usage | Top ⋯ → Usage | 2 → 2 | + phone.chat-to-usage |

## Slice 9 • Team chat

| Today's control | New place | Presses today → target | Reachability row |
|---|---|---|---|
| Open #/chat with posting available | Composer visible under conversation | 0 → 0 | chat.opens-with-composer |
| Restore last valid selection | Keep explicit destination ahead of remembered selection and project fallback | 0 → 0 | + chat.restore-destination |
| All messages | Keep a folder above Rooms, independent of All filter | 1 → 1 | + chat.all-folder |
| Select project room | Rooms → conversation with project in recipient label | 1 → 1 | chat.project-recipient |
| Select named channel | Keep channels alongside rooms | 1 → 1 | + chat.channel |
| Open a direct conversation | Direct → transcript, preserve composer visibility rules | 1 → 1 | + chat.direct |
| Search messages | Search field, slash focuses it | 1 → 1 | + chat.search |
| All filter | Filter strip, current folder stays selected | 1 → 1 | + chat.filter-all |
| To me | Filter strip | 1 → 1 | + chat.to-me |
| From me | Keep in strip. Only what I wrote in ⋯ alone would take 2 | 1 → 1 | + chat.from-me |
| Needs a reply | Keep in strip. Waiting for a reply in ⋯ alone would take 2 | 1 → 1 | + chat.needs-reply |
| Show activity | Keep direct switch when relevant | 1 → 1 | + chat.activity |
| Mark all read when unread items exist | Keep beside search, preserve scope | 1 → 1 | + chat.mark-all-read |
| Select message | Open message and replies beside conversation | 1 → 1 | + chat.read |
| Open another message in thread | Select related row in reader | 1 → 1 | + chat.thread |
| Reply | Direct reader action, target identified | 1 → 1 | + chat.reply |
| Cancel reply | Keep beside reply target, restore fallback | 1 → 1 | + chat.cancel-reply |
| Mark unread | Keep direct in reader as well as message menu | 1 → 1 | + chat.mark-unread |
| Archive one message | Reader Archive, preserve next selection | 1 → 1 | + chat.archive-one |
| Keyboard navigation | Keep j, k, Enter, r, e and Escape in their existing contexts | 1 → 1 each | + chat.keyboard |
| Open linked task | Open on task card, preserve project and task | 1 → 1 | + chat.task |
| Open linked agent | Keep inline agent link when resolvable | 1 → 1 | + chat.agent |
| Open linked change | Commit in reader when change navigation is available | 1 → 1 | + chat.commit |
| File reference | Keep path as text where no file action exists. Link only with a working handler | 0 visible, 1 if enabled | + chat.file-capability |
| Show attachment raw text | Keep on attachment, including size and part count | 1 → 1 | + chat.attachment-show |
| Hide raw text | Same attachment control | 1 → 1 | + chat.attachment-hide |
| Side pane message → full text | Press row directly, also keep Open the whole message in menu | 1 → 1 | + chat.side-full |
| Copy message | Message menu → Copy text | 2 → 2 | + chat.copy |
| Show sender | Message menu → Show its agent if available | 2 → 2 | + chat.sender |
| Leave agent-only view | Keep Show all in focused panel | 1 → 1 | + chat.clear-focus |
| Choose recipient | To → grouped target, with project and role | 2 → 2 | + chat.choose-recipient |
| First keystroke fixes target | Keep draft bound to original recipient through room changes and agent departure | 0 → 0 | + chat.pinned-target |
| Send to selected target | Arrow or Ctrl/⌘Enter. Preserve busy, length and permission checks | 1 → 1 | + chat.send |
| Inspect interrupted post | See → original recipient and text, possible history match | 1 → 1 | chat.check-post |
| Dismiss this copy | See → dismiss just this draft, no send | 2 → 2 | chat.dismiss-copy |
| Cross-project Everyone | Everyone above Rooms → separate composer | 1 → 1 | chat.everyone-composer |
| Select project | Everyone → named project chip | 1 → 1 | + everyone.project |
| Reset projects | All projects in that group | 1 → 1 | + everyone.all-projects |
| Select machine | Everyone → named machine, preserve offline handling | 1 → 1 | + everyone.machine |
| Reset machines | All machines in that group | 1 → 1 | + everyone.all-machines |
| Select kind | Everyone → agent kind | 1 → 1 | + everyone.kind |
| Reset kinds | Every kind | 1 → 1 | + everyone.all-kinds |
| Wake idle agents | Explicit opt-in with warning, resets after success | 1 → 1 | + everyone.wake |
| Retention | Keep all eight durations and one-hour default | 2 → at most 2 | + everyone.retention |
| Audience and body limits | Keep counts, offline notice, byte count and disabled states | 0 → 0 | + everyone.limits |
| Send across projects | Separate Send with audience, keep retry identity on uncertain result | 1 → 1 | + everyone.send |
| Delivery history | Keep receipts and scope under form, distinguish pending machines | 0 → 0 | + everyone.history |
| Phone #/messages | Team chat list | 0 → 0 | phone.chat |
| Phone project folders | Keep rooms on first screen | 0 → 0 | phone.chat.folders |
| Phone #/messages/all | Keep address and mailbox. All messages row opens it in one tap | 0 → 0 | phone.chat.all |
| Phone disconnected at #/messages | Keep connection action on list as well as inside room | 0 → 0 visible | phone.disconnected.chat |
| Phone folded composer | Write in folder → expand | 1 → at most 1 | + phone.chat.write |
| Phone message → folder | Back from reader, preserve folder address | 1 → 1 | + phone.chat.back-folder |
| Phone folder → list | Back to Team chat | 1 → 1 | + phone.chat.back-list |
| Phone Everyone | Folder list → Everyone form, all controls reachable | 1 → 1 | + phone.chat.everyone |

## Slice 10 • Usage

| Today's control | New place | Presses today → target | Reachability row |
|---|---|---|---|
| Plan warning in status area | Keep direct link to the affected plan from warning | 1 → 1 | + usage.warning-plan |
| Filter plans and projects | Keep visible search field, both sets searchable | 1 → 1 to focus | + usage.filter |
| All plans | Keep direct reset from project or selected plan | 1 → 1 | + usage.all-plans |
| Select plan | Plan card or visible plan row, preserve selection and address | 1 → 1 | + usage.select-plan |
| Select project | Keep direct project row, including projects with no tokens | 1 → 1 | + usage.select-project |
| Fullest reported limit | Ring plus number, remaining windows and reset times alongside | 0 → 0 | + usage.windows |
| Offline, stale or absent reading | Keep last seen, no report and empty states distinct | 0 → 0 | + usage.offline |
| Agents on plan | Keep agent names on plan card | 0 → 0 | + usage.plan-agents |
| Usage by machine | Folded plan disclosure → individual readings | 1 → 1 | + usage.by-machine |
| These are one account | Keep conditional confirmation on folded card | 1 → 1 | + usage.confirm-account |
| Not the same account | Keep separate control on folded card | 1 → 1 | + usage.separate |
| Allow merging again | Keep on separated plan | 1 → 1 | + usage.merge-again |
| Tokens by project | Keep totals and contributions since each agent started | 0 → 0 | + usage.project-tokens |
| Fullest contexts | Keep names and percentages. Opening an agent is a proposed extra action | 0 → 0, new link 1 | + usage.fullest |
| Default logins | Keep machine and tool information wherever All plans appears, per ADR-0149 | 0 → 0 | + usage.default-logins |
| Project plans allowed | Keep read-only list and refusal reason when editing unavailable | 0 → 0 | + usage.allowed-readonly |
| Toggle an allowed plan | Project detail → individual checkbox, keep shared settings intact | 1 → 1 | + usage.allowed-toggle |
| Concurrent change or refused edit | Keep busy guard, stale update rejection, rollback and error | 0 → 0 visible | + usage.allowed-conflict |
| Project plan reports | Keep each machine, window, state and reset time | 0 → 0 | + usage.project-reports |
| Project agents | Keep token and context figures per agent | 0 → 0 | + usage.project-agents |
| Right panel Usage | Keep All plans content in one column | 0 → 0 once open | + usage.side-content |
| Machines → Plans | Keep shared All plans content when this tab is selected | 0 → 0 once open | machines.plans |
| Phone #/usage | Use complete usage2 view, including every provider, project totals and fullest contexts | 0 → 0 | phone.usage |
| Phone all plan windows | Keep secondary windows, account controls and default logins beyond the summary | 0 → 0 visible | + phone.usage.content |
| Phone Usage → More | Back arrow returns to More | 1 → 1 | + phone.usage.back |

## Source checks

- `apps/web/src/shell/ChatPlace.tsx` and `phone/PhoneChat.tsx` determine the folder, destination and composer. `components/TeamChat.tsx` also serves the focused side view.
- `components/TeamChatMailbox.tsx` handles selection, filters, keyboard commands and archive. `TeamChatComposer.tsx` lines 57–85 and 240–269 cover interrupted posts and addressing. `EveryoneRoom.tsx` lines 34–35, 54–60, 86–104 and 119–167 cover audience, retries and lifetime.
- `shell/places/usage/index.tsx` lines 1–3, 74, 124–181 and the project view define scope and reporting. Check `PlanChips.tsx`, `components/Quota.tsx` lines 157–195 and `components/DefaultLogins.tsx` before moving those controls.
- `scripts/reachable.json` and `scripts/e2e-reachable.mjs` distinguish opening a destination from checking that its name appears. Preserve existing rows. Add checks for missing paths when the slices are implemented.

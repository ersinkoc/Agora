# Unsent text in the window, 2026-12-24

Read on e75ba1941. The table describes the window before the proposed task changes. It tracks the person's **text**, not
delivery, images or the last saved value. A reload is the browser's own reload. An update offers Reload and never
loads itself (`components/UpdatedNotice.tsx`). Choosing it has the reload column's result except where noted.

**K** keeps the text, **W** loses it with a warning, **L** loses it silently, **–** no such action and **?** unresolved.
**K¹** needs the same editor to stay mounted. Leave means the editor is unmounted and the person returns in the same window.
The last column concerns another window merely opening the same place. Saving a competing change is separate.
Escape and outside refer to dismissing a dialog, not closing the browser or expressly pressing Cancel.

| Place | Link drops typing | Drops sending | Refusal | Reload | Esc | Outside | Leave | Target gone | Update arrives | Second window |
|---|---|---|---|---|---|---|---|---|---|---|
| Agent chat | K | K | K | K | – | – | K | K if ended | K | K |
| Team chat, composer open | K¹ | K¹ | K | K idle, L busy | – | – | K | K¹ | K | K |
| Team chat, room left | – | K on failure | K | L | – | – | K | K in memory | K | K |
| Team chat, Everyone broadcast | K¹ | K¹ | K | L | – | – | L | K¹ | K | K |
| New task | K | K | K | L | L | L | L | – | K | K |
| Change task title, description or labels | K | K | K | L | L | L | L | K, paused | K | K |
| Send to review note or Mark done reason | K¹ | K¹ | K | L | L | L | L | K paused, hidden if claim changes | K | K |
| Start, edited instructions | K¹ | K¹ | K¹ | L | L | L | L | L if selection resets | K | K |
| Helper first message, Settings | K¹ | – | K with warning | L | – | – | L | – | K | K |
| Team, specialist instructions | K¹ | K¹ | K¹ | L | – | – | L | L on revision change | K | K |
| Project GitHub action before Save | K¹ | K¹ | K¹ | L | – | – | L | ? | K | K |
| Flow setup, pasted or edited definition | K¹ | K¹ | K | L | L | L | L | ? | K | K |
| Save layout as, name | K | – | – | L | L | L | L | – | K | K |
| Import layout, keyboard shortcuts or theme pack | K | – | K | L | L | L | L | – | K | K |
| Shared with agents, instructions or arguments | K¹ | K¹ | K¹ | L | – | – | L | L on source reset | K | K |
| Clipboard, manually typed item | K¹ | K¹ | K¹ | L | L | L | L | ? | K | K |
| Preview review, instruction | K¹ | K¹ | K¹ | L | L | – | K within preview session | K¹ | K | K |

## Evidence and bounds

This is a source review unless a browser or unit check is named. A conditional result does not cover a simultaneous reload
or loss of access. K under refusal means the request was actually refused. An answer lost in transit is not a refusal.

- [Agent chat daily use](2026-12-23-agent-chat-daily-use.md), [two windows](2026-12-22-two-windows.md),
  [phone daily use](2026-12-22-phone-daily-use.md), [offline machine](2026-12-23-offline-machine.md) and
  [mixed versions](2026-12-24-mixed-versions.md) cover the ordinary composer, separate tabs, offline sends and updates.
  The one empty offline draft after a language change remains unexplained. `PromptBox` now registers left drafts too.
  Normal storage, the same signed-in owner and an eligible agent are assumed. Lock and sign-out deliberately forget drafts.
- `TeamChatComposer` and `net/reloadDrafts.ts` keep an idle open draft in this tab. The update button waits for a busy send.
  Page hide omits that post. A hard reload then loses the target, words and retry key together if there is no previous copy.
  It may already have arrived. Room drafts live in memory under F518903. `EveryoneRoom` keeps a separate retry and deadline.
- `BoardTaskDetails` pauses for an offline writer, a deleted task and a task taken during editing (F518994–5).
  While a save is pending Escape and outside do nothing. Cancelling during a save that then fails is **W** on the board
  (F518905). [ADR-0208](../adr/0208-a-new-board-task-is-made-once.md) remains proposed. Do not retry a create automatically.
- The first message in `StartAgent` comes from a Helper. The text a person can change there is in `PromptChoice`.
  Project settings for review, notifications and pickup use switches, selectors and checkboxes, with no free-text draft.
  The Start selection key changes with the target. `ReadyAgentSettings` edits the Helper's instruction.
  `Specialists` resets an existing role draft on a team revision. A second window only reading it causes no revision.
- `flows/SetupFlow` blocks dismissal in flight. A template replacement asks first. `LayoutMenu`, `KeyboardSettings`
  and `themes/PackDialogs` hold typed text in component state. An invalid import leaves the field open.
  `ProjectGitHubDrafts` closes the editor after success. `SharedSettings` resets it on a change of source.
  `ClipboardDialog` has a separate read-only preview. `PreviewReview` reads a preview session.
  Escape in Preview review clears its instruction in `PreviewPane.cancelReview`.
  No recommendation to store sensitive clipboard items, headers, instructions or imported files on disk follows from the table.

## Task draft check

The new tests first reproduced lost descriptions, a lost review note and a title carried into another project in a
reused dialog. The proposed change uses the same window's memory and keeps the original field values with the draft.
An intervening change blocks Save on reopening. Undo returns to the newer values. Explicit Cancel discards the draft.
No reload persistence, background submission, change to a task request or new browser close prompt is included.
The browser's existing beforeunload listener in `net/preloadError.ts` only marks navigation. It never prompts.

On the local shared board with two fake agents, closing Add task by Escape in light mode and clicking outside in dark
mode each reopened an empty description before the change. Both returned the two original lines afterwards.
Chromium also exercised the task dialog directly with fixture data in English and Turkish, at 390 and 1440 pixels in each
theme. New task, review note and edited description all returned. The conflicting description stayed available to copy,
with Save disabled. Undo recovered the more recent text. These checks do not simulate every combination in the table.

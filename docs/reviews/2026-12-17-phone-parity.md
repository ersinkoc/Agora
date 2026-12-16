# Phone layout review, 17 December 2026

For t-9692, a disposable Linux hub and node served the production web build. The owner
window had a shell, a fake chat agent with the developer role and a changed file.
The English walkthrough covered 62 screen and dialog states in each combination
of Chromium and WebKit, light and dark, 360 × 800 and 390 × 844 CSS pixels.
The browser contexts reported touch input. No document exceeded its viewport width.
The folder trail scrolls within its own row. Switches use an expanded hit area
and the project identity checkbox has a tappable label.

## What was exercised

- Home, Needs you (empty), Agents, terminal, agent actions, conversation, history,
  limits, editor, Files, file reader and diff.
- Board, Team, leader and role choices, Start with a role, Flow and machine management.
- More, Team chat, Changes, Clipboard setup, Usage, Machines, Add a machine,
  Office, Preview, theme menu, editor and customization.
- Settings categories, agent links, shortcuts, helpers and sharing forms.
- Start, folder browser, new folder, clone and agent choice. Search and Start
  were also checked with 300 pixels less height to simulate the keyboard.

## Findings

| Surface | Observed before the fix | Check after the fix |
| --- | --- | --- |
| Theme | Dark theme selector extended beyond the right edge at 360 px | Both selectors fit in their columns |
| Start | Known and Browse were 39 and 41 px wide, root path 15 px, open step 35 px tall with keyboard | At least 44 px each way |
| Chat | Plan limits and History were 34 px wide | Both reach 44 px |
| Settings | Short choices measured 37–41 px across, agent links as little as 24 px high | At least 44 px each way |
| Agent choice | New conversation was cut off at 360 px | The card wraps the title |

The final card wrapping change was checked separately in both engines after the matrix.
Run `node scripts/e2e-phone-controls.mjs` with the [browser harness](../../scripts/browser-harness.mjs)
prerequisites. The regression checks use a narrow browser window even without touch emulation.

Follow-up checks cover long command names in Search and Keyboard settings (t-9721), a truncated
theme token label (t-9722) and a crowded install row in the Settings gallery (t-9726).
All three now wrap on phones. Physical keyboards, mobile OS
keyboards, hardware-specific dialogs, destructive confirmations and states
requiring live requests or unavailable providers were outside this fixture.

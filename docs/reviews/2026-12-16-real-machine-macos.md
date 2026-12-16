# Real-machine checklist on macOS, 2026-12-16 (partial: the rows that need no person's hands)

Task t-6646. Machine: Apple M4 MacBook Air, macOS 27.2, arm64. Release under test: Agora **0.3.78** (tag `v0.3.78`). The signed arm64
CLI and disk image were downloaded from the release; their `.sha256` digests matched, their `.sig` files verified against
`docs/security/release-key.pub` (namespace `file`), and the signed manifest verified (namespace `agora-release-manifest`). The disk image
mounted read-only; `Agora.app` passed `codesign --verify --strict` and reports 0.3.78. The app was not launched or installed.

The browser scripts were the tag's own `scripts/e2e-*.mjs`, run with Chrome against the release CLI (`AGORA_TEST_BINARY`), the web
bundle built from the tag, and the fake agent built from the tag. Every run used disposable homes on loopback. The live node and
agents were not touched.

## Results by script

Passed (rows they cover): `e2e-integration` (RM-03, RM-11..13), `e2e-link-silent` (RM-04, second run), `e2e-restart-agent` (RM-20, RM-47),
`e2e-preview` (RM-42), `e2e-shared-size` (RM-53), `e2e-screen-password` (RM-55), `e2e-private-clipboard` (RM-73), `e2e-chat-history`
(RM-43), `e2e-changes` and `e2e-files` (RM-51), `e2e-board-start` (RM-49), `e2e-helper` (RM-50), `e2e-team-chat-post` and
`e2e-team-chat-reload` (RM-63, RM-67), `e2e-link-resilience`, `e2e-link-reconnect`, `e2e-lease-restart` (RM-29), `e2e-sessions`,
`e2e-layout` (RM-58), `e2e-language-choice`.

Failed on both runs (cards are for the leader to decide; none was reproduced outside these scripts yet):

| Script | Failure | Note |
| --- | --- | --- |
| `e2e-node-restart` | steps (a) and (b) pass; step (c) times out waiting for the "Restart Agora on this machine" action | Looks like the script waits for an offer that the window no longer shows, or the policy-off wording changed. |
| `e2e-hub-restart` | all 6 checks pass ("ALL PASSED"), then the script dies with `TargetClosedError: route.fetch: Request context disposed` | A teardown race in the script, not a product failure. |
| `e2e-start-clone` | new folder, refused addresses and cancelled clone pass; the finished-clone dialog never shows the cloned folder path (60 s) | Same step failed on the 2026-12-11 run's neighbour checks; unverified whether it is Chrome-on-macOS only. |
| `e2e-terminal-chat` | "a kind without a transcript has no switch" and "nor a Conversation view in its pane" | A terminal-only kind shows a Conversation switch. Possibly the fake kind now has a transcript; check the script's fixture. |
| `e2e-panes` | `locator.fill` times out after the File manager sort checks | Not diagnosed. |
| `e2e-multiple-machines` | `[role=option][data-value="laptop"]` is detached while the click retries ("element is not stable"); the Start dialog stays at "Choose a folder first" | Same family as the finding of 2026-12-11 (the machine picker re-renders). |
| `e2e-phone` | every phone size: Terminal 85×38 and Conversation 108×38 are under the 44 px control minimum | Reproduced in all sizes and in high-contrast and large-text; looks like a real touch-target defect on the agent's view switch. |

## Rows still open for a person or another setup

RM-05 (needs a machine aged beyond 24 hours), RM-07 and RM-08 (a second physical node or an SSH target; the loopback recipes were not
re-run here), RM-17/18/45/46 (need coding-agent accounts), RM-23/33/37/38/39 (confinement: a dedicated account or VM), RM-26, RM-36,
RM-41, RM-56, RM-57, RM-70 (second person, signed deployments, tailnet, proxy), RM-60 launch and RM-71 window update (the desktop app
may not be launched on the live profile), RM-54 (a physical phone), RM-65 (visual inspection in all themes).
Rows not named above were not run in this pass.

# Terminal screen fixture provenance

t-6654 · 2026-12-15 · gmktec-ubuntu. Inventory of the shipped tree at `20877b59c`, using the fixture notes, manifest comments
and Git history. No agent or account was opened. Counts are `.screen` files. The expected state and the origin of the screen
are separate facts. A capture from a scratch home or a maintainer's account does not establish a dedicated-account run.

| Kind | Screens | Confirmed live screen evidence | Capture still needed |
| --- | ---: | --- | --- |
| Antigravity terminal | 13 | `idle`, `typed`, `working`, `permission` and `trust` from agy 1.5.27 (`72b4ed10f`, [manifest](../../manifests/agents/antigravity.toml)). `first_run_color`, `first_run_terms`, `idle_1529`, `idle_banner_1529`, `sign_in`, `trust_1529` and `typed@120x40` from agy 1.5.29 (`b4f4add03`). | Update menu if the terminal offers one. The existing sign-in menu is covered. |
| Claude Code terminal | 35 | `idle`, `working` and `trust` from 2.1.319 (`3569575ea`), plus `permission` (`d123451d0`). `question`, `question_multi` and `plan_approval` from 2.1.336 (`368df9e88)). Live idle and typed variants include the 2.1.337 shell and paste screens, the 2.1.340 status-line and auto-mode screens, and the 2.1.346 titled and task-footer idle screens (details below). | Sign-in or login selection, and update menu if shown. Most working and permission evidence predates the newer composer captures. |
| Codex terminal | 31 | `idle` and `working` on 0.167.0 (`564bb170a`), `permission` (`d123451d0`), and the real MCP approval and numbered hook menu (`63df71318`, `e4a4885f8`). `update_menu` and `hook_review_detail` on 0.172.0 (`b731553a8`), `idle_followup_0175` (`52e5e1df2`), and all five new Codex screens from 0.176.0 (`b4f4add03`). | Fresh working and permission frames on the same release as the newer composer. `sign_in.screen` exists and a real sign-in screen was seen, but the introducing commit does not tie the checked-in bytes to that capture. |
| OpenCode, screen detection in a Shell | 4 | `idle`, `working`, `permission` and `answered` from OpenCode 2.4.3 on macOS, 120×40 (`e55c10832`). These are checked under the `opencode-acp` manifest. | Typed draft, sign-in or provider selection, update menu if shown, and a Linux capture. A startable OpenCode terminal kind still needs its own L1 manifest. |
| WrongStack terminal | 12 | `working`, `permission` and `answered` from 1.5.3 (`7fad85e35`). `idle`, `typed` and `question` from 1.7.31 (`52dc1d600`). `provider` and `setup` from a throw-away home on 1.7.31 (`43546a30f`). | Actual empty and occupied Ready screens from the newer composer, plus a dedicated-account sign-in or provider connection and an update menu if shown. The provider chooser and setup menu already have live captures. |
| Gemini CLI terminal | 0 | No terminal screen fixture or shipped L1 manifest. The registry entry is for ACP. | A complete set from the terminal kind. `t-6722` tracks account setup and `t-6729` the manifest. |

Claude Code's `ready_manual` and `typed_manual` were cut from the real 2.1.319 permission capture (`73230cc56`).
`ready_shell` and `typed_shell` are live background-shell variants (`91fba804a`), and `typed_pasted` and `typed_pasted_after_text`
are live folded-input variants (`aa8c3ecae`). The four 2.1.340 frames in `caa8a85d0` are
`automode_offer_statusline`, `ready_manual_statusline`, `ready_manual_statusline_linux` and `typed_manual_statusline`.
The 2.1.346 live idle frames are `idle_titled_2146@80x24` and `idle_task_footer_2146@162x51` (`1254f9367`).
The three `scrolled_*` frames were captured live (`6070c6f8b`). The six `ready_status_*` and `typed_status_*` cases were
constructed from measurements with invented text (`af8b4e2bb`). The original `typed` cases for Claude Code and Codex
were also constructed (`9801fc63f`).

Codex's five 0.176.0 captures are `idle_0176`, `idle_update_notice_0176`, `typed_pasted`, `typed_pasted_prefix`
and `update_menu_0176`. The two `typed_wrapped` captures at 80×30 and 128×24 were masked from live panes (`0d334ca28`).
`typed_unframed@120x24` is a live 0.174 capture (`91fba804a`). The review [of the real Codex login](2026-12-04-codex-hooks-real-login.md)
records the 0.172 update menu and the earlier attempt that stopped at sign-in.

At the inventory revision, WrongStack's `idle_ready@80x24` and `typed@80x24` were reconstructions.
On 18 December, [live 1.8.16 captures](../../manifests/agents/fixtures/wrongstack/README.md)
from a temporary Linux home replaced them. Dedicated-account coverage remains open. Extra fixtures whose source the commit or fixture notes
do not establish were left out of the live column. The adapted or reconstructed cases remain useful regression tests.

First captures to collect with dedicated accounts are the newer WrongStack Ready states, Claude Code and Codex sign-in,
and Gemini CLI's baseline. Collect a menu only if the installed release offers it. Keep update checks off for the normal
run and record the update prompt separately without accepting it. The person signs in and approves the dedicated-account
run before capture.

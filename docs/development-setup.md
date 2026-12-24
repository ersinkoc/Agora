# Development setup

## Machine roles (maintainer setup)

| Machine | Role |
| --- | --- |
| **Ubuntu** | Primary development and agent machine. The repository, builds, tests, and the coding agents (Claude Code, Codex) run here, one worktree per task. Matches the main deployment target (Linux servers). |
| **macOS** | Second platform: macOS-specific node work and checks, later the Tauri desktop app. Can host a parallel agent if needed. |
| **Windows** | Daily driver and client: connects to Ubuntu over SSH (terminal or editor remote), tests the web client in browsers, the Windows node (Phase 7, ADR-0045: built and tested on CI, not yet run with a real agent). |

CI builds and tests all three operating systems when it is started by hand (before a release; see AGENTS.md), so platform breakage is
caught even before Windows-specific work starts.

Between those runs, `scripts/local-ci.sh` runs CI's Linux jobs on one machine (web first, then docs, the Rust steps one cargo at a time,
then every browser script `ci.yml` lists, visual regression included): daily on blackview and before a release. It stops at the first red
step and says what the host cannot run; the by-hand CI covers macOS, Windows and WebKit. Run it in a clean clone of main, never in a
checkout someone works in: it reinstalls `node_modules` and rebuilds `dist`, and it refuses a working tree with changes unless
`LOCAL_CI_FORCE=1`.

Start `ci.yml` on `main` the day before a release, not on its day, and again when much has landed since. A push runs only the checks of
what it touches, so most of the browser scripts, the check of the manual's site and the runners' own settings are met there first: on
2026-12-24 five of its steps were red after 123 commits whose own checks were green, two of them faults a person could meet.

The Linux web CI job runs `scripts/e2e-browser.mjs` and `scripts/e2e-hub-restart.mjs` in Chromium
against a temporary hub and nodes. The scenarios cover signing in, typing in a terminal, approving an
agent request, and reconnecting after a hub outage. They use shells and the fake agent.

## Rules
- Keep the repository on the Ubuntu machine's native filesystem. If you use WSL2 on Windows, keep the
  checkout inside the WSL filesystem, not under `/mnt/c`.
- Run long agent sessions inside a persistent terminal session on Ubuntu so they survive disconnects.
- Each agent task uses its own worktree: `../agora-worktrees/<task-slug>` (see `AGENTS.md`).

## Dogfooding
From the Phase 3 exit on, this setup is exactly the product's scenario: a Windows client watching agents on
Ubuntu and macOS. Switch development of Agora itself to Agora as early as possible.

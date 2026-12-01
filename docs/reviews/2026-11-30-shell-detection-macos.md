# Shell detection on macOS (M8.7, ADR-0094)

On 2026-11-30 the `mac` node (0.3.47, Apple Silicon, macOS 27.2) ran each installed agent program by hand in a plain Shell agent:
`agora agent start shell` in a scratch git folder, the program typed with `agora agent prompt`, then its own quit command. Nobody
watched the terminal, so this also covers the 10 s look at an unwatched Shell. The node's outgoing events (`data/events/events.log`)
and `agora events --json` showed what the node decided. Only the tools already installed and signed in on the Mac were used.

| Program typed | Kind it was marked as | State while it ran | After its quit command |
|---|---|---|---|
| `claude` (npm, file `claude.exe`) | `claude-code` | blocked (the folder trust question), as expected | mark ended, state back to unknown |
| `codex` | `codex` | idle, blocked, idle (the trust question, answered) | mark ended, codex gone |
| `wstack` | `wrongstack` | stayed unknown: **failure** (below) | `/exit` left the launcher menu |
| `wstack --skip --tui` | `wrongstack` | stayed unknown: **failure** (below) | mark ended |
| `opencode` | `opencode-acp` (its ACP program) | stayed unknown (the kind has no screen rules) | mark ended |

## WrongStack 1.7 was not read at all (fixed)

WrongStack 1.7.31 moved its version out of the frame header: the box is now `╭─ ◆ WRONGSTACK ─── idle ─╮`, and the version sits
on its own line above it. Every wrongstack screen rule expected `WRONGSTACK v1.5.3 … idle ─╮`, so no rule matched: no state for a
wrongstack agent, whether it was started as the kind or by hand (`agora agent explain` decided "none" on fresh 1.7.31 screens).
Started by hand without the kind's `--skip`, it also first asks "Continue anyway? [Y/n/q]" in a folder with no project manifest,
which waits for an answer and was not read as one.

Fixed as data in `manifests/agents/wrongstack.toml` (version 2026.11.30.1): the version in the header is optional in the four
header rules, and a `startup_question` rule reads that question as blocked. Its launcher menu is left alone: it starts the TUI by
itself after eight seconds. The fixtures gain 1.7.31 captures (`idle.screen`, `typed.screen`, `question.screen`, 120x40, taken in
`/Users/Shared`), while the 1.5.3 `answered`, `working` and `permission` screens still decide as before. The working spinner of
1.7.31 was not captured (it needs a real turn), so `title_spinner` keeps the 1.5.3 shape with the version made optional.

## opencode in a Shell has a mark but no state (recorded)

A kind with no `[process] names` is matched by its ACP program, so `opencode` typed in a Shell marks it `opencode-acp`. That kind
is structured (ACP) and has no screen rules, so the Shell then shows the kind and no state. Recorded in `follow-ups.md`; fixed by
t-572 (2026-12-01): `opencode-acp` now has screen rules from opencode 2.4.3's own screens.

## What the hub received

agora-ac read the `AgentRunsInside` events from producer `mac` in blackview's `hub.db` (read only): agent-52 `claude-code` then
cleared, agent-53 `codex` then cleared, agent-55 `opencode-acp` set and cleared twice, agent-56 `wrongstack` then cleared. agent-54
(plain `wstack`) was set and never cleared: its `/exit` landed on the launcher menu, so wrongstack was still running when the Shell
was stopped. That is expected, not a lost end. So each mark the node made reached the hub, and so did each end the node saw.

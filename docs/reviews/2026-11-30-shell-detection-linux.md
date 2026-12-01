# Shell detection on Linux (M8.7, ADR-0094)

On 2026-11-30 the `gmktec-ubuntu` node (0.3.47, Ubuntu 26.04, x86_64) ran each installed program whose kind has `[process] names`
by hand in a plain Shell agent: `agora agent start shell` in a scratch git folder, the program typed with `agora agent prompt`,
then its own quit command (Ctrl-C through `agora terminal attach` where it has none). Nobody watched the terminal except for
3-second attaches to read the screen. What the node decided came from its outgoing events (`data/events/events.log`:
`AgentRunsInside` and `AgentStateChanged`), and what the rules make of a screen from `agora agent explain` on the attach's bytes at
the terminal's real size (163x123). Only tools already installed and signed in on the machine were used.

| Program typed | Kind it was marked as | State while it ran | After its quit command |
|---|---|---|---|
| `claude` (2.1.332), first in its Shell | `claude-code` | blocked for 9 s at start, then idle at its prompt | mark ended, state back to unknown |
| `claude` again in the same Shell | `claude-code` | stayed unknown while its rules said idle: **failure** (below) | mark ended |
| `codex` (0.172.0), first in its Shell | `codex` | blocked (the folder trust question), idle once answered | mark ended, state back to unknown |
| `codex` again in the same Shell | `codex` | stayed unknown while its rules said idle: **failure** (below) | not run further |
| `wstack` (WrongStack 1.7.31) | `wrongstack` | stayed unknown: 0.3.47's rules predate 1.7 (fixed on main, below) | Ctrl-C, mark ended |
| `wrongstack --skip --tui` | `wrongstack` | stayed unknown: its provider screen (recorded, below) | Ctrl-C, mark ended |
| `gemini` (0.41.2) | no mark | the Shell's own (none) | Ctrl-C |

## The second program in a Shell was never read (fixed)

When the program in front ended, the node set the Shell's state to unknown as a fact of its own (`Origin::Node`, so
`StateSource::Reported`). A reported state wins over the screen until another report replaces it, and none comes for a Shell, so
every later program run by hand in that terminal got its mark but never a state: the second `claude` sat at its prompt for over two
minutes, and the second `codex` for 25 s, while `agora agent explain` decided idle on the same screens. The first program in a fresh
Shell was read because a new agent's state starts as the screen's.

Fixed in the supervisor: the mark's end now starts the screen again (`Agent::screen_starts_again`, the reset a new process gets)
and clears the timing gate, instead of reporting `Unknown`. The supervisor test of ADR-0094 runs the named program a second time and
waits for its blocked state; without the fix it times out.

## WrongStack 1.7 under 0.3.47's rules

0.3.47 carries the WrongStack rules from before 1.7, which read nothing on 1.7.31 (`agora agent explain wrongstack` decided "none"
on the "Continue anyway? [Y/n/q]" screen). The manifest on main (52dc1d60, from the macOS check) decides blocked on the same capture,
so it ships with the next release.

## WrongStack's provider screen has no rule (recorded)

On this machine WrongStack's saved model is gone ("Saved provider/model is no longer usable … choose a provider"), so both starts
end on a "Select a provider" list (`↑↓ scroll · Enter select · Esc clear · Ctrl+C quit`) that waits for a choice. No rule reads it,
on 0.3.47 or on main, so the Shell shows no state where "needs you" is right. Recorded in `follow-ups.md`; the machine's WrongStack
setup was left as it was. Fixed on 2026-12-01 (t-573): `wrongstack` rules `provider_select` and `setup_menu` (blocked), from screens of
WrongStack 1.7.31 captured with a throw-away home (`manifests/agents/fixtures/wrongstack/provider.screen`, `setup.screen`).

## gemini typed by hand gets no mark (as designed)

`registry-gemini` runs `npx --yes @google/gemini-cli@… --acp`, and `npx` is not a name a Shell is matched by (it starts any
package), so a `gemini` typed by hand is not recognised. That is the expected outcome for a registry kind launched through a package
runner, unlike `opencode-acp` on macOS, whose ACP program is `opencode` itself.

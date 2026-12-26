# WrongStack fixture sources

The two 80×24 screens for [#1296](https://github.com/ersinkoc/Agora/issues/1296)
come from a Linux PTY running WrongStack 1.8.16 on 18 December 2026.
They replace the reconstructions based on the reported 1.8.8 header.

With an empty temporary home and a scratch Git repository, run
`wstack --skip --tui --provider wrongstack-setup --model no-api-key --no-models-refresh --restricted`.
No account or model call was used.

- `idle_ready@80x24.screen` keeps the three composer rows from the last empty
  paint. Twenty blank rows put the header back on row 21.
- `typed@80x24.screen` adds the terminal's incremental repaint after typing
  `write the tests` without pressing Enter. The footer changes to `Enter send`.

The crops retain the terminal styling and cursor movements. They omit the
project path, side panel, status line and window title. Replaying the full
captures and the crops gave the same result. Both are idle. Only the first
accepts a new prompt, and the second must contain exactly the text above.

The three `refin*@80x24` screens come from WrongStack's main at 71869512cd (after 1.8.19), run on Linux on 22 December 2026 in a sandbox
with no network, an empty home, a scratch repository and a stand-in model (`wstack --skip --tui --provider vllm --model stub-model
--no-yolo`). Each is everything the terminal received up to that moment after `Run the command.` and Enter: the countdown, the rewrite,
and its failure (the stand-in answers every rewrite with text WrongStack refuses).

The `*_1824@*` screens and `typed@81x24`, `typed@82x24`, `typed@44x24`, `typed@32x24` and `typed@27x24` are written, not captured
(25 December 2026): the box is laid out as the drawing code inside WrongStack 1.8.24 does it (header, row, and the longest hint that
fits), read from the Linux program `~/.wrongstack/bin/wstack` 1.8.24. Its JavaScript is stored in UTF-16; search for `ComposerTopRail`,
`IDLE_DISCOVERY_HINTS` and `COMPOSER_HINTS`. The panes are 120, 80, 44, 32 and 27 columns wide; in the two widest the box leaves room for
the side panel. The lines above and below the box are made up. The start itself was captured since, see
below; these stay for the widths.

`idle_start_1824@80x24`, `panel_picker_1824@80x24`, `panel_picker_long_1824@80x40` and `settings_1824@80x40` are the text of real
screens (WrongStack 1.8.24 on macOS, 26 December 2026), from the box down, without their styling: an empty home, a scratch repository,
no network, the command line of the first section. The picker is `/panels` and Enter, in the short one after `goal`; Settings is
`/settings` and Enter. Both leave the empty box drawn above them and take the keys. The box's header has no version number there.
F1, F2, F4 to F7, F9, F10 and `?` put their panel in place of the box, so there is none to type into: `quoted_box_panel_1824@80x40` is
such a panel (`/fleet`) under an empty box quoted in the conversation (the quote is made up).

`swarm_tall_1824@80x40` is written from the drawing code (`FleetPanel`, `SwarmCard`), as it appears only while helpers run: at most three
rows of cards and two todos, 14 rows with its frame. It is not ready: the node reads the box from the last 12 rows, so what it typed there could not be
confirmed.

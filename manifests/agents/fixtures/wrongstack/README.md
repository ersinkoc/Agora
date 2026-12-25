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
the side panel. The lines above and below the box are made up. A capture of a real 1.8.24 start should replace them.

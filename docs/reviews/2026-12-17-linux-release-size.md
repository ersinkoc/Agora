# Linux release size, 17 December 2026

[ADR-0022](../adr/0022-performance-budgets.md) sets a 40,000,000-byte budget on Linux.
The existing release workflow uses the locked dependency graph and the
`release-lto` profile for the single binary. The profile inherits one codegen
unit and symbol stripping from `release`, and changes thin LTO to fat LTO.
The previous optimization level was 3 throughout. Panic unwinding is in use.
The node relies on recovering from panics in the holder and link renewal.

## Result

Keep the existing release profile. The smallest build tested with the TUI
at level 3 was 40,126,712 bytes, still 126,712 over budget. The two builds
under budget both optimize the TUI for size. In the two-package trial the
median board draw took 6.62% longer. The broader trial also changes the
rendering libraries and was not timed. No change to the budget is proposed
here. [ADR-0022](../adr/0022-performance-budgets.md) requires an explicit
decision to change it.

## Baseline

Linux x86_64, Rust 1.99.1. The first two columns are the installed release ELF files.
The third is a local build of `86d55e0f4` including the new font, with an explicit
target as in the release build. File lengths are before packaging. The sizes of
individual sections come from GNU `size -A`. These selected sections do not sum to
the file size.

| Bytes | 0.3.82 | 0.3.83 | Local |
| --- | ---: | ---: | ---: |
| File | 43,255,160 | 43,331,192 | 43,462,000 |
| .text | 34,083,184 | 34,143,472 | 34,142,512 |
| .rodata | 4,518,592 | 4,530,880 | 4,661,952 |
| .eh_frame | 2,366,104 | 2,368,904 | 2,368,696 |
| .gcc_except_table | 1,181,568 | 1,183,340 | 1,183,240 |
| .rela.dyn | 474,240 | 474,552 | 475,368 |

For attribution, build the web client with `npm run gen` and `npm run build`
in `apps/web`, then build at the repository root.

```sh
cargo build --locked --profile release-lto --target x86_64-unknown-linux-gnu -p agora \
  --config 'profile.release-lto.strip="none"'
bin=target/x86_64-unknown-linux-gnu/release-lto/agora
nm -S -n -C --defined-only "$bin" > symbols.txt
strip -o measured "$bin"
size -A measured
wc -c measured
```

The unstripped baseline was 54,198,520 bytes. The local baseline and exploratory
comparisons use GNU strip on a copy so the originals retain symbol names.
The shipped files already omit that information. To estimate where the code lives,
sum the sizes of text symbols (t/T), taking each address once and grouping by the
first namespace in its demangled name. After LTO, generics and inlining blur crate
boundaries. These numbers indicate scale and cannot predict savings by deletion.

| Leading namespace | Text bytes |
| --- | ---: |
| agora_node | 5,694,720 |
| core | 4,804,058 |
| agora_hub | 4,063,886 |
| prost | 2,721,374 |
| alloc | 2,330,187 |
| agora | 2,275,762 |
| agora_protocol | 1,661,675 |
| agora_tui | 1,056,043 |
| std | 1,009,039 |
| agora_adapters | 904,318 |

The 51 web files occupy 1,705,941 bytes of stored payload, measured from the
files named by the generated `web_files.rs`. That includes 123,077 bytes of
WOFF2 fonts. The web size check estimates 1,705,732 bytes with its own deflater.
Searching the local ELF for complete source files found 10 native locale files
(668,897 bytes), 10 manual pages (107,410 bytes), seven agent TOML manifests
(66,986 bytes) and no verbatim ADR. These are parts of the existing binary.
Dropping all web assets would still miss the budget.

## Release profile experiments

The rows are alternatives, each compared with the same baseline above.
The two- and ten-package trials and the `z` trials use symbol stripping
at link time. To repeat one on the original source, append a
`[profile.release-lto.package.NAME]` table per
listed package, substituting its Cargo name for `NAME`. Set `opt-level = "s"` unless specified otherwise
and `strip = true` in each. Build with the command above omitting the `--config`
argument and measure the binary directly.

| Packages (level `s` unless marked) | Bytes | Saved | Trade-off |
| --- | ---: | ---: | --- |
| `agora` and `agora-tui` | 39,198,584 | 4,263,416 | Under the limit, but board drawing slowed by 6.62%. |
| Those two plus 11 more | 39,086,832 | 4,375,168 | Only 111,752 more bytes saved for a wider set of changes, including parsing and client libraries. |
| `agora` alone | 40,660,848 | 2,801,152 | Fewer overrides, but still 660,848 bytes over. |
| `agora` and nine others, TUI at level 3 | 40,556,152 | 2,905,848 | Still 556,152 bytes over. |
| `agora` alone at `z` | 40,159,992 | 3,302,008 | Still 159,992 bytes over. |
| `agora` at `z`, nine others at `s` | 40,126,712 | 3,335,288 | Still 126,712 bytes over. |

The ten-package configuration targets the entry crate, desktop connection setup
(`agora-desktop-tunnel`), configuration and manifest handling (`toml`,
`toml_parser`, `toml_datetime`, `toml_writer`), certificate parsing and issuance
(`x509-parser`, `rcgen`) and GitHub requests (`ureq`, `ureq-proto`). The extra
packages at level `s` saved 104,696 bytes over the entry crate alone at level `s`. With the entry
crate at `z` they saved just 33,280 bytes. Both `z` trials and the ten-package
`s` trial stopped at the size check. No overrides were applied to the terminal
renderer, detection, protocol or frame distribution crates in those trials.

The thirteen-package trial also changed `agora-desktop-tunnel`, `agora-i18n`, `toml`,
`toml_parser`, `toml_datetime`, `ratatui`, `ratatui-core`, `ratatui-widgets`,
`x509-parser`, `rcgen` and `ureq`.

The two-package trial with only the optimization flags produced a 45,301,800-byte
ELF with a symbol table. On this toolchain, the package override selected
`-C strip=debuginfo`. Explicit `strip = true` restores `-C strip=symbols`.
The two-package link used `-C lto=fat`, one codegen unit and the two package overrides.
Its text section is 29,961,584 bytes. All features and web assets remain included.
That left 801,416 bytes of headroom on this Linux build.
Local `--release` and ordinary benchmark builds keep their previous settings.
The same release profile applies to Windows and macOS.

## Checks on the two-package build

The two-package candidate passed all 16 checks in
[the release smoke test](../fordevs/rc-smoke.md). For the relay comparison on
blackview, set `AGORA_PERF_BIN` to each binary in turn, use the same Chromium
and scratch setup, and run `PERF_KEYS=200 node scripts/perf-relay.mjs 12`.
The table gives medians across three runs per binary, alternating which ran first.
The four-pane test sent 24 MB total. The two-client measurements varied from
2.2 to 6.0 MB/s across runs, so that row gives little evidence of a speed change.

| Linux x86_64 | Baseline | Two packages |
| --- | ---: | ---: |
| Relay wire p95, ms | 1.20 | 1.20 |
| Screen text growth p95, ms | 18.70 | 18.60 |
| One pane, one client, MB/s | 17.3 | 17.2 |
| Four panes, one client, MB/s | 19.9 | 19.8 |
| Four panes, node CPU ms per MB | 31.7 | 30.8 |
| One pane, two clients, MB/s | 2.2 | 3.5 |
| One pane, four clients, MB/s | 2.7 | 2.6 |

For fanout run `node scripts/perf-hub-fanout.mjs --bin "$bin" --rows 2` with
`AGORA_FANOUT_HUB_CPUS=2,4`, `AGORA_FANOUT_PRODUCER_CPUS=6`,
`AGORA_FANOUT_READER_CPUS=8,10` and `AGORA_FANOUT_MAIN_CPUS=0`.
Two paired runs offered 78,000 events each to 50 windows with 2,000 cards.
The baseline applied 5,194 events/s both times. The candidate applied 5,193
and 5,192 events/s. All 50 windows agreed in all four runs with zero drops.

The release profile also affects the CLI's terminal holder. The relay test starts the
normal local node with its holder setup and measures the end-to-end response. Its
node CPU figure covers only the node process. These samples do not measure native
clients on other platforms or the direct terminal path.
Screen text growth includes the browser's frame schedule and remains above
16 ms on both builds. The nominal limit for a local keystroke uses a different path.

## Native build checks

On Windows x86_64 MSVC, agent-134 applied the same two package settings to
`9fbc7fe2f` and ran `cargo build --locked --profile release-lto -p agora`
with Rust 1.99.1. The build completed without warnings. The executable reported
version 0.3.83 and passed `status` with a temporary node configuration.
This 43,996,160-byte build omitted the web client. It checks compatibility
only. The size budget above applies to Linux with the client embedded.

On macOS arm64, agent-1 repeated the build on `ba50a6bd3` with the two settings.
The executable was 31,640,864 bytes without the web client. It reported version
0.3.83 and returned success for `status` in an unconfigured temporary home.
Neither native check included a baseline build for a size comparison.

## Why the two-package candidate was rejected

A separate TUI draw test exposed a regression that the browser checks missed.
On blackview, use a temporary copy of the `agora-tui` board test
`compact_board_uses_assignment_metadata_and_expands_only_the_selected_cards_held_files`
at `2aef82f92`. Keep its fixture and replace the assertions with repeated
`Terminal::draw` calls to `draw_board` on a 200 × 60 Ratatui `TestBackend`.
Cycle through the cards starting at the selected card, passing the board
through `std::hint::black_box`. Build the library test with the locked
`release-lto` profile and the Linux target above, with and without the two
overrides. Run each executable alone on CPU 4 with one test thread, warm up
100 frames and time 2,000 more per run. Reverse the order for the middle pair.

| Microseconds per frame | Pair 1 | Pair 2 | Pair 3 | Median |
| --- | ---: | ---: | ---: | ---: |
| Original | 192.432 | 200.878 | 202.398 | 200.878 |
| Two packages | 214.185 | 214.107 | 215.634 | 214.185 |

The median rose 6.62%, above the 3% tolerance. Keep `agora-tui` at level 3.

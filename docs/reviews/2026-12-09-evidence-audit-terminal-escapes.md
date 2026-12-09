# Evidence audit: the terminal escape sequences an agent writes (t-5244)

2026-12-09, blackview (agent-202), on main 08f8827be. Method: the evidence-audit round of M1.5. A finding needs a red proof against a
cited contract. Finding ids F2570–F2579.

**Result: three findings, all fixed.**
- F2570: the web terminal's link address box cut a long host off at the side.
- F2571: the box showed the program's own spelling of the link while a click opened the address as the browser reads it.
- F2572: `agora terminal attach` passed a program's control strings (the clipboard, the title, links, DCS) to the person's own
  terminal.

Every other path below held.

## Contracts read

- `docs/ux/terminal-fidelity.md`: the OSC 8 row ("the address is shown at the terminal's bottom edge while the pointer is over a
  link"), the OSC 52 policy, "Nobody owns the answers to terminal queries", and the terminal's own replies with the typing grant
  (t-679).
- ADR-0100 with Amendment A (the repaint and the history replay), and ADR-0022 (input outranks output, the memory per terminal).
- The threat model's T46 (the terminal client), T106 (OSC 52 in the window), and the untrusted-text rows of t-832 and t-5210.
- t-832 F2250 (e8b41bf4b): a program's control strings never reach the person's terminal. agent-204 ruled the rule covers every
  client that attaches (F2572).
- F2540's ruling (t-5210): a link says where it goes, as a terminal's does.

## The paths probed

| Path | Question | What holds, or the finding |
|---|---|---|
| `agora-vt/src/alacritty.rs` `Listener` | Does the node's emulator type replies (DSR, DA, DECRQSS, colours, XTGETTCAP) into the program? | No. It keeps only the title; `PtyWrite` is dropped. The program gets its answers from a window (below). |
| `apps/web/src/terminal/replies.ts`, `TerminalView.tsx` | Can a query make a window type text into the agent? | Only xterm.js's own fixed-form answers (focus, DA1–3, DSR and CPR, keyboard flags, DECRQM, window size, colour reports, DECRQSS and XTVERSION) count as replies. Without a typing grant they are refused and dropped, and no question is raised. The title report (`CSI 21 t`) is never answered: `renderer.ts` turns on no `windowOptions`. Two windows answer twice and none answers when no window is open: the recorded gap "Nobody owns the answers", not a new finding. |
| `apps/web/src/terminal/clipboard.ts`, `renderer.ts` (OSC 52) | Write or read the clipboard? | Only an offer card, copied on Copy; a read (`?`) is never answered (T106). Not probed again. |
| `apps/web/src/terminal/links.ts`, `renderer.ts` `hoverLink`, `app.css` `.terminal-link` (OSC 8 and plain addresses) | Does the address shown say where a click goes? | **F2570, F2571** (below). The schemes held: http(s) only, no credentials, `noopener,noreferrer`, at most 2048 characters. |
| OSC 0/2 titles | Where does a title show? | The node publishes no title event (no `TerminalTitleChanged` producer). The window does not draw xterm's title. The terminal client draws it escaped and cut (T46). |
| Bracketed paste (web `paste.ts`, TUI `termio.rs`) | Can a program end a paste, or have `ESC[201~` typed into one? | No. Every escape is removed from a paste. A paste with a line break while the program has 2004 off needs an explicit Paste (T106, T46). Not probed again. |
| `crates/agora-tui/src/pane.rs` (the console pane) | Does an agent byte reach the person's terminal? | No. Cells are drawn as characters, and a control character (C0 and C1, `char::is_control`) as a blank. A program's U+009D … U+009C, stored by the emulator as printable cells, draws as blanks. |
| `crates/agora/src/tuicmd/plain.rs` (the terminal client's plain attach) | The same | Text and CSI only, on the repaint and the output (F2250). |
| `crates/agora/src/main.rs` `terminal_attach` (`agora terminal attach`) | The same | **F2572** (below). |
| `agora-node/src/terminal.rs` `Repaint`, `history.rs` (ADR-0100, t-4606, t-5171) | Can a hostile screen make the repaint emit what the program never wrote? | No. Both are made from the emulator's cells and its tracked modes, numbers and the program's printed characters; nothing is copied from the output. A printed C1 character is re-emitted as the character it was: the program's raw output already carried it to the same windows, and both attaches drop it. |
| `agora-vt` `advance_bounded` (OSC), the backend's DCS and synchronized-update handling | Endless or huge OSC/DCS | Bounded: an OSC payload past 1024 bytes is not given to the parser, DCS is not buffered, and a synchronized update has its own size and time limits (F702, G003). xterm.js caps OSC/DCS payloads itself. The terminal client uses the same `agora-vt`. Not probed again. |

## Findings

### F2572: `agora terminal attach` passed a program's control strings to the person's terminal

- **Type and severity:** input-handling, Medium. A program, or a file it prints, could set the person's clipboard, title and links
  while they were attached.
- **Location:** `crates/agora/src/main.rs` `terminal_attach`. It wrote the repaint and every output chunk straight to stdout.
- **Contract:** F2250's rule. agent-204 ruled that it covers every client that attaches.
- **Reachability:** any program in the agent's terminal while a person runs `agora terminal attach` on the node.
- **Proof on main** (twice), `crates/agora/tests/cli.rs` `attach_keeps_a_programs_control_strings_from_the_users_terminal`, the shell
  printing OSC 52, OSC 0, OSC 8, a DCS and a C1 OSC:
  - output: `CONTROL OK`, then `ACTUAL: ["OSC 52", "OSC 0", "OSC 8", "DCS"] reached it`, then `PROBLEM CONFIRMED`;
  - exit 101.
  - The C1 form did not reach the terminal even before.
- **Fix:** the terminal client's `StringFilter`, carried across frames, on the repaint and on the output. `HostKeyboard` reads what
  the terminal is given.
- **Regression test:** the proof is kept as the test (red above). After the fix it passed 3 of 3 with `PROBLEM NOT REPRODUCED`, and
  `cli.rs` passed 46/46.

### F2570: the link address box cut a long host off at the side

### F2571: the box showed the program's spelling, and a click opened another reading of it

- **Type and severity:** input-handling, Medium. A link could pass for a site it is not: the person sees one address, and a click
  opens another in a new tab.
- **Location:**
  - `apps/web/src/design/app.css` `.terminal-link`, which used `truncate`;
  - `apps/web/src/terminal/renderer.ts` `hoverLink`, which showed the raw OSC 8 address, while `openLink` opens `safeLink(uri)`, that
    is `new URL(uri).href`.
- **Contract:** terminal-fidelity.md's OSC 8 row, and F2540's ruling.
- **Reachability:** any program in the agent's terminal prints an OSC 8 link; a person points at it and Ctrl+clicks.
- **Proof on main** (`.temp_files/prove_F2570_F2571_link_shown.mjs`): a real browser, a disposable hub and node, a raw PTY printing
  OSC 8, the window 760 px wide. Twice in Chromium, once in WebKit, each time `CONTROL OK`, then `PROBLEM CONFIRMED`, exit 1:
  - `https://evil.test\@bank.example/login` was shown as written, while the click opened `https://evil.test/@bank.example/login`
    (a `\` is a `/` to the URL parser, so the host is evil.test);
  - `https://bаnk.example/login`, with a Cyrillic а, was shown as "bank.example", while the click opened
    `https://xn--bnk-6cd.example/login`;
  - a 108-character address ending in `.evil.test` was cut off: its scrollWidth was 789 against a clientWidth of 722.
- **Fix:**
  - The box shows the address a click opens, `safeLink(uri)`; a link that opens nothing shows none.
  - The box wraps anywhere instead of truncating (`whitespace-normal`, `[overflow-wrap:anywhere]`). It is clamped at eight lines,
    so a very long path's end can be clamped, but never the host above it.
  - The class is shared with the conversation's link hint (F2540), which wraps too (agent-204).
- **Regression tests:**
  - `scripts/e2e-terminal-links.mjs` checks the three spoofs at 760 px: the address shown equals the address opened, and is not cut
    off. It failed on main's bundle and passes in Chromium and WebKit.
  - `homeTerminalPalette.test.tsx` checks that the rule wraps and never truncates. It failed on main's CSS and passes.
- **Verifier:** the proof printed `PROBLEM NOT REPRODUCED` 3 of 3 in Chromium and once in WebKit.

## Boundaries

- Windows and macOS attaches were not run. The filter and `terminal_attach` are the same code on every OS.
- `agora terminal attach` was proved through a pty with `sh` printing the strings. A real outer terminal's reaction (the
  clipboard actually set) was not observed: it only follows once the bytes arrive, and they no longer do.
- The C1 OSC in the attach proof (`printf '\302\235…'`) did not reach the outer terminal on main either; why was not determined
  (the shell's `printf` may not have written it as given). The fixed filter drops the C1 forms (F2250's tests).

# Evidence audit: untrusted text in the web window (t-5210)

Date: 2026-12-09. Baseline: `98b571397`. Roadmap: M1.5, review debt. Machine: blackview, Linux. Engines: Chromium and WebKit
(Playwright's builds; WebKit stands in for the desktop app's webview on macOS and Linux). Finding IDs F2540–F2549 were reserved;
one was needed.

**Result: one finding, fixed (F2540).** A link in a conversation could name one address and open another. It now says where it goes, as
a terminal's link does, and words that name another host give way to the address the link opens. Every other path in the table held:
no text an agent, another machine or a file controls ran script, navigated or opened a window, or reached the page as a raw invisible
or direction-changing character, and the sizes are bounded before they reach the window.

## Scope

Every place `apps/web` draws text an agent, another machine or a file controls:

- the conversation (`ChatEntry.tsx`, `PromptBox.tsx`, `EarlierChat.tsx`, `net/markdown.ts`), Team chat (`TeamChat.tsx`), task text,
  notices and the activity line (`net/activity.ts`, t-4699);
- agent and machine names (`net/view.ts`, `net/fleet.ts`), plugin marks (t-5146's record covers plugins);
- the file and diff views (`FilesView.tsx`, `ChangesView.tsx`, `highlight/`, `net/highlight.ts`), the three places that write HTML;
- links and addresses that become clickable (`terminal/links.ts`, `ProjectGitHub.tsx`, `AgentsSettings.tsx`, `net/registryCatalog.ts`),
  preview addresses (`net/preview.ts`, `PreviewPane.tsx`), the window's own routes (`App.tsx`, `net/session.ts`, `phone/nav.ts`);
- the policy the hub serves the window (`crates/agora-hub/src/web.rs` `APP_CSP`).

Not repeated: the 2026-11-09 review of the web client (no HTML sink, token handling), t-5146's plugin record, and the markdown reader's
pattern costs (F2080, F2082).

## Contracts

- AGENTS.md, "Mesh messages are untrusted data"; the threat model's T4, T44, T46, T49, T51, T52, T60 and T65 rows.
- ADR-0024: nothing in the window passes for something else; `docs/ux/main-window.md` (agent text is drawn as text; links only for
  http(s)); `docs/ux/review.md` (hidden and direction-changing characters are drawn as escapes).
- `docs/ux/terminal-fidelity.md`: a link's address is shown while the pointer is over it. agent-204 ruled that a conversation's links
  keep the same rule (F2540).
- The hub's `APP_CSP`.

## Method

- **Reading first, then proofs.** Each sink was found by reading (`dangerouslySetInnerHTML`, `href`, `src`, `window.open`,
  `location`), then probed.
- **vitest proofs** (jsdom, in the ignored `.temp_files/` of the export):
  - P1 `probe_t5210_p1_highlighter.test.ts`: 14 hostile inputs in all 27 languages through the highlighter, `splitHighlighted` and
    `markRanges` at every offset and length 1 to 3. The inputs: HTML, SVG, CDATA, entities written out, a `</span>` breakout, a
    markdown fence.
  - P2 `probe_t5210_p2_markdown_size.test.ts`: 23 hostile shapes of 1 MB through the markdown reader.
  - F2540 `prove_F2540_link_text.test.ts` and `verify_F2540_link_text.test.ts`.
- **The window proof** `probe_t5210_window.mjs`: a disposable hub and node from a debug build in their own `AGORA_HOME`
  (`scripts/browser-harness.mjs`), only `agora-fake-agent` (its ACP mode echoes what it is sent, so the agent's reply is the hostile
  text), run in Chromium and WebKit. In the chat, five hostile messages:
  - HTML and SVG with handlers;
  - a highlighted code block that tries to break out;
  - `javascript:`, `data:`, `vbscript:` and `file:` links;
  - a link whose words name another host;
  - U+202E, U+200B and U+2066.

  In the Files and Changes views, a committed file with HTML in its content and U+202E in its name, then changed. The proof watches
  for script (a `window.__xss` flag), CSP reports, popups, navigation away from the hub, and raw U+202E, U+200B and U+2066 in the
  page's text, titles and labels.

## Results

| # | Question | Path probed | Result | Evidence |
|---|---|---|---|---|
| 1a | Can a crafted message, file or name run script? | the three HTML sinks: a file (`FilesView`), a diff line (`ChangesView`), a reply's code block (`ChatEntry`) | Held: highlight.js escapes `& < > " '`, `splitHighlighted` reopens only `<span class>` tags, `markRanges` adds only `<mark class>` with the window's own class. Every element is `span` or `mark` with a `class` and nothing else; the text round-trips | P1 (both runs `CONTROL OK`, `PROBLEM NOT REPRODUCED`); window proof |
| 1b | | a reply's HTML, SVG and markdown (headings, lists, tables, quotes, links) | Held: `net/markdown.ts` makes blocks the window draws as React text; no HTML is produced or passed through | `markdown.test.ts`; window proof |
| 1c | | the hub's policy behind it | `default-src 'self'` (no inline or outside script), `frame-ancestors 'none'`. `base-uri`, `form-action` and `object-src` are not set; they would matter only with an HTML sink, and there is none (observation) | `web.rs` `APP_CSP` |
| 2a | Can it make the window navigate or open something without a click whose target the person can see? | `[x](javascript:…)`, `data:`, `vbscript:`, `file:`, credentials, mixed case | Held: only http(s) without credentials becomes a link (`safeLink`); the rest stays text | `markdown.test.ts`, `links.test.ts`; window proof |
| 2b | | **a link whose words name another address** (`[https://github.com/…](https://evil.example/)`) | **F2540, fixed**: see below | `prove_F2540`, `markdown.test.ts`, `chatLinkHint.test.tsx`; window proof |
| 2c | | a terminal's links (OSC 8 and plain addresses) | Held: http(s) only, `noopener`, the address shown while the pointer is over it | `links.test.ts`, terminal-fidelity.md |
| 2d | | addresses built from data: GitHub (`repositoryUrl`), the registry's repository, website and licence, machine and agent routes | Held: GitHub from a checked `owner/name`; the registry's addresses `https` only (converter and `safeLink`); routes `encodeURIComponent` | code; `registry_convert.rs` tests |
| 2e | | a preview's address (`preview_suggest`, `entryUrl`) | Held: the hub's host name and the forward's port, the ticket encoded; an agent's suggestion opens nothing until the person does | `net/preview.ts`; T48 |
| 2f | | a link to the hub's own pages (`#code=`, `#/approvals/…`, `#/agent/…`) | Held: routes only navigate. `#code=` signs in only with a code this hub issued, into the tab it opens. An approval page still waits for Allow after T44's delay | `App.tsx`, `net/session.ts`, `phone/nav.ts` |
| 3a | Can text look like the window's own controls? | an approval's option names (ADR-0101) | Held: the buttons use the window's own words by kind; the agent's own name for an option is quoted as text under them | `AllowAlways.tsx`; T51, T60 |
| 3b | | invisible and direction-changing characters in replies, names, paths, task text, Team chat, the activity line | Held: drawn as `\u{…}` escapes (`visible`, `visibleText`), emoji sequences kept | window proof (no raw U+202E, U+200B or U+2066 reached the page); the `*Hidden.test.tsx` suites |
| 3c | | a theme catalog's names, shared items' names, workspace folders | Held: refused at the hub (themes.md: no control, format or direction-changing character), `<bdi>`, and folders the node itself named | code |
| 4a | Is the length bounded where it is shown? | a reply, a call's output, a thought, a plan | Held: the node caps an entry at 16 KiB, output 16 KiB, thought 8 KiB, the ring 256 KiB and 500 entries (`chat/mod.rs`); the reader is linear on 23 hostile 1 MB shapes (worst 0.5 s on 1 MB of table rows) | P2; T49 |
| 4b | | Team chat, mesh messages, task titles, the activity line | Held: a post 4096 bytes and 20 kept (`team_chat.rs`), the broker's `max_body_bytes`, a title 512 bytes (`dispatch.rs`), the activity's own caps | code |
| 4c | | highlighting a large file or diff | Held: 128 KiB per file, 512 KiB per diff, in 400-line tasks; larger is plain text | `useHighlight.ts` |

## F2540: a conversation's link could name one address and open another

- **Type, severity:** input-handling; medium. A reply is an agent's or a model's words, and the desktop app has no status bar. So
  `[https://github.com/agora/agora](https://evil.example/steal)` read as GitHub and opened the other site in the person's browser, with
  nothing to say so.
- **Location:** `apps/web/src/net/markdown.ts` `inlines` (the link's words as written); `ChatEntry.tsx` `Inlines` (no title, no hint).
- **Proof on the unchanged code** (twice): `CONTROL OK`, then `ACTUAL: text "https://github.com/agora/agora", opens
  "https://evil.example/steal"`, `PROBLEM CONFIRMED`, exit 1.
- **Fix:**
  - `linkText` draws the address a link opens when its words read as an address and name another host. Reads as an address: a scheme,
    `www.`, or a host name with a dot at their start, a port or an IP address included. A file's own name such as `README.md` and a
    path that starts with a folder such as `src/main.rs` stay as written (agent-204).
  - `LinkHint.tsx` shows the address a link opens at the conversation's bottom edge, in the terminal's link hint, while the pointer is
    over it or it has the keyboard's focus. It also becomes the link's tooltip. Both the live conversation and an earlier one show it.
- **Regression tests, red first:**
  - `markdown.test.ts`, "draws the address a link opens where its words name another host": schemes, hosts, `www.`, IP, `localhost`,
    a port, case, punycode, file names and paths;
  - `chatLinkHint.test.tsx`: the words, the tooltip, hover, focus and blur, in `PromptBox` and in `EarlierChat`.
- **Verifier:** `FIX VERIFIED` 3 of 3. Its edges: a port on the same host, IDN and punycode, a trailing dot, a bare address with
  closing punctuation, a link inside code, `javascript:`. The proof now prints `PROBLEM NOT REPRODUCED`.

## Observations, not findings

- The window's policy has no `base-uri`, `form-action` or `object-src 'none'` (1c). With no HTML sink they add nothing today. They
  are cheap hardening if one ever appears. Since t-5245 the window's policy sets all three to `'none'`.

## Boundaries

- The window proof runs a debug build of `agora` from earlier the same day, older than the baseline. The window under test was built
  from the baseline plus the fix.
- The desktop app's webviews were not run; Playwright's WebKit stands in for the macOS and Linux engine.
- Model-written text was replaced by `agora-fake-agent`'s echo; terminal agents' screens were not probed (T46 covers the terminal
  client).

## Validation

- **P1** (vitest, jsdom), unchanged between runs: twice `CONTROL OK`, `EXPECTED: 0 problems`, `ACTUAL: 0 problems`,
  `PROBLEM NOT REPRODUCED`. Each run then went past vitest's default 5 s test limit, a harness timeout after the result was printed,
  not a finding.
- **P2:** 23 shapes of 1 MB, from 4 ms to 496 ms each, linear.
- **F2540:**
  - the proof `CONTROL OK`, `PROBLEM CONFIRMED`, exit 1, twice before the fix; `PROBLEM NOT REPRODUCED` after it;
  - the verifier `FIX VERIFIED` 3 of 3;
  - `markdown.test.ts` and `chatLinkHint.test.tsx` failed before the fix (the link's words, then its title and hint) and pass after it.
- **The window proof**, four runs on the fixed window, each `CONTROL OK`, `PROBLEM NOT REPRODUCED`, exit 0: Chromium twice (light,
  dark) and WebKit twice (light, dark). In each run:
  - no `window.__xss`, no popup, no navigation away, no raw U+202E, U+200B or U+2066 in the chat, Files or Changes views;
  - only `span` elements in highlighted code;
  - the spoofing link read as `https://evil.example/steal` and showed it under the pointer.

  The shots are on blackview in `~/.cache/agt197-parked/t5210-shots/`.
- **Gates:**
  - web typecheck; vitest 448 files, 4182 tests (on the final tree, with the file-name cases);
  - `vite build`; `scripts/check-docs.sh`; `scripts/check-case.sh`; `git diff --check`;
  - the visual regression in the pinned container: 26 of 26 at 0 px (no baseline shows a conversation link).

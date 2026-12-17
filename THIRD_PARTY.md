# Third-party data and code

| Component | Use | License | Source |
| --- | --- | --- | --- |
| Three.js | WebGL renderer and camera controls for the optional 3D Office | MIT, Copyright © 2010–2026 three.js authors | https://github.com/mrdoob/three.js |
| Lucide | The window's line icons, vendored as element data (no package) in `apps/web/src/components/iconSet.ts` by `scripts/vendor-icons.mjs` (t-3703) | ISC, Copyright (c) 2026 Lucide Icons and Contributors; the icons Lucide took from Feather: MIT, Copyright (c) 2013-present Cole Bemis | https://github.com/lucide-icons/lucide |
| Inter | The window's UI font: Inter Variable 4.1 (its weight axis, the optical size fixed at the text default), in two subsets, Latin with the locales' symbols and Latin Extended, made from the release by `scripts/vendor-font.sh` and vendored as woff2 files (no package) in `apps/web/src/design/fonts/` with the licence beside them (ADR-0024 Amendment B, t-10263) | SIL Open Font License 1.1, Copyright 2016 The Inter Project Authors | https://github.com/rsms/inter |
| Tabler Icons | The window's second icon set `rounded` (outline icons), vendored as element data (no package) in `apps/web/src/components/iconSetRounded.ts` by `scripts/vendor-icons.mjs` (ADR-0113, t-6699) | MIT, Copyright (c) 2020-2026 Paweł Kuna | https://github.com/tabler/tabler-icons |
| models.dev | Model metadata and per-token prices (ADR-0021); a trimmed snapshot is embedded in the hub (`crates/agora-hub/data/prices.json`) | MIT | https://github.com/sst/models.dev |
| Catppuccin palette | Colour values of Catppuccin Mocha in the starter theme `apps/web/src/themes/starter/catppuccin-mocha.json` | MIT, Copyright (c) 2021 Catppuccin | https://github.com/catppuccin/palette |
| Dracula | Colour values of Dracula (its palette, and its terminal colours from the official Alacritty port) in `apps/web/src/themes/starter/dracula.json` | MIT, Copyright (c) 2023 Dracula Theme (`dracula-theme`), Copyright (c) 2018 Dracula Theme (`alacritty`) | https://github.com/dracula/dracula-theme, https://github.com/dracula/alacritty |
| Gruvbox | Colour values of Gruvbox dark and light (the palette in `colors/gruvbox.vim`, the same in both repositories) in `apps/web/src/themes/starter/gruvbox.json` | MIT (the original has no LICENSE file: its README and package.json say MIT/X11; the community repository's LICENSE: MIT, Copyright (c) 2018 Pavel Pertsev) | https://github.com/morhetz/gruvbox, https://github.com/gruvbox-community/gruvbox |
| Rosé Pine palette | Colour values of Rosé Pine (main) in `apps/web/src/themes/starter/rose-pine.json` | MIT, Copyright (c) mvllow | https://github.com/rose-pine/rose-pine-palette |
| Tokyo Night (Neovim) | Colour values of Tokyo Night (the Night style, from its generated `extras/lua/tokyonight_night.lua`) in `apps/web/src/themes/starter/tokyo-night.json` | Apache-2.0, by Folke Lemaitre (the LICENSE names no copyright line; the generated extras say MIT) | https://github.com/folke/tokyonight.nvim |

**The web client's runtime packages** (`apps/web/package.json` `dependencies`, exact pins from `apps/web/package-lock.json`; ADR-0036). The
build-time packages (`tailwindcss`, `vite`, `typescript`, `vitest`, the type packages and the rest of `devDependencies`) ship nothing in
the window. Every package the window's build can include, direct or indirect (43 in the lock file), is under MIT, BSD-3-Clause,
Apache-2.0 or 0BSD (`tslib`, which the Radix packages' helpers use): `scripts/check-web-licenses.mjs`, run in the web gate, fails on any
other licence.

| Package | Version | License | Use | Source |
| --- | --- | --- | --- | --- |
| @fluent/bundle | 0.19.1 | Apache-2.0 | Fluent message formatting for the window's text (en, tr) | https://github.com/projectfluent/fluent.js |
| @radix-ui/react-dialog | 1.3.1 | MIT | Dialogs | https://github.com/radix-ui/primitives |
| @radix-ui/react-dismissable-layer | 1.2.1 | MIT | Dismissing the menu (`layout/Menu.tsx`) | https://github.com/radix-ui/primitives |
| @radix-ui/react-focus-scope | 1.3.1 | MIT | Focus in the menu (`layout/Menu.tsx`) | https://github.com/radix-ui/primitives |
| @xterm/addon-fit | 0.11.0 | MIT | A terminal addon (fit) | https://github.com/xtermjs/xterm.js |
| @xterm/addon-search | 0.16.0 | MIT | A terminal addon (search) | https://github.com/xtermjs/xterm.js |
| @xterm/addon-unicode11 | 0.9.0 | MIT | A terminal addon (unicode11) | https://github.com/xtermjs/xterm.js |
| @xterm/addon-web-links | 0.12.0 | MIT | A terminal addon (web-links) | https://github.com/xtermjs/xterm.js |
| @xterm/addon-webgl | 0.19.0 | MIT | A terminal addon (webgl) | https://github.com/xtermjs/xterm.js |
| @xterm/xterm | 6.0.0 | MIT | The terminal view | https://github.com/xtermjs/xterm.js |
| highlight.js | 11.12.0 | BSD-3-Clause | Syntax colours of a shown file (`highlight/hl.ts`, a lazy chunk) | https://github.com/highlightjs/highlight.js |
| protobufjs | 8.8.1 | BSD-3-Clause | The wire protocol's generated codecs | https://github.com/protobufjs/protobuf.js |
| react | 19.3.1 | MIT | The window | https://github.com/facebook/react |
| react-dom | 19.3.1 | MIT | The window | https://github.com/facebook/react |
| smol-toml | 1.9.1 | BSD-3-Clause | Reads a flow's TOML in the window (`flows/flowRead.ts`) | https://github.com/squirrelchat/smol-toml |
| three | 0.187.0 | MIT | The optional 3D Office (also listed above) | https://github.com/mrdoob/three.js |

Each package's licence text and copyright line stay with the package in the registry tarball and in `node_modules`; the built window carries no copy of them.

Rust dependencies are checked by `cargo deny` (`deny.toml` lists the licenses allowed in the dependency tree; the desktop shell has its own list in `apps/desktop/src-tauri/deny.toml`). JavaScript dependencies are pinned by `apps/web/package-lock.json`, listed above and checked by `scripts/check-web-licenses.mjs`. The project's own license is Apache-2.0 (`LICENSE`, ADR-0016); Apache-2.0 needs no `NOTICE` file, and this repository has none.

**Third-party starter themes** (`apps/web/src/themes/starter/`, `docs/ux/themes.md`) hold only colour values (hex) published by each
palette's project, placed in Agora's own theme format; no theme file of those projects is copied. The licences above allow this with
the notice kept: each project's copyright line is in the table, and the MIT licence text is:

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files
> (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge,
> publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do
> so, subject to the following conditions: The above copyright notice and this permission notice shall be included in all copies or
> substantial portions of the Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING
> BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
> OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

Tokyo Night's Apache-2.0 is the project's own licence (`LICENSE`); the repository has no `NOTICE` file to carry.

The other palettes listed as project-original in [Starter themes](docs/ux/themes.md#starter-themes) use this repository's Apache-2.0 licence.

**Lucide icons** (`apps/web/src/components/iconSet.ts`) are copied as path data with this notice kept. Lucide's ISC licence:

> Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted, provided that
> the above copyright notice and this permission notice appear in all copies. THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS
> ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE
> AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA
> OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR
> PERFORMANCE OF THIS SOFTWARE.

The icons Lucide derived from Feather (of those used here: check, chevron-down, chevron-right, arrow-up, arrow-right, clock, download,
lock, maximize, minimize-2, monitor, moon, plus, search, server, smartphone, square, trash-2, upload, x and others in Lucide's list) are
also under Feather's MIT licence, Copyright (c) 2013-present Cole Bemis, whose text is the MIT text above.

**Inter** (`apps/web/src/design/fonts/*.woff2`) is a subset of the released font (no glyph changed; Inter's licence names no Reserved Font Name, so the subset keeps the
name) under the SIL Open Font License 1.1, whose full text is `apps/web/src/design/fonts/OFL.txt` beside the files; the font is not
sold by itself.

**Tabler icons** (`apps/web/src/components/iconSetRounded.ts`) are copied as path data with this notice kept. Tabler Icons' MIT licence, Copyright (c) 2020-2026 Paweł Kuna: permission is hereby granted, free of charge, to any person obtaining a copy of the icons and associated files, to deal in them without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies, subject to the condition that this copyright notice and permission notice be included in all copies or substantial portions. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

# Web bundle measurements (t-9515, 2026-12-16)

Linux, production web sources at `a3710c2a3`. Run `npm run gen`, then `npm run build` in
`apps/web`. The [size check](../../scripts/check-web-size.mjs) measures JavaScript with gzip level 9 and
all of dist with the smaller of raw bytes and raw deflate level 9 per file. All figures below are bytes.

## What loads

The entry script is 191212. The initial English sign-in also imports tokens and the runtime, bringing its
static JavaScript to 202200. The size check attributes those two shared files to the window. Its window
figure of 730087 includes 15 files. With a session the union is 921299. Without a session the window is
prefetched in idle time after sign-in draws. Turkish adds 90325 on first use and waits for it before paint.
Routes and restored panes can request further chunks, including a terminal or the Office. These are static
import closures, so they exclude CSS, images and timing-dependent requests. The whole embedded dist is 1581914.

| JS chunk | Minified | gzip | Earliest use |
| --- | ---: | ---: | --- |
| windowMain | 1124212 | 320331 | Window |
| Office | 774199 | 203816 | On demand |
| index | 658484 | 191212 | Sign-in |
| TerminalView | 540775 | 141873 | On demand |
| teamActions | 1121435 | 101894 | Window |
| ProjectTeam | 336296 | 100736 | Window |
| web | 334945 | 90325 | Turkish |
| BoardView | 315120 | 88389 | Window |
| hl | 127613 | 43848 | On demand |
| kit | 123813 | 39699 | Window |
| view | 112276 | 36059 | Window |
| SetupFlow | 55817 | 16554 | On demand |
| tokens | 27060 | 10559 | Sign-in |
| flowRead | 19290 | 7076 | Window |
| PolishGallery | 18796 | 5942 | On demand |
| links | 14117 | 5569 | Window |
| grant | 13838 | 5487 | Window |
| Menu | 13273 | 5039 | Window |
| RoleBrief | 11996 | 4934 | Window |
| Specialists | 8559 | 3034 | On demand |
| iconSetRounded | 12343 | 2932 | On demand |
| approval | 6653 | 2319 | Window |
| KitGallery | 8002 | 2281 | On demand |
| SpecialistFlow | 5218 | 2264 | On demand |
| QrAddress | 3857 | 1853 | On demand |
| KeyBar | 4105 | 1707 | On demand |
| BoardReviewSwitch | 4608 | 1567 | Window |
| rolldown-runtime | 726 | 429 | Sign-in |

## Largest 15 modules by estimated compressed size

Run a second production build with `vite build --sourcemap hidden` outside the measured dist.
For each JS map, assign the span up to the next mapping (including line breaks) to its source.
Join the spans per source in generated order and gzip each separately at level 9. These estimates
cannot be added to recover chunk sizes. They lack the shared compression dictionary and unmapped
wrapper code. Inlined error strings are attributed to their consumer. CSS maps are excluded.

| Source | Chunk | Minified spans | gzip |
| --- | --- | ---: | ---: |
| `locales/tr/web.ftl?raw` | web | 334945 | 90325 |
| `src/gen/agora.js` | teamActions | 1064426 | 84451 |
| `locales/en/web.ftl?raw` | index | 313683 | 84145 |
| `three/build/three.module.js` | Office | 352093 | 83095 |
| `@xterm/xterm/lib/xterm.mjs` | TerminalView | 331283 | 82282 |
| `react-dom/cjs/react-dom-client.production.js` | index | 202920 | 62658 |
| `three/build/three.core.js` | Office | 210340 | 55304 |
| `src/net/errorText.ts` | ProjectTeam | 116852 | 33992 |
| `@xterm/addon-webgl/lib/addon-webgl.mjs` | TerminalView | 113722 | 30723 |
| `src/App.tsx` | windowMain | 57108 | 18000 |
| `src/net/view.ts` | view | 55539 | 16772 |
| `src/office/scene.ts` | Office | 43666 | 14737 |
| `src/office/Office.tsx` | Office | 39437 | 10263 |
| `src/components/BoardView.tsx` | BoardView | 31176 | 9893 |
| `@xterm/addon-search/lib/addon-search.mjs` | TerminalView | 32073 | 9713 |

## Ranked trials

1. **Remove a duplicate.** The build inlined English error messages at both the locale table
   lookup and the fallback. Read the fallback from the same object as the lookup, as `i18n.ts`
   does for window messages. The new build check failed on two copies before the change.
2. **Defer the theme converters.** The picker and editor still open immediately. Loading only
   the converters after a supported-size file is read saves 7374 window bytes at a cost of 234
   embedded bytes. The browser need not load the converters to refuse an oversized file.
3. **Check existing boundaries.** Office, flow setup (including the flow editor), specialist
   editing and the specialist warning already load on demand. Rounded icons are a 2932-byte
   optional choice. The default icon set and the alternative both have consumers.
4. **Avoid splits that grow the initial download or exceed a budget.** Deferring the entire
   theme editor after step 1 moves shared imports out of the entry script. Sign-in still loads
   203122 bytes through static imports. The window check reports 808418, over 761000, and dist
   grows by 4610. Deferring the plugin dialog body after step 2, keeping the safe-mode note and
   reload text available, adds 1878 session bytes and 5806 embedded bytes. Neither trial ships.
5. **Keep the existing decisions** on Gallery, Catalog and the early-event size bound in
   [the follow-ups](../backlog/follow-ups.md). Moving code to another file still embeds the file.

| Production build | Entry | Window | Session | Office | Embedded |
| --- | ---: | ---: | ---: | ---: | ---: |
| Baseline | 191212 | 730087 | 921299 | 203816 | 1581914 |
| One copy of error messages | 191215 | 719941 | 911156 | 203820 | 1571792 |
| Plus on-demand theme conversion | 191213 | 712567 | 903780 | 203815 | 1572026 |

## Verification and remaining headroom

The one-copy change (`43fb91dd2`) passed 5498 web tests. With the converter split
(`acce1aa06`), 5499 passed, including a failed module load. Both builds matched all 26 pinned
Docker screenshots. On a production build, Chromium and WebKit in both desktop themes and at
390 × 844 on a local test hub requested no converter on first load or when opening the editor.
Selecting the Harbour fixture requested it once and displayed all 16 palette colours.

Window gzip fell by 17520 and embedded size by 9888. With unchanged limits of 761000 and 1620000,
the respective figures are 93.6% and 97.0%. Getting strictly below 90% and 93% would require
another 27668 and 65427 bytes respectively. An exploratory build retaining 318 of 541 generated
decoders saved about 11 kB. It was deferred because a missed indirect call could break an incoming
message. The shipped builds keep all decoders.

# A sign-in entry of its own, and the window's first render (2026-12-12, t-6569)

The follow-up of [the protobuf note](2026-12-12-protobuf-first-load.md). There, the sign-in form was found to take 846 to 1023 ms to load
at 4× CPU, because `App.tsx` imports it with the whole window. The demo window's profile also put about 110 ms of JavaScript self time in
`src/shell/`. This note measures an entry that loads only the sign-in screen, its effect on the window's own first load, and what that
110 ms is. A prototype was built in an export to measure; nothing here is on `main`.

**Built** in t-6575: see [the sign-in screen is its own entry](../design/performance.md#the-sign-in-screen-is-its-own-entry-t-6575-2026-12-12).
Unlike the prototype, a `#code=` link is signed in on the entry's own screen too (one sign-in flow, `useSignInFlow`, for the entry and
for the window after a lock).

**Setup.** Main at 1dd788a04, gmktec-ubuntu, headless Chromium 156, 1440 × 900. Every load was cold, in a fresh browser context, served
from loopback gzip (as the hub serves it since t-6524) and `no-store`. The variants were interleaved round by round, and the figures
are medians. The load average was 16 to 25 (other agents' cargo runs), so read differences within a row. With `NET=20/40`, Chromium's
network was throttled to 20 Mbit/s and 40 ms.

## The prototype

- **`main.tsx`.** It loads the stylesheet and `initTheme()`, then reads `hubConnection()`, which is synchronous: the stored session.
  - With no session, and not `#/demo`, `#/gallery…` or a `#code=` link, it mounts a sign-in root.
  - Otherwise it does `import('./windowMain')`.
- **`signInMain.tsx`.** It holds `SignInPage`, `useSignInInfo`, `signIn` and `t`. On success it unmounts and imports the window.
- **`windowMain.tsx`.** The rest of today's `main.tsx`: the plugin store, the theme and name syncs, the desktop hooks, then `<App />`.

**The chunks** (bytes as built, raw and gzip):

| Chunk | Today | Prototype |
| --- | ---: | ---: |
| entry (`index-*.js`) | 4,526 kB / 1,070 kB | 1,375 kB / 399 kB |
| the window (`windowMain-*.js`) | in the entry | 1,741 kB / 503 kB |

The sign-in entry is still 1,375 kB, and 910 kB of it is locale text: both `web.ftl` files, with English twice (next section). Of the
rest, about 430 kB carries source maps: react-dom 207 kB, the agent icons 59 kB (pulled in through the kit's icon set), the themes
about 40 kB and Fluent 11 kB.

## English is in the entry chunk twice, on main too

`i18n.ts` uses the imported `webEn` twice: `SOURCES = { en: webEn, tr: webTr }` and `SOURCES[lang] ?? webEn`. Rolldown's minifier
inlines a `const` string at each use, so the built entry chunk carries the 302 kB English text twice. `grep` finds two copies of its
header in today's `index-*.js`.

Changing the fallback to `SOURCES[lang] ?? SOURCES.en`, and nothing else, takes the entry chunk from 4,526 to 4,223 kB raw and from 1,070
to 987 kB gzip (−83 kB), with one copy left. t-6517 rewrites `i18n.ts` to load only the chosen locale, so agent-226 has been told: a
source used twice there would copy it the same way.

## First load, today and with the prototype

| Page | Conditions | Today, ready / FCP | Prototype, ready / FCP | Difference, ready |
| --- | --- | ---: | ---: | ---: |
| Sign-in (`form`) | 4× CPU, loopback | 982 / 864 | 478 / 408 | −504 ms (−51%) |
| Sign-in | 4× CPU, 20 Mbit/s 40 ms | 1462 / 1340 | 730 / 664 | −732 ms (−50%) |
| Demo window (`#/demo`) | 4× CPU, loopback | 1389 / 1176 | 1194 / 1044 | −195 ms |
| Demo window | 4× CPU, 20 Mbit/s 40 ms | 1860 / 1664 | 1678 / 1512 | −182 ms |
| Demo window | 1× CPU, loopback | 413 / 388 | 335 / — | −78 ms |

There were 9 rounds a row on loopback at 4× and 7 for the others, and no page errors. The 1× prototype rows recorded no
first-contentful-paint entry, so that cell is empty.

**The window does not get slower: it got faster in every case,** though it now loads in two steps (the entry, then the window's
chunk). The likely reason is that Chromium compiles the two scripts in parallel, off the main thread, while the entry's modules run.
I didn't trace that further. At 20 Mbit/s the extra step costs less than it saves.

## The window's first render: what the 110 ms in `src/shell/` is

- **Where it lands.** A CPU profile of the demo window at 4× maps it to one function: `useTopFit`'s `measure` (`src/shell/topFit.ts`,
  130 ms self time, median of 5). It reads `getComputedStyle`, `scrollWidth` and `getBoundingClientRect` in a layout effect, which forces
  the page's first style and layout right then. The profiler books that native work to the function that forced it.
- **Removing the measure does not help.** A build with `measure` returning at once loaded in 1428 ms against 1448 ms, a difference
  within the noise. The browser must do that style and layout before the first paint anyway. **The 110 ms is the window's first style
  and layout, not the shell's JavaScript.**
- **What makes that first style costly** (a trace with Chromium's selector statistics, which slow it down):
  - The first full style pass styles 189 elements: 33 ms at 1×, 117 ms traced at 4×. The second styles the 472 elements the fleet adds
    (9 ms at 1×, normal).
  - The first pass follows the root element's `lang` and theme attributes and its colour scheme (`PlatformColorChange`), so it
    restyles the whole document.
  - Selector matching is only about 22 ms of all style time at 4×. The most costly selectors are Tailwind's `rtl:` variant (a long
    `:lang()` list) and the needs-you tint group, each under 2 ms.
  - The page has 489 elements, about 2,900 style rules (271 kB of CSS), 159 custom properties on the root and 24 `:has()` selectors.
- **Conclusion.** There is no single culprit to fix in the shell. Making the first style cheaper would mean less CSS or fewer root
  custom properties, for a gain well under the 110 ms. It is not worth a card before the cuts below.

## What a real sign-in entry has to carry

The prototype only drew the form. A real one also needs:
- **On the sign-in screen:**
  - the passkey button (`signInWithPasskey`);
  - the sign-in notices: refused, too many, busy;
  - the command palette, which App shows on the sign-in screen too, with its sign-in items;
  - the kept theme packs (`initKeptPacks`), so a person's own theme shows from the first frame.
- **Through the window path:** `#code=` links and the lock screen. A lock happens inside a loaded window, so neither changes.
- **The window's chunk, loaded early.** It should load in idle time once the form is drawn, so a sign-in shows the window at once.
- **The size budget.** `scripts/check-web-size.mjs` measures "the entry": it would then measure the sign-in entry, and the window's chunk
  needs a budget of its own.

## Recommendation

1. **Now, one line.** Stop the English copy, through `i18n.ts`'s fallback (−83 kB gzip, −303 kB raw). It belongs to t-6517's rewrite
   of the file, so agent-226 either has it or adds it there. If t-6517 lands without it, I can make it a commit of its own.
2. **Build the sign-in entry.** It halves the sign-in page's load at 4× (982 → 478 ms on loopback, 1462 → 730 ms at 20 Mbit/s), and the
   window loaded 78 to 195 ms faster in these runs. It touches `main.tsx`, a new sign-in root, and the size budgets. The parts listed
   above need care, and an e2e should cover a sign-in that then opens the window. With t-6517 the sign-in entry also loses the locale it
   does not show.
3. **Leave `useTopFit` as it is.** Its measure only forces the first style and layout earlier.
4. **No card yet for the first style.** The CSS and custom-property cost is real, but no single change in the shell removes it.

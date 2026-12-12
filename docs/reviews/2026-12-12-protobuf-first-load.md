# The protobuf code in the window's first load (2026-12-12, t-6563)

Card 3 of agent-226's ADR-0022 report ([performance.md](../design/performance.md), "Where the bytes are"): `src/gen/agora.js` is
1.19 MB of the entry chunk's minified JavaScript, and the full window is over the 1.5 s first-load budget with the CPU throttled 4×.
This note measures what the generated code costs at first load, what the first paint needs of it, and the options. No code changed.

**Setup.** Main at 2691c77f3 (protobufjs 8.8.1, `pbjs -t static-module` as `scripts/gen-ts.sh` runs it; Vite 8 with Rolldown's
minifier). gmktec-ubuntu, headless Chromium 156, 1440 × 900, a fresh browser context for every load (cold: no HTTP cache, no V8 code
cache), the builds served from loopback with `no-store`, the variants interleaved round by round, medians. The machine's load average
was 3 to 4 for the first set and 15 to 25 (other agents' cargo) for the second, so read differences within one row, not across rows.
The scripts are not committed (one-off measurements); they are described with each number.

## What it weighs

| | Bytes |
| --- | ---: |
| `src/gen/agora.js` as generated | 6,884,588 |
| minified alone | 1,202,715 |
| minified, gzip -9 | 99,067 |
| minified, brotli | 64,950 |
| whole entry chunk (`vite build`) | 4,540,720 raw, 1,070,770 gzip |

The code compresses 12:1, so over the wire it is about 6% of the entry chunk's gzip bytes, not 26 to 29%. Since t-6524 the hub sends
the entry chunk gzip and cached, so its cost is parsing, compiling and running it, not transferring it.

By part (minified, by removing each kind of function in turn): `decode` 47%, `encode` 36%, `create` 2%, and the rest (constructors,
prototype defaults, enums) about 15%. There are 580 top-level types: 528 messages and their enums.

## What the first paint needs

The window's wire roots (`net/live.ts`): it decodes `Welcome`, `Snapshot`, `PositionedEvent` (the event stream), `CommandResponse` and a
few frames of their own (`Ping`/`Pong`, `ChatSnapshot`/`ChatEntry`, `AgentActivity`, pairing), and it encodes `Subscribe` and
`CommandRequest`. Following every field type from those roots (over `pbjs -t json` of the same files, at top-level-type granularity):

| From | Types | Minified bytes |
| --- | ---: | ---: |
| the snapshot, the event stream and the handshake frames | 181 | about 385 kB (32%) |
| the same plus every enum (some modules read enums at import time) | 197 | about 390 kB |
| reached only through `CommandRequest` or `CommandResponse` | 377 | about 814 kB (64%) |
| reached from none of these roots | 34 | about 62 kB |

Of the 34 unreached types, most are frames the window decodes directly. The nine `Replica*` messages (`replica.proto`, the hub-to-hub
standby, about 21 kB) are used nowhere in `apps/web/src`.

## What it costs in time

**The module alone** (Rolldown bundles of one import each, ms from navigation to the module's last statement, 9 rounds):

| Bundle | Raw | 4× CPU | 1× CPU |
| --- | ---: | ---: | ---: |
| protobufjs's runtime only | 44 kB | 42 | 15 |
| the whole generated module | 1,247 kB | 140 | 58 |
| the first-paint part (181 types) | 432 kB | 66 | 28 |
| the rest, imported afterwards | 815 kB | +28 | +20 |

The generated code costs about 100 ms at 4× and 43 ms at 1×. It does not scale 4× with the CPU because Chromium compiles a module
script off the main thread while it streams, and throttling slows only the main thread.

**The whole window** (the same entry chunk, once as it is and once with `gen/agora.js` replaced by the first-paint part plus every
enum, as an upper bound for splitting; ms to the ready selector and to first contentful paint, 9 rounds; neither build had a page error):

| Page | Set | Whole module, ready / FCP | First-paint part, ready / FCP | Difference, ready |
| --- | --- | ---: | ---: | ---: |
| Demo window (`#/demo`, `.fleet-groups`) | load 3–4, 4× | 1328 / 1148 | 1282 / 1052 | −46 ms (3.5%) |
| Demo window | load 15–25, 4× | 1448 / 1232 | 1363 / 1144 | −85 ms (6%) |
| Demo window | load 15–25, 1× | 439 / 412 | 402 / 372 | −37 ms (8%) |
| Sign-in (`form`) | load 3–4, 4× | 986 / 872 | 846 / 740 | −140 ms (14%) |
| Sign-in | load 15–25, 4× | 1023 / 900 | 930 / 812 | −93 ms (9%) |

The entry chunk of the split build is 3,730 kB raw and 1,010 kB gzip (−811 kB, −61 kB).

**Where the rest of the demo window's first load goes** (a CPU profile and a trace of 5 loads at 4×, ready median 1032 ms, the
samples mapped back to source modules through the build's source map; self time, medians):
- **JavaScript:** react-dom 170 ms; `src/shell/` 110 ms; `@fluent/bundle` 60 ms and `src/i18n.ts` 22 ms; `src/net/` 55 ms;
  `src/components/` 55 ms; `src/themes/` 49 ms; `App.tsx` 20 ms; `gen/agora.js` 13 ms. "(program)", compiling and native work, is
  240 ms.
- **Main thread:** module evaluation 192 ms, layout 60 ms, style 50 ms, paint 14 ms.

The generated code is one of the smaller items. The window's own first render and the locale parsing weigh more.

## The event stream's decode

Every `Event` fixture in `schema/fixtures/` (78), each wrapped as the `PositionedEvent` the window decodes (8,233 bytes in all), was
decoded round after round in Node 24 for 2 s, with 5 runs after a warm-up and medians taken. The whole module decoded 280,000 to 304,000
events/s (29.5 to 32.1 MB/s), and the split module (first-paint part plus the rest imported beside it) decoded 286,000 to 296,000. These
are equal within the noise: the split moves the functions but does not change them.

## Options

**(a) Split the generated module.** `scripts/gen-ts.sh` writes two modules:
- **The first-paint part:** the types reached from a root list kept in the script, plus every enum.
- **The rest:** attaches its types to the same protobufjs root. The static code resolves a nested type through `$root` when it
  runs, so neither module needs to import the other's classes.
- `agora.d.ts` stays whole, so no type changes. The window imports the rest after its first paint, in idle time, or on first use.

Its effect and cost:
- **Gain:** 37 to 85 ms of the demo window's ready time and 93 to 140 ms of the sign-in page's, at 4×; 61 kB gzip off the entry
  chunk. The decode does not change.
- **Cost:** about 40 modules import `agora` as a value. Every use of a type from the rest must come after the import has resolved.
  Sending a command in `live.ts` is already asynchronous, so it can wait, and a command's answer arrives only after its request.
  The synchronous uses are the risk: the encodes that build signed bytes (`TeamGrantSet` and the like), the results decoded from
  `CommandOk`, and any module-scope use. A missed one fails only when it runs, so the split would need a test that loads every module
  with the rest absent, or a lint on value imports of rest types.

**(b) Reflection or table-driven code.** Two routes, neither recommended:
- **protobufjs's reflection:** it builds its encoders and decoders with `Function()` at run time (`protobufjs/src/util/codegen.js`).
  The window's policy (`APP_CSP`: `default-src 'self'`, no `'unsafe-eval'`) refuses that, and loosening the policy for it is not an
  option.
- **A table-driven runtime without eval:** protobuf-es v2, or a generator of our own. protobuf-es changes the message shapes the whole
  window is written against (plain objects, oneofs as `{ case, value }`). A generator of our own is new code on the hot path. Both
  would decode slower than the static code. I did not measure that, as no such build exists here, but it is the usual trade of an
  interpreter for generated code.

**(c) Other ways found:**
- **Drop `replica.proto` from the window's generation, as `adapter.proto` already is.** The window uses none of its nine messages: about
  21 kB minified off the entry chunk, under 2% of the generated code. It is one line in `scripts/gen-ts.sh`, with no runtime risk.
- **Generate only the direction the window uses.** Events and snapshots are only decoded and command bodies only encoded, and `encode`
  is 36% and `decode` 47% of the code. But the web tests encode events to feed the decoder, and some window code encodes messages it
  also decodes, so this needs a second, test-only module. A lot of upkeep for a share of the 37 to 140 ms. Not recommended now.
- **Load the window after the sign-in page.** `SignInPage` is imported by `App.tsx` with the whole window, so the sign-in page loads
  the whole 4.5 MB entry chunk to draw a form: 846 to 1023 ms at 4× in the runs above, against 42 ms for an empty module. Giving it a
  small entry of its own and loading the window lazily would cut far more from the sign-in page than any protobuf change. I did not
  measure it; it is a card of its own.
- **Fluent parsing** (60 + 22 ms at 4×) is t-6517's cut (load only the chosen locale), already in flight.

## Recommendation

1. **Now, small:** drop `replica.proto` from `scripts/gen-ts.sh` (about 21 kB, no risk).
2. **Not now:** don't split the generated module yet. The gain is real but modest for the window: 3.5 to 8% of ready time, which
   does not close the full window's gap to 1.5 s at 4×. It also brings a class of run-time failures that needs its own guard.
   Revisit it after the bigger items below if the window is still over budget. The measured gain and the decode's unchanged
   throughput are above.
3. **Measure next:** a sign-in entry of its own, and the window's first render (react-dom, `src/shell/`, module evaluation). That is
   where the 4× first load goes.
4. **Rule out:** reflection, because of the page policy, and a table-driven runtime, because of the API churn and decode speed.

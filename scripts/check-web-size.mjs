// The web window's size budgets (ADR-0022; docs/design/performance.md, "The web bundle's size"). After `vite build`, it measures
// apps/web/dist and fails when a size is over its budget:
// - the entry chunk (the `<script type="module">` of dist/index.html), gzip: every page downloads and parses it before its first
//   paint, and a browser with no session draws the sign-in screen from it alone (t-6575);
// - the window (assets/windowMain-*.js and the chunks it imports, the entry aside), gzip: loaded at once with a session, else in idle
//   time behind the sign-in screen;
// - a window opened with a session: the entry and the window together, everything before its first paint;
// - the 3D Office and its renderer together, gzip: Plan leaves the renderer out;
// - the whole dist as the binary embeds it (crates/agora/build.rs): each file raw deflate at level 9 where that is smaller, else raw.
// `npm run build` runs it last, so the web gate, local-ci, CI and release builds all check it. A change that must go past a budget
// raises it here and in performance.md, with the reason, in the same commit (ADR-0022: a budget changes by decision, not by drift).
//
//   node scripts/check-web-size.mjs [dist dir = apps/web/dist]
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deflateRawSync, gzipSync } from 'node:zlib';

/** Bytes (decimal units). Set 2026-12-12 (t-6516) from 0.3.69 + a day: entry 1.06 MB, Office 203 kB, dist 1.58 MB; the entry's lowered
 *  to about 5 % over its 888 kB once only the chosen language was loaded, once, and the dist's to about 5 % over its 1.50 MB
 *  (t-6517). With the sign-in entry of its own (t-6575): the entry about 5 % over its 197 kB, the window about 5 % over its 697 kB, and
 *  a window opened with a session kept at the 935 kB the entry alone had. The whole dist rose by 140 kB on 2026-12-17 for the UI font the
 *  window now ships (ADR-0024 Amendment B: two woff2 subsets, 124 kB, which deflate cannot shrink), and by 40 kB more on 2026-12-19,
 *  for ADR-0024 Amendment C's build (down again when S5 and S6 remove the old frame and the moved panels), and by 60 kB
 *  more on 2026-12-20, for Nightfall (t-12096). The cleanup left about 4 % headroom at the same limit (t-12428).
 *  It rose by 30 kB on 2026-12-25 (the maintainer), for the pause of all agents (ADR-0210) and the window parts that waited with it,
 *  and by 30 kB on 2026-12-28 (the maintainer), for the new look: a line to keep, not room to fill. */
const BUDGETS = { entryGzip: 207_000, windowGzip: 776_000, sessionGzip: 987_000, officeGzip: 221_000, distDeflate: 1_920_000 };

function files(dir) {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? files(path) : [path];
  });
}

/** The chunks a chunk imports, named as `assets/...`, followed through: the window's own parts that load with it. */
function imported(dist, chunk, seen = new Set()) {
  for (const [, name] of readFileSync(join(dist, chunk), 'utf8').matchAll(/(?:from|import)\s*"\.\/([\w.-]+\.js)"/g)) {
    const path = `assets/${name}`;
    if (!seen.has(path)) { seen.add(path); imported(dist, path, seen); }
  }
  return seen;
}

/** The sizes of a built dist; throws when the entry, the window or the Office chunk cannot be found. */
function measure(dist) {
  const html = readFileSync(join(dist, 'index.html'), 'utf8');
  const entry = html.match(/<script type="module"[^>]*\ssrc="\/?([^"]+\.js)"/)?.[1];
  if (!entry) throw new Error('dist/index.html names no module script');
  const office = readdirSync(join(dist, 'assets')).filter((name) => /^Office-[\w-]+\.js$/.test(name));
  if (office.length !== 1) throw new Error(`expected one assets/Office-*.js, found ${office.length}`);
  const renderer = readdirSync(join(dist, 'assets')).filter((name) => /^OfficeRenderer-[\w-]+\.js$/.test(name));
  if (renderer.length !== 1) throw new Error(`expected one assets/OfficeRenderer-*.js, found ${renderer.length}`);
  const window = readdirSync(join(dist, 'assets')).filter((name) => /^windowMain-[\w-]+\.js$/.test(name));
  if (window.length !== 1) throw new Error(`expected one assets/windowMain-*.js, found ${window.length}`);
  const gzip = (path) => gzipSync(readFileSync(path), { level: 9 }).length;
  const windowChunks = imported(dist, `assets/${window[0]}`, new Set([`assets/${window[0]}`]));
  windowChunks.delete(entry);
  const windowGzip = [...windowChunks].reduce((n, path) => n + gzip(join(dist, path)), 0);
  const officeChunks = new Set();
  for (const name of [office[0], renderer[0]]) {
    officeChunks.add(`assets/${name}`);
    imported(dist, `assets/${name}`, officeChunks);
  }
  for (const path of windowChunks) officeChunks.delete(path);
  officeChunks.delete(entry);
  const officeGzip = [...officeChunks].reduce((n, path) => n + gzip(join(dist, path)), 0);
  const entryGzip = gzip(join(dist, entry));
  const beside = imported(dist, entry);
  const besideGzip = [...beside].reduce((n, path) => n + gzip(join(dist, path)), 0);
  let distDeflate = 0;
  for (const path of files(dist)) {
    const raw = readFileSync(path);
    distDeflate += Math.min(raw.length, deflateRawSync(raw, { level: 9 }).length);
  }
  return { entry, entryGzip, besideChunks: beside.size, besideGzip, windowGzip, windowChunks: windowChunks.size, sessionGzip: entryGzip + windowGzip, officeGzip, distDeflate };
}

// Runs on load, with no import guard: one comparing import.meta.url with argv[1] is false when the script is reached through a
// symlink, and the check would pass without measuring anything.
const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const dist = process.argv[2] ?? join(root, 'apps/web/dist');
const sizes = measure(dist);
let over = 0;
for (const [key, label] of [['entryGzip', `entry ${sizes.entry} (the sign-in screen), gzip`], ['windowGzip', `the window (${sizes.windowChunks} chunks), gzip`],
  ['sessionGzip', 'a window opened with a session (entry and window), gzip'], ['officeGzip', 'Office and renderer, gzip'], ['distDeflate', 'dist as embedded']]) {
  const size = sizes[key];
  const budget = BUDGETS[key];
  const ok = size <= budget;
  if (!ok) over++;
  console.log(`${ok ? 'ok  ' : 'OVER'} ${label}: ${size.toLocaleString('en')} of ${budget.toLocaleString('en')} bytes (${((size / budget) * 100).toFixed(1)}%)`);
  // Said, not judged: the build moves shared code between the entry and these, and the sign-in downloads both.
  if (key === 'entryGzip') console.log(`     beside it, chunks the entry imports (${sizes.besideChunks}), gzip: ${sizes.besideGzip.toLocaleString('en')} bytes, no budget`);
}
// Each language's messages are in the built app exactly once (t-6517): the minifier writes a string constant out at every use, so a
// second use of an imported .ftl put its 302 kB in a chunk twice; none would be a language the window cannot load (or text this search
// no longer finds, which must not pass unseen).
const locales = join(root, 'locales');
const scripts = files(join(dist, 'assets')).filter((path) => path.endsWith('.js')).map((path) => readFileSync(path, 'utf8'));
for (const lang of readdirSync(locales)) {
  // The others: the own words of a part that opens later (t-15510, t-15541), once too, in that part's chunk.
  for (const file of ['web.ftl', 'errors.ftl', 'reach-proxy.ftl', 'device.ftl', 'office.ftl', 'agent-choice.ftl', 'audit.ftl', 'card-design.ftl', 'flow-setup.ftl']) {
    const ftl = join(locales, lang, file);
    let head;
    // The first line, without a Windows checkout's CR: the built string writes line ends as escapes.
    try { head = readFileSync(ftl, 'utf8').split(/\r?\n/)[0]; } catch { continue; }
    if (!head || head.length < 20) continue;
    const copies = scripts.reduce((n, text) => n + text.split(head).length - 1, 0);
    if (copies !== 1) over++;
    console.log(`${copies === 1 ? 'ok  ' : 'OVER'} locales/${lang}/${file}: in the built app ${copies} time(s), once expected`);
  }
}
if (over) {
  console.error(`check-web-size: ${over} check(s) failed in ${relative(process.cwd(), dist) || '.'}; see docs/design/performance.md, "The web bundle's size"`);
  process.exit(1);
}

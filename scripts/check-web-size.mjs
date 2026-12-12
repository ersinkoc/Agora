// The web window's size budgets (ADR-0022; docs/design/performance.md, "The web bundle's size"). After `vite build`, it measures
// apps/web/dist and fails when a size is over its budget:
// - the entry chunk (the `<script type="module">` of dist/index.html), gzip: every window downloads and parses it before its first
//   paint;
// - the 3D Office's chunk (assets/Office-*.js), gzip: loaded when the Office opens;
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
 *  (t-6517). */
const BUDGETS = { entryGzip: 935_000, officeGzip: 213_000, distDeflate: 1_580_000 };

function files(dir) {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? files(path) : [path];
  });
}

/** The three sizes of a built dist; throws when the entry or the Office chunk cannot be found. */
function measure(dist) {
  const html = readFileSync(join(dist, 'index.html'), 'utf8');
  const entry = html.match(/<script type="module"[^>]*\ssrc="\/?([^"]+\.js)"/)?.[1];
  if (!entry) throw new Error('dist/index.html names no module script');
  const office = readdirSync(join(dist, 'assets')).filter((name) => /^Office-[\w-]+\.js$/.test(name));
  if (office.length !== 1) throw new Error(`expected one assets/Office-*.js, found ${office.length}`);
  const gzip = (path) => gzipSync(readFileSync(path), { level: 9 }).length;
  let distDeflate = 0;
  for (const path of files(dist)) {
    const raw = readFileSync(path);
    distDeflate += Math.min(raw.length, deflateRawSync(raw, { level: 9 }).length);
  }
  return { entry, entryGzip: gzip(join(dist, entry)), officeGzip: gzip(join(dist, 'assets', office[0])), distDeflate };
}

// Runs on load, with no import guard: one comparing import.meta.url with argv[1] is false when the script is reached through a
// symlink, and the check would pass without measuring anything.
const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const dist = process.argv[2] ?? join(root, 'apps/web/dist');
const sizes = measure(dist);
let over = 0;
for (const [key, label] of [['entryGzip', `entry ${sizes.entry}, gzip`], ['officeGzip', 'Office chunk, gzip'], ['distDeflate', 'dist as embedded']]) {
  const size = sizes[key];
  const budget = BUDGETS[key];
  const ok = size <= budget;
  if (!ok) over++;
  console.log(`${ok ? 'ok  ' : 'OVER'} ${label}: ${size.toLocaleString('en')} of ${budget.toLocaleString('en')} bytes (${((size / budget) * 100).toFixed(1)}%)`);
}
// Each language's messages are in the built app exactly once (t-6517): the minifier writes a string constant out at every use, so a
// second use of an imported .ftl put its 302 kB in a chunk twice; none would be a language the window cannot load (or text this search
// no longer finds, which must not pass unseen).
const locales = join(root, 'locales');
const scripts = files(join(dist, 'assets')).filter((path) => path.endsWith('.js')).map((path) => readFileSync(path, 'utf8'));
for (const lang of readdirSync(locales)) {
  const ftl = join(locales, lang, 'web.ftl');
  let head;
  // The first line, without a Windows checkout's CR: the built string writes line ends as escapes.
  try { head = readFileSync(ftl, 'utf8').split(/\r?\n/)[0]; } catch { continue; }
  if (!head || head.length < 20) continue;
  const copies = scripts.reduce((n, text) => n + text.split(head).length - 1, 0);
  if (copies !== 1) over++;
  console.log(`${copies === 1 ? 'ok  ' : 'OVER'} locales/${lang}/web.ftl: in the built app ${copies} time(s), once expected`);
}
if (over) {
  console.error(`check-web-size: ${over} check(s) failed in ${relative(process.cwd(), dist) || '.'}; see docs/design/performance.md, "The web bundle's size"`);
  process.exit(1);
}

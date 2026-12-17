// The product name lives in one place (ADR-0188; docs/reviews/2026-12-17-agora-wing-rename-plan.md, section 5). This lists every typed use
// of the product name ("Agora") where it has to come from the Fluent term or a named constant, so the rename stays one mechanical change.
//
// What counts as a typed name:
// - `bare-ftl`: in locales/<lang>/*.ftl, the word `Agora` outside backticks (a command or path such as `agora hub code`), outside a comment, not
//   followed by ` Wing` (the name as it is to be written), and not the definition of `app-name` or a `-brand` term.
// - `code-literal`: in a string literal of a non-test source file of apps/web/src, apps/desktop, crates/*/src and the two HTML files. Comments are
//   not counted. Test files (`*.test.*`, `tests/`, `tests.rs`) and `#[cfg(test)]` items in a Rust file are not scanned.
// The places where the name may be typed are scripts/brand-allowed.txt (path glob, a tab, the reason). scripts/brand-baseline.json holds
// today's count per file: the rename's first stage lowers it, the last one (S6) makes `--strict` the rule.
//
//   node scripts/check-brand.mjs            report; exit 0 (warn mode: this is what local-ci runs today)
//   node scripts/check-brand.mjs --ratchet  exit 1 when a file has more hits than its baseline (no new typed name anywhere)
//   node scripts/check-brand.mjs --strict   exit 1 on any hit outside the allowed list (the rule once the rename is done)
//   node scripts/check-brand.mjs --write-baseline   rewrite brand-baseline.json from the tree (after a stage lowered the count)
//   node scripts/check-brand.mjs --root DIR  scan another tree (the self-test)
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const argv = process.argv.slice(2);
const flag = (n) => argv.includes(n);
const rootAt = argv.indexOf('--root');
const root = rootAt >= 0 ? argv[rootAt + 1] : join(here, '..');
const NAME = /(^|[^A-Za-z0-9_-])Agora(?![A-Za-z0-9_-])/;

const read = (p) => (existsSync(join(root, p)) ? readFileSync(join(root, p), 'utf8') : '');
const tracked = execFileSync('git', ['ls-files', '-z'], { cwd: root, maxBuffer: 1 << 28 }).toString().split('\0').filter(Boolean);

const globRe = (g) => new RegExp('^' + g.replace(/[.+^${}()|[\]\\]/g, '\\$&').replace(/\*\*/g, '\u0000').replace(/\*/g, '[^/]*').replace(/\u0000/g, '.*') + '$');
const allowed = read('scripts/brand-allowed.txt').split('\n').filter((l) => l.trim() && !l.startsWith('#'))
  .map((l) => ({ re: globRe(l.split('\t')[0].trim()), why: l.split('\t')[1] ?? '' }));
const isAllowed = (p) => allowed.some((a) => a.re.test(p));

const isTest = (p) => /(^|\/)tests?(\/|\.rs$)|\.test\.[a-z]+$|(^|\/)tests\.rs$|\/fixtures?\//.test(p);
const kindOf = (p) => {
  if (/^locales\/[^/]+\/[^/]+\.ftl$/.test(p)) return 'bare-ftl';
  if (isTest(p)) return null;
  if (/^apps\/web\/src\/.*\.(ts|tsx)$/.test(p) || /^apps\/desktop\/(src-tauri\/src|ui)\//.test(p) || /^crates\/[^/]+\/src\/.*\.rs$/.test(p)
    || p === 'apps/web/index.html' || p === 'apps/desktop/src-tauri/tauri.conf.json') return 'code-literal';
  return null;
};

/**
 * The 1-based lines of a Rust file that belong to an item gated by `#[cfg(test)]` (a `mod tests { ... }`, a test-only fn or impl): they are
 * test code, which may name the product in a fixture or hold the words an older release typed. Braces are counted outside strings and chars.
 */
function testLines(lines) {
  const skip = new Set();
  const strip = (l) => l.replace(/r(#*)"[^"]*"\1/g, '""').replace(/"(?:[^"\\]|\\.)*"/g, '""').replace(/'(?:[^'\\]|\\.)'/g, "''").replace(/\/\/.*$/, '');
  for (let i = 0; i < lines.length; i++) {
    if (!/^\s*#\[cfg\(test\)\]\s*$/.test(lines[i])) continue;
    let depth = 0, opened = false, j = i;
    for (; j < lines.length; j++) {
      skip.add(j + 1);
      if (j > i && /^\s*#\[/.test(lines[j]) && !opened) continue;
      const code = strip(lines[j]);
      for (const c of code) { if (c === '{') { depth++; opened = true; } else if (c === '}') depth--; }
      if (opened ? depth <= 0 : j > i && /;\s*$/.test(code)) break;
    }
    i = j;
  }
  return skip;
}

/** Hits of one file: the 1-based lines holding a typed name of the file's kind. */
function hitsOf(p, kind, text) {
  const out = [];
  const lines = text.split('\n');
  const inTest = p.endsWith('.rs') ? testLines(lines) : new Set();
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (!line.includes('Agora') || inTest.has(i + 1)) continue;
    if (kind === 'bare-ftl') {
      if (/^\s*#/.test(line) || /^(app-name|-brand[a-z-]*)\s*=/.test(line)) continue;
      // `Agora Wing` is the name as it is to be written (scripts/flip-brand.mjs): only a bare `Agora` is a hit.
      if (NAME.test(line.replace(/`[^`]*`/g, '').replace(/(^|[^A-Za-z0-9_-])Agora Wing(?![A-Za-z0-9_-])/g, '$1'))) out.push(i + 1);
    } else {
      const t = line.trim();
      if (/^(\/\/|\/\*|\*|#|<!--)/.test(t)) continue;
      const code = line.replace(/\s\/\/.*$/, '');
      // inside a quoted string, a template string, or an HTML/JSON text node
      if (/"[^"\n]*Agora[^"\n]*"|'[^'\n]*Agora[^'\n]*'|`[^`\n]*Agora[^`\n]*`|>[^<]*Agora[^<]*</.test(code) && NAME.test(code)) out.push(i + 1);
    }
  }
  return out;
}

const found = {};
let outside = 0;
for (const p of tracked) {
  const kind = kindOf(p);
  if (!kind || isAllowed(p)) continue;
  const text = read(p);
  const hits = hitsOf(p, kind, text);
  if (hits.length) { found[p] = { kind, count: hits.length, first: hits[0] }; outside += hits.length; }
}

const baselinePath = join(root, 'scripts/brand-baseline.json');
if (flag('--write-baseline')) {
  const files = Object.fromEntries(Object.entries(found).sort(([a], [b]) => a.localeCompare(b)).map(([p, v]) => [p, v.count]));
  writeFileSync(baselinePath, JSON.stringify({ note: 'Typed product-name uses per file (check-brand.mjs). It may only shrink.', total: outside, files }, null, 1) + '\n');
  console.log(`baseline written: ${outside} hits in ${Object.keys(files).length} files`);
  process.exit(0);
}
const baseline = existsSync(baselinePath) ? JSON.parse(readFileSync(baselinePath, 'utf8')).files : {};

const grew = Object.entries(found).filter(([p, v]) => v.count > (baseline[p] ?? 0));
const byKind = {};
for (const v of Object.values(found)) byKind[v.kind] = (byKind[v.kind] ?? 0) + v.count;
console.log(`brand: ${outside} typed product-name uses outside the allowed places in ${Object.keys(found).length} files (${Object.entries(byKind).map(([k, n]) => `${k} ${n}`).join(', ') || 'none'})`);
for (const [p, v] of grew) console.log(`  GREW ${p}: ${v.count} (baseline ${baseline[p] ?? 0}), first at line ${v.first}`);
if (flag('--strict') && outside > 0) {
  for (const [p, v] of Object.entries(found)) console.log(`  ${p}:${v.first} (${v.count})`);
  console.log('brand: --strict fails: the name must come from the Fluent term or a named constant (ADR-0188)');
  process.exit(1);
}
if (flag('--ratchet') && grew.length > 0) {
  console.log('brand: --ratchet fails: a file has more typed names than its baseline; use the term or a constant instead');
  process.exit(1);
}
if (grew.length > 0) console.log('brand: warn mode: these files grew past the baseline');

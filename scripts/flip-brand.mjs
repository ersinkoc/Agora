// The visible flip of the product's name (ADR-0188, docs/reviews/2026-12-17-wing-s2-design-note.md): every bare `Agora` becomes `Agora Wing`,
// deterministically, so the commit that flips is this script's output and nothing is guessed. Three sets of files, one mode each:
//
//   (no mode)  locales/*/*.ftl   the messages people read
//   --tests                      string literals in the tests that assert those messages (web vitest, e2e scripts, Rust tests)
//   --docs                       prose in README/guides/manual/specs/...: not ADRs, reviews, the changelog or the plan (history keeps the old name)
//
//   node scripts/flip-brand.mjs [mode]           dry run: counts, files, and what needs a look; exit 0, or 2 on a suffix the table lacks
//   node scripts/flip-brand.mjs [mode] --list    the same, with every line that would change (old and new)
//   node scripts/flip-brand.mjs [mode] --write   rewrite the files
//   node scripts/flip-brand.mjs [mode] --check   exit 1 when any file would change (the rule once the flip is done), 2 on an unknown suffix
//   node scripts/flip-brand.mjs --docs --website  the website's pages along with the others: for the day of the rename (they change only on the
//                                                maintainer's word, so an ordinary run leaves them out and says how many lines wait there)
//   node scripts/flip-brand.mjs --root DIR       another tree (the self-test)
//
// English only gains the word (`Agora's` becomes `Agora Wing's`). Turkish inflects the name with an apostrophe suffix; the last vowel of "Wing"
// is `i` (front, unrounded) and the word ends in a voiced consonant, so each suffix takes its front-vowel form: the table below is CLOSED, a
// suffix it does not hold stops the script (exit 2, file and line), so a new form is decided by a person and added with its test.
//
// Left alone, in every mode: comments in code, code spans and fenced blocks, `-brand` terms, links, addresses and paths (`github.com/.../Agora`,
// `Agora.app`, `D:\...\Agora`), the identifiers that merely contain the word (`AGORA_HOME`, `Agora2`). The exceptions that are a person's call
// are in scripts/flip-brand-skip.txt (path glob, a tab, a fragment: a line of that file holding the fragment is not flipped), reviewed once.
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { testLines } from './brand-lib.mjs';

/** Turkish suffix after `Agora'` -> after `Agora Wing'`. */
export const TR_SUFFIX = {
  'nın': 'in', 'nız': 'iniz', 'yı': 'i', 'nızın': 'inizin', 'ya': 'e', 'da': 'de', 'nızı': 'inizi', 'nıza': 'inize', 'nızda': 'inizde',
  'nızdan': 'inizden', 'dan': 'den', 'nızınkinden': 'inizinkinden', 'nızınkini': 'inizinkini', 'nızdaki': 'inizdeki', 'nızla': 'inizle',
  'daki': 'deki', 'ını': 'ini', 'sını': 'ini', 'sı': 'i', 'ına': 'ine', 'ından': 'inden', 'ınkiyse': 'inkiyse', 'ınkiler': 'inkiler',
  'ınkiyle': 'inkiyle', 'nınsa': 'inse', 'sına': 'ine',
};
/** English suffix after `Agora'`. */
export const EN_SUFFIX = { s: 's' };

const LETTERS = 'A-Za-zçğıöşüÇĞİÖŞÜ';
const NAME_AND_SUFFIX = new RegExp(`(?<![A-Za-z0-9_-])Agora(?![A-Za-z0-9_-])(?:(['’])([${LETTERS}]+))?`, 'g');

/**
 * Flips the bare names in `part`, a piece of plain text. `tables` are the suffix tables to try in order. Returns `{ text, n, unknown }`:
 * the new text, how many names changed, and the suffixes no table holds (those names are left as they are).
 */
export function flipPlain(part, tables) {
  let n = 0;
  const unknown = [];
  const text = part.replace(NAME_AND_SUFFIX, (m, quote, suffix, at, whole) => {
    if (!quote && whole.slice(at + 5).startsWith(' Wing')) return m;
    if (quote === undefined) { n++; return 'Agora Wing'; }
    const next = tables.map((t) => t[suffix]).find((s) => s !== undefined);
    if (next === undefined) { unknown.push(suffix); return m; }
    n++;
    return `Agora Wing${quote}${next}`;
  });
  return { text, n, unknown };
}

/**
 * One line of a message file flipped. `lang` is `en`, `tr` or another (treated as English). Returns `{ line, changed, unknown }`; a line with a
 * suffix the table lacks is left as it is.
 */
export function flipLine(line, lang) {
  if (/^\s*#/.test(line)) return { line, changed: false, unknown: [] };
  const def = /^(app-name\s*=\s*)Agora\s*$/.exec(line);
  if (def) return { line: `${def[1]}Agora Wing`, changed: true, unknown: [] };
  if (/^-brand[a-z-]*\s*=/.test(line)) return { line, changed: false, unknown: [] };
  const tables = [lang === 'tr' ? TR_SUFFIX : EN_SUFFIX];
  const unknown = [];
  let changed = false;
  // Backtick spans (commands, paths) are kept as they are: only the text between them is read.
  const out = line.split(/(`[^`]*`)/).map((part, i) => {
    if (i % 2 === 1) return part;
    const r = flipPlain(part, tables);
    if (r.n) changed = true;
    unknown.push(...r.unknown);
    return r.text;
  });
  return unknown.length ? { line, changed: false, unknown } : { line: out.join(''), changed, unknown };
}

/** Flips a whole message file's text: `{ text, lines, unknown }` with the changed line count and `[line, suffix]` for each unknown suffix. */
export function flipText(text, lang) {
  let lines = 0;
  const unknown = [];
  const out = text.split('\n').map((line, i) => {
    const r = flipLine(line, lang);
    if (r.changed) lines++;
    for (const s of r.unknown) unknown.push([i + 1, s]);
    return r.line;
  });
  return { text: out.join('\n'), lines, unknown };
}

// ---- Tests: only the string literals of a line; Turkish or English suffixes by what the table holds.
const STRING = /r(#*)"[^"]*"\1|"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|`(?:[^`\\]|\\.)*`|(?<=[(,=:!&|]\s*)\/(?![\/*])(?:[^\/\\\n]|\\.)*Agora(?:[^\/\\\n]|\\.)*\/[a-z]*/g;
const BOTH = [TR_SUFFIX, EN_SUFFIX];

/** A line of test code flipped inside its string literals; a comment line is not touched. `{ line, n, unknown, bare }`: `bare` counts names that are not in a string. */
export function flipCodeLine(line) {
  if (/^\s*(\/\/|\/\*|\*|#)/.test(line) || !line.includes('Agora')) return { line, n: 0, unknown: [], bare: 0 };
  let n = 0;
  const unknown = [];
  const out = line.replace(STRING, (lit) => {
    const r = flipPlain(lit, BOTH);
    n += r.n;
    unknown.push(...r.unknown);
    return r.text;
  });
  const left = line.replace(STRING, '').replace(/\s\/\/.*$/, '');
  return { line: out, n, unknown, bare: (left.match(/(?<![A-Za-z0-9_-])Agora(?![A-Za-z0-9_-])/g) ?? []).length };
}

// ---- Docs: prose outside code, links, addresses and paths.
const KEEP = [
  /`[^`]*`/, // a code span
  /\]\([^)]*\)/, // a link's target
  /<?https?:\/\/[^\s)>\]]+>?/, // an address
  /[^\s`(\[]*[\\/][^\s`)\]]*/, // a path or an address without its scheme (anything holding a slash)
  /Agora\.(?:app|exe|AppImage|desktop|git|md)\b/, // a file name
  /Agora_[A-Za-z0-9._-]+/, // an installer name
];
const KEEP_RE = new RegExp(KEEP.map((r) => `(${r.source})`).join('|'), 'g');

/** One line of prose flipped outside what is kept. `fence` is whether the line is inside a fenced block. */
export function flipProse(line, fence) {
  if (fence || !line.includes('Agora')) return { line, n: 0, unknown: [], kept: 0 };
  let n = 0;
  let kept = 0;
  const unknown = [];
  let last = 0;
  let out = '';
  const free = (s) => {
    const r = flipPlain(s, BOTH);
    n += r.n;
    unknown.push(...r.unknown);
    return r.text;
  };
  for (const m of line.matchAll(KEEP_RE)) {
    out += free(line.slice(last, m.index)) + m[0];
    if (m[0].includes('Agora')) kept++;
    last = m.index + m[0].length;
  }
  out += free(line.slice(last));
  return unknown.length ? { line, n: 0, unknown, kept } : { line: out, n, unknown, kept };
}

// ---- Which files
const walk = (root, dir, keep, into = []) => {
  const abs = join(root, dir);
  if (!existsSync(abs)) return into;
  for (const e of readdirSync(abs, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
    const rel = join(dir, e.name);
    if (e.isDirectory()) {
      if (!['node_modules', '.git', 'target', 'dist', 'gen', 'screenshots', 'mockups'].includes(e.name)) walk(root, rel, keep, into);
    } else if (keep(rel)) into.push(rel);
  }
  return into;
};

/** Message files as [path, lang]. */
export function messageFiles(root) {
  return readdirSync(join(root, 'locales'), { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => d.name).sort()
    .flatMap((lang) => readdirSync(join(root, 'locales', lang)).filter((n) => n.endsWith('.ftl')).sort().map((f) => [`locales/${lang}/${f}`, lang]));
}

/** Test files whose literals assert messages: web vitest, e2e scripts, Rust integration tests and the Rust files that hold `#[cfg(test)]` items. */
export function testFiles(root) {
  const web = walk(root, 'apps/web/src', (p) => /\.test\.tsx?$/.test(p));
  const e2e = walk(root, 'scripts', (p) => /(^|\/)(e2e|visual)[^/]*\.(mjs|js)$/.test(p));
  const rust = walk(root, 'crates', (p) => /\.rs$/.test(p) && /(^|\/)(src|tests)\//.test(p));
  const desktop = walk(root, 'apps/desktop', (p) => /\.rs$/.test(p));
  return [...web, ...e2e, ...rust, ...desktop];
}

/** Prose files: the manuals, guides, README files, specs; never history (ADRs, reviews, CHANGELOG, fragments) or the hand-kept plan and rules. */
export const DOC_HISTORY = /^(docs\/(adr|reviews|backlog)\/|CHANGELOG\.md$|changelog\.d\/)/;
export const DOC_BY_HAND = new Set(['AGENTS.md', 'CLAUDE.md', 'docs/glossary.md', 'docs/open-questions.md']);
/** A page of the website, which an ordinary run leaves out (`--website` takes them along). */
const ofWebsite = (p) => p.startsWith('website/');
export function docFiles(root) {
  return walk(root, '', (p) => /\.md$/.test(p) && !DOC_HISTORY.test(p.replaceAll('\\', '/'))).map((p) => p.replaceAll('\\', '/'));
}

const globRe = (g) => new RegExp('^' + g.replace(/[.+^${}()|[\]\\]/g, '\\$&').replace(/\*\*/g, '\u0000').replace(/\*/g, '[^/]*').replace(/\u0000/g, '.*') + '$');
/** scripts/flip-brand-skip.txt: [path regex, fragment] pairs. */
export function skips(root) {
  const f = join(root, 'scripts/flip-brand-skip.txt');
  if (!existsSync(f)) return [];
  return readFileSync(f, 'utf8').split('\n').filter((l) => l.trim() && !l.startsWith('#')).map((l) => {
    const [g, frag = ''] = l.split('\t');
    return [globRe(g.trim()), frag];
  });
}

/** Flips a code or prose file. `{ text, lines, unknown, review, kept }`: lines changed, [line, suffix] pairs, lines to look at, names kept as paths/links. */
export function flipFile(path, text, skip, mode) {
  const rel = path.replaceAll('\\', '/');
  const lines = text.split('\n');
  const inTest = mode === 'tests' && rel.endsWith('.rs') && !/(^|\/)tests\//.test(rel) && !/\.test\./.test(rel) ? testLines(lines) : null;
  let fence = false;
  let changed = 0;
  let kept = 0;
  const unknown = [];
  const review = [];
  const list = [];
  const out = lines.map((line, i) => {
    if (mode === 'docs' && /^\s*(```|~~~)/.test(line)) { fence = !fence; return line; }
    if (inTest && !inTest.has(i + 1)) return line;
    if (skip.some(([re, frag]) => re.test(rel) && (frag === '' || line.includes(frag)))) return line;
    const r = mode === 'docs' ? flipProse(line, fence) : flipCodeLine(line);
    for (const s of r.unknown) unknown.push([i + 1, s]);
    if (r.kept) kept += r.kept;
    if (mode === 'tests' && r.bare) review.push([i + 1, line.trim()]);
    if (r.n && r.line !== line) { changed++; list.push([i + 1, line.trim(), r.line.trim()]); }
    return r.line;
  });
  return { text: out.join('\n'), lines: changed, unknown, review, kept, list };
}

function main(argv) {
  const flag = (n) => argv.includes(n);
  const at = argv.indexOf('--root');
  const root = at >= 0 ? argv[at + 1] : join(dirname(fileURLToPath(import.meta.url)), '..');
  const mode = flag('--tests') ? 'tests' : flag('--docs') ? 'docs' : 'locales';
  const files = mode === 'locales' ? messageFiles(root).map(([p, l]) => [p, l]) : (mode === 'tests' ? testFiles(root) : docFiles(root)).map((p) => [p, null]);
  const skip = mode === 'locales' ? [] : skips(root);
  let total = 0, stuck = 0, kept = 0, held = 0, site = 0;
  const per = [];
  const reviews = [];
  for (const [path, lang] of files) {
    const before = readFileSync(join(root, path), 'utf8');
    const left = ofWebsite(path) && !flag('--website');
    if (mode === 'docs' && (left || DOC_BY_HAND.has(path))) {
      const n = before.split('\n').filter((l) => /(?<![A-Za-z0-9_-])Agora(?![A-Za-z0-9_-])/.test(l.replace(/`[^`]*`/g, ''))).length;
      if (left) site += n;
      else if (n) { held += n; per.push(`${path} (${n}, BY HAND)`); }
      continue;
    }
    const r = mode === 'locales' ? flipText(before, lang) : flipFile(path, before, skip, mode);
    for (const [line, suffix] of r.unknown) { stuck++; console.log(`flip-brand: ${path}:${line}: no rule for the suffix '${suffix}' after Agora`); }
    kept += r.kept ?? 0;
    for (const [line, text] of r.review ?? []) reviews.push(`${path}:${line}: ${text}`);
    if (r.lines) {
      total += r.lines;
      per.push(`${path} (${r.lines})`);
      if (flag('--list') && r.list) for (const [line, a, b] of r.list) console.log(`${path}:${line}:\n  - ${a}\n  + ${b}`);
    }
    if (flag('--write') && r.text !== before && !r.unknown.length) writeFileSync(join(root, path), r.text);
  }
  console.log(`flip-brand ${mode}: ${total} lines ${flag('--write') ? 'rewritten' : 'would change'} in ${per.filter((p) => !p.includes('BY HAND')).length} files; ${stuck} suffixes without a rule`
    + (mode === 'docs' ? `; ${kept} names kept as code, links or paths; ${held} lines in files kept by hand${site ? `; ${site} lines under website/ left out (--website takes them along)` : ''}` : '')
    + (mode === 'tests' ? `; ${reviews.length} names outside a string to look at` : ''));
  if (!flag('--write') && !flag('--check')) for (const p of per) console.log(`  ${p}`);
  if (reviews.length && !flag('--check')) { console.log('flip-brand: names in code that are not in a string (look at each):'); for (const r of reviews) console.log(`  ${r}`); }
  if (stuck) return 2;
  return flag('--check') && total ? 1 : 0;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) process.exit(main(process.argv.slice(2)));

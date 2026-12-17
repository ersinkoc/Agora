// The visible flip of the product's name (ADR-0188, docs/reviews/2026-12-17-wing-s2-design-note.md): in the message files, every bare `Agora`
// becomes `Agora Wing`, deterministically, so the commit that flips the files is this script's output and nothing is guessed.
//
//   node scripts/flip-brand.mjs                 dry run over locales/*/*.ftl: what would change; exit 0, or 2 on a suffix the table lacks
//   node scripts/flip-brand.mjs --write         rewrite the files
//   node scripts/flip-brand.mjs --check         exit 1 when any file would change (the rule once the flip is done), 2 on an unknown suffix
//   node scripts/flip-brand.mjs --root DIR      another tree (the self-test)
//
// What is rewritten (the same lines `check-brand.mjs` calls `bare-ftl`): the word `Agora` outside backticks (a command or a path), outside a
// comment, not already followed by ` Wing`, and the definition `app-name = Agora`. English never inflects the name, so it only gains the word
// (`Agora's` becomes `Agora Wing's`). Turkish inflects it with an apostrophe suffix; the last vowel of "Wing" is `i` (front, unrounded) and the word
// ends in a voiced consonant, so each suffix takes its front-vowel form after a consonant: the table below is CLOSED, a suffix it does not hold
// stops the script (exit 2, file and line), so a new form is decided by a person and added with its test, never guessed.
import { readFileSync, writeFileSync, readdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

/** Turkish suffix after `Agora'` -> after `Agora Wing'`. */
export const TR_SUFFIX = {
  'nın': 'in', 'nız': 'iniz', 'yı': 'i', 'nızın': 'inizin', 'ya': 'e', 'da': 'de', 'nızı': 'inizi', 'nıza': 'inize', 'nızda': 'inizde',
  'nızdan': 'inizden', 'dan': 'den', 'nızınkinden': 'inizinkinden', 'nızınkini': 'inizinkini', 'nızdaki': 'inizdeki', 'nızla': 'inizle',
  'daki': 'deki', 'ını': 'ini', 'sını': 'ini', 'sı': 'i', 'ına': 'ine', 'ından': 'inden', 'ınkiyse': 'inkiyse', 'ınkiler': 'inkiler',
  'ınkiyle': 'inkiyle',
};
/** English suffix after `Agora'`. */
export const EN_SUFFIX = { s: 's' };

const WORD = /(?<![A-Za-z0-9_-])Agora(?![A-Za-z0-9_-])/g;
const LETTERS = 'A-Za-zçğıöşüÇĞİÖŞÜ';

/**
 * One line flipped. `lang` is `en`, `tr` or another (treated as English: no inflection known). Returns `{ line, changed, unknown }`, where
 * `unknown` lists the suffixes found that the table does not hold (the line is then left as it is).
 */
export function flipLine(line, lang) {
  if (/^\s*#/.test(line)) return { line, changed: false, unknown: [] };
  const def = /^(app-name\s*=\s*)Agora\s*$/.exec(line);
  if (def) return { line: `${def[1]}Agora Wing`, changed: true, unknown: [] };
  if (/^-brand[a-z-]*\s*=/.test(line)) return { line, changed: false, unknown: [] };
  const table = lang === 'tr' ? TR_SUFFIX : EN_SUFFIX;
  const unknown = [];
  let changed = false;
  // Backtick spans (commands, paths) are kept as they are: only the text between them is read.
  const out = line.split(/(`[^`]*`)/).map((part, i) => {
    if (i % 2 === 1) return part;
    return part.replace(new RegExp(`${WORD.source}(?:(['’])([${LETTERS}]+))?`, 'g'), (m, quote, suffix, at, whole) => {
      if (whole.slice(at + 5).startsWith(' Wing') && !quote) return m;
      if (quote === undefined) { changed = true; return 'Agora Wing'; }
      const next = table[suffix];
      if (next === undefined) { unknown.push(suffix); return m; }
      changed = true;
      return `Agora Wing${quote}${next}`;
    });
  });
  return unknown.length ? { line, changed: false, unknown } : { line: out.join(''), changed, unknown };
}

/** The `.ftl` files under `root`: `locales/<lang>/<name>.ftl`, as [relative path, language]. */
export function messageFiles(root) {
  const found = [];
  const dir = join(root, 'locales');
  for (const lang of readdirSync(dir, { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => d.name).sort()) {
    for (const f of readdirSync(join(dir, lang)).filter((n) => n.endsWith('.ftl')).sort()) found.push([`locales/${lang}/${f}`, lang]);
  }
  return found;
}

/** Flips a whole file's text: `{ text, lines, unknown }` with the 1-based changed line count and `[line, suffix]` for each unknown suffix. */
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

function main(argv) {
  const flag = (n) => argv.includes(n);
  const at = argv.indexOf('--root');
  const root = at >= 0 ? argv[at + 1] : join(dirname(fileURLToPath(import.meta.url)), '..');
  let total = 0;
  let stuck = 0;
  const per = [];
  for (const [path, lang] of messageFiles(root)) {
    const before = readFileSync(join(root, path), 'utf8');
    const r = flipText(before, lang);
    for (const [line, suffix] of r.unknown) { stuck++; console.log(`flip-brand: ${path}:${line}: no rule for the suffix '${suffix}' after Agora`); }
    if (r.lines) { total += r.lines; per.push(`${path} (${r.lines})`); }
    if (flag('--write') && r.text !== before && !r.unknown.length) writeFileSync(join(root, path), r.text);
  }
  console.log(`flip-brand: ${total} lines ${flag('--write') ? 'rewritten' : 'would change'} in ${per.length} files; ${stuck} suffixes without a rule`);
  if (!flag('--write') && !flag('--check')) for (const p of per) console.log(`  ${p}`);
  if (stuck) return 2;
  return flag('--check') && total ? 1 : 0;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) process.exit(main(process.argv.slice(2)));

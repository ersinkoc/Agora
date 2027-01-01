// Self-test of scripts/flip-brand.mjs (ADR-0188): the closed Turkish suffix table, what is left alone, idempotence, and that the table covers
// every suffix the real message files hold today.
//   node scripts/test-flip-brand.mjs
import './own-git.mjs';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync, mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { EN_SUFFIX, TR_SUFFIX, flipCodeLine, flipFile, flipLine, flipProse, flipText, messageFiles } from './flip-brand.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '..');
const script = join(here, 'flip-brand.mjs');
const brand = join(here, 'check-brand.mjs');
const flip = (line, lang) => flipLine(line, lang).line;

// --- English: the word gains " Wing"; the possessive keeps its suffix; nothing else moves.
assert.equal(flip('Your Agora is paused.', 'en'), 'Your Agora Wing is paused.');
assert.equal(flip("Confirm your Agora's address", 'en'), "Confirm your Agora Wing's address");
assert.equal(flip('Cannot reach your Agora’s panel', 'en'), 'Cannot reach your Agora Wing’s panel');
assert.equal(flip('Agora 1.2 and Agora.', 'en'), 'Agora Wing 1.2 and Agora Wing.');
assert.equal(flip('Run `agora hub code` or `Agora` in backticks; Agora outside', 'en'), 'Run `agora hub code` or `Agora` in backticks; Agora Wing outside');
assert.equal(flip('# Agora in a comment', 'en'), '# Agora in a comment');
assert.equal(flip('app-name = Agora', 'en'), 'app-name = Agora Wing');
assert.equal(flip('-brand = Agora', 'en'), '-brand = Agora');
for (const other of ['Agora-like', 'Agora2', 'xAgora', 'agora', 'AGORA']) assert.equal(flip(`a ${other} b`, 'en'), `a ${other} b`, other);
assert.equal(flipLine("It is Agora'x", 'en').unknown[0], 'x', 'an English suffix the table lacks is reported');

// --- Idempotent: what is flipped is not flipped again.
for (const s of ['Your Agora Wing is paused.', "Agora Wing's address", "Agora Wing'in"]) assert.equal(flip(s, s.includes("'in") ? 'tr' : 'en'), s);

// --- Turkish: every suffix of the table, with either apostrophe.
for (const [from, to] of Object.entries(TR_SUFFIX)) {
  for (const q of ["'", '’']) assert.equal(flip(`Bu Agora${q}${from} bağlandı`, 'tr'), `Bu Agora Wing${q}${to} bağlandı`, from);
}
assert.equal(flip('Bu Agora uygulaması ve bir Agora.', 'tr'), 'Bu Agora Wing uygulaması ve bir Agora Wing.');
assert.equal(flip("`agora'nın` ve Agora'nın", 'tr'), "`agora'nın` ve Agora Wing'in");
assert.equal(Object.keys(EN_SUFFIX).join(), 's');


// --- Tests: only string and regex literals move; comments, identifiers and a bare name outside a string are left (and counted).
assert.equal(flipCodeLine(`expect(t).toContain('Your Agora');`).line, `expect(t).toContain('Your Agora Wing');`);
assert.equal(flipCodeLine('expect(t).toBe("Agora\'da henüz denenmedi");').line, 'expect(t).toBe("Agora Wing\'de henüz denenmedi");');
assert.equal(flipCodeLine('assert!(text.contains("newer Agora"), "{text}");').line, 'assert!(text.contains("newer Agora Wing"), "{text}");');
assert.equal(flipCodeLine('let t = r#"say Agora"#;').line, 'let t = r#"say Agora Wing"#;');
assert.equal(flipCodeLine('expect(x).toMatch(/^Agora removes/);').line, 'expect(x).toMatch(/^Agora Wing removes/);');
assert.equal(flipCodeLine('// Agora in a comment').line, '// Agora in a comment');
assert.equal(flipCodeLine('const Agora = 1; use(Agora2); AGORA_HOME').n, 0);
assert.equal(flipCodeLine('const a = Agora;').bare, 1);
assert.equal(flipCodeLine('Agora is in "this Agora"').bare, 1);
assert.deepEqual(flipCodeLine('x("Agora\'lar")').unknown, ['lar']);

// --- Docs: prose only; code spans, fenced blocks, links, addresses, paths and file names are kept.
const prose = (s) => flipProse(s, false).line;
assert.equal(prose('Agora keeps your agents; ask your Agora.'), 'Agora Wing keeps your agents; ask your Agora Wing.');
assert.equal(prose("Agora'nın hub'ı ve Agora'ya"), "Agora Wing'in hub'ı ve Agora Wing'e");
assert.equal(prose('See `agora hub` and `Agora` and [the Agora guide](docs/Agora/x.md).'), 'See `agora hub` and `Agora` and [the Agora Wing guide](docs/Agora/x.md).');
assert.equal(prose('Open https://github.com/ersinkoc/Agora/releases or github.com/ersinkoc/Agora now'), 'Open https://github.com/ersinkoc/Agora/releases or github.com/ersinkoc/Agora now');
assert.equal(prose('Run Agora.app, D:\\Codebox\\PROJECTS\\Agora and ~/Codebox/Agora'), 'Run Agora.app, D:\\Codebox\\PROJECTS\\Agora and ~/Codebox/Agora');
assert.equal(flipProse('Agora in a fence', true).line, 'Agora in a fence');
const doc = ['Agora says hi', '```', 'Agora in a block', '```', 'Agora again'].join('\n');
assert.equal(flipFile('docs/x.md', doc, [], 'docs').text, ['Agora Wing says hi', '```', 'Agora in a block', '```', 'Agora Wing again'].join('\n'));
// The reviewed skip list: a fragment keeps a line, an empty fragment keeps the file.
const skipLine = [[/^docs\/x\.md$/, 'says hi']];
assert.equal(flipFile('docs/x.md', doc, skipLine, 'docs').lines, 1);
assert.equal(flipFile('docs/x.md', doc, [[/^docs\/x\.md$/, '']], 'docs').lines, 0);
// Rust test code: only `#[cfg(test)]` items are flipped in a src file, never the code around them.
const rs = ['fn code() { say("Agora"); }', '#[cfg(test)]', 'mod tests {', '    fn t() { assert!(x.contains("Agora")); }', '}'].join('\n');
assert.equal(flipFile('crates/a/src/lib.rs', rs, [], 'tests').text.split('\n').filter((l) => l.includes('Agora Wing')).length, 1);

// The website is the maintainer's: an ordinary run leaves its pages out and says so by name; `--website` takes them along.
const site = mkdtempSync(join(tmpdir(), 'flip-site-'));
try {
  const page = join(site, 'website/translations/tr/a.md');
  mkdirSync(dirname(page), { recursive: true });
  mkdirSync(join(site, 'docs'));
  const put = () => { writeFileSync(page, "Agora'nın sayfası\nAgora\n"); writeFileSync(join(site, 'docs/a.md'), 'Agora\n'); };
  const run = (...more) => spawnSync('node', [script, '--root', site, '--docs', '--write', ...more], { encoding: 'utf8' });
  put();
  const plain = run();
  assert.equal(plain.status, 0, plain.stdout + plain.stderr);
  assert.match(plain.stdout, /1 lines rewritten in 1 files.*; 2 lines under website\/ left out \(--website takes them along\)/);
  assert.equal(readFileSync(page, 'utf8'), "Agora'nın sayfası\nAgora\n");
  assert.equal(readFileSync(join(site, 'docs/a.md'), 'utf8'), 'Agora Wing\n');
  put();
  const all = run('--website');
  assert.equal(all.status, 0, all.stdout + all.stderr);
  assert.match(all.stdout, /3 lines rewritten in 2 files/);
  assert.doesNotMatch(all.stdout, /left out/);
  assert.equal(readFileSync(page, 'utf8'), "Agora Wing'in sayfası\nAgora Wing\n");
} finally {
  rmSync(site, { recursive: true, force: true });
}

// --- A suffix the table lacks is never guessed: the line stays as it is, and the script says so.
const unknown = flipLine("Agora'lar yeni", 'tr');
assert.deepEqual(unknown, { line: "Agora'lar yeni", changed: false, unknown: ['lar'] });

// --- Whole text: counts and unknown suffixes by line.
const text = ['# note', 'app-name = Agora', 'a = Agora\'nın', "b = Agora'lar", 'c = fine', ''].join('\n');
const r = flipText(text, 'tr');
assert.equal(r.lines, 2);
assert.deepEqual(r.unknown, [[4, 'lar']]);

// --- The real message files: the table is closed over every suffix they hold today, and the flip is a clean, idempotent rewrite.
const real = spawnSync('node', [script, '--root', repo], { encoding: 'utf8' });
assert.equal(real.status, 0, real.stdout + real.stderr);
assert.match(real.stdout, / 0 suffixes without a rule/, real.stdout);
// The test and doc modes know every suffix the tree holds too, and leave no name in a string for a person to look at.
for (const mode of ['--tests', '--docs']) {
  const m = spawnSync('node', [script, '--root', repo, mode], { encoding: 'utf8' });
  assert.equal(m.status, 0, m.stdout + m.stderr);
  assert.match(m.stdout, / 0 suffixes without a rule/, m.stdout);
}
const dir = mkdtempSync(join(tmpdir(), 'flip-'));
try {
  cpSync(join(repo, 'locales'), join(dir, 'locales'), { recursive: true });
  mkdirSync(join(dir, 'scripts'));
  writeFileSync(join(dir, 'scripts/brand-allowed.txt'), '');
  const before = messageFiles(dir).map(([p]) => readFileSync(join(dir, p), 'utf8'));
  let w = spawnSync('node', [script, '--root', dir, '--write'], { encoding: 'utf8' });
  assert.equal(w.status, 0, w.stdout + w.stderr);
  const after = messageFiles(dir).map(([p]) => readFileSync(join(dir, p), 'utf8'));
  // Only lines that held the name changed: same line count in every file, and a changed line holds ` Wing` where it held `Agora`.
  before.forEach((b, i) => {
    const bl = b.split('\n');
    const al = after[i].split('\n');
    assert.equal(al.length, bl.length);
    bl.forEach((l, j) => { if (l !== al[j]) assert.ok(al[j].includes('Agora Wing'), `${l} -> ${al[j]}`); });
  });
  assert.equal(spawnSync('node', [script, '--root', dir, '--check'], { encoding: 'utf8' }).status, 0, 'a second run changes nothing');
  // check-brand agrees: no bare name is left in the flipped files.
  execFileSync('git', ['init', '-q', dir]);
  execFileSync('git', ['-C', dir, 'add', '-A']);
  const c = spawnSync('node', [brand, '--root', dir, '--strict'], { encoding: 'utf8' });
  assert.equal(c.status, 0, c.stdout);
  // Still valid Fluent, when the web client's bundle is installed (the parser the window uses).
  try {
    const { FluentResource } = createRequire(join(repo, 'apps/web/package.json'))('@fluent/bundle');
    // The bundle's parser drops an entry it cannot read: the same number of messages before and after means none was broken.
    messageFiles(dir).forEach(([p], i) => {
      const was = new FluentResource(before[i]).body.length;
      assert.ok(was > 0, p);
      assert.equal(new FluentResource(after[i]).body.length, was, `${p} lost a message in the flip`);
    });
  } catch (e) {
    if (e.code !== 'MODULE_NOT_FOUND') throw e;
    console.log('flip-brand self-test: @fluent/bundle is not installed here, the Fluent parse is skipped');
  }
} finally {
  rmSync(dir, { recursive: true, force: true });
}
console.log('flip-brand self-test ok');

// Self-test of scripts/flip-brand.mjs (ADR-0188): the closed Turkish suffix table, what is left alone, idempotence, and that the table covers
// every suffix the real message files hold today.
//   node scripts/test-flip-brand.mjs
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync, mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { EN_SUFFIX, TR_SUFFIX, flipLine, flipText, messageFiles } from './flip-brand.mjs';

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

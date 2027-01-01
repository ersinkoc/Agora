// Self-test of scripts/check-brand.mjs (ADR-0188): a throwaway git tree with planted names; each mode must say what it should.
//   node scripts/test-check-brand.mjs
import './own-git.mjs';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const script = join(dirname(fileURLToPath(import.meta.url)), 'check-brand.mjs');
const dir = mkdtempSync(join(tmpdir(), 'brand-'));
const put = (p, text) => { mkdirSync(dirname(join(dir, p)), { recursive: true }); writeFileSync(join(dir, p), text); };
const run = (...args) => spawnSync('node', [script, '--root', dir, ...args], { encoding: 'utf8' });
try {
  execFileSync('git', ['init', '-q', dir]);
  put('scripts/brand-allowed.txt', '# comment\napps/web/index.html\tthe bootstrap title\nlocales/*/main.ftl\tthe term\n');
  put('apps/web/index.html', '<title>Agora</title>\n');
  put('locales/en/main.ftl', 'app-name = Agora\n-brand = Agora\n');
  put('locales/en/web.ftl', [
    '# Agora in a comment is fine',
    'ok-command = Run `agora hub code` or `Agora` in backticks',
    'ok-term = { -brand } is ready',
    'ok-compound = Agora-like and Agora2 and xAgora are other words',
    'bad = Restart Agora on that machine',
    '',
  ].join('\n'));
  put('apps/web/src/a.ts', '// Agora in a comment\nconst ok = 1;\nconst bad = "Welcome to Agora";\n');
  put('apps/web/src/a.test.ts', 'const t = "Agora in a test";\n');
  put('crates/x/src/lib.rs', '/// Agora doc\nfn f() { let s = "Agora"; let r = 1; } // Agora trailing comment\n');
  put('crates/x/tests/t.rs', 'fn t() { let s = "Agora"; }\n');
  // A `#[cfg(test)]` module (and a test-only fn) is test code: its fixtures may name the product; the code after it is scanned again.
  put('crates/x/src/gated.rs', [
    'fn prod() {}',
    '#[cfg(test)]',
    'mod tests {',
    '    fn t() { let a = "Agora"; let b = "{"; }',
    '    fn u() { let c = "Agora"; }',
    '}',
    '#[cfg(test)]',
    '#[allow(dead_code)]',
    'fn only_in_tests() {',
    '    let d = "Agora";',
    '}',
    'fn prod2() { let e = 1; }',
    '',
  ].join('\n'));
  execFileSync('git', ['-C', dir, 'add', '-A']);

  let r = run();
  assert.equal(r.status, 0, 'warn mode never fails');
  assert.match(r.stdout, /3 typed product-name uses outside the allowed places in 3 files \(code-literal 2, bare-ftl 1\)/, r.stdout);
  assert.match(r.stdout, /GREW locales\/en\/web\.ftl: 1 \(baseline 0\), first at line 5/);
  assert.match(r.stdout, /GREW apps\/web\/src\/a\.ts: 1 .* first at line 3/);
  assert.doesNotMatch(r.stdout, /a\.test\.ts|tests\/t\.rs|main\.ftl|index\.html/);

  assert.equal(run('--strict').status, 1, '--strict fails on a hit');
  assert.equal(run('--ratchet').status, 1, '--ratchet fails when there is no baseline for a hit');
  assert.match(run('--write-baseline').stdout, /baseline written: 3 hits in 3 files/);
  execFileSync('git', ['-C', dir, 'add', '-A']);
  r = run('--ratchet');
  assert.equal(r.status, 0, r.stdout);
  put('apps/web/src/a.ts', '// Agora in a comment\nconst bad = "Welcome to Agora";\nconst worse = \'Agora\';\n');
  r = run('--ratchet');
  assert.equal(r.status, 1, 'a second literal line in a file grows past its baseline');
  console.log('check-brand self-test ok');
} finally {
  rmSync(dir, { recursive: true, force: true });
}

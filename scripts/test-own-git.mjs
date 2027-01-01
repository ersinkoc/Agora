// Self-test of scripts/own-git.mjs (t-18770): a script here that makes a git repository of its own never writes into the one the caller's
// git variables name, and every such script takes those variables out first. Uses throwaway repositories only.
//   node scripts/test-own-git.mjs
import { ROUTING } from './own-git.mjs';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const scripts = dirname(fileURLToPath(import.meta.url));
const dir = mkdtempSync(join(tmpdir(), 'own-git-'));
try {
  // A caller's repository, and a script started with the caller's variables that runs `git init` in a folder of its own.
  const init = (name, first) => {
    const caller = join(dir, name), own = join(dir, `${name}-own`);
    mkdirSync(own);
    execFileSync('git', ['init', '-q', caller]);
    const config = join(caller, '.git', 'config');
    const before = readFileSync(config, 'utf8');
    execFileSync(process.execPath, ['--input-type=module', '-e',
      `${first}import { execFileSync } from 'node:child_process'; execFileSync('git', ['init', '-q', ${JSON.stringify(own)}]);`],
    { env: { ...process.env, GIT_DIR: join(caller, '.git'), GIT_WORK_TREE: own } });
    return { same: readFileSync(config, 'utf8') === before, made: existsSync(join(own, '.git')) };
  };
  assert.deepEqual(init('bare', ''), { same: false, made: false }, 'without the import git writes into the caller\'s repository');
  assert.deepEqual(init('kept', `import ${JSON.stringify(pathToFileURL(join(scripts, 'own-git.mjs')).href)}; `), { same: true, made: true });
} finally {
  rmSync(dir, { recursive: true, force: true });
}

// Every script that makes a repository says so in its text: `'init'` or `'clone'` as an argument, or the command itself in a shell script.
const missing = [];
for (const name of readdirSync(scripts)) {
  if (!/\.(mjs|sh)$/.test(name) || name === 'test-own-git.mjs') continue;
  const code = readFileSync(join(scripts, name), 'utf8').split('\n').filter((l) => !/^\s*(\/\/|#)/.test(l)).join('\n');
  if (name.endsWith('.mjs')) {
    if (/'(init|clone)'/.test(code) && code.match(/^import .*$/m)?.[0].trim() !== "import './own-git.mjs';") missing.push(`${name}: its first import is not './own-git.mjs'`);
  } else if (/\bgit (-C \S+ )?(init|clone) /.test(code)) {
    const line = code.match(/^unset (GIT_.*)$/m)?.[1].trim().split(' ') ?? [];
    if (ROUTING.some((key) => !line.includes(key))) missing.push(`${name}: does not unset ${ROUTING.join(' ')}`);
  }
}
// A script that runs itself again inside bubblewrap finds there only what it takes along: this whole folder, so that its imports come too.
const alone = readdirSync(scripts).filter((name) => {
  const code = name.endsWith('.mjs') && name !== 'test-own-git.mjs' ? readFileSync(join(scripts, name), 'utf8') : '';
  return code.includes("'bwrap'") && /^import .*'\.\//m.test(code) && !code.includes("'/scripts'");
});
assert.deepEqual(alone, [], 'a script runs itself in a sandbox without the folder of what it imports');
assert.deepEqual(missing, [], 'a script makes a git repository while the caller\'s git variables are still set');
console.log('own-git self-test ok');

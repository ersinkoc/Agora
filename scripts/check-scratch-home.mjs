// t-10891: a test run's processes never see the person's own home. The browser harness (`startStack`) and rc-smoke give every node
// and agent a scratch home with `scratch-home.mjs`; this check proves that helper isolates the home on this system (a child's
// `os.homedir()` is the scratch folder, also on Windows, where it reads USERPROFILE), and that the check itself fails for an
// environment copied as it is. No browser and no Agora binary: CI runs it on Linux, macOS and Windows.
// It also imports the browser harness before real Git fixture commands: malformed personal settings must not be read, fixture
// identities and unsigned commits must be repository-local, and a script's own later Git overrides must still work.
// And nothing a real node gave its agents, or a supervisor its node, reaches what a script starts (own-node.mjs, t-19540).
//
//   node scripts/check-scratch-home.mjs
import './own-git.mjs';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { OF_A_REAL_NODE } from './own-node.mjs';
import { assertScratchHome, childHome, scratchHomeEnv } from './scratch-home.mjs';

const work = mkdtempSync(join(tmpdir(), 'agt-home-'));
let failed = false;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failed = true;
};
// WebKit needs a scratch home on macOS even in scripts that start no node. A computed engine
// (pw[engine]) can be WebKit too. Keep this check runnable before the web dependencies are installed.
const scripts = fileURLToPath(new URL('.', import.meta.url));
const direct = /(?:\bwebkit|\])\s*\??\.\s*launch(?:PersistentContext|Server)?\s*\(/;
function checkLaunches(dir) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory() && entry.name !== 'node_modules') checkLaunches(path);
    if (!entry.isFile() || !/\.[cm]?js$/.test(entry.name) || path === join(scripts, 'webkit-home.mjs')) continue;
    if (direct.test(readFileSync(path, 'utf8'))) check(false, `use launchWebKit from webkit-home.mjs in ${path}`);
  }
}
try {
  checkLaunches(scripts);
  const scratch = join(work, 'u');
  const env = { ...process.env, ...scratchHomeEnv(scratch) };
  let error;
  try {
    assertScratchHome(env, scratch);
  } catch (e) {
    error = e;
  }
  check(!error, `a child started with the scratch variables has the scratch folder as its home${error ? `: ${error.message}` : ''}`);
  if (process.platform === 'win32') {
    check(env.HOMEDRIVE && env.HOMEPATH && `${env.HOMEDRIVE}${env.HOMEPATH}`.toLowerCase() === env.USERPROFILE.toLowerCase(),
      'HOMEDRIVE and HOMEPATH name the same folder as USERPROFILE');
  }
  // The negative control: the environment as it is shows the person's home, and the check says so.
  check(childHome({ ...process.env }) === homedir(), "a child of an environment copied as it is sees the person's own home");
  let refused = false;
  try {
    assertScratchHome({ ...process.env }, scratch);
  } catch {
    refused = true;
  }
  check(refused, 'the check refuses an environment that leaves the home as it is');
  // HOME alone is not enough on Windows: a child there still reads USERPROFILE.
  if (process.platform === 'win32') {
    let homeOnly = false;
    try {
      assertScratchHome({ ...process.env, HOME: scratch }, scratch);
    } catch {
      homeOnly = true;
    }
    check(homeOnly, 'on Windows, HOME alone leaves the real home visible (why USERPROFILE is set too)');
  }
  // What a real Agora's terminal has in its environment: a program started by a script has none of it, whichever of the two shared files the
  // script imports; without them it has all of it (the negative control).
  const real = Object.fromEntries(OF_A_REAL_NODE.map((key) => [key, join(work, 'the-real-one')]));
  const inherited = (first) => {
    const r = spawnSync(process.execPath, ['--input-type=module', '-e', `${first}
      import { execFileSync } from 'node:child_process';
      process.stdout.write(execFileSync(process.execPath, ['-p', 'JSON.stringify(Object.keys(process.env))'], { env: { ...process.env } }));`],
    { env: { ...process.env, ...real }, encoding: 'utf8', timeout: 15000, windowsHide: true });
    if (r.status !== 0) throw new Error(`could not read a started program's environment: ${r.stderr || r.error}`);
    return OF_A_REAL_NODE.filter((key) => JSON.parse(r.stdout).includes(key));
  };
  check(inherited('').length === OF_A_REAL_NODE.length, "a program started without the shared files has the real node's variables");
  for (const name of ['own-git.mjs', 'scratch-home.mjs', 'browser-harness.mjs']) {
    const left = inherited(`import ${JSON.stringify(new URL(`./${name}`, import.meta.url).href)};`);
    check(!left.length, `a program started after ${name} has none of the real node's variables${left.length ? `: ${left.join(', ')}` : ''}`);
  }
  // Every script that starts a node, a hub or their supervisor comes by own-node.mjs through what it imports.
  const sources = new Map(readdirSync(scripts).filter((name) => name.endsWith('.mjs')).map((name) => [name, readFileSync(join(scripts, name), 'utf8')]));
  const reaches = (name, seen = new Set()) => name === 'own-node.mjs' || (!seen.has(name) && sources.has(name) && !!seen.add(name)
    && [...sources.get(name).matchAll(/(?:^import (?:[^;]*? from )?|\bawait import\()'\.\/([\w.-]+\.mjs)'/gm)].some((m) => reaches(m[1], seen)));
  const starts = [...sources].filter(([, code]) => /\bstartStack\(|'(?:node|hub)',\s*'run'|'supervise',/.test(code)).map(([name]) => name);
  const without = starts.filter((name) => !reaches(name));
  check(starts.length > 100 && !without.length, `all ${starts.length} scripts that start a node or a hub import own-node.mjs, directly or not${without.length ? `; not: ${without.join(', ')}` : ''}`);
  // Browser fixtures can run git before startStack makes a scratch home. Import the real harness in a child with deliberately bad
  // global/system/command settings and a foreign template, then make real commits. No browser, binary, real key or account is used.
  const harness = new URL('./browser-harness.mjs', import.meta.url).href;
  const probe = String.raw`
    import assert from 'node:assert/strict';
    import { execFileSync } from 'node:child_process';
    import { mkdirSync } from 'node:fs';
    import { join } from 'node:path';
    await import(process.argv[1]);
    const root = process.argv[2], mode = process.argv[3], repo = join(root, 'repo');
    const template = process.env.GIT_TEMPLATE_DIR;
    if (mode === 'override') {
      // e2e-start-clone deliberately chooses OpenSSL after importing the harness, so Git for Windows reads its fixture CA.
      process.env.GIT_CONFIG_COUNT = '1';
      process.env.GIT_CONFIG_KEY_0 = 'http.sslBackend';
      process.env.GIT_CONFIG_VALUE_0 = 'openssl';
      await import(process.argv[1]);
    }
    if (mode === 'author') {
      process.env.GIT_AUTHOR_NAME = process.env.GIT_COMMITTER_NAME = 'fixture writer';
      process.env.GIT_AUTHOR_EMAIL = process.env.GIT_COMMITTER_EMAIL = 'fixture@example.com';
    }
    mkdirSync(repo);
    const git = (...args) => execFileSync('git', args, { encoding: 'utf8', timeout: 5000 }).trim();
    git('init', '-q', '-b', 'main', repo);
    const local = (dir, key) => git('-C', dir, 'config', '--local', '--get', key);
    for (const [key, value] of [['user.name', 't'], ['user.email', 't@x'], ['commit.gpgSign', 'false']]) {
      assert.equal(local(repo, key), value);
    }
    if (mode === 'override') assert.equal(git('-C', repo, 'config', '--get', 'http.sslBackend'), 'openssl');
    git('-C', repo, 'commit', '-q', '--allow-empty', '-m', 'fixture');
    assert.equal(git('-C', repo, 'log', '-1', '--format=%an|%ae'), mode === 'author' ? 'fixture writer|fixture@example.com' : 't|t@x');
    const clone = join(root, 'clone');
    git('clone', '-q', repo, clone);
    assert.equal(local(clone, 'user.name'), 't');
    assert.equal(local(clone, 'commit.gpgSign'), 'false');
    process.stdout.write(JSON.stringify({ template }));
  `;
  for (const mode of ['global', 'system', 'command', 'template', 'override', 'author']) {
    const dir = join(work, `git-${mode}`), global = join(dir, 'global'), system = join(dir, 'system');
    const template = join(dir, 'foreign-template');
    mkdirSync(template, { recursive: true });
    writeFileSync(global, mode === 'global' ? '[broken\n' : '');
    writeFileSync(system, mode === 'system' ? '[broken\n' : '');
    writeFileSync(join(template, 'config'), '[user]\nname = foreign\nemail = foreign@example.com\n');
    const env = { ...process.env, ...scratchHomeEnv(join(dir, 'home')),
      GIT_CONFIG_GLOBAL: global, GIT_CONFIG_SYSTEM: system, GIT_CONFIG_NOSYSTEM: '0',
      GIT_CONFIG_COUNT: '2', GIT_CONFIG_KEY_0: 'commit.gpgSign', GIT_CONFIG_VALUE_0: 'true',
      GIT_CONFIG_KEY_1: 'gpg.program', GIT_CONFIG_VALUE_1: 'must-not-exist-fixture-signing-tool',
      GIT_TEMPLATE_DIR: template, GIT_AUTHOR_NAME: 'foreign', GIT_AUTHOR_EMAIL: 'foreign@example.com',
      GIT_COMMITTER_NAME: 'foreign', GIT_COMMITTER_EMAIL: 'foreign@example.com' };
    if (mode === 'command') env.GIT_CONFIG_PARAMETERS = "'unterminated";
    else delete env.GIT_CONFIG_PARAMETERS;
    // A caller's repository-routing variables must not route this negative control into a real checkout either.
    for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_COMMON_DIR', 'GIT_INDEX_FILE']) delete env[key];
    const result = spawnSync(process.execPath, ['--input-type=module', '-e', probe, harness, dir, mode],
      { env, encoding: 'utf8', timeout: 15000, windowsHide: true });
    const ok = result.status === 0;
    check(ok, `browser git ignores ${mode} settings and keeps identity/signing repository-local${ok ? '' : `: ${result.error ?? result.stderr}`}`);
    if (ok) {
      const { template: used } = JSON.parse(result.stdout);
      check(used !== template && !existsSync(used), `the private git template is removed after the ${mode} child ends`);
    }
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);

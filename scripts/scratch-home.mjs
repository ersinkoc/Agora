// A scratch user home for the processes a test run starts (t-10891). A run that copies this process's environment hands the node and
// its agents the person's own home: the node reads `{home}/.claude.json` and the agents' session files there, and a tool such as Claude
// Code reads its login from it, so a screenshot or a log can show the real account. Every script that starts a node or an agent
// gives it these variables instead: HOME (the node's own `home_dir` reads it first, and every Unix tool), USERPROFILE (what Windows
// programs and Node's `os.homedir()` read there) and, on Windows, HOMEDRIVE and HOMEPATH (what older programs build the home from).
import './own-node.mjs';
import { spawnSync } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { parse, resolve } from 'node:path';

/** The variables that make `dir` the user's home for a child process (`dir` is made if it is missing). */
export function scratchHomeEnv(dir, platform = process.platform) {
  const home = resolve(dir);
  mkdirSync(home, { recursive: true });
  const vars = { HOME: home, USERPROFILE: home };
  if (platform === 'win32') {
    const { root } = parse(home);
    vars.HOMEDRIVE = root.replace(/[\\/]+$/, '');
    vars.HOMEPATH = home.slice(vars.HOMEDRIVE.length) || '\\';
  }
  return vars;
}

/** The home a child started with `env` sees, as Node's `os.homedir()` says it (USERPROFILE on Windows, HOME elsewhere). */
export function childHome(env) {
  const r = spawnSync(process.execPath, ['-e', 'process.stdout.write(require("os").homedir())'], { env, encoding: 'utf8' });
  if (r.status !== 0) throw new Error(`could not read a child's home: ${r.stderr || r.error}`);
  return r.stdout;
}

const same = (a, b) => process.platform === 'win32' || process.platform === 'darwin'
  ? resolve(a).toLowerCase() === resolve(b).toLowerCase()
  : resolve(a) === resolve(b);

/** Throws unless a child started with `env` has `dir` as its home, and not the person's own (this process's `os.homedir()`). */
export function assertScratchHome(env, dir) {
  const seen = childHome(env);
  if (!same(seen, dir)) throw new Error(`a scratch run's home is ${seen}, not its scratch folder ${dir}`);
  if (same(seen, homedir())) throw new Error(`a scratch run can see the person's own home (${seen})`);
}

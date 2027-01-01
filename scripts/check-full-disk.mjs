// What Agora does when its disk is full, run by hand on Linux: the hub and the local service are started while their folder has no room,
// wait for it under their supervisors, and come back by themselves; the agent runs on through all of it.
//
//   node scripts/check-full-disk.mjs --agora <agora program> --fake-agent <agora-fake-agent program>
//
// Everything runs in bubblewrap (`bwrap`), without a network and with small file systems in memory as its only writable places: no disk,
// home or running Agora of this machine is touched. It takes a bit over a minute, because a supervisor looks for room once a minute.
import './own-git.mjs';
import { spawn, spawnSync, execFileSync } from 'node:child_process';
import { closeSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, rmSync, statfsSync, writeFileSync, writeSync } from 'node:fs';
import { connect } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const sleep = ms => new Promise(r => setTimeout(r, ms));

function outside() {
  const arg = name => { const i = process.argv.indexOf(name); return i > 0 ? process.argv[i + 1] : undefined; };
  const agora = arg('--agora'), fake = arg('--fake-agent');
  if (process.platform !== 'linux' || !agora || !fake) {
    console.error('usage (Linux): node scripts/check-full-disk.mjs --agora <program> --fake-agent <program>');
    return 2;
  }
  const stage = mkdtempSync(join(tmpdir(), 'agora-full-disk-'));
  try {
    copyFileSync(resolve(agora), join(stage, 'agora'));
    copyFileSync(resolve(fake), join(stage, 'agora-fake-agent'));
    const MB = 1024 * 1024;
    const r = spawnSync('bwrap', [
      '--unshare-all', '--new-session', '--die-with-parent', '--clearenv',
      '--ro-bind', '/usr', '/usr', '--symlink', 'usr/bin', '/bin', '--symlink', 'usr/lib', '/lib', '--symlink', 'usr/lib64', '/lib64',
      '--ro-bind', '/etc', '/etc', '--dev', '/dev', '--proc', '/proc',
      '--size', String(96 * MB), '--tmpfs', '/small', '--size', String(256 * MB), '--tmpfs', '/tmp', '--size', String(64 * MB), '--tmpfs', '/other',
      '--ro-bind', stage, '/stage', '--ro-bind', dirname(fileURLToPath(import.meta.url)), '/scripts', '--ro-bind', dirname(dirname(process.execPath)), '/node',
      '--setenv', 'PATH', '/node/bin:/usr/bin', '--setenv', 'HOME', '/other', '--setenv', 'AGORA_LANG', 'en', '--setenv', 'HOSTNAME', 'box',
      '--setenv', 'AGORA_FULL_DISK_INSIDE', '1', '--chdir', '/other', '/node/bin/node', '/scripts/check-full-disk.mjs',
    ], { stdio: 'inherit' });
    if (r.error) console.error(`bwrap: ${r.error.message}`);
    return r.status ?? 1;
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

async function inside() {
  const BIN = '/stage/agora', HOME = '/small/home', HUB = '/small/hub', PROJECT = '/small/project', PORT = 7555, FILL = '/small/fill';
  const began = Date.now();
  const log = text => console.log(`[${((Date.now() - began) / 1000).toFixed(0).padStart(3)} s] ${text}`);
  const env = {
    ...process.env, TMPDIR: '/tmp', AGORA_HOME: HOME,
    GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@example.com', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@example.com',
  };
  const run = (...args) => { const r = spawnSync(BIN, args, { env, timeout: 30_000, encoding: 'utf8' }); return `${r.stdout}${r.stderr}`.trim(); };
  const until = async (what, f, ms) => {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(300)) if (await f()) return;
    throw new Error(`not within ${ms / 1000} s: ${what}`);
  };
  let failed = 0;
  const check = (what, ok, more = '') => { log(`${ok ? 'ok    ' : 'FAILED'} ${what}${ok ? '' : `\n${more}`}`); if (!ok) failed++; };

  for (const d of [`${HOME}/manifests`, `${HOME}/data`, `${HOME}/logs`, `${HOME}/run`, HUB, PROJECT]) mkdirSync(d, { recursive: true, mode: 0o700 });
  writeFileSync('/other/tick.sh', 'i=0; while :; do i=$((i+1)); echo "tick $i"; echo $i > /other/ticks; sleep 1; done\n');
  writeFileSync(`${HOME}/manifests/ticker.toml`, 'kind = "ticker"\ndisplay_name = "ticker"\nversion = "1"\nmin_engine = 1\n[process]\nlaunch = ["sh", "/other/tick.sh"]\n');
  for (const a of [['init', '-q', '-b', 'main'], ['commit', '-q', '--allow-empty', '-m', 'init']]) execFileSync('git', ['-C', PROJECT, ...a], { env });
  writeFileSync(`${HOME}/machine.toml`, `roles = ["hub", "node"]\nui = "none"\nhub_dir = "${HUB}"\nhub_listen = "127.0.0.1:${PORT}"\nnode_projects = ["${PROJECT}"]\n`);

  // As a service manager starts them.
  const supervise = role => {
    const child = spawn(BIN, ['supervise', role, '--home', HOME, '--log'], { env, stdio: ['ignore', 'inherit', 'inherit'] });
    child.runs = () => child.exitCode === null && child.signalCode === null;
    return child;
  };
  const childOf = sup => { try { return Number(readFileSync(`/proc/${sup.pid}/task/${sup.pid}/children`, 'utf8').trim().split(' ')[0]) || 0; } catch { return 0; } };
  const answers = () => new Promise(ok => { const s = connect(PORT, '127.0.0.1'); s.once('connect', () => { s.destroy(); ok(true); }); s.once('error', () => ok(false)); });
  const lines = (role, words) => { try { return readFileSync(`${HOME}/logs/${role}.log`, 'utf8').split(words).length - 1; } catch { return 0; } };
  const ticks = () => Number(readFileSync('/other/ticks', 'utf8'));

  const fill = () => {
    const fd = openSync(FILL, 'a');
    for (const n of [1 << 20, 1 << 16, 4096, 512]) for (;;) { try { if (writeSync(fd, Buffer.alloc(n, 1)) < n) break; } catch { break; } }
    closeSync(fd);
  };

  const sups = {};
  let filling;
  try {
    sups.hub = supervise('hub');
    await until('the hub answers', answers, 60_000);
    const code = run('hub', 'code', '--hub-dir', HUB).match(/[A-Z0-9]{4}-[A-Z0-9]{4}/)?.[0];
    run('node', 'enroll', '--hub', `wss://localhost:${PORT}`, '--ca', `${HUB}/ca.pem`, '--code', code, '--id', 'box');
    sups.node = supervise('node');
    await until('an agent starts', () => /agent-\d+/.test(run('agent', 'start', 'ticker', '--cwd', PROJECT)), 60_000);
    await until('the agent works', () => existsSync('/other/ticks'), 20_000);
    log('the hub, the local service and an agent run');

    const stop = async (role, signal = 'SIGTERM') => {
      const asked = Date.now();
      sups[role].kill(signal);
      await until(`the supervisor of the ${role} stops`, () => !sups[role].runs(), 30_000);
      return Date.now() - asked;
    };
    // Without a clean end, as at a power cut: a service that tidied up may find just enough room in what it removes.
    await stop('node', 'SIGKILL');
    await stop('hub', 'SIGKILL');
    await sleep(500);
    fill();
    filling = setInterval(fill, 100);
    log(`the disk is full: ${statfsSync('/small').bavail} blocks free; both supervisors start now, as after a login`);
    for (const role of ['hub', 'node']) sups[role] = supervise(role);
    await sleep(4000);
    const said = run();
    check('a plain `agora` beside them says what they wait for', said.includes('it waits for free space') && !said.includes('did not start'), said);
    await sleep(4000);
    for (const role of ['hub', 'node']) check(`the supervisor of the ${role} waits`, sups[role].runs() && !childOf(sups[role]), `exit ${sups[role].exitCode}, child ${childOf(sups[role])}`);
    if (failed) throw new Error('nothing waits for room, so nothing can come back');
    const status = run('status');
    check('`agora status` says that both wait for free space', status.split('it waits for free space').length === 3, status);
    const before = ticks();
    await sleep(2500);
    check('the agent runs on', ticks() > before, `${before}, then ${ticks()}`);
    const took = await stop('node');
    check('a stop ends the wait at once', took < 3000 && sups.node.exitCode === 0, `${took} ms, exit ${sups.node.exitCode}`);
    sups.node = supervise('node');
    await sleep(3000);

    clearInterval(filling);
    rmSync(FILL);
    log('there is room again');
    await until('the hub comes back by itself', answers, 75_000);
    await until('the local service comes back by itself', () => /ticker/.test(run('agent', 'list')), 75_000);
    check('both came back by themselves', sups.hub.runs() && sups.node.runs());
    for (const role of ['hub', 'node']) check(`the ${role} log says once that there is room again`, lines(role, 'there is room on the disk again') === 1, readFileSync(`${HOME}/logs/${role}.log`, 'utf8').slice(-3000));
    const after = ticks();
    await sleep(2500);
    check('the agent still runs', ticks() > after && /ticker/.test(run('agent', 'list')));
    check('nothing says any more that something waits', !run('status').includes('it waits for free space'));
  } catch (e) {
    check(e.message, false, ['hub', 'node'].map(r => { try { return `${r}: ${readFileSync(`${HOME}/logs/${r}.log`, 'utf8').slice(-2500)}`; } catch { return ''; } }).join('\n'));
  }
  clearInterval(filling);
  for (const s of Object.values(sups)) s.kill('SIGKILL');
  log(failed ? `${failed} FAILED` : 'all good');
  return failed ? 1 : 0;
}

process.exit(process.env.AGORA_FULL_DISK_INSIDE ? await inside() : outside());

// The rehearsal of an update, run before a release is published: from versions people run to the candidate, with agents at work.
// Linux only. Everything runs in a sandbox (bubblewrap) with its own processes, network and home: no installed service, no person's
// home, no real agent, account or hub is seen. Nothing is started outside it, and it takes all it started with it when it ends.
//
//   cargo build -p agora-fake-agent
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chromium> \
//     node scripts/update-rehearsal.mjs --from 0.3.96 --from 0.3.97 --to 0.3.98 [--events 1000000] [--copied-program] [--keep]
//   --from, --to   a published version (downloaded with `gh`, its checksum and the release key's signature verified) or the path of a
//                  program built here. Each --from is a run of its own; the runs go side by side.
//   --events N     a hub with much data: N events of one machine that is away are put into the stopped hub's database first
//   --copied-program  the second machine's service runs a copy of the program (docs/guides/install.md), replaced beside
//                  `agora update`; see "What it does not show"
//   --mixed HUB,NODE  machines that stay on different versions (each a version or a program, as above): desk's hub and node are HUB,
//                  lin's node is NODE, and nothing is updated; --to is what `agora update --check` finds. It may stand without --from
//   --keep         keeps the scratch folders (they are kept after a failure too)
// AGORA_FAKE_AGENT names another fake agent (default target/debug/agora-fake-agent). Exit 1 when one check is false.
//
// Two machines, `desk` (hub and node) and `lin` (node), under `agora supervise` as their systemd units run them: SIGTERM, then a new
// start. Eight fake agents: on desk two chats (one in the middle of a turn), two mesh peers and a terminal that prints ten lines a
// second; on lin a chat, a peer and that terminal. A window stays open without a reload. Order: desk's hub, then desk's node; lin stays
// on the old version beside the new hub; then lin. After each step: the same agent processes, conversations, terminals (their first
// line too), messages both ways, a mesh wait held over the restart, `agora status`, `agora doctor`, `agora agent list`.
//
// What it does not show: macOS and Windows; systemd itself; the root step of a machine whose services run a root-owned copy (the
// protected updater, its path unit and the AppArmor profile need root and change the machine: --copied-program only replaces the copy
// the way the printed `install` line does); real agents and accounts.
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import net from 'node:net';
import { homedir, tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

// Prints ten numbered lines a second and keeps the last number in the file it is given.
const TICK = `import sys, time, os
n = 0
while True:
    n += 1; print('tick', n)
    open(sys.argv[1] + '.t', 'w').write(str(n)); os.replace(sys.argv[1] + '.t', sys.argv[1]); time.sleep(.1)
`;
const self = fileURLToPath(import.meta.url);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const TARGET = { x64: 'x86_64-unknown-linux-gnu', arm64: 'aarch64-unknown-linux-gnu' }[process.arch];
const FILE = `agora-${TARGET}`;
const sha256 = (f) => createHash('sha256').update(fs.readFileSync(f)).digest('hex');
const versionOf = (program) => /(\d+\.\d+\.\d+)/.exec(execFileSync(program, ['--version']).toString())[1];

if (process.argv[2] === '--inside') await inside(JSON.parse(process.argv[3]));
else await outside(process.argv.slice(2));

// ---- outside the sandbox: the programs, then one sandbox for each old version ----

async function outside(argv) {
  const usage = (why) => { console.error(`${why}\nusage: node scripts/update-rehearsal.mjs [--from VERSION|PROGRAM …] [--mixed HUB,NODE …] --to VERSION|PROGRAM [--events N] [--copied-program] [--keep]`); process.exit(2); };
  const from = [], mixed = []; let to, events = 0, copied = false, keep = false;
  for (let i = 0; i < argv.length; i++) {
    const value = () => argv[++i] ?? usage(`${argv[i - 1]} needs a value`);
    if (argv[i] === '--from') from.push(value());
    else if (argv[i] === '--mixed') { const pair = value().split(','); if (pair.length !== 2 || !pair.every(Boolean)) usage('--mixed takes HUB,NODE'); mixed.push(pair); }
    else if (argv[i] === '--to') to = value();
    else if (argv[i] === '--events') { events = Number(value()); if (!Number.isInteger(events) || events < 1) usage('--events takes a whole number'); }
    else if (argv[i] === '--copied-program') copied = true;
    else if (argv[i] === '--keep') keep = true;
    else usage(`unknown: ${argv[i]}`);
  }
  if (process.platform !== 'linux' || !TARGET) usage('this rehearsal runs on Linux (x86_64 or arm64) only');
  if (!(from.length || mixed.length) || !to) usage('--to, and --from or --mixed, are needed');
  const root = path.resolve(path.dirname(self), '..');
  const fake = path.resolve(process.env.AGORA_FAKE_AGENT ?? path.join(root, 'target/debug/agora-fake-agent'));
  const pw = path.resolve(process.env.PW_DIR ?? path.join(root, 'apps/web'));
  const chrome = path.resolve(process.env.CHROME ?? path.join(homedir(), '.cache/ms-playwright/chromium-1248/chrome-linux64/chrome'));
  for (const [f, what] of [[fake, 'the fake agent: cargo build -p agora-fake-agent, or AGORA_FAKE_AGENT'], [path.join(pw, 'node_modules/playwright-core'), 'PW_DIR'], [chrome, 'CHROME']]) if (!fs.existsSync(f)) usage(`missing ${f} (${what})`);
  try { execFileSync('bwrap', ['--version'], { stdio: 'ignore' }); } catch { usage('bwrap (bubblewrap) is not installed'); }

  const work = fs.mkdtempSync(path.join(tmpdir(), 'agora-rehearsal-'));
  const programs = path.join(work, 'p'); fs.mkdirSync(path.join(programs, 'rel'), { recursive: true });
  fs.copyFileSync(fake, path.join(programs, 'agora-fake-agent')); fs.chmodSync(path.join(programs, 'agora-fake-agent'), 0o755);
  fs.writeFileSync(path.join(programs, 'tick.py'), TICK);
  const signers = path.join(root, 'docs/security/release-key.pub');
  const verify = (dir, file, namespace) => execFileSync('ssh-keygen', ['-Y', 'verify', '-f', signers, '-I', 'agora-release', '-n', namespace, '-s', path.join(dir, `${file}.sig`)], { input: fs.readFileSync(path.join(dir, file)), stdio: ['pipe', 'ignore', 'inherit'] });
  const fetched = new Map();
  const get = (what) => {
    if (fetched.has(what)) return fetched.get(what);
    let got;
    if (/^\d+\.\d+\.\d+$/.test(what)) {
      const dir = path.join(work, `dl-${what}`);
      execFileSync('gh', ['release', 'download', `v${what}`, '-D', dir, '-p', `${FILE}*`, '-p', 'agora-manifest.json*'], { cwd: root, stdio: ['ignore', 'inherit', 'inherit'] });
      if (fs.readFileSync(path.join(dir, `${FILE}.sha256`), 'utf8').split(/\s/)[0] !== sha256(path.join(dir, FILE))) throw new Error(`${what}: wrong checksum`);
      verify(dir, FILE, 'file'); verify(dir, 'agora-manifest.json', 'agora-release-manifest');
      got = { dir, program: path.join(dir, FILE), published: true };
    } else {
      got = { program: path.resolve(what), published: false };
      try { fs.accessSync(got.program, fs.constants.X_OK); } catch { throw new Error(`${what} is neither a version nor a program that can be run`); }
    }
    if (got.published) fs.chmodSync(got.program, 0o755);
    fetched.set(what, got); return got;
  };
  let failed = false;
  try {
    const next = get(to); const nextVersion = versionOf(next.program); const rel = path.join(programs, 'rel');
    fs.copyFileSync(next.program, path.join(programs, 'new')); fs.chmodSync(path.join(programs, 'new'), 0o755);
    if (next.published) for (const f of fs.readdirSync(next.dir)) fs.copyFileSync(path.join(next.dir, f), path.join(rel, f));
    else {
      // A program built here has no published signature: a test key signs it, pinned in each scratch home in place of the program's own.
      const key = path.join(work, 'key'); execFileSync('ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-C', 'rehearsal', '-f', key]);
      const p = path.join(rel, FILE), m = path.join(rel, 'agora-manifest.json'); fs.copyFileSync(next.program, p);
      const sign = (f, namespace) => execFileSync('ssh-keygen', ['-Y', 'sign', '-q', '-f', key, '-n', namespace, f], { stdio: 'ignore' });
      fs.writeFileSync(`${p}.sha256`, `${sha256(p)}  ${FILE}\n`); sign(p, 'file');
      fs.writeFileSync(m, `${JSON.stringify({ format: 1, version: nextVersion, channel: 'stable', published_ms: Date.now() - 7_200_000, targets: [{ target: TARGET, file: FILE, size: fs.statSync(p).size, sha256: sha256(p) }] })}\n`); sign(m, 'agora-release-manifest');
      fs.copyFileSync(`${key}.pub`, path.join(programs, 'release-key'));
    }
    const runs = [...from.map((what) => [what]), ...mixed].map((pair, i) => {
      const [desk, lin = desk] = pair.map((what, j) => {
        const { program } = get(what), name = `old-${i}-${j}`; fs.copyFileSync(program, path.join(programs, name)); fs.chmodSync(path.join(programs, name), 0o755);
        return { program: `/p/${name}`, version: versionOf(program) };
      });
      return { old: desk.version, next: nextVersion, program: desk.program, other: pair[1] && lin, events, copied, w: path.join(work, `w${i}`), log: path.join(work, `run-${i}.log`) };
    });
    const codes = await Promise.all(runs.map((r) => new Promise((done) => {
      fs.mkdirSync(r.w); const out = fs.openSync(r.log, 'w');
      // The limit grows with the data: a million events take about half a minute to write and to read back.
      const limit = 400 + Math.ceil(events / 20_000);
      const c = spawn('bwrap', ['--ro-bind', '/usr', '/usr', '--ro-bind', '/etc', '/etc', '--symlink', 'usr/bin', '/bin', '--symlink', 'usr/sbin', '/sbin', '--symlink', 'usr/lib', '/lib', '--symlink', 'usr/lib64', '/lib64',
        '--proc', '/proc', '--dev', '/dev', '--tmpfs', '/tmp', '--tmpfs', '/run', '--ro-bind', programs, '/p', '--bind', r.w, '/w', '--ro-bind', self, '/rehearsal.mjs', '--ro-bind', process.execPath, '/node',
        '--ro-bind', pw, '/pw', '--ro-bind', path.dirname(chrome), '/chrome', '--chdir', '/w', '--unshare-pid', '--unshare-net', '--unshare-ipc', '--die-with-parent', '--new-session', '--clearenv',
        '--setenv', 'HOME', '/w/home', '--setenv', 'PATH', '/usr/bin:/bin', '--setenv', 'LANG', 'C.UTF-8',
        '/usr/bin/timeout', String(limit), '/node', '--no-warnings', '/rehearsal.mjs', '--inside', JSON.stringify({ ...r, chrome: `/chrome/${path.basename(chrome)}` })], { stdio: ['ignore', out, out] });
      c.on('error', () => done(1)); c.on('close', (code) => done(code ?? 1));
    })));
    runs.forEach((r, i) => {
      const text = fs.readFileSync(r.log, 'utf8'), lines = text.split('\n'), ok = lines.filter((l) => l.startsWith('TRUE ')).length;
      console.log(`\n${r.other ? `hub ${r.old}, node ${r.other.version}` : `${r.old} -> ${r.next}`}: ${ok} true, ${lines.filter((l) => l.startsWith('FALSE ')).length} false, exit ${codes[i]}`);
      for (const l of lines) if (/^(FALSE |TIME |NOTE )/.test(l)) console.log(`  ${l}`);
      // A run that ended early must not pass for its few true lines.
      if (codes[i] !== 0 || !lines.includes('COMPLETE')) { failed = true; console.log(codes[i] === 124 ? '  it ran out of time' : `  the last lines:\n${lines.slice(-12).map((l) => `    ${l}`).join('\n')}`); }
    });
  } catch (e) { failed = true; console.error(e.stack ?? e); }
  if (failed || keep) console.log(`\nkept: ${work} (run-*.log, w*/*.png)`);
  else fs.rmSync(work, { recursive: true, force: true });
  process.exit(failed ? 1 : 0);
}

// ---- inside the sandbox: /p the programs, /w the scratch folder ----

async function inside({ old: OLD, next: NEW, program: OLD_PROGRAM, other, events, copied, chrome }) {
  const PORT = 7443, PROJECT = '6f0d8c1e-2a59-4a7e-9d3a-0c1d2e3f4a5b';
  let bad = 0;
  const check = (what, ok, more = '') => { if (!ok) bad++; console.log(`${ok ? 'TRUE ' : 'FALSE'} ${what}${ok ? '' : `  << ${String(more).slice(0, 900).replace(/\n/g, ' | ')}`}`); return ok; };
  const until = async (f, s = 40, every = 200) => { for (const end = Date.now() + s * 1000; ;) { let v; try { v = await f(); } catch { v = null; } if (v) return v; if (Date.now() > end) return null; await sleep(every); } };
  const read = (f) => { try { return fs.readFileSync(f, 'utf8'); } catch { return ''; } };

  // The release address: the candidate's files, as the release host serves them.
  const releases = http.createServer((q, r) => {
    const u = decodeURIComponent(new URL(q.url, 'http://h').pathname);
    if (u === '/latest') return r.writeHead(302, { location: `/tag/v${NEW}` }).end();
    if (u.startsWith('/tag/')) return r.writeHead(200).end('ok');
    const f = `/p/rel/${path.basename(u)}`;
    if (!fs.existsSync(f)) return r.writeHead(404).end();
    return r.writeHead(200, { 'content-length': fs.statSync(f).size }).end(fs.readFileSync(f));
  });
  await new Promise((ok) => releases.listen(0, '127.0.0.1', ok));

  const run = (cmd, args, env, ms = 60000) => new Promise((done) => {
    const c = spawn(cmd, args, { env, stdio: ['ignore', 'pipe', 'pipe'] }); let out = '';
    c.stdout.on('data', (d) => { out += d; }); c.stderr.on('data', (d) => { out += d; });
    const t = setTimeout(() => { out += '\n[TIMED OUT]'; c.kill('SIGKILL'); }, ms);
    c.on('close', (code) => { clearTimeout(t); done({ code, out: out.trim() }); });
  });
  const machine = (id, roles, copy = false, program = OLD_PROGRAM) => {
    const home = `/w/${id}`, prog = `${home}/prog/agora`, service = copy ? `/w/step-${id}/agora` : prog, proj = `/w/p-${id}`, user = `/w/u-${id}`;
    for (const d of [`${home}/manifests`, `${home}/data`, `${home}/hub`, path.dirname(prog), path.dirname(service), proj, user]) fs.mkdirSync(d, { recursive: true });
    for (const p of new Set([prog, service])) { fs.copyFileSync(program, p); fs.chmodSync(p, 0o755); }
    if (fs.existsSync('/p/release-key')) for (const d of [home, `${home}/hub`]) fs.copyFileSync('/p/release-key', `${d}/release-key`);
    const env = { PATH: `${path.dirname(prog)}:/usr/bin:/bin`, HOME: user, USER: 'rehearsal', AGORA_HOME: home, AGORA_LANG: 'en', LANG: 'C.UTF-8', TMPDIR: '/tmp', HOSTNAME: id, AGORA_NO_BROWSER: '1',
      AGORA_RELEASE_URL: `http://127.0.0.1:${releases.address().port}`, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
    fs.writeFileSync(`${proj}/.agent-project.json`, `${JSON.stringify({ project_id: PROJECT })}\n`);
    for (const a of [['init', '-q', '-b', 'main'], ['add', '-A'], ['commit', '-q', '-m', 'init']]) execFileSync('git', ['-C', proj, ...a], { env });
    const kind = (k, s) => fs.writeFileSync(`${home}/manifests/${k}.toml`, `kind = "${k}"\ndisplay_name = "Rehearsal ${k}"\nversion = "1"\nmin_engine = 1\n${s}\n`);
    fs.writeFileSync('/w/up.toml', '[[frame]]\ntext = "up\\n"\ndelay_ms = 6000000\n');
    kind('peer', '[process]\nlaunch = ["/p/agora-fake-agent", "--script", "/w/up.toml", "--relay"]\n[mcp]\nmethod = "cli_flag"\npath = ".agora-mcp.json"\nformat = "json"\nflag = ["--mcp-config", "{config_file}"]');
    kind('chat', '[adapter]\ncommand = ["/p/agora-fake-agent", "--adapter"]');
    kind('turns', '[adapter]\ncommand = ["/p/agora-fake-agent", "--adapter", "--turns"]'); // a prompt behind its turn waits at the node
    kind('tick', `[process]\nlaunch = ["/usr/bin/python3", "-u", "/p/tick.py", "/w/tick-${id}"]`);
    fs.writeFileSync(`${home}/machine.toml`, `roles = ${roles}\nui = "none"\nhub_listen = "127.0.0.1:${PORT}"\nhub_dir = "${home}/hub"\nnode_projects = ["${proj}"]\nresume = "auto"\n`);
    const m = { id, home, proj, env, service, program, services: {} };
    m.agora = (...a) => run(prog, a, env);
    m.typed = async (...a) => { const r = await m.agora(...a); console.log(`\n[${id}] $ agora ${a.join(' ')}\n${r.out.replace(/^/gm, '    ')}\n    (exit ${r.code})`); return r; };
    // As a person types it: with a terminal, which `agora update` asks for before it makes `wing`.
    m.inTerminal = async (line) => { const r = await run('/usr/bin/script', ['-qec', line, '/dev/null'], env); console.log(`\n[${id}, in a terminal] $ ${line}\n${r.out.replace(/^/gm, '    ')}\n    (exit ${r.code})`); return r; };
    m.up = (role) => {
      const log = fs.openSync(`/w/${id}-${role}.log`, 'a');
      const c = spawn(service, ['supervise', role], { env, detached: true, stdio: ['ignore', log, log] });
      m.services[role] = { c, gone: new Promise((ok) => c.on('exit', ok)) };
    };
    // systemd's restart with KillMode=process: SIGTERM to the supervisor, its end, a new start.
    m.stop = async (role) => { m.services[role].c.kill('SIGTERM'); await m.services[role].gone; };
    m.restart = async (role) => { await m.stop(role); m.up(role); };
    m.runs = (role, v, since = 0) => until(() => read(`${home}/run/${role}.version`).includes(v) && fs.statSync(`${home}/run/${role}.version`).mtimeMs >= since, 120, 50);
    m.start = async (k) => { const r = await m.agora('agent', 'start', k, '--cwd', proj); const a = /agent-\d+/.exec(r.out)?.[0]; if (!a) console.log('did not start', id, k, r.out); return a; };
    return m;
  };
  // Each fake agent as "pid:start time", so a new process with an old pid counts as new.
  const agents = () => fs.readdirSync('/proc').filter((p) => /^\d+$/.test(p)).flatMap((pid) => {
    const line = read(`/proc/${pid}/cmdline`).replaceAll('\0', ' ');
    return /^\/p\/agora-fake-agent|tick\.py/.test(line) ? [`${pid}:${read(`/proc/${pid}/stat`).split(' ')[21]}`] : [];
  }).sort().join(',');
  // One MCP client on an agent's socket, by the program that agent was started with, as a running agent keeps it over an update.
  const client = (m, a, program = m.program) => {
    const c = spawn(program, ['mesh', 'stdio', '--socket', `${m.home}/r/${a}.sock`], { env: { ...m.env, AGORA_HOME: '/w/none' }, stdio: ['pipe', 'pipe', 'ignore'] });
    let out = '', n = 1; c.stdout.on('data', (d) => { out += d; });
    const send = (x) => c.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...x })}\n`);
    send({ id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'rehearsal', version: '1' } } }); send({ method: 'notifications/initialized' });
    const call = async (name, args, s = 30) => {
      const id = ++n; send({ id, method: 'tools/call', params: { name, arguments: args } });
      const line = await until(() => out.split('\n').find((l) => l.includes(`"id":${id},`) || l.includes(`"id":${id}}`)), s, 50);
      return line ? (JSON.parse(line).result?.content?.map((x) => x.text).join(' ') ?? line) : '(no answer)';
    };
    return { end: () => c.kill(), call };
  };
  const listening = () => new Promise((ok) => { const s = net.connect(PORT, '127.0.0.1'); s.once('connect', () => { s.destroy(); ok(true); }); s.once('error', () => ok(false)); });
  const gaps = []; let watching = true;
  (async () => { let since = 0; while (watching) { const up = await listening(); if (!up && !since) since = Date.now(); if (up && since) { gaps.push(Date.now() - since); since = 0; } await sleep(20); } })();

  let browser;
  try {
    const desk = machine('desk', '["hub", "node"]'), lin = machine('lin', '["node"]', copied, other?.program);
    desk.up('hub'); await until(listening, 30);
    const enroll = async (m) => {
      const code = /[A-Z0-9]{4}-[A-Z0-9]{4}/.exec((await desk.agora('hub', 'code', '--hub-dir', '/w/desk/hub')).out)?.[0];
      const r = await m.agora('node', 'enroll', '--hub', `wss://localhost:${PORT}`, '--ca', '/w/desk/hub/ca.pem', '--code', code, '--id', m.id); check(`${m.id} joins`, r.code === 0, r.out);
    };
    if (events) await manyEvents(machine('away', '["node"]'), enroll, desk, { events, until, listening, check });
    await enroll(desk); await enroll(lin); desk.up('node'); lin.up('node'); await desk.runs('node', OLD); await lin.runs('node', other?.version ?? OLD);
    await until(async () => (await desk.agora('status')).out.includes('connected to'), 30);
    const a = {};
    for (const [k, m, w] of [['p0', desk, 'peer'], ['p1', desk, 'peer'], ['chat', desk, 'chat'], ['busy', desk, 'chat'], ['tick', desk, 'tick'], ['lp', lin, 'peer'], ['lc', lin, other ? 'turns' : 'chat'], ['lt', lin, 'tick']]) a[k] = await m.start(w);
    if (!check('eight agents start', Object.values(a).every(Boolean), JSON.stringify(a))) throw new Error('setup');
    await sleep(1500);
    await desk.agora('agent', 'prompt', a.chat, 'hello-before'); await desk.agora('agent', 'prompt', a.busy, 'hold:STARTED|FINISHED'); await lin.agora('agent', 'prompt', a.lc, 'hello-lin'); await sleep(1500);

    browser = await createRequire('/pw/x.js')('playwright-core').chromium.launch({ executablePath: chrome, args: ['--no-sandbox'] });
    const page = await (await browser.newContext({ locale: 'en', ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } })).newPage(); page.setDefaultTimeout(15000);
    let shut = 0; const off = [];
    // Connected again means the hub said something on the new connection, not that the window tried one.
    page.on('websocket', (w) => { w.on('framereceived', () => { if (shut) { off.push(Date.now() - shut); shut = 0; } }); w.on('close', () => { shut ||= Date.now(); }); });
    const signIn = async (w) => {
      const code = /app: (\S+) \(/.exec((await desk.agora('hub', 'login', '--hub-dir', '/w/desk/hub')).out)?.[1] ?? 'none';
      await w.goto(`https://localhost:${PORT}/`); await w.fill('input', code); await w.click('button[type=submit]'); await sleep(3000);
    };
    await signIn(page);
    const rows = async () => (await page.locator('.xterm-rows:visible').allTextContents()).join(' ');
    // By the address's hash only: the window is never reloaded.
    const see = async (m, k) => { await page.evaluate((h) => { location.hash = h; }, `#/agent/${encodeURIComponent(`${m.id}/${a[k]}`)}`); await sleep(1500); return `${await rows()} ${await page.locator('body').innerText()}`; };
    const ticks = (s) => [...s.matchAll(/tick (\d+)/g)].map((x) => +x[1]);
    const look = async (name) => {
      for (const [k, m, w] of [['chat', desk, 'hello-before'], ['busy', desk, 'STARTED'], ['lc', lin, 'hello-lin']]) {
        const s = await until(async () => { const t = await see(m, k); return t.includes(w) && t; }, 12); check(`${name}: the conversation of ${m.id}'s ${k} is there`, !!s, s ?? await see(m, k));
      }
      for (const [k, m] of [['tick', desk], ['lt', lin]]) {
        const s = await until(async () => { const t = await see(m, k); return ticks(t).length && t; }, 12) ?? '';
        const n = Math.max(0, ...ticks(s)); await sleep(1200); const later = Math.max(0, ...ticks(await rows())); check(`${name}: ${m.id}'s terminal goes on (tick ${n} to ${later})`, n > 0 && later > n, s.slice(0, 500));
      }
      await page.screenshot({ path: `/w/${name.replace(/\W+/g, '-')}.png` });
    };
    const top = async (name) => {
      for (const [m, k] of [[desk, 'tick'], [lin, 'lt']]) {
        await see(m, k); await page.locator('.xterm-helper-textarea:visible').last().focus();
        let low = Infinity; for (let i = 0; i < 60 && low > 3; i++) { await page.keyboard.press('Shift+PageUp'); await sleep(120); low = Math.min(low, ...ticks(await rows())); }
        check(`${name}: ${m.id}'s terminal, scrolled up in the window, begins at tick ${low}`, low <= 3);
      }
    };
    let mail = 0;
    const messages = async (name) => {
      for (const [f, fm, t, tm, to] of [['p1', desk, 'p0', desk, a.p0], ['p1', desk, 'lp', lin, `lin/${a.lp}`], ['lp', lin, 'p1', desk, `desk/${a.p1}`]]) {
        const w = `mail-${++mail}.`, from = client(fm, a[f]), at = client(tm, a[t]);
        const said = await from.call('send_message', { to, body: w }); const got = await until(async () => (await at.call('inbox', {})).includes(w), 15, 400);
        check(`${name}: a message from ${fm.id} reaches ${tm.id}`, !!got, said); from.end(); at.end();
      }
    };
    // A wait held over a restart. The program an agent was started with answers it: up to 0.3.98 with `mesh.unavailable` (ask again).
    const hold = async (m, k, program) => {
      const c = client(m, a[k], program); const last = JSON.parse(await c.call('inbox', {})).at(-1)?.message_id;
      const got = c.call('inbox_wait', { since: last, timeout_s: 150 }, 170); await sleep(400); return { c, got, last };
    };
    const wake = async (h, to, name, must = false) => {
      const w = `mail-${++mail}.`, from = client(desk, a.p1); const said = await from.call('send_message', { to, body: w });
      const g = await Promise.race([h.got, sleep(20000).then(() => '(still waiting after 20 s)')]);
      if (must) check(`${name}: a wait held by an agent of the new version goes on and gives the message`, g.includes(w), `${g} / ${said}`);
      else check(`${name}: a wait held over the restart is answered (${g.includes(w) ? 'with the message' : 'mesh.unavailable, ask again'})`, g.includes(w) || g.includes('mesh.unavailable'), `${g} / ${said}`);
      if (!must && !g.includes(w)) { const again = await h.c.call('inbox_wait', { since: h.last, timeout_s: 10 }); check(`${name}: the same client asks again and gets the message`, again.includes(w), again); }
      from.end(); h.c.end();
    };
    const same = (name) => { const now = agents(); check(`${name}: the same agent processes`, now === was, `${was} / ${now}`); };
    const clean = async (m, name) => {
      check(`${name}: ${m.id}'s status exits 0`, (await m.typed('status')).code === 0); check(`${name}: ${m.id}'s doctor exits 0`, (await m.typed('doctor')).code === 0);
      const list = (await m.agora('agent', 'list')).out; const mine = m === desk ? 5 : 3; check(`${name}: ${m.id}'s ${mine} agents run`, (list.match(/\trunning$/gm) ?? []).length === mine, list);
    };
    const update = async (m) => {
      // `agora update` takes a newer version only: a candidate that still carries the old number is put in place by hand.
      if (OLD !== NEW) { const u = await m.typed('update'); check(`${m.id}: agora update takes ${NEW}`, u.code === 0 && sha256(`${m.home}/prog/agora`) === sha256('/p/new'), u.out); }
      else { console.log(`NOTE  ${m.id}: both versions say ${NEW}, so the program was put in place without \`agora update\``); put(`${m.home}/prog/agora`); }
      if (m.service !== `${m.home}/prog/agora`) { console.log(`NOTE  ${m.id}: its service runs a copy of the program, replaced here without root and without the protected updater`); put(m.service); }
    };
    const put = (to) => { fs.copyFileSync('/p/new', `${to}.next`); fs.chmodSync(`${to}.next`, 0o755); fs.renameSync(`${to}.next`, to); };
    let was = '';
    const node = async (m, name, version = NEW) => {
      const at = Date.now(); await m.restart('node'); await until(async () => (await m.agora('agent', 'list')).out.includes('running'), 60, 50);
      console.log(`TIME  ${m.id}'s node away for ${Date.now() - at} ms`); check(`${name}: ${m.id}'s node runs ${version}`, await m.runs('node', version, at)); await sleep(4000);
    };
    // --mixed: what a person and the agents do while the two machines stay on their versions.
    const newer = (v, than) => { const [x, y] = [v, than].map((t) => t.split('.').map(Number)); const i = x.findIndex((n, k) => n !== y[k]); return i >= 0 && x[i] > y[i]; };
    const sideBySide = async () => {
      const name = `hub ${OLD}, node ${other.version}`;
      await look(name); await messages(name); await clean(desk, name); await clean(lin, name);
      // To everyone in the project: the answer names who did not get it when there is one.
      { const w = `mail-${++mail}.`, from = client(desk, a.p1), at = client(lin, a.lp); const said = await from.call('send_message', { to: '#project', body: w });
        check(`${name}: a post to the channel reaches lin`, !!await until(async () => (await at.call('inbox', {})).includes(w), 15, 400), said); console.log(`NOTE  the channel's answer: ${said}`); from.end(); at.end(); }
      const log = async () => (await page.locator('[role=log]:visible').allInnerTexts()).join(' ').replace(/\s+/g, ' ');
      const type = async (text) => { await see(lin, 'lc'); const box = page.locator('form textarea:visible').last(); await box.fill(text); await box.press('Enter'); await sleep(1500); };
      await type('typed-in-window'); check(`${name}: a prompt typed in the window is answered`, !!await until(async () => ((await log()).match(/typed-in-window/g) ?? []).length > 1, 15), await log()); await sleep(1500);
      await type('hold:BUSY'); await until(async () => /Agent: BUSY/.test(await log()), 10); await type('left-waiting'); console.log(`NOTE  a prompt behind a turn: ${await log()}`); await page.screenshot({ path: '/w/queued.png' });
      await type('/exit'); const ask = page.locator('[role=dialog]:visible, [role=alertdialog]:visible').last(); await ask.getByRole('button', { name: 'Close agent' }).click().catch((e) => console.log('no question to close', e.message));
      // A chat in the middle of a turn that does not answer is given 6 s to end; the question stays open until then.
      const ended = await until(async () => await page.locator('[data-close-confirm]').count() === 0 && (await page.locator('body').innerText()).includes('This agent has ended'), 20);
      check(`${name}: the window stops the chat on lin`, !!ended, await page.locator('body').innerText());
      const after = await see(lin, 'lc'); await page.screenshot({ path: '/w/stopped.png' }); console.log(`NOTE  the stopped chat: ${await log()}`);
      check(`${name}: the window says that the waiting prompt was not sent`, /not sent/i.test(after), after);
      console.log(`NOTE  Send again is ${await page.getByRole('button', { name: 'Send again' }).count() ? '' : 'not '}offered`); was = agents(); check(`${name}: seven agent processes`, was.split(',').length === 7, was); await node(lin, name, other.version); same(name);
      // In a window opened now: the open one still holds what it was told before.
      const late = await (await browser.newContext({ locale: 'en', ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } })).newPage(); late.setDefaultTimeout(15000); await signIn(late);
      await late.evaluate((h) => { location.hash = h; }, `#/agent/${encodeURIComponent(`lin/${a.lc}`)}`); await sleep(12000); // longer than the 10 s a page waits for it
      const past = (await late.locator('[role=log]:visible').allInnerTexts()).join(' ').replace(/\s+/g, ' '); await late.screenshot({ path: '/w/ended.png' }); await late.context().close(); console.log(`NOTE  its conversation after the node's restart, in a new window: ${past}`);
      // What docs/reviews/2026-12-24-mixed-versions.md says: the node reads it from 0.3.99 on; before that the page says why it is not there.
      if (newer(other.version, '0.3.98')) check(`${name}: the ended chat's conversation is there`, past.includes('typed-in-window'), past);
      else if (newer(OLD, '0.3.98')) check(`${name}: the page says that it could not be read`, /could not be read/.test(past), past);
      else check(`${name}: the page says that nothing was said, as before 0.3.99`, /Nothing said yet/.test(past), past);
      await messages(`${name}, after the restart`);
      for (const m of [desk, lin]) { const u = await m.typed('update', '--check'); const v = m === desk ? OLD : other.version; check(`${name}: ${m.id}'s update check knows ${v} and ${NEW}`, u.code === 0 && u.out.includes(NEW) && (v === NEW || u.out.includes(v)), u.out); }
      await page.evaluate(() => { location.hash = '#/machines'; }); await sleep(2500); await page.screenshot({ path: '/w/machines.png' });
      const machines = await page.locator('main').innerText(); console.log(`NOTE  Machines: ${machines.replace(/\s+/g, ' ').slice(0, 700)}`);
      for (const f of ['desk-hub', 'desk-node', 'lin-node']) { const l = read(`/w/${f}.log`).split('\n').filter((x) => /panicked|corrupt/i.test(x)); check(`${f}: no panic in its log`, !l.length, l.join('\n')); }
    };

    const updated = async () => {
      await look('before'); await top('before'); await messages('before'); was = agents(); check('eight agent processes', was.split(',').length === 8, was);

      console.log(`\n######## desk: the hub, then its node; lin stays on ${OLD}`);
      const first = await hold(desk, 'p0'); await update(desk); gaps.length = 0; off.length = 0; shut = 0;
      const at = Date.now(); await desk.restart('hub'); check(`mixed: desk's hub runs ${NEW}`, await desk.runs('hub', NEW, at)); await until(listening, 120);
      await until(() => !shut && off.length, 40); await sleep(3000);
      console.log(`TIME  the hub's port closed for ${gaps.join(', ')} ms`); console.log(`TIME  the window without a connection for ${off.join(', ')} ms`); check('mixed: the open window is connected again by itself', !shut && off.length > 0);
      const before = +read('/w/tick-desk'); await node(desk, 'mixed');
      same('mixed'); await wake(first, a.p0, 'mixed'); await messages('mixed'); await look('mixed'); check('mixed: the program in the terminal went on', +read('/w/tick-desk') > before); await clean(desk, 'mixed'); await clean(lin, 'mixed');

      console.log('\n######## lin follows');
      const second = await hold(lin, 'lp'); await update(lin); await node(lin, 'both new');
      same('both new'); await wake(second, `lin/${a.lp}`, 'both new'); await messages('both new'); await clean(lin, 'both new'); await look('both new');
      fs.writeFileSync(`${desk.proj}/go.txt`, 'yes'); // the turn held since before the update may end
      const ended = await until(async () => { const t = await see(desk, 'busy'); return t.includes('FINISHED') && t; }, 20); check('the turn that ran over the update ends', !!ended);
      await desk.agora('agent', 'prompt', a.chat, 'hello-after'); check('a chat answers after the update', !!await until(async () => ((await see(desk, 'chat')).match(/hello-after/g) ?? []).length > 1, 15));
      await top('both new');
      // An agent started with the new version waits over the next restart of its node without an error (docs/specs/mesh-tools.md).
      a.fresh = await desk.start('peer'); await sleep(1500);
      const from = client(desk, a.p1); await from.call('send_message', { to: a.fresh, body: 'first' }); from.end(); // a wait goes on only from a message it names
      const third = await hold(desk, 'fresh', '/p/new');
      await node(desk, 'the next restart'); await wake(third, a.fresh, 'the next restart', true);
      // The update after this one is done by the new version's own `agora update`: here it takes its own version again, asked for by name.
      if (OLD !== NEW) {
        const prog = `${lin.home}/prog/agora`, wing = `${lin.home}/prog/wing`; const u = await lin.inTerminal(`agora update --version ${NEW}`);
        check(`the new version's own agora update takes ${NEW}`, u.code === 0 && sha256(prog) === sha256('/p/new'), u.out);
        if (newer(NEW, '0.3.98')) { const w = await lin.inTerminal('wing --version'); check('it makes the second name, `wing`, and that runs', w.code === 0 && w.out.includes(NEW) && fs.realpathSync(wing) === fs.realpathSync(prog), w.out); }
        const again = await lin.inTerminal('agora update'); check('agora update on the newest version says so', again.code === 0 && again.out.includes(NEW), again.out);
        // An agent that is stopped while it does not answer takes some seconds to end, and the node goes meanwhile (t-14149): it stays stopped.
        const slow = await lin.start('chat'); await sleep(1500); await lin.agora('agent', 'prompt', slow, 'hold:BUSY'); await sleep(1500);
        const stop = lin.agora('agent', 'stop', slow); await sleep(700); await node(lin, 'after its own update'); const said = await stop;
        const left = (await lin.agora('agent', 'list')).out.split('\n').filter((l) => l.startsWith(`${slow}\t`)).join(); check(`an agent whose stop the restart cut short stays stopped (the stop said: ${said.out.split('\n')[0]})`, !!slow && !/\t(running|interrupted)\b/.test(left), left);
        await look('after its own update');
      }
      for (const f of ['desk-hub', 'desk-node', 'lin-node']) { const l = read(`/w/${f}.log`).split('\n').filter((x) => /panicked|corrupt/i.test(x)); check(`${f}: no panic in its log`, !l.length, l.join('\n')); }
    };
    if (other) await sideBySide(); else await updated();
    console.log('COMPLETE');
  } catch (e) { bad++; console.log(`FALSE the rehearsal broke off  << ${e.stack.replace(/\n/g, ' | ')}`); }
  watching = false; await browser?.close().catch(() => {}); process.exit(bad ? 1 : 0);
}

/** A hub with much data: one more machine joins, runs an agent until it has reported its resources, and is cut off; then its last such
 *  report is written `events` times more into the stopped hub's database, each with its own number, as that machine would have sent
 *  them. (The mix of a real hub differs; the time to read them back is what this is for.) */
async function manyEvents(away, enroll, desk, { events, until, listening, check }) {
  const { DatabaseSync } = await import('node:sqlite');
  await enroll(away); away.up('node'); await until(async () => (await away.agora('status')).out.includes('connected to'), 30);
  await away.start('tick');
  const file = '/w/desk/hub/hub.db'; const open = () => new DatabaseSync(file);
  // Field 146 (AgentResources) of an Event: tag 146 << 3 | 2 = 1170, as a varint.
  const report = () => { const db = open(); try { return db.prepare("SELECT seq, at_ms, payload FROM events WHERE producer = 'away' ORDER BY pos DESC").all().find((e) => split(e.payload)?.rest.subarray(0, 2).equals(Buffer.from([0x92, 0x09]))); } finally { db.close(); } };
  const seen = await until(report, 90, 1000); if (!check('the machine that is away reported its agent once', !!seen)) throw new Error('setup');
  // The whole machine at once: its node, its agents' keeper and its agent.
  for (const p of fs.readdirSync('/proc').filter((d) => /^\d+$/.test(d))) { try { if (fs.readFileSync(`/proc/${p}/environ`, 'latin1').split('\0').includes('AGORA_HOME=/w/away')) process.kill(+p, 'SIGKILL'); } catch { /* it ended meanwhile */ } }
  await sleep(1500); await desk.stop('hub');
  const from = Date.now(), db = open(), { head, rest } = split(seen.payload);
  let { last_seq: seq } = db.prepare("SELECT last_seq FROM producers WHERE producer = 'away'").get();
  const put = db.prepare("INSERT INTO events (producer, seq, at_ms, payload) VALUES ('away', ?, ?, ?)"); db.exec('PRAGMA synchronous = OFF; BEGIN');
  for (let i = 0; i < events; i++) { seq += 1; put.run(seq, seen.at_ms, Buffer.concat([head, Buffer.from([0x10]), varint(seq), Buffer.from([0x18]), varint(seen.at_ms), rest])); }
  db.prepare("UPDATE producers SET last_seq = ? WHERE producer = 'away'").run(seq); db.exec('COMMIT'); db.close();
  console.log(`TIME  ${events} events written in ${Date.now() - from} ms; the database is ${fs.statSync(file).size} bytes`);
  const at = Date.now(); desk.up('hub'); check('the old hub starts with them', !!await until(listening, 300, 50)); console.log(`TIME  the old hub's start with them ${Date.now() - at} ms`);
}

function varint(n) { const b = []; for (let v = BigInt(n); ; v >>= 7n) { if (v < 128n) { b.push(Number(v)); return Buffer.from(b); } b.push(Number(v & 127n) | 128); } }

/** An `Event`'s bytes before its number (its producer) and after its time (its body); undefined when they are laid out otherwise. */
function split(payload) {
  const b = Buffer.from(payload); if (b[0] !== 0x0a || b[1] > 127) return undefined;
  let i = 2 + b[1]; const head = b.subarray(0, i);
  for (const tag of [0x10, 0x18]) { if (b[i++] !== tag) return undefined; while (b[i++] & 128); }
  return { head, rest: b.subarray(i) };
}

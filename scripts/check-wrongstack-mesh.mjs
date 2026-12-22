#!/usr/bin/env node
// Checks that a WrongStack version can use Agora's mesh when Agora starts it (t-12559). Run by hand for each new WrongStack, on Linux:
//
//   node scripts/check-wrongstack-mesh.mjs --wstack ~/.wrongstack/bin/wstack --agora ~/.local/bin/agora [--shared-work] [--lost-bridge] [--keep DIR]
//
// It needs no account and reaches no network: both programs run in a bubblewrap sandbox (`bwrap`) that holds the two program files, an
// empty home and this machine's /usr and /etc read-only, and nothing else of it, so neither the installed WrongStack, its data nor a
// running node is touched. A scratch node starts WrongStack with the kind that `agora` ships; WrongStack's model is a small server here
// that plays a list of tool calls and records every request, which is how the answers are read (no session file, no screen). A second
// agent sends it a message for the wake.
//
// It takes about three minutes, most of it the quiet time a wake waits for. One line per check; exits 1 when one failed and 2 when the
// check could not run. WrongStack after 1.8.19 offers `agora_work` only with `mesh.sharedWork` in its settings: `--shared-work` sets
// it, and without it the tool's check is an `info` line. `--keep DIR` leaves the model's requests, the node's log and the wake's audit
// lines there. `--lost-bridge` also ends the run's mesh server while the run is idle, until WrongStack gives up starting it, and
// waits up to four minutes for it to come back.
import { spawn, spawnSync, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const MESH = 'mcp__agora-mesh__';
const PORT = 18080;
const WAKE = /^Your Agora inbox has \d+ unread/m;
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const stop = (why) => { console.error(`check-wrongstack-mesh: ${why}`); process.exit(2); };
const textOf = (c) => (typeof c === 'string' ? c : Array.isArray(c) ? c.map((p) => p.text ?? '').join('\n') : '');

/** The calls the model makes: what each is for, and the call, given the cards made so far. */
const use = (tool, input = {}) => ['tool_use', { tool, input }];
const STEPS = [
  ['direct', () => [`${MESH}workspace_status`, {}]],
  ['tool_use', () => use(`${MESH}inbox`)],
  ['search', () => ['tool_search', { query: 'workspace_status' }]],
  ['bare', () => use('workspace_status')],
  ['no-card', () => ['bash', { command: 'echo ran' }]],
  ['create-1', () => use(`${MESH}task_create`, { title: 'one' })],
  ['create-2', () => use(`${MESH}task_create`, { title: 'two' })],
  ['claim', (cards) => use(`${MESH}task_claim`, { task_id: cards[0] ?? 'none' })],
  ['work', (cards) => ['agora_work', { action: 'claim', cardId: cards[1] ?? 'none' }]],
];

/** The stand-in for an OpenAI-compatible model. */
function model(dir) {
  const seen = { answers: {}, wakes: 0, ended: false, instructed: false, work: false };
  const cards = [];
  let at = 0;
  let asked = null;
  const server = http.createServer((req, res) => {
    let body = '';
    req.on('data', (d) => { body += d; });
    req.on('end', () => {
      if (!req.url.includes('chat/completions')) {
        res.setHeader('content-type', 'application/json');
        res.end(JSON.stringify({ object: 'list', data: [{ id: 'stub-model', object: 'model' }] }));
        return;
      }
      fs.appendFileSync(path.join(dir, 'requests.jsonl'), `${body}\n`);
      const r = JSON.parse(body);
      // The program may put a coaching or context message after the tool's answer, so the last message is not always it.
      const after = r.messages.slice(r.messages.findLastIndex((m) => m.role === 'assistant') + 1);
      const answer = after.find((m) => m.role === 'tool');
      if (asked && answer) {
        const said = textOf(answer.content);
        seen.answers[asked] = said;
        const id = /"task_id"\s*:\s*"(t-\d+)"/.exec(said)?.[1];
        if (asked.startsWith('create') && id) cards.push(id);
        asked = null;
      }
      seen.instructed ||= r.messages.some((m) => textOf(m.content).includes('You are one of several coding agents'));
      seen.work ||= (r.tools ?? []).some((t) => (t.function?.name ?? t.name) === 'agora_work');
      let call = null;
      if (r.tools?.length) {
        if (!answer && after.some((m) => m.role === 'user' && WAKE.test(textOf(m.content)))) seen.wakes += 1;
        else if (at < STEPS.length) { asked = STEPS[at][0]; call = STEPS[at][1](cards); at += 1; } else seen.ended = true;
      }
      const base = { id: `c${Date.now()}`, object: 'chat.completion.chunk', created: 1, model: 'stub-model' };
      const said = call
        ? { role: 'assistant', tool_calls: [{ index: 0, id: `call_${at}`, type: 'function', function: { name: call[0], arguments: JSON.stringify(call[1]) } }] }
        : { role: 'assistant', content: '<nextsteps-complete/>' };
      const why = call ? 'tool_calls' : 'stop';
      const usage = { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 };
      if (r.stream) {
        res.setHeader('content-type', 'text/event-stream');
        res.write(`data: ${JSON.stringify({ ...base, choices: [{ index: 0, delta: said, finish_reason: null }] })}\n\n`);
        res.write(`data: ${JSON.stringify({ ...base, choices: [{ index: 0, delta: {}, finish_reason: why }], usage })}\n\n`);
        res.end('data: [DONE]\n\n');
      } else {
        res.setHeader('content-type', 'application/json');
        res.end(JSON.stringify({ ...base, object: 'chat.completion', choices: [{ index: 0, message: said, finish_reason: why }], usage }));
      }
    });
  });
  server.listen(PORT, '127.0.0.1');
  return seen;
}

/** The second agent: started by the node, it sends a message once `mail` is there, and one more at `mail-2`. */
async function peer() {
  const p = spawn('agora', ['mesh', 'stdio', '--socket', process.env.PEER_SOCKET], { stdio: ['pipe', 'ignore', 'inherit'] });
  const line = (o) => p.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...o })}\n`);
  line({ id: 0, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'peer', version: '1' } } });
  line({ method: 'notifications/initialized' });
  for (const [id, mail] of [[1, '/w/mail'], [2, '/w/mail-2']]) {
    while (!fs.existsSync(mail)) await sleep(200);
    line({ id, method: 'tools/call', params: { name: 'send_message', arguments: { to: fs.readFileSync(mail, 'utf8'), body: 'hello' } } });
  }
  await sleep(600_000);
}

/** Everything that runs in the sandbox. */
async function inside() {
  const socket = '/tmp/n.sock';
  const agora = (...args) => execFileSync('agora', [...args, '--socket', socket], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], timeout: 150_000 });
  const until = async (what, seconds, f) => {
    for (let i = 0; i < seconds * 4; i += 1) { if (f()) return true; await sleep(250); }
    console.log(`     (waited ${seconds} s for ${what})`);
    return false;
  };
  for (const d of ['/w/home', '/w/proj', '/tmp/data', '/tmp/kinds']) fs.mkdirSync(d, { recursive: true });
  execFileSync('git', ['init', '-q', '-b', 'main', '/w/proj']);
  execFileSync('git', ['-C', '/w/proj', '-c', 'user.name=t', '-c', 'user.email=t@example.com', 'commit', '-q', '--allow-empty', '-m', 'init']);
  const seen = model('/w');
  const version = execFileSync('wstack', ['version'], { encoding: 'utf8' }).trim();
  console.log(`${version}\n${execFileSync('agora', ['--version'], { encoding: 'utf8' }).trim()}`);
  const saved = spawnSync('wstack', ['auth', 'local', '--name', 'vllm', '--base-url', `http://127.0.0.1:${PORT}/v1`, '--no-probe', '--model', 'stub-model'], { encoding: 'utf8', input: '\n' });
  if (saved.status !== 0) stop(`wstack auth local failed: ${saved.stdout}${saved.stderr}`);
  const sharedWork = process.argv.includes('--shared-work');
  if (sharedWork) {
    const home = process.env.WRONGSTACK_HOME;
    const { activeProfile } = JSON.parse(fs.readFileSync(path.join(home, 'config.json'), 'utf8'));
    const file = path.join(home, 'profiles', activeProfile, 'config.json');
    const config = JSON.parse(fs.readFileSync(file, 'utf8'));
    fs.writeFileSync(file, JSON.stringify({ ...config, mesh: { ...config.mesh, sharedWork: true } }));
  }
  fs.writeFileSync('/tmp/data/policy', 'mesh.wake_terminal = any\nskip_permissions = allow\n');
  fs.writeFileSync('/tmp/kinds/peer.toml', `kind = "peer"\ndisplay_name = "Peer"\nversion = "1"\nmin_engine = 1\n[process]\nlaunch = ["node", "/w/check.mjs", "--peer"]\n[mcp]\nmethod = "env"\n[mcp.env]\nPEER_SOCKET = "{socket}"\n`);
  const log = fs.openSync('/w/node.log', 'w');
  spawn('agora', ['node', 'run', '--socket', socket, '--data', '/tmp/data', '--worktrees', '/tmp/worktrees', '--manifests', '/tmp/kinds', '--project', '/w/proj'], { stdio: ['ignore', log, log] });
  if (!await until('the node', 30, () => fs.existsSync(socket))) stop('the node did not start');
  await sleep(4000); // The node asks WrongStack whether it is a host; before t-12549 a start did not wait for the answer.
  agora('agent', 'start', 'peer', '--cwd', '/w/proj');
  const started = agora('agent', 'start', 'wrongstack', '--cwd', '/w/proj', '--option', 'skip-permissions', '--setting', 'provider=vllm', '--setting', 'model=stub-model', '--prompt', 'Go.');
  const id = /agent-\d+/.exec(started)?.[0];
  await until('the calls', 90, () => seen.ended);

  let failed = 0;
  const check = (what, ok, more = '') => { if (!ok) failed += 1; console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${ok || !more ? '' : `: ${more.slice(0, 300).replaceAll('\n', ' | ')}`}`); };
  const said = (step) => seen.answers[step] ?? '(no answer)';
  const line = fs.readdirSync('/proc').filter((p) => /^\d+$/.test(p)).map((p) => { try { return fs.readFileSync(`/proc/${p}/cmdline`, 'utf8').replaceAll('\0', ' '); } catch { return ''; } }).find((c) => c.includes('--mcp-config')) ?? '';
  check('started as a host (--from-agora)', line.includes('--from-agora'), line);
  check("the model is told how to use the mesh (the server's instructions)", seen.instructed);
  check(`${MESH}workspace_status called directly`, said('direct').includes('"agents"'), said('direct'));
  check(`${MESH}inbox through tool_use`, said('tool_use').includes('success=true'), said('tool_use'));
  check('tool_search finds the full name from the bare one', said('search').includes(`${MESH}workspace_status`), said('search'));
  check(`${MESH}task_claim`, said('claim').includes('"ok":true'), said('claim'));
  if (seen.work || sharedWork) check('agora_work claims a card', said('work').includes('ok=true'), said('work'));
  else console.log('info agora_work is not offered (mesh.sharedWork is off)');
  console.log(`info bare workspace_status through tool_use: ${said('bare').includes('success=true') ? 'runs' : 'refused'}`);
  console.log(`info bash before a card: ${said('no-card').includes('exit_code=0') ? 'runs' : 'refused'}`);
  await sleep(2000);
  const mail = (name) => { fs.writeFileSync(`/w/${name}.new`, id); fs.renameSync(`/w/${name}.new`, `/w/${name}`); };
  mail('mail');
  const audit = () => { try { return fs.readFileSync('/tmp/data/mesh-notices.log', 'utf8'); } catch { return ''; } };
  await until('the wake', 180, () => audit().includes(' host_notice '));
  await until('its turn', 5, () => seen.wakes > 0);
  fs.writeFileSync('/w/mesh-notices.log', audit());
  check('a message wakes it: a turn starts', seen.wakes > 0, audit().trim() || 'no wake was sent');
  if (process.argv.includes('--lost-bridge')) {
    // The run is idle and its mesh server's process ends: WrongStack has to start it again by itself, and a message to wake the run.
    const bridge = () => fs.readdirSync('/proc').filter((p) => /^\d+$/.test(p)).find((p) => {
      try {
        if (!fs.readFileSync(`/proc/${p}/cmdline`, 'utf8').includes('mesh\0stdio')) return false;
        const parent = /^PPid:\s*(\d+)/m.exec(fs.readFileSync(`/proc/${p}/status`, 'utf8'))?.[1];
        return fs.readFileSync(`/proc/${parent}/cmdline`, 'utf8').includes('--mcp-config');
      } catch { return false; }
    });
    await sleep(5000);
    // Ends every new one too, until none came for 20 s: WrongStack gave up its quick restarts and holds the server for failed.
    let ended = 0;
    let quiet = Date.now();
    for (const from = Date.now(); Date.now() - quiet < 20_000 && Date.now() - from < 180_000; await sleep(100)) {
      const now = bridge();
      if (now) { try { process.kill(Number(now), 'SIGKILL'); ended += 1; } catch { /* it ended by itself */ } quiet = Date.now(); }
    }
    const [wakes, at] = [seen.wakes, Date.now()];
    console.log(`info its mesh server was ended ${ended} time(s) before it stayed away for 20 s`);
    const back = ended > 0 && await until('the mesh server to come back', 240, () => Boolean(bridge()));
    check('an idle run starts its lost mesh server again by itself', back, ended ? 'it did not come back' : 'no `agora mesh stdio` under WrongStack');
    if (back) {
      console.log(`info it came back ${20 + Math.round((Date.now() - at) / 1000)} s after it was last ended; turns meanwhile: ${seen.wakes - wakes}`);
      const before = seen.wakes;
      await sleep(3000);
      mail('mail-2');
      await until('the second wake', 180, () => seen.wakes > before);
      check('a message wakes it over the new server', seen.wakes > before, audit().trim());
      fs.writeFileSync('/w/mesh-notices.log', audit());
    }
  }
  process.exit(failed ? 1 : 0);
}

function outside(argv) {
  const opt = (name) => { const i = argv.indexOf(name); return i < 0 ? undefined : argv[i + 1]; };
  if (process.platform !== 'linux') stop('Linux only (it uses bubblewrap)');
  if (spawnSync('bwrap', ['--version']).status !== 0) stop('bwrap is not installed (package bubblewrap)');
  const program = (flag) => {
    const given = opt(flag) ?? stop(`${flag} PATH is needed`);
    try { return fs.realpathSync(given); } catch { return stop(`${given} is not there`); }
  };
  const [wstack, agora] = [program('--wstack'), program('--agora')];
  const keep = opt('--keep');
  const work = fs.mkdtempSync(path.join(os.tmpdir(), 'wrongstack-mesh-'));
  fs.copyFileSync(fileURLToPath(import.meta.url), path.join(work, 'check.mjs'));
  const has = (p) => fs.existsSync(p);
  // The system's own folders, read-only: links (a merged /usr) are made again as links.
  const system = ['/bin', '/sbin', '/lib', '/lib64'].filter(has).flatMap((p) => (fs.lstatSync(p).isSymbolicLink() ? ['--symlink', fs.readlinkSync(p), p] : ['--ro-bind', p, p]));
  const args = ['--tmpfs', '/', '--ro-bind', '/usr', '/usr', '--ro-bind', '/etc', '/etc', ...system, '--dev', '/dev', '--proc', '/proc', '--tmpfs', '/tmp',
    '--ro-bind', wstack, '/b/wstack', '--ro-bind', agora, '/b/agora', '--ro-bind', process.execPath, '/b/node', '--bind', work, '/w',
    '--unshare-net', '--unshare-pid', '--die-with-parent', '--clearenv',
    '--setenv', 'PATH', '/b:/usr/bin:/bin', '--setenv', 'HOME', '/w/home', '--setenv', 'WRONGSTACK_HOME', '/w/wrongstack', '--setenv', 'LANG', 'C.UTF-8', '--setenv', 'TERM', 'xterm-256color',
    'node', '/w/check.mjs', '--inside', ...['--shared-work', '--lost-bridge'].filter((o) => argv.includes(o))];
  const run = spawnSync('bwrap', args, { stdio: 'inherit', timeout: 900_000 });
  if (keep) {
    fs.mkdirSync(keep, { recursive: true });
    for (const f of ['requests.jsonl', 'node.log', 'mesh-notices.log']) if (has(path.join(work, f))) fs.copyFileSync(path.join(work, f), path.join(keep, f));
  }
  fs.rmSync(work, { recursive: true, force: true });
  process.exit(run.status ?? 2);
}

if (process.argv.includes('--peer')) await peer();
else if (process.argv.includes('--inside')) await inside();
else outside(process.argv.slice(2));

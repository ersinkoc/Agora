// t-3451: a lease an agent holds on a shared project survives (a) a hub restart and (b) a restart of the agent's own node while the
// agent keeps running under its holder (ADR-0039 lease renewal, ADR-0040 decision 3). The other machine's agent is refused the path
// (`lease.held`) after each restart, and the holder's own release still finds the lease.
// Then it waits past the lease's 30 s TTL (the shortest a node renews): only the holder's node renewing it keeps it refused.
// ADR-0124 Amendment B keeps the kept run's leases through `NodeOnline`; ADR-0040 decision 3 keeps their ids across the hub restart.
// Requires the browser harness and agora-fake-agent. The nodes have separate disposable homes; the holder's
// node runs under `agora supervise node` so its agents start through the terminal holder.
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm run build) && PW_DIR=<playwright-core> node scripts/e2e-lease-restart.mjs
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { connect } from 'node:net';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { relaySocket, startStack } from './browser-harness.mjs';

const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

async function mesh(bin, env, socket) {
  const child = spawn(bin, ['mesh', 'stdio', '--socket', socket], { env, stdio: ['pipe', 'pipe', 'ignore'] });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  let id = 0;
  const call = async (method, params) => {
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: ++id, method, params }) + '\n');
    const line = await Promise.race([lines.next(), sleep(20_000).then(() => { throw new Error(`mesh timed out: ${method}`); })]);
    assert.ok(!line.done, `mesh ended before answering ${method}`);
    const reply = JSON.parse(line.value);
    assert.equal(reply.error, undefined, JSON.stringify(reply));
    return reply.result;
  };
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'lease-restart', version: '1' } });
  return {
    close: () => child.kill(),
    // `{ error, value }`: a refusal is an answer here, not a failure.
    async tool(name, args = {}) {
      const result = await call('tools/call', { name, arguments: args });
      const text = result.content.find(item => item.type === 'text').text;
      let value; try { value = JSON.parse(text); } catch { value = text; }
      return { error: !!result.isError, value };
    },
  };
}

async function waitForHub(origin) {
  const port = Number(new URL(origin).port);
  for (let i = 0; i < 80; i++) {
    const up = await new Promise(resolve => {
      const s = connect(port, '127.0.0.1');
      const done = ok => { s.destroy(); resolve(ok); };
      s.once('connect', () => done(true)); s.once('error', () => done(false)); s.setTimeout(500, () => done(false));
    });
    if (up) return;
    await sleep(125);
  }
  throw new Error('the restarted hub did not listen');
}

const code = r => JSON.stringify(r.value).match(/"(lease\.[a-z_]+|agent\.[a-z_]+|board\.[a-z_]+|node\.[a-z_]+)"/)?.[1];

let stack;
let downOther = () => {};
const clients = [];
try {
  stack = await startStack({ meshRelay: true, binary: process.env.AGORA_TEST_BINARY });
  const { run, bin, env, home, work, proj, origin, port, hubDir, stopHub, startHub } = stack;
  const copy = join(work, 'other-project');
  cpSync(proj, copy, { recursive: true });
  // The holder's machine runs as on a real one: `agora supervise node` from its machine.toml, so its node starts agents through the
  // terminal holder (ADR-0079) and `agora down` (without --agents) leaves them running.
  const otherHome = join(work, 'node-other');
  mkdirSync(otherHome);
  cpSync(join(home, 'manifests'), join(otherHome, 'manifests'), { recursive: true });
  writeFileSync(join(otherHome, 'machine.toml'), `roles = ["node"]\nui = "none"\nnode_projects = [${JSON.stringify(copy)}]\n`);
  const otherEnv = { ...env, AGORA_HOME: otherHome };
  const otherRun = args => execFileSync(bin, args, { env: otherEnv }).toString();
  const code0 = run(['hub', 'code', '--hub-dir', hubDir]).match(/[A-Z0-9]{4}-[A-Z0-9]{4}/)[0];
  otherRun(['node', 'enroll', '--hub', `wss://localhost:${port}`, '--ca', join(hubDir, 'ca.pem'), '--code', code0, '--id', 'other']);
  const up = async () => {
    rmSync(join(otherHome, 'run', 'node.version'), { force: true });
    spawn(bin, ['supervise', 'node'], { env: otherEnv, stdio: 'ignore', detached: true }).unref();
    for (let i = 0; i < 120 && !existsSync(join(otherHome, 'run', 'node.version')); i++) await sleep(250);
    assert.ok(existsSync(join(otherHome, 'run', 'node.version')), 'the supervised node did not start');
    await sleep(2000);
  };
  downOther = (agents) => { try { execFileSync(bin, ['down', ...(agents ? ['--agents'] : [])], { env: otherEnv, stdio: 'ignore', timeout: 60000 }); } catch { /* reported by the checks */ } };
  await up();
  const other = { run: otherRun, env: otherEnv, home: otherHome };
  const launch = (cli, cwd) => cli(['agent', 'start', 'fake-adapter', '--cwd', cwd]).match(/agent-\d+/)?.[0];
  const holderId = launch(other.run, copy);
  const askerId = launch(run, proj);
  assert.ok(holderId && askerId);
  const connectHolder = async () => mesh(bin, other.env, await relaySocket(other.home, holderId));
  let holder = await connectHolder();
  const asker = await mesh(bin, env, await relaySocket(home, askerId));
  clients.push(holder, asker);

  // The board is shared once both machines' agents see the same project's board.
  const t = await holder.tool('task_create', { title: 'share the board', depends_on: [] });
  assert.equal(t.error, false, JSON.stringify(t.value));
  for (let i = 0; i < 40 && !(await asker.tool('task_list')).value.some?.(r => r.title === 'share the board'); i++) await sleep(250);

  const got = await holder.tool('lease_acquire', { paths: ['src/held.rs'], ttl_s: 30, reason: 't-3451' });
  assert.equal(got.error, false, JSON.stringify(got.value));
  const leaseId = got.value.lease_id;
  const refused = async (when) => {
    // A refusal right after a restart may be the board waiting for its machines: retry a few times while it is not decided.
    let r;
    for (let i = 0; i < 30; i++) {
      r = await asker.tool('lease_acquire', { paths: ['src/held.rs'], ttl_s: 30, reason: 'probe' });
      if (!r.error || code(r) === 'lease.held') break;
      await sleep(500);
    }
    if (!r.error) await asker.tool('lease_release', { lease_id: r.value.lease_id });
    console.log(`${when}: the other agent's try ->`, r.error ? code(r) : 'GRANTED (the lease was lost)');
    return r.error && code(r) === 'lease.held';
  };
  const results = {};
  results.before = await refused('before any restart');

  await stopHub();
  startHub();
  await waitForHub(origin);
  await sleep(6000);
  results.hub = await refused('after a hub restart');

  console.log('before restart:', other.run(['agent', 'list']).trim());
  downOther(false);
  await up();
  await sleep(4000);
  console.log('after restart:', other.run(['agent', 'list']).trim());
  holder.close();
  for (let i = 0; ; i++) {
    try { holder = await connectHolder(); break; } catch (e) { if (i > 20) throw e; await sleep(1000); }
  }
  clients.push(holder);
  results.node = await refused("after the holder's node restart");
  // Past the lease's TTL after the node restart, only the node's renewal keeps it (30 s is the shortest TTL a node renews).
  await sleep(45_000);
  results.renewed = await refused('45 s after the node restart (past the 30 s TTL)');

  const rel = await holder.tool('lease_release', { lease_id: leaseId });
  console.log('the holder releases its own lease ->', rel.error ? code(rel) : 'ok');
  results.release = !rel.error;
  console.log(JSON.stringify(results));
  assert.deepEqual(results, { before: true, hub: true, node: true, renewed: true, release: true });
  console.log('PASS e2e-lease-restart');
} finally {
  for (const c of clients) c.close();
  downOther(true);
  await stack?.close();
}

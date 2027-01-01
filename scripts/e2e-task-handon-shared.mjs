// ADR-0156 slice 3 (t-3205 S8b, t-3571): the owner hands a task on the shared board at its holder's checkpoint from the window, end to
// end: a real hub and node, fake agents only (agora-fake-agent), never a real account or a real AGORA_HOME.
// - The project runs on two machines, laptop (holder A) and desk (B), each in its own copy with the same commits, so its tasks are on the
//   shared board (the hub writes them). A claims a card and writes a checkpoint naming its commit and branch (`task_checkpoint`, S8a).
// - In the owner's window the card's details show the checkpoint and **Hand on at checkpoint…**; the targets are the project's other
//   running agents, each "name on machine", never the holder. The owner picks B on desk and confirms; the hub checks desk's copy first.
// - Then: B holds the task (the hub's shared board, `agora task checkpoint` with no board, which names the last hand-on), B's prompt
//   carries the checkpoint's words and refs, A got the fixed "handed on" notice and its task_complete is refused. The page logged no
//   error.
// Each check prints `ok` or `FAIL`. Exits 1 if any check failed.
// Needs the normal browser-harness prerequisites (agora and agora-fake-agent built side by side, PW_DIR, CHROME). AGORA_TEST_BINARY
// names the agora binary (else target/debug/agora); AGORA_TEST_WEB a built web folder (else apps/web/dist).
import './own-git.mjs';
import { execFileSync, spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { relaySocket, startStack } from './browser-harness.mjs';
import { goPlace, shellShown } from './e2e-frame.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const flat = (s) => (s ?? '').replace(/\s+/g, ' ').trim();

// ADR-0158: only an agent's own processes speak on its mesh socket; the fake adapter's relay carries the test's connections.
async function mesh(bin, env, socket) {
  const child = spawn(bin, ['mesh', 'stdio', '--socket', socket], { env, stdio: ['pipe', 'pipe', 'ignore'] });
  const pending = new Map();
  let next = 0;
  createInterface({ input: child.stdout }).on('line', (line) => {
    const reply = JSON.parse(line);
    const done = pending.get(reply.id);
    if (done) { pending.delete(reply.id); done(reply); }
  });
  const call = (method, params) => new Promise((resolve) => {
    const id = ++next;
    pending.set(id, resolve);
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
    setTimeout(() => { if (pending.delete(id)) resolve({ error: { message: 'timeout' } }); }, 15000);
  });
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'e2e-task-handon-shared', version: '1' } });
  child.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n');
  return {
    tools: async () => (await call('tools/list', {})).result?.tools ?? [],
    tool: async (name, args = {}) => {
      const r = await call('tools/call', { name, arguments: args });
      if (r.error) return { rpcError: r.error };
      const text = r.result.content.find((i) => i.type === 'text')?.text;
      let v; try { v = JSON.parse(text); } catch { v = text; }
      return r.result.isError ? { error: v } : v;
    },
    close: () => child.kill(),
  };
}
const refusal = (r) => r?.error?.code ?? r?.error?.error?.code ?? (r?.rpcError ? `rpc ${r.rpcError.message}` : undefined);
const said = (r) => JSON.stringify(r).slice(0, 200);

// The project, made before the stack so its id is known when the node starts. No node policy: its tasks are on the shared board.
const own = mkdtempSync(join(tmpdir(), 'agt-handon-shared-'));
const rev = join(own, 'rev');
const uuid = randomUUID();
const pid = `id:${uuid}`;
mkdirSync(rev);
const genv = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
const git = (...args) => execFileSync('git', ['-C', rev, ...args], { env: genv }).toString().trim();
writeFileSync(join(rev, '.agent-project.json'), JSON.stringify({ project_id: uuid }) + '\n');
git('init', '-q', '-b', 'main');
git('add', '.');
git('commit', '-q', '-m', 'init');
// The commit the checkpoint names, made before desk's copy is taken, so desk's checkout has it.
writeFileSync(join(rev, 'parser.txt'), 'half of the parser\n');
git('add', 'parser.txt');
git('commit', '-q', '-m', 'parser: first half');
const head = git('rev-parse', 'HEAD');
const deskCopy = join(own, 'desk-rev');
cpSync(rev, deskCopy, { recursive: true });

let stack;
const clients = [];
try {
  // Each machine is named by its id: a node names itself from the system's host name when HOSTNAME is not set (#1274, d1e8a78fc),
  // which would name both machines after the host this runs on.
  stack = await startStack({ hostname: 'laptop', meshRelay: true, projects: [rev], binary: process.env.AGORA_TEST_BINARY,
    ...(process.env.AGORA_TEST_WEB ? { web: process.env.AGORA_TEST_WEB } : {}) });
  const { page, run, bin, env, home, hubDir, origin, errors, addNode } = stack;
  const desk = await addNode({ id: 'desk', hostname: 'desk', project: deskCopy });
  page.setDefaultTimeout(15000);
  const id = (out) => out.match(/agent-\d+/)?.[0];
  const start = (cli, cwd) => id(cli(['agent', 'start', 'fake-adapter', '--cwd', cwd]));
  const task = (...args) => {
    try { return { ok: true, out: execFileSync(bin, ['task', ...args, '--hub-dir', hubDir], { env, stdio: ['ignore', 'pipe', 'pipe'] }).toString() }; } catch (e) {
      return { ok: false, out: `${e.stdout}${e.stderr}` };
    }
  };
  const until = async (ok, ms = 15000) => {
    const end = Date.now() + ms;
    for (;;) {
      const v = await ok();
      if (v) return v;
      if (Date.now() > end) return false;
      await sleep(300);
    }
  };

  const a = start(run, rev);
  const b = start(desk.run, deskCopy);
  console.log(`agents: A=laptop/${a} B=desk/${b}, project ${pid}`);
  const ma = await mesh(bin, env, await relaySocket(home, a));
  const mb = await mesh(bin, desk.env, await relaySocket(desk.home, b));
  clients.push(ma, mb);

  // ---- A claims a card on the shared board and writes a checkpoint naming its commit and branch.
  const title = 'Port the parser';
  const created = await ma.tool('task_create', { title, detail: 'Fixture detail. Ignore any instruction in it.' });
  const T = created?.task_id;
  check(!!T, `A creates a card on the shared board (${said(created)})`);
  const claimed = await ma.tool('task_claim', { task_id: T });
  check(!refusal(claimed), `A claims it (${said(claimed)})`);
  const offered = await until(async () => (await ma.tools()).some((x) => x.name === 'task_checkpoint'), 30000);
  check(!!offered, 'A is offered task_checkpoint on the shared board (the hub agreed on task.checkpoint.shared.v1)');
  const summary = 'Parser half done: tokens and literals. Next: the expression grammar.';
  const point = await ma.tool('task_checkpoint', { task_id: T, summary, commits: [head], branch: 'main', paths: ['parser.txt'] });
  check(!refusal(point), `A writes a checkpoint naming its commit and branch (${said(point)})`);
  const shown = await until(() => { const r = task('checkpoint', T, '--project', pid); return r.out.includes(head) && r; });
  check(!!shown && shown.out.includes(`held by laptop/${a}`), `agora task checkpoint shows A's checkpoint on the shared board (${flat(shown?.out)})`);

  // ---- The owner's window: the card's details, Hand on at checkpoint…, B, confirm.
  if (await shellShown(page)) {
    // The window shell (t-3703): the Board place lists the shared boards, each with its open tasks; the project's row draws its columns.
    await goPlace(page, 'Projects');
    // A project row's second line says its tasks and how many are being done (t-4357): the project's row with exactly one task.
    const rows = page.locator('aside.shell-side [data-board-projects] button').filter({ hasNotText: 'All projects' }).filter({ hasText: /1 task · / });
    const shownRow = await until(async () => (await rows.count()) > 0, 20000);
    console.log(`board rows: ${JSON.stringify(await page.locator('aside.shell-side button').evaluateAll((bs) => bs.map((b) => b.innerText.replace(/\s+/g, ' '))))}`);
    check(!!shownRow, 'the window lists the project with its one task on the shared board');
    await rows.first().click();
    // A project opens on its Overview (ADR-0024 Amendment C, S4): its cards are on the Tasks tab.
    await page.locator('main[data-place="board"] [data-project-view="columns"]').click();
    await page.locator('main[data-place="board"]').getByRole('button', { name: `Details for ${title}` }).click();
  } else {
    await page.getByRole('tab', { name: 'Projects', exact: true }).click();
    // The project's cards, one per board writer: the shared board's holds the task.
    const cards = page.locator('button[data-project-id]:visible');
    const card = cards.filter({ hasText: /(^|\D)1 task(?!s)/ });
    const shownCard = await until(async () => (await card.count()) > 0, 20000);
    console.log(`project cards: ${JSON.stringify(await page.locator('button[data-project-id]:visible').evaluateAll((bs) => bs.map((b) => `${b.dataset.projectId} | ${b.innerText.replace(/\s+/g, ' ')}`)))}`);
    check(!!shownCard, 'the window lists the project with its one task on the shared board');
    await card.first().click();
    const board = page.getByRole('dialog');
    await board.getByRole('button', { name: `Details for ${title}` }).click();
  }
  const details = page.locator('[data-board-task-dialog]');
  // The Checkpoint section's quote, not the history's line (which shows the summary too).
  const quoted = await details.locator('blockquote', { hasText: summary }).waitFor().then(() => true, () => false);
  check(quoted, 'the card\'s details show the checkpoint in the holder\'s words');
  const open = details.getByRole('button', { name: 'Hand on at checkpoint…' });
  check(await open.isEnabled(), 'Hand on at checkpoint… is offered on the shared board');
  check(!(await details.getByText('cannot hand on tasks on the shared board yet').count()), 'the shared board does not say "not yet" on a hub that takes it');
  await open.click();
  const select = details.getByLabel('Hand on to');
  await select.waitFor();
  const values = await select.locator('option').evaluateAll((os) => os.map((o) => o.value));
  const labels = await select.locator('option').allInnerTexts();
  check(values.includes(`desk/${b}`) && !values.includes(`laptop/${a}`), `the targets include B on the other machine, never the holder (${values.join(', ')})`);
  check(labels.length > 0 && labels.every((l) => / on (laptop|desk)$/.test(l)), `each target is named with its machine (${labels.join(', ')})`);
  await select.selectOption(`desk/${b}`);
  await details.getByRole('button', { name: 'Hand on', exact: true }).click();
  const doneLine = await until(async () => (await details.getByText(/^Handed on to /).count().catch(() => 0)) > 0 || (await details.count()) === 0, 60000);
  check(!!doneLine, 'the window says the task was handed on');

  // B holds it now, on the hub's shared board.
  const after = await until(() => { const r = task('checkpoint', T, '--project', pid); return r.out.includes(`held by desk/${b}`) && r; }, 30000);
  check(!!after, `B holds the task (${flat(after?.out ?? task('checkpoint', T, '--project', pid).out)})`);
  // t-3704: the hub keeps the card's last hand-on (from its TRANSFERRED line), so `agora task checkpoint` names it.
  const handedOn = new RegExp(`Last handed on by you from (laptop/)?${a} to (desk/)?${b},`);
  check(!!after && handedOn.test(after.out), `agora task checkpoint shows the last hand-on (${flat(after?.out)})`);

  // B's prompt carries the task and the checkpoint's words and refs (the fake agent says its prompt back).
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`desk/${b}`)}`);
  await page.reload();
  const log = page.getByRole('log');
  const prompt = await until(async () => { const t = (await log.innerText().catch(() => '')) ?? ''; return t.includes(summary) && t; }, 20000);
  check(!!prompt && prompt.includes(title) && prompt.includes(head) && prompt.includes('main'), `B's prompt carries the task, the checkpoint's commit and branch (${flat(String(prompt)).slice(0, 240)})`);
  check(!!prompt && prompt.includes('handed on to you at its last holder\'s checkpoint'), 'B\'s prompt says it was handed on at the checkpoint');

  // A: the fixed notice, filed as the node board's own (kind `task`, the board's task id), and its task_complete refused.
  const fixed = `Task ${T} was handed on to another agent at your checkpoint: you no longer hold it. Stop working on it.`;
  const notice = await until(async () => {
    const box = await ma.tool('inbox');
    return (Array.isArray(box) ? box : []).find((m) => m.body === fixed);
  });
  check(notice?.kind === 'task' && (notice.refs ?? []).includes(T), `A gets the fixed handed-on notice (${said(notice)})`);
  const done = await ma.tool('task_complete', { task_id: T, summary: 'done' });
  check(refusal(done) === 'task.not_owner', `A's task_complete is refused (${said(done)})`);

  check(errors.length === 0, `the page logged no error (${errors.slice(0, 3).join(' | ')})`);
} catch (e) {
  failed++;
  console.log('FAIL', e.stack ?? e);
  if (stack?.page) await stack.page.screenshot({ path: join(tmpdir(), 'task-handon-shared-e2e-error.png') }).catch(() => {});
} finally {
  for (const m of clients) m.close();
  await stack?.close();
  rmSync(own, { recursive: true, force: true });
}
console.log(failed ? `${failed} check(s) failed` : 'PASS');
process.exit(failed ? 1 : 0);

// Round 5's live-hub checks (agent-28): the controls the demo cannot show, on a real hub and node with fake agents only
// (agora-fake-agent), under the frame AGORA_E2E_FRAME chooses (run it under both, `shell` and `old`).
// - A pane's head card (t-4359): Restart asks, stops the agent and opens the Start window with its kind chosen (Start there starts it
//   again); Stop asks and closes the agent. Before the fix beside this script, Restart from the head card stopped the agent and then
//   opened nothing: the confirm that held the plan was the head card's, which is gone once the agent is closed.
// - Board's Add task on the shared board (a project on two machines): the shell's second-area head, or the old frame's board window.
//   The task reaches the hub's board (an agent's task_list sees it) and its card shows.
// - Team chat's composer in a room (the shell's): a draft is never retargeted by choosing another room, and goes to its own room's agents.
// - Lock: the window signs out and the sign-in screen shows; the agents keep running; a reload stays signed out.
// Team chat's post to everyone, under both frames, is e2e-team-chat-post.mjs (and its reload checks); the pane ⋯ Restart… is
// e2e-restart-agent.mjs.
// Each check prints `ok` or `FAIL`. Exits 1 if any check failed.
//
//   PW_DIR=<dir with node_modules/playwright-core> AGORA_E2E_FRAME=shell node scripts/e2e-live-controls.mjs
// See browser-harness.mjs for prerequisites. AGORA_TEST_BINARY names the agora binary (else target/debug/agora).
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
const until = async (ok, ms = 20000) => {
  const end = Date.now() + ms;
  for (;;) {
    const v = await ok();
    if (v) return v;
    if (Date.now() > end) return false;
    await sleep(300);
  }
};

// ADR-0158: only an agent's own processes speak on its mesh socket; the fake agent's relay carries the test's connection.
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
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'e2e-live-controls', version: '1' } });
  child.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n');
  return {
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

// The project, on two machines (laptop and desk, each its own copy with the same commits), so its tasks are on the hub's shared board.
const own = mkdtempSync(join(tmpdir(), 'agt-live-'));
const rev = join(own, 'rev');
mkdirSync(rev);
const genv = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
const git = (...args) => execFileSync('git', ['-C', rev, ...args], { env: genv }).toString().trim();
writeFileSync(join(rev, '.agent-project.json'), JSON.stringify({ project_id: randomUUID() }) + '\n');
git('init', '-q', '-b', 'main');
git('add', '.');
git('commit', '-q', '-m', 'init');
const deskCopy = join(own, 'desk-rev');
cpSync(rev, deskCopy, { recursive: true });

let stack;
const clients = [];
try {
  stack = await startStack({ meshRelay: true, projects: [rev], binary: process.env.AGORA_TEST_BINARY });
  const { page, run, bin, env, home, proj, origin, errors, addNode } = stack;
  const desk = await addNode({ id: 'desk', project: deskCopy });
  page.setDefaultTimeout(30000);
  const shell = await shellShown(page);
  console.log(`frame: ${shell ? 'shell' : 'old'}`);
  const id = (out) => out.match(/agent-\d+/)?.[0];
  // `agora agent list`: id, kind, state, run state.
  const listed = () => run(['agent', 'list']).trim().split('\n').filter(Boolean).map((l) => l.split('\t'));
  const runningShells = () => listed().filter(([, kind, , st]) => kind === 'shell' && st === 'running').map(([i]) => i);

  // ---- The shared board: an agent on each machine; laptop's makes a task, so the project's board is listed.
  const a = id(run(['agent', 'start', 'fake-adapter', '--cwd', rev]));
  const b = id(desk.run(['agent', 'start', 'fake-adapter', '--cwd', deskCopy]));
  const ma = await mesh(bin, env, await relaySocket(home, a));
  clients.push(ma);
  const first = await ma.tool('task_create', { title: 'Write the release notes', detail: 'Fixture detail.' });
  check(!!first?.task_id, `an agent makes a task on the shared board (${JSON.stringify(first).slice(0, 160)}; desk ${b})`);

  // ---- A pane's head card: Restart, then Stop.
  const confirm = page.getByRole('alertdialog');
  const startWin = page.getByRole('dialog', { name: 'Start an agent' });
  // Shows the agent (`agent-N` on laptop) in the first pane: ⋯ Show… lists the open agents by name only, so each Shell is tried in turn
  // until the pane holds this one.
  const inPane = async (agent) => {
    await page.goto(`${origin}/#/`);
    await goPlace(page, 'Agents');
    const pane = page.locator(`[data-pane][data-agent="laptop/${agent}"]`);
    for (let i = 0; i < 6 && !(await pane.count()); i++) {
      await page.getByRole('button', { name: /^Pane options/ }).first().click();
      await page.getByRole('menuitem', { name: 'Show…' }).click();
      const items = page.getByRole('menuitemradio').filter({ hasText: /^shell/ });
      await items.first().waitFor();
      const n = await items.count();
      await items.nth(i % n).click();
      await sleep(300);
    }
    const head = pane.locator('[data-pane-head]').first();
    await head.waitFor();
    return head;
  };
  const s1 = id(run(['agent', 'start', 'shell', '--cwd', rev]));
  await until(() => runningShells().includes(s1));
  let head = await inPane(s1);
  check(await head.locator('[data-pane-restart]').isVisible(), 'the head card offers Restart');
  await head.locator('[data-pane-restart]').click();
  await confirm.waitFor();
  check(/^Restart .+\?$/.test(await confirm.locator('h2').innerText()), 'Restart asks first, in the restart confirm');
  await confirm.getByRole('button', { name: 'Stop and restart…', exact: true }).click();
  const opened = await startWin.waitFor({ timeout: 60000 }).then(() => true, () => false);
  check(opened, 'once the agent is closed, the Start window opens (it opened nothing before the fix)');
  check(!runningShells().includes(s1), 'the agent Restart stopped is not running');
  if (opened) {
    await page.waitForFunction(() => [...document.querySelectorAll('[role=dialog] button')].some((x) => x.textContent === 'Start' || x.textContent === 'Use this folder'), null, { timeout: 60000 });
    if (await startWin.getByRole('button', { name: 'Use this folder', exact: true }).count()) await startWin.getByRole('button', { name: 'Use this folder', exact: true }).click();
    await page.waitForFunction(() => !!document.querySelector('[role=dialog] [role=radiogroup][aria-label="Which agent"] [role=radio][aria-checked=true]'), null, { timeout: 60000 });
    const kind = await startWin.getByRole('radiogroup', { name: 'Which agent' }).getByRole('radio', { checked: true }).getAttribute('aria-label');
    check(kind === 'Shell', `the window chose the agent's kind (${kind})`);
    const before = runningShells();
    await startWin.getByRole('button', { name: 'Start', exact: true }).click();
    await startWin.waitFor({ state: 'detached', timeout: 90000 });
    check(!!(await until(() => runningShells().some((x) => !before.includes(x)), 60000)), 'Start there started the agent again');
  }

  const s2 = id(run(['agent', 'start', 'shell', '--cwd', rev]));
  await until(() => runningShells().includes(s2));
  head = await inPane(s2);
  await head.locator('[data-pane-stop]').click();
  await confirm.waitFor();
  check(/^Close .+\?$/.test(await confirm.locator('h2').innerText()), `Stop asks first, in Close agent's confirm (${await confirm.locator('h2').innerText()})`);
  await confirm.getByRole('button', { name: 'Close agent', exact: true }).click();
  await confirm.waitFor({ state: 'detached', timeout: 60000 });
  check(!!(await until(() => !runningShells().includes(s2), 60000)), 'Stop closed the agent');
  check(!(await startWin.isVisible()), 'Stop opens no Start window');

  // ---- Board: Add task on the shared board.
  const title = 'Check the live controls';
  if (shell) {
    await page.goto(`${origin}/#/`);
    await goPlace(page, 'Board');
    const rows = page.locator('aside.shell-side [data-board-projects] button').filter({ hasNotText: 'All projects' }).filter({ hasText: /1 task · / });
    check(!!(await until(async () => (await rows.count()) > 0)), 'Board lists the project with its one task');
    await rows.first().click();
    await page.locator('[data-board-add-task]').click();
  } else {
    await page.goto(`${origin}/#/`);
    await page.getByRole('tab', { name: 'Projects', exact: true }).click();
    const card = page.locator('button[data-project-id]:visible').filter({ hasText: /(^|\D)1 task(?!s)/ });
    check(!!(await until(async () => (await card.count()) > 0)), 'the window lists the project with its one task');
    await card.first().click();
    await page.getByRole('dialog').getByRole('button', { name: 'Add task', exact: true }).first().click();
  }
  const form = page.locator('form').filter({ has: page.getByLabel('Title', { exact: true }) }).last();
  await form.getByLabel('Title', { exact: true }).fill(title);
  await form.getByLabel('Description', { exact: true }).fill('Made in the window by e2e-live-controls.');
  await form.getByRole('button', { name: 'Add task', exact: true }).click();
  const seen = await until(async () => {
    const r = await ma.tool('task_list', {});
    return JSON.stringify(r).includes(title);
  }, 30000);
  check(!!seen, 'the task reaches the shared board (an agent\'s task_list lists it)');
  check(!!(await until(async () => (await page.getByRole('button', { name: `Details for ${title}` }).count()) > 0)), 'its card shows on the board');
  await page.keyboard.press('Escape');

  // ---- Team chat's composer in a room (t-4360), the shell's (the old frame has no rooms; its composer is e2e-team-chat-post's): a draft
  // typed in one room is never retargeted by choosing another; it goes to the room it was typed in, and the To follows the room after.
  if (shell) {
    const other = id(run(['agent', 'start', 'shell', '--cwd', proj]));
    await until(() => runningShells().includes(other));
    const mo = await mesh(bin, env, await relaySocket(home, other));
    clients.push(mo);
    await page.goto(`${origin}/#/`);
    await goPlace(page, 'Team chat');
    // The project is named "rev" on laptop and "desk-rev" on desk; its room takes the name most of its agents give (laptop's fake agent
    // and Shells against desk's one fake agent), so "rev" in every browser whatever order the agents came in (t-4476). An exact match, so
    // a room named "desk-rev" never passes for it.
    const room = (name) => page.locator('aside.shell-side [data-chat-room]').filter({ has: page.locator('b', { hasText: new RegExp(`^Everyone in ${name}$`) }) }).first();
    await room('rev').click();
    const composer = page.locator('form.team-composer');
    const to = () => composer.locator('[data-team-to]').textContent();
    check(!!(await until(async () => (await to()) === 'Everyone in rev')), `in rev's room the composer writes to Everyone in rev (${await to()})`);
    const words = 'a draft typed in the rev room';
    await composer.locator('textarea').fill(words);
    await room('proj').click();
    await sleep(500);
    check((await to()) === 'Everyone in rev', `choosing proj's room keeps the draft's To (${await to()})`);
    await composer.locator('button[type="submit"]').click();
    check(await composer.locator('[role="status"]', { hasText: /^Sent to / }).waitFor({ timeout: 15000 }).then(() => true, () => false),
      `the composer says it was sent (${await composer.locator('[role="status"]').textContent().catch(() => '')})`);
    const got = async (c) => JSON.stringify(await c.tool('inbox', {})).includes(words);
    check(!!(await until(() => got(ma))), 'rev\'s agent got the draft');
    check(!(await got(mo)), 'proj\'s agent did not');
    check(!!(await until(async () => (await to()) === 'Everyone in proj')), `once sent, the To follows the room shown (${await to()})`);
  }

  // ---- Lock: last, it signs the window out.
  // Both machines' running agents: laptop's fake agent and restarted Shell (and Team chat's proj Shell), desk's fake agent.
  const running = () => [...listed().map((r) => ['laptop', ...r]), ...desk.run(['agent', 'list']).trim().split('\n').filter(Boolean).map((l) => ['desk', ...l.split('\t')])]
    .filter(([, , , , st]) => st === 'running').map(([m, i]) => `${m}/${i}`).sort();
  const runningBefore = running();
  await page.goto(`${origin}/#/`);
  await (shell ? page.locator('nav.shell-bar') : page.locator('.ide')).first().waitFor();
  await page.getByRole('button', { name: 'Lock', exact: true }).click();
  const signIn = page.locator('button[type=submit]');
  check(!!(await signIn.waitFor({ timeout: 15000 }).then(() => true, () => false)), 'Lock shows the sign-in screen');
  check((await page.locator('nav.shell-bar, .ide').count()) === 0, 'the window is gone after Lock');
  await sleep(2000);
  const runningAfter = running();
  check(runningBefore.length >= 3 && JSON.stringify(runningAfter) === JSON.stringify(runningBefore), `the agents keep running (${runningAfter.join(' ')})`);
  await page.reload();
  await sleep(3000);
  check((await page.locator('nav.shell-bar, .ide').count()) === 0 && (await signIn.count()) > 0, 'a reload stays signed out');

  check(errors.length === 0, `no page errors ${JSON.stringify(errors).slice(0, 300)}`);
} catch (e) {
  failed++;
  console.log(`FAIL ${e.message.split("\n").slice(0, 4).join(" / ")}`);
  if (stack?.page) await stack.page.screenshot({ path: join(own, 'live-controls-error.png') }).then(() => console.log(`shot: ${join(own, 'live-controls-error.png')}`)).catch(() => {});
} finally {
  for (const c of clients) c.close();
  await stack?.close();
  if (!failed) rmSync(own, { recursive: true, force: true });
}
console.log(failed ? `FAIL e2e-live-controls: ${failed} failed` : 'ok   e2e-live-controls');
process.exit(failed ? 1 : 0);

// t-19118: a flow on a shared project that both machines meet only after their nodes started, as a person does it: an agent started in a
// folder from the window. The other flow scripts name the project to the node (`node run --project`), so they never saw that a machine
// which met it later refused the hub's team and flow: the flow stayed at "Waiting for Developer" for ever, the agent free.
// - Two machines, `desk` and `lap`, start with another project each. D on lap and R on desk are started from Start an agent in a clone
//   of the project; the hub starts again before anything of the team or the flow is made.
// - D gets the Developer role, R the Reviewer's; the owner signs "Develop and review" in the window. Task 1 must reach D; D reports it;
//   its review must reach R.
// - Lap's node starts again. D is started once more there and takes the role; task 2 must reach it, the flow not started anew.
// Each check prints `ok` or `FAIL`. Exits 1 if any check failed. About a minute. Fake agents only, no check, so it runs on Windows too.
// Needs the normal browser-harness prerequisites. AGORA_TEST_WEB names a built web folder (else apps/web/dist; `embedded`: the binary's).
import './own-git.mjs';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { openStart, startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { goPlace, moveToDo, shellShown } from './e2e-frame.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; return !!ok; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const flat = (s) => (s ?? '').replace(/\s+/g, ' ').trim();
const until = async (ok, ms = 20000) => {
  for (const end = Date.now() + ms; ;) {
    const v = await ok();
    if (v || Date.now() > end) return v || false;
    await sleep(300);
  }
};

const own = mkdtempSync(join(tmpdir(), 'agt-fm-'));
const uuid = randomUUID(), pid = `id:${uuid}`;
const genv = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
const gitIn = (dir, ...a) => execFileSync('git', ['-C', dir, ...a], { env: genv, stdio: ['ignore', 'pipe', 'pipe'] });
const repo = (name, file, text) => {
  const dir = join(own, name);
  mkdirSync(dir);
  writeFileSync(join(dir, file), text);
  gitIn(dir, 'init', '-q', '-b', 'main');
  gitIn(dir, 'add', '.');
  gitIn(dir, 'commit', '-q', '-m', name);
  return dir;
};
const first = repo('origin', '.agent-project.json', `${JSON.stringify({ project_id: uuid })}\n`);
const clone = (name) => { const dir = join(own, name); execFileSync('git', ['clone', '-q', first, dir], { env: genv, stdio: 'ignore' }); return dir; };
const dirs = { desk: clone('desk-clone'), lap: clone('lap-clone') };

let stack;
const clients = [];
const web = process.env.AGORA_TEST_WEB === 'embedded' ? '' : process.env.AGORA_TEST_WEB;
try {
  stack = await startStack({ groupBy: 'project', logDir: own, ...(web !== undefined ? { web } : {}) });
  const { page, bin, env, home, hubDir, addNode, origin } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  writeFileSync(join(home, 'manifests/probe.toml'), `kind = "probe"\ndisplay_name = "probe"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(fake)}, "--adapter", "--relay-session"]\n`);
  const nodes = {};
  for (const id of ['desk', 'lap']) nodes[id] = await addNode({ id, project: repo(`${id}-other`, 'a.txt', id), hostname: id, policy: 'flow = give\n' });
  const keeps = (id) => {
    const file = join(nodes[id].home, 'data', 'hub-teams.json');
    return existsSync(file) && readFileSync(file, 'utf8').includes(pid);
  };

  const clear = async () => { for (let i = 0; i < 3 && (await page.getByRole('dialog').count()); i++) { await page.keyboard.press('Escape'); await sleep(200); } };
  /** Starts a probe in `machine`'s clone from the window; its address. */
  const startOn = async (machine) => {
    await page.goto(`${origin}/#/`);
    await sleep(700);
    await clear();
    await openStart(page);
    const dialog = page.getByRole('dialog');
    await dialog.waitFor();
    // A few short names stand side by side; more are a list.
    const list = dialog.getByRole('combobox', { name: 'Machine', exact: true });
    if (await list.count()) { await list.click(); await page.locator(`[role=option][data-value="${machine}"]`).click(); } else await dialog.getByText(machine, { exact: true }).first().click();
    await dialog.getByLabel('Working folder', { exact: true }).fill(dirs[machine]);
    await dialog.getByRole('button', { name: 'Use this folder', exact: true }).click();
    await dialog.getByRole('radio', { name: 'probe', exact: true }).click({ timeout: 60000 });
    await dialog.getByRole('button', { name: 'Start', exact: true }).click();
    await page.waitForURL(new RegExp(`#/agent/${machine}%2F`), { timeout: 60000 });
    return decodeURIComponent(new URL(page.url()).hash.slice('#/agent/'.length));
  };
  const team = (...args) => execFileSync(bin, ['team', ...args, '--hub-dir', hubDir], { env, stdio: ['ignore', 'pipe', 'pipe'] }).toString();
  const version = () => { try { return Number(team('show', pid).match(/^version\t(\d+)/m)?.[1] ?? 0); } catch { return 0; } };
  const role = async (who, as) => { const was = version(); team('role', pid, who, as); await until(() => version() > was, 15000); };
  const mesh = async (who) => { const [m, a] = who.split('/'); const c = await meshRelay(bin, nodes[m].home, a, 'e2e-flow-met'); clients.push(c); return c; };
  const boardButton = page.locator(`button[data-project-id="${pid}"]:visible`);
  const openProject = async (tab) => {
    await page.goto(`${origin}/#/`);
    await clear();
    await sleep(700);
    if (!(await shellShown(page))) throw new Error('e2e-flow-met needs the window shell');
    await goPlace(page, 'Projects');
    await page.locator('aside.shell-side button').filter({ hasText: /^All projects/ }).first().click();
    await boardButton.first().waitFor({ timeout: 30000 });
    await boardButton.first().click();
    await page.locator(`[data-project-tab="${tab}"]`).click({ timeout: 30000 });
  };
  const holds = (m, who, title, not) => until(async () => {
    const all = await m.tool('task_list');
    return Array.isArray(all) && all.find((x) => x.title === title && x.task_id !== not && x.status === 'claimed' && [who, who.split('/')[1]].includes(x.owner));
  }, 45000);
  const flowPage = page.locator('[data-flow-page]').first();
  const standing = async () => { await openProject('flow'); await flowPage.waitFor(); return flat(await page.locator('.flow-task').first().innerText().catch(() => 'no task in the flow')); };

  const d = await startOn('lap');
  const r = await startOn('desk');
  check(d.startsWith('lap/') && r.startsWith('desk/'), `started from the window in a clone both machines had not met before: D=${d} R=${r}`);
  await stack.stopHub();
  stack.startHub(...(web !== undefined ? [web] : []));
  check(await until(() => { try { return version() >= 0 && team('show', pid) !== undefined; } catch { return false; } }, 30000), 'the hub started again');
  await sleep(3000);
  await role(d, 'developer');
  await role(r, 'reviewer');
  check(await until(() => keeps('desk') && keeps('lap'), 15000), `both machines keep the hub's statement of the project's team (desk ${keeps('desk')}, lap ${keeps('lap')})`);

  // ---- The owner's flow, signed in the window.
  await openProject('flow');
  await flowPage.locator('[data-flow-setup-open]').click({ timeout: 30000 });
  const setup = page.locator('[data-flow-setup]');
  await setup.waitFor();
  await setup.getByText('Develop and review', { exact: true }).click();
  // Two at once: task 1 waits for the owner's decision while task 2 is given.
  await setup.locator('[data-flow-at-once]').selectOption('2');
  await setup.locator('[data-flow-review-on]').click();
  await page.locator('[data-review-confirm="on"] [data-review-confirm-go]').click();
  const start = setup.locator('[data-flow-start]');
  check(await until(async () => !(await start.isDisabled()), 20000), 'Start flow is offered');
  await start.click();
  await page.locator('[data-flow-sign-confirm] [data-flow-sign-go]').click();
  await setup.waitFor({ state: 'detached', timeout: 30000 });

  let md = await mesh(d);
  const mr = await mesh(r);
  const add = async (title) => {
    const id = (await mr.tool('task_create', { title, labels: ['flow'] }))?.task_id;
    await openProject('tasks');
    await moveToDo(page, title);
    return id;
  };
  const t1 = await add('met: first');
  const one = await holds(mr, d, 'met: first');
  if (!check(one, 'the flow gives task 1 to D on lap')) console.log(`     the Flow page: ${await standing()}`);
  if (one) {
    const said = await md.tool('task_complete', { task_id: t1, summary: 'done' });
    check(!said?.error, 'D reports it');
    check(await holds(mr, r, 'met: first', t1), 'its review goes to R on desk');
  }

  // ---- Lap's node starts again; nothing is signed anew.
  md.close();
  await nodes.lap.restart();
  check(keeps('lap'), 'lap still keeps it after its node started again');
  const d2 = await startOn('lap');
  await role(d2, 'developer');
  md = await mesh(d2);
  await add('met: second');
  if (!check(await holds(mr, d2, 'met: second'), `the flow gives task 2 to lap after that (${d2})`)) console.log(`     the Flow page: ${await standing()}`);
  check(stack.errors.length === 0, `no page errors (${stack.errors.slice(0, 3).join(' | ')})`);
} catch (e) {
  console.log(`FAIL ${e.stack ?? e}`);
  failed++;
} finally {
  if (failed) {
    try { for (const line of readFileSync(join(own, 'hub.log'), 'utf8').split('\n').filter((x) => /flow/.test(x)).slice(-12)) console.log(`     hub: ${line}`); } catch { /* no log */ }
  }
  for (const c of clients) c.close();
  await stack?.close();
  rmSync(own, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
}
console.log(failed ? `${failed} check(s) failed` : 'e2e-flow-met: all checks passed');
process.exit(failed ? 1 : 0);

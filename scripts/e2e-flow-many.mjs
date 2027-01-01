// ADR-0169 Amendment D end to end (t-11088 c4): two flows in force on one shared board, each taking its own label's cards, set up from
// the owner's window against a real hub and two real nodes with fake agents (agora-fake-agent). No real coding agent or account is used.
// - The project has a clone on each of two machines, `desk` and `lap`, each with `flow = give_and_check`, on the hub's shared board.
//   D develops on lap, R reviews on desk (from the CLI).
// - The owner sets up `bugs` (cards labelled `bug` go to the Developer), then, with Add a flow…, `docs` beside it. Set up first says that
//   `docs` taking `bug` cards could take the same tasks as `bugs`, with Start flow off; with the label `doc` it signs (v2, an addition).
// - Both are in force: the Flow page lists two, the board's line names both. A `bug` card goes to D, a `doc` card to R.
// - The owner stops `bugs` alone from its row: `docs` stays in force and the page shows it alone; a new `bug` card is taken by no flow,
//   and a new `doc` card goes to R.
// - Each check prints `ok` or `FAIL`. Exits 1 if any check failed.
// Needs the normal browser-harness prerequisites and an agora built with the several-flows steps (AGORA_TEST_BINARY names it).
// AGORA_TEST_WEB names a built web folder (else apps/web/dist). AGORA_SCREENSHOTS=<dir> saves the Flow page and the line in both themes.
import './own-git.mjs';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { goPlace, moveToDo, shellShown } from './e2e-frame.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const flat = (s) => (s ?? '').replace(/\s+/g, ' ').trim();
const mesh = (home, agent) => meshRelay(stack.bin, home, agent, 'e2e-flow-many');

// One flow of three steps: take the next card of `label` from To do, give it to `slot`, wait until it is reported, then the next.
const flowText = (name, label, slot) => `format = 1
name = "${name}"
slots = ["${slot}"]

[[steps]]
id = "take"
kind = "take"
column = "todo"
label = "${label}"
next = "give"

[[steps]]
id = "give"
kind = "give"
slot = "${slot}"
next = "wait"

[[steps]]
id = "wait"
kind = "wait"
for = "reported"
next = "take"
`;

const own = mkdtempSync(join(tmpdir(), 'agt-flow-many-'));
const origin0 = join(own, 'origin');
const uuid = randomUUID();
const pid = `id:${uuid}`;
mkdirSync(origin0);
const genv = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
const gitIn = (dir, ...a) => execFileSync('git', ['-C', dir, ...a], { env: genv, stdio: ['ignore', 'pipe', 'pipe'] }).toString();
writeFileSync(join(origin0, '.agent-project.json'), JSON.stringify({ project_id: uuid }) + '\n');
gitIn(origin0, 'init', '-q', '-b', 'main');
gitIn(origin0, 'add', '.');
gitIn(origin0, 'commit', '-q', '-m', 'init');
const deskDir = join(own, 'desk-clone');
const lapDir = join(own, 'lap-clone');
for (const d of [deskDir, lapDir]) execFileSync('git', ['clone', '-q', origin0, d], { env: genv, stdio: 'ignore' });

let stack;
const clients = [];
try {
  stack = await startStack({ groupBy: 'project', logDir: own, ...(process.env.AGORA_TEST_WEB ? { web: process.env.AGORA_TEST_WEB } : {}) });
  const { page, bin, env, home, hubDir, addNode, origin } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), 'agora-fake-agent');
  writeFileSync(join(home, 'manifests/probe.toml'), `kind = "probe"\ndisplay_name = "probe"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(fake)}, "--adapter", "--relay-session"]\n`);
  const desk = await addNode({ id: 'desk', project: deskDir, hostname: 'desk', policy: 'flow = give_and_check\n' });
  const lap = await addNode({ id: 'lap', project: lapDir, hostname: 'lap', policy: 'flow = give_and_check\n' });
  const id = (out) => out.match(/agent-\d+/)?.[0];
  const startOn = (node, dir) => id(node.run(['agent', 'start', 'probe', '--cwd', dir]));
  const team = (...args) => {
    try { return { ok: true, out: execFileSync(bin, ['team', ...args, '--hub-dir', hubDir], { env, stdio: ['ignore', 'pipe', 'pipe'] }).toString() }; } catch (e) {
      return { ok: false, out: `${e.stdout}${e.stderr}` };
    }
  };
  const until = async (ok, ms = 20000) => {
    const end = Date.now() + ms;
    for (;;) {
      const v = await ok();
      if (v) return v;
      if (Date.now() > end) return false;
      await sleep(300);
    }
  };
  const said = (x) => JSON.stringify(x).slice(0, 200);

  // ---- The team: L leads on desk (it makes the cards), R reviews on desk, D develops on lap.
  const l = startOn(desk, deskDir);
  const r = startOn(desk, deskDir);
  const d = startOn(lap, lapDir);
  console.log(`agents: L=desk/${l} R=desk/${r} D=lap/${d}`);
  const version = () => Number(team('show', pid).out.split('\n').find((x) => x.startsWith('version\t'))?.split('\t')[1] ?? -1);
  const roles = [];
  for (const [n, args] of [[1, ['lead', pid, `desk/${l}`]], [2, ['role', pid, `lap/${d}`, 'developer']], [3, ['role', pid, `desk/${r}`, 'reviewer']]]) {
    roles.push(team(...args));
    await until(() => version() >= n, 15000);
  }
  check(roles.every((x) => x.ok), `the team: L leads, D develops on lap, R reviews on desk (${roles.map((x) => flat(x.out)).join(' | ')})`);
  const ml = await mesh(desk.home, l);
  const mr = await mesh(desk.home, r);
  const md = await mesh(lap.home, d);
  clients.push(ml, md, mr);
  const task = async (taskId) => (await ml.tool('task_list', { task_id: taskId }))?.[0];
  const holder = async (taskId) => (await task(taskId))?.owner ?? '';
  const isD = (owner) => owner === `lap/${d}` || owner === d;
  const isR = (owner) => owner === `desk/${r}` || owner === r;
  const card = async (title, label) => (await ml.tool('task_create', { title, labels: [label] }))?.task_id;

  // ---- The window.
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name, target) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.waitForTimeout(300);
      await (target ?? page).screenshot({ path: join(shots, `flow-many-e2e-${name}-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: null });
  };
  const boardButton = page.locator(`button[data-project-id="${pid}"]:visible`);
  const openBoard = async () => {
    await page.goto(`${origin}/#/`);
    for (let i = 0; i < 3 && (await page.getByRole('dialog').count()); i++) await page.keyboard.press('Escape');
    await sleep(1000);
    if (!(await shellShown(page))) throw new Error('e2e-flow-many needs the window shell');
    await goPlace(page, 'Projects');
    const all = page.locator('aside.shell-side button').filter({ hasText: /^(All projects|Tüm projeler)/ });
    await all.first().click();
    await boardButton.first().waitFor({ timeout: 30000 });
    await boardButton.first().click();
    await page.locator('[data-project-tab="tasks"]').waitFor();
  };
  const openFlow = async () => {
    await openBoard();
    await page.locator('[data-project-tab="flow"]').waitFor({ timeout: 30000 });
    await page.locator('[data-project-tab="flow"]').click();
    await page.locator('[data-flow-page]').first().waitFor();
    return page.locator('[data-flow-page]').first();
  };
  const setup = page.locator('[data-flow-setup]');
  // Set up's text, as pasted: Edit as text, the whole text replaced, then the steps read again.
  const writeText = async (text) => {
    await setup.locator('[data-flow-edit-text]').first().click();
    const area = setup.locator('[data-flow-text]');
    await area.waitFor();
    await area.fill(text);
    await setup.locator('[data-flow-edit-text]').first().click();
  };
  const sign = async () => {
    await setup.locator('[data-flow-start]').click();
    const confirm = page.locator('[data-flow-sign-confirm]');
    await confirm.waitFor({ timeout: 15000 });
    const words = flat(await confirm.innerText());
    await confirm.locator('[data-flow-sign-go]').click();
    await setup.waitFor({ state: 'detached', timeout: 30000 }).catch(() => {});
    return words;
  };
  const listed = async () => page.locator('[data-flow-list-row]').evaluateAll((rows) => rows.map((x) => x.textContent ?? ''));

  // ---- The first flow, `bugs`.
  let flowPage = await openFlow();
  check(await flowPage.getAttribute('data-flow-page') === 'none', 'the shared board offers a flow and has none yet');
  await flowPage.locator('[data-flow-setup-open]').click();
  await setup.waitFor();
  check(!(await setup.locator('[data-flow-place]').count()), 'with no flow in force, Set up offers no choice of place');
  await writeText(flowText('bugs', 'bug', 'developer'));
  await until(async () => !(await setup.locator('[data-flow-start]').isDisabled()), 15000);
  const reason0 = flat(await setup.locator('[data-flow-setup-reason]').innerText().catch(() => ''));
  check(!(await setup.locator('[data-flow-start]').isDisabled()), `Start flow is offered for bugs (${reason0 || 'no reason shown'})`);
  await sign();
  const first = await until(async () => (await page.locator('[data-flow-page]').first().getAttribute('data-flow-page').catch(() => null)) === 'enabled', 30000);
  check(!!first, 'the Flow page shows bugs running');

  // ---- The second, `docs`, beside it.
  flowPage = await openFlow();
  const add = page.getByRole('button', { name: 'Add a flow…', exact: true });
  const offered = await until(async () => (await add.count()) > 0, 30000);
  check(!!offered, 'the Flow page offers Add a flow… (the hub and both machines agreed flow.many.v1)');
  await add.first().click();
  await setup.waitFor();
  const place = setup.locator('[data-flow-place]');
  check(await place.count() === 1 && await place.locator('input[value="add"]').isChecked(), 'Set up opens on adding the flow beside the one in force');
  await writeText(flowText('docs', 'bug', 'reviewer'));
  const overlapSaid = await until(async () => /could take the same tasks as bugs/.test(await setup.locator('[data-flow-setup-reason]').innerText().catch(() => '')), 15000);
  check(!!overlapSaid && await setup.locator('[data-flow-start]').isDisabled(),
    `taking bug cards beside bugs, Set up says the overlap and Start flow is off (${flat(await setup.locator('[data-flow-setup-reason]').innerText().catch(() => ''))})`);
  await shoot('overlap', setup);
  await writeText(flowText('docs', 'doc', 'reviewer'));
  await until(async () => !(await setup.locator('[data-flow-start]').isDisabled()), 15000);
  check(!(await setup.locator('[data-flow-start]').isDisabled()), 'with its own label, Start flow is offered for docs');
  const confirmed = await sign();
  check(/Runs beside bugs\./.test(confirmed), `the confirmation says docs runs beside bugs (${confirmed.slice(0, 160)})`);
  const alert = await setup.locator('[role=alert]').innerText().catch(() => '');
  check(!alert, `the hub takes the addition (${flat(alert) || 'no refusal'})`);
  const both = await until(async () => (await listed()).length === 2, 30000);
  const rows = await listed();
  check(!!both && rows.some((x) => x.includes('bugs')) && rows.some((x) => x.includes('docs')), `the Flow page lists both flows in force (${rows.map(flat).join(' | ')})`);
  await shoot('page', page.locator('[data-flow-page]').first());

  // ---- Each flow takes its own label's card and gives it to its own part.
  const t1 = await card('e2e many: a bug', 'bug');
  const t2 = await card('e2e many: a doc', 'doc');
  await openBoard();
  await moveToDo(page, 'e2e many: a bug');
  await moveToDo(page, 'e2e many: a doc');
  const given1 = await until(async () => isD(await holder(t1)), 60000);
  const given2 = await until(async () => isR(await holder(t2)), 60000);
  check(!!given1, `bugs gives the bug card to D on lap (${said(await task(t1))})`);
  check(!!given2, `docs gives the doc card to R on desk (${said(await task(t2))})`);
  // The board draws its line over its columns, so once it holds cards.
  await openBoard();
  await page.locator('[data-project-tab="tasks"]').click();
  const line = page.locator('[data-flow-line="many"]');
  const lineShown = await until(async () => (await line.count()) > 0, 30000);
  const lineText = lineShown ? flat(await line.first().innerText()) : '';
  check(!!lineShown && /2 flows/.test(lineText) && lineText.includes('bugs') && lineText.includes('docs'), `the board's line names both (${lineText})`);
  if (!lineShown) {
    const lines = await page.locator('[data-flow-line]').evaluateAll((l) => l.map((x) => `${x.dataset.flowLine}: ${x.textContent}`));
    const frames = await page.locator('[data-board-frame]').count();
    const tabs = await page.locator('[data-project-tab]').evaluateAll((l) => l.map((x) => `${x.dataset.projectTab}${x.getAttribute('aria-selected') === 'true' ? '*' : ''}`));
    console.log(`     lines: ${JSON.stringify(lines)}; board frames: ${frames}; tabs: ${tabs.join(' ')}; url: ${page.url()}`);
  }
  if (lineShown) await shoot('line', line.first());
  const done1 = await md.tool('task_complete', { task_id: t1, summary: 'fixed' });
  const done2 = await mr.tool('task_complete', { task_id: t2, summary: 'written' });
  check(!done1?.error && !done2?.error, `D and R report their cards (${said(done1)} ${said(done2)})`);

  // ---- Stop bugs alone, from its row.
  flowPage = await openFlow();
  const bugsRow = page.locator('[data-flow-list-row]').filter({ hasText: 'bugs' });
  await bugsRow.locator('[data-flow-stop]').click();
  await page.getByRole('dialog').getByRole('button', { name: /^Stop/ }).last().click();
  const alone = await until(async () => (await listed()).length === 0
    && (await page.locator('[data-flow-page]').first().getAttribute('data-flow-page').catch(() => null)) === 'enabled'
    && (await page.locator('[data-flow-page]').first().innerText().catch(() => '')).includes('docs'), 30000);
  check(!!alone, `after Stop on bugs' row, docs is in force alone and its page shows without a list (${flat(await page.locator('[data-flow-page]').first().innerText().catch(() => '')).slice(0, 160)})`);
  const t3 = await card('e2e many: another bug', 'bug');
  const t4 = await card('e2e many: another doc', 'doc');
  await openBoard();
  await moveToDo(page, 'e2e many: another bug');
  await moveToDo(page, 'e2e many: another doc');
  const given4 = await until(async () => isR(await holder(t4)), 60000);
  check(!!given4, `docs still gives a doc card to R (${said(await task(t4))})`);
  await sleep(5000);
  const kept3 = await holder(t3);
  check(!kept3, `no flow takes the bug card once bugs is stopped (${said(await task(t3))})`);
  const errors = stack.errors ?? [];
  check(errors.length === 0, `no page errors (${errors.slice(0, 3).join(' | ')})`);
} catch (e) {
  console.log(`FAIL ${e.stack ?? e}`);
  failed++;
} finally {
  if (failed) {
    for (const name of ['hub', 'node-desk', 'node-lap']) {
      try {
        for (const line of readFileSync(join(own, `${name}.log`), 'utf8').split('\n').filter((x) => x.includes('flow'))) console.log(`     ${name}: ${line}`);
      } catch { /* no log */ }
    }
  }
  for (const c of clients) c.close();
  await stack?.close();
  rmSync(own, { recursive: true, force: true });
}
console.log(failed ? `${failed} check(s) failed` : 'e2e-flow-many: all checks passed');
process.exit(failed ? 1 : 0);

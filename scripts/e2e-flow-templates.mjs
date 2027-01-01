// t-11010 end to end: Set up a flow offers the templates in `manifests/flows/` as cards, and one chosen there is set up, signed and run
// by a real node, against a real hub with fake agents (agora-fake-agent). No real coding agent or account is used.
// - The project lives on machine `desk`, on its own board (`board.local_review`), with `flow = give_and_check`. Three agents there hold
//   the team's roles from the CLI: L leads, D develops, R reviews (as e2e-flow.mjs).
// - The owner opens Set up a flow: six template cards, the first chosen; each card, chosen in turn, shows its own steps with no refusal.
// - The owner chooses "Develop and review" (`dev-review`, no check), starts it and signs it; desk takes it.
// - A task labelled `flow`: the flow gives it to D; D reports it; the flow makes a review task and gives it to R, never to D.
// - Stop from the window: the flow is stopped.
// - Each check prints `ok` or `FAIL`. Exits 1 if any check failed.
// Needs the normal browser-harness prerequisites. AGORA_TEST_WEB names a built web folder (else apps/web/dist). Uses the window shell.
// AGORA_SCREENSHOTS=<dir> also saves screenshots of the cards in both themes.
import './own-git.mjs';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { goPlace, moveToDo, shellShown } from './e2e-frame.mjs';

const TEMPLATES = readdirSync(join(dirname(fileURLToPath(import.meta.url)), '../manifests/flows')).filter((f) => f.endsWith('.toml')).length;

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const flat = (s) => (s ?? '').replace(/\s+/g, ' ').trim();

// ADR-0158: only an agent's own processes speak on its mesh socket; the fake adapter's `--relay-session` carries the test's
// connections from inside its tree (as e2e-team.mjs).
const mesh = (home, agent) => meshRelay(stack.bin, home, agent, 'e2e-flow-templates');

// The project, made before the stack so its id (and the policy that puts it on its machine's board) is known when the node starts.
const own = mkdtempSync(join(tmpdir(), 'agt-flowt-'));
const rev = join(own, 'rev');
const uuid = randomUUID();
const pid = `id:${uuid}`;
mkdirSync(rev);
const genv = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
const git = (...a) => execFileSync('git', ['-C', rev, ...a], { env: genv, stdio: ['ignore', 'pipe', 'pipe'] }).toString();
writeFileSync(join(rev, '.agent-project.json'), JSON.stringify({ project_id: uuid }) + '\n');
git('init', '-q', '-b', 'main');
git('add', '.');
git('commit', '-q', '-m', 'init');

let stack;
const clients = [];
try {
  stack = await startStack({ groupBy: 'project', logDir: own, ...(process.env.AGORA_TEST_WEB ? { web: process.env.AGORA_TEST_WEB } : {}) });
  const { page, bin, env, home, hubDir, addNode, origin } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), 'agora-fake-agent');
  writeFileSync(join(home, 'manifests/probe.toml'), `kind = "probe"\ndisplay_name = "probe"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(fake)}, "--adapter", "--relay-session"]\n`);
  const desk = await addNode({ id: 'desk', project: rev, policy: `board.local_review = ${pid}\nflow = give_and_check\n` });
  const id = (out) => out.match(/agent-\d+/)?.[0];
  const startOn = (node) => id(node.run(['agent', 'start', 'probe', '--cwd', rev]));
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

  // ---- The team: L leads, D develops, R reviews (from the CLI; e2e-team covers the window's own team steps).
  const l = startOn(desk);
  const d = startOn(desk);
  const r = startOn(desk);
  console.log(`agents: L=desk/${l} D=desk/${d} R=desk/${r}`);
  // Each change names the version it read, so the next waits until the hub shows the last one.
  const version = () => Number(team('show', pid).out.split('\n').find((x) => x.startsWith('version\t'))?.split('\t')[1] ?? -1);
  const roles = [];
  for (const [n, args] of [[1, ['lead', pid, `desk/${l}`]], [2, ['role', pid, `desk/${d}`, 'developer']], [3, ['role', pid, `desk/${r}`, 'reviewer']]]) {
    roles.push(team(...args));
    await until(() => version() >= n, 15000);
  }
  check(roles.every((x) => x.ok), `the team: L leads, D develops, R reviews (${roles.map((x) => flat(x.out)).join(' | ')})`);
  const ml = await mesh(desk.home, l);
  const md = await mesh(desk.home, d);
  const mr = await mesh(desk.home, r);
  clients.push(ml, md, mr);
  const task = async (m, taskId) => (await m.tool('task_list', { task_id: taskId }))?.[0];
  const holder = async (taskId) => (await task(ml, taskId))?.owner ?? '';

  // ---- The window: the project's board on desk, then its Flow page.
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name, target) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.waitForTimeout(300);
      await (target ?? page).screenshot({ path: join(shots, `flow-templates-e2e-${name}-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: null });
  };
  // A machine's own board is shown in All projects, as its own card naming its writer (the side lists the hub's copy): its dialog has
  // the board's Tasks and its Flow tab.
  const boardButton = page.locator(`button[data-project-id="${pid}"]:visible`).filter({ hasNotText: /machine/ });
  const openBoard = async () => {
    await page.goto(`${origin}/#/`);
    for (let i = 0; i < 3 && (await page.getByRole('dialog').count()); i++) await page.keyboard.press('Escape');
    await sleep(1000);
    if (!(await shellShown(page))) throw new Error('e2e-flow-templates needs the window shell');
    await goPlace(page, 'Projects');
    const all = page.locator('aside.shell-side button').filter({ hasText: /^(All projects|Tüm projeler)/ });
    await all.first().click();
    await boardButton.first().waitFor({ timeout: 30000 });
    await boardButton.first().click();
    await page.locator('[data-project-tab="tasks"]').waitFor();
  };
  const openFlow = async () => {
    await openBoard();
    await page.locator('[data-project-tab="flow"]').waitFor({ timeout: 30000 }).catch(async (e) => {
      if (process.env.AGORA_E2E_DEBUG) await page.screenshot({ path: join(process.env.AGORA_E2E_DEBUG, 'no-flow-tab.png') });
      throw new Error(`no Flow tab on desk's board: ${e.message.split('\n')[0]}`);
    });
    await page.locator('[data-project-tab="flow"]').click();
    await page.locator('[data-flow-page]').first().waitFor();
    return page.locator('[data-flow-page]').first();
  };

  const flowPage = await openFlow();
  check(await flowPage.getAttribute('data-flow-page') === 'none', 'the board on desk offers a flow and has none yet');
  await flowPage.locator('[data-flow-setup-open]').click();
  const setup = page.locator('[data-flow-setup]');
  await setup.waitFor();
  const cards = setup.locator('[data-flow-template]');
  const names = await cards.evaluateAll((l) => l.map((x) => x.dataset.flowTemplate));
  check(names.length === TEMPLATES && names[0] === 'lead-dev-review', `Set up a flow offers the ${TEMPLATES} templates as cards (${names.join(' ')})`);
  const checked = await setup.locator('[data-flow-template][aria-checked="true"]').evaluateAll((l) => l.map((x) => x.dataset.flowTemplate));
  check(checked.join() === 'lead-dev-review', `the first is chosen when the dialog opens (${checked})`);
  await shoot('cards', setup);
  // Each card, chosen in turn: its own name and steps, and nothing refused.
  const bad = [];
  for (const name of names) {
    await setup.locator(`[data-flow-template="${name}"]`).click();
    const shown = await setup.locator('[data-flow-setup-name]').innerText().catch(() => '');
    const steps = await setup.locator('[data-flow-steps] [data-flow-step]').count();
    const refused = await setup.locator('[data-flow-refused]').count();
    if (shown !== name || steps < 4 || refused) bad.push(`${name}: shows ${shown}, ${steps} steps, ${refused} refused`);
  }
  check(bad.length === 0, `each card shows its own flow's steps, none refused (${bad.join('; ') || names.length + ' cards'})`);
  await setup.locator('[data-flow-template="dev-review"]').click();
  const steps = await setup.locator('[data-flow-steps] [data-flow-step]').evaluateAll((l) => l.map((x) => x.dataset.flowStep));
  check(steps.length === 7 && steps[3] === 'give-reviewer', `Develop and review: seven steps, no check (${steps.join(' ')})`);
  await until(async () => !(await setup.locator('[data-flow-start]').isDisabled()), 15000);
  const reason = await setup.locator('[data-flow-setup-reason]').innerText().catch(() => '');
  check(!(await setup.locator('[data-flow-start]').isDisabled()), `Start flow is offered with every part running (${flat(reason) || 'no reason shown'})`);
  await setup.locator('[data-flow-start]').click();
  const signConfirm = page.locator('[data-flow-sign-confirm]');
  await signConfirm.waitFor({ timeout: 15000 });
  await signConfirm.locator('[data-flow-sign-go]').click();
  await setup.waitFor({ state: 'detached', timeout: 30000 }).catch(() => {});
  const startAlert = await setup.locator('[role=alert]').innerText().catch(() => '');
  check(!startAlert, `desk takes the signed template (${flat(startAlert) || 'no refusal'})`);
  const enabled = await until(async () => (await page.locator('[data-flow-page]').first().getAttribute('data-flow-page').catch(() => null)) === 'enabled', 30000);
  check(!!enabled, 'the Flow page shows the flow running');
  const running = flat(await page.locator('[data-flow-page]').first().innerText().catch(() => ''));
  check(running.includes('dev-review'), `the flow running is the chosen template (${running.slice(0, 120)})`);

  // ---- A task: given to D, reported, a review task for R.
  const t1 = (await ml.tool('task_create', { title: 'e2e flow templates: first', labels: ['flow'] }))?.task_id;
  await openBoard();
  await moveToDo(page, 'e2e flow templates: first');
  const given1 = await until(async () => (await holder(t1)) === d, 30000);
  check(!!t1 && !!given1, `the flow gives the task to D, the developer (${said(await task(ml, t1))})`);
  const done1 = await md.tool('task_complete', { task_id: t1, summary: 'done' });
  check(!done1?.error, `D reports the task (${said(done1)})`);
  const review = await until(async () => {
    const all = (await ml.tool('task_list')) ?? [];
    return Array.isArray(all) && all.find((x) => x.task_id !== t1 && x.title === 'e2e flow templates: first' && x.owner);
  }, 60000);
  check(!!review && review.owner === r, `the flow makes a review task and gives it to R, never to D (${said(review)})`);
  void mr;

  // ---- Stop, from the window.
  const again = await openFlow();
  await again.locator('[data-flow-stop]').first().click();
  const confirm = page.getByRole('dialog').getByRole('button', { name: /^Stop/ });
  await confirm.first().waitFor();
  await confirm.first().click();
  const stopped = await until(async () => (await page.locator('[data-flow-page]').first().getAttribute('data-flow-page').catch(() => null)) === 'stopped', 30000);
  check(!!stopped, 'Stop: the Flow page shows the flow stopped');
  const errors = stack.errors ?? [];
  check(errors.length === 0, `no page errors (${errors.slice(0, 3).join(' | ')})`);
} catch (e) {
  console.log(`FAIL ${e.stack ?? e}`);
  failed++;
} finally {
  if (failed) {
    try {
      for (const line of readFileSync(join(own, 'node-desk.log'), 'utf8').split('\n').filter((x) => x.includes('flow'))) console.log(`     desk: ${line}`);
    } catch { /* no log */ }
  }
  for (const c of clients) c.close();
  await stack?.close();
  rmSync(own, { recursive: true, force: true });
}
console.log(failed ? `${failed} check(s) failed` : 'e2e-flow-templates: all checks passed');
process.exit(failed ? 1 : 0);

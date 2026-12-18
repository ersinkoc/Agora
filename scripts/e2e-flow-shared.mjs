// ADR-0169 Amendment A end to end (t-6476, S3d-5): a shared project's flow, which the hub runs, set up and stopped from the owner's
// window against a real hub and two real nodes with fake agents (agora-fake-agent). No real coding agent or account is used.
// - The project has a clone on each of two machines, `desk` and `lap`, each with `flow = give_and_check`; it is on the hub's shared
//   board (no machine's own board), whose Review the owner turns on from Set up a flow (ADR-0125 Amendment C, `TaskReviewSet`): the
//   template's last step asks for the owner's review. Three agents hold the team's roles from the CLI: L leads and R reviews on desk, D develops on lap.
// - The owner opens the shared board's Flow page (offered by the hub's own `flow.v1`, which only the unscoped owner's window gets), sets
//   up the template `lead-dev-review` with its check changed to one that passes while the project holds a file `pass`
//   (`git ls-files --error-unmatch pass`), and starts it: the window signs it with its own device key, which both machines trust.
// - Task 1: the hub's flow gives it to D on lap; D reports it; the check runs on lap, in D's folder, and passes; the flow makes a review
//   task and gives it to R on desk, never to D; R reports it; the owner accepts task 1 in the window.
// - Stop from the window: the flow is stopped.
// - Each check prints `ok` or `FAIL`. Exits 1 if any check failed.
// Needs the normal browser-harness prerequisites. AGORA_TEST_WEB names a built web folder (else apps/web/dist). Uses the window shell.
// AGORA_E2E_SPECIALISTS=1 also pins the Developer to a specialty on an activation candidate (ADR-0185).
// AGORA_SCREENSHOTS=<dir> also saves screenshots of the shared Flow page in both themes.
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { goPlace, shellShown } from './e2e-frame.mjs';

const specialist = process.env.AGORA_E2E_SPECIALISTS === '1';
if (specialist && process.env.AGORA_REMOTE_ORIGIN) throw new Error('Use only the disposable local stack');
const brief = 'Review the sample file.';
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const flat = (s) => (s ?? '').replace(/\s+/g, ' ').trim();

// ADR-0158: only an agent's own processes speak on its mesh socket; the fake adapter's `--relay-session` carries the test's
// connections from inside its tree (as e2e-team.mjs).
const mesh = (home, agent) => meshRelay(stack.bin, home, agent, 'e2e-flow');

// The project, made before the stack: one repository, a clone of it for each machine (the same project id, so one shared board).
const own = mkdtempSync(join(tmpdir(), 'agt-flow-shared-'));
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

// The template's check, changed to one that needs no toolchain: true while the project tracks a file `pass`.
const CHECK = 'argv = ["git", "ls-files", "--error-unmatch", "pass"]';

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

  // ---- The team: L leads and R reviews on desk, D develops on lap (from the CLI).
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
  check(roles.every((x) => x.ok), `the team: L leads, D develops on lap, R reviews (${roles.map((x) => flat(x.out)).join(' | ')})`);
  const ml = await mesh(desk.home, l);
  const mr = await mesh(desk.home, r);
  const md = await mesh(lap.home, d);
  clients.push(ml, md, mr);
  const task = async (m, taskId) => (await m.tool('task_list', { task_id: taskId }))?.[0];
  const holder = async (taskId) => (await task(ml, taskId))?.owner ?? '';
  const isD = (owner) => owner === `lap/${d}` || owner === d;
  const isR = (owner) => owner === `desk/${r}` || owner === r;

  // ---- The window: the project's shared board (the hub's), then its Flow page.
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name, target) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.waitForTimeout(300);
      await (target ?? page).screenshot({ path: join(shots, `flow-shared-e2e-${name}-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: null });
  };
  // The shared board is the hub's: its card in All projects says it is on several machines.
  const boardButton = page.locator(`button[data-project-id="${pid}"]:visible`);
  const openBoard = async () => {
    await page.goto(`${origin}/#/`);
    for (let i = 0; i < 3 && (await page.getByRole('dialog').count()); i++) await page.keyboard.press('Escape');
    await sleep(1000);
    if (!(await shellShown(page))) throw new Error('e2e-flow-shared needs the window shell (AGORA_E2E_FRAME=shell or unset)');
    await goPlace(page, 'Board');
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
      throw new Error(`no Flow tab on the shared board: ${e.message.split('\n')[0]}`);
    });
    await page.locator('[data-project-tab="flow"]').click();
    await page.locator('[data-flow-page]').first().waitFor();
    return page.locator('[data-flow-page]').first();
  };

  if (specialist) {
    await openBoard();
    await page.locator('[data-project-tab="team"]').click();
    const panel = page.locator('[data-project-team]');
    await panel.getByRole('button', { name: 'New specialist', exact: true }).click();
    const form = panel.locator('form').filter({ has: page.locator('textarea') });
    await form.locator('input[required]').fill('Fixture expert');
    await form.locator('textarea').fill(brief);
    await form.locator('button[type=submit]').click();
    const choice = panel.getByRole('combobox', { name: 'Assign to a running agent' });
    await choice.locator('option[value="0"]').waitFor({ state: 'attached' });
    check(await choice.locator('option').count() === 2, 'placeholder and one eligible Developer');
    await choice.selectOption('0');
    await panel.getByRole('button', { name: 'Remove assignment' }).waitFor();
  }
  let flowPage = await openFlow();
  check(await flowPage.getAttribute('data-flow-page') === 'none', 'the shared board offers a flow (the hub runs it) and has none yet');
  // Review is off on the shared board yet: the template, which waits for the owner's Review decision, cannot start, and says why.
  await flowPage.locator('[data-flow-setup-open]').click();
  const setup = page.locator('[data-flow-setup]');
  await setup.waitFor();
  const offReason = flat(await setup.locator('[data-flow-setup-reason]').innerText().catch(() => ''));
  check(/Review is off/.test(offReason) && await setup.locator('[data-flow-start]').isDisabled(), `without the board's Review, Start flow is off and says why (${offReason})`);
  await shoot('review-off', setup);
  // The owner turns the board's Review on from the reason, after the confirm that says what changes (ADR-0125 Amendment C).
  await setup.locator('[data-flow-review-on]').click();
  const confirmReview = page.locator('[data-review-confirm="on"]');
  await confirmReview.waitFor();
  await shoot('review-confirm', confirmReview);
  await confirmReview.locator('[data-review-confirm-go]').click();
  const reviewOn = await until(async () => !(await setup.locator('[data-flow-review-on]').count())
    && !/Review is off/.test(await setup.locator('[data-flow-setup-reason]').innerText().catch(() => '')), 15000);
  check(!!reviewOn, 'the owner turns the shared board\'s Review on from Set up a flow, after its confirm');
  await page.keyboard.press('Escape');
  await setup.waitFor({ state: 'detached' }).catch(() => {});
  flowPage = await openFlow();
  await flowPage.locator('[data-flow-setup-open]').click();
  await setup.waitFor();
  const choices = await setup.locator('[data-flow-machine]').evaluateAll((m) => m.map((x) => x.dataset.flowMachine));
  check(choices.length === 2 && choices.every((c) => c === 'give_and_check'), `Set up a flow shows both machines' choice, give and check (${choices})`);
  if (specialist) {
    const badge = setup.locator('[data-flow-part="developer"] [aria-pressed]').filter({ hasText: 'Fixture expert' });
    await badge.click();
    check(await badge.getAttribute('aria-pressed') === 'true', 'specialist selected');
  }
  // The template, its check changed in the steps editor.
  await setup.locator('[data-flow-edit-step="3"]').click();
  const command = setup.locator('[data-flow-edit-field="argv"]');
  await command.fill('git ls-files --error-unmatch pass');
  await command.press('Enter');
  await setup.locator('[data-flow-edit-text]').first().click();
  const written = await setup.locator('[data-flow-text]').inputValue();
  check(written.includes(CHECK), `the editor writes the check back into the text (${flat(written.split('\n').find((x) => x.startsWith('argv')))})`);
  await until(async () => !(await setup.locator('[data-flow-refused]').count()) && !(await setup.locator('[data-flow-start]').isDisabled()), 15000);
  const reason = await setup.locator('[data-flow-setup-reason]').innerText().catch(() => '');
  check(!(await setup.locator('[data-flow-start]').isDisabled()), `Start flow is offered with every part running (${flat(reason) || 'no reason shown'})`);
  await shoot('setup', setup);
  await setup.locator('[data-flow-start]').click();
  const signConfirm = page.locator('[data-flow-sign-confirm]');
  await signConfirm.waitFor({ timeout: 15000 });
  if (specialist) check((await signConfirm.innerText()).includes(brief), 'the owner sees the specialist instructions before signing');
  await signConfirm.locator('[data-flow-sign-go]').click();
  await setup.waitFor({ state: 'detached', timeout: 30000 }).catch(() => {});
  const startAlert = await setup.locator('[role=alert]').innerText().catch(() => '');
  check(!startAlert, `the owner's signed flow is taken by the hub (${flat(startAlert) || 'no refusal'})`);
  if (specialist && startAlert) throw new Error('Specialist activation refused');
  const enabled = await until(async () => (await page.locator('[data-flow-page]').first().getAttribute('data-flow-page').catch(() => null)) === 'enabled', 30000);
  check(!!enabled, 'the Flow page shows the shared flow running');
  await shoot('running', page.locator('[data-flow-page]').first());

  // ---- Task 1: given to D on lap, reported, the check passes there, a review task for R on desk, accepted by the owner.
  writeFileSync(join(lapDir, 'pass'), 'yes\n');
  gitIn(lapDir, 'add', 'pass');
  gitIn(lapDir, 'commit', '-q', '-m', 'pass');
  const t1 = (await ml.tool('task_create', { title: 'e2e shared flow: first', labels: ['flow'] }))?.task_id;
  const given1 = await until(async () => isD(await holder(t1)), 60000);
  check(!!t1 && !!given1, `the hub's flow gives task 1 to D on lap (${said(await task(ml, t1))})`);
  if (specialist && !given1) throw new Error('Missing pinned give');
  const done1 = await md.tool('task_complete', { task_id: t1, summary: 'done' });
  check(!done1?.error, `D reports task 1 (${said(done1)})`);
  const review = await until(async () => {
    const all = (await ml.tool('task_list')) ?? [];
    return Array.isArray(all) && all.find((x) => x.task_id !== t1 && x.title === 'e2e shared flow: first' && x.owner);
  }, 90000);
  check(!!review && isR(review.owner), `the check passes on lap, and the flow gives a review task of task 1 to R on desk, never to D (${said(review)})`);
  const reviewed = review && await mr.tool('task_complete', { task_id: review.task_id, summary: 'looks right' });
  check(!!review && !reviewed?.error, `R reports the review (${said(reviewed)})`);
  // The owner accepts task 1 in the window (the flow's `ask` waits for that).
  await openBoard();
  const card1 = page.locator('li[data-task-id]').filter({ hasText: 'e2e shared flow: first' }).filter({ hasNot: page.locator('text=looks right') });
  await card1.first().waitFor({ timeout: 30000 });
  const readReport = card1.first().getByRole('button', { name: 'Read report', exact: true });
  const accept = card1.first().getByRole('button', { name: 'Accept', exact: true });
  if (await readReport.count()) await readReport.first().click();
  const offered = await until(async () => (await accept.count()) > 0 && !(await accept.first().isDisabled()), 30000);
  check(!!offered, 'the window offers Accept on task 1 after its report is read');
  if (offered) await accept.first().click();
  const accepted = await until(async () => (await task(ml, t1))?.status === 'done', 30000);
  check(!!accepted, `the owner's Accept takes task 1 to Done (${said(await task(ml, t1))})`);

  // ---- Stop, from the window.
  flowPage = await openFlow();
  await flowPage.locator('[data-flow-stop]').first().click();
  const confirm = page.getByRole('dialog').getByRole('button', { name: /^Stop/ });
  await confirm.first().waitFor();
  await confirm.first().click();
  const stopped = await until(async () => (await page.locator('[data-flow-page]').first().getAttribute('data-flow-page').catch(() => null)) === 'stopped', 30000);
  check(!!stopped, 'Stop: the Flow page shows the shared flow stopped');
  await shoot('stopped', page.locator('[data-flow-page]').first());
  // ---- The board's settings: Review is on, and turning it off asks first, saying what changes (kept as it is here).
  await openBoard();
  await page.locator('[data-project-tab="settings"]').click();
  const reviewSwitch = page.locator('[data-board-review]');
  await reviewSwitch.waitFor();
  check(await reviewSwitch.getAttribute('data-board-review') === 'on', 'the board\'s settings say Review is on');
  await shoot('board-review', reviewSwitch);
  await reviewSwitch.locator('[data-board-review-switch]').click();
  const askOff = page.locator('[data-review-confirm="off"]');
  await askOff.waitFor();
  check(/Accept or return the tasks waiting in Review first/.test(await askOff.innerText()), 'turning Review off asks first, saying what changes');
  await shoot('board-review-off-confirm', askOff);
  await askOff.getByRole('button', { name: 'Keep it as it is' }).click();
  await askOff.waitFor({ state: 'detached' });
  check(await reviewSwitch.getAttribute('data-board-review') === 'on', 'keeping it leaves Review on');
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
console.log(failed ? `${failed} check(s) failed` : 'e2e-flow-shared: all checks passed');
process.exit(failed ? 1 : 0);

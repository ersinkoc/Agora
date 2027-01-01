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
// AGORA_E2E_SPECIALIST_RESTARTS=1 with it adds t-9195's restarts (ADR-0185 step 13): D's run ends and starts again while task 2 waits for its
// report (the run pauses, nothing of the flow moves), lap's node and the hub restart (still paused), and the owner binds D's new run,
// assigns the specialty again and enables the flow again with fresh signed pins (the task is given again and goes on); then t-10412:
// task 3's check (a 30 s script) runs on lap when the owner clears the specialty, and the hub ends it (ADR-0191). Linux only (it finds
// D's adapter by /proc, and the check is a shell script).
// AGORA_SCREENSHOTS=<dir> also saves screenshots of the shared Flow page in both themes.
import './own-git.mjs';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { goPlace, moveToDo, shellShown, pressAnswer } from './e2e-frame.mjs';

const specialist = process.env.AGORA_E2E_SPECIALISTS === '1';
if (process.platform === 'win32' && specialist && process.env.AGORA_E2E_SPECIALIST_RESTARTS === '1') {
  console.log('UNSUPPORTED e2e-flow-shared specialist restarts: this mode needs pgrep and Linux /proc/<pid>/cwd (exit 77).');
  process.exit(77);
}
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
// t-10412 (with the restart switch, Linux): the same check from a script in each clone, which first marks its start and waits 30 s while
// the clone holds `slow`, then marks its return; a check the hub ends (ADR-0191) never writes the return.
const restarts = process.env.AGORA_E2E_SPECIALISTS === '1' && process.env.AGORA_E2E_SPECIALIST_RESTARTS === '1';
const CHECK_LINE = restarts ? 'sh slow-check.sh' : 'git ls-files --error-unmatch pass';
const CHECK = restarts ? 'argv = ["sh", "slow-check.sh"]' : 'argv = ["git", "ls-files", "--error-unmatch", "pass"]';
if (restarts) {
  for (const d of [deskDir, lapDir]) {
    writeFileSync(join(d, 'slow-check.sh'), 'if [ -e slow ]; then touch check-started; sleep 30; touch check-returned; fi\nexec git ls-files --error-unmatch pass\n');
  }
}

let stack;
const clients = [];
try {
  stack = await startStack({ groupBy: 'project', logDir: own, ...(process.env.AGORA_TEST_WEB ? { web: process.env.AGORA_TEST_WEB } : {}) });
  const { page, bin, env, home, hubDir, addNode, origin } = stack;
  // The hub stopped and started again on its own folder (the harness's own restart).
  const stackRestartHub = async () => { await stack.stopHub(); stack.startHub(...(process.env.AGORA_TEST_WEB ? [process.env.AGORA_TEST_WEB] : [])); };
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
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
    if (!(await shellShown(page))) throw new Error('e2e-flow-shared needs the window shell');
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
  await command.fill(CHECK_LINE);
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
  await openBoard();
  await moveToDo(page, 'e2e shared flow: first');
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
  if (offered) await pressAnswer(accept.first());
  const accepted = await until(async () => (await task(ml, t1))?.status === 'done', 30000);
  check(!!accepted, `the owner's Accept takes task 1 to Done (${said(await task(ml, t1))})`);

  // ---- t-9195 (ADR-0185 step 13, items 3 to 5), AGORA_E2E_SPECIALIST_RESTARTS=1 with the specialist switch: the pinned Developer's run
  // changes while task 2 waits for its report; the run pauses and nothing of the flow moves; a restart of lap's node and of the hub
  // leaves it paused; the owner assigns the specialty again and enables the flow again with fresh signed pins, and the run goes on.
  if (specialist && process.env.AGORA_E2E_SPECIALIST_RESTARTS === '1') {
    // D is the only agent on lap: its adapter process is the fake adapter whose working folder is lap's clone.
    const pidOfD = () => {
      let out = '';
      try { out = execFileSync('pgrep', ['-f', '--', 'agora-fake-agent --adapter']).toString(); } catch { return 0; }
      return out.trim().split('\n').map(Number).find((p) => { try { return readlinkSync(`/proc/${p}/cwd`) === lapDir; } catch { return false; } }) ?? 0;
    };
    const cardText = async (title) => {
      await openBoard();
      const card = page.locator('li[data-task-id]').filter({ hasText: title }).first();
      await card.waitFor({ timeout: 30000 });
      return flat(await card.innerText());
    };
    const reviewOf = async (title, exceptId) => {
      const all = (await ml.tool('task_list')) ?? [];
      return Array.isArray(all) && all.find((x) => x.task_id !== exceptId && x.title === title && x.owner);
    };
    const T2 = 'e2e shared flow: second';
    const t2 = (await ml.tool('task_create', { title: T2, labels: ['flow'] }))?.task_id;
    await openBoard();
    await moveToDo(page, T2);
    const given2 = await until(async () => isD(await holder(t2)), 60000);
    check(!!t2 && !!given2, `the pinned give of task 2 reaches D on lap (${said(await task(ml, t2))})`);
    // Item 3/4: D's run ends and its node starts it again, after the give and before its report.
    const first = pidOfD();
    if (first) process.kill(first, 'SIGKILL');
    const second = await until(() => { const p = pidOfD(); return p && p !== first ? p : false; }, 60000);
    check(!!first && !!second, `D's node starts it again as a new run (${first} -> ${second})`);
    const pausedText = 'The flow is paused';
    const paused = await until(async () => (await cardText(T2)).includes(pausedText), 60000);
    check(!!paused, `task 2's run pauses once its pinned run is gone (${await cardText(T2)})`);
    // The new run's report moves nothing of the flow: no check, no review task while the run is paused.
    const md2 = await mesh(lap.home, d);
    clients.push(md2);
    const late = await md2.tool('task_complete', { task_id: t2, summary: 'done after a restart' });
    console.log(`     D's report from its new run: ${said(late)}`);
    await sleep(15000);
    check(!(await reviewOf(T2, t2)), 'no review task is made for task 2 while its run is paused');
    // Item 5: lap's node and the hub restart with the run paused; it reads back paused, and still nothing moves.
    await lap.restart();
    await stackRestartHub();
    const back = await until(async () => (await cardText(T2)).includes(pausedText), 90000);
    check(!!back, `after a restart of lap's node and of the hub, task 2's run is still paused (${await cardText(T2)})`);
    check(!(await reviewOf(T2, t2)), 'and still no review task for task 2');
    // Item 4's end: D runs again (a node's restart ends an adapter agent it does not hold; it is resumed by hand, as a person would),
    // the owner assigns the specialty to it again and enables the flow again with fresh signed pins.
    console.log(`     lap after its restart: ${flat(lap.run(['agent', 'list']))}`);
    if (!pidOfD()) {
      try { console.log(`     resume D: ${flat(lap.run(['agent', 'resume', d]))}`); } catch (e) { console.log(`     resume D refused: ${flat(`${e.stdout ?? ''}${e.stderr ?? e.message}`)}`); }
    }
    const runsAgain = await until(() => pidOfD(), 60000);
    check(!!runsAgain, `D runs again on lap (${runsAgain})`);
    // ADR-0155 point 1: a new run keeps its role and has no binding until the owner binds it.
    check(/developer\s+lap\/\S+\s+not_bound/.test(team('show', pid).out), `D's new run keeps the Developer role, not bound (${flat(team('show', pid).out)})`);
    const v0 = version();
    const rebind = team('role', pid, `lap/${d}`, 'developer');
    await until(() => version() > v0, 15000);
    const bound = await until(() => /developer\s+lap\/\S+\s+bound/.test(team('show', pid).out), 30000);
    check(rebind.ok && !!bound, `the owner binds D's new run to its role again (${flat(team('show', pid).out)})`);
    await openBoard();
    await page.locator('[data-project-tab="team"]').click();
    const panel = page.locator('[data-project-team]');
    const choice = panel.getByRole('combobox', { name: 'Assign to a running agent' });
    const offeredAgain = await until(async () => (await choice.count()) > 0 && (await choice.locator('option[value="0"]').count()) > 0, 60000);
    check(!!offeredAgain, 'the Team panel offers the specialty to D\'s new run');
    if (!offeredAgain) {
      console.log(`     Team panel: ${flat(await panel.innerText())}`);
      console.log(`     team show: ${flat(team('show', pid).out)}`);
    }
    if (offeredAgain) {
      await choice.selectOption('0');
      await panel.getByRole('button', { name: 'Remove assignment' }).waitFor();
    }
    let again = await openFlow();
    await again.locator('[data-flow-setup-open]').first().click();
    await setup.waitFor();
    const badge2 = setup.locator('[data-flow-part="developer"] [aria-pressed]').filter({ hasText: 'Fixture expert' });
    if ((await badge2.getAttribute('aria-pressed')) !== 'true') await badge2.click();
    await until(async () => !(await setup.locator('[data-flow-start]').isDisabled()), 15000);
    await setup.locator('[data-flow-start]').click();
    await signConfirm.waitFor({ timeout: 15000 });
    await signConfirm.locator('[data-flow-sign-go]').click();
    await setup.waitFor({ state: 'detached', timeout: 30000 }).catch(() => {});
    const againAlert = await setup.locator('[role=alert]').innerText().catch(() => '');
    check(!againAlert, `the owner's flow enabled again with fresh signed pins is taken (${flat(againAlert) || 'no refusal'})`);
    // The run goes on from where it waited: the task, which lost its holder with D's old run, is given to D's new run again.
    const regiven = await until(async () => isD(await holder(t2)), 90000);
    check(!!regiven, `task 2 is given to D's new run (${said(await task(ml, t2))})`);
    const md3 = await mesh(lap.home, d);
    clients.push(md3);
    const done2 = await md3.tool('task_complete', { task_id: t2, summary: 'done' });
    check(!done2?.error, `D's new run reports task 2 (${said(done2)})`);
    const goesOn = await until(async () => await reviewOf(T2, t2), 120000);
    check(!!goesOn && isR(goesOn.owner), `the check passes and R gets task 2's review (${said(goesOn)})`);
    if (goesOn) await mr.tool('task_complete', { task_id: goesOn.task_id, summary: 'second looks right' });
    // The owner accepts task 2, which ends its run, so the flow takes the next task.
    await openBoard();
    const card2 = page.locator('li[data-task-id]').filter({ hasText: T2 }).filter({ hasNot: page.locator('text=second looks right') });
    await card2.first().waitFor({ timeout: 30000 });
    const read2 = card2.first().getByRole('button', { name: 'Read report', exact: true });
    const accept2 = card2.first().getByRole('button', { name: 'Accept', exact: true });
    if (await read2.count()) await read2.first().click();
    if (await until(async () => (await accept2.count()) > 0 && !(await accept2.first().isDisabled()), 30000)) await pressAnswer(accept2.first());
    const accepted2 = await until(async () => (await task(ml, t2))?.status === 'done', 30000);
    check(!!accepted2, `the owner's Accept takes task 2 to Done (${said(await task(ml, t2))})`);

    // t-10412 (ADR-0191): a check running on lap when the owner clears the pinned assignment. The run pauses at once (stale pins), and
    // the hub ends the check on lap: it never returns, no review task is made, and nothing of it counts.
    writeFileSync(join(lapDir, 'slow'), '');
    const T3 = 'e2e shared flow: third';
    const t3 = (await ml.tool('task_create', { title: T3, labels: ['flow'] }))?.task_id;
    await openBoard();
    await moveToDo(page, T3);
    const given3 = await until(async () => isD(await holder(t3)), 90000);
    check(!!t3 && !!given3, `task 3 is given to D on lap (${said(await task(ml, t3))})`);
    const done3 = await md3.tool('task_complete', { task_id: t3, summary: 'done' });
    check(!done3?.error, `D reports task 3 (${said(done3)})`);
    const started = await until(() => existsSync(join(lapDir, 'check-started')), 60000);
    check(!!started, 'task 3\'s check starts on lap (its start marker)');
    await openBoard();
    await page.locator('[data-project-tab="team"]').click();
    const remove = page.locator('[data-project-team]').getByRole('button', { name: 'Remove assignment' });
    await remove.click();
    const cleared = await until(async () => (await remove.count()) === 0, 15000);
    check(!!cleared, 'the owner clears the Developer\'s specialty while the check runs');
    const paused3 = await until(async () => (await cardText(T3)).includes(pausedText), 60000);
    check(!!paused3, `task 3's run pauses: its pins went stale (${await cardText(T3)})`);
    await sleep(35000);
    check(!existsSync(join(lapDir, 'check-returned')), 'the running check was ended on lap: 35 s later it never returned');
    // ADR-0191: it was the hub that ended it, by its run id, once no run waited on it.
    const hubLog = readFileSync(join(own, 'hub.log'), 'utf8');
    check(/a check no run waits on was ended on lap/.test(hubLog), 'the hub ended it on lap (FlowCheckEnd): its log says so');
    check(!(await reviewOf(T3, t3)), 'and no review task is made for task 3');
    rmSync(join(lapDir, 'slow'), { force: true });
  }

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

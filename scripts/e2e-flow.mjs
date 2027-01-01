// ADR-0169 end to end (t-6003 S3b-3c-3): a flow on a machine's own board, set up and stopped from the owner's window, against a real hub
// and a real node with fake agents (agora-fake-agent). No real coding agent or account is used.
// - The project lives on machine `desk`, on its own board (`board.local_review`), with `flow = give_and_check`. Three agents there hold
//   the team's roles from the CLI: L leads, D develops, R reviews.
// - The owner opens the board's Flow page, sets up the template `lead-dev-review` with its check changed to one that passes while the
//   project holds a file `pass` (`git ls-files --error-unmatch pass`), and starts it: the window signs it with its own device key, which
//   desk trusts (the harness's `node trust`). The check is changed in the steps editor (t-6175), so desk runs the text the window wrote
//   back; a row dragged above the branch first is refused there and changes nothing.
// - Task 1: the flow gives it to D; D reports it; the check passes in D's folder; the flow makes a review task and gives it to R, never
//   to D; R reports it; the owner accepts task 1 in the window; the leader is told.
// - Task 2: `pass` is gone; the flow gives it to D, D reports it, the check fails: the flow gives it to D again by itself (t-15780); its card
//   says that it went back once, and its details (read from desk) show the edge's note and the check's output.
// - The Flow page, opened afresh, shows the two checks of this hour as desk's board counted them (ADR-0176's `FlowInForce.use`).
// - Stop for this task on task 2's card (t-6653): its run ends with no refusal, and the flow goes on with task 3.
// - Near its end, Needs you's Open flow opens desk's own board on its Flow page (t-18336).
// - Stop from the window: the flow is stopped.
// - Each check prints `ok` or `FAIL`. Exits 1 if any check failed.
// Needs the normal browser-harness prerequisites. AGORA_TEST_WEB names a built web folder (else apps/web/dist). Uses the window shell.
// AGORA_SCREENSHOTS=<dir> also saves screenshots of the Flow page in both themes.
import './own-git.mjs';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { goPlace, moveToDo, shellShown, pressAnswer } from './e2e-frame.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const flat = (s) => (s ?? '').replace(/\s+/g, ' ').trim();

// ADR-0158: only an agent's own processes speak on its mesh socket; the fake adapter's `--relay-session` carries the test's
// connections from inside its tree (as e2e-team.mjs).
const mesh = (home, agent) => meshRelay(stack.bin, home, agent, 'e2e-flow');

// The project, made before the stack so its id (and the policy that puts it on its machine's board) is known when the node starts.
const own = mkdtempSync(join(tmpdir(), 'agt-flow-'));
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
      await (target ?? page).screenshot({ path: join(shots, `flow-e2e-${name}-${theme}.png`), animations: 'disabled' });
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
    if (!(await shellShown(page))) throw new Error('e2e-flow needs the window shell');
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

  let flowPage = await openFlow();
  check(await flowPage.getAttribute('data-flow-page') === 'none', 'the board on desk offers a flow (desk runs flows) and has none yet');
  await flowPage.locator('[data-flow-setup-open]').click();
  const setup = page.locator('[data-flow-setup]');
  await setup.waitFor();
  const choices = await setup.locator('[data-flow-machine]').evaluateAll((m) => m.map((x) => x.dataset.flowMachine));
  check(choices.includes('give_and_check'), `Set up a flow shows desk's own choice, give and check (${choices})`);
  // The template, its check changed in the steps editor (t-6175): the owner signs the text the editor wrote back, which is what is shown.
  await setup.locator('[data-flow-edit-text]').first().click();
  const text = setup.locator('[data-flow-text]');
  await text.waitFor();
  const template = await text.inputValue();
  check(template.includes('name = "lead-dev-review"') && template.includes('argv = ["cargo", "test"]'), 'the dialog starts from the template');
  await setup.locator('[data-flow-edit-text]').first().click();
  // A drag that would change what the flow does is refused: give-reviewer (row 6) above the branch. Since the template cards
  // (675d8f181) the row starts below a 900 px window: scrolled into view first, else the press lands outside the dialog and closes it.
  await setup.locator('[data-flow-edit-grip="5"]').scrollIntoViewIfNeeded();
  // The rows can still grow after the editor is drawn (a run in four here moved the grip 39 px down between its box and the press, which
  // then started no drag: CI 50517493211 attempt 1). Pressed once two looks 250 ms apart find the same boxes and the grip under the point.
  let grip;
  let branchRow;
  for (let tries = 0, last = ''; tries < 30; tries++) {
    grip = await setup.locator('[data-flow-edit-grip="5"]').boundingBox();
    branchRow = await setup.locator('[data-flow-step="tests-passed"]').boundingBox();
    const boxes = JSON.stringify([grip, branchRow]);
    const onGrip = !!grip && await page.evaluate(([x, y]) => !!document.elementFromPoint(x, y)?.closest('[data-flow-edit-grip="5"]'),
      [grip.x + grip.width / 2, grip.y + grip.height / 2]);
    if (boxes === last && onGrip) break;
    last = boxes;
    await page.waitForTimeout(250);
  }
  await page.mouse.move(grip.x + grip.width / 2, grip.y + grip.height / 2);
  await page.mouse.down();
  await page.mouse.move(grip.x + grip.width / 2, branchRow.y + 4, { steps: 8 });
  // The drop goes where the editor last drew the drag (its pointer-up reads that render): released once the branch row shows the drop above it.
  await setup.locator('[data-flow-step="tests-passed"].is-drop-before').waitFor({ timeout: 5000 }).catch(() => {});
  await page.mouse.up();
  const dragRefused = await setup.locator('[data-flow-edit-refused]').getAttribute('data-flow-edit-refused').catch(() => null);
  const after = await setup.locator('[data-flow-steps] [data-flow-step]').evaluateAll((l) => l.map((x) => x.dataset.flowStep));
  check(dragRefused === 'edge' && after[5] === 'give-reviewer', `dragging a step above the branch is refused and moves nothing (${dragRefused}; ${after.join(' ')})`);
  // The check's command, typed in its step's details.
  await setup.locator('[data-flow-edit-step="3"]').click();
  const command = setup.locator('[data-flow-edit-field="argv"]');
  await command.fill('git ls-files --error-unmatch pass');
  await command.press('Enter');
  await setup.locator('[data-flow-edit-text]').first().click();
  const written = await text.inputValue();
  check(written.includes(CHECK) && !(await setup.locator('[data-flow-refused]').count()), `the editor writes the check back into the text (${flat(written.split('\n').find((l) => l.startsWith('argv')))})`);
  await until(async () => !(await setup.locator('[data-flow-refused]').count()) && !(await setup.locator('[data-flow-start]').isDisabled()), 15000);
  const reason = await setup.locator('[data-flow-setup-reason]').innerText().catch(() => '');
  check(!(await setup.locator('[data-flow-start]').isDisabled()), `Start flow is offered with every part running (${flat(reason) || 'no reason shown'})`);
  await shoot('setup', setup);
  await setup.locator('[data-flow-start]').click();
  const signConfirm = page.locator('[data-flow-sign-confirm]');
  await signConfirm.waitFor({ timeout: 15000 });
  await signConfirm.locator('[data-flow-sign-go]').click();
  await setup.waitFor({ state: 'detached', timeout: 30000 }).catch(() => {});
  const startAlert = await setup.locator('[role=alert]').innerText().catch(() => '');
  check(!startAlert, `the owner's signed flow is taken (${flat(startAlert) || 'no refusal'})`);
  const enabled = await until(async () => (await page.locator('[data-flow-page]').first().getAttribute('data-flow-page').catch(() => null)) === 'enabled', 30000);
  check(!!enabled, 'the Flow page shows the flow running');
  await shoot('running', page.locator('[data-flow-page]').first());

  // ---- Task 1: given to D, reported, the check passes, a review task for R, accepted by the owner.
  writeFileSync(join(rev, 'pass'), 'yes\n');
  git('add', 'pass');
  git('commit', '-q', '-m', 'pass');
  const t1 = (await ml.tool('task_create', { title: 'e2e flow: first', labels: ['flow'] }))?.task_id;
  await openBoard();
  await moveToDo(page, 'e2e flow: first');
  const given1 = await until(async () => (await holder(t1)) === d, 30000);
  check(!!t1 && !!given1, `the flow gives task 1 to D, the developer (${said(await task(ml, t1))})`);
  const done1 = await md.tool('task_complete', { task_id: t1, summary: 'done' });
  check(!done1?.error, `D reports task 1 (${said(done1)})`);
  // The check passes: the flow makes the review task and gives it to R, never to D.
  const review = await until(async () => {
    const all = (await ml.tool('task_list')) ?? [];
    return Array.isArray(all) && all.find((x) => x.task_id !== t1 && x.title === 'e2e flow: first' && x.owner);
  }, 60000);
  check(!!review && review.owner === r, `the check passes, and the flow gives a review task of task 1 to R, never to D (${said(review)})`);
  const reviewed = review && await mr.tool('task_complete', { task_id: review.task_id, summary: 'looks right' });
  check(!!review && !reviewed?.error, `R reports the review (${said(reviewed)})`);
  // The owner accepts task 1 in the window (the flow's `ask` waits for that); the leader is told.
  await openBoard();
  const card1 = page.locator('li[data-task-id]').filter({ hasText: 'e2e flow: first' }).filter({ hasNot: page.locator('text=looks right') });
  await card1.first().waitFor({ timeout: 30000 });
  const runLine1 = await until(async () => flat(await card1.first().innerText()), 15000);
  console.log(`     task 1's card: ${String(runLine1).slice(0, 160)}`);
  if (!review && (await card1.first().locator('[data-flow-note]').count())) {
    await card1.first().locator('[data-flow-note] summary').click();
    console.log(`     task 1's last note: ${flat(await card1.first().locator('[data-flow-note]').innerText())}`);
  }
  // A machine board's Review: Read report, then Accept, on the card.
  const readReport = card1.first().getByRole('button', { name: 'Read report', exact: true });
  const accept = card1.first().getByRole('button', { name: 'Accept', exact: true });
  if (await readReport.count()) await readReport.first().click();
  const offered = await until(async () => (await accept.count()) > 0 && !(await accept.first().isDisabled()), 30000);
  check(!!offered, 'the window offers Accept on task 1 after its report is read');
  if (offered) await pressAnswer(accept.first());
  const accepted = await until(async () => (await task(ml, t1))?.status === 'done', 30000);
  check(!!accepted, `the owner's Accept takes task 1 to Done (${said(await task(ml, t1))})`);
  const told = await until(async () => {
    const inbox = (await ml.tool('inbox')) ?? [];
    return Array.isArray(inbox) && inbox.find((m) => m.kind === 'flow');
  }, 30000);
  // t-15894: the task the text is about is named after it.
  check(!!told && told.body === `[flow lead-dev-review] A task passed its review. (task ${t1})`, `the leader is told the flow's fixed text and its task (${said(told)})`);

  // ---- Task 2: `pass` is gone, so the check fails; the flow gives it back to D and its card shows the note and the check's output.
  git('rm', '-q', 'pass');
  git('commit', '-q', '-m', 'no pass');
  const t2 = (await ml.tool('task_create', { title: 'e2e flow: second', labels: ['flow'] }))?.task_id;
  await openBoard();
  await moveToDo(page, 'e2e flow: second');
  const given2 = await until(async () => (await holder(t2)) === d, 30000);
  check(!!t2 && !!given2, `the flow takes task 2 and gives it to D (${said(await task(ml, t2))})`);
  const done2 = await md.tool('task_complete', { task_id: t2, summary: 'done again' });
  check(!done2?.error, `D reports task 2 (${said(done2)})`);
  await openBoard();
  const card2 = page.locator('li[data-task-id]').filter({ hasText: 'e2e flow: second' });
  await card2.first().waitFor({ timeout: 30000 });
  // On a board with Review the flow takes its own report back and gives the work to D again (t-15780): the card's run line goes on, with
  // its mark of one way back; its details say why.
  const backLine = await until(async () => {
    const line = card2.first().locator('[data-flow-run]');
    const text = (await line.count()) > 0 ? flat(await line.first().innerText()) : '';
    return /\b1$/.test(text) && !/paused/i.test(text) && text;
  }, 60000);
  check(!!backLine, `task 2's card says that it went back once and goes on (${backLine || flat(await card2.first().innerText().catch(() => ''))})`);
  const again = await until(async () => (await holder(t2)) === d && (await task(ml, t2))?.status === 'claimed', 30000);
  check(!!again, `the flow gives task 2 to D again by itself (${said(await task(ml, t2))})`);
  // The card's details, read from desk (t-6381), say why: the edge's note and the check's output in its flow section. A card with no
  // Details (a machine that does not read its cards for the window) folds them under the run line instead.
  const fold = card2.first().locator('[data-flow-note]');
  const details = card2.first().getByRole('button', { name: /^Details for / });
  let paused = '';
  if (await details.count()) {
    await details.first().click();
    const section = page.getByRole('dialog').locator('[data-flow-section]');
    paused = await until(async () => {
      const text = flat(await section.first().innerText().catch(() => ''));
      return /tests failed/i.test(text) ? text : '';
    }, 30000) || flat(await section.first().innerText().catch(() => ''));
    await shoot('check-failed', page.getByRole('dialog').first());
    // The failed check sent the work back once: the section and the card's own mark say so.
    check(/Went back 1 time\b/i.test(paused), `task 2 says that it went back once (${paused.slice(0, 600)})`);
    // t-6661: the card's History lists each step its flow took (a machine's own board records them, as the hub does), in sentences,
    // never as the writer's raw words (t-15751).
    const historyText = await until(async () => {
      const text = flat(await page.getByRole('dialog').first().innerText().catch(() => ''));
      return /Check failed: tests\b/.test(text) && !/Step: tests\b/.test(text) && !/ · went back \d/.test(text) ? text : '';
    }, 15000);
    check(!!historyText, `task 2's details list the flow's steps in its History (${historyText ? 'as sentences, the failed check among them' : flat(await page.getByRole('dialog').first().innerText().catch(() => '')).slice(-300)})`);
    await page.keyboard.press('Escape');
  } else if (await fold.count()) {
    await fold.locator('summary').click();
    paused = flat(await fold.innerText());
    await shoot('check-failed');
  }
  console.log(`     task 2's flow: ${String(paused).slice(0, 300)}`);
  check(!!paused, 'task 2\'s card offers its last note');
  check(!!paused && /tests failed/i.test(paused), 'with the edge\'s note');
  // It stays there while D works on the task again: the give has taken it along by now.
  check(!!paused && /did not match/.test(paused), 'and the check\'s output');
  check((await holder(t2)) !== r, 'no review task is given for a failed check');

  // ---- Stop for this task (t-6653): task 2's run ends alone; the flow goes on and gives the next task.
  // It sits in the card's Details, in its Flow section.
  await openBoard();
  await card2.first().getByRole('button', { name: /^Details for / }).first().click();
  const dialog = page.getByRole('dialog').first();
  const stopTask = dialog.locator('[data-flow-stop="task"]');
  const stopOffered = await until(async () => (await stopTask.count()) > 0, 15000);
  check(!!stopOffered, 'task 2\'s details offer Stop for this task');
  if (stopOffered) {
    await stopTask.first().click();
    const confirmTask = page.getByRole('dialog').getByRole('button', { name: /^Stop/ }).last();
    await confirmTask.waitFor();
    await confirmTask.click();
    await sleep(1500);
    const stopAlert = await dialog.locator('[role=alert]').innerText().catch(() => '');
    check(!stopAlert, `Stop for this task is taken, with no refusal (${flat(stopAlert) || 'no alert'})`);
    await page.keyboard.press('Escape');
    const runGone = await until(async () => (await card2.first().locator('[data-flow-run]').count()) === 0, 30000);
    check(!!runGone, 'task 2\'s card no longer shows a flow run');
  }
  const t3 = (await ml.tool('task_create', { title: 'e2e flow: third', labels: ['flow'] }))?.task_id;
  await openBoard();
  await moveToDo(page, 'e2e flow: third');
  const given3 = await until(async () => (await holder(t3)) === d, 30000);
  check(!!t3 && !!given3, `the flow, still running, takes task 3 and gives it to D (${said(await task(ml, t3))})`);

  // ---- Needs you's Open flow (t-18336): the flow is on desk's own board, which the project's page does not show, so it opens that board's
  // dialog on its Flow page. The window's clock is moved on after its link came, to the last hour of the flow's four; the new card makes it look.
  await page.goto(`${origin}/#/`);
  await page.keyboard.press('Escape');
  await page.getByRole('dialog').first().waitFor({ state: 'detached' });
  await goPlace(page, 'Home');
  const ahead = () => page.evaluate(() => { const real = Date.now.bind(Date); window.agoraRealNow = Date.now; Date.now = () => real() + 3 * 3_600_000; });
  await ahead();
  await ml.tool('task_create', { title: 'e2e flow: not for the flow' });
  const ending = page.locator('[data-flow-end="soon"]:visible').first();
  const endTold = await ending.waitFor({ timeout: 90000 }).then(() => true, () => false);
  check(endTold, 'Needs you says that the flow on desk\'s own board ends soon');
  if (endTold) {
    await ending.getByRole('button', { name: 'Open flow', exact: true }).click();
    const opened = page.getByRole('dialog').locator('[data-flow-page="enabled"]');
    check(await opened.first().waitFor({ timeout: 15000 }).then(() => true, () => false), 'Open flow opens desk\'s own board on its Flow page, with the flow it is about');
    check(!!(await until(() => page.evaluate(() => !!document.activeElement?.closest('[data-flow-change]')), 5000)), 'with the focus on Change…');
    await shoot('own-board-opened');
    await page.keyboard.press('Escape');
    await page.getByRole('dialog').first().waitFor({ state: 'detached', timeout: 5000 }).catch(() => {});
    check((await page.getByRole('dialog').count()) === 0, 'Escape closes it');
  }
  // The phone: the machine's own board becomes the project's chosen one, and its picker gives the shared one back with one choice.
  const wide = page.viewportSize();
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${origin}/#/board`);
  // The new layout writes its own address again while it is drawn, and `goto` can take that for its own arrival: a reload at once then
  // reads the page before. So it waits for what a person sees.
  const picker = page.locator('[data-phone-board-project]');
  await picker.waitFor({ timeout: 30000 });
  await page.reload();
  await picker.waitFor({ timeout: 30000 });
  const [shared, own1] = await picker.locator('option').evaluateAll((o, id) => [o.find((x) => x.value === id)?.value, o.find((x) => x.value !== id && x.value.includes(id))?.value], pid);
  await picker.selectOption(shared);
  await page.goto(`${origin}/#/`);
  await ahead();
  await ml.tool('task_create', { title: 'e2e flow: not for the flow either' });
  const phoneEnding = page.locator('[data-flow-end="soon"]:visible').first();
  const phoneTold = await phoneEnding.waitFor({ timeout: 90000 }).then(() => true, () => false);
  check(phoneTold, 'the phone\'s Home says it too');
  if (phoneTold) {
    await phoneEnding.getByRole('button', { name: 'Open flow', exact: true }).click();
    check(await page.locator('[data-phone-flow] [data-flow-page="enabled"]').first().waitFor({ timeout: 15000 }).then(() => true, () => false)
      && !!own1 && (await picker.inputValue()) === own1, 'Open flow on the phone shows desk\'s own board on its Flow page');
    await shoot('own-board-opened-phone');
    await picker.selectOption(shared);
    check(!!(await until(async () => (await picker.inputValue()) === shared, 5000)), 'the shared board is back with one choice');
  }
  await page.setViewportSize(wide);
  await page.goto(`${origin}/#/`);
  await page.reload();

  // ---- Stop, from the window.
  flowPage = await openFlow();
  // Two checks ran this hour (task 1's passed, task 2's failed): the page, opened afresh, shows the board's writer's count (ADR-0176).
  const checksUse = flowPage.locator('[data-flow-use]').filter({ hasText: /Checks this hour/ });
  const checksShown = await until(async () => {
    const text = flat(await checksUse.first().innerText().catch(() => ''));
    return /\b2 of \d+/.test(text) ? text : '';
  }, 20000);
  check(!!checksShown, `the Flow page shows the checks its writer counted this hour (${checksShown || flat(await checksUse.first().innerText().catch(() => ''))})`);
  await shoot('paused', flowPage);
  await flowPage.locator('[data-flow-stop]').first().click();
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
  // A failed run shows what desk's flow did.
  if (failed) {
    try {
      for (const line of readFileSync(join(own, 'node-desk.log'), 'utf8').split('\n').filter((x) => x.includes('flow'))) console.log(`     desk: ${line}`);
    } catch { /* no log */ }
  }
  for (const c of clients) c.close();
  await stack?.close();
  rmSync(own, { recursive: true, force: true });
}
console.log(failed ? `${failed} check(s) failed` : 'e2e-flow: all checks passed');
process.exit(failed ? 1 : 0);

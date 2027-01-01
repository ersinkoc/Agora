// t-10701 end to end: the owner chooses several reports in Review and accepts them together, against a real hub and two real nodes
// with a fake agent (agora-fake-agent). No real coding agent or account is used.
// - The project has a clone on each of two machines, `desk` and `lap`, so its board is the hub's shared board; the owner turns its
//   Review on in the board's settings (ADR-0125 Amendment C).
// - Agent A on desk creates, claims and reports three tasks, which wait in Review.
// - The owner chooses all three (Choose several, then Choose all), and Accept 3 lists them for a confirm.
// - While the confirm is open, a second window of the owner returns the middle task and A reports it again: its report is newer than
//   the one chosen. Accept then takes the first and the third to Done, never the middle one (its newer report was not read), says so,
//   and leaves it chosen after Close.
// - Each check prints `ok` or `FAIL`. Exits 1 if any check failed.
// Needs the normal browser-harness prerequisites. AGORA_TEST_WEB names a built web folder (else apps/web/dist). Uses the window shell.
// AGORA_SCREENSHOTS=<dir> also saves screenshots of choosing, the confirm and the result in both themes.
import './own-git.mjs';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { checkA11y, startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { goPlace, shellShown, pressAnswer } from './e2e-frame.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const flat = (s) => (s ?? '').replace(/\s+/g, ' ').trim();

// The project, made before the stack: one repository and a clone of it for each machine (the same project id, so one shared board).
const own = mkdtempSync(join(tmpdir(), 'agt-accept-several-'));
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
  const { page, bin, home, addNode, origin } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), 'agora-fake-agent');
  writeFileSync(join(home, 'manifests/probe.toml'), `kind = "probe"\ndisplay_name = "probe"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(fake)}, "--adapter", "--relay-session"]\n`);
  const desk = await addNode({ id: 'desk', project: deskDir, hostname: 'desk' });
  await addNode({ id: 'lap', project: lapDir, hostname: 'lap' });
  const a = desk.run(['agent', 'start', 'probe', '--cwd', deskDir]).match(/agent-\d+/)?.[0];
  check(!!a, `agent A starts on desk (${a})`);
  const ma = await meshRelay(bin, desk.home, a, 'e2e-accept-several');
  clients.push(ma);
  const until = async (ok, ms = 20000) => {
    const end = Date.now() + ms;
    for (;;) {
      const v = await ok();
      if (v) return v;
      if (Date.now() > end) return false;
      await sleep(300);
    }
  };
  const task = async (taskId) => (await ma.tool('task_list', { task_id: taskId }))?.[0];
  const said = (x) => JSON.stringify(x).slice(0, 200);
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name, target, on = page) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await on.emulateMedia({ colorScheme: theme });
      await on.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await on.waitForTimeout(300);
      await (target ?? on).screenshot({ path: join(shots, `accept-several-${name}-${theme}.png`), animations: 'disabled' });
    }
    await on.emulateMedia({ colorScheme: null });
  };
  const openBoard = async (on) => {
    await on.goto(`${origin}/#/`);
    for (let i = 0; i < 3 && (await on.getByRole('dialog').count()); i++) await on.keyboard.press('Escape');
    await sleep(1000);
    if (!(await shellShown(on))) throw new Error('e2e-review-accept-several needs the window shell');
    await goPlace(on, 'Projects');
    await on.locator('aside.shell-side button').filter({ hasText: /^(All projects|Tüm projeler)/ }).first().click();
    const button = on.locator(`button[data-project-id="${pid}"]:visible`).first();
    await button.waitFor({ timeout: 30000 });
    await button.click();
    await on.locator('[data-project-tab="tasks"]').waitFor();
  };

  // ---- Review on, from the board's settings.
  await openBoard(page);
  await page.locator('[data-project-tab="settings"]').click();
  await page.locator('[data-board-review-switch]').click();
  await page.locator('[data-review-confirm="on"] [data-review-confirm-go]').click();
  check(!!await until(async () => (await page.locator('[data-board-review]').getAttribute('data-board-review').catch(() => null)) === 'on'),
    'the owner turns the shared board\'s Review on');

  // ---- Three reports from A.
  const titles = ['e2e accept several: one', 'e2e accept several: two', 'e2e accept several: three'];
  const ids = [];
  for (const title of titles) {
    const id = (await ma.tool('task_create', { title }))?.task_id;
    const claimed = id && await ma.tool('task_claim', { task_id: id });
    const reported = id && await ma.tool('task_complete', { task_id: id, summary: `report of ${title}` });
    check(!!id && !claimed?.error && !reported?.error, `A reports ${title} (${said(reported)})`);
    ids.push(id);
  }
  check(!!await until(async () => (await Promise.all(ids.map(task))).every((x) => x?.status === 'review')), 'the three tasks wait in Review');

  // ---- t-11729: Select all in the Review column's head selects the three, then Accept 3.
  await page.locator('[data-project-tab="tasks"]').click();
  const review = page.locator('[data-column="review"]');
  const all = review.locator('h3 [data-review-batch="all"]');
  await all.waitFor({ timeout: 30000 });
  await until(async () => (await review.locator('li[data-task-id]').count()) === 3);
  check((await review.locator('[data-review-choose]').count()) === 3, 'each report in Review has its box');
  // The select-all action used to squeeze the column's name down to a single letter.
  const readable = await all.evaluate(input => {
    const head = input.closest('h3');
    const title = head.querySelector('span[title]');
    const box = head.getBoundingClientRect();
    const label = input.closest('label').getBoundingClientRect();
    return title.scrollWidth <= title.clientWidth + 1 && title.clientWidth > 0
      && label.width > 0 && label.left >= box.left - 1 && label.right <= box.right + 1;
  });
  check(readable, 'the Review title and Select all fit beside the other columns');
  await all.click();
  const bar = page.locator('[data-review-batch-bar]');
  check(/3 selected/.test(flat(await bar.innerText())) && await all.isChecked(), `Select all selects the three reports (${flat(await bar.innerText())})`);
  await shoot('chosen', page.locator('[data-board-frame]'));
  await checkA11y(page, { include: '[data-board-frame]', label: "a project's tasks with three reports chosen", themes: ['dark', 'light'] });
  await page.locator('[data-review-batch="accept"]').click();
  const confirm = page.locator('[data-review-batch-dialog="confirm"]');
  await confirm.waitFor();
  check((await confirm.locator('[data-review-batch-row]').count()) === 3 && /Accept 3 tasks\?/.test(await confirm.innerText()),
    'Accept 3 lists the three reports and asks first');
  // ADR-0195: tasks that build on them could start already; accepting these lets those be accepted after them.
  check(/Tasks that build on them can be accepted after them/.test(await confirm.innerText()), 'the confirm says that tasks building on them can be accepted after them');
  await shoot('confirm', confirm);
  await checkA11y(page, { include: '[data-review-batch-dialog="confirm"]', label: 'Accept several: the confirm', themes: ['dark', 'light'] });

  // ---- Meanwhile, from a second window: the owner returns the middle task, and A reports it again (a newer report).
  const other = await page.context().newPage();
  await openBoard(other);
  const middle = other.locator('li[data-task-id]').filter({ hasText: titles[1] }).first();
  await middle.waitFor({ timeout: 30000 });
  await middle.getByRole('button', { name: 'Read report', exact: true }).click();
  await pressAnswer(middle.getByRole('button', { name: 'Return to Backlog', exact: true }));
  check(!!await until(async () => (await task(ids[1]))?.status === 'open'), 'a second window returns the middle task');
  await other.close();
  const again = await ma.tool('task_claim', { task_id: ids[1] });
  const rereported = await ma.tool('task_complete', { task_id: ids[1], summary: 'a newer report' });
  check(!again?.error && !rereported?.error && !!await until(async () => (await task(ids[1]))?.status === 'review'),
    `A reports the middle task again (${said(rereported)})`);
  await sleep(1500); // the window's board takes the newer report

  // ---- Accept: the first and the third are accepted, the middle one is not, and stays chosen.
  await pressAnswer(confirm.locator('[data-review-batch="go"]'));
  const result = page.locator('[data-review-batch-dialog="result"]');
  await result.waitFor({ timeout: 30000 });
  const text = flat(await result.innerText());
  check(/2 of 3 accepted/.test(text), `the result says 2 of 3 accepted (${text})`);
  check(/A newer report came in after you selected it/.test(text) && (await result.locator(`[data-review-batch-row="${ids[1]}"]`).count()) === 1,
    'the middle task is named with its reason');
  await shoot('result', result);
  await checkA11y(page, { include: '[data-review-batch-dialog="result"]', label: 'Accept several: the result', themes: ['dark', 'light'] });
  check(await result.locator('[data-review-batch="close"]').evaluate((e) => e === document.activeElement), 'the result has its focus on Close');
  const states = await until(async () => {
    const all = await Promise.all(ids.map(task));
    return all[0]?.status === 'done' && all[2]?.status === 'done' ? all : false;
  });
  check(!!states, `the first and the third are Done (${said(states)})`);
  check((await task(ids[1]))?.status === 'review', 'the middle task, whose newer report was not read, still waits in Review');
  await result.locator('[data-review-batch="close"]').click();
  await result.waitFor({ state: 'detached' });
  // The dialog gives the focus back a moment after it is gone (its close runs after the unmount).
  await page.waitForFunction(() => document.activeElement?.getAttribute('data-review-batch') === 'all', null, { timeout: 3000 }).catch(() => {});
  check(await page.evaluate(() => document.activeElement?.getAttribute('data-review-batch') === 'all'), 'after Close the focus is back on the column\'s Select all');
  const left = review.locator('li[data-task-id]').filter({ hasText: titles[1] }).first();
  check(await left.getAttribute('data-review-chosen') === 'true', 'after Close the middle task stays selected');
  check(/1 selected/.test(flat(await bar.innerText())), `the bar says 1 selected (${flat(await bar.innerText())})`);

  // ---- t-11729: the kept selection holds the report seen before, so a decision would skip it: Clear, select it again at the report it
  // shows now, and Return 1 sends it back to Backlog through the same confirm.
  await bar.locator('[data-review-batch="clear"]').click();
  check((await bar.count()) === 0, 'Clear leaves nothing selected and the bar goes');
  await left.locator('[data-review-choose]').click();
  check(/1 selected/.test(flat(await bar.innerText())), `its box selects the middle task again (${flat(await bar.innerText())})`);
  await bar.locator('[data-review-batch="return"]').click();
  const back = page.locator('[data-review-batch-dialog="confirm"]');
  await back.waitFor();
  check(/Return 1 task for changes\?/.test(await back.innerText()), 'Return 1 asks first');
  await checkA11y(page, { include: '[data-review-batch-dialog="confirm"]', label: 'Return several: the confirm', themes: ['dark', 'light'] });
  await pressAnswer(back.locator('[data-review-batch="go"]'));
  const returned = page.locator('[data-review-batch-dialog="result"]');
  await returned.waitFor({ timeout: 30000 });
  check(/All of them were returned for changes/.test(flat(await returned.innerText())), `the result says what happened (${flat(await returned.innerText())})`);
  check(!!await until(async () => (await task(ids[1]))?.status === 'open'), 'the middle task is open again, in Backlog');
  await returned.locator('[data-review-batch="close"]').click();
  await returned.waitFor({ state: 'detached' });
  check((await bar.count()) === 0, 'with nothing left selected the bar is gone');

  // ---- t-18637: another report comes in and moves an open report's buttons: a press right after answers nothing and says so.
  const report = async (title) => {
    const id = (await ma.tool('task_create', { title }))?.task_id;
    await ma.tool('task_claim', { task_id: id });
    await ma.tool('task_complete', { task_id: id, summary: `report of ${title}` });
    return id;
  };
  // The newest first, so that a new report comes in above the open one and moves it.
  await page.getByText('Newest', { exact: true }).locator('visible=true').last().click();
  const kept = await report('e2e place: read');
  const card = review.locator('li[data-task-id]').filter({ hasText: 'e2e place: read' });
  await card.getByRole('button', { name: 'Read report', exact: true }).click();
  const accept = card.getByRole('button', { name: 'Accept', exact: true });
  await accept.waitFor();
  await sleep(1000);
  const where = await accept.evaluate((el) => {
    const from = el.getBoundingClientRect().top;
    const spot = () => { const r = el.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2, by: r.top - from }; };
    window.placeMoved = new Promise((done) => { const look = () => (Math.abs(spot().by) > 8 ? done(spot()) : requestAnimationFrame(look)); look(); });
    return spot();
  });
  await page.mouse.move(where.x, where.y);
  const [, at] = await Promise.all([report('e2e place: arrives'), page.evaluate(() => Promise.race([window.placeMoved, new Promise((done) => setTimeout(() => done(null), 15000))]))]);
  check(!!at, `a new report moves the open one (${at && Math.round(at.by)} px)`);
  if (at) {
    await page.mouse.click(at.x, at.y);
    check(await page.locator('[data-answer-moved]').innerText().catch(() => '') === 'Look again, then press.', 'a press right after the move says that the buttons moved');
    await sleep(900);
    check((await task(kept))?.status === 'review', 'and it accepted nothing');
    await pressAnswer(accept);
    check(!!await until(async () => (await task(kept))?.status === 'done'), 'once the list stands still the same press accepts the report');
  }
  const errors = stack.errors ?? [];
  check(errors.length === 0, `no page errors (${errors.slice(0, 3).join(' | ')})`);
} catch (e) {
  console.log(`FAIL ${e.stack ?? e}`);
  failed++;
} finally {
  for (const c of clients) c.close();
  await stack?.close();
  rmSync(own, { recursive: true, force: true });
}
console.log(failed ? `${failed} check(s) failed` : 'e2e-review-accept-several: all checks passed');
process.exit(failed ? 1 : 0);

// A whole flow on the shared board, seen by its owner in a browser (t-18354): waits, pauses and the person's decisions, against a real hub and
// two real nodes with fake agents (agora-fake-agent). No real coding agent or account is used.
// - Tasks at once 2; one Developer (D on lap) and one Reviewer (R on desk). The check is a script that stands until the test names its
//   outcome in the checkout's `gate` file: pass, fail, or hang (it then runs past its 60 s, which pauses the task).
// - Three tasks. `waits`: its check fails while D has the next one, so it waits at the give; after ten minutes Needs you tells it; Later; D takes it,
//   the check fails, it waits again and is told again. `returned`: the owner returns it with a reason while its review is open. `paused`:
//   it and `returned` stand still, Needs you tells it; Later; Stop for this task, To do; taken and paused again, it is told again.
// - The owner accepts `waits`. The window is loaded again and its link is cut once: nothing is told twice and nothing is lost.
// - At each moment Home, the board and the Flow page say the same.
// - Ten minutes pass by the page's own clock, moved after the link came (`hubNow` keeps the difference it saw then). The hub's clock is real.
// - Each check prints `ok` or `FAIL`. Exits 1 if any check failed. Not on Windows (the check is a shell script).
// Needs the normal browser-harness prerequisites. AGORA_TEST_BINARY names the program, AGORA_TEST_WEB a built web folder (else
// apps/web/dist). AGORA_SCREENSHOTS=<dir> saves the notices in both themes.
// What is easily expected wrongly here:
// - A flow lasts 4 hours by default, not 24: a clock moved on too far shows nothing, and says nothing about why.
// - The flow's review card has the same title as the work: a card is found by its number.
// - After Accept the card is not drawn in the open columns.
// - A paused task that was stopped stays in Review: the person returns it before it can go to To do.
// - Only when both tasks in hand stand still is there a notice of a pause.
// - The page's clock keeps what it was moved on: a wait that begins later is told at once. After a reload or a cut link it has to be moved again.
// - The owner's reason is in the agent's prompt, not in its task_list or inbox.
import './own-git.mjs';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { goPlace, moveToDo, pressAnswer, shellShown } from './e2e-frame.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const flat = (s) => (s ?? '').replace(/\s+/g, ' ').trim();
const mesh = (home, agent) => meshRelay(stack.bin, home, agent, 'e2e-flow-whole');

if (process.platform === 'win32') { console.log('UNSUPPORTED e2e-flow-whole: its check is a shell script (exit 77).'); process.exit(77); }

const FLOW = readFileSync(join(import.meta.dirname, '../manifests/flows/lead-dev-review.toml'), 'utf8')
  .replace('slots = ["developer", "reviewer"]', 'slots = ["developer", "reviewer"]\nat_once = 2')
  .replace('argv = ["cargo", "test"]', 'argv = ["sh", "gate.sh"]').replace('timeout_s = 600', 'timeout_s = 60');
const GATE = 'while [ ! -e gate ]; do sleep 0.2; done\nsaid=$(cat gate); rm gate\n[ "$said" = hang ] && sleep 300\n[ "$said" = pass ]\n';

const own = mkdtempSync(join(tmpdir(), 'agt-flow-whole-'));
const origin0 = join(own, 'origin');
const uuid = randomUUID();
const pid = `id:${uuid}`;
mkdirSync(origin0);
const genv = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
const gitIn = (dir, ...a) => execFileSync('git', ['-C', dir, ...a], { env: genv, stdio: ['ignore', 'pipe', 'pipe'] }).toString();
writeFileSync(join(origin0, '.agent-project.json'), JSON.stringify({ project_id: uuid }) + '\n');
writeFileSync(join(origin0, 'gate.sh'), GATE);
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
  const { page, bin, env, home: homeDir, hubDir, addNode, origin } = stack;
  page.setDefaultTimeout(15000);
  // The window's own sockets, so that its link can be cut.
  await page.addInitScript(() => { const Real = window.WebSocket; window.agoraSockets = []; window.WebSocket = class extends Real { constructor(...a) { super(...a); window.agoraSockets.push(this); } }; });
  const fake = join(dirname(bin), 'agora-fake-agent');
  writeFileSync(join(homeDir, 'manifests/probe.toml'), `kind = "probe"\ndisplay_name = "probe"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(fake)}, "--adapter", "--relay-session"]\n`);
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
      await (target ?? page).screenshot({ path: join(shots, `flow-whole-e2e-${name}-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: null });
  };
  const boardButton = page.locator(`button[data-project-id="${pid}"]:visible`);
  const openBoard = async () => {
    // Only where the address differs: WebKit loads the page anew when it is sent to the address it is at, and the clock set ahead is lost.
    if (page.url() !== `${origin}/#/`) await page.goto(`${origin}/#/`);
    for (let i = 0; i < 3 && (await page.getByRole('dialog').count()); i++) await page.keyboard.press('Escape');
    await sleep(1000);
    if (!(await shellShown(page))) throw new Error('e2e-flow-whole needs the window shell');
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

  const TITLES = ['e2e whole: waits', 'e2e whole: returned', 'e2e whole: paused'];
  const gate = (word) => { writeFileSync(join(lapDir, 'gate.new'), word); renameSync(join(lapDir, 'gate.new'), join(lapDir, 'gate')); };
  // Ten minutes and more pass for the window; a new card on the board makes it look at once.
  let noted = 0;
  const nudge = () => ml.tool('task_create', { title: `e2e whole: note ${++noted}` });
  const tenMinutes = async () => {
    await page.evaluate(() => { window.agoraReal ??= Date.now.bind(Date); window.agoraAhead = (window.agoraAhead ?? 0) + 11 * 60_000; Date.now = () => window.agoraReal() + window.agoraAhead; });
    await nudge();
  };
  const home = async () => {
    for (let i = 0; i < 3 && (await page.getByRole('dialog').count()); i++) await page.keyboard.press('Escape');
    if (!page.url().endsWith('#/')) await page.goto(`${origin}/#/`);
    await goPlace(page, 'Home');
  };
  const notices = page.locator('[data-flow-end]:visible');
  const toldNow = () => notices.evaluateAll((l) => l.map((x) => `${x.dataset.flowEnd}: ${x.textContent}`.replace(/\s+/g, ' ')));
  const told = async (kind, title, ms = 20000) => { await home(); return until(async () => (await toldNow()).some((x) => x.startsWith(kind) && x.includes(title)), ms); };
  // Nothing is told: read again after the window had time to look.
  const quiet = async () => { await home(); await nudge(); await sleep(3000); return (await toldNow()).length === 0; };
  const later = async () => { await notices.first().getByRole('button', { name: 'Later', exact: true }).click(); };
  // What the board and the Flow page say of each task, and Home of its notices.
  let ids = [];
  const boardSays = async (title) => {
    // By its number: the flow's review card has the same title.
    const card = page.locator(`li[data-task-id$="/${ids[TITLES.indexOf(title)]}"], li[data-task-id="${ids[TITLES.indexOf(title)]}"]`).first();
    if (!(await card.count())) return 'not shown';
    const column = await card.evaluate((x) => x.closest('[data-column]')?.dataset.column ?? '');
    const run = card.locator('[data-flow-run]');
    return `${column}${(await run.count()) ? ` · ${flat(await run.first().innerText())}` : ''}`;
  };
  const say = async (moment, want, tells) => {
    // Both pages are read until they say what is meant to be so, 80 s at most: a check that never ends takes 60.
    let board = [], hand = [], used = '';
    const agree = await until(async () => {
      await openBoard();
      board = []; for (const x of TITLES) board.push(await boardSays(x));
      await page.locator('[data-project-tab="flow"]').click();
      await page.locator('[data-flow-page]').first().waitFor();
      used = flat(await page.locator('[data-flow-hand]').first().innerText().catch(() => ''));
      const rows = await page.locator('.flow-task').evaluateAll((l) => l.map((x) => x.textContent?.replace(/\s+/g, ' ') ?? ''));
      hand = TITLES.map((x) => rows.find((r) => r.includes(x)) ?? 'not in hand');
      return want.every((w, i) => !w || (w.board.test(board[i]) && w.flow.test(hand[i])));
    }, 80000);
    await home();
    const homeSays = await toldNow();
    check(!!agree, `${moment}: the board and the Flow page say so`);
    check(homeSays.length === tells, `${moment}: Home tells ${tells ? 'it' : 'nothing'}`);
    TITLES.forEach((x, i) => console.log(`       ${x.slice(11)}: board ${board[i]} | flow ${hand[i].slice(0, 170)}`));
    console.log(`       Flow page: ${used}\n       Home: ${homeSays.join(' || ') || 'nothing'}`);
  };
  const out = { board: /^(done|todo|backlog|review|not shown)$/, flow: /^not in hand$/ };
  const at = (board, flow) => ({ board, flow });
  const waits = at(/Waiting for Developer/, /Waiting for Developer/), working = at(/^doing · With Developer/, /With Developer/), still = at(/Paused/, /Paused/);

  // ---- The flow, two tasks at once, set up and signed in the window, with the board's Review turned on first.
  let flowPage = await openFlow();
  await flowPage.locator('[data-flow-setup-open]').click();
  await setup.waitFor();
  await setup.locator('[data-flow-review-on]').click();
  await page.locator('[data-review-confirm="on"] [data-review-confirm-go]').click();
  await until(async () => !(await setup.locator('[data-flow-review-on]').count()), 15000);
  await writeText(FLOW);
  await setup.locator('[data-flow-limit="tasks"]').selectOption('5');
  await until(async () => !(await setup.locator('[data-flow-start]').isDisabled()), 15000);
  check(!(await setup.locator('[data-flow-start]').isDisabled()), `Start flow is offered (${flat(await setup.locator('[data-flow-setup-reason]').innerText().catch(() => '')) || 'no reason shown'})`);
  await sign();
  check(!!(await until(async () => (await page.locator('[data-flow-page]').first().getAttribute('data-flow-page').catch(() => null)) === 'enabled', 30000)), 'the flow runs');

  // ---- 1. `waits` is reported, D takes `returned`, and the check fails: `waits` stands at the give, with nobody free.
  const [t1, t2, t3] = [await card(TITLES[0], 'flow'), await card(TITLES[1], 'flow'), await card(TITLES[2], 'flow')];
  ids = [t1, t2, t3];
  const hasD = (x, ms = 60000) => until(async () => isD(await holder(x)), ms);
  const report = async (m, x, summary) => { const r = await m.tool('task_complete', { task_id: x, summary }); if (r?.error || r?.rpcError) check(false, `the report of ${x} is taken (${said(r)})`); };
  const reviewOf = (title, ms = 60000) => until(async () => {
    const all = await ml.tool('task_list'); return Array.isArray(all) && all.find((x) => ![t1, t2, t3].includes(x.task_id) && x.title === title && isR(x.owner ?? '') && x.status === 'claimed');
  }, ms);
  await openBoard();
  await moveToDo(page, TITLES[0]);
  check(!!(await hasD(t1)), 'D is given `waits`');
  await moveToDo(page, TITLES[1]);
  await report(md, t1, 'waits: first try');
  check(!!(await hasD(t2)), 'while its check runs, D is given `returned`: two tasks in hand');
  gate('fail');
  await say('one task waits for an agent, the other is worked on', [waits, working, out], 0);
  check(await quiet(), 'before ten minutes nothing is told');
  await tenMinutes();
  check(!!(await told('give', TITLES[0])), 'after ten minutes Needs you tells that `waits` has no agent');
  await shoot('waits', page);
  await later();
  check(await quiet(), 'Later puts it off');
  await page.reload();
  check(await quiet(), 'and it stays put off when the window is loaded again');
  await tenMinutes();
  check(await quiet(), 'also ten minutes later');

  // ---- 3. `returned` is reported and its review is open: D takes `waits`; the owner returns `returned` with a reason.
  await report(md, t2, 'returned: first try');
  gate('pass');
  check(!!(await reviewOf(TITLES[1])), 'the check of `returned` passes, and R is given its review');
  check(!!(await hasD(t1)), 'D is free, and is given `waits`');
  await openBoard();
  const reported = (title) => page.locator('li[data-task-id]').filter({ hasText: title }).filter({ has: page.getByRole('button', { name: /^(Read report|Accept)$/ }) }).first();
  const decide = async (title, word, note) => {
    await openBoard();
    const c = reported(title);
    await c.waitFor({ timeout: 30000 });
    const read = c.getByRole('button', { name: 'Read report', exact: true });
    if (await read.count()) await read.click();
    if (note) await c.locator('[data-review-note] textarea').fill(note);
    const button = c.getByRole('button', { name: word, exact: true });
    await button.waitFor();
    await until(async () => (await button.getAttribute('aria-disabled')) !== 'true' && !(await button.isDisabled()), 15000);
    await pressAnswer(button);
  };
  await decide(TITLES[1], 'Return to Backlog', 'Say the number of rows too.');
  // The window's clock is already past ten minutes: Home tells this new wait at once.
  await say('`returned` was sent back by the owner', [working, waits, out], 1);
  const toldReturned = await told('give', TITLES[1]);
  check(!!toldReturned, 'Needs you tells that it has no agent');
  if (toldReturned) await later();
  check(await quiet(), 'Later puts it off');

  // ---- 1 again: `waits` is reported; D takes `returned`, whose prompt holds the owner's reason; the check of `waits` fails again.
  await report(md, t1, 'waits: second try');
  check(!!(await hasD(t2)), 'D is given `returned` again');
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`lap/${d}`)}`);
  check(!!(await until(async () => (await page.locator('body').innerText()).includes('Say the number of rows too.'), 20000)), 'and D\'s conversation holds the owner\'s reason');
  await shoot('reason', page);
  gate('fail');
  // The wait began now, and the window's clock is already past ten minutes: Home tells it at once.
  await say('`waits` waits for the second time', [waits, working, out], 1);
  await tenMinutes();
  check(!!(await told('give', TITLES[0])), 'the second wait of `waits` is told, though the first was put off');
  check((await toldNow()).length === 1, `and only once (${(await toldNow()).join(' || ')})`);

  // ---- 4. The link is cut once, with that notice standing.
  const cut = await page.evaluate(() => { const open = (window.agoraSockets ?? []).filter((s) => s.readyState === 1); open.forEach((s) => s.close()); return open.length; });
  check(cut > 0, `the window's link is cut (${cut} socket(s))`);
  check(!!(await until(() => page.evaluate((n) => window.agoraSockets.length > n && window.agoraSockets.at(-1).readyState === 1, 1), 30000)), 'and comes again by itself');
  await tenMinutes();
  check(!!(await told('give', TITLES[0])) && (await toldNow()).length === 1, `the notice stands, once (${(await toldNow()).join(' || ')})`);
  await later();
  check(await quiet(), 'Later puts the second one off too');

  // ---- `returned` stands still at a check that never ends; `waits` goes its way to the owner's Accept.
  await report(md, t2, 'returned: second try');
  check(!!(await hasD(t1)), 'D is given `waits` for the third time');
  gate('hang');
  await say('`returned` stands still at its check', [working, still, out], 0);
  check(await quiet(), 'one paused task of two is no notice: the flow goes on');
  await report(md, t1, 'waits: third try');
  gate('pass');
  const r1 = await reviewOf(TITLES[0]);
  check(!!r1, 'the check of `waits` passes, and R is given its review');
  await mr.tool('task_complete', { task_id: r1.task_id, summary: 'looks right' });
  await say('`waits` waits for the owner', [at(/^review · Waiting for your review/, /Waiting for your review/), still, out], 0);
  await decide(TITLES[0], 'Accept');
  check(!!(await until(async () => (await task(t1))?.status === 'done', 30000)), 'the owner accepts `waits`');
  await say('`waits` is accepted', [out, still, out], 0);

  // ---- 2. `paused` stands still as well: the flow can take no more.
  await openBoard();
  await moveToDo(page, TITLES[2]);
  check(!!(await hasD(t3)), 'D is given `paused`');
  await report(md, t3, 'paused: first try');
  gate('hang');
  check(!!(await told('paused', TITLES[2], 120000)), 'both tasks stand still: Needs you tells it');
  await shoot('paused', page);
  await say('both stand still', [out, still, still], 1);
  await later();
  check(await quiet(), 'Later puts it off');
  await page.reload();
  check(await quiet(), 'also when the window is loaded again');
  await openFlow();
  const row3 = page.locator('.flow-task').filter({ hasText: TITLES[2] });
  await row3.locator('[data-flow-stop="task"]').click();
  await page.getByRole('dialog').getByRole('button', { name: /^Stop/ }).last().click();
  check(!!(await until(async () => (await row3.count()) === 0, 30000)), 'Stop for this task takes `paused` out of the flow');
  await say('`paused` was stopped', [out, still, out], 0);
  await decide(TITLES[2], 'Return to Backlog', 'Once more.');
  await openBoard();
  await moveToDo(page, TITLES[2]);
  check(!!(await hasD(t3)), 'back in To do, the flow takes it as a new one');
  check(await quiet(), 'while it is worked on nothing is told');
  await report(md, t3, 'paused: second try');
  gate('hang');
  check(!!(await told('paused', TITLES[2], 120000)), 'the second pause is told, though the first was put off');
  check((await toldNow()).length === 1, `and only once (${(await toldNow()).join(' || ')})`);
  await say('both stand still again', [out, still, still], 1);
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
console.log(failed ? `${failed} check(s) failed` : 'e2e-flow-whole: all checks passed');
process.exit(failed ? 1 : 0);

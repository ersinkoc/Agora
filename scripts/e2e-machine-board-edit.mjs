// ADR-0163 end to end (t-6186): the owner moves and adds cards on a machine's own board from the window, against a real hub and a real
// node with a fake agent (agora-fake-agent). No real coding agent or account is used.
// - The project lives on machine `desk`, on its own board (`board.local_review`). An agent there adds two cards; the second depends on
//   the first.
// - The window shows desk's board with To do (desk offers `board.stage.v1`, and the hub publishes it). The owner moves the first card to
//   To do from its menu with the mouse, adds a third card inside To do,
//   and moves it above the first from its menu by keys (its place). Escape closes only the menu (t-6385: the menu works in the dialog). The second card shows as Blocked,
//   as desk reads it (it waits on the first).
// - The agent claims the first card and reports it: it waits for the owner's review. ADR-0195: a card in Review lets the one that
//   depends on it start, so the second leaves Blocked (it says it waits for a review) and task_claim takes it. Reported too, its
//   Accept waits: "Accept t-N first".
// - t-6432: desk takes a person's finish (`board.finish.v1`), so the owner sends a card the agent holds to Review and marks an open card
//   done, each from the card's Move to and asked in its details, at the claim read from desk; the agent's report on the card it no
//   longer holds is refused. ADR-0163 Amendment B: each finish is signed by the window's device, which desk trusts (as `addNode` sets
//   up), and desk takes none unsigned.
// - desk restarts: the board keeps what the owner did (To do, the order, the third card), and nothing is set aside as unreadable.
// - The card's menu has no Archive there (a machine's board keeps none).
// - Each check prints `ok` or `FAIL`. Exits 1 if any check failed.
// Needs the normal browser-harness prerequisites. AGORA_TEST_WEB names a built web folder (else apps/web/dist). Uses the window shell.
// AGORA_SCREENSHOTS=<dir> also saves screenshots of the board in both themes.
import './own-git.mjs';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { meshRelay } from './mesh-relay.mjs';
import { goPlace, shellShown } from './e2e-frame.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ADR-0158: only an agent's own processes speak on its mesh socket; the fake adapter's `--relay-session` carries the test's
// connections from inside its tree (as e2e-flow.mjs).
const mesh = (home, agent) => meshRelay(stack.bin, home, agent, 'e2e-machine-board-edit');

// The project, made before the stack so its id (and the policy that puts it on its machine's board) is known when the node starts.
const own = mkdtempSync(join(tmpdir(), 'agt-mbe-'));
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
  const { page, bin, home, addNode, origin } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), 'agora-fake-agent');
  writeFileSync(join(home, 'manifests/probe.toml'), `kind = "probe"\ndisplay_name = "probe"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(fake)}, "--adapter", "--relay-session"]\n`);
  const desk = await addNode({ id: 'desk', project: rev, policy: `board.local_review = ${pid}\n` });
  const a = desk.run(['agent', 'start', 'probe', '--cwd', rev]).match(/agent-\d+/)?.[0];
  const ma = await mesh(desk.home, a);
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

  // ---- The agent's two cards: the second waits on the first.
  const first = (await ma.tool('task_create', { title: 'Write the parser' }))?.task_id;
  const second = (await ma.tool('task_create', { title: 'Ship the parser', detail: 'Tag the release once the parser is in.', depends_on: [first] }))?.task_id;
  check(!!first && !!second, `the agent adds two cards on desk's own board (${first}, ${second})`);

  // ---- The window: desk's own board, as its own card in All projects (the side lists the hub's copy).
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(shots, `machine-board-edit-${name}-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: null });
  };
  const boardButton = page.locator(`button[data-project-id="${pid}"]:visible`).filter({ hasNotText: /machine/ });
  const openBoard = async () => {
    await page.goto(`${origin}/#/`);
    for (let i = 0; i < 3 && (await page.getByRole('dialog').count()); i++) await page.keyboard.press('Escape');
    await sleep(1000);
    if (!(await shellShown(page))) throw new Error('e2e-machine-board-edit needs the window shell');
    await goPlace(page, 'Projects');
    const all = page.locator('aside.shell-side button').filter({ hasText: /^(All projects|Tüm projeler)/ });
    await all.first().click();
    await boardButton.first().waitFor({ timeout: 30000 });
    await boardButton.first().click();
    await page.locator('[data-project-tab="tasks"]').waitFor();
  };
  const card = (taskId) => page.locator(`[data-task-id="${JSON.stringify([pid, 'desk', taskId]).replace(/"/g, '\\"')}"]`);
  const columnOf = async (taskId) => card(taskId).evaluate((el) => el.closest('[data-column]')?.getAttribute('data-column') ?? '').catch(() => '');
  const todoOrder = async () => page.locator('[data-column="todo"] [data-task-id]').evaluateAll((l) => l.map((x) => JSON.parse(x.dataset.taskId)[2]));
  // Cards move from their menu (t-6385: it works inside the board's dialog, with the mouse and from the keyboard).
  const rows = () => page.locator('[role=menu] [role^=menuitem]');
  const menuLabels = async (taskId) => {
    await card(taskId).locator('[data-task-select]').press('Shift+F10');
    await page.locator('[role=menu]').first().waitFor();
    const labels = await rows().allTextContents();
    await page.keyboard.press('Escape');
    return labels;
  };
  // From the keyboard: Shift+F10 on the card, then Down to the row and Enter.
  const pickByKeys = async (taskId, label) => {
    await card(taskId).locator('[data-task-select]').press('Shift+F10');
    await page.locator('[role=menu]').first().waitFor();
    const labels = (await rows().allTextContents()).map((l) => l.trim());
    const at = labels.findIndex((l) => l.startsWith(label));
    if (at < 0) throw new Error(`no ${label} in ${labels.join(' | ')}`);
    for (let i = 0; i < at; i++) await page.keyboard.press('ArrowDown');
    await page.keyboard.press('Enter');
  };

  await openBoard();
  check(await until(async () => (await page.locator('[data-column="todo"]').count()) > 0, 30000), 'desk\'s board shows To do (desk takes the owner\'s edits)');
  await card(first).waitFor({ timeout: 30000 });
  // Blocked starts as a strip with its count (t-16326): opened, it shows its card.
  await page.locator('[data-column="blocked"] [data-lane-unfold]').click();
  await card(second).waitFor();
  check(await columnOf(second) === 'blocked', `the second card shows as Blocked: it waits on the first (${await columnOf(second)})`);
  const labels = await menuLabels(first);
  await page.locator('[role=menu]').waitFor({ state: 'detached' });
  const focused = await page.evaluate(() => document.activeElement?.getAttribute('data-task-select') ?? '');
  check(await card(first).isVisible() && focused.includes(first), 'Escape closes only the card\'s menu: the board\'s dialog stays, and the card has the focus again');
  check(!labels.some((l) => /Archive/.test(l)), `the card menu has no Archive there (${labels.join(' | ')})`);

  // ---- To do, from the card's menu with the mouse.
  await card(first).click({ button: 'right' });
  await rows().filter({ hasText: 'Move to' }).first().click();
  await shoot('menu');
  await rows().filter({ hasText: 'To do' }).first().click();
  check(await until(async () => (await columnOf(first)) === 'todo'), 'the owner moves the first card to To do from its menu, with the mouse');

  // ---- A third card, added inside To do.
  await page.locator('[data-column="todo"] [data-board-add-todo]').first().click();
  const form = page.locator('[data-board-task-dialog] form');
  await form.locator('input').first().fill('Review the grammar');
  await form.locator('button[type="submit"]').click();
  const third = await until(async () => (await todoOrder()).find((id) => id !== first));
  check(!!third, `the owner adds a card inside To do (${third})`);

  // ---- Its place: above the first.
  const before = await todoOrder();
  await pickByKeys(third, 'Move up');
  const moved = await until(async () => { const o = await todoOrder(); return o[0] === third && o.includes(first) ? o : false; });
  check(!!moved, `the owner moves it above the first from its menu, by keys (${before.join(' ')} → ${(await todoOrder()).join(' ')})`);
  await shoot('todo');

  // ---- t-6381 (#1279): a card there opens its details, read from desk: its description and what it waits on, and nothing to edit.
  const details = page.getByRole('button', { name: 'Details for Ship the parser' });
  await details.first().click();
  const dialog = page.locator('[data-board-task-dialog]');
  const shown = await until(async () => {
    const text = await dialog.textContent().catch(() => '');
    return text.includes('Tag the release once the parser is in.') && text.includes('Write the parser') ? text : false;
  });
  check(!!shown, `the owner opens the second card's details: its description and the card it waits on, read from desk (${(await dialog.textContent().catch(() => '')).slice(0, 160)})`);
  const actions = await dialog.locator('button').evaluateAll((l) => l.map((b) => (b.getAttribute('aria-label') ?? b.textContent ?? '').trim()));
  check(!actions.some((a) => /^(Edit task|Archive|Take back|Move up|Move down|Mark done|Send to review)$/.test(a)), `the details offer nothing to change there (${actions.join(' | ')})`);
  check(!/not found|couldn.t|could not/i.test(await dialog.textContent()), 'the details say no task.not_found');
  await shoot('details');
  await page.keyboard.press('Escape');
  check(await until(async () => (await dialog.count()) === 0), 'Escape closes the details');

  // ---- The agent takes the first card and reports it: it waits for review.
  const claimed = await ma.tool('task_claim', { task_id: first });
  const reported = await ma.tool('task_complete', { task_id: first, summary: 'parser written' });
  check(!claimed?.error && !reported?.error, `the agent claims and reports the first card (${JSON.stringify(reported).slice(0, 120)})`);
  check(await until(async () => (await columnOf(first)) === 'review'), 'the first card waits for the owner\'s review');
  // ADR-0195: a dependency in Review lets its dependent start (only Accept waits for it to be done).
  check(await until(async () => (await columnOf(second)) !== 'blocked' && (await card(second).locator('[data-waits-on-review]').count()) > 0),
    `the second card leaves Blocked once the first waits for review, and says it waits for a review (${await columnOf(second)})`);
  const taken = await ma.tool('task_claim', { task_id: second });
  const handedIn = await ma.tool('task_complete', { task_id: second, summary: 'tests written' });
  check(!taken?.error && !handedIn?.error, `task_claim takes the second card, and the agent reports it (${JSON.stringify(taken).slice(0, 120)})`);
  const acceptFirst = async () => (await card(second).locator('[data-review-waits]').textContent().catch(() => '')) ?? '';
  check(await until(async () => (await columnOf(second)) === 'review' && /^Accept .+ first$/.test((await acceptFirst()).trim())),
    `the second card's report waits in Review, and its Accept waits for the first (${await columnOf(second)}: ${await acceptFirst()})`);

  // ---- t-6432: a person's finish on desk's board, from the card's Move to, asked in its details.
  const finishFromMenu = async (taskId, column, button) => {
    await card(taskId).click({ button: 'right' });
    await rows().filter({ hasText: 'Move to' }).first().click();
    await rows().filter({ hasText: new RegExp(`^${column}`) }).first().click();
    const ask = page.locator('[data-board-task-dialog]');
    await ask.getByRole('button', { name: button, exact: true }).waitFor({ timeout: 15000 });
    const text = await ask.textContent();
    await ask.getByRole('button', { name: button, exact: true }).click();
    await ask.waitFor({ state: 'detached', timeout: 15000 }).catch(() => {});
    return text;
  };
  const fourth = (await ma.tool('task_create', { title: 'Bump the version' }))?.task_id;
  const held = await ma.tool('task_claim', { task_id: fourth });
  check(!!fourth && !held?.error && await until(async () => (await columnOf(fourth)) === 'doing'), `the agent holds a fourth card (${fourth})`);
  const askedReview = await finishFromMenu(fourth, 'Review', 'Send to review');
  check(/Send this task to Review yourself\?/.test(askedReview) && /stops holding it/.test(askedReview), `Send to review is asked in the details and says the agent stops holding the card (${askedReview.slice(0, 160)})`);
  check(await until(async () => (await columnOf(fourth)) === 'review'), 'the owner sends the card the agent held to Review: desk moves it there');
  const late = await ma.tool('task_complete', { task_id: fourth, summary: 'bumped' });
  check(!!late?.error, `the agent's report on the card it no longer holds is refused (${JSON.stringify(late).slice(0, 120)})`);
  const fifth = (await ma.tool('task_create', { title: 'Note the change' }))?.task_id;
  check(!!fifth && await until(async () => (await columnOf(fifth)) === 'backlog'), `the agent adds an open fifth card (${fifth})`);
  const askedDone = await finishFromMenu(fifth, 'Done', 'Mark done');
  check(/Mark this task done yourself\?/.test(askedDone), `Mark done is asked in the details (${askedDone.slice(0, 120)})`);
  // Done starts as a strip as well.
  await page.locator('[data-column="done"] [data-lane-unfold]').click();
  check(await until(async () => (await columnOf(fifth)) === 'done'), 'the owner marks the open card done: desk moves it to Done');
  await shoot('finished');

  // ---- t-16003: a card of desk's own board is given to an agent there, from the card, and lands on that board.
  const sixth = (await ma.tool('task_create', { title: 'Tell the translators' }))?.task_id;
  check(!!sixth && await until(async () => (await columnOf(sixth)) === 'backlog'), `the agent adds an open sixth card (${sixth})`);
  const giveButton = card(sixth).getByRole('button', { name: 'Give to an agent: “Tell the translators”' });
  check(await until(async () => (await giveButton.count()) > 0, 10000), 'Give is offered on a card of desk\'s own board');
  await giveButton.click();
  const give = page.locator('[data-give-dialog]');
  await give.waitFor();
  await give.locator('button').filter({ hasText: 'desk' }).first().click();
  await shoot('give');
  await give.getByRole('button', { name: 'Give the task', exact: true }).click();
  await give.getByRole('button', { name: 'Done', exact: true }).click({ timeout: 5000 }).catch(() => {}); // or it went by itself (t-19127)
  const given = await until(async () => { const row = (await ma.tool('task_list', { task_id: sixth }))?.[0]; return row?.status === 'claimed' ? row : false; });
  check(!!given && String(given.owner).endsWith(a), `the agent holds the given card on desk's own board (${JSON.stringify(given).slice(0, 160)})`);
  check(await until(async () => (await columnOf(sixth)) === 'doing'), 'the card is in Doing on that board');

  // ---- desk restarts: the board keeps what the owner did.
  await desk.restart();
  await openBoard();
  await card(third).waitFor({ timeout: 30000 });
  const kept = await until(async () => { const o = await todoOrder(); return o[0] === third ? o : false; }, 30000);
  check(!!kept, `after desk restarts, To do still holds the owner's card in its place (${(await todoOrder()).join(' ')})`);
  const corrupt = (function find(dir) {
    if (!existsSync(dir)) return [];
    return readdirSync(dir, { withFileTypes: true }).flatMap((e) => e.isDirectory() ? find(join(dir, e.name)) : e.name.endsWith('.corrupt') ? [join(dir, e.name)] : []);
  })(desk.home);
  check(corrupt.length === 0, `desk set nothing aside as unreadable (${corrupt.join(', ')})`);
  await shoot('after-restart');
} catch (e) {
  console.log(`FAIL ${e.stack ?? e}`);
  failed++;
} finally {
  for (const c of clients) c.close();
  await stack?.close();
  rmSync(own, { recursive: true, force: true });
}
console.log(failed ? `${failed} check(s) failed` : 'all checks passed');
process.exit(failed ? 1 : 0);

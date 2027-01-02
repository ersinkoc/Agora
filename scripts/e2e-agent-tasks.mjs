// t-15999 end to end: the Tasks view of an agent's pane, against a real hub and node with a fake agent (agora-fake-agent). No real coding
// agent or account is used.
// - The project has a clone on each of two machines, so its board is the hub's; the owner turns its Review on. Agent A has nothing: the view says so and offers the
//   board's waiting cards; Give opens the ordinary dialog and the card given is in progress there.
// - A reports a card: the view's count and "Waiting for your decision" have it; Read report, Accept: it is under Finished.
// - A card's title opens its details over the agent, and closing them returns there.
// - On the phone's Home the report that still waits is one row, which opens its task (t-19180).
// - A narrow pane keeps the button and its count; at 390 px the phone's agent screen has the same view, behind a Tasks button.
// Needs the normal browser-harness prerequisites. AGORA_TEST_WEB names a built web folder (else apps/web/dist).
// AGORA_SCREENSHOTS=<dir> also saves the view in both themes, in a pane and at phone width; AGORA_LANG=tr takes them in Turkish.
import './own-git.mjs';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { checkA11y, startStack } from './browser-harness.mjs';
import { goPlace, pressAnswer } from './e2e-frame.mjs';
import { meshRelay } from './mesh-relay.mjs';

const own = mkdtempSync(join(tmpdir(), 'agt-agent-tasks-'));
const proj = join(own, 'shop');
const lap = join(own, 'lap', 'shop');
const uuid = randomUUID();
mkdirSync(proj);
writeFileSync(join(proj, '.agent-project.json'), JSON.stringify({ project_id: uuid }) + '\n');
const genv = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
for (const args of [['init', '-q', '-b', 'main'], ['add', '.'], ['commit', '-q', '-m', 'init']]) execFileSync('git', ['-C', proj, ...args], { env: genv, stdio: 'ignore' });

execFileSync('git', ['clone', '-q', proj, lap], { env: genv, stdio: 'ignore' });

let stack;
const clients = [];
try {
  stack = await startStack({ logDir: own,
    ...(process.env.AGORA_TEST_WEB ? { web: process.env.AGORA_TEST_WEB } : {}) });
  const { page, bin, home, addNode, errors } = stack;
  page.setDefaultTimeout(10000);
  const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  writeFileSync(join(home, 'manifests/probe.toml'), `kind = "probe"\ndisplay_name = "probe"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(fake)}, "--adapter", "--relay-session"]\n`);
  const desk = await addNode({ id: 'desk', project: proj, hostname: 'desk' });
  await addNode({ id: 'lap', project: lap, hostname: 'lap' });
  const start = () => { const out = desk.run(['agent', 'start', 'probe', '--cwd', proj]); const id = out.match(/agent-\d+/)?.[0]; assert.ok(id, out); return id; };
  const [a, b] = [start(), start()];
  const ma = await meshRelay(bin, desk.home, a, 'e2e-agent-tasks');
  const mb = await meshRelay(bin, desk.home, b, 'e2e-agent-tasks');
  clients.push(ma, mb);
  const ok = (r) => { assert.ok(!r?.error, JSON.stringify(r)); return r; };
  const mk = async (title) => ok(await mb.tool('task_create', { title, detail: 'Fixture.' })).task_id;
  await mk('Write the release notes');
  await mk('Show the total with tax in the basket');
  await mk('Retry a payment that timed out');

  // Review on, from the board's settings.
  await goPlace(page, 'Projects');
  await page.locator('aside.shell-side button').filter({ hasText: /^(All projects|Tüm projeler)/ }).first().click();
  await page.locator(`button[data-project-id="id:${uuid}"]:visible`).first().click();
  await page.locator('[data-project-tab="settings"]').click();
  await page.locator('[data-board-review-switch]').click();
  await page.locator('[data-review-confirm="on"] [data-review-confirm-go]').click();
  await page.locator('[data-board-review="on"]').waitFor();
  await page.locator('[data-review-confirm]').waitFor({ state: 'detached' });
  await page.keyboard.press('Escape');
  await page.getByRole('dialog').waitFor({ state: 'detached' });

  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name, target = page) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((x) => document.documentElement.dataset.theme === x, theme);
      await page.waitForTimeout(300);
      await target.screenshot({ path: join(shots, `agent-tasks-${name}-${theme}.png`), animations: 'disabled' });
    }
  };

  await goPlace(page, 'Agents');
  const key = await page.locator(`[data-agent-row$="/${a}"]`).first().getAttribute('data-agent-row');
  await page.locator(`[data-agent-row$="/${a}"]`).first().click();
  const pane = page.locator('[data-pane]').filter({ has: page.locator('[data-pane-view="agent-tasks"]') }).first();
  const button = pane.locator('[data-pane-view="agent-tasks"]');
  assert.deepEqual(await pane.locator('[data-pane-view]').evaluateAll((all) => all.map((x) => x.dataset.paneView)), ['agent', 'files', 'changes', 'agent-tasks'],
    'the views of today stay in their order, Tasks after them');
  assert.equal(await button.locator('[data-pane-view-count]').count(), 0, 'nothing open: no count');
  await button.click();
  const view = pane.locator('[data-agent-tasks-view]');
  const group = (id) => view.locator(`[data-agent-tasks="${id}"]`);
  await view.getByText('No open task', { exact: true }).waitFor();
  await group('offers').locator('li').nth(2).waitFor(); // the board's waiting cards are offered
  await shoot('empty');

  // Given from here, by the ordinary dialog.
  await group('offers').getByRole('button', { name: 'Give to this agent: “Show the total with tax in the basket”' }).click();
  const give = page.locator('[data-give-dialog]');
  await give.waitFor();
  const picked = give.locator('button').filter({ hasText: a });
  if (!(await give.getByRole('button', { name: 'Give the task', exact: true }).count())) await picked.first().click();
  await give.getByRole('button', { name: 'Give the task', exact: true }).click();
  await give.getByRole('button', { name: 'Done', exact: true }).click({ timeout: 5000 }).catch(() => {}); // or it went by itself (t-19127)
  await view.getByText('Show the total with tax in the basket').waitFor();
  await page.waitForFunction(() => document.querySelector('[data-pane-view-count]')?.textContent === '1');
  assert.equal(await group('offers').count(), 0, 'with a card open nothing is offered');

  // Two reports and one more card in hand.
  const reported = await mk('Rename the basket module');
  const second = await mk('Read the checkout flow and list the edge cases');
  for (const id of [reported, second]) { ok(await ma.tool('task_claim', { task_id: id })); ok(await ma.tool('task_complete', { task_id: id, summary: 'Renamed in 4 files; the tests pass.' })); }
  await page.waitForFunction(() => document.querySelector('[data-pane-view-count]')?.textContent === '3');
  const row = group('review').locator('li').filter({ hasText: 'Rename the basket module' });
  await row.waitFor();
  await shoot('open');
  await checkA11y(page, { include: '[data-agent-tasks-view]', label: 'an agent\'s Tasks view', themes: ['dark', 'light'] });
  await row.getByRole('button', { name: 'Read report', exact: true }).click();
  await row.getByText('Renamed in 4 files; the tests pass.').waitFor();
  await shoot('report');
  await pressAnswer(row.getByRole('button', { name: 'Accept', exact: true }));
  await group('done').getByText('Rename the basket module').waitFor();
  await page.waitForFunction(() => document.querySelector('[data-pane-view-count]')?.textContent === '2');

  // The card opens here.
  await group('review').locator('[data-agent-task-open]').first().click();
  const details = page.getByRole('dialog');
  await details.getByText('Read the checkout flow and list the edge cases').first().waitFor();
  await page.keyboard.press('Escape');
  await details.waitFor({ state: 'detached' });
  assert.ok(await view.isVisible(), 'closing the card returns to the agent');
  // and the focus goes back to its title
  await page.waitForFunction(() => document.activeElement?.matches('[data-agent-tasks="review"] [data-agent-task-open]'));

  // The other agent's view has none of these.
  await pane.locator('[data-pane-view="agent"]').click();
  await page.locator(`[data-agent-row$="/${b}"]`).first().click();
  await page.waitForFunction(() => document.querySelectorAll('[data-pane-view-count]').length === 0 || [...document.querySelectorAll('[data-pane-view="agent-tasks"]')].some((x) => !x.querySelector('[data-pane-view-count]')));
  await page.locator(`[data-agent-row$="/${a}"]`).first().click();
  await button.click();

  // A narrow window, then a phone.
  await page.setViewportSize({ width: 820, height: 900 });
  await button.waitFor();
  assert.ok(await button.locator('[data-pane-view-count]').isVisible(), 'the count stays in a narrow pane');
  await shoot('narrow');
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${stack.origin}/#/`);
  await page.locator('.phone').waitFor();
  // t-19180: the phone's Home names the report that still waits; it is read and accepted on a page of its own.
  const waits = page.locator('[data-phone-home-reviews]');
  await waits.getByText('One review waits for you').waitFor();
  await shoot('phone-home');
  await waits.click();
  const waiting = page.locator('[data-phone-review]');
  await waiting.getByText('Read the checkout flow and list the edge cases').waitFor();
  await waiting.getByRole('button', { name: 'Read report', exact: true }).click();
  await waiting.getByText('Renamed in 4 files; the tests pass.').waitFor();
  await shoot('phone-review');
  await pressAnswer(waiting.getByRole('button', { name: 'Accept', exact: true }));
  await page.waitForFunction(() => window.location.hash === '#/');
  await waits.waitFor({ state: 'detached' });
  assert.equal((await mb.tool('task_list', { task_id: second }))?.[0]?.status, 'done', 'accepted on the phone');
  await page.goto(`${stack.origin}/#/agent/${encodeURIComponent(key)}`);
  const tasks = page.locator('[data-phone-tasks]');
  await tasks.waitFor();
  await shoot('phone-agent');
  await tasks.click();
  const sheet = page.locator('[data-agent-tasks-dialog]');
  await sheet.getByText('Show the total with tax in the basket').waitFor();
  assert.ok(await sheet.evaluate((x) => x.scrollWidth <= x.clientWidth), 'nothing is wider than the phone');
  await shoot('phone');
  await sheet.locator('[data-agent-task-open]').first().click();
  const over = page.locator('[data-board-task-dialog]');
  await over.locator(':focus').waitFor();
  await page.waitForTimeout(300); // Escape is the lower dialog's until the upper one listens (dialogStack.ts)
  await page.keyboard.press('Escape');
  await over.waitFor({ state: 'detached' });
  assert.ok(await sheet.isVisible(), 'the card closes to the list');

  assert.deepEqual(errors, []);
  console.log('ok: an agent\'s Tasks view: empty, given, in review, accepted, narrow and phone');
} catch (e) {
  if (process.env.AGORA_SCREENSHOTS) await stack?.page.screenshot({ path: join(process.env.AGORA_SCREENSHOTS, 'agent-tasks-failed.png') }).catch(() => undefined);
  throw e;
} finally {
  for (const c of clients) c.close?.();
  await stack?.close();
  rmSync(own, { recursive: true, force: true });
}

// t-16175 end to end: an agent's empty conversation offers the project's waiting cards, against a real hub and node with a fake agent
// (agora-fake-agent). No real coding agent or account is used.
// - Without a waiting card the page is the title and the agent's commands. With some, up to four, the ones marked To do and the higher
//   priorities first; a title is plain text, its hidden characters written out.
// - A press, by mouse and by keyboard, fills the message box and moves the focus there; the card stays open and held by nobody, and the
//   agent got nothing. A second card takes the first one's place.
// - At 390 px the phone's agent screen has the same, no wider than the screen.
// Needs the normal browser-harness prerequisites. AGORA_TEST_WEB names a built web folder (else apps/web/dist).
// AGORA_SCREENSHOTS=<dir> also saves the page in both themes, in a pane and at phone width; AGORA_LANG=tr takes them in Turkish.
import './own-git.mjs';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { checkA11y, startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';
import { meshRelay } from './mesh-relay.mjs';

const own = mkdtempSync(join(tmpdir(), 'agt-chat-start-'));
const shots = process.env.AGORA_SCREENSHOTS;
const [proj, lap] = [join(own, 'shop'), join(own, 'lap', 'shop')];
mkdirSync(proj);
writeFileSync(join(proj, '.agent-project.json'), JSON.stringify({ project_id: randomUUID() }) + '\n');
const genv = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
for (const args of [['init', '-q', '-b', 'main'], ['add', '.'], ['commit', '-q', '-m', 'init']]) execFileSync('git', ['-C', proj, ...args], { env: genv, stdio: 'ignore' });
execFileSync('git', ['clone', '-q', proj, lap], { env: genv, stdio: 'ignore' });
let stack;
let mesh;
try {
  stack = await startStack({ logDir: own, ...(process.env.AGORA_TEST_WEB ? { web: process.env.AGORA_TEST_WEB } : {}) });
  const { page, bin, home, addNode, errors } = stack;
  page.setDefaultTimeout(10000);
  const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  writeFileSync(join(home, 'manifests/probe.toml'), `kind = "probe"\ndisplay_name = "probe"\nversion = "1"\nmin_engine = 1\n[structured]\nacp = { argv = [${JSON.stringify(fake)}, "--acp", "--config-options", "--relay-session"] }\n`);
  // A clone on each of two machines: the board is the hub's, with every card's priority.
  const desk = await addNode({ id: 'desk', project: proj, hostname: 'desk' });
  await addNode({ id: 'lap', project: lap, hostname: 'lap' });
  const start = () => { const out = desk.run(['agent', 'start', 'probe', '--cwd', proj]); const id = out.match(/agent-\d+/)?.[0]; assert.ok(id, out); return id; };
  const [a, b] = [start(), start()];
  mesh = await meshRelay(bin, desk.home, b, 'e2e-chat-start-cards');
  const ok = (r) => { assert.ok(!r?.error, JSON.stringify(r)); return r; };
  const mk = async (title, priority) => ok(await mesh.tool('task_create', { title, detail: 'Fixture.', ...(priority ? { priority } : {}) })).task_id;
  const shoot = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((x) => document.documentElement.dataset.theme === x, theme);
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(shots, `chat-start-${name}-${theme}.png`), animations: 'disabled' });
    }
  };

  await goPlace(page, 'Agents');
  const key = await page.locator(`[data-agent-row$="/${a}"]`).first().getAttribute('data-agent-row');
  if (process.env.AGORA_LANG === 'tr') { await page.evaluate(() => localStorage.setItem('ui.language', 'tr')); await page.reload(); }
  await page.goto(`${stack.origin}/#/agent/${encodeURIComponent(key)}`);
  const empty = page.locator('[role=log] [data-chat-empty]');
  await empty.waitFor();
  assert.equal(await empty.locator('[data-chat-empty-cards]').count(), 0, 'no waiting card: the page of before');
  await shoot('none');

  await mk('Tidy the README');
  const second = await mk('Show the total with tax in the basket', 'high');
  const hidden = await mk('Retry a payment \u202Ethat\u202C timed out', 'normal');
  await mk('Write the release notes');
  await mk('Read the checkout flow and list every edge case the tests do not cover yet, with the file and the line of each one', 'low');
  const cards = empty.locator('[data-start-card]');
  await page.waitForFunction(([x, y]) => { const all = [...document.querySelectorAll('[data-chat-empty] [data-start-card]')].map((c) => c.dataset.startCard); return all.length === 4 && all[0] === x && all[1] === y; }, [second, hidden]); // by priority
  assert.equal(await cards.nth(1).textContent(), 'Retry a payment \\u{202e}that\\u{202c} timed out');
  await shoot('cards');
  await checkA11y(page, { include: '[data-chat-empty]', label: 'an empty conversation with cards', themes: ['dark', 'light'] });

  const box = page.locator('form textarea[aria-describedby]').first();
  const focused = () => page.waitForFunction(() => document.activeElement?.matches('form textarea[aria-describedby]'));
  // The row's far end is the button too.
  const row = empty.locator('.agent-task--pick').nth(1);
  await row.click({ position: { x: 4, y: 4 } });
  await focused();
  assert.ok((await box.inputValue()).includes(hidden), 'the request names the card');
  await cards.first().focus();
  await page.keyboard.press('Enter');
  await focused();
  const filled = await box.inputValue();
  assert.ok(filled.includes(second) && !filled.includes(hidden), `the second card takes the first one's place: ${filled}`);
  await shoot('filled');
  await page.waitForTimeout(1500);
  assert.ok(await empty.isVisible(), 'nothing was sent');
  const list = ok(await mesh.tool('task_list', {}));
  const held = (list.tasks ?? list).filter?.((x) => x.task_id === second);
  assert.ok(held?.[0]?.status === 'open' && !held[0].owner, `nothing was claimed: ${JSON.stringify(held)}`);

  await box.fill('');
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${stack.origin}/#/`);
  await page.locator('.phone').waitFor();
  await page.goto(`${stack.origin}/#/agent/${encodeURIComponent(key)}`);
  await cards.nth(3).waitFor();
  const fits = () => empty.evaluate((x) => { const log = x.closest('[role=log]'); const { right } = log.getBoundingClientRect(); return log.scrollWidth <= log.clientWidth && [...x.querySelectorAll('*')].every((y) => y.getBoundingClientRect().right <= right); });
  assert.ok(await fits(), 'nothing is wider than the phone');
  await shoot('phone');
  await cards.first().click();
  assert.ok((await box.inputValue()).includes(second));

  assert.deepEqual(errors, []);
  console.log('ok: an empty conversation\'s cards: none, four, pressed by mouse and keyboard, and on a phone');
} catch (e) {
  if (shots) await stack?.page.screenshot({ path: join(shots, 'chat-start-failed.png') }).catch(() => undefined);
  throw e;
} finally {
  mesh?.close?.();
  await stack?.close();
  rmSync(own, { recursive: true, force: true });
}

// ADR-0095 step 1: the read-only board view (Backlog, Doing, Done) over real mesh tasks, with disposable shell agents.
// No live hub or real coding agent/account is used. Needs the normal browser-harness prerequisites.
// AGORA_SCREENSHOTS=<dir> also saves screenshots in both themes and at phone width.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { relaySocket, startStack } from './browser-harness.mjs';

async function mesh(bin, env, socket) {
  const child = spawn(bin, ['mesh', 'stdio', '--socket', socket], { env, stdio: ['pipe', 'pipe', 'ignore'] });
  const pending = new Map();
  let next = 0;
  createInterface({ input: child.stdout }).on('line', line => {
    const reply = JSON.parse(line);
    const request = pending.get(reply.id);
    if (!request) return;
    pending.delete(reply.id);
    clearTimeout(request.timer);
    if (reply.error) request.reject(new Error(JSON.stringify(reply.error)));
    else request.resolve(reply.result);
  });
  const call = (method, params) => new Promise((resolve, reject) => {
    const id = ++next;
    const timer = setTimeout(() => { pending.delete(id); reject(new Error(`MCP timed out: ${method}`)); }, 15000);
    pending.set(id, { resolve, reject, timer });
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
  });
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'board-view-fixture', version: '1' } });
  return {
    tool: async (name, args) => {
      const result = await call('tools/call', { name, arguments: args });
      assert.equal(!!result.isError, false, JSON.stringify(result));
      return JSON.parse(result.content.find(item => item.type === 'text').text);
    },
    close: () => child.kill(),
  };
}

let stack;
const clients = [];
try {
  stack = await startStack({ meshRelay: true, binary: process.env.AGORA_TEST_BINARY, ...(process.env.AGORA_TEST_EMBEDDED_WEB ? { web: '' } : {}) });
  const { page, run, bin, env, home, proj, errors } = stack;
  page.setDefaultTimeout(12000);
  const ids = [];
  for (let i = 0; i < 2; i++) {
    const out = run(['agent', 'start', 'shell', '--cwd', proj]);
    const id = out.match(/agent-\d+/)?.[0];
    assert.ok(id, out);
    ids.push(id);
  }
  await page.waitForFunction(() => document.querySelectorAll('aside button[aria-pressed]').length >= 2);
  for (const id of ids) clients.push(await mesh(bin, env, await relaySocket(home, id)));
  const [a, b] = clients;
  const mk = async (c, title, detail) => (await c.tool('task_create', { title, detail, depends_on: [] })).task_id;
  await mk(a, 'Write the release notes', 'plain detail');
  await mk(a, '<img src=x onerror=alert(1)> [click me](https://evil.example) <b>bold</b>');
  // Long, yet within the mesh's 512-byte bound for a title (`MAX_TITLE_BYTES`): 504 bytes.
  await mk(a, 'A very long title '.repeat(28));
  const doing = await mk(b, 'Port the parser to the new API');
  await b.tool('task_claim', { task_id: doing });
  await b.tool('lease_acquire', { paths: ['src/parser.rs', 'src/lexer.rs'], ttl_s: 300, reason: 'fixture' });
  const done = await mk(a, 'Fix the flaky test');
  await a.tool('task_claim', { task_id: done });
  await a.tool('task_complete', { task_id: done, summary: 'fixed' });

  await page.getByRole('tab', { name: /^(Projects|Projeler)$/ }).click();
  await page.locator('button[data-project-id]:visible').click();
  const dialog = page.getByRole('dialog');
  await dialog.waitFor();
  const col = id => dialog.locator(`[data-column="${id}"]`);
  await col('backlog').getByText('Write the release notes', { exact: true }).waitFor();
  await col('doing').getByText('Port the parser to the new API').waitFor();
  await col('done').getByText('Fix the flaky test').waitFor();
  assert.equal(await dialog.locator('[data-task-id][data-selected]').count(), 0, 'cards start without a selection ring');
  assert.equal(await dialog.getByRole('radio', { name: 'Machine', exact: true }).count(), 0, 'a one-machine board does not offer machine grouping');
  assert.equal(await col('doing').locator('.kit-pill').count(), 1);
  assert.equal(await col('done').locator('.kit-pill').count(), 0);

  const screenshots = process.env.AGORA_SCREENSHOTS;
  if (screenshots) {
    const viewport = page.viewportSize();
    mkdirSync(screenshots, { recursive: true });
    const shot = (name) => page.screenshot({ path: join(screenshots, name), animations: 'disabled' });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      // Colours fade over 150 ms when the theme changes (`transition-colors`): wait for the theme, two frames and the fade.
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.waitForTimeout(300);
      await shot(`board-view-${theme}.png`);
    }
    await page.setViewportSize({ width: 760, height: 844 });
    await shot('board-view-narrow-light.png');
    await page.evaluate(() => { document.documentElement.style.zoom = '1.5'; });
    await page.setViewportSize({ width: 1024, height: 768 });
    await shot('board-view-zoom150-light.png');
    await page.evaluate(() => { document.documentElement.style.zoom = ''; });
    await page.setViewportSize(viewport);
  }

  const hostile = col('backlog').locator('[data-task-id]').filter({ hasText: '<img src=x' });
  assert.equal(await hostile.locator('img, a, b').count(), 0, 'task text never becomes markup');
  assert.ok((await hostile.innerText()).includes('<img src=x'));
  const claimed = col('doing').locator('[data-task-id]');
  const held = claimed.locator('summary');
  assert.equal(await held.innerText(), '2 files held');
  assert.equal(await claimed.getByText('src/parser.rs').isVisible(), false);
  await held.click();
  await claimed.getByText('src/parser.rs').waitFor();
  await held.click();

  const title = claimed.getByRole('button', { name: 'Port the parser to the new API', exact: true });
  const firstAction = claimed.locator('[role=group][aria-label="Task actions"] button').first();
  for (const label of ['Files', 'History']) {
    assert.equal(await claimed.getByRole('button', { name: label, exact: true }).getAttribute('title'), label);
  }
  for (const key of ['Enter', 'Space']) {
    await title.focus();
    await title.press(key);
    assert.equal(await title.getAttribute('aria-pressed'), 'true');
    assert.equal(await firstAction.evaluate(el => el === document.activeElement), true);
  }
  await col('backlog').getByRole('button', { name: 'Write the release notes', exact: true }).click();
  assert.equal(await title.getAttribute('aria-pressed'), 'false');
  assert.equal(await col('backlog').locator('[data-task-id][data-selected]').count(), 1);

  await page.setViewportSize({ width: 760, height: 844 });
  assert.equal(await dialog.locator('[data-board-lanes]').evaluate(el => el.scrollWidth <= el.clientWidth), true);
  await page.keyboard.press('Escape');
  await dialog.waitFor({ state: 'detached' });
  assert.deepEqual(errors, []);
  console.log('PASS: the board view shows Backlog, Doing and Done over real tasks, with inert task text, selectable cards, keyboard actions and a held-files disclosure.');
} finally {
  for (const c of clients) c.close();
  await stack?.close();
}

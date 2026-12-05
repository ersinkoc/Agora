// Preview a local web server through the hub (ADR-0088 and Amendment A, roadmap M2.10) in a real browser: a throw-away hub and node, a
// small HTTP server on the node's machine, the Preview panel in a pane, a port opened there (the window signs
// the request with its device), the page drawn from the hub's preview port, then the preview closed.
//
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-preview.mjs
// See browser-harness.mjs for prerequisites. AGORA_SCREENSHOTS=<dir> saves the open preview in both themes.
import { createServer } from 'node:http';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import assert from 'node:assert/strict';
import { startStack } from './browser-harness.mjs';

const MARK = 'agora-preview-ok';
const server = createServer((req, res) => {
  res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
  res.end(`<!doctype html><title>dev server</title><h1 id="mark">${MARK}</h1><p>${req.method} ${req.url}</p>`);
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const port = server.address().port;

const layout = JSON.stringify({ version: 1, layout: { version: 1, root: { type: 'pane', id: 'p1', panel: 'preview' } }, focus: 'p1', touched: true });
let stack;
try {
  stack = await startStack();
  const { page, origin, errors } = stack;
  page.setDefaultTimeout(20_000);
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      // Rows fade their colours over 150 ms (`transition-colors`): a shot taken at once caught the sidebar's machine name still in the
      // other theme's ink (follow-ups, 2026-12-01). Two frames and the fade's length, then the shot.
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(shots, `preview-${name}-${theme}.png`), animations: 'disabled' });
    }
  };

  // A layout with the Preview panel alone, as a person who added it to a pane would have.
  await page.goto(`${origin}/#/`);
  // Written once as the reloaded page starts, before the window reads it (as e2e-pane-composer, 191fa2455): the page open now may save
  // its own layout after a write made from here on a slow runner. Top frame only; later loads keep what the page saved.
  await page.addInitScript((value) => {
    try {
      if (window !== window.top || sessionStorage.getItem('e2e.layout-seeded')) return;
      localStorage.setItem('agora.workspace.v1', value);
      sessionStorage.setItem('e2e.layout-seeded', '1');
    } catch { /* an opaque frame has no storage */ }
  }, layout);
  await page.reload();
  await page.waitForSelector('[data-layout-root]');
  const pane = page.locator('[data-layout-root]');
  await pane.getByText('Open a port manually', { exact: true }).click();
  const form = pane.getByRole('form', { name: 'Open a port manually' });
  await form.waitFor();
  await pane.waitFor();
  console.log('ok   the Preview panel offers to open a port');

  await form.getByRole('textbox', { name: 'Port' }).fill(String(port));
  await form.getByRole('button', { name: 'Open', exact: true }).click();
  const frame = pane.frameLocator('iframe');
  await frame.locator('#mark').waitFor({ timeout: 30_000 });
  assert.equal(await frame.locator('#mark').innerText(), MARK);
  console.log('ok   the page of the server on the node is drawn in the pane, through the hub');
  await shoot('open');

  // The address the pane shows is the hub's own preview port, never the node's local one.
  const src = await pane.locator('iframe').getAttribute('src');
  assert.ok(src && !src.includes(`:${port}`), `the frame loads from the hub, not the node's port: ${src}`);
  console.log('ok   the frame loads from the hub, not from the node\'s port');

  await pane.getByRole('button', { name: 'Switch app' }).click();
  await pane.getByRole('button', { name: 'View', exact: true }).waitFor();
  await pane.getByText('Open a port manually', { exact: true }).click();
  await form.getByRole('textbox', { name: 'Port' }).fill(String(port));
  await shoot('chooser');
  await page.setViewportSize({ width: 390, height: 844 });
  await shoot('chooser-phone');
  await page.setViewportSize({ width: 1440, height: 900 });
  if (!(await form.isVisible())) await pane.getByText('Open a port manually', { exact: true }).click();
  await form.getByRole('textbox', { name: 'Port' }).fill(String(port));
  await form.getByRole('button', { name: 'Open', exact: true }).click();
  await frame.locator('#mark').waitFor();
  assert.equal(new URL(await pane.locator('iframe').getAttribute('src')).port, new URL(src).port);
  console.log('ok   reopening the same port reuses its preview origin');

  await page.goto(`${origin}/#/`);
  assert.deepEqual(errors, []);
  console.log('PASS: a local web server on the node previews in the window through the hub.');
} catch (e) {
  if (stack) console.error(`window: ${(await stack.page.locator('body').innerText().catch(() => '')).replace(/\s+/g, ' ').slice(-1500)}`);
  throw e;
} finally {
  await stack?.close();
  server.close();
}

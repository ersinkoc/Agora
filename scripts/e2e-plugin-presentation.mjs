// Real plugin loader and window, under the hub's headers. Uses only synthetic loopback fixtures.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { hubBody, hubHeaders } from './hub-headers.mjs';
import { chooseFrame } from './e2e-frame.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const dist = process.env.AGORA_PLUGIN_WEB ?? join(root, 'apps/web/dist');
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const webkit = process.argv.includes('--webkit');
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml', '.png': 'image/png' };
const hub = createServer((request, response) => {
  const path = new URL(request.url, 'http://localhost').pathname;
  const headers = hubHeaders(path, true, request.headers.host);
  if (path.startsWith('/api/')) return response.writeHead(200, { ...headers, 'content-type': 'application/json' }).end('{}');
  const file = join(dist, path === '/' ? 'index.html' : path);
  if (!existsSync(file)) return response.writeHead(404).end();
  response.writeHead(200, { ...headers, 'content-type': types[extname(file)] ?? 'application/octet-stream' })
    .end(hubBody(path, readFileSync(file), request.headers.host));
});
hub.on('upgrade', (_req, socket) => socket.destroy());
await new Promise((resolve) => hub.listen(0, '127.0.0.1', resolve));

const ids = ['meter-one', 'meter-two', 'meter-three', 'meter-four'];
const caps = ['status.show', 'notice.show'];
const manifests = ids.map((id) => {
  const entry = `
    function report(label, result) {
      result.then(() => console.log('plugin-p3 ${id} ' + label + ' ok'),
        (error) => console.log('plugin-p3 ${id} ' + label + ' ' + error.message));
    }
    report('status', agora.status('Build passed', { icon: 'check', tone: 'done' }));
    report('oversized', agora.notice('x'.repeat(121)));
    report('unsafe', agora.status('bad\\nline'));
    var notices = 0;
    var button = document.createElement('button');
    button.id = 'notice';
    button.textContent = 'Show fixture notice';
    button.onclick = () => report('notice-' + (++notices), agora.notice('Tests finished ' + notices, { icon: 'check' }));
    document.body.append(button);`;
  const manifest = { id, name: id, version: '1.0.0', author: 'e2e', licence: 'MIT', min_agora: '0.1.0', panels: [{ id: 'main', kind: 'global' }], capabilities: caps, entry: 'panel.js', files: { 'panel.js': createHash('sha256').update(entry).digest('hex') } };
  return { text: JSON.stringify({ 'agora-plugin-bundle': 1, files: { 'agora-plugin.json': Buffer.from(JSON.stringify(manifest)).toString('base64'), 'panel.js': Buffer.from(entry).toString('base64') } }) };
});
const pane = (id) => ({ type: 'pane', id, panel: `plugin.${id}.main` });
const split = (direction, children) => ({ type: 'split', direction, ratios: [0.5, 0.5], children });
const layout = split('column', [split('row', ids.slice(0, 2).map(pane)), split('row', ids.slice(2).map(pane))]);
const storage = {
  'agora.attention.mode': 'off',
  'agora.plugins.dev.v1': JSON.stringify(manifests),
  'agora.plugins.grants.v1': JSON.stringify(Object.fromEntries(ids.map((id) => [id, { version: '1.0.0', seen: caps, granted: id === ids[3] ? ['status.show'] : caps }]))),
  'agora.workspace.v1': JSON.stringify({ version: 1, layout: { version: 1, root: layout }, focus: ids[0], touched: true }),
};

let browser;
let page;
const screenshots = process.env.AGORA_PLUGIN_SCREENSHOTS;
const consoleErrors = [];
try {
  browser = webkit
    ? await pw.webkit.launch(process.env.WEBKIT ? { executablePath: process.env.WEBKIT } : {})
    : await pw.chromium.launch({ executablePath: process.env.CHROME, args: ['--no-sandbox'] });
  const context = await browser.newContext({ viewport: { width: 1000, height: 800 }, locale: 'en-US' });
  await context.addInitScript((values) => {
    if (window !== window.top) return;
    for (const [key, value] of Object.entries(values)) localStorage.setItem(key, value);
  }, storage);
  // The frame AGORA_E2E_FRAME asks for (scripts/e2e-frame.mjs); the shell starts on Agents, where the stored layout's panes are.
  await chooseFrame(context);
  page = await context.newPage();
  const messages = new Map();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    if (message.type() === 'error') consoleErrors.push(message.text());
    const result = /^plugin-p3 (\S+) (\S+) (.+)$/.exec(message.text());
    if (result) messages.set(`${result[1]} ${result[2]}`, result[3]);
  });
  const reply = async (id, label, expected) => {
    const key = `${id} ${label}`;
    for (let i = 0; i < 80 && !messages.has(key); i++) await page.waitForTimeout(50);
    assert.equal(messages.get(key), expected, `${key}; browser errors: ${errors.join(', ')}`);
  };
  const notice = page.locator('[data-plugin-notice]');
  const segment = page.locator('[data-plugin-status]');
  const ask = (id) => page.frameLocator(`iframe[data-plugin-frame="${id}"]`).locator('#notice').evaluate((button) => button.click());
  await page.goto(`http://127.0.0.1:${hub.address().port}/#/demo`);
  for (const id of ids) {
    await reply(id, 'status', 'ok');
    await reply(id, 'unsafe', 'bad-text');
    await reply(id, 'oversized', 'too-long');
  }
  assert.deepEqual(await segment.evaluateAll((elements) => elements.map((element) => element.dataset.pluginStatus)), ids.slice(0, 3));
  assert.ok(await segment.first().locator('[data-plugin-mark]').isVisible());
  await ask(ids[3]);
  await reply(ids[3], 'notice-1', 'not-granted');

  await page.getByRole('button', { name: /Search or run a command/i }).focus();
  await ask(ids[0]);
  await reply(ids[0], 'notice-1', 'ok');
  await notice.waitFor();
  assert.ok(await page.getByRole('button', { name: /Search or run a command/i }).evaluate((element) => element === document.activeElement));
  assert.equal(await notice.locator('[aria-live]').getAttribute('aria-live'), 'polite');
  if (screenshots) {
    mkdirSync(screenshots, { recursive: true });
    for (const colorScheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme });
      await page.waitForFunction((scheme) => document.documentElement.dataset.theme === scheme, colorScheme);
      await page.screenshot({ path: join(screenshots, `plugin-p3-${webkit ? 'webkit' : 'chromium'}-${colorScheme}.png`) });
    }
  }
  await notice.getByRole('button', { name: 'Dismiss' }).click();
  for (const [kind, markup] of [
    ['dialog', '<div role="dialog">Fixture decision</div>'],
    ['request', '<section class="approval-req" data-density="card">Fixture request</section>'],
    ['review', '<section data-review-card>Fixture review</section>'],
  ]) {
    await page.evaluate((html) => {
      const fixture = document.createElement('div');
      fixture.id = 'fixture-decision';
      fixture.innerHTML = html;
      document.body.append(fixture);
    }, markup);
    await ask(ids[1]);
    await reply(ids[1], `notice-${['dialog', 'request', 'review'].indexOf(kind) + 1}`, 'busy');
    assert.equal(await notice.count(), 0);
    await page.locator('#fixture-decision').evaluate((fixture) => fixture.remove());
  }
  const barOf = (id) => page.locator('.pane-bar').filter({ has: page.getByText(id, { exact: true }) });
  const firstFrame = page.locator(`iframe[data-plugin-frame="${ids[0]}"]`);
  // t-3977 (the pane strip): Maximize is in the pane's ⋯.
  await barOf(ids[1]).locator('[aria-haspopup=menu]').last().click();
  await page.getByRole('menuitem', { name: /^Maximize/ }).click();
  await firstFrame.waitFor({ state: 'detached' });
  await page.locator(`[data-plugin-status="${ids[0]}"]`).click();
  await firstFrame.waitFor();
  const statusLine = page.locator('[data-region="status-line"]');
  // The window's own status: a link in the old frame, a button in the shell's status bar (t-3703).
  const ownStatus = statusLine.getByRole('link', { name: /machines online/i }).or(statusLine.getByRole('button', { name: /machines online/i }));
  assert.ok(await ownStatus.isVisible());
  await page.setViewportSize({ width: 760, height: 800 });
  await segment.first().waitFor({ state: 'hidden' });
  assert.ok(await ownStatus.isVisible());
  if (screenshots) await page.screenshot({ path: join(screenshots, `plugin-p3-${webkit ? 'webkit' : 'chromium'}-narrow.png`) });
  await page.setViewportSize({ width: 390, height: 800 });
  await segment.first().waitFor({ state: 'detached' });
  assert.equal(await notice.count(), 0);
  await page.setViewportSize({ width: 1000, height: 800 });
  await segment.first().waitFor();
  await barOf(ids[0]).getByRole('button', { name: 'Close pane' }).click();
  await page.locator(`[data-plugin-status="${ids[0]}"]`).waitFor({ state: 'detached' });
  await page.locator(`[data-plugin-status="${ids[3]}"]`).waitFor();
  assert.deepEqual(errors, []);
  console.log(`PASS: plugin status, notices, grant, decision priority and responsive layout in ${webkit ? 'WebKit' : 'Chromium'}.`);
} catch (error) {
  if (page) {
    const state = await Promise.race([
      page.evaluate(() => ({
        viewport: innerWidth, visible: document.visibilityState, secure: isSecureContext,
        frames: [...document.querySelectorAll('iframe')].map((frame) => frame.getAttribute('src')),
      })).catch(() => undefined),
      new Promise((resolve) => setTimeout(resolve, 1000)),
    ]);
    console.error({ state, consoleErrors });
  }
  if (page && screenshots) {
    mkdirSync(screenshots, { recursive: true });
    await page.screenshot({ path: join(screenshots, `plugin-p3-${webkit ? 'webkit' : 'chromium'}-failure.png`), timeout: 5000 }).catch(() => {});
  }
  throw error;
} finally {
  await browser?.close();
  hub.close();
}

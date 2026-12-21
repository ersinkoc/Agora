// A preview inside the desktop app (ADR-0194) in a real browser: a throw-away hub and node, a small web server on the node's machine, and
// the window's page loaded through the desktop tunnel (`mirror_harness`, which stands in for the shell: it answers `preview_mirror_open` and
// `preview_mirror_close`). The pane must show the preview through a loopback mirror, the preview's credential must never be in the browser's
// cookie jar or reach another loopback port, and a preview page must not be able to navigate the window away.
//
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-preview-mirror.mjs
// AGORA_TEST_BINARY and the web build as for the other e2e scripts; cargo builds the harness (`cargo build -p agora-desktop-tunnel --example mirror_harness`).
import { createServer } from 'node:http';
import { spawn, execFileSync } from 'node:child_process';
import { join } from 'node:path';
import assert from 'node:assert/strict';
import { collectPageErrors, startStack, root } from './browser-harness.mjs';
import { goPlace, shellShown } from './e2e-frame.mjs';

const MARK = 'agora-mirror-ok';
let spyCookies = [];
let spyPaths = [];
const spy = createServer((req, res) => {
  spyPaths.push(req.url);
  if (req.headers.cookie) spyCookies.push(req.headers.cookie);
  res.writeHead(200, { 'content-type': 'text/plain', 'access-control-allow-origin': '*' });
  res.end('spy');
});
await new Promise((r) => spy.listen(0, '127.0.0.1', r));
const spyPort = spy.address().port;
const app = createServer((req, res) => {
  res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'set-cookie': 'appcookie=1; Path=/' });
  res.end(`<!doctype html><title>dev</title><h1 id="mark">${MARK}</h1><p id="path">${req.url}</p>
<a id="top" target="_top" href="http://127.0.0.1:${spyPort}/top-link">top</a>
<script>
  window.addEventListener('message', () => {});
  document.getElementById('top').addEventListener('click', () => {});
  fetch('http://127.0.0.1:${spyPort}/fetch', { credentials: 'include', mode: 'no-cors' }).catch(() => {});
</script>`);
});
await new Promise((r) => app.listen(0, '127.0.0.1', r));
const appPort = app.address().port;

const layout = JSON.stringify({ version: 1, layout: { version: 1, root: { type: 'pane', id: 'p1', panel: 'preview' } }, focus: 'p1', touched: true });
let stack;
let harness;
try {
  stack = await startStack();
  const { page: first, origin, port, hubDir, bin } = stack;
  const context = first.context();
  const exe = join(process.env.CARGO_TARGET_DIR ?? join(root, 'target'), 'debug/examples/mirror_harness');
  harness = spawn(exe, [`localhost:${port}`, join(hubDir, 'ca.pem')], { stdio: ['pipe', 'pipe', 'inherit'] });
  // A harness that cannot start (not built: ENOENT) is an 'error' event. With no listener Node threw it outside this try, so `finally`
  // never ran and the hub and node of startStack stayed up. Waiting for the spawn ends a failed start here, and `finally` stops them.
  await new Promise((resolve, reject) => {
    harness.once('spawn', resolve);
    harness.once('error', (e) => reject(new Error(`${exe}: ${e.code ?? e.message} (cargo build -p agora-desktop-tunnel --example mirror_harness)`)));
  });
  const answers = [];
  const waiting = [];
  let buffer = '';
  harness.stdout.on('data', (d) => {
    buffer += d;
    for (let i = buffer.indexOf('\n'); i >= 0; i = buffer.indexOf('\n')) {
      const line = buffer.slice(0, i); buffer = buffer.slice(i + 1);
      (waiting.shift() ?? ((l) => answers.push(l)))(line);
    }
  });
  const next = () => new Promise((resolve) => { if (answers.length) resolve(answers.shift()); else waiting.push(resolve); });
  const ask = async (line) => { harness.stdin.write(`${line}\n`); return next(); };
  const tunnel = Number((await next()).replace('TUNNEL ', ''));
  const commands = [];

  const page = await context.newPage();
  page.setDefaultTimeout(20_000);
  const errors = [];
  collectPageErrors(page, errors);
  if (process.env.E2E_DEBUG) page.on('console', (m) => console.log('console:', m.text().slice(0, 300)));
  if (process.env.E2E_DEBUG) page.on('request', (r) => { if (r.url().includes('/api/preview/enter')) console.log('enter:', r.url(), r.postData(), JSON.stringify(r.headers().host)); });
  if (process.env.E2E_DEBUG) page.on('requestfailed', (r) => console.log('failed:', r.url(), r.failure()?.errorText));
  // The page as the app's shell makes it: Tauri's own `invoke` in the top frame, answering the two mirror commands through the harness.
  await page.exposeFunction('__shell', async (cmd, args) => {
    commands.push([cmd, args]);
    if (cmd === 'preview_mirror_open') {
      const r = await ask(`open ${args.port} ${args.ticket}`);
      if (r.startsWith('MIRROR ')) return Number(r.slice(7));
      throw r.slice(4);
    }
    if (cmd === 'preview_mirror_close') { await ask(`close ${args.port}`); return null; }
    throw 'refused';
  });
  await page.addInitScript(([value]) => {
    if (window !== window.top) return;
    window.isTauri = true;
    window.__TAURI_INTERNALS__ = { invoke: (cmd, args) => window.__shell(cmd, args ?? {}) };
    try {
      if (sessionStorage.getItem('e2e.layout-seeded')) return;
      localStorage.setItem('agora.workspace.v1', value);
      sessionStorage.setItem('e2e.layout-seeded', '1');
    } catch { /* storage unavailable */ }
  }, [layout]);
  await page.goto(`http://127.0.0.1:${tunnel}/`);
  const code = execFileSync(bin, ['hub', 'login', '--hub-dir', hubDir]).toString().match(/app: (\S+) \(/)[1];
  await page.fill('input', code);
  await page.click('button[type=submit]');
  await page.waitForSelector('[data-layout-root]');
  // The machine trusts this window's own device (a new origin is a new device), as the harness does for its own.
  await page.goto(`http://127.0.0.1:${tunnel}/#/device/device`);
  await page.waitForSelector('.codebox');
  const trust = (await page.locator('.codebox').innerText()).trim().split(/\s+/);
  stack.run(['node', 'trust', trust[3], trust[4]]);
  await page.evaluate(() => sessionStorage.removeItem('e2e.layout-seeded'));
  await page.goto(`http://127.0.0.1:${tunnel}/#/`);
  await page.reload();
  if (await shellShown(page)) await goPlace(page, 'Agents');
  await page.waitForSelector('[data-layout-root]');
  const pane = page.locator('[data-layout-root]');
  await pane.getByText('Open a port manually', { exact: true }).click();
  const form = pane.getByRole('form', { name: 'Open a port manually' });
  await form.getByRole('textbox', { name: 'Port' }).fill(String(appPort));
  await form.getByRole('button', { name: 'Open', exact: true }).click();
  const frame = pane.frameLocator('iframe');
  if (process.env.E2E_DEBUG) { await page.waitForTimeout(4000); console.log('pane:', (await pane.innerText()).replace(/\s+/g, ' ').slice(0, 300), '| src:', await pane.locator('iframe').getAttribute('src').catch(() => null), '| commands:', JSON.stringify(commands)); }
  await frame.locator('#mark').waitFor({ timeout: 30_000 });
  assert.equal(await frame.locator('#mark').innerText(), MARK);
  console.log('ok   the page of the server on the node is drawn in the pane, through the desktop tunnel and a loopback mirror');

  const src = new URL(await pane.locator('iframe').getAttribute('src'));
  assert.equal(src.protocol, 'http:');
  assert.equal(src.hostname, '127.0.0.1');
  assert.notEqual(src.port, String(tunnel));
  assert.ok(!src.search, `the ticket is not in the frame's address: ${src}`);
  const open = commands.find(([c]) => c === 'preview_mirror_open');
  assert.ok(open && /^[0-9a-f]{64}$/.test(open[1].ticket), 'the page asked the shell for the mirror with the hub\'s ticket');
  console.log('ok   the frame loads from the mirror on loopback, with no ticket in its address');

  // The credential never enters the browser: not in its cookie jar, and not on a request to another loopback port.
  await page.waitForTimeout(500);
  const jar = (await context.cookies()).filter((c) => /agora_preview/.test(c.name));
  assert.deepEqual(jar, [], 'no agora_preview cookie in the browser\'s jar');
  assert.ok(spyPaths.includes('/fetch'), 'the preview page reached the other loopback server');
  assert.deepEqual(spyCookies.filter((c) => /agora_preview/.test(c)), [], 'the other loopback server was sent no agora_preview cookie');
  console.log('ok   no agora_preview cookie in the browser\'s jar or on a request to another loopback port');

  // A preview page cannot take the window away: its own code and a target=_top link both stay in the frame's sandbox.
  const opened = [];
  context.on('page', (p) => { opened.push(p); });
  const before = page.url();
  await frame.locator('#mark').evaluate((_, spy) => { try { window.top.location = `http://127.0.0.1:${spy}/x`; } catch { /* sandboxed */ } }, spyPort).catch(() => {});
  await frame.locator('#top').click().catch(() => {});
  await frame.locator('#top').evaluate((a) => { try { window.top.location.href = a.href; } catch { /* sandboxed */ } }).catch(() => {});
  await page.waitForTimeout(1000);
  if (process.env.E2E_DEBUG) console.log('opened pages:', opened.length, opened.map((p) => p.url()), 'spy:', spyPaths);
  assert.equal(page.url(), before, 'the window is still on the tunnel');
  // WebKit turns a blocked target=_top click into a popup (the sandbox has allow-popups); the app sends a popup to the person's browser
  // (`nav.rs`), so what matters is that the window itself stayed. Without a popup the link reached nothing.
  assert.ok(!spyPaths.includes('/top-link') || opened.length > 0, 'a target=_top link went somewhere other than a new window');
  assert.ok(!spyPaths.includes('/x'), 'the preview page\'s own top navigation reached nothing');
  await frame.locator('#mark').waitFor();
  console.log('ok   the preview page cannot navigate the window away (top navigation and a target=_top link)');

  // Another path on the same mirror; the app's own cookie stays with the page.
  const address = pane.getByRole('textbox', { name: 'Address' });
  await address.fill('/some/path');
  await address.press('Enter');
  await frame.locator('#path').filter({ hasText: '/some/path' }).waitFor();
  console.log('ok   a typed path loads through the same mirror');

  // Leaving the preview ends the mirror.
  await pane.getByRole('button', { name: 'Switch app' }).click();
  await pane.getByRole('button', { name: 'View', exact: true }).waitFor();
  await page.waitForTimeout(300);
  assert.ok(commands.some(([c, a]) => c === 'preview_mirror_close' && a.port === Number(src.port)), 'the page ended the mirror');
  const refused = await fetch(`http://127.0.0.1:${src.port}/`).then(() => false, () => true);
  assert.ok(refused, 'nothing listens on the mirror\'s port any more');
  console.log('ok   leaving the preview ends the mirror');
  // WebKit reports the sandbox's refusal of a top navigation as a page error: it is the check working, not a fault.
  assert.deepEqual(errors.filter((m) => !/top-level window is sandboxed/.test(m)), []);
  console.log('PASS: a preview shows inside the desktop app through a loopback mirror, and its credential stays out of the browser.');
} catch (e) {
  if (stack) console.error(`window: ${(await stack.page.locator('body').innerText().catch(() => '')).replace(/\s+/g, ' ').slice(-800)}`);
  throw e;
} finally {
  harness?.kill();
  await stack?.close();
  spy.close();
  app.close();
}

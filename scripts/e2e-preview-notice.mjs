// The node notices an agent's web server by itself (ADR-0088 Amendment B, t-10930) in a real browser: a throw-away hub and node, an
// agent (the Shell kind, here a small HTTP server) that starts listening on a port, and More ⋯ carrying a dot until the Preview pane
// shows its card. The agent's own pane says it in one line whose Preview brings the pane (t-10944). The card says the agent started a
// server there, opens only when Open is pressed, and is then dismissed. A server of another program on the same machine is never
// suggested, nor are the agent's servers that listen for less than the wait between the node's looks (t-12092).
// Linux and macOS (the node notices nothing on Windows yet).
//
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-preview-notice.mjs
// See browser-harness.mjs for prerequisites. AGORA_SCREENSHOTS=<dir> saves the card in both themes, wide and on a phone.
import { createServer } from 'node:http';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import assert from 'node:assert/strict';
import { checkA11y, startStack } from './browser-harness.mjs';

if (process.platform === 'win32') {
  console.log('SKIP: the node does not notice listening ports on Windows yet (ADR-0088 Amendment B).');
  process.exit(0);
}

const MARK = 'agora-preview-notice-ok';
const freePort = () => new Promise((resolve) => {
  const probe = createServer();
  probe.listen(0, '127.0.0.1', () => { const { port } = probe.address(); probe.close(() => resolve(port)); });
});
const port = await freePort();
// Another program's server on the same machine: never the agent's, never suggested.
const other = createServer((req, res) => res.end('other'));
await new Promise((r) => other.listen(0, '127.0.0.1', r));
const otherPort = other.address().port;

// A second server of the same agent: it listens on the port written in the file `up` once that exists (picked then, so nothing of the
// stack takes it first) and stops listening (the agent goes on) once `down` exists.
const flags = mkdtempSync(join(tmpdir(), 'agora-pnotice-'));
const up = join(flags, 'up');
const down = join(flags, 'down');
// t-12092: once `blink` exists, the agent opens a server on a new port every 3.5 s, each listening for 3 s (shorter than the wait
// between the node's looks, as a test's servers are), for 20 s, and writes each port to `blinked`.
const blink = join(flags, 'blink');
const blinked = join(flags, 'blinked');
const serve = `const h = require('node:http'), fs = require('node:fs'); `
  + `const page = (q, s) => { s.writeHead(200, { 'content-type': 'text/html' }); `
  + `s.end('<!doctype html><title>dev</title><h1 id="mark">${MARK}</h1>'); }; `
  + `h.createServer(page).listen(${port}, '127.0.0.1'); `
  + `let two, stopped = false, blinking = false; setInterval(() => { `
  + `if (!two && !stopped && fs.existsSync(${JSON.stringify(up)})) { two = h.createServer(page); two.listen(Number(fs.readFileSync(${JSON.stringify(up)}, 'utf8')), '127.0.0.1'); } `
  + `if (two && fs.existsSync(${JSON.stringify(down)})) { two.close(); two = undefined; stopped = true; } `
  + `if (!blinking && fs.existsSync(${JSON.stringify(blink)})) { blinking = true; const end = Date.now() + 20000; `
  + `const once = () => { if (Date.now() > end) return; const b = h.createServer(page); b.listen(0, '127.0.0.1', () => { `
  + `fs.appendFileSync(${JSON.stringify(blinked)}, b.address().port + '\\n'); setTimeout(() => b.close(), 3000); }); setTimeout(once, 3500); }; once(); } }, 200)`;
let stack;
try {
  // AGORA_E2E_LOGS=<dir>: the hub's and the node's output go there (the node logs its preview notice).
  const logDir = process.env.AGORA_E2E_LOGS;
  if (logDir) mkdirSync(logDir, { recursive: true });
  stack = await startStack({ shellLaunch: [process.execPath, '-e', serve], ...(logDir ? { logDir } : {}) });
  const { page, origin, errors, start } = stack;
  page.setDefaultTimeout(20_000);
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(shots, `preview-notice-${name}-${theme}.png`), animations: 'disabled' });
    }
  };

  await start('Shell');
  const agentUrl = page.url();
  console.log('ok   an agent that starts a web server is running');

  // Home, without the Preview pane: the suggestion arrives unseen, and More ⋯ says so with a dot (t-10930).
  await page.goto(`${origin}/#/`);
  // The node looks every 5 s; nothing is asked of the agent.
  await page.locator('[data-preview-unseen]').waitFor({ timeout: 45_000 });
  const more = page.getByRole('button', { name: 'More, a new preview suggestion', exact: true });
  await more.waitFor();
  console.log('ok   More carries a dot for an unseen suggestion');
  // The dot is the only sign of news on More besides its name: it must stand out from the bar (non-text contrast, 3:1).
  for (const scheme of ['dark', 'light']) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.waitForFunction((t) => document.documentElement.dataset.theme === t, scheme);
    const c = await page.evaluate(() => {
      const rgb = (s) => (s.match(/[\d.]+/g) ?? []).map(Number);
      const lum = ([r, g, b]) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b); };
      const dot = document.querySelector('[data-preview-unseen]');
      let el = dot.parentElement; let bg = getComputedStyle(el).backgroundColor;
      while (el && (bg === 'rgba(0, 0, 0, 0)' || bg === 'transparent')) { el = el.parentElement; bg = el ? getComputedStyle(el).backgroundColor : 'rgb(255,255,255)'; }
      const a = lum(rgb(getComputedStyle(dot).backgroundColor)), b = lum(rgb(bg));
      return { dot: getComputedStyle(dot).backgroundColor, under: bg, ratio: ((Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)).toFixed(2), size: dot.getBoundingClientRect().width };
    });
    assert.ok(Number(c.ratio) >= 3, `the dot stands out from what it sits on (WCAG 1.4.11, 3:1) in the ${scheme} theme: ${JSON.stringify(c)}`);
  }
  await page.emulateMedia({ colorScheme: 'dark' });
  await shoot('dot');
  await more.click();
  const item = page.getByRole('menu').getByRole('menuitem').filter({ hasText: 'Preview' });
  assert.match(await item.innerText(), /New suggestion/);
  await shoot('more');
  await checkA11y(page, { include: '[role=menu]', label: 'More with a new preview suggestion', themes: ['dark', 'light'] });
  await page.keyboard.press('Escape');
  console.log('ok   its Preview item says "New suggestion"');

  // t-10944: the agent's own pane says it in one line, still unseen, with Preview; nothing opens by itself.
  await page.goto(agentUrl);
  const line = page.locator('[data-preview-notice]');
  await line.waitFor();
  assert.match(await line.getAttribute('title'), new RegExp(`Started a server on port ${port}\\b`));
  assert.equal(await page.locator('iframe').count(), 0, 'the line opens nothing by itself');
  await shoot('line');
  await checkA11y(page, { include: '[data-preview-notice]', label: "the agent's preview line", themes: ['dark', 'light'] });
  await line.click();
  // The line goes once the pane showed the suggestion; a keyboard's focus goes on to the Preview pane, not out of the page.
  await line.waitFor({ state: 'detached' });
  await page.waitForFunction(() => !!document.activeElement?.closest('[id^="pane-"]')?.querySelector('.preview-pane'), null, { timeout: 5000 });
  console.log(`ok   the agent's pane says it started a server on port ${port}; its Preview brings the Preview pane`);
  const pane = page;
  // The cards of "Suggested apps" (the open previews are listed in rows of the same look above them).
  const suggested = pane.getByRole('list', { name: 'Suggested apps' }).locator('.preview-suggestion');

  // The node looks every 5 s (at most 60 s apart on a busy machine); the card arrives without anything asked of the agent.
  const card = suggested.filter({ hasText: `started a server on port ${port}` });
  await card.waitFor();
  await page.getByRole('button', { name: 'More', exact: true }).waitFor();
  assert.equal(await page.locator('[data-preview-unseen]').count(), 0, 'the dot goes once the pane shows the card');
  await line.waitFor({ state: 'detached' });
  console.log("ok   the agent's line goes once the pane shows the card");
  assert.equal(await pane.locator('iframe').count(), 0, 'nothing opens by itself');
  console.log(`ok   the card says the agent started a server on port ${port}: "${(await card.innerText()).replace(/\s+/g, ' ')}"`);
  await shoot('card');
  await checkA11y(page, { include: '[aria-label="Suggested apps"]', label: 'a suggested app card', themes: ['dark', 'light'] });
  // On a phone the Preview is a screen of its own.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${origin}/#/preview`);
  await page.getByText(`started a server on port ${port}`).waitFor();
  await shoot('card-phone');
  await page.setViewportSize({ width: 1440, height: 900 });
  // Seen stays seen in this window (the hash changed, the page did not load again): More ⋯ has no dot and leads back to the card.
  await page.goto(`${origin}/#/`);
  await page.getByRole('button', { name: 'More', exact: true }).click();
  await page.getByRole('menu').getByRole('menuitem').filter({ hasText: 'Preview' }).click();
  await card.waitFor();

  await card.getByRole('button', { name: 'Open', exact: true }).click();
  const frame = pane.frameLocator('iframe');
  await frame.locator('#mark').waitFor({ timeout: 30_000 });
  assert.equal(await frame.locator('#mark').innerText(), MARK);
  console.log("ok   Open shows the agent's page in the pane, through the hub");

  await pane.getByRole('button', { name: 'Switch app' }).click();
  await card.getByRole('button', { name: 'View', exact: true }).waitFor();
  assert.equal(await suggested.filter({ hasText: `port ${port}` }).count(), 1, 'one card for the machine and port');
  await card.getByRole('button', { name: new RegExp(`^Dismiss the suggestion for port ${port} on `) }).click();
  await card.waitFor({ state: 'detached' });
  console.log('ok   Dismiss hides the card; the open preview stays listed');
  await pane.getByRole('button', { name: 'View', exact: true }).waitFor();

  // Two more rounds of the node's look (5 s each): another program's server is never suggested.
  await page.waitForTimeout(11_000);
  assert.equal(await pane.getByText(`port ${otherPort}`).count(), 0, "another program's port is never suggested");
  console.log(`ok   another program's server (port ${otherPort}) is never suggested`);

  // t-12092: servers of the agent that each listen for less than the wait between the node's looks (as a test run's do) are never
  // suggested: no line in the agent's pane, no dot on More, while five of them come and go over four looks. The node's look has no
  // setting to shorten it, so this step waits the 20 s it takes.
  await page.goto(agentUrl);
  await page.waitForURL(/#\/agent\//);
  await page.locator('button[aria-label^="Actions for"]').click();
  await page.locator('[role=menuitem][data-label="System prompt"]').waitFor();
  await page.keyboard.press('Escape');
  writeFileSync(blink, '');
  const blinkEnd = Date.now() + 21_000;
  while (Date.now() < blinkEnd) {
    const lines = await page.locator('[data-preview-notice]').allInnerTexts();
    assert.deepEqual(lines, [], `a short-lived server was suggested: ${lines.join(' | ')}`);
    assert.equal(await page.locator('[data-preview-unseen]').count(), 0, 'More got a dot for a short-lived server');
    await page.waitForTimeout(250);
  }
  const short = readFileSync(blinked, 'utf8').trim().split('\n');
  assert.ok(short.length >= 4, `the agent's short servers ran: ${short.join(',')}`);
  console.log(`ok   ${short.length} servers that each listened 3 s (ports ${short.join(', ')}) were never suggested`);

  // ADR-0088 Amendment B (preview.suggest_gone.v1): the agent starts a second server, its card comes; the server stops listening (the
  // agent runs on), and the card goes by itself, within a few of the node's looks (5 s each).
  const port2 = await freePort();
  writeFileSync(up, String(port2));
  const card2 = suggested.filter({ hasText: `started a server on port ${port2}` });
  await page.goto(`${origin}/#/`);
  await page.getByRole('button', { name: 'More', exact: true }).click();
  await page.getByRole('menu').getByRole('menuitem').filter({ hasText: 'Preview' }).click();
  await card2.waitFor({ timeout: 45_000 });
  console.log(`ok   a second server (port ${port2}) is suggested`);
  writeFileSync(down, '');
  await card2.waitFor({ state: 'detached', timeout: 45_000 });
  assert.equal(await suggested.filter({ hasText: `port ${port2}` }).count(), 0);
  console.log(`ok   the card of port ${port2} goes by itself when the server stops listening`);

  await page.goto(`${origin}/#/`);
  assert.deepEqual(errors, []);
  console.log("PASS: the node's own suggestion shows as a card that opens only when pressed and can be dismissed.");
} catch (e) {
  if (stack) console.error(`window: ${(await stack.page.locator('body').innerText().catch(() => '')).replace(/\s+/g, ' ').slice(-1500)}`);
  throw e;
} finally {
  await stack?.close();
  other.close();
}

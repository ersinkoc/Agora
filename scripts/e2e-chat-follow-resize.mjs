// #1060: a window or pane resize must not make a chat log stop following its newest entry. The component gallery draws chat logs that
// follow their newest entry; their boxes are made as tall as the window, the window is shrunk and restored (as a full-page screenshot
// does: 900 -> 1 -> 900) and the boxes are resized, and every log must still be at its bottom with no "Jump to latest". A scroll up by the
// reader, and going to a file's change, must still leave the bottom.
//
//   cd apps/web && npm ci && npm run build
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-chat-follow-resize.mjs
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { existsSync, readFileSync } from 'node:fs';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { engine, launch } from './e2e-engine.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const dist = join(root, 'apps/web/dist');
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm' };

const server = createServer((req, res) => {
  const path = join(dist, !req.url || req.url === '/' ? 'index.html' : req.url.split('?')[0]);
  if (!existsSync(path)) { res.writeHead(404).end(); return; }
  res.writeHead(200, { 'content-type': types[extname(path)] ?? 'application/octet-stream' }).end(readFileSync(path));
}).listen(0, '127.0.0.1');
await new Promise((r) => server.once('listening', r));
const base = `http://127.0.0.1:${server.address().port}/`;

const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
const failures = [];
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failures.push(what); };
try {
  const width = 1280;
  const page = await (await browser.newContext({ viewport: { width, height: 900 }, reducedMotion: 'reduce' })).newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await page.goto(`${base}#/gallery`);
  await page.waitForSelector('.gallery [role=log]');
  await page.waitForTimeout(500);
  // Every chat log: how far its scroll offset is from its bottom.
  const gaps = () => page.$$eval('[role=log]', (logs) => logs.map((l) => Math.round(l.scrollHeight - l.scrollTop - l.clientHeight)));
  // Which logs show their "Jump to latest" pill (it sits beside the log, in the same box).
  const pills = () => page.$$eval('[role=log]', (logs) => logs.map((l) => [...l.parentElement.querySelectorAll(':scope > button')].some((b) => /^Jump to latest/.test(b.textContent ?? ''))));
  const jumps = async () => (await pills()).filter(Boolean).length;
  const firstPill = async () => (await pills())[0];
  const settle = () => page.waitForTimeout(300);

  const logs = (await gaps()).length;
  check(logs >= 2, `the gallery draws chat logs (${logs})`);
  check((await gaps()).every((g) => g <= 1), `every log starts at its bottom (${await gaps()})`);
  check((await jumps()) === 0, 'no "Jump to latest" at the start');
  // The attention dialog over the gallery would take the pointer: put it away.
  await page.keyboard.press('Escape');
  await settle();

  const atBottomEverywhere = async (what) => {
    const g = await gaps();
    check(g.every((x) => x <= 1), `${what}: every log is at its bottom (${g})`);
    check((await jumps()) === 0, `${what}: no "Jump to latest"`);
  };

  // A full-page screenshot resizes the window under the page (900 -> 1 -> 900, #1059); found under load (`taskset -c 0`). WebKit takes
  // no screenshot taller than 32767 px, which the gallery is, so there the same resize is made by hand.
  if (engine === 'webkit') {
    await page.setViewportSize({ width, height: 1 });
    await settle();
    await page.setViewportSize({ width, height: 900 });
  } else {
    await page.screenshot({ fullPage: true });
  }
  await settle();
  await atBottomEverywhere('after a full-page screenshot');

  // The gallery's logs have fixed heights; in the app a log fills its pane, which follows the window. Give every log's box a height that
  // follows the window, then shrink and restore the window (a full-page screenshot does 900 -> 1 -> 900).
  await page.$$eval('[role=log]', (ls) => ls.forEach((l) => { l.parentElement.parentElement.parentElement.style.height = 'calc(100vh - 100px)'; }));
  await settle();
  await atBottomEverywhere('logs as tall as the window');
  for (const height of [1, 400, 120]) {
    await page.setViewportSize({ width, height });
    await settle();
    await page.setViewportSize({ width, height: 900 });
    await settle();
    await atBottomEverywhere(`after the window went to ${height} px and back`);
  }

  // A width change: the content reflows, so only its height changes.
  await page.setViewportSize({ width: 700, height: 900 });
  await settle();
  await atBottomEverywhere('with a narrower window');
  await page.setViewportSize({ width, height: 900 });
  await settle();
  await atBottomEverywhere('with the window wide again');

  // A pane resize: a log grows (the browser clamps its offset), then shrinks below where it was, and is restored.
  for (const [i, h] of [['grows', 'calc(100vh + 100px)'], ['shrinks', 'calc(100vh - 400px)'], ['is restored', 'calc(100vh - 100px)']]) {
    await page.$$eval('[role=log]', (ls, h) => ls.forEach((l) => { l.parentElement.parentElement.parentElement.style.height = h; }), h);
    await settle();
    await atBottomEverywhere(`after each log ${i}`);
  }

  // The reader scrolls the first log up with the wheel: it stops following and offers "Jump to latest", and a resize leaves them there.
  const first = page.locator('[role=log]').first();
  await first.scrollIntoViewIfNeeded();
  await first.hover();
  await page.mouse.wheel(0, -600);
  await settle();
  const up = (await gaps())[0];
  check(up > 64, `a scroll up by the reader leaves the bottom (${up})`);
  check((await firstPill()) && (await jumps()) === 1, 'a scroll up by the reader shows "Jump to latest" on that log only');
  await page.setViewportSize({ width, height: 600 });
  await settle();
  check((await gaps())[0] > 64 && (await firstPill()), `a resize after the reader scrolled up does not pull them back (${(await gaps())[0]})`);
  await page.setViewportSize({ width, height: 900 });
  await settle();
  await first.locator('xpath=..').getByRole('button', { name: /^Jump to latest/ }).click();
  await settle();
  await atBottomEverywhere('after "Jump to latest"');

  // "Files changed" takes the reader to a file's change above: the log stays there, not pulled back to the bottom.
  await first.getByRole('button', { name: 'auth.rs', exact: true }).first().click();
  await settle();
  const went = (await gaps())[0];
  check(went > 64, `going to a file's change leaves the log at that change (${went} px above the bottom)`);
  check(await firstPill(), 'going to a file\'s change shows "Jump to latest"');
  // Back to the gallery's own heights (one more pane resize for the logs that follow).
  await page.$$eval('[role=log]', (ls) => ls.forEach((l) => { l.parentElement.parentElement.parentElement.style.height = ''; }));
  await settle();
  const back = await gaps();
  check(back.slice(1).every((x) => x <= 1), `the logs that follow are at their bottom at the gallery's heights (${back})`);

  // The reader opens a fold in the last screen of a log that follows (the first after the one taken off its tail above; ADR-0138 shows a
  // failed call's output open, so the rich demo's last screen can hold no closed fold): the fold stays under the pointer (the log is not
  // pinned back to its bottom), and the log leaves the tail with "Jump to latest".
  const found = await page.evaluate(() => {
    const logs = [...document.querySelectorAll('[role=log]')];
    for (let i = 1; i < logs.length; i++) {
      const l = logs[i];
      const box = l.getBoundingClientRect();
      const shown = [...l.querySelectorAll('details:not([open]) > summary')].filter((x) => { const r = x.getBoundingClientRect(); return x.checkVisibility() && r.top >= box.top && r.bottom <= box.bottom; });
      const summary = shown[shown.length - 1];
      if (!summary) continue;
      summary.setAttribute('data-e2e-fold', '');
      return { at: i, fold: Math.round(summary.getBoundingClientRect().top - box.top) };
    }
    return undefined;
  });
  check(found !== undefined, 'a log that follows shows a closed fold in its last screen');
  if (found !== undefined) {
    const { at, fold } = found;
    await page.locator('[data-e2e-fold]').click();
    await settle();
    const moved = await page.evaluate((i) => { const l = document.querySelectorAll('[role=log]')[i]; return Math.round(document.querySelector('[data-e2e-fold]').getBoundingClientRect().top - l.getBoundingClientRect().top); }, at);
    check(moved === fold, `an opened fold stays where the reader clicked it (${fold} -> ${moved} px from the log's top)`);
    check((await pills())[at] === ((await gaps())[at] > 64), `the log offers "Jump to latest" exactly when the fold took it off its bottom (${(await gaps())[at]} px)`);
  }
  check(errors.length === 0, `no page errors (${errors.join('; ')})`);
} finally {
  await browser.close();
  server.close();
}
if (failures.length) { console.log(`${failures.length} failed`); process.exit(1); }
console.log('all passed');

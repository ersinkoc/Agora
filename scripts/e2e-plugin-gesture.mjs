// The gesture proof of ADR-0114 Amendment B (build step 1, B3), in a real Chromium or WebKit (the engine of the desktop app's webview
// on macOS and Linux; WebView2 on Windows is Chromium). A plugin action is taken only during the person's turn with its frame, judged
// from what the window observes: the frame in use, focused and on screen, and the window's own `navigator.userActivation.isActive`.
// That rests on two facts of the engine, proven here with the hub's real frame policy (`sandbox allow-scripts`, so the frame's origin
// is opaque):
//
//   1. a click or a key inside the opaque frame gives the window (its ancestor) transient activation;
//   2. a message the frame sends from a timer, with no input, finds none.
//
// It also shows why activation alone is not enough: a click elsewhere in the window gives the window activation while the frame is
// inert and unfocused, so the window must check that the frame is in use and has the focus too. And it prints how long activation
// lasts in this engine (B3's residual).
//
// Nothing here calls `page.evaluate`: Playwright runs it as a user gesture in Chromium, which would give the window activation of its
// own. Nor a locator's `click()`: its checks before the click run script in the page the same way (in Chrome 158 on macOS the window
// had activation 2 ms before the click's `pointerdown`, so check 5 saw the frame still in use). The window's observations come out
// through the console, and every input is real (mouse and keyboard through the engine, at places read before).
//
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-plugin-gesture.mjs [--engine chromium|webkit] [--cdp <url>]
//
// `--cdp http://127.0.0.1:<port>` runs the same checks in a Chromium-based webview that is already running instead of a browser it
// launches: the desktop app's WebView2 on Windows, started with WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<port>
// (docs/ux/plugins.md). Its first page is taken over and left on the test page; the app is not closed.
//
// Needs a Chromium (CHROME=<path>, default: Playwright's cache) or Playwright's WebKit (WEBKIT=<path>, default: Playwright's cache).
// Starts one local server on 127.0.0.1; changes nothing else.
import { launchWebKit } from './webkit-home.mjs';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { hubHeaders, PLUGIN_FRAME_PATH } from './hub-headers.mjs';

const engineArg = process.argv.indexOf('--engine');
const engine = engineArg > 0 ? process.argv[engineArg + 1] : 'chromium';
if (!['chromium', 'webkit'].includes(engine)) throw new Error(`--engine chromium|webkit, not ${engine}`);
const cdpArg = process.argv.indexOf('--cdp');
const cdp = cdpArg > 0 ? process.argv[cdpArg + 1] : undefined;
if (cdp && engine !== 'chromium') throw new Error('--cdp needs the chromium engine');
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const chromiumOptions = { executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox'] };

console.log(`engine: ${engine}`);

// The window: a box holding the frame, inert until the person clicks into it (as PluginFrame.tsx), and a button elsewhere that makes it
// inert again. Every message from the frame is logged with what the window itself sees at that moment.
const windowPage = `<!doctype html><meta charset="utf-8"><title>window</title>
<style>body{margin:0;font:14px sans-serif} #box{width:600px;height:300px;border:1px solid #888} iframe{width:100%;height:100%;border:0}
#elsewhere{margin:20px;width:200px;height:60px}</style>
<div id="box"><iframe id="frame" src="${PLUGIN_FRAME_PATH}" sandbox="allow-scripts" inert></iframe></div>
<button id="elsewhere">elsewhere</button>
<script src="/window.js"></script>`;
const windowScript = `
const frame = document.getElementById('frame');
const box = document.getElementById('box');
const start = performance.now();
const say = (o) => console.log('G ' + JSON.stringify(o));
say({ what: 'has-user-activation', value: 'userActivation' in navigator });
window.addEventListener('message', (e) => {
  if (e.source !== frame.contentWindow) return;
  say({
    what: String(e.data && e.data.what),
    active: navigator.userActivation ? navigator.userActivation.isActive : null,
    focused: document.activeElement === frame,
    inert: frame.inert,
    hidden: document.hidden,
    t: Math.round(performance.now() - start),
  });
});
box.addEventListener('pointerdown', () => { if (frame.inert) { frame.inert = false; setTimeout(() => frame.focus(), 0); } });
window.addEventListener('pointerdown', (e) => { if (!box.contains(e.target)) frame.inert = true; }, true);
`;
// The frame page: the plugin's side. It ticks on a timer all the time (never on input), and says when it saw a click or a key.
const framePage = `<!doctype html><meta charset="utf-8"><title>frame</title><body style="margin:0;height:100vh;background:#eef">
<script src="/gesture-frame.js"></script>`;
const frameScript = `
setInterval(() => parent.postMessage({ what: 'tick' }, '*'), 100);
addEventListener('click', () => parent.postMessage({ what: 'click' }, '*'));
addEventListener('keydown', (e) => parent.postMessage({ what: 'key' }, '*'));
`;

const files = {
  '/': ['text/html', windowPage],
  '/window.js': ['text/javascript', windowScript],
  [PLUGIN_FRAME_PATH]: ['text/html', framePage],
  '/gesture-frame.js': ['text/javascript', frameScript],
};
const server = createServer((req, res) => {
  const url = (req.url ?? '/').split('?')[0];
  const f = files[url];
  if (!f) { res.writeHead(404).end(); return; }
  // The window's own page gets no policy here (its script is a plain file either way); the frame page gets the hub's exact one.
  const headers = url === PLUGIN_FRAME_PATH ? hubHeaders(url, true, req.headers.host) : {};
  res.writeHead(200, { ...headers, 'content-type': f[0] }).end(f[1]);
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const base = `http://127.0.0.1:${server.address().port}`;
// As served: the hub's frame policy with this page's own origin beside 'self'.
console.log(`frame page policy: ${hubHeaders(PLUGIN_FRAME_PATH, true, new URL(base).host)['content-security-policy']}`);

const failures = [];
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failures.push(what); };

const browser = cdp ? await pw.chromium.connectOverCDP(cdp)
  : engine === 'webkit' ? await launchWebKit(pw) : await pw.chromium.launch(chromiumOptions);
console.log(`browser: ${browser.version()}${cdp ? ` (attached over CDP at ${cdp})` : ''}`);
try {
  // Attached, the webview's own page (its size is the window's); launched, a page of the test's own.
  const page = cdp ? browser.contexts()[0].pages()[0] : await browser.newPage({ viewport: { width: 900, height: 500 } });
  const log = [];
  let hasActivation;
  page.on('console', (m) => {
    const text = m.text();
    if (!text.startsWith('G ')) return;
    const o = JSON.parse(text.slice(2));
    if (o.what === 'has-user-activation') hasActivation = o.value;
    else log.push(o);
  });
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const since = (n) => log.slice(n);
  const ticks = (entries) => entries.filter((e) => e.what === 'tick');
  // Waits until a tick after `n` finds no activation (the last input's activation has run out); returns that tick, or undefined.
  const waitQuiet = async (n, limitMs = 20_000) => {
    const end = Date.now() + limitMs;
    while (Date.now() < end) {
      const quiet = ticks(since(n)).find((e) => e.active === false);
      if (quiet) return quiet;
      await sleep(50);
    }
    return undefined;
  };
  // The first entry after `n` of this kind that `ok` accepts (a tick logged while a click is still on its way is passed over).
  const waitFor = async (what, n, limitMs = 5000, ok = () => true) => {
    const end = Date.now() + limitMs;
    while (Date.now() < end) {
      const hit = since(n).find((e) => e.what === what && ok(e));
      if (hit) return hit;
      await sleep(20);
    }
    return undefined;
  };

  await page.goto(`${base}/`);
  await sleep(1500);
  check(hasActivation === true, `the window has navigator.userActivation (${hasActivation})`);

  // 1. No input yet: every message the frame sent from its timer finds no activation.
  const before = ticks(log);
  check(before.length >= 5 && before.every((e) => e.active === false), `timer messages before any input find no activation (${before.length} ticks)`);

  // 2. The click that puts the frame in use lands on the window's box (the frame is inert), so the window has activation of its own.
  const box = await page.locator('#box').boundingBox();
  const elsewhere = await page.locator('#elsewhere').boundingBox();
  const x = box.x + box.width / 2;
  const y = box.y + box.height / 2;
  let n = log.length;
  const clickedAt = Date.now();
  await page.mouse.click(x, y);
  // The box's own handler makes the frame not inert (WebKit may log a tick with the activation a moment before it ran).
  const firstTick = await waitFor('tick', n, 5000, (e) => e.active && !e.inert);
  check(!!firstTick, 'the click that puts the frame in use gives the window activation, and the frame is no longer inert');
  const quiet1 = await waitQuiet(n);
  check(!!quiet1, 'that activation runs out with no further input');
  const lasting = quiet1 ? Date.now() - clickedAt : undefined;
  console.log(`     activation lasted about ${lasting} ms in ${engine} (B3's residual)`);
  const active1 = ticks(since(n)).filter((e) => e.active);
  // The window focuses the frame just after the click (as PluginFrame does, after the click's own default focus).
  check(active1.length > 0 && active1.some((e) => e.focused) && active1[active1.length - 1].focused, 'while it lasted, the frame took the window\'s focus and kept it');

  // 3. The proof: a click inside the opaque frame (in use now) gives the window activation, seen in the handler of the frame's message.
  n = log.length;
  await page.mouse.click(x, y);
  const click = await waitFor('click', n);
  check(!!click, 'the frame saw the click');
  check(click?.active === true, `a click inside the opaque frame gives the window activation (active=${click?.active})`);
  check(click?.focused === true && click?.inert === false, 'and the frame is in use and focused');
  check(!!(await waitQuiet(n)), 'it runs out again');

  // 4. A key inside the frame gives it too.
  n = log.length;
  await page.keyboard.press('a');
  const key = await waitFor('key', n);
  check(!!key, 'the frame saw the key');
  check(key?.active === true, `a key inside the opaque frame gives the window activation (active=${key?.active})`);
  check(!!(await waitQuiet(n)), 'it runs out again');

  // 5. A click elsewhere in the window: the window has activation, but the frame is inert and unfocused, so activation alone must never
  // count as the frame's turn.
  n = log.length;
  await page.mouse.click(elsewhere.x + elsewhere.width / 2, elsewhere.y + elsewhere.height / 2);
  const after = await waitFor('tick', n, 5000, (e) => e.active);
  check(after?.active === true && after.inert === true && after.focused === false,
    'a click elsewhere gives the window activation while the frame is inert and unfocused (so the window checks both)');
  const quiet5 = await waitQuiet(n);
  check(!!quiet5, 'it runs out again');

  // 6. And then, with no input, the timer finds none again, for a while.
  n = log.length;
  await sleep(1500);
  const late = ticks(since(n));
  check(late.length >= 5 && late.every((e) => e.active === false), `timer messages with no input find no activation (${late.length} ticks)`);
} finally {
  // Attached over CDP, closing the browser would close the webview, and with it the app: the script only lets go (it exits below).
  if (!cdp) await browser.close();
  server.close();
}

if (failures.length) {
  console.log(`\n${failures.length} failed in ${engine}`);
  process.exit(1);
}
console.log(`\nall passed in ${engine}`);
// The CDP connection would keep the process alive.
if (cdp) process.exit(0);

// Measures the follow-up "a click soon after a plugin frame stops being inert can be lost" (t-2754): in the real window, in a real
// Chromium or WebKit, under the hub's headers (scripts/hub-headers.mjs). A development plugin's panel fills the window's one pane. Each
// trial puts the frame out of use (a click on the window's own status bar), waits, clicks into the frame (the window puts it in use),
// waits GAP ms and clicks the plugin's page once more. The plugin says on its console each click it got; a trial whose second click
// never reached it within 1 s is a loss. No click is sent again, and nothing queries the page between the two clicks. A trial counts only
// when it tested the second click: the window saw the first click's pointerdown land on its own box (the frame was out of use), and the
// plugin got at most one click (a first click that reached it would pass without testing anything); any other trial is reported invalid.
// The time between the two clicks is measured from here and printed (a timer adds its own delay).
//
// The window's own capture listener (installed before the page loads, never called from the test) logs where each pointerdown and click
// landed in the window's document, so a lost click can be told apart: did it reach the iframe element in the window, or something else?
//
//   (cd apps/web && npm ci && npm run gen && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-plugin-second-click.mjs [--engine chromium|webkit] [--trials 60]
//     [--gap 150] [--cpu 1] [--css '<rules>']  (--cpu N slows the window's CPU N times, Chromium only; --css adds a style sheet to the
//     window, to try a candidate or turn its animations off: '*,*::before,*::after{animation:none!important;transition:none!important}')
//
// Starts one local server on 127.0.0.1; changes nothing else. Exits 1 when any trial lost its click.
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { existsSync, readFileSync } from 'node:fs';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { hubBody, hubHeaders } from './hub-headers.mjs';
import { chooseFrame } from './e2e-frame.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const dist = process.env.AGORA_WEB_DIST ?? join(root, 'apps/web/dist');
const arg = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const engine = arg('engine', 'chromium');
const trials = Number(arg('trials', '60'));
const gap = Number(arg('gap', '150'));
const cpu = Number(arg('cpu', '1'));
const css = arg('css', '');
if (!['chromium', 'webkit'].includes(engine)) throw new Error(`--engine chromium|webkit, not ${engine}`);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const launchOptions = engine === 'webkit'
  ? (process.env.WEBKIT ? { executablePath: process.env.WEBKIT } : {})
  : { executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox'] };
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.svg': 'image/svg+xml', '.png': 'image/png' };
if (!existsSync(join(dist, 'index.html'))) throw new Error('build apps/web first (npm run gen && npm run build)');

const hub = createServer((req, res) => {
  const url = (req.url ?? '/').split('?')[0];
  if (url.startsWith('/api/')) { res.writeHead(200, { ...hubHeaders(url, true, req.headers.host), 'content-type': 'application/json' }).end('{}'); return; }
  let file = join(dist, url === '/' ? 'index.html' : url);
  if (!existsSync(file) && !extname(url)) file = join(dist, 'index.html');
  if (!existsSync(file)) { res.writeHead(404, hubHeaders(url, false)).end(); return; }
  res.writeHead(200, { ...hubHeaders(url, true, req.headers.host), 'content-type': types[extname(file)] ?? 'application/octet-stream' }).end(hubBody(url, readFileSync(file), req.headers.host));
}).listen(0, '127.0.0.1');
hub.on('upgrade', (_req, sock) => sock.destroy());
await new Promise((r) => (hub.listening ? r() : hub.once('listening', r)));
const HUB = `http://127.0.0.1:${hub.address().port}`;

// The plugin: a full-page button; every click it gets goes to the console with its count.
const entry = `
document.body.style.cssText = 'margin:0;height:100vh;background:#123';
var n = 0;
addEventListener('pointerdown', function () { console.log('agora-e2e-down ' + (n + 1)); });
addEventListener('click', function () { n++; console.log('agora-e2e-click ' + n); });
`;
const sha = (s) => createHash('sha256').update(s).digest('hex');
const manifest = { id: 'clicks', name: 'Clicks', version: '1.0.0', author: 'e2e', licence: 'MIT', min_agora: '0.1.0', panels: [{ id: 'main', kind: 'global' }], capabilities: [], entry: 'panel.js', files: { 'panel.js': sha(entry) } };
const text = JSON.stringify({ 'agora-plugin-bundle': 1, files: { 'agora-plugin.json': Buffer.from(JSON.stringify(manifest)).toString('base64'), 'panel.js': Buffer.from(entry).toString('base64') } });
const storage = {
  'agora.plugins.dev.v1': JSON.stringify([{ text }]),
  'agora.plugins.grants.v1': JSON.stringify({ clicks: { version: '1.0.0', seen: [], granted: [] } }),
  'agora.workspace.v1': JSON.stringify({ version: 1, layout: { version: 1, root: { type: 'pane', id: 'p1', panel: 'plugin.clicks.main' } }, focus: 'p1', touched: true }),
};

const browser = await pw[engine].launch(launchOptions);
console.log(`browser: ${engine} ${browser.version()}, ${trials} trials, second click ${gap} ms after the first${cpu > 1 ? `, CPU ${cpu}x slower` : ''}${css ? `, style ${css}` : ''}`);
let lost = 0;
let invalid = 0;
try {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: 'dark', locale: 'en-US' });
  await ctx.addInitScript((kv) => {
    if (window !== window.top) return;
    localStorage.setItem('agora.attention.mode', 'off');
    for (const [k, v] of Object.entries(kv)) localStorage.setItem(k, v);
    const where = (t) => (t instanceof Element ? `${t.tagName.toLowerCase()}${t.hasAttribute('data-plugin-frame') ? '[frame]' : ''}${t.hasAttribute('data-plugin-box') ? '[box]' : ''}${t.hasAttribute('inert') ? '[inert]' : ''}` : String(t));
    for (const type of ['pointerdown', 'click']) addEventListener(type, (e) => console.log(`agora-e2e-window ${type} ${where(e.target)}`), true);
  }, storage);
  // The frame AGORA_E2E_FRAME asks for (scripts/e2e-frame.mjs); the shell starts on Agents, where the plugin's pane is.
  await chooseFrame(ctx);
  const page = await ctx.newPage();
  if (cpu > 1 && engine === 'chromium') await (await ctx.newCDPSession(page)).send('Emulation.setCPUThrottlingRate', { rate: cpu });
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  let reached = 0;
  let window = [];
  page.on('console', (m) => {
    const text = m.text();
    const r = /^agora-e2e-click (\d+)$/.exec(text);
    if (r) reached = Number(r[1]);
    const w = /^agora-e2e-window (.*)$/.exec(text);
    if (w) window.push(w[1]);
  });
  await page.goto(`${HUB}/#/demo`);
  const frame = page.locator('iframe[data-plugin-frame="clicks"]').first();
  await frame.waitFor({ timeout: 15000 });
  if (css) await page.addStyleTag({ content: css });
  await page.waitForTimeout(1500);
  const box = await frame.boundingBox();
  const at = [box.x + box.width / 2, box.y + box.height / 2];
  const outside = [5, 790];
  const losses = [];
  const gaps = [];
  for (let trial = 1; trial <= trials; trial++) {
    await page.mouse.click(...outside); // the frame is out of use again
    await page.waitForTimeout(400);
    window = [];
    const before = reached;
    await page.mouse.click(...at); // into the frame: the window puts it in use
    const first = performance.now();
    await page.waitForTimeout(gap);
    const second = performance.now();
    await page.mouse.click(...at); // the plugin's click
    gaps.push(second - first);
    for (const end = Date.now() + 1000; Date.now() < end && reached <= before; await page.waitForTimeout(25));
    await page.waitForTimeout(100); // a click more than one would show here
    const saw = window.join(', ') || 'nothing';
    if (window[0] !== 'pointerdown div[box]' || reached > before + 1) { invalid++; losses.push(`trial ${trial}: INVALID, plugin got ${reached - before}, window saw ${saw}`); continue; }
    if (reached === before) { lost++; losses.push(`trial ${trial}: lost, window saw ${saw}`); }
  }
  gaps.sort((a, b) => a - b);
  const valid = trials - invalid;
  console.log(`lost ${lost} of ${valid} valid trials (${invalid} invalid); time between the clicks ${gaps[0].toFixed(0)}–${gaps[gaps.length - 1].toFixed(0)} ms, median ${gaps[Math.floor(gaps.length / 2)].toFixed(0)}`);
  for (const line of losses) console.log(`  ${line}`);
  if (errors.length) console.log(`page errors: ${errors.join(' | ')}`);
  await ctx.close();
} finally {
  await browser.close();
  hub.close();
}
process.exit(lost || invalid ? 1 : 0);

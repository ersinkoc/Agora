// End-to-end check of a plugin's actions (ADR-0114 Amendment B, P1: `pane.open`, and the refusals both actions share) in the real window,
// in a real Chromium or WebKit, under the headers the hub sends (scripts/hub-headers.mjs). A development plugin with two global panels
// is seeded with `pane.open` granted and `agent.focus` shown but not allowed, in a window whose one pane shows its first panel. Then:
//
//   - an action its frame sends from a timer, with no input, answers `no-gesture`;
//   - on a click inside the frame (in use), `open` is taken: a new pane beside it shows the plugin's other panel, the keyboard is on that
//     pane itself (not inside it), and the frame is inert again; a second `open` sent in the same click handler answers `no-gesture`;
//   - an action not allowed answers `not-granted`, and an id over its bound is refused by the loader with `too-long`, without the window
//     stopping the frame;
//   - with the frame still in use and focused, an action after the click's activation ran out (no input for 7 s) answers `no-gesture`;
//   - with a dialog of the window open, an action answers `busy` and nothing moves;
//   - `open` of a panel already shown brings that pane to the front and adds none;
//   - `prepare` of a slash command answers `bad-text`, and a window that cannot type to an agent (the demo, as a viewer's) prepares nothing;
//   - the plugin's command, run from the palette, lets the frame take one action without putting it in use;
//   - a desktop terminal link opens its declared panel, delivers only the matched text and pattern id, and leaves the frame inert.
//
// The plugin says what each call returned on its console; the test never calls `page.evaluate` before the timer case (Playwright runs it
// as a user gesture in Chromium).
//
//   (cd apps/web && npm ci && npm run gen && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-plugin-actions.mjs [--engine chromium|webkit]
//
// Starts one local server on 127.0.0.1; changes nothing else.
import { launchWebKit } from './webkit-home.mjs';
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { existsSync, readFileSync } from 'node:fs';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { hubBody, hubHeaders } from './hub-headers.mjs';
import { checkPluginTerminalLink } from './plugin-terminal-link.mjs';
import { chooseFrame } from './e2e-frame.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const dist = join(root, 'apps/web/dist');
const engineArg = process.argv.indexOf('--engine');
const engine = engineArg > 0 ? process.argv[engineArg + 1] : 'chromium';
if (!['chromium', 'webkit'].includes(engine)) throw new Error(`--engine chromium|webkit, not ${engine}`);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const chromiumOptions = { executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox'] };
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

// The plugin: each click inside its frame runs the next step; a timer tries once before any input. Every call's outcome goes to the console.
const entry = `
var say = function (step) { return function (v) { console.log('agora-e2e-act ' + step + ' ' + (v === null ? 'ok' : 'unexpected ' + JSON.stringify(v))); }; };
var why = function (step) { return function (e) { console.log('agora-e2e-act ' + step + ' ' + e.message); }; };
var run = function (step, p) { p.then(say(step), why(step)); };
document.body.style.cssText = 'margin:0;height:100vh;background:#123';
setTimeout(function () { run('timer', agora.open('side')); }, 700);
// B6: the person runs the plugin's command from the palette; the plugin opens its side panel in that command's turn.
agora.onCommand(function (id) { if (agora.panel === 'main' && id === 'go-side') run('command-open', agora.open('side')); });
var clicks = 0;
addEventListener('click', function () {
  clicks++;
  if (agora.panel !== 'main') return;
  console.log('agora-e2e-click ' + clicks);
  if (clicks === 1) { run('click-open', agora.open('side')); run('click-again', agora.open('side')); }
  if (clicks === 2) {
    run('not-granted', agora.focus('someone')); run('too-long', agora.open('x'.repeat(41)));
    // Still in use and focused (nothing was taken), but with no input for longer than the click's activation lasts.
    setTimeout(function () { run('expired', agora.open('side')); }, 7000);
  }
  if (clicks === 3) run('busy', agora.open('side'));
  if (clicks === 4) run('front', agora.open('side'));
  if (clicks === 5) agora.read('agents.read').then(function (r) {
    var id = r.agents[0] && r.agents[0].id;
    run('prepare-slash', agora.prepare(id, '/exit'));
    run('prepare-cannot-send', agora.prepare(id, 'Run the tests'));
  });
});
`;
const sha = (s) => createHash('sha256').update(s).digest('hex');
const caps = ['agents.read', 'pane.open', 'agent.focus', 'prompt.prepare', 'commands.add'];
const manifest = { id: 'acts', name: 'Acts', version: '1.0.0', author: 'e2e', licence: 'MIT', min_agora: '0.1.0', panels: [{ id: 'main', kind: 'global' }, { id: 'side', kind: 'global' }], capabilities: caps, commands: [{ id: 'go-side', name: 'Open the side view' }], entry: 'panel.js', files: { 'panel.js': sha(entry) } };
const text = JSON.stringify({ 'agora-plugin-bundle': 1, files: { 'agora-plugin.json': Buffer.from(JSON.stringify(manifest)).toString('base64'), 'panel.js': Buffer.from(entry).toString('base64') } });
const storage = {
  'agora.plugins.dev.v1': JSON.stringify([{ text }]),
  'agora.plugins.grants.v1': JSON.stringify({ acts: { version: '1.0.0', seen: caps, granted: ['agents.read', 'pane.open', 'prompt.prepare', 'commands.add'] } }),
  'agora.workspace.v1': JSON.stringify({ version: 1, layout: { version: 1, root: { type: 'pane', id: 'p1', panel: 'plugin.acts.main' } }, focus: 'p1', touched: true }),
};

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const browser = engine === 'webkit' ? await launchWebKit(pw) : await pw.chromium.launch(chromiumOptions);
console.log(`browser: ${engine} ${browser.version()}`);
try {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: 'dark', locale: 'en-US' });
  // In the window only: the plugin's frames are opaque and have no storage (the script runs in every frame).
  await ctx.addInitScript((kv) => { if (window !== window.top) return; localStorage.setItem('agora.attention.mode', 'off'); for (const [k, v] of Object.entries(kv)) localStorage.setItem(k, v); }, storage);
  await chooseFrame(ctx);
  const page = await ctx.newPage();
  const said = new Map();
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  page.on('console', (m) => { const r = /^agora-e2e-act (\S+) (.*)$/.exec(m.text()); if (r) said.set(r[1], r[2]); });
  // How many clicks the plugin's first panel got: each click below is done when the frame says it got it.
  let reached = 0;
  page.on('console', (m) => { const r = /^agora-e2e-click (\d+)$/.exec(m.text()); if (r) reached = Number(r[1]); });
  const heard = async (step, ms = 5000) => {
    for (const end = Date.now() + ms; Date.now() < end; await page.waitForTimeout(50)) if (said.has(step)) return said.get(step);
    return undefined;
  };
  const panes = () => page.locator('[data-pane]').evaluateAll((els) => els.map((e) => e.getAttribute('data-pane')));
  await page.goto(`${HUB}/#/demo`);
  const main = page.locator('iframe[data-plugin-frame="acts"]').first();
  await main.waitFor({ timeout: 15000 });

  check(await heard('timer') === 'no-gesture', `an action from a timer, with no input, answers no-gesture (${said.get('timer')})`);
  check((await panes()).length === 1, 'and nothing moved');

  // Into the frame: the first click puts it in use (it lands on the window's box), the second is the plugin's.
  // Where the frame is now (a split narrows it). An inert frame takes a first click to be in use; one still in use (no action was taken,
  // so its turn did not end) takes the plugin's click at once.
  // The plugin's click is done when its frame says it got it. Chromium, which runs the opaque frame in a process of its own, drops a
  // click that comes soon after the frame stopped being inert: on the Mac, 6 of 36 such clicks 150 ms after the first click never
  // reached the frame (and none came later), 0 of 36 after 500 ms; waiting for two animation frames instead did not help. A dropped
  // click is sent again, at most twice; one that never arrives fails the check.
  const clickFrame = async () => {
    const want = reached + 1;
    for (let tries = 1; tries <= 3; tries++) {
      const box = await main.boundingBox();
      const at = [box.x + box.width / 2, box.y + box.height / 2];
      if (await main.getAttribute('inert') !== null) { await page.mouse.click(...at); await page.waitForTimeout(150); }
      await page.mouse.click(...at);
      for (const end = Date.now() + 1000; Date.now() < end && reached < want; await page.waitForTimeout(25));
      if (reached >= want) return;
      console.log(`(click ${want} did not reach the plugin's frame; sent again)`);
    }
    check(false, `click ${want} reached the plugin's frame`);
  };
  await clickFrame();
  check(await heard('click-open') === 'ok', `on a click in the frame, open is taken (${said.get('click-open')})`);
  check(await heard('click-again') === 'no-gesture', `a second action from the same click answers no-gesture (${said.get('click-again')})`);
  await page.waitForTimeout(300);
  const after = await panes();
  check(after.length === 2, `a new pane beside it (${after.join(', ')})`);
  const side = page.locator('iframe[data-plugin-frame="acts"]').nth(1);
  check(await side.count() === 1, 'the new pane shows the plugin\'s other panel');
  const focus = await page.evaluate(() => ({ pane: document.activeElement?.getAttribute('data-pane') ?? null, tag: document.activeElement?.tagName }));
  check(!!focus.pane && focus.pane !== 'p1', `the keyboard is on that pane itself (${focus.tag} ${focus.pane})`);
  check(await main.evaluate((f) => f.inert), 'and the plugin\'s frame is inert again');

  await page.waitForTimeout(1200);
  await clickFrame();
  check(await heard('not-granted') === 'not-granted', `an action the person did not allow answers not-granted (${said.get('not-granted')})`);
  check(await heard('too-long') === 'too-long', `an id over its bound is refused by the loader (${said.get('too-long')})`);
  check(await page.locator('[data-plugin-stopped]').count() === 0, 'and the frame was not stopped');
  // The frame is still in use and has the keyboard (a refused action does not end the turn), but the click's activation has run out
  // (about five seconds in every engine) and no input came since: refused. Nothing runs script in the page before it answers, since
  // Playwright's evaluate is a user gesture in Chromium.
  check(await heard('expired', 10000) === 'no-gesture', `in use and focused, an action after the click's activation ran out answers no-gesture (${said.get('expired')})`);
  const still = await page.evaluate(() => ({ tag: document.activeElement?.tagName, inert: document.querySelector('iframe[data-plugin-frame="acts"]')?.inert }));
  check(still.tag === 'IFRAME' && still.inert === false, `and the frame was still in use with the keyboard (${still.tag}, inert ${still.inert})`);
  check((await panes()).length === 2, 'and nothing moved');

  // A dialog of the window is open (as a Review, a confirmation or the attention dialog would be): nothing moves.
  await page.waitForTimeout(1200);
  await page.evaluate(() => { const d = document.createElement('div'); d.setAttribute('role', 'dialog'); d.id = 'e2e-dialog'; d.textContent = 'a decision'; d.style.cssText = 'position:fixed;bottom:0;left:0;width:200px;height:40px;background:#444'; document.body.appendChild(d); });
  const before = await panes();
  await clickFrame();
  check(await heard('busy') === 'busy', `with a dialog open, an action answers busy (${said.get('busy')})`);
  check(JSON.stringify(await panes()) === JSON.stringify(before), 'and nothing moved');
  await page.evaluate(() => document.getElementById('e2e-dialog')?.remove());

  await page.waitForTimeout(1200);
  await clickFrame();
  check(await heard('front') === 'ok', `open of a panel already shown is taken (${said.get('front')})`);
  await page.waitForTimeout(300);
  check((await panes()).length === 2, 'and it brought that pane to the front, adding none');
  // A prepared prompt: a leading slash is refused before the window acts; and this window (the demo, with no hub) cannot type to an
  // agent, as a viewer's window cannot, so it prepares nothing.
  await page.waitForTimeout(1200);
  await clickFrame();
  check(await heard('prepare-slash') === 'bad-text', `a prepared slash command answers bad-text (${said.get('prepare-slash')})`);
  check(await heard('prepare-cannot-send') === 'unavailable', `a window that cannot type prepares nothing (${said.get('prepare-cannot-send')})`);
  // A command from the palette (B6): listed under Plugins with the plugin's name and marker; it lets the frame take one action within
  // 2 s without a click in it, and does not put the frame in use.
  await page.waitForTimeout(1200);
  await page.mouse.click(5, 790); // somewhere of the window's own: the frame is no longer in use
  await page.keyboard.press('Control+k');
  const row = page.locator('.palette__row', { hasText: 'Acts: Open the side view' });
  await row.waitFor({ timeout: 5000 });
  check(await row.locator('[data-plugin-mark]').count() === 1, 'the palette lists the plugin\'s command by its words with the Plugin marker');
  await row.click();
  check(await heard('command-open') === 'ok', `a command run from the palette lets the frame take one action (${said.get('command-open')})`);
  check(await main.getAttribute('inert') !== null, 'and the frame was not put in use');
  check(errors.length === 0, `no page errors (${errors.join(' | ')})`);
  await ctx.close();

  await checkPluginTerminalLink(browser, HUB, engine, check);
} finally {
  await browser.close();
  hub.close();
}
if (failed) { console.log(`\n${failed} failed in ${engine}`); process.exit(1); }
console.log(`\nall passed in ${engine}`);

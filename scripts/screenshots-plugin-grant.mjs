// The install screen of a plugin that asks to see and to do (ADR-0114 Amendment B, B1), in both schemes: what it can see, then what it
// can do, only right after the person clicks or types in its pane. The built web app's demo window (`#/demo`, no hub) is served under
// the hub's headers per path, and the file picker is stood in for. Screenshots: docs/screenshots/plugin-grant-actions-<scheme>.png.
//   cd apps/web && npm run build
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-plugin-grant.mjs [dist] [outdir]
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';
import { existsSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { hubHeaders } from './hub-headers.mjs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const dist = process.argv[2] ?? join(root, 'apps/web/dist');
const out = process.argv[3] ?? join(root, 'docs/screenshots');
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.svg': 'image/svg+xml' };

const entry = "agora.watch('agents.read', function () {});";
const sha = (s) => createHash('sha256').update(s).digest('hex');
const manifest = {
  id: 'agents-glance', name: 'Agents at a glance', version: '1.2.0', author: 'A. Author', licence: 'MIT', min_agora: '0.3.0',
  panels: [{ id: 'list', kind: 'global' }, { id: 'detail', kind: 'tool' }], capabilities: ['agents.read', 'pane.context', 'pane.open', 'agent.focus', 'commands.add'],
  commands: [{ id: 'refresh', name: 'Refresh the list' }, { id: 'busiest', name: 'Show the busiest agent' }],
  entry: 'panel.js', files: { 'panel.js': sha(entry) },
};
const pkg = JSON.stringify({ 'agora-plugin-bundle': 1, files: { 'agora-plugin.json': Buffer.from(JSON.stringify(manifest)).toString('base64'), 'panel.js': Buffer.from(entry).toString('base64') } });

const server = createServer((req, res) => {
  const url = (req.url ?? '/').split('?')[0];
  const path = join(dist, url === '/' ? 'index.html' : url);
  if (!existsSync(path)) { res.writeHead(404, hubHeaders(url, false)).end(); return; }
  res.writeHead(200, { ...hubHeaders(url, true, req.headers.host), 'content-type': types[extname(path)] ?? 'application/octet-stream' }).end(readFileSync(path));
}).listen(0, '127.0.0.1');
await new Promise((r) => server.once('listening', r));
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
try {
  for (const scheme of ['dark', 'light']) {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: scheme, locale: 'en-US' });
    await ctx.addInitScript((p) => {
      try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the default then */ }
      window.showOpenFilePicker = async () => [{ getFile: async () => new File([p], 'agents-glance.json', { type: 'application/json', lastModified: 1 }) }];
    }, pkg);
    const page = await ctx.newPage();
    await page.goto(`http://127.0.0.1:${server.address().port}/#/demo`);
    await page.waitForSelector('.ide');
    await page.keyboard.press('Control+k');
    await page.keyboard.type('Plugins');
    await page.keyboard.press('Enter');
    await page.waitForSelector('[data-plugins-dialog]');
    await page.getByRole('button', { name: 'Load from a file…' }).click();
    await page.waitForSelector('[data-plugin-grants-do]');
    check(await page.locator('[data-plugin-grants] input').count() === 2, `${scheme}: two things it can see`);
    check(await page.locator('[data-plugin-grants-do] input').count() === 3, `${scheme}: three things it can do, listed apart`);
    check((await page.locator('[data-plugin-commands]').textContent())?.includes('Refresh the list'), `${scheme}: its commands by name`);
    check(await page.locator('[data-plugin-grants-do] input:checked').count() === 0, `${scheme}: none allowed by default`);
    await page.waitForTimeout(300);
    const shot = join(out, `plugin-grant-actions-${scheme}.png`);
    await page.locator('[data-plugins-dialog]').screenshot({ path: shot });
    console.log(shot);
    await ctx.close();
  }
} finally {
  await browser.close();
  server.close();
}
if (failed) process.exit(1);

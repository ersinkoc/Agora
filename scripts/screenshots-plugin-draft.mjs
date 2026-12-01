// A plugin's prepared prompt in a chat agent's box (ADR-0114 Amendment B, B5), in both themes of the gallery (`#/gallery`): the box holds
// the text, the line above it names the plugin with the Plugin marker, Send is off until the person puts the keyboard in the box, and for
// an agent that acts without asking the line is in the risk colour.
// Screenshots: docs/screenshots/plugin-draft-{dark,light}.png and plugin-draft-risky-{dark,light}.png.
//   cd apps/web && npm run build
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-plugin-draft.mjs [dist] [outdir]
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
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, locale: 'en-US' });
  // The attention dialog stays shut, so nothing covers the boxes.
  await ctx.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the default then */ } });
  const page = await ctx.newPage();
  await page.goto(`http://127.0.0.1:${server.address().port}/#/gallery`);
  for (const theme of ['dark', 'light']) {
    for (const kind of ['plugin-draft', 'plugin-draft-risky']) {
      const box = page.locator(`.theme-panel[data-theme="${theme}"] [data-polish-chat="${kind}"]`);
      await box.waitFor({ timeout: 15000 });
      await box.scrollIntoViewIfNeeded();
      const line = box.locator('[data-plugin-draft]');
      check(await line.count() === 1, `${theme} ${kind}: the plugin's line is there`);
      check((await line.textContent())?.includes('Test helper'), `${theme} ${kind}: it names the plugin`);
      check(await box.locator('button[type=submit]').isDisabled(), `${theme} ${kind}: Send is off until the person comes to the box`);
      check((await line.getAttribute('data-risky') !== null) === (kind === 'plugin-draft-risky'), `${theme} ${kind}: the risk colour only for an agent that acts without asking`);
      const shot = join(out, `${kind}-${theme}.png`);
      await box.locator('form').screenshot({ path: shot });
      console.log(shot);
    }
  }
} finally {
  await browser.close();
  server.close();
}
if (failed) process.exit(1);

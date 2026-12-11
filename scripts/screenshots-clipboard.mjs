// t-6188: the Clipboard tab of the right sidebar, as the gallery (`#/gallery`) shows it, in both themes, at a desktop and a phone width:
// four copies newest first with where each came from, one masked as a secret, one sent, the row's button naming the terminal used last,
// the send switch and an item from another device (step 4); and the line that asks a device not in the shared clipboard to set it up.
// It checks the secret is not shown, the button names the pane, nothing scrolls sideways, and the text uses no internal words.
// Screenshots: docs/ux/screens/clipboard-tab-{dark,light}{,-narrow}.png and clipboard-setup-{dark,light}{,-narrow}.png.
//   cd apps/web && npm run build
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-clipboard.mjs [dist] [outdir]
import { createServer } from 'node:http';
import { existsSync, readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { hubHeaders } from './hub-headers.mjs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const dist = process.argv[2] ?? join(root, 'apps/web/dist');
const out = process.argv[3] ?? join(root, 'docs/ux/screens');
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
  for (const [width, suffix] of [[1280, ''], [390, '-narrow']]) {
    const ctx = await browser.newContext({ viewport: { width, height: 900 }, locale: 'en-US', hasTouch: width < 600 });
    await ctx.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the default then */ } });
    const page = await ctx.newPage();
    await page.goto(`http://127.0.0.1:${server.address().port}/#/gallery`);
    // The gallery's sticky bars would cover the top of a panel scrolled under them.
    await page.addStyleTag({ content: '.sticky { position: static !important; }' });
    for (const theme of ['dark', 'light']) {
      const box = page.locator(`.theme-panel[data-theme="${theme}"] [data-polish-clipboard]`);
      await box.waitFor({ timeout: 15000 });
      await box.scrollIntoViewIfNeeded();
      const rows = box.locator('[data-clipboard-item]');
      check(await rows.count() === 5, `${theme}${suffix}: four copies and one from another device`);
      const first = ((await rows.first().textContent()) ?? '').replace(/[\u2068\u2069]/g, '');
      check(first.includes('cargo test -p agora-node') && first.includes('laptop · claude · amber'), `${theme}${suffix}: newest first, with where it came from`);
      check(!((await box.textContent()) ?? '').includes('sk-ant'), `${theme}${suffix}: the secret is masked`);
      const paste = ((await rows.first().locator('[data-clipboard-paste]').textContent()) ?? '').replace(/[\u2068\u2069]/g, '');
      check(paste === 'Paste into claude · amber', `${theme}${suffix}: the button names the terminal used last`);
      const text = (await box.textContent()) ?? '';
      check(!/\b(grant|binding|mesh|node id|hub|refus\w*|target|registry)\b/i.test(text.replace('agora-node', '')), `${theme}${suffix}: no internal words`);
      check(await box.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix}: nothing scrolls sideways`);
      check(((await box.locator('[data-clipboard-send]').textContent()) ?? '').includes('Send my copies to my other devices'), `${theme}${suffix}: the send switch`);
      check(await box.locator('[data-clipboard-sent]').count() === 1, `${theme}${suffix}: one copy marked sent`);
      check(((await box.locator('[data-clipboard-shared]').textContent()) ?? '').includes('From your other devices'), `${theme}${suffix}: the other devices' items`);
      const shot = join(out, `clipboard-tab-${theme}${suffix}.png`);
      await box.screenshot({ path: shot });
      console.log(shot);
      const setup = page.locator(`.theme-panel[data-theme="${theme}"] [data-polish-clipboard-setup]`);
      await setup.scrollIntoViewIfNeeded();
      check(((await setup.locator('[data-clipboard-shared-line=setup]').textContent()) ?? '').includes('Copies made here stay in this window.'), `${theme}${suffix}: the set-up line`);
      check(await setup.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix}: the set-up line does not scroll sideways`);
      const setupShot = join(out, `clipboard-setup-${theme}${suffix}.png`);
      await setup.screenshot({ path: setupShot });
      console.log(setupShot);
    }
    await ctx.close();
  }
} finally {
  await browser.close();
  server.close();
}
if (failed) process.exit(1);

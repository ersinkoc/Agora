// ADR-0155 Amendment B (t-10723): the notice in Needs you of a give the leader made that waits for the owner's OK to type into the agent,
// as its owner sees it in the gallery (`#/gallery`), in both themes, at a desktop and a phone width; and one refused for a reason the window
// does not know. It checks the task, the agent and the machine are named, Allow typing is offered only for the first, nothing scrolls
// sideways, and the text uses no internal words.
// Screenshots: docs/ux/screens/give-refused-{dark,light}{,-narrow}.png.
//   cd apps/web && npm run build
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-give-refused.mjs [dist] [outdir]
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
    await page.addStyleTag({ content: '.sticky { position: static !important; }' });
    for (const theme of ['dark', 'light']) {
      const box = page.locator(`.theme-panel[data-theme="${theme}"] [data-polish-give-refused]`);
      await box.waitFor({ timeout: 15000 });
      await box.scrollIntoViewIfNeeded();
      const cards = box.locator('[data-give-refused]');
      check(await cards.count() === 2, `${theme}${suffix}: two notices`);
      const first = ((await cards.nth(0).textContent()) ?? '').replace(/[\u2068\u2069]/g, '');
      const second = ((await cards.nth(1).textContent()) ?? '').replace(/[\u2068\u2069]/g, '');
      check(first.includes('The leader could not give “Write the release notes” to claude · amber on build'), `${theme}${suffix}: names the task, agent and machine`);
      check(first.includes('build asks for your OK before anyone types into claude · amber.'), `${theme}${suffix}: says what the OK is for`);
      check(await cards.nth(0).locator('button', { hasText: 'Allow typing' }).count() === 1, `${theme}${suffix}: Allow typing on the first`);
      check(second.includes('The leader could not give a task to claude · amber on build') && second.includes('build did not take it.'), `${theme}${suffix}: an unknown refusal said plainly`);
      check(await cards.nth(1).locator('button', { hasText: 'Allow typing' }).count() === 0, `${theme}${suffix}: nothing offered for it`);
      check(!/\b(grant|binding|mesh|node|hub|refus\w*|dispatch|approval)\b/i.test(first + second), `${theme}${suffix}: no internal words`);
      check(await box.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix}: nothing scrolls sideways`);
      const shot = join(out, `give-refused-${theme}${suffix}.png`);
      await box.screenshot({ path: shot });
      console.log(shot);
    }
    await ctx.close();
  }
} finally {
  await browser.close();
  server.close();
}
if (failed) { console.error(`${failed} check(s) failed`); process.exit(1); }

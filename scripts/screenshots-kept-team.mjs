// ADR-0174: a machine that keeps a newer team of a shared project than your Agora states, as its owner sees it in the gallery
// (`#/gallery`), in both themes, at a desktop and a phone width: the line on the machine's row and on the project's Team tab, each with
// why, what to run there and a Copy button. It checks both versions are named, the command is the one `agora team reset-kept` takes,
// nothing scrolls sideways, and the text uses no internal words.
// Screenshots: docs/ux/screens/kept-team-machine-{dark,light}{,-narrow}.png and kept-team-tab-{dark,light}{,-narrow}.png.
//   cd apps/web && npm run build
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-kept-team.mjs [dist] [outdir]
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-team.mjs [dist] [outdir]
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
    // The phone's Team box is taller than 900 px: a shot of an element taller than the viewport comes out shifted, so the phone's is taller.
    const ctx = await browser.newContext({ viewport: { width, height: width < 600 ? 1600 : 900 }, locale: 'en-US', hasTouch: width < 600 });
    await ctx.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the default then */ } });
    const page = await ctx.newPage();
    await page.goto(`http://127.0.0.1:${server.address().port}/#/gallery`);
    // The gallery's sticky bars would cover the top of a panel scrolled under them.
    await page.addStyleTag({ content: '.sticky { position: static !important; }' });
    for (const theme of ['dark', 'light']) {
      for (const [part, name] of [['[data-polish-kept-machine]', 'machine'], ['[data-polish-kept-tab]', 'tab']]) {
        const box = page.locator(`.theme-panel[data-theme="${theme}"] ${part}`);
        await box.waitFor({ timeout: 15000 });
        await box.scrollIntoViewIfNeeded();
        const notice = box.locator(name === 'machine' ? '[data-kept-teams]' : '[data-team-kept]');
        const text = ((await notice.textContent()) ?? '').replace(/[⁨⁩]/g, '');
        check(text.includes(name === 'machine' ? 'Keeps a newer team of auth (version 12) than your Agora (9)' : 'build keeps a newer team (version 12) than your Agora (9)'),
          `${theme}${suffix} ${name}: names the project or machine and both versions`);
        check((await notice.locator('code').textContent()) === 'agora team reset-kept auth', `${theme}${suffix} ${name}: the command to copy`);
        const oneLine = await notice.locator('code').evaluate((el) => el.offsetHeight <= parseFloat(getComputedStyle(el).lineHeight) * 1.5 + 8);
        check(oneLine, `${theme}${suffix} ${name}: the command stays on one line`);
        check(await notice.locator('button', { hasText: 'Copy' }).count() === 1, `${theme}${suffix} ${name}: one Copy button`);
        check(!/\b(grant|binding|mesh|node|hub|run id|refus\w*|statement)\b/i.test(text), `${theme}${suffix} ${name}: no internal words`);
        check(await box.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix} ${name}: nothing scrolls sideways`);
        const shot = join(out, `kept-team-${name}-${theme}${suffix}.png`);
        await box.screenshot({ path: shot });
        console.log(shot);
      }
    }
    await ctx.close();
  }
} finally {
  await browser.close();
  server.close();
}
if (failed) process.exit(1);

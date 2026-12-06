// The Agora guide offered where the owner shares items with agents (ADR-0155 point 11, t-2126): Settings → Shared with agents on the
// gallery's demo data (#/gallery/settings), in both themes, at a desktop and a phone width. It checks that the row offers the guide,
// that nothing scrolls sideways, and that the text uses no internal words.
// Screenshots: docs/ux/screens/shared-guide-{dark,light}{,-narrow}.png. t-2983: then Team's guide section in the gallery (#/gallery), with an
// agent whose kind cannot load shared skills named and the line for the project's instruction file:
// docs/ux/screens/team-guide-no-skills-{dark,light}{,-narrow}.png.
//   cd apps/web && npm run build
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-agora-guide.mjs [dist] [outdir]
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
    for (const theme of ['dark', 'light']) {
      const ctx = await browser.newContext({ viewport: { width, height: 900 }, locale: 'en-US', colorScheme: theme, hasTouch: width < 600 });
      const page = await ctx.newPage();
      await page.goto(`http://127.0.0.1:${server.address().port}/#/gallery/settings`);
      // The page's sticky bars would cover the top of a card scrolled under them.
      const card = page.locator('#settings-shared');
      await card.waitFor({ timeout: 15000 });
      await page.evaluate(() => { for (const el of document.querySelectorAll('*')) { const p = getComputedStyle(el).position; if (p === 'sticky' || p === 'fixed') el.style.position = 'static'; } });
      const row = card.locator('[data-shared-guide]');
      await row.waitFor({ timeout: 15000 });
      check(await row.getAttribute('data-shared-guide') === 'none', `${theme}${suffix}: the guide is offered while it is not shared`);
      check((await row.locator('[data-shared-guide-share]').textContent())?.trim() === 'Share the Agora guide', `${theme}${suffix}: one button shares it`);
      check(!/\b(grant|binding|mesh|node|hub|skill\.md|agora-mesh)\b/i.test((await row.textContent()) ?? ''), `${theme}${suffix}: no internal words`);
      check(await card.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix}: nothing scrolls sideways`);
      await card.scrollIntoViewIfNeeded();
      const shot = join(out, `shared-guide-${theme}${suffix}.png`);
      await card.screenshot({ path: shot });
      console.log(shot);
      await ctx.close();
    }
  }
  for (const [width, suffix] of [[1280, ''], [390, '-narrow']]) {
    const ctx = await browser.newContext({ viewport: { width, height: 900 }, locale: 'en-US', hasTouch: width < 600 });
    await ctx.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the default then */ } });
    const page = await ctx.newPage();
    await page.goto(`http://127.0.0.1:${server.address().port}/#/gallery`);
    await page.addStyleTag({ content: '.sticky { position: static !important; }' });
    for (const theme of ['dark', 'light']) {
      const box = page.locator(`.theme-panel[data-theme="${theme}"] [data-polish-team-guide]`);
      const notes = box.locator('[data-team-guide-no-skills]');
      await notes.waitFor({ timeout: 15000 });
      await box.scrollIntoViewIfNeeded();
      const said = (await notes.locator('p').allTextContents()).join(' ');
      check(said.includes('wrongstack · amber') && said.includes('cannot load shared skills'), `${theme}${suffix}: the agent and why are named`);
      check((await notes.locator('code').textContent())?.includes('agora manual mesh') === true, `${theme}${suffix}: the line names the manual`);
      // The line to copy is a command by design; the words around it use no internal terms.
      check(!/\b(grant|binding|mesh|node|hub|skill\.md|agora-mesh)\b/i.test(said), `${theme}${suffix}: no internal words`);
      check(await box.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix}: nothing scrolls sideways`);
      const shot = join(out, `team-guide-no-skills-${theme}${suffix}.png`);
      await box.screenshot({ path: shot });
      console.log(shot);
    }
    await ctx.close();
  }
} finally {
  await browser.close();
  server.close();
}
if (failed) process.exit(1);

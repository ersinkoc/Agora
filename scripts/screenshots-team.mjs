// A project's Team tab (ADR-0155 slice 1) as its owner sees it, in both themes of the gallery (`#/gallery`), at a desktop and a phone
// width: the leader on top, every role with its machine and whether its run is live, the owner's buttons, and the five roles'
// descriptions; then Change leader with an agent chosen, before anything is sent. It also checks that nothing scrolls sideways on the
// phone and that the text uses no internal words.
// Screenshots: docs/ux/screens/team-{dark,light}{,-narrow}.png and team-leader-{dark,light}{,-narrow}.png.
//   cd apps/web && npm run build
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
    const ctx = await browser.newContext({ viewport: { width, height: 900 }, locale: 'en-US', hasTouch: width < 600 });
    await ctx.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the default then */ } });
    const page = await ctx.newPage();
    await page.goto(`http://127.0.0.1:${server.address().port}/#/gallery`);
    // The gallery's sticky bars would cover the top of a panel scrolled under them.
    await page.addStyleTag({ content: '.sticky { position: static !important; }' });
    for (const theme of ['dark', 'light']) {
      const box = page.locator(`.theme-panel[data-theme="${theme}"] [data-polish-team]`);
      await box.waitFor({ timeout: 15000 });
      await box.scrollIntoViewIfNeeded();
      const states = await box.locator('[data-team-state]').evaluateAll((rows) => rows.map((r) => r.getAttribute('data-team-state')));
      check(JSON.stringify(states) === JSON.stringify(['live', 'offline', 'not-running', 'offline']), `${theme}${suffix}: leader first and each row's state (${states})`);
      const text = (await box.textContent()) ?? '';
      check(!/\b(grant|binding|mesh|node|hub|run id)\b/i.test(text), `${theme}${suffix}: no internal words`);
      const sideways = await box.evaluate((el) => el.scrollWidth > el.clientWidth + 1);
      check(!sideways, `${theme}${suffix}: nothing scrolls sideways`);
      const shot = join(out, `team-${theme}${suffix}.png`);
      await box.screenshot({ path: shot });
      console.log(shot);

      // The dialog opens over the whole page, in the page's own theme: the page follows the system's.
      await page.emulateMedia({ colorScheme: theme });
      await box.locator('button', { hasText: 'Change leader' }).click();
      const dialog = page.locator('[data-team-dialog="leader"]');
      await dialog.waitFor({ timeout: 5000 });
      check(await dialog.locator('[data-team-candidate="laptop/a1"]').count() === 0, `${theme}${suffix}: the current leader is not offered`);
      await dialog.locator('[data-team-candidate="laptop/a4"]').click();
      const confirm = (await dialog.locator('[data-team-confirm]').textContent()) ?? '';
      check(confirm.includes('keeps no role'), `${theme}${suffix}: the confirmation says the old leader keeps no role`);
      check(!/\b(grant|binding|mesh|node|hub|run id)\b/i.test((await dialog.textContent()) ?? ''), `${theme}${suffix}: no internal words in the dialog`);
      check(await dialog.evaluate((el) => el.scrollWidth <= el.clientWidth + 1), `${theme}${suffix}: the dialog does not scroll sideways`);
      const dialogShot = join(out, `team-leader-${theme}${suffix}.png`);
      await dialog.screenshot({ path: dialogShot });
      console.log(dialogShot);
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'detached', timeout: 5000 });
    }
    await ctx.close();
  }
} finally {
  await browser.close();
  server.close();
}
if (failed) process.exit(1);

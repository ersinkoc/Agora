// Real-browser check that every place's name on the window's icon bar shows whole, in English and in Turkish (the official UI
// language), both when it rests and when it is the current place, drawn in its heavier weight. On 0.3.84 the current "Değişiklikler"
// and "Ekip sohbeti" were cut to an ellipsis on Windows (white/agent-141): the semibold word is about 2.5 px wider than the regular one
// and the label has 68 px. The current label is now tracked tighter so it is never wider than the same word at rest (shell/shell.css).
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-rail-labels.mjs
//   E2E_ENGINE=webkit PW_DIR=… node scripts/e2e-rail-labels.mjs                      # the desktop app's engine on macOS
//
// Runs the web app's own Vite dev server on a free port (no files are added to apps/web).
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { engine, launch } from './e2e-engine.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const requireWeb = createRequire(join(web, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')).href);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;

const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { port: 0, host: '127.0.0.1' } });
await server.listen();
const { port } = server.httpServer.address();
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
const failures = [];
const fail = (msg) => { failures.push(msg); console.log(`FAIL ${msg}`); };
const ok = (msg) => console.log(`ok   ${msg}`);

try {
  for (const scheme of ['dark', 'light']) {
    for (const lang of ['en', 'tr']) {
      const where = `${engine} ${scheme} ${lang}`;
      const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: scheme, reducedMotion: 'reduce' });
      await ctx.addInitScript((l) => {
        // The names under the icons are a choice (ADR-0024 Amendment D move 1: the bar is icons only by default); this checks them shown.
        try { localStorage.setItem('ui.language', l); localStorage.setItem('agora.shell', 'on'); localStorage.setItem('agora.attention.mode', 'off'); localStorage.setItem('agora.shell.bar', 'labels'); } catch { /* measured as it is */ }
      }, lang);
      const page = await ctx.newPage();
      await page.goto(`http://127.0.0.1:${port}/#/demo`);
      const places = page.locator('.shell-bar .shell-place');
      await places.first().waitFor({ timeout: 20000 });
      await page.evaluate(() => document.fonts.ready);
      const cut = (all) => page.$$eval('.shell-bar .shell-place em', (ems, all) => ems
        .filter((em) => all || em.closest('[aria-current]'))
        .filter((em) => getComputedStyle(em).display !== 'none' && em.scrollWidth > em.clientWidth)
        .map((em) => `"${em.textContent}" ${em.scrollWidth}/${em.clientWidth} px`), all);
      const before = failures.length;
      const resting = await cut(true);
      if (resting.length) fail(`${where}: cut at rest: ${resting.join(', ')}`);
      const n = await places.count();
      let checked = 0;
      for (let i = 0; i < n; i++) {
        const place = places.nth(i);
        if (!(await place.locator('em').count())) continue;
        await place.click();
        await page.waitForFunction((i) => document.querySelectorAll('.shell-bar .shell-place')[i]?.hasAttribute('aria-current'), i, { timeout: 5000 }).catch(() => {});
        if (!(await place.getAttribute('aria-current'))) continue; // a place that opens elsewhere (a dialog) is not current
        await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
        const current = await cut(false);
        if (current.length) fail(`${where}: cut when current: ${current.join(', ')}`);
        checked += 1;
      }
      if (checked < 6) fail(`${where}: only ${checked} places could be made current`);
      else if (failures.length === before) ok(`${where}: ${n} names whole at rest, ${checked} whole when current`);
      await ctx.close();
    }
  }
} finally {
  await browser.close();
  await server.close();
}
if (failures.length) { console.log(`${failures.length} failed`); process.exit(1); }
console.log('rail labels: all ok');

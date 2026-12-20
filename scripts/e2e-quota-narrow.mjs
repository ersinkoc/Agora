// Real-browser check that a plan's limit rows stay readable on a very narrow screen (t-10295). The window's demo page (#/demo), Usage,
// at 195 CSS px (a 390 px phone at 200 % zoom), 390 and 1440, in dark and light, English and Turkish: no window's name ("Seven days")
// may be drawn under its limit or percent beside it. On 0.3.83 the limit chip covered the name at 195 px; the row now wraps the limit
// under the name (components/Quota.tsx).
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-quota-narrow.mjs
//   E2E_ENGINE=webkit PW_DIR=… node scripts/e2e-quota-narrow.mjs                      # the desktop app's engine on macOS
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
const USAGE = { en: 'Usage', tr: 'Kullanım' };

try {
  for (const [width, height] of [[195, 422], [390, 844], [1440, 900]]) {
    for (const scheme of ['dark', 'light']) {
      for (const lang of ['en', 'tr']) {
        const where = `${engine} ${width} px ${scheme} ${lang}`;
        const ctx = await browser.newContext({ viewport: { width, height }, colorScheme: scheme, reducedMotion: 'reduce' });
        await ctx.addInitScript((l) => {
          try { localStorage.setItem('ui.language', l); localStorage.setItem('agora.shell', 'on'); localStorage.setItem('agora.attention.mode', 'off'); } catch { /* measured as it is */ }
        }, lang);
        const page = await ctx.newPage();
        await page.goto(`http://127.0.0.1:${port}/#/demo`);
        // The wide window has Usage on its icon bar; the phone has it under More, the ⋯ link in its top bar (ADR-0024 Amendment C S7a).
        const bar = page.locator(`.shell-bar .shell-place[title="${USAGE[lang]}"]`);
        const more = page.locator('[data-phone-more-link]');
        await page.locator('.shell-bar .shell-place').or(more).first().waitFor({ timeout: 20000 });
        if (await bar.count()) await bar.first().click();
        else {
          await more.first().click();
          await page.locator('[data-phone-more]').getByText(new RegExp(`^${USAGE[lang]}$`)).first().click();
        }
        await page.locator('li[data-level]').first().waitFor({ timeout: 20000 });
        const rows = await page.evaluate(() => [...document.querySelectorAll('li[data-level]')].flatMap((li) => {
          const [name, ...rest] = li.firstElementChild ? [...li.firstElementChild.children] : [];
          const beside = rest.find((e) => e.getBoundingClientRect().width > 0);
          if (!name || !beside) return [];
          const range = document.createRange();
          range.selectNodeContents(name);
          const b = beside.getBoundingClientRect();
          const covered = [...range.getClientRects()].some((r) => r.left < b.right - 0.5 && r.right > b.left + 0.5 && r.top < b.bottom - 0.5 && r.bottom > b.top + 0.5);
          return [{ name: name.textContent, beside: beside.textContent, covered }];
        }));
        const covered = rows.filter((r) => r.covered);
        if (rows.length === 0) fail(`${where}: Usage showed no limit rows`);
        else if (covered.length) fail(`${where}: ${covered.map((r) => `"${r.beside}" covers "${r.name}"`).join(', ')}`);
        else ok(`${where}: ${rows.length} limit rows, no name under its limit`);
        await ctx.close();
      }
    }
  }
} finally {
  await browser.close();
  await server.close();
}
if (failures.length) { console.log(`${failures.length} failed`); process.exit(1); }
console.log('quota narrow: all ok');

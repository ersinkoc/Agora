// The agent header, its warnings and About in both themes and three widths.
// Needs the dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-pane-header-chips.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
let bad = 0;
for (const scheme of ['dark', 'light']) {
  for (const [name, viewport] of [['1280', { width: 1280, height: 860 }], ['1024', { width: 1024, height: 800 }], ['700', { width: 700, height: 800 }]]) {
    const ctx = await browser.newContext({ viewport, colorScheme: scheme, deviceScaleFactor: 2 });
    const page = await ctx.newPage();
    await page.addInitScript(() => localStorage.setItem('agora.shell.place', 'agents'));
    await page.goto(`${base}#/`);
    await page.locator('[data-agent-row="a1"]').first().click();
    const head = page.locator('[data-pane-head]').first();
    await head.waitFor();
    await page.evaluate(() => document.fonts.ready);
    const fits = await head.evaluate(el => el.scrollWidth <= el.clientWidth + 1);
    console.log(`${fits ? 'ok' : 'FAIL'} ${scheme} ${name}: header fits`);
    if (!fits) bad++;
    await page.screenshot({ path: join(out, `pane-header-chips-${name}-${scheme}.png`), clip: { x: 0, y: 0, width: viewport.width, height: 220 } });
    if (name === '1024') {
      await page.locator('[data-pane-menu] button[aria-haspopup=menu]').first().click();
      await page.locator('[role=menuitem][data-label="About this agent"]').click();
      await page.locator('[data-agent-about]').screenshot({ path: join(out, `pane-header-chips-menu-${scheme}.png`) });
    }
    await ctx.close();
  }
}
await browser.close();
process.exit(bad ? 1 : 0);

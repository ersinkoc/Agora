// Screenshots of the colour per project (ADR-0113 amendment, t-571; docs/ux/main-window.md), in both themes, from the web app's demo
// window: the Agents list by machine (each folder in its project's colour, the frame line still the machine's) and by project with a
// heading's colour menu open. Needs the dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-project-colour.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: scheme, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  await page.goto(`${base}#/demo`);
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  await page.locator('[role=tab]', { hasText: 'claude · teal' }).first().click();
  await page.locator('[data-project-colour]').first().waitFor();
  await page.waitForTimeout(400);
  await page.screenshot({ path: join(out, `project-colour-tree-${scheme}.png`), clip: { x: 0, y: 40, width: 900, height: 660 } });
  await page.getByRole('radio', { name: 'Project', exact: true }).first().click();
  const heading = page.locator('[data-group="demo-login"]');
  await heading.hover();
  await heading.locator('button[aria-label^="Colour of"]').click();
  await page.locator('[role=menu]').waitFor();
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `project-colour-menu-${scheme}.png`), clip: { x: 0, y: 40, width: 560, height: 420 } });
  await ctx.close();
}
await browser.close();

// Screenshots of agents starting agents on a machine card (ADR-0170, t-5861 step 4): the card's line, the dialog that lets agents start
// agents, and the confirm that stops what they started, in both themes, from the web app's gallery (nothing is sent). Needs a built app
// (apps/web/dist) served, and playwright-core with a Chromium:
//   cd apps/web && npx vite preview --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-start-grant.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, deviceScaleFactor: 2, colorScheme: scheme, locale: 'en-US' });
  const page = await ctx.newPage();
  await page.goto(`${base}#/gallery`);
  const row = page.locator('[data-start-grant-gallery]').first();
  await row.waitFor({ timeout: 20000 });
  await page.evaluate(() => {
    for (const el of document.querySelectorAll('body *')) {
      if (getComputedStyle(el).position === 'fixed' && !el.closest('[data-start-grant-gallery]')) el.style.display = 'none';
    }
  });
  await row.evaluate((el, theme) => { el.setAttribute('data-theme', theme); el.style.padding = '12px'; el.style.background = 'var(--surface-0)'; }, scheme);
  await row.scrollIntoViewIfNeeded();
  await row.screenshot({ path: join(out, `start-grant-card-${scheme}.png`) });
  for (const [press, sel, name] of [['Let agents start agents', '[data-start-grant-dialog]', 'dialog'], ['Stop the 2 agents', '[data-start-grant-stop]', 'stop']]) {
    await row.locator('button', { hasText: press }).first().dispatchEvent('click');
    const dialog = page.locator(sel);
    await dialog.waitFor();
    await page.waitForTimeout(400);
    await dialog.screenshot({ path: join(out, `start-grant-${name}-${scheme}.png`) });
    await dialog.locator('button', { hasText: 'Cancel' }).dispatchEvent('click');
    await dialog.waitFor({ state: 'detached' });
  }
  await ctx.close();
}
await browser.close();

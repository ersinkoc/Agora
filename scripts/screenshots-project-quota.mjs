// Screenshots of a project's plan limit settings (ADR-0156 slice 1, t-2286), as the owner opens them from the project's ⋯ menu: as kept
// (off), and with sharing turned on (the disclosure shown before saving), in both themes, at desktop width and on a phone (390 px), from
// the web app's gallery (nothing is sent). Needs a built app (apps/web/dist) served, and playwright-core with a Chromium:
//   cd apps/web && npx vite preview --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-project-quota.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const [suffix, viewport] of [['', { width: 1280, height: 900 }], ['-phone', { width: 390, height: 844 }]]) {
  for (const [i, scheme] of [[0, 'dark'], [1, 'light']]) {
    const ctx = await browser.newContext({ viewport, deviceScaleFactor: 2, colorScheme: scheme, reducedMotion: 'reduce' });
    const page = await ctx.newPage();
    await page.goto(`${base}#/gallery`);
    const demo = page.locator('[data-project-quota-gallery]').nth(i);
    await demo.waitFor({ timeout: 15000 });
    // Floating layers of other demos (an attention card, an open demo dialog) would cover it: hidden for the picture.
    await page.evaluate(() => {
      for (const el of document.querySelectorAll('body *')) {
        if (getComputedStyle(el).position === 'fixed' && !el.closest('[data-project-quota]')) el.style.display = 'none';
      }
    });
    await demo.locator('button').dispatchEvent('click');
    const dialog = page.locator('[data-project-quota]');
    await dialog.locator('[role="switch"]').waitFor();
    await page.screenshot({ path: join(out, `project-quota${suffix}-${scheme}.png`) });
    if (!suffix) {
      await dialog.locator('[role="switch"]').dispatchEvent('click');
      await dialog.locator('.kit-callout').waitFor();
      await page.screenshot({ path: join(out, `project-quota-on-${scheme}.png`) });
    }
    await ctx.close();
  }
}
await browser.close();
console.log('plan limit settings screenshots written to', out);

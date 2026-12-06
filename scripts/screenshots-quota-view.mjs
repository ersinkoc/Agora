// Screenshots of what a project sees of its plan limits (ADR-0156 slice 2, t-2155), as a member opens "Plan limits…" from the project's
// ⋯ menu: the three lists side by side at desktop width and stacked on a phone (390 px), in both themes; a task card's "Where it could
// go" once asked, and the Usage panel's group label (desktop), from the web app's gallery (fixed answers; nothing is sent). Needs a built app (apps/web/dist) served, and playwright-core with a Chromium:
//   cd apps/web && npx vite preview --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-quota-view.mjs http://localhost:5199/ [outdir]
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
    const demo = page.locator('[data-quota-view-gallery]').nth(i);
    await demo.waitFor({ timeout: 15000 });
    // Floating layers of other demos would cover it: hidden for the picture.
    await page.evaluate(() => {
      for (const el of document.querySelectorAll('body *')) {
        if (getComputedStyle(el).position === 'fixed' && !el.closest('[data-project-quota-view-dialog]')) el.style.display = 'none';
      }
    });
    await demo.locator('button').dispatchEvent('click');
    const dialog = page.locator('[data-project-quota-view-dialog]');
    await dialog.locator('[data-project-quota-view]').waitFor();
    await page.screenshot({ path: join(out, `quota-view${suffix}-${scheme}.png`) });
    if (!suffix) {
      // A task card's "Where it could go", once asked (the gallery's inline demo).
      await page.keyboard.press('Escape');
      const advice = page.locator('[data-route-advice-gallery]').nth(i);
      await advice.locator('button').dispatchEvent('click');
      await advice.locator('[data-route-candidate]').first().waitFor();
      await advice.screenshot({ path: join(out, `route-advice-${scheme}.png`) });
      // The Usage panel's machine row with the owner's group label (the polish gallery's Usage demo).
      const usage = page.locator('[data-polish-usage]').nth(i);
      if (await usage.count()) {
        // Every floating layer (a demo's open dialog and its blur, an attention card) off the picture, by a style a re-render keeps.
        await page.addStyleTag({ content: '.fixed { display: none !important; }' });
        await usage.scrollIntoViewIfNeeded();
        await usage.screenshot({ path: join(out, `usage-group-${scheme}.png`) });
      }
    }
    await ctx.close();
  }
}
await browser.close();
console.log('plan limits view screenshots written to', out);

// Screenshots of automatic take-over on the machines page (ADR-0086 Amendment E, t-3558 S3b): the card off and on, the dialog that sets
// it up and the one that turns it off, in both themes, from the web app's gallery (nothing is sent). Needs a built app (apps/web/dist)
// served, and playwright-core with a Chromium:
//   cd apps/web && npx vite preview --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-auto-takeover.mjs http://localhost:5199/ [outdir]
import assert from 'node:assert/strict';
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
  const row = page.locator('[data-auto-takeover-gallery]').first();
  await row.waitFor({ timeout: 20000 });
  // Floating layers of other demos would cover it: hidden for the picture.
  await page.evaluate(() => {
    for (const el of document.querySelectorAll('body *')) {
      if (getComputedStyle(el).position === 'fixed' && !el.closest('[data-auto-takeover-gallery]')) el.style.display = 'none';
    }
  });
  // The gallery's own row is in the dark panel's theme; the picture takes the scheme's, on the page's ground.
  await row.evaluate((el, theme) => { el.setAttribute('data-theme', theme); el.style.padding = '12px'; el.style.background = 'var(--surface-0)'; }, scheme);
  await row.scrollIntoViewIfNeeded();
  await row.screenshot({ path: join(out, `auto-takeover-strip-${scheme}.png`) });
  // The dialogs are drawn in the window's theme, which follows the scheme. Buttons are found by their text.
  const dialog = page.locator('[data-auto-takeover-dialog]');
  for (const [press, name] of [['Set up…', 'set'], ['Turn off…', 'off']]) {
    await row.locator('button', { hasText: press }).first().dispatchEvent('click');
    await dialog.waitFor();
    await page.waitForTimeout(300);
    await dialog.screenshot({ path: join(out, `auto-takeover-${name}-${scheme}.png`) });
    if (name === 'set') {
      // t-14131: the role and reorder buttons used to squeeze even a short machine name out of the row.
      for (const width of [320, 390]) {
        await page.setViewportSize({ width, height: 844 });
        await page.evaluate(() => document.fonts.ready);
        const names = dialog.locator('[data-auto-takeover-row] label span');
        const rows = await dialog.locator('[data-auto-takeover-row]').count();
        assert(rows > 0);
        assert.equal(await names.count(), rows);
        for (const label of await names.all()) {
          const fits = await label.evaluate(el => el.clientWidth > 0 && el.scrollWidth <= el.clientWidth);
          assert(fits, `${width}px: machine name clipped in ${scheme} mode`);
        }
        await dialog.screenshot({ path: join(out, `auto-takeover-set-${width}-${scheme}.png`) });
      }
      await page.setViewportSize({ width: 1280, height: 900 });
      // t-14152: different suffixes must still distinguish the candidates in a wide row.
      const candidates = dialog.locator('[data-auto-takeover-row] label span');
      assert(await candidates.count() >= 2);
      await candidates.evaluateAll((labels) => labels.forEach((el, i) => {
        el.textContent = 'istanbul-customer-services-integration-runner-' + i;
      }));
      for (const label of await candidates.all()) {
        const fits = await label.evaluate(el => el.clientWidth > 0 && el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight);
        assert(fits, `1280px: long machine name clipped in ${scheme} mode`);
      }
    }
    await dialog.locator('button', { hasText: 'Cancel' }).dispatchEvent('click');
    await dialog.waitFor({ state: 'detached' });
  }
  await ctx.close();
}
await browser.close();

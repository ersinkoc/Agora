// Screenshots of one step as administrator left after an update (ADR-0151 Amendment A, t-6046): the machine's card with the command to
// copy, and Machines' line, in both themes, on a desktop and a phone, from the demo with `?demo-root-step` (nothing is sent). Needs the
// web dev server, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &   (the demo is the dev server's)
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-root-step.mjs http://127.0.0.1:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const [size, viewport] of [['desktop', { width: 1440, height: 900 }], ['phone', { width: 390, height: 844 }]]) {
  for (const scheme of ['dark', 'light']) {
    const ctx = await browser.newContext({ viewport, colorScheme: scheme, deviceScaleFactor: size === 'phone' ? 2 : 1 });
    const page = await ctx.newPage();
    await page.goto(`${base}?demo-root-step#/demo`);
    // The demo opens the "Needs you" card at once; Esc is Later.
    await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
    await page.waitForTimeout(900);
    await page.keyboard.press('Escape');
    // Under the shell (S3, t-11051) the card is on the machine's Updates tab and the lines about every machine are on All machines.
    await page.goto(`${base}?demo-root-step#/machines/laptop/updates`);
    const card = page.locator('#machine-laptop');
    await card.locator('[data-root-step]').waitFor({ timeout: 15000 });
    await page.waitForTimeout(1500);
    // Floating layers of the demo (its "Needs you" card, a peek) would cover the page: hidden for the pictures.
    await page.evaluate(() => {
      for (const el of document.querySelectorAll('body *')) {
        if (getComputedStyle(el).position === 'fixed' && !el.closest('.shell-main')) el.style.display = 'none';
      }
    });
    await page.waitForTimeout(300);
    await card.screenshot({ path: join(out, `root-step-card-${size}-${scheme}.png`) });
    if (size === 'desktop') {
      await page.goto(`${base}?demo-root-step#/machines`);
      const lines = page.locator('[data-root-step-lines]');
      await lines.waitFor({ timeout: 15000 });
      await lines.scrollIntoViewIfNeeded();
      const box = await lines.boundingBox();
      await page.screenshot({ path: join(out, `root-step-line-${scheme}.png`), clip: { x: Math.max(0, box.x - 16), y: Math.max(0, box.y - 16), width: Math.min(900, box.width + 32), height: box.height + 32 } });
    }
    await ctx.close();
  }
}
await browser.close();

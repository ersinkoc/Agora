// Screenshots of a machine whose confined agents get no namespaces of their own (ADR-0151, t-10724): the machine's card with why and the
// command to copy, in both themes, on a desktop and a phone, from the demo with `?demo-agent-namespaces` (nothing is sent). Needs the
// web dev server, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &   (the demo is the dev server's)
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-agent-namespaces.mjs http://127.0.0.1:5199/ [outdir]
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
    await page.goto(`${base}?demo-agent-namespaces#/demo`);
    // The demo opens the "Needs you" card at once; Esc is Later.
    await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
    await page.waitForTimeout(900);
    await page.keyboard.press('Escape');
    // Under the shell (S3, t-11051) the line is on the machine's Updates tab.
    await page.goto(`${base}?demo-agent-namespaces#/machines/laptop/updates`);
    const card = page.locator('#machine-laptop');
    await card.locator('[data-agent-namespaces]').waitFor({ timeout: 15000 });
    await page.waitForTimeout(1500);
    // Floating layers of the demo (its "Needs you" card, a peek) would cover the page: hidden for the pictures.
    await page.evaluate(() => {
      for (const el of document.querySelectorAll('body *')) {
        if (getComputedStyle(el).position === 'fixed' && !el.closest('.shell-main')) el.style.display = 'none';
      }
    });
    await page.waitForTimeout(300);
    await card.screenshot({ path: join(out, `agent-namespaces-card-${size}-${scheme}.png`) });
    await ctx.close();
  }
}
await browser.close();

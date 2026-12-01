// Screenshots of the card that signs an ACP agent in from the window (t-606, ADR-0092 decision 4), in both themes, from the web app's
// gallery (nothing is sent). Needs a built app (apps/web/dist) served, and playwright-core with a Chromium:
//   cd apps/web && npx vite preview --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-sign-in.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
// The gallery shows every card in a dark and a light panel, in that order.
const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, deviceScaleFactor: 2 });
const page = await ctx.newPage();
await page.goto(`${base}#/gallery`);
const cards = page.locator('[data-sign-in="laptop/agent-7"]');
await cards.first().waitFor({ timeout: 15000 });
// Floating layers of other demos (an attention card) would cover it: hidden for the picture.
await page.addStyleTag({ content: '[data-sign-in] { position: relative; z-index: 60; }' });
await page.evaluate(() => {
  for (const el of document.querySelectorAll('body *')) {
    if (getComputedStyle(el).position === 'fixed' && !el.querySelector('[data-sign-in]') && !el.closest('[data-sign-in]')) el.style.display = 'none';
  }
});
for (const [i, scheme] of [[0, 'dark'], [1, 'light']]) {
  const card = cards.nth(i);
  await card.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  await card.screenshot({ path: join(out, `sign-in-request-${scheme}.png`) });
}
await ctx.close();
await browser.close();

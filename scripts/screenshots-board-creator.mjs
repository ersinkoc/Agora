// Screenshots of who created a card on a machine's own board (t-6462): one a person made and one its flow made, each said as that
// machine's word, in both themes, from the web app's gallery (nothing is sent). Needs the app served, and playwright-core with a Chromium:
//   cd apps/web && npx vite preview --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-board-creator.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, deviceScaleFactor: 2 });
const page = await ctx.newPage();
await page.goto(`${base}#/gallery`);
const boards = page.locator('[data-creator-on-machine-gallery]');
await boards.first().locator('[data-created-by]').first().waitFor({ timeout: 15000 });
// Floating layers of other demos (an attention card, an open demo dialog) would cover it.
await page.evaluate(() => {
  for (const el of document.querySelectorAll('body *')) {
    if (getComputedStyle(el).position === 'fixed' && !el.closest('[data-creator-on-machine-gallery]')) el.style.display = 'none';
  }
});
// The gallery shows every card in a dark and a light panel, in that order.
for (const [i, scheme] of [[0, 'dark'], [1, 'light']]) {
  const board = boards.nth(i);
  await board.scrollIntoViewIfNeeded();
  await board.screenshot({ path: join(out, `board-creator-on-machine-${scheme}.png`) });
}
await browser.close();

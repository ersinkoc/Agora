// Screenshots of the Board panel's notice for a shared board whose saved copy the hub cannot read (ADR-0039 Amendment E), before and
// after the download and with its confirmation open, in both themes, from the web app's gallery (nothing is sent). Needs a built app
// (apps/web/dist) served, and playwright-core with a Chromium:
//   cd apps/web && npx vite preview --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-board-recover.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, deviceScaleFactor: 2, acceptDownloads: true });
const page = await ctx.newPage();
await page.goto(`${base}#/gallery`);
const notices = page.locator('[data-board-recover-gallery]');
await notices.first().locator('[data-board-recover]').waitFor({ timeout: 15000 });
// Floating layers of other demos (an attention card, an open demo dialog) would cover it: hidden for the picture, before the notice's own
// confirmation opens.
await page.evaluate(() => {
  for (const el of document.querySelectorAll('body *')) {
    if (getComputedStyle(el).position === 'fixed' && !el.closest('[data-board-recover-gallery]')) el.style.display = 'none';
  }
});
// The gallery shows every card in a dark and a light panel, in that order.
for (const [i, scheme] of [[0, 'dark'], [1, 'light']]) {
  const notice = notices.nth(i);
  await notice.scrollIntoViewIfNeeded();
  await notice.screenshot({ path: join(out, `board-recover-${scheme}.png`) });
  // The gallery keeps a demo dialog open elsewhere, which hides the rest of the page from roles: buttons are found by their text.
  await notice.locator('button', { hasText: 'Download the saved copy' }).dispatchEvent('click');
  await notice.locator('[data-recover-said="board-recover-downloaded"]').waitFor();
  await notice.locator('button', { hasText: 'Start a new board…' }).dispatchEvent('click');
  const dialog = page.locator('.kit-dialog', { hasText: 'Start a new board for' });
  await dialog.first().waitFor();
  // The dialog is drawn in the window's theme (it lives outside the panel): the page's own scheme follows the panel shown.
  await page.emulateMedia({ colorScheme: scheme });
  await page.screenshot({ path: join(out, `board-recover-confirm-${scheme}.png`) });
  await dialog.first().locator('button', { hasText: 'Keep the board as it is' }).dispatchEvent('click');
  await dialog.first().waitFor({ state: 'detached' });
}
await browser.close();
console.log('board recovery screenshots written to', out);

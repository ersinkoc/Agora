// Screenshots of the review screen when the changes are larger than 512 KiB (ADR-0071; docs/ux/review.md), in both themes, from the
// demo window with `?demo-cut` (nothing is sent: the demo answers with the text cut after the first file and every changed file named).
// Needs the dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-changes-unread.mjs http://127.0.0.1:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme });
  const page = await ctx.newPage();
  await page.goto(`${base}?demo-cut#/demo`);
  // The demo opens the "Needs you" card at once; Esc is Later.
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  // The closed demo agent "codex · rose" made the login fix; its summary offers the review.
  await page.getByRole('button', { name: 'Open codex · rose, Finished' }).click();
  await page.getByRole('button', { name: 'Review the changes' }).first().click();
  const dialog = page.getByRole('dialog');
  await dialog.getByText(/no lines here/).waitFor({ timeout: 15000 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `changes-unread-${scheme}.png`) });
  await dialog.getByRole('option', { name: /auth_test\.rs/ }).click();
  await dialog.getByRole('button', { name: 'Read only this file' }).click();
  await dialog.getByText('a_token_from_the_future_is_refused').first().waitFor();
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `changes-unread-read-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

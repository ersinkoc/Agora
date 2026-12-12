// Screenshots of a project's GitHub tab read through a machine's own gh login (ADR-0172 build step 3, t-6009): the empty tab with the
// owner's "Connect with <machine>'s GitHub login" list (a plan, two refusals), and a connected tab with its read-only label and the
// owner's Disconnect, and its question (t-6435), in both themes on a desktop and a phone width, from the demo page #/gallery/github
// (nothing is sent). Needs a built app (apps/web/dist)
// served, and playwright-core with a Chromium:
//   cd apps/web && npx vite preview --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-github-connect.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const [scheme, width, suffix] of [['dark', 1180, ''], ['light', 1180, ''], ['dark', 390, '-phone'], ['light', 390, '-phone']]) {
  const ctx = await browser.newContext({ viewport: { width, height: 1400 }, deviceScaleFactor: 2, colorScheme: scheme });
  const page = await ctx.newPage();
  await page.goto(`${base}#/gallery/github`);
  const connect = page.locator('[data-github-demo="connect"]');
  await connect.locator('[data-github-connect] button').first().waitFor({ timeout: 15000 });
  const readOnly = page.locator('[data-github-demo="read-only"]');
  await readOnly.locator('[data-github-read-only]').waitFor({ timeout: 15000 });
  await page.waitForTimeout(300);
  await connect.screenshot({ path: join(out, `github-connect-${scheme}${suffix}.png`) });
  await readOnly.screenshot({ path: join(out, `github-read-only-${scheme}${suffix}.png`) });
  await readOnly.locator('[data-github-disconnect]').click();
  await page.getByRole('dialog').waitFor({ timeout: 15000 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `github-disconnect-${scheme}${suffix}.png`) });
  await ctx.close();
}
await browser.close();
console.log('GitHub connect screenshots written to', out);

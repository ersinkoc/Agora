// Screenshots of a held task's checkpoint in its details (ADR-0156 slice 3, t-3205 S9): on a machine's own board, closed and with the
// owner's "Hand on at checkpoint…" confirmation open, and on the shared board (its confirmation open, to an agent on another machine, and
// on a hub that does not take it, the hand-on not available yet), in both themes, from the
// web app's gallery (fixed data; nothing is sent). Needs a built app (apps/web/dist) served, and playwright-core with a Chromium:
//   cd apps/web && npx vite preview --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-task-checkpoint.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const [i, scheme] of [[0, 'dark'], [1, 'light']]) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 1400 }, deviceScaleFactor: 2, colorScheme: scheme, reducedMotion: 'reduce' });
  const page = await ctx.newPage();
  await page.goto(`${base}#/gallery`);
  const demo = page.locator('[data-task-checkpoint-gallery]').nth(i);
  await demo.waitFor({ timeout: 15000 });
  // Floating layers of other demos would cover it: hidden for the picture, by a style a re-render keeps.
  await page.addStyleTag({ content: '.fixed { display: none !important; }' });
  await page.evaluate(() => document.fonts.ready);
  await demo.scrollIntoViewIfNeeded();
  await demo.screenshot({ path: join(out, `task-checkpoint-${scheme}.png`) });
  await demo.locator('button').first().dispatchEvent('click');
  await demo.locator('select').waitFor();
  await demo.screenshot({ path: join(out, `task-checkpoint-hand-on-${scheme}.png`) });
  // The shared board's card (the second): its confirmation, to an agent on another machine (S8b, t-3571).
  await demo.locator('button').first().dispatchEvent('click');
  const shared = demo.locator(':scope > div').nth(1);
  await shared.locator('button').first().dispatchEvent('click');
  await shared.locator('select').waitFor();
  await shared.locator('select').selectOption({ label: 'dune on desk' });
  await demo.screenshot({ path: join(out, `task-checkpoint-shared-hand-on-${scheme}.png`) });
  await ctx.close();
}
await browser.close();
console.log('task checkpoint screenshots written to', out);

// Screenshots of a shared folder's work kept too long (ADR-0173, t-5974 step 3), in both themes, from the demo window with
// `?demo-held`: the pane header of "claude · amber" (its folder login-fix on the laptop) beside its changed files, and the Inspector's
// Changes list.
// Needs the dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-held-too-long.mjs http://127.0.0.1:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
let bad = 0;
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  await page.goto(`${base}?demo-held#/demo`);
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  const tile = page.locator('button.tile', { hasText: 'claude · amber' }).first();
  await tile.waitFor({ timeout: 15000 });
  await tile.click();
  const tag = page.locator('[data-held-too-long]').first();
  await tag.waitFor({ timeout: 15000 });
  const text = (await tag.textContent()) ?? '';
  const ok = text === '3 files uncommitted for 3 hr · 1 commit not pushed';
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${scheme} pane header: "${text}"`);
  if (!ok) bad++;
  const head = page.locator('.agent-body > div', { has: page.locator('[data-held-too-long]') }).first();
  await page.waitForTimeout(300);
  await head.screenshot({ path: join(out, `held-too-long-pane-${scheme}.png`) });
  await ctx.close();
}
await browser.close();
process.exit(bad ? 1 : 0);

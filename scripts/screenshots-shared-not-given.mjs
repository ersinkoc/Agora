// Screenshots of an agent's shared chip when its machine did not give it a shared item (ADR-0122 Amendment B decision 7, t-2316) in
// both themes, from the demo window: "codex · teal" started with one shared server and without the skill "review", and its pane
// header with the chip ("1 shared · 1 not given"). The window is 1600 wide: at 1280 this header has no room for the shared chip, which then
// leaves the row into its "+N" menu (t-2935). Needs the dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-shared-not-given.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1600, height: 860 }, colorScheme: scheme, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  await page.goto(`${base}#/demo`);
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  const tile = page.locator('button.tile', { hasText: 'codex · teal' }).first();
  await tile.waitFor({ timeout: 15000 });
  await tile.scrollIntoViewIfNeeded();
  await tile.click();
  const head = page.locator('.agent-body > div', { has: page.locator('[data-shared-chip]') }).first();
  await head.waitFor({ timeout: 15000 });
  await page.waitForTimeout(400);
  await head.screenshot({ path: join(out, `shared-not-given-pane-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

// Screenshots of "Let this machine take over" (ADR-0086 Amendment B, t-947; docs/ux/main-window.md "Letting a machine take over"): the
// machine card of one that may take over, the card's menu and the confirm, how its standby copy follows (t-947 4d-4), and the owner's
// warning when no standby machine is up to date (`?demo-standby-behind`), in both themes, from the demo window (nothing is sent). Needs
// the dev server, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-standby.mjs http://127.0.0.1:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: scheme });
  const page = await ctx.newPage();
  await page.goto(`${base}#/demo`);
  // The demo opens the "Needs you" card at once; Esc is Later.
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  await page.goto(`${base}#/machines`);
  const card = page.locator('#machine-build');
  await card.locator('[data-take-over]').waitFor({ timeout: 15000 });
  await page.waitForTimeout(400);
  await card.screenshot({ path: join(out, `take-over-card-${scheme}.png`) });
  // The menu of a machine that may not yet take over, and its confirm.
  const laptop = page.locator('#machine-laptop');
  await laptop.getByRole('button', { name: 'More for Laptop' }).click();
  await page.getByRole('menuitem', { name: 'Let this machine take over…' }).waitFor({ timeout: 5000 });
  await page.waitForTimeout(300);
  const box = await laptop.boundingBox();
  await page.screenshot({ path: join(out, `take-over-menu-${scheme}.png`), clip: { x: Math.max(0, box.x - 20), y: Math.max(0, box.y - 20), width: Math.min(760, 1440 - box.x + 20), height: Math.min(640, 900 - box.y + 20) } });
  await page.getByRole('menuitem', { name: 'Let this machine take over…' }).click();
  await page.locator('[data-take-over-confirm]').waitFor({ timeout: 5000 });
  await page.waitForTimeout(400);
  await page.screenshot({ path: join(out, `take-over-confirm-${scheme}.png`) });
  await page.keyboard.press('Escape');
  // t-947 4d-4: how the standby machine follows, on its card (up to date in the default demo).
  await card.locator('[data-standby-following]').waitFor({ timeout: 5000 });
  await page.waitForTimeout(300);
  await card.screenshot({ path: join(out, `standby-following-card-${scheme}.png`) });
  // The owner's warning when no standby machine is up to date: a demo state only this script selects.
  await page.goto(`${base}?demo-standby-behind#/demo`);
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  await page.goto(`${base}?demo-standby-behind#/machines`);
  await page.locator('[data-standby-warning]').waitFor({ timeout: 15000 });
  await page.waitForTimeout(400);
  const strip = await page.locator('.hub-strip').boundingBox();
  const behind = await page.locator('#machine-build').boundingBox();
  const top = Math.max(0, strip.y - 16);
  await page.screenshot({ path: join(out, `standby-warning-${scheme}.png`), clip: { x: 0, y: top, width: 1440, height: Math.min(900 - top, behind.y + behind.height - top + 16) } });
  await ctx.close();
}
await browser.close();

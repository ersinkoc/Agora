// Screenshots of "Let this machine take over" (ADR-0086 Amendment B, t-947; docs/ux/main-window.md "Letting a machine take over"): the
// machine card of one that may take over, the Permissions section and the confirm, how its standby copy follows (t-947 4d-4), and the owner's
// warning when no standby machine is up to date (`?demo-standby-behind`), in both themes, from the demo window (nothing is sent). Needs
// the dev server, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-standby.mjs http://127.0.0.1:5199/ [outdir]
import { createRequire } from 'node:module';
import { pressAnswer } from './e2e-frame.mjs';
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
  // Under the shell (S3, t-11051) a machine's lines are on its tabs: take-over on Permissions, how it follows on Updates.
  await page.goto(`${base}#/machines/build/permissions`);
  await page.getByRole('button', { name: 'Later', exact: true }).click({ timeout: 2000 }).catch(() => {});
  const card = page.locator('#machine-build');
  await card.locator('[data-take-over]').waitFor({ timeout: 15000 });
  await page.waitForTimeout(400);
  await card.screenshot({ path: join(out, `take-over-card-${scheme}.png`) });
  // The Permissions section of a machine that may not yet take over, and its confirm.
  await page.goto(`${base}#/machines/laptop/permissions`);
  const permissions = page.getByRole('region', { name: 'Permissions' });
  const allow = permissions.getByRole('button', { name: 'Let this machine take over…' });
  await allow.waitFor({ timeout: 5000 });
  await permissions.screenshot({ path: join(out, `take-over-permissions-${scheme}.png`) });
  await pressAnswer(allow);
  await page.locator('[data-take-over-confirm]').waitFor({ timeout: 5000 });
  await page.waitForTimeout(400);
  await page.screenshot({ path: join(out, `take-over-confirm-${scheme}.png`) });
  await page.keyboard.press('Escape');
  await page.goto(`${base}#/machines/build/updates`);
  // t-947 4d-4: how the standby machine follows, on its card (up to date in the default demo).
  await card.locator('[data-standby-following]').waitFor({ timeout: 5000 });
  await page.waitForTimeout(300);
  await card.screenshot({ path: join(out, `standby-following-card-${scheme}.png`) });
  // The owner's warning when no standby machine is up to date: a demo state only this script selects.
  await page.goto(`${base}?demo-standby-behind#/machines`);
  await page.getByRole('button', { name: 'Later', exact: true }).click({ timeout: 2000 }).catch(() => {});
  await page.locator('[data-standby-warning]').waitFor({ timeout: 15000 });
  await page.waitForTimeout(400);
  const warn = await page.locator('[data-standby-warning]').boundingBox();
  const top = Math.max(0, warn.y - 16);
  await page.screenshot({ path: join(out, `standby-warning-${scheme}.png`), clip: { x: 0, y: top, width: 1440, height: Math.min(900 - top, warn.height + 32) } });
  // t-13685, ADR-0032: why the standby cannot take over, and why an offline machine is not reached over SSH.
  await page.goto(`${base}?demo-machine-reasons#/machines/build/updates`);
  await card.locator('[data-standby-check]').waitFor({ timeout: 15000 });
  await page.waitForTimeout(400);
  await card.screenshot({ path: join(out, `standby-not-ready-card-${scheme}.png`) });
  await page.goto(`${base}?demo-machine-reasons#/machines/winpc/overview`);
  await page.locator('[data-tunnel]').waitFor({ timeout: 15000 });
  await page.waitForTimeout(400);
  await page.locator('#machine-winpc').screenshot({ path: join(out, `machine-tunnel-${scheme}.png`) });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.screenshot({ path: join(out, `machine-tunnel-phone-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

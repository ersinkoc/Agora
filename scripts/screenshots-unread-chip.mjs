// Screenshots of an agent's unread chip (ADR-0147 Amendment A point 5; docs/ux/main-window.md) in both themes, from the demo window:
// the idle "wrongstack · rose" with two unread Team chat messages, its card in the fleet, its pane header, and Team chat as a click on
// the header's chip opens it, at the messages written to that agent (t-2314). Needs the dev server or a
// built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-unread-chip.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  await page.goto(`${base}#/demo`);
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  const tile = page.locator('button.tile', { has: page.locator('[data-unread]') }).first();
  await tile.waitFor({ timeout: 15000 });
  await tile.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  await tile.screenshot({ path: join(out, `unread-chip-card-${scheme}.png`) });
  // Its pane: the header row with the chip beside the agent's other chips.
  await tile.click();
  const head = page.locator('.agent-body > div', { has: page.locator('[data-unread]') }).first();
  await head.waitFor({ timeout: 15000 });
  await page.waitForTimeout(400);
  await head.screenshot({ path: join(out, `unread-chip-pane-${scheme}.png`) });
  // The header's chip opens Team chat at that agent's messages.
  await head.locator('button[data-unread]').click();
  const chat = page.locator('#inspector-panel', { has: page.locator('[data-chat-focus]') });
  await chat.waitFor({ timeout: 15000 });
  await page.mouse.move(0, 0);
  await page.waitForTimeout(400);
  await chat.screenshot({ path: join(out, `unread-chip-chat-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

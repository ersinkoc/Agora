// Screenshots of a flow's message to the person in Team chat (ADR-0169 Amendment B, t-6526) in both themes, from the demo window with
// `?demo-flow-message`: the flow's row ("Flow triage · to you", its text, the task's project and title) beside an accepted task the
// person gave, in the right sidebar's Team chat, where the notice rows are (the Team chat place and the phone's show none yet). Needs
// the dev server, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-flow-message.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { goPlace, shellShown } from './e2e-frame.mjs';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  await page.goto(`${base}?demo-flow-message#/demo`);
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  if (await shellShown(page)) await goPlace(page, 'Agents');
  await page.locator('#rail-messages').click();
  const side = page.locator('.shell-end, #inspector-panel').filter({ has: page.locator('[data-notice-id="flow-demo"]') }).first();
  await side.waitFor({ timeout: 15000 });
  await page.mouse.move(0, 0);
  await page.waitForTimeout(400);
  await side.screenshot({ path: join(out, `team-chat-flow-message-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

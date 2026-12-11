// Screenshots of a terminal agent's Conversation view (ADR-0168; docs/ux/layout.md, docs/ux/shell-chrome.md): the agent's pane with
// Conversation chosen beside Terminal, at its newest (a long answer) and at its start (the request, a thought, a run's result opened), in
// both themes, from the demo window (a sample Claude Code conversation; nothing is read or sent). Needs the
// dev server, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-terminal-chat.mjs http://127.0.0.1:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: scheme });
  const page = await ctx.newPage();
  await page.goto(`${base}#/demo`);
  // The demo opens the "Needs you" card at once; Esc is Later.
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  await page.getByText('claude · teal').first().click();
  const chat = page.locator('[data-pane-view="conversation"]').first();
  await chat.waitFor({ timeout: 5000 });
  await chat.click();
  await page.locator('[data-agent-screen] [role="log"]').first().waitFor({ timeout: 5000 });
  await page.waitForTimeout(800);
  await page.screenshot({ path: join(out, `terminal-chat-${scheme}.png`) });
  const log = page.locator('[data-agent-screen] [role="log"]').first();
  await log.evaluate((el) => { el.scrollTop = 0; });
  await page.waitForTimeout(400);
  await log.getByText('time curl', { exact: false }).first().click();
  await page.waitForTimeout(400);
  await log.evaluate((el) => { el.scrollTop = 0; });
  await page.waitForTimeout(400);
  await page.screenshot({ path: join(out, `terminal-chat-start-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

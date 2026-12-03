// Screenshots of "Copy last reply" (ADR-0150; docs/ux/main-window.md): the agent's menu with the entry, and the dialog with the reply,
// in both themes, from the demo window (its sample reply; nothing is sent). Needs the dev server, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-last-reply.mjs http://127.0.0.1:5199/ [outdir]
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
  const menu = page.getByRole('button', { name: 'Actions for claude · amber' }).first();
  await menu.hover();
  await menu.click();
  await page.getByRole('menuitem', { name: 'Copy last reply' }).waitFor({ timeout: 5000 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `last-reply-menu-${scheme}.png`), clip: { x: 0, y: 0, width: 720, height: 450 } });
  await page.getByRole('menuitem', { name: 'Copy last reply' }).click();
  await page.locator('[data-last-reply] pre').waitFor({ timeout: 5000 });
  await page.waitForTimeout(400);
  await page.screenshot({ path: join(out, `last-reply-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

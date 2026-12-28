// Screenshots of the frame colour per machine (ADR-0113 amendment; docs/ux/main-window.md), in both themes, from the web app's
// gallery (a machine card's colour row; the gallery knows four machines) and the demo window (an agent's pane bar with its machine's
// line). Needs the
// dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-machine-colour.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme });
  const page = await ctx.newPage();
  await page.goto(`${base}#/gallery`);
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  const card = page.locator('[data-machines] #machine-blackview').nth(scheme === 'dark' ? 0 : 1);
  await card.waitFor({ timeout: 15000 });
  await card.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  await card.screenshot({ path: join(out, `machine-frame-colour-card-${scheme}.png`) });
  await ctx.close();
  // An agent's pane bar in its machine's colour: the demo window (three machines), its agent on the Windows PC, at twice the scale so
  // the 2 px line shows.
  const demo = await browser.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: scheme, deviceScaleFactor: 2 });
  const p = await demo.newPage();
  await p.goto(`${base}#/demo`);
  await p.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await p.waitForTimeout(900);
  await p.keyboard.press('Escape');
  await p.locator('[role=tab]', { hasText: 'claude · teal' }).first().click();
  await p.locator('.pane-head__machine-mark:visible').first().waitFor();
  await p.waitForTimeout(400);
  await p.screenshot({ path: join(out, `machine-frame-colour-pane-${scheme}.png`), clip: { x: 272, y: 40, width: 630, height: 160 } });
  await demo.close();
}
await browser.close();

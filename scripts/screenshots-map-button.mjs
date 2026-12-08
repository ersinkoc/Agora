// Screenshots of the title bar's map button and the 3D Office it opens (ADR-0129; docs/ux/main-window.md), in both themes, from the demo
// window (nothing is sent). Needs the dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-map-button.mjs http://127.0.0.1:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chooseFrame } from './e2e-frame.mjs';
const base = process.argv[2] ?? 'http://127.0.0.1:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox', '--use-gl=angle', '--use-angle=swiftshader', '--enable-unsafe-swiftshader'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: scheme });
  // The map button is the old frame's (the window shell's top bar leaves the Office to the icon bar, t-4268).
  await chooseFrame(ctx, 'old');
  const page = await ctx.newPage();
  await page.goto(`${base}#/demo`);
  // The demo opens the "Needs you" card at once; Esc is Later.
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  const map = page.getByRole('button', { name: 'Map and 3D Office' });
  await map.hover();
  await page.waitForTimeout(400);
  await page.screenshot({ path: join(out, `title-map-button-${scheme}.png`), clip: { x: 720, y: 0, width: 720, height: 140 } });
  await map.click();
  await page.locator('.map-window').waitFor({ timeout: 15000 });
  await page.waitForTimeout(4000);
  await page.screenshot({ path: join(out, `title-map-office-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

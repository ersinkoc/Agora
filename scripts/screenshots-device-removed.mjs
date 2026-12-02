// Screenshots of Settings → This device for a browser its owner removed (audit F493 follow-up; docs/ux/settings.md), in both themes,
// from the settings demo with `?demo-removed` (nothing is sent).
// Needs the dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite preview --port 5287 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-device-removed.mjs http://localhost:5287/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5287/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme });
  const page = await ctx.newPage();
  await page.goto(`${base}?demo-removed#/gallery/settings/device`);
  await page.getByRole('button', { name: 'Start again with a new key' }).waitFor({ timeout: 15000 });
  await page.waitForTimeout(400);
  await page.screenshot({ path: join(out, `settings-device-removed-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

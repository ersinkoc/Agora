// Screenshots of how each machine reports it gates typing (ADR-0041 Amendment C, t-3922): the Machines place's rows of the demo window
// (Laptop asks each time, Build server asks because a device there is limited to projects, the Windows PC has not reported), in both
// themes; nothing is sent. Needs the dev server, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-machine-typing.mjs http://127.0.0.1:5199/ [outdir]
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
  await ctx.addInitScript(() => { localStorage.setItem('agora.shell', 'on'); localStorage.setItem('agora.shell.place', 'machines'); localStorage.removeItem('agora.shell.item'); });
  const page = await ctx.newPage();
  await page.goto(`${base}#/demo`);
  // The demo opens the "Needs you" card at once; Esc is Later.
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  const list = page.locator('.shell-machines');
  await list.locator('[data-machine-typing]').first().waitFor({ timeout: 15000 });
  await page.waitForTimeout(400);
  await list.screenshot({ path: join(out, `machine-typing-rows-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

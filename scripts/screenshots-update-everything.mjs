// Screenshots of "Update everything" (ADR-0019 Amendment C, C3c, t-5509; docs/ux/settings.md), in both themes, from the demo machines
// page with `?demo-update&demo-everything` (the demo hub runs 0.3.50 on the first machine, can restart into 0.3.51 and keeps it with
// `demo-release=ready`, or only knows of it with `demo-release=available`; nothing is sent).
// Needs the dev server (the demo machines page is a development page), and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5287 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-update-everything.mjs http://localhost:5287/ [outdir]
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
  for (const release of ['ready', 'available']) {
    await page.goto(`${base}?demo-update&demo-everything&demo-release=${release}#/machines`);
    // The demo opens the "Needs you" card at once; Esc is Later.
    await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
    await page.waitForTimeout(600);
    await page.keyboard.press('Escape');
    const open = page.locator('[data-release-everything]');
    await open.waitFor({ timeout: 15000 });
    await page.waitForTimeout(300);
    if (release === 'ready') await page.locator('.machines-release').screenshot({ path: join(out, `everything-line-${scheme}.png`) });
    await open.click();
    const dialog = page.getByRole('alertdialog');
    await dialog.waitFor({ timeout: 15000 });
    await page.waitForTimeout(300);
    await page.screenshot({ path: join(out, `everything-${release}-${scheme}.png`) });
    if (release !== 'ready') continue;
    // Sent: the hub's machine is asked first; your Agora and the other machines wait.
    await dialog.getByRole('button', { name: 'Update everything' }).click();
    await dialog.getByText('The machine is checking the update').waitFor({ timeout: 5000 });
    await page.waitForTimeout(300);
    await page.screenshot({ path: join(out, `everything-running-${scheme}.png`) });
  }
  await ctx.close();
}
await browser.close();

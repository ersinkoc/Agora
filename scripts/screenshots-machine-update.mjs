// Screenshots of updating one machine, then the whole fleet, from the window (ADR-0019 Amendment A, t-645; docs/ux/main-window.md),
// in both themes, from the demo machines page with `?demo-update` (the demo machines run 0.3.49 and take updates; the demo hub keeps 0.3.50; nothing is sent).
// Needs the dev server (the demo machines page is a development page), and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5287 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-machine-update.mjs http://localhost:5287/ [outdir]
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
  // Under the shell (S3, t-11051) a machine's updates are its Updates tab; the lines about every machine are on All machines.
  await page.goto(`${base}?demo-update#/machines/laptop/updates`);
  // The demo opens the "Needs you" card at once; Esc is Later.
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(600);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(600);
  // The cards say which machine updates itself, and why the other one set to does not (t-645 step 4).
  await page.locator('[data-self-update]').first().waitFor({ timeout: 5000 });
  await page.screenshot({ path: join(out, `machines-self-update-${scheme}.png`) });
  await page.getByRole('region', { name: 'Maintenance' }).getByRole('button', { name: 'Update to 0.3.50' }).click();
  const dialog = page.getByRole('alertdialog');
  await dialog.waitFor({ timeout: 15000 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `machine-update-${scheme}.png`) });
  await dialog.getByRole('button', { name: 'Update to 0.3.50' }).click();
  await dialog.getByText('The machine is checking the update').waitFor({ timeout: 5000 });
  await page.waitForTimeout(200);
  await page.screenshot({ path: join(out, `machine-update-sent-${scheme}.png`) });
  await dialog.getByRole('button', { name: 'Close' }).click();
  await dialog.waitFor({ state: 'detached', timeout: 5000 });
  // The whole fleet (t-645 step 3): the list first, then the first machine asked and the rest waiting their turn.
  await page.goto(`${base}?demo-update#/machines`);
  await page.getByRole('button', { name: 'Update machines…' }).click();
  const fleet = page.getByRole('alertdialog');
  await fleet.waitFor({ timeout: 15000 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `fleet-update-${scheme}.png`) });
  await fleet.getByRole('button', { name: /^Update \d+ machines$/ }).click();
  await fleet.getByText('Waiting for its turn.').first().waitFor({ timeout: 5000 });
  await page.waitForTimeout(500);
  await page.screenshot({ path: join(out, `fleet-update-running-${scheme}.png`) });
  // t-601: a Mac that has not come back from restarting into an update (`?demo-lan`): its card says macOS may be keeping it off the
  // local network.
  // The desktop's Machines place lists only the demo's own machines, so the Mac that has not come back is shot on the phone's Machines
  // page, which draws the same card from the same machine props.
  await ctx.close();
  const phoneCtx = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true, colorScheme: scheme, deviceScaleFactor: 2 });
  const phone = await phoneCtx.newPage();
  await phone.goto(`${base}?demo-update&demo-lan#/machines/studio`);
  await phone.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await phone.waitForTimeout(600);
  await phone.keyboard.press('Escape');
  const lanCard = phone.locator('#machine-studio');
  await lanCard.getByText(/macOS may be keeping .*Studio Mac.* off the local network/).waitFor({ timeout: 15000 });
  await lanCard.scrollIntoViewIfNeeded();
  await phone.waitForTimeout(300);
  await lanCard.screenshot({ path: join(out, `machine-local-network-${scheme}.png`) });
  await phoneCtx.close();
}
await browser.close();

// Screenshots of a machine's restart from the window (ADR-0019 Amendment D, t-6297), in both themes, from the demo window with
// `?demo-restart`: the laptop's Maintenance section with "Restart Agora on this machine", and its confirm. Nothing is sent. The laptop
// runs an agent confined to its folder: the confirm says it stops, and with `&demo-holder-confined` (ADR-0160 Amendment A decision 7,
// t-6584 step 8: the machine offers `node.holder.confined.v1`) that every agent keeps running.
// Needs the dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5211 --strictPort &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-machine-restart.mjs http://127.0.0.1:5211/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5211/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
let bad = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) bad++; };
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  // Under the shell (S3, t-11051) Maintenance is on the machine's Updates tab.
  await page.goto(`${base}?demo-restart#/machines/laptop/updates`);
  const card = page.locator('#machine-laptop');
  await card.waitFor({ timeout: 15000 });
  // The demo opens its "Needs you" card at once; Esc is Later.
  await page.locator('.attention-card').waitFor({ timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(600);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  const maintenance = page.getByRole('region', { name: 'Maintenance' });
  const item = maintenance.getByRole('button', { name: 'Restart Agora on this machine' });
  await item.waitFor({ timeout: 5000 });
  await maintenance.screenshot({ path: join(out, `machine-restart-maintenance-${scheme}.png`) });
  await item.click();
  const dialog = page.getByRole('alertdialog');
  await dialog.waitFor({ timeout: 15000 });
  await page.waitForTimeout(300);
  const text = (await dialog.innerText()).replace(/[\u2066-\u2069]/g, '').replace(/\s+/g, ' ');
  check(/Restart Agora on Laptop\?/.test(text) && /keep running/.test(text) && /Restart$/.test(text), `${scheme} dialog: "${text.slice(0, 120)}"`);
  check(/confined to its folder stops/.test(text), `${scheme} dialog: the confined agent stops`);
  await dialog.screenshot({ path: join(out, `machine-restart-dialog-${scheme}.png`) });
  await ctx.close();
  // The same machine, whose holder keeps its confined agents: every agent keeps running, none stops.
  const kept = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme, deviceScaleFactor: 2 });
  const p2 = await kept.newPage();
  await p2.goto(`${base}?demo-restart&demo-holder-confined#/machines/laptop/updates`);
  const card2 = p2.locator('#machine-laptop');
  await card2.waitFor({ timeout: 15000 });
  await p2.locator('.attention-card').waitFor({ timeout: 5000 }).catch(() => {});
  await p2.waitForTimeout(600);
  await p2.keyboard.press('Escape');
  await p2.waitForTimeout(300);
  await p2.getByRole('region', { name: 'Maintenance' }).getByRole('button', { name: 'Restart Agora on this machine' }).click();
  const dialog2 = p2.getByRole('alertdialog');
  await dialog2.waitFor({ timeout: 15000 });
  await p2.waitForTimeout(300);
  const text2 = (await dialog2.innerText()).replace(/[\u2066-\u2069]/g, '').replace(/\s+/g, ' ');
  check(/keep running/.test(text2) && !/stops/.test(text2), `${scheme} dialog, confined agents kept: "${text2.slice(0, 160)}"`);
  await dialog2.screenshot({ path: join(out, `machine-restart-dialog-confined-kept-${scheme}.png`) });
  await kept.close();
}
await browser.close();
process.exit(bad ? 1 : 0);

// Screenshots of a machine's restart from the window (ADR-0019 Amendment D, t-6297), in both themes, from the demo window with
// `?demo-restart`: the laptop's ⋯ menu with "Restart Agora on this machine", and its confirm. Nothing is sent.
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
  await page.goto(`${base}?demo-restart#/machines`);
  const card = page.locator('#machine-laptop');
  await card.waitFor({ timeout: 15000 });
  // The demo opens its "Needs you" card at once; Esc is Later.
  await page.locator('.attention-card').waitFor({ timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(600);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  await card.locator('button[aria-haspopup="menu"]').last().click();
  const item = page.getByRole('menuitem', { name: 'Restart Agora on this machine' });
  await item.waitFor({ timeout: 5000 });
  const menu = page.getByRole('menu');
  await page.waitForTimeout(300);
  const box = await card.boundingBox();
  const menuBox = await menu.boundingBox();
  if (box && menuBox) {
    const x = Math.min(box.x, menuBox.x) - 8, y = Math.min(box.y, menuBox.y) - 8;
    await page.screenshot({ path: join(out, `machine-restart-menu-${scheme}.png`), clip: { x, y, width: Math.max(box.x + box.width, menuBox.x + menuBox.width) - x + 8, height: Math.max(box.y + box.height, menuBox.y + menuBox.height) - y + 8 } });
  }
  await item.click();
  const dialog = page.getByRole('alertdialog');
  await dialog.waitFor({ timeout: 15000 });
  await page.waitForTimeout(300);
  const text = (await dialog.innerText()).replace(/[\u2066-\u2069]/g, '').replace(/\s+/g, ' ');
  check(/Restart Agora on Laptop\?/.test(text) && /keep running/.test(text) && /Restart$/.test(text), `${scheme} dialog: "${text.slice(0, 120)}"`);
  await dialog.screenshot({ path: join(out, `machine-restart-dialog-${scheme}.png`) });
  await ctx.close();
}
await browser.close();
process.exit(bad ? 1 : 0);

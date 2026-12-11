// Screenshots of a machine the owner named (ADR-0073 Amendment A, t-6196), in both themes, from the demo window with `?demo-renamed`:
// the laptop's card says "Build server" with its host name and id beside it, and its Rename dialog. Nothing is sent.
// Needs the dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5211 --strictPort &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-machine-rename.mjs http://127.0.0.1:5211/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5211/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
let bad = 0;
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  await page.goto(`${base}?demo-renamed#/machines`);
  const card = page.locator('#machine-laptop');
  await card.waitFor({ timeout: 15000 });
  // The demo opens its "Needs you" card at once; Esc is Later.
  await page.locator('.attention-card').waitFor({ timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(600);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  const head = (await card.locator('.machine-card__head').innerText()).replace(/\s+/g, ' ');
  // The name alone on the title line; the host name on the facts line (its id is the same name, so said once).
  const ok = /^Build server Linux · Laptop · heard/.test(head);
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${scheme} card: "${head.slice(0, 80)}"`);
  if (!ok) bad++;
  await page.waitForTimeout(300);
  await card.screenshot({ path: join(out, `machine-renamed-card-${scheme}.png`) });
  await card.locator('button[aria-haspopup="menu"]').last().click();
  await page.getByRole('menuitem', { name: 'Rename…' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.waitFor({ timeout: 15000 });
  await page.waitForTimeout(300);
  await dialog.screenshot({ path: join(out, `machine-rename-dialog-${scheme}.png`) });
  await ctx.close();
}
await browser.close();
process.exit(bad ? 1 : 0);

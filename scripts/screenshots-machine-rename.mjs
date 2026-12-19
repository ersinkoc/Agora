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
  await page.goto(`${base}?demo-renamed#/machines/laptop`);
  const card = page.locator('#machine-laptop');
  await card.waitFor({ timeout: 15000 });
  // The demo opens its "Needs you" card at once; Esc is Later.
  await page.locator('.attention-card').waitFor({ timeout: 5000 }).catch(() => {});
  await page.waitForTimeout(600);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  // Under the shell (S3, t-11051) a machine's Overview shows the name as the card's label and its facts line (host name beside it).
  const name = await card.getAttribute('aria-label');
  const facts = (await card.locator('p').first().innerText()).replace(/\s+/g, ' ');
  const ok = name === 'Build server' && /^Linux · Laptop · heard/.test(facts);
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${scheme} card: "${name}" / "${facts.slice(0, 80)}"`);
  if (!ok) bad++;
  await page.waitForTimeout(300);
  await card.screenshot({ path: join(out, `machine-renamed-card-${scheme}.png`) });
  // Rename is on the machine's Settings tab, which has its own address.
  await page.goto(`${base}?demo-renamed#/machines/laptop/settings`);
  await page.getByRole('region', { name: 'Machine settings' }).getByRole('button', { name: 'Rename…' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.waitFor({ timeout: 15000 });
  await page.waitForTimeout(300);
  await dialog.screenshot({ path: join(out, `machine-rename-dialog-${scheme}.png`) });
  await ctx.close();
}
await browser.close();
process.exit(bad ? 1 : 0);

// Screenshots of an agent's own update from the window (ADR-0166), in both themes, on the web app's demo data (nothing is sent: the demo
// machines answer with their own plans). t-5518 step 2: Machines › a machine lists its agents' updates; t-6307: Claude Code's Update is
// refused there as npm 12 would refuse it, with the command that updates it by hand; "Update all agents" on the Machines head, its plans
// and how each ended; Settings → Agents' line that links there; the phone's Machines page. Needs the dev server or a built app, and
// playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-agent-self-update.mjs http://127.0.0.1:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
const demo = `${base}?demo-agent-updates`;
const listOf = (page) => page.locator('[data-machine-agent-updates]');
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, colorScheme: scheme });
  await ctx.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the demo then asks loudly */ } });
  const page = await ctx.newPage();
  // Machines › Laptop › Updates (S3, t-11051): its agents' updates.
  await page.goto(`${demo}#/machines/laptop/updates`);
  const list = listOf(page);
  await list.locator('.install-row').first().waitFor({ timeout: 15000 });
  await list.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `machine-agent-updates-${scheme}.png`) });
  await list.locator('.install-row', { hasText: 'Claude Code' }).getByRole('button', { name: /^Update$/ }).click();
  const dialog = page.locator('.install-dialog');
  await dialog.getByText('was installed with npm').waitFor({ timeout: 5000 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `machine-agent-update-npm-${scheme}.png`) });
  await page.keyboard.press('Escape');
  // Every machine: "Update all agents" on the head, every plan first, then how each ended.
  await page.goto(`${demo}#/machines`);
  await page.getByRole('button', { name: 'Update all agents' }).click();
  const all = page.locator('[data-self-update-all]');
  await all.getByRole('button', { name: /^Update \d+ agents?$/ }).and(all.locator('button:not([disabled])')).waitFor({ timeout: 15000 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `machine-agent-update-all-${scheme}.png`) });
  await all.getByRole('button', { name: /^Update \d+ agents?$/ }).click();
  await all.getByRole('button', { name: 'Close' }).waitFor({ timeout: 30000 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `machine-agent-update-all-done-${scheme}.png`) });
  await page.keyboard.press('Escape');
  // Settings → Agents says where they went.
  await page.goto(`${base}#/gallery/settings/agents`);
  const link = page.locator('[data-self-update-link]');
  await link.waitFor({ timeout: 15000 });
  await link.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `settings-agent-self-update-link-${scheme}.png`) });
  await ctx.close();
  // The phone: the chosen machine's list under the cards.
  const phone = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, colorScheme: scheme, isMobile: true, hasTouch: true });
  await phone.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the demo then asks loudly */ } });
  const p = await phone.newPage();
  await p.goto(`${demo}#/machines/laptop`);
  const plist = listOf(p);
  await plist.locator('.install-row').first().waitFor({ timeout: 15000 });
  await plist.scrollIntoViewIfNeeded();
  await p.waitForTimeout(300);
  await p.screenshot({ path: join(out, `phone-machine-agent-updates-${scheme}.png`) });
  await phone.close();
}
await browser.close();

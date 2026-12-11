// Screenshots of an agent's own update from the window (ADR-0166; Settings → Agents, "Update agents on this machine"), in both themes,
// from the web app's gallery (nothing is sent: the gallery's machine answers with its own plans). t-6307: Claude Code's Update is
// refused there as npm 12 would refuse it, with the command that updates it by hand. t-5518 (1): "Update all agents", its plans and how
// each ended. Needs the dev server or a built app, and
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
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, colorScheme: scheme });
  const page = await ctx.newPage();
  await page.goto(`${base}#/gallery/settings/agents`);
  const list = page.locator('section', { has: page.getByRole('heading', { name: 'Update agents on this machine' }) }).first();
  await list.waitFor({ timeout: 15000 });
  await list.scrollIntoViewIfNeeded();
  await list.locator('.install-row', { hasText: 'Claude Code' }).getByRole('button', { name: /^Update$/ }).click();
  const dialog = page.locator('.install-dialog');
  await dialog.getByText('was installed with npm').waitFor({ timeout: 5000 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `settings-agent-self-update-npm-${scheme}.png`) });
  await page.keyboard.press('Escape');
  // t-5518 (1): "Update all agents": every plan first, then how each ended.
  await page.locator('[data-update-all-agents]').scrollIntoViewIfNeeded();
  await page.getByRole('button', { name: 'Update all agents' }).click();
  const all = page.locator('[data-self-update-all]');
  await all.getByRole('button', { name: /^Update \d+ agents?$/ }).and(all.locator('button:not([disabled])')).waitFor({ timeout: 15000 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `settings-agent-update-all-${scheme}.png`) });
  await all.getByRole('button', { name: /^Update \d+ agents?$/ }).click();
  await all.getByRole('button', { name: 'Close' }).waitFor({ timeout: 30000 });
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `settings-agent-update-all-done-${scheme}.png`) });
  await page.keyboard.press('Escape');
  await ctx.close();
}
await browser.close();

// Screenshots of choosing an agent account in the start window, and of an agent's pane naming its account (ADR-0134 decision 4, M3.10;
// docs/ux/main-window.md), in both themes, from the development page's demo (the demo machine has two Codex accounts; nothing is sent).
// Needs the dev server (the demo start window is a development page), and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5287 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-agent-account.mjs http://localhost:5287/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5287/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, colorScheme: scheme });
  const page = await ctx.newPage();
  await page.goto(`${base}#/demo`);
  await page.locator('.fleet-summary').waitFor({ timeout: 15000 });
  await page.locator('.attention-card').waitFor({ timeout: 5000 }).then(() => page.keyboard.press('Escape')).catch(() => {});
  await page.getByRole('button', { name: 'Start an agent', exact: true }).locator('visible=true').first().click();
  const dialog = page.getByRole('dialog', { name: 'Start an agent' });
  await dialog.waitFor({ timeout: 15000 });
  await dialog.getByRole('button', { name: 'Use this folder' }).click();
  await dialog.getByRole('radio', { name: 'Codex' }).click();
  const row = dialog.locator('[data-start-account=""]');
  await row.waitFor({ timeout: 10000 });
  await row.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `start-account-${scheme}.png`) });
  await row.locator('select').selectOption('acct-fedcba9876543210');
  await dialog.locator('[data-start-account-login]').waitFor({ timeout: 5000 });
  await page.waitForTimeout(200);
  await page.screenshot({ path: join(out, `start-account-needs-login-${scheme}.png`) });
  await page.keyboard.press('Escape');
  // The Codex agent's pane names the account it runs under.
  await dialog.waitFor({ state: 'detached', timeout: 5000 });
  await page.getByText('codex · teal', { exact: true }).locator('visible=true').first().click();
  await page.locator('[data-account]').locator('visible=true').first().waitFor({ timeout: 15000 });
  await page.waitForTimeout(400);
  await page.screenshot({ path: join(out, `agent-account-chip-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

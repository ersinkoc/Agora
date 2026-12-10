// Screenshots of installing an agent from the window (ADR-0142; Settings → Agents, "Install on this machine", and M2.9's Install on an
// agent's card under "Add an agent"), in both themes, from the
// web app's gallery (nothing is sent: the gallery's machine answers with its own list and plan). Needs the dev server or a built app, and
// playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-agent-install.mjs http://127.0.0.1:5199/ [outdir]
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
  const list = page.getByRole('heading', { name: 'Install on this machine' });
  await list.waitFor({ timeout: 15000 });
  await list.scrollIntoViewIfNeeded();
  await page.waitForTimeout(400);
  await page.screenshot({ path: join(out, `settings-agent-install-list-${scheme}.png`) });
  await page.getByRole('button', { name: 'Update' }).click();
  const dialog = page.getByRole('alertdialog');
  await dialog.getByText('Goes to').waitFor();
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `settings-agent-install-plan-${scheme}.png`) });
  await dialog.getByRole('button', { name: 'Update' }).click();
  await dialog.getByText(/^Installed Codex/).waitFor({ timeout: 5000 });
  await page.screenshot({ path: join(out, `settings-agent-install-done-${scheme}.png`) });
  await dialog.getByRole('button', { name: 'Close' }).click();
  // ADR-0142 item 6: the list names a version below the installed one.
  await page.getByRole('button', { name: 'Go back to 0.8.5' }).click();
  await dialog.getByText('Goes to').waitFor();
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `settings-agent-go-back-${scheme}.png`) });
  await dialog.getByRole('button', { name: 'Not now' }).click();
  // ADR-0142 Amendment A: a version the machine keeps, switched back to without a download.
  await page.getByRole('button', { name: 'Go back to 2.0.4' }).click();
  await dialog.getByText('Goes to').waitFor();
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `settings-agent-go-back-kept-${scheme}.png`) });
  await dialog.getByRole('button', { name: 'Not now' }).click();
  // M2.9: an ACP registry agent the machine does not have, on its list: its card under "Add an agent" offers Install, the same plan.
  const goose = page.locator('.set-kind', { has: page.locator('.set-kind__title', { hasText: /^goose$/ }) });
  // t-5516: "Add an agent" is folded until opened.
  const add = page.locator('details.set-kinds-add', { has: goose });
  if (await add.count() > 0 && await add.evaluate((d) => !d.open)) await add.locator('xpath=./summary').click();
  await goose.locator('summary').click();
  await goose.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `settings-agent-card-install-${scheme}.png`) });
  await goose.getByRole('button', { name: 'Install' }).click();
  await dialog.getByText('Goes to').waitFor();
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `settings-agent-card-install-plan-${scheme}.png`) });
  await dialog.getByRole('button', { name: 'Not now' }).click();
  await ctx.close();
}
await browser.close();

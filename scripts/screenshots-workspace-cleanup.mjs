// Screenshots of a machine's workspace clean-up (ADR-0064 decision 3; docs/ux/main-window.md, "My machines"), in both themes, from the
// web app's gallery (nothing is sent: the gallery's machine answers with its own listing). Needs the dev server or a built app, and
// playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-workspace-cleanup.mjs http://127.0.0.1:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme });
  const page = await ctx.newPage();
  await page.goto(`${base}#/gallery`);
  // The gallery opens the "Needs you" card at once; Esc is Later.
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  // The gallery draws a dark and a light section; the dialog opens on the page itself, in the page's scheme.
  const card = page.locator('[data-machines] #machine-blackview').nth(scheme === 'dark' ? 0 : 1);
  await card.waitFor({ timeout: 15000 });
  await card.scrollIntoViewIfNeeded();
  await card.hover();
  await card.locator('button[aria-label^="More for"]').click();
  await page.getByRole('menuitem', { name: 'Clean up workspaces' }).click();
  const dialog = page.getByRole('alertdialog');
  await dialog.getByText('Can go (2)').waitFor();
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `machines-workspace-cleanup-${scheme}.png`) });
  await dialog.getByRole('button', { name: /^Remove 2 workspaces/ }).click();
  await dialog.getByText(/freed/).waitFor();
  await page.screenshot({ path: join(out, `machines-workspace-cleanup-done-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

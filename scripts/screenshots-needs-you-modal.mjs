// Screenshots of "Needs you" as the window shell draws it (docs/ux/main-window.md, "Needs you, loudly"), in both themes, from the web
// app's demo window (no hub): Home's card for the first request, the Needs you place with that request open, and Settings > Notifications.
// The shell keeps the floating card and banner quiet on its places (App.tsx: `quiet={shellDrawn && showsHome}`); those two are drawn in
// the gallery (#/gallery) and the visual check covers them. The demo has one plain request; to see Home's card for a request that is only
// reviewed, run with REVIEW=1 against a window whose demo request is a start request. Needs the dev server or a built app, and
// playwright-core with a Chromium:
//   cd apps/web && npx vite --host 127.0.0.1 --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-needs-you-modal.mjs http://127.0.0.1:5199/ [outdir]
// Without outdir the shots replace the ones in docs/screenshots/needs-you-modal: give an outdir for a trial run.
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/screenshots/needs-you-modal', import.meta.url));
mkdirSync(out, { recursive: true });
const review = process.env.REVIEW === '1';
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
// Shots wait for a place's entrance to finish, so none is caught half faded in.
const shot = (page, name) => page.screenshot({ path: join(out, name), animations: 'disabled' });
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
try {
  for (const scheme of ['dark', 'light']) {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: scheme });
    const page = await ctx.newPage();
    page.setDefaultTimeout(10000);
    await page.goto(`${base}#/demo`);
    // The shell's icon bar, then Home's card for the first request ("N more in Needs you" when more wait).
    const bar = page.locator('nav.shell-bar');
    await bar.waitFor();
    await bar.getByRole('button', { name: /^Home\b/ }).click();
    await page.locator('main .fleet-ask').first().waitFor();
    await page.waitForTimeout(900); // past the dwell, so the buttons look ready
    await shot(page, `${review ? 'card-review' : 'card-answer'}-${scheme}.png`);
    if (!review) {
      // The Needs you place opens on the request that expires first, with its answer buttons.
      await bar.getByRole('button', { name: /^Needs you\b/ }).click();
      await page.locator('.shell-crumb__place', { hasText: 'Needs you' }).waitFor();
      await page.getByRole('button', { name: 'Allow', exact: true }).first().waitFor();
      await shot(page, `needs-you-${scheme}.png`);
      // How this window tells you: Settings > Notifications.
      await bar.getByRole('button', { name: /^Settings\b/ }).click();
      await page.getByRole('button', { name: 'Notifications', exact: true }).or(page.getByRole('link', { name: 'Notifications', exact: true })).first().click();
      await page.getByRole('heading', { name: 'Notifications', exact: true }).waitFor();
      await shot(page, `settings-notifications-${scheme}.png`);
    }
    await ctx.close();
  }
} finally {
  await browser.close();
}

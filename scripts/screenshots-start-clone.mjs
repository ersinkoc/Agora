// Screenshots of a new folder and a repository clone in Start an agent (ADR-0171, t-5890 step 3), in both themes, from the web app's
// development page (no hub: its demo machines offer both, `apps/web/src/demoClone.ts`; nothing is sent). Needs the dev server and
// playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-start-clone.mjs http://127.0.0.1:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { openStart } from './browser-harness.mjs';
const base = process.argv[2] ?? 'http://127.0.0.1:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 900 }, colorScheme: scheme });
  const page = await ctx.newPage();
  await page.goto(base);
  await openStart(page);
  const start = page.getByRole('dialog', { name: 'Start an agent' });
  await start.waitFor();
  // The folder browser with "New folder…", then the name being typed.
  await start.getByRole('button', { name: 'Browse folders', exact: true }).click();
  await start.getByRole('button', { name: 'New folder…', exact: true }).click();
  await start.getByRole('textbox', { name: 'Folder name' }).fill('payments-api');
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `start-new-folder-${scheme}.png`) });
  // A name that is there already: the machine's refusal in words.
  await start.getByRole('textbox', { name: 'Folder name' }).fill('exists');
  await start.getByRole('button', { name: 'Make folder', exact: true }).click();
  await start.locator('[data-new-folder] [role=alert]').waitFor();
  await page.screenshot({ path: join(out, `start-new-folder-exists-${scheme}.png`) });
  await start.getByRole('button', { name: "Don't make a folder", exact: true }).click();
  // The clone form, then a clone on its way.
  await start.getByRole('button', { name: 'Close the folder list', exact: true }).click();
  await start.getByRole('button', { name: 'Clone a repository', exact: true }).click();
  const form = start.locator('[data-clone-repo]');
  await form.getByRole('textbox').first().fill('acme/payments-api');
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(out, `start-clone-form-${scheme}.png`) });
  await form.getByRole('button', { name: 'Clone', exact: true }).click();
  await form.getByText(/Receiving objects:\s+78%/).waitFor({ timeout: 15000 });
  await page.screenshot({ path: join(out, `start-clone-progress-${scheme}.png`) });
  await form.getByRole('button', { name: 'Cancel the clone', exact: true }).click();
  // A private repository the machine cannot fetch.
  await form.getByRole('textbox').first().fill('acme/private-tools');
  await form.getByRole('button', { name: 'Clone', exact: true }).click();
  await form.getByRole('alert').filter({ hasText: /sign/i }).first().waitFor({ timeout: 15000 });
  await page.waitForTimeout(200);
  await page.screenshot({ path: join(out, `start-clone-auth-${scheme}.png`) });
  await ctx.close();
}
await browser.close();

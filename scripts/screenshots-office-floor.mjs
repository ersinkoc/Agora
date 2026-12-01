// Screenshots of the 3D Office over the whole window, the campus and a full floor whose desk labels must not cover each other (t-634;
// docs/ux/main-window.md), in both themes, with a throw-away hub and node and six Shell agents (browser-harness).
//   PW_DIR=<dir with node_modules/playwright-core> AGORA_PERF_BIN=<agora> node scripts/screenshots-office-floor.mjs [outdir]
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startStack } from './browser-harness.mjs';

const out = process.argv[2] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const stack = await startStack({ viewport: { width: 1440, height: 900 } });
const { page, run, proj, origin } = stack;
try {
  for (let i = 0; i < 6; i++) run(['agent', 'start', 'shell', '--cwd', proj]);
  for (const scheme of ['dark', 'light']) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.goto(`${origin}/#/`);
    await page.reload();
    await page.getByRole('button', { name: 'Map and 3D Office' }).click();
    await page.locator('.map-window').waitFor();
    await page.waitForTimeout(4000);
    await page.screenshot({ path: join(out, `office-window-campus-${scheme}.png`) });
    await page.locator('[data-point="[\\"laptop\\"]"]').first().click({ force: true });
    await page.waitForTimeout(2500);
    await page.locator('[data-point^="[\\"laptop\\",\\""]').first().click({ force: true });
    await page.waitForTimeout(3500);
    await page.screenshot({ path: join(out, `office-window-floor-${scheme}.png`) });
    await page.keyboard.press('Escape');
  }
} finally {
  await stack.close();
}

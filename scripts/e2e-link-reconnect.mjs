// The hub stops, the command palette offers Reconnect only while the link is down, and running it reconnects once the hub is back.
//   PW_DIR=<dir with node_modules/playwright-core> AGORA_PERF_BIN=<agora> node scripts/e2e-link-reconnect.mjs
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

const shots = process.env.E2E_SHOTS_DIR;
if (shots) mkdirSync(shots, { recursive: true });

const stack = await startStack({
  viewport: { width: 1440, height: 900 },
  ...(process.env.AGORA_PERF_WEB ? { web: process.env.AGORA_PERF_WEB } : {}),
});
const { errors, page, origin } = stack;
let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };

try {
  await page.emulateMedia({ colorScheme: 'dark' });
  await page.goto(`${origin}/#/`);
  await page.locator('.ide, nav.shell-bar').first().waitFor({ timeout: 20000 });

  // 1. Connected: Reconnect is not offered in the palette.
  await page.keyboard.press('Control+k');
  await page.locator('.palette').waitFor({ timeout: 10000 });
  check((await page.locator('#palette-link\\.reconnect').count()) === 0, 'Reconnect is absent while connected');
  await page.keyboard.press('Escape');

  // 2. Hub stops: window shows offline banner and palette offers Reconnect.
  await stack.stopHub();
  await page.getByText('Cannot reach your Agora').first().waitFor({ timeout: 20000 });
  await page.keyboard.press('Control+k');
  await page.locator('.palette').waitFor({ timeout: 10000 });
  await page.locator('.palette input').fill('Reconnect');
  const reconnect = page.locator('#palette-link\\.reconnect');
  await reconnect.waitFor({ timeout: 10000 });
  check((await reconnect.locator('.palette__label').textContent()) === 'Reconnect', 'Reconnect is listed while disconnected');

  if (shots) {
    await page.screenshot({ path: join(shots, 'reconnect-palette-dark.png') });
    await page.evaluate(() => { document.documentElement.dataset.theme = 'light'; });
    await page.waitForTimeout(300);
    await page.screenshot({ path: join(shots, 'reconnect-palette-light.png') });
    await page.evaluate(() => { delete document.documentElement.dataset.theme; });
  }

  // 3. Hub restarts and Reconnect runs from the palette: window reconnects.
  stack.startHub();
  await reconnect.click();
  await page.getByText('Cannot reach your Agora').first().waitFor({ state: 'detached', timeout: 20000 });
  await page.waitForTimeout(1500);
  check(true, 'Reconnect command restores the live link');

  await page.keyboard.press('Control+k');
  await page.locator('.palette').waitFor({ timeout: 10000 });
  check((await page.locator('#palette-link\\.reconnect').count()) === 0, 'Reconnect disappears once reconnected');
  await page.keyboard.press('Escape');

  if (errors.length) check(false, `no page errors (${errors.join('; ')})`);
  if (failed) process.exitCode = 1;
} finally {
  await stack.close();
}

// t-12064: the demo's machines are the same list on the desktop's Machines place and on the phone's Machines page. `?demo-update&demo-lan` adds a Mac
// (Studio Mac) to the demo's own machines; it was drawn on the phone only, because the place read the plain demo list.
// The demo pages are development pages (the dev server). With apps/web's dependencies installed and a Chromium:
//   PW_DIR=<dir containing node_modules/playwright-core> CHROME=<chrome> node scripts/e2e-demo-machines.mjs
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const { createServer } = await import(pathToFileURL(createRequire(join(web, 'package.json')).resolve('vite')).href);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const executablePath = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { host: '127.0.0.1', port: 0, watch: null } });
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/`;
const browser = await pw.chromium.launch({ executablePath, args: ['--no-sandbox'] });
const failures = [];
try {
  for (const [label, viewport, touch] of [['desktop', { width: 1280, height: 860 }, false], ['phone', { width: 390, height: 844 }, true]]) {
    for (const flags of ['?demo-update&demo-lan']) {
      const ctx = await browser.newContext({ viewport, hasTouch: touch, isMobile: touch });
      const page = await ctx.newPage();
      await page.goto(`${base}${flags}#/machines`);
      await page.waitForTimeout(800);
      await page.keyboard.press('Escape');
      const seen = await page.getByText('Studio Mac').first().waitFor({ state: 'attached', timeout: 8000 }).then(() => true, () => false);
      if (!seen) failures.push(`${label} ${flags}: Studio Mac is not listed`);
      // What every other demo shows is still there.
      if (!await page.getByText('Laptop').first().waitFor({ state: 'attached', timeout: 3000 }).then(() => true, () => false)) failures.push(`${label} ${flags}: the demo's own machine is gone`);
      await ctx.close();
    }
  }
  assert.deepEqual(failures, []);
  console.log('ok demo machines: the desktop place and the phone page list the same machines');
} finally {
  await browser.close();
  await server.close();
}

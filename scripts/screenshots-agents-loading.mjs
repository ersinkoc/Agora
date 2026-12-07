// t-4149: Agents while the window waits for the hub, on the web app's own development page (Vite). A hub token makes the page talk to a
// hub, and the hub's websocket is held open without a word, so the window stays "connecting" and knows nothing. Checks in Chromium that
// nothing grey shows before 300 ms, that the list's and the pane's shapes show after, and that they are still under reduced motion; then
// writes docs/ux/screens/agents-loading-*, dark and light. Exit 1 on a failed check.
//   cd apps/web && npm ci
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-agents-loading.mjs [--check-only]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const out = fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const checkOnly = process.argv.includes('--check-only');
const requireWeb = createRequire(join(web, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')).href);
const { chromium } = createRequire(join(process.env.PW_DIR, 'x.js'))('playwright-core');

const server = await createServer({ root: web, logLevel: 'error', server: { port: 0, host: '127.0.0.1', hmr: false } });
await server.listen();
const base = server.resolvedUrls.local[0];
const browser = await chromium.launch({ executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox'] });
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
try {
  for (const [theme, motion] of [['dark', 'no-preference'], ['light', 'no-preference'], ['dark', 'reduce']]) {
    const context = await browser.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: theme, reducedMotion: motion });
    await context.addInitScript(() => {
      localStorage.setItem('agora.shell', 'on');
      localStorage.setItem('agora.shell.place', 'agents');
    });
    const page = await context.newPage();
    // The hub's websocket opens and never says a word: no Welcome, no snapshot.
    await page.routeWebSocket(/.*/, () => {});
    await page.goto(`${base}#token=t-4149`);
    const list = page.locator('[data-loading="list"]');
    await list.waitFor({ state: 'attached', timeout: 30000 });
    const early = await page.locator('.skeleton').count();
    check(early === 0, `${theme}/${motion}: nothing grey right away (${early})`);
    await page.locator('[data-loading="pane"] .skeleton').first().waitFor({ timeout: 5000 });
    const rows = await list.locator('.skeleton').count();
    const pane = await page.locator('[data-loading="pane"] .skeleton').count();
    check(rows > 3 && pane > 1, `${theme}/${motion}: the list (${rows}) and the pane (${pane}) show their shape after 300 ms`);
    check(!(await page.getByText('No machines', { exact: false }).count()), `${theme}/${motion}: the list does not say there are no machines`);
    const animation = await page.locator('.skeleton').first().evaluate((e) => getComputedStyle(e).animationName);
    check(motion === 'reduce' ? animation === 'none' : animation !== 'none', `${theme}/${motion}: the shape's pulse is ${animation}`);
    if (!checkOnly && motion !== 'reduce') await page.screenshot({ path: join(out, `agents-loading-${theme}.png`) });
    await context.close();
  }
} finally {
  await browser.close();
  await server.close();
}
process.exit(failed ? 1 : 0);

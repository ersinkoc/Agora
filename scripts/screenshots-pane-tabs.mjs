// t-3977 (the pane strip, slice A): the pane tabs on the web app's own development page (Vite, demo agents, no hub). Opens enough agents
// as tabs of one group that they do not fit, then checks in Chromium that the "more" button reads "+N" (N the tabs cut off), that a tab's
// close button shows on the tab in front and on a hovered tab only, and that no pane tab's name is wider than 160 px (10rem; t-5159 moved the cap from the tab to its name); then writes
// docs/ux/screens/pane-tabs-*, dark and light. Exit 1 on a failed check.
//   cd apps/web && npm ci
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-pane-tabs.mjs [--check-only]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const out = fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const checkOnly = process.argv.includes('--check-only');
const requireWeb = createRequire(join(web, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')).href);
const { chromium } = createRequire(join(process.env.PW_DIR, 'x.js'))('playwright-core');

const server = await createServer({ root: web, logLevel: 'error', server: { port: 0, host: '127.0.0.1' } });
await server.listen();
const base = server.resolvedUrls.local[0];
const browser = await chromium.launch({ executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox'] });
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
try {
  for (const theme of ['dark', 'light']) {
    const context = await browser.newContext({ viewport: { width: 1180, height: 760 }, colorScheme: theme });
    await context.addInitScript((theme) => {
      localStorage.setItem('agora.shell', 'on');
      localStorage.setItem('agora.shell.place', 'agents');
    }, theme);
    const page = await context.newPage();
    await page.goto(base);
    // Each demo agent in the list opens as a tab of the one group, until they no longer fit.
    const rows = page.locator('button[data-agent-row][aria-pressed="false"]');
    await rows.first().waitFor({ timeout: 30000 });
    // A click opens an agent (`aria-pressed` turns true), so the first closed one is always next.
    for (let i = 0; i < 9 && (await rows.count()); i++) await rows.first().click();
    await page.waitForTimeout(500);
    const tabs = page.locator('.tab-strip .pane-tab');
    const n = await tabs.count();
    check(n >= 2, `${theme}: the pane strip holds ${n} tabs`);
    const widest = Math.max(...(await tabs.evaluateAll((els) => els.map((e) => e.querySelector('[data-pane-name]')?.getBoundingClientRect().width ?? 0))));
    check(widest <= 160.5, `${theme}: no pane tab's name is wider than 160 px (widest ${widest.toFixed(1)})`);
    const opacity = (sel) => tabs.evaluateAll((els, sel) => els.map((e) => getComputedStyle(e.querySelector(sel)).opacity), '.pane-tab__close');
    const shown = await opacity();
    const front = await tabs.evaluateAll((els) => els.map((e) => e.getAttribute('aria-selected') === 'true'));
    check(shown.every((o, i) => (front[i] ? o === '1' : o === '0')), `${theme}: only the tab in front shows its close (${shown.join(',')})`);
    const more = page.locator('.tab-more');
    if (await more.count()) {
      const hidden = await tabs.evaluateAll((els) => els.filter((e) => e.hasAttribute('data-cut')).length);
      const text = (await more.innerText()).trim();
      check(hidden === 0 ? text === '' : text === `+${hidden}`, `${theme}: the "more" button reads "${text}" for ${hidden} tabs out of sight`);
    } else check(true, `${theme}: every tab fits, no "more" button`);
    const strip = page.locator('.pane-bar').first();
    if (!checkOnly) await strip.screenshot({ path: join(out, `pane-tabs-strip-${theme}.png`) });
    const back = page.locator('.tab-strip .pane-tab[aria-selected="false"]').first();
    if (await back.count()) {
      await back.hover();
      await page.waitForTimeout(200);
      check((await back.locator('.pane-tab__close').evaluate((e) => getComputedStyle(e).opacity)) === '1', `${theme}: a hovered tab shows its close`);
      if (!checkOnly) await strip.screenshot({ path: join(out, `pane-tabs-hover-${theme}.png`) });
    }
    if (await more.count()) {
      await more.click();
      await page.waitForTimeout(200);
      if (!checkOnly) await page.screenshot({ path: join(out, `pane-tabs-more-${theme}.png`), clip: { x: 0, y: 0, width: 1180, height: 420 } });
      await page.keyboard.press('Escape');
    }
    // Slices B and C: the pane's views, and its ⋯ with the terminal's choices and the agent's own rows.
    const tools = page.locator('.pane-bar').first().locator('[aria-haspopup=menu]').last();
    await tools.click();
    await page.waitForTimeout(200);
    const menuRows = await page.locator('[role^=menuitem]').allInnerTexts();
    check(menuRows.some((r) => r.includes('Smaller text')) && menuRows.some((r) => r.includes('Close pane')), `${theme}: ⋯ holds the terminal's choices and Close pane (${menuRows.length} rows)`);
    if (!checkOnly) await page.screenshot({ path: join(out, `pane-tools-menu-${theme}.png`), clip: { x: 360, y: 0, width: 820, height: 760 } });
    await page.keyboard.press('Escape');
    await context.close();
  }
} finally {
  await browser.close();
  await server.close();
}
console.log(failed ? `${failed} check(s) failed` : 'all checks passed');
process.exit(failed ? 1 : 0);

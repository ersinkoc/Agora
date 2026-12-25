// Screenshots of a pause of a machine's agents (ADR-0210), in both themes, wide and on a phone, from the demo window with
// `?demo-pause=<phase>`: the machine's page while the agents finish, when the time is over and when they are paused, the dialog that
// asks for it, and where it starts on a machine and on a project. Nothing is sent. Needs the dev server (a built app has no demo) and playwright-core with a Chromium:
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-agents-pause.mjs http://127.0.0.1:5211/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5211/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
let bad = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) bad++; };
const fits = (page) => page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth);
const open = async (scheme, width, height, address, ready = '#machine-laptop') => {
  const ctx = await browser.newContext({ viewport: { width, height }, colorScheme: scheme, deviceScaleFactor: 2 });
  const page = await ctx.newPage();
  await page.goto(`${base}?${address}`);
  await page.locator(ready).first().waitFor({ timeout: 15000 });
  await page.locator('.attention-card').waitFor({ timeout: 2000 }).catch(() => {});
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  return { ctx, page };
};
const PRESSES = { waiting: ['Stop now', 'Cancel the pause'], asking: ['Wait 5 more minutes', 'Stop them anyway', 'Cancel the pause'], paused: ['Resume all'] };
await Promise.all(['dark', 'light'].flatMap((scheme) => [['wide', 1280, 860], ['phone', 390, 844]].map(async ([size, width, height]) => {
  for (const phase of Object.keys(PRESSES)) {
    const { ctx, page } = await open(scheme, width, height, `demo-pause=${phase}#/machines/laptop`);
    const panel = page.locator(`[data-agents-pause=${phase}]`);
    await panel.waitFor({ timeout: 5000 });
    const names = await panel.getByRole('button').allInnerTexts();
    check(JSON.stringify(names) === JSON.stringify(PRESSES[phase]), `${scheme} ${size} ${phase}: ${names.join(', ')}`);
    check(await fits(page), `${scheme} ${size} ${phase}: no sideways scrolling`);
    await panel.screenshot({ path: join(out, `agents-pause-${phase}-${size}-${scheme}.png`) });
    await ctx.close();
  }
  const { ctx, page } = await open(scheme, width, height, 'demo-pause=none#/machines/laptop/updates');
  const start = page.getByRole('button', { name: 'Pause all agents…' });
  await start.waitFor({ timeout: 5000 });
  await page.screenshot({ path: join(out, `agents-pause-machine-${size}-${scheme}.png`) });
  await start.click();
  const dialog = page.locator('[data-pause-agents]');
  await dialog.locator('[data-pause-who]').first().waitFor({ timeout: 5000 });
  const box = await dialog.boundingBox();
  check(box && box.x >= 0 && box.x + box.width <= width && box.y >= 0 && box.y + box.height <= height, `${scheme} ${size} dialog fits`);
  await dialog.screenshot({ path: join(out, `agents-pause-dialog-${size}-${scheme}.png`) });
  await ctx.close();
  const its = await open(scheme, width, height, 'demo-pause=none#/projects', size === 'phone' ? '[data-phone-board]' : 'main');
  await its.page.locator('[data-project-view="overview"]').first().click();
  await its.page.locator('[data-pause-project]').first().waitFor({ timeout: 5000 });
  check(await fits(its.page), `${scheme} ${size} project: no sideways scrolling`);
  await its.page.screenshot({ path: join(out, `agents-pause-project-${size}-${scheme}.png`) });
  await its.ctx.close();
})));
await browser.close();
process.exit(bad ? 1 : 0);

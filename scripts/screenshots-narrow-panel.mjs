// t-1149: the side panel (Needs you, Changes, …) in a window from 700 px up to the wide layout takes its own room and pushes the agent list
// and the panes aside, so it never covers a terminal or its input line; below 700 px it is a drawer over the content. Checks the geometry and
// takes screenshots in both themes from the web app's demo window (no hub). Needs the dev server or a built app, and playwright-core with a
// Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-narrow-panel.mjs http://127.0.0.1:5199/ [outdir]
import { createRequire } from 'node:module';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/screenshots/narrow-panel', import.meta.url));
mkdirSync(out, { recursive: true });
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1255/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
let failed = false;
// The panel's room against the content's: in the pushing range the content's right edge is at or before the panel's left edge.
async function check(page, width, scheme) {
  await page.locator('#rail-needs').click();
  const panel = page.locator('#inspector-panel');
  await panel.waitFor();
  await page.waitForTimeout(400);
  const p = await panel.boundingBox();
  const main = await page.locator('main').first().boundingBox();
  const covered = main.x + main.width > p.x + 1;
  const pushes = width >= 700;
  const ok = pushes ? !covered : covered;
  if (!ok) failed = true;
  console.log(`${width} px ${scheme}: panel ${Math.round(p.x)}..${Math.round(p.x + p.width)}, content ..${Math.round(main.x + main.width)}: ${covered ? 'covers the content' : 'beside the content'} ${ok ? 'ok' : 'WRONG'}`);
  if (width === 1000) {
    await page.screenshot({ path: join(out, `panel-1000-${scheme}.png`) });
    // With an agent's terminal in front: the panel beside it, the terminal's last line in view.
    await page.locator('[role=tab]').filter({ hasText: 'claude' }).first().click();
    await page.waitForTimeout(800);
    const term = await page.locator('.xterm-screen').first().boundingBox().catch(() => null);
    const p2 = await panel.boundingBox();
    if (term && term.x + term.width > p2.x + 1) { failed = true; console.log(`1000 px ${scheme}: the terminal runs under the panel WRONG`); }
    else console.log(`1000 px ${scheme}: terminal ..${term ? Math.round(term.x + term.width) : '?'} beside the panel from ${Math.round(p2.x)} ok`);
    await page.screenshot({ path: join(out, `panel-1000-terminal-${scheme}.png`) });
  }
}
for (const scheme of ['dark', 'light']) {
  for (const width of [1000, 760, 1440, 690]) {
    const ctx = await browser.newContext({ viewport: { width, height: 760 }, colorScheme: scheme });
    const page = await ctx.newPage();
    await page.goto(`${base}#/demo`);
    // The demo's request opens the card over the window first: Later (Esc) leaves it in the list.
    await page.locator('.attention-card').waitFor({ timeout: 10000 }).catch(() => {});
    await page.keyboard.press('Escape');
    if (width < 700) {
      // Below 700 px the phone layout may take the window: only the console's drawer is checked here.
      if (!(await page.locator('#rail-needs').count())) { console.log(`${width} px ${scheme}: phone layout, no side panel`); await ctx.close(); continue; }
    }
    // A panel already open from the saved layout is closed first, so the check opens it the person's way.
    if (await page.locator('#inspector-panel').count()) await page.locator('#rail-needs').click();
    await check(page, width, scheme);
    await ctx.close();
  }
}
await browser.close();
if (failed) process.exit(1);

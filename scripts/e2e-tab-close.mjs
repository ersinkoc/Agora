// End-to-end check of closing many tabs at once (t-3729) in a real browser: four shell agents as tabs of one pane, a tab's right-click
// menu closes the other tabs in one step and keeps that tab, Reopen closed tab (menu and Ctrl+Shift+T) brings them back, Close all
// leaves the window's empty pane, and every agent is still running afterwards (closing a tab only closes the view).
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-tab-close.mjs
//   AGORA_SCREENSHOTS=docs/screenshots node scripts/e2e-tab-close.mjs   # also writes tab-menu-*.png in both themes
//
// Needs git, sh and a Chromium (CHROME=<path>, default: Playwright's cache). Uses a throw-away folder; changes nothing else.
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
let stack;

try {
  stack = await startStack({ viewport: { width: 1400, height: 900 } });
  const { page, start, run, errors, origin } = stack;
  page.setDefaultTimeout(15000);
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.evaluate((t) => { document.documentElement.dataset.theme = t; window.dispatchEvent(new Event('agora-theme')); }, theme);
      await page.waitForTimeout(150);
      await page.screenshot({ path: join(shots, `tab-menu-${name}-${theme}.png`), animations: 'disabled' });
    }
    await page.evaluate(() => { delete document.documentElement.dataset.theme; window.dispatchEvent(new Event('agora-theme')); });
  };

  for (let i = 0; i < 4; i++) await start('Shell');
  await page.goto(`${origin}/#/`);
  // Untouched, the window opens the agents as tabs of one pane, with the Fleet panel there too (ADR-0129); that tab is closed first.
  await page.waitForFunction(() => [...document.querySelectorAll('main [role=tab]')].filter((t) => t.textContent.trim() !== 'Fleet').length === 4);
  const fleetTab = page.locator('main [role=tab]').filter({ hasText: /^\s*Fleet\s*$/ });
  if (await fleetTab.count()) await fleetTab.locator('button').click();
  const tabs = page.locator('main [role=tab]');
  await page.waitForFunction(() => document.querySelectorAll('main [role=tab]').length === 4);
  const names = async () => (await tabs.allTextContents()).map((s) => s.trim());
  const before = run(['agent', 'list']).trim().split('\n').length;
  check(before >= 4, `four agents run (${before} listed)`);
  const menu = page.locator('[role=menu]');
  const choose = (label) => menu.getByRole('menuitem').filter({ hasText: new RegExp(`^${label}`) }).first().click();

  // Right-click the second tab: its menu, at the pointer.
  const second = tabs.nth(1);
  const box = await second.boundingBox();
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2, { button: 'right' });
  await menu.waitFor();
  const label = await menu.getAttribute('aria-label');
  check(/^Tab options: /.test(label ?? ''), `a right click on a tab opens its menu ("${label}")`);
  const keepName = (label ?? '').replace(/^Tab options: /, '');
  const at = await menu.boundingBox();
  check(Math.abs(at.x - (box.x + box.width / 2)) < 24 && at.y >= box.y, 'the menu opens at the pointer');
  check(/agents keep running/.test(await menu.textContent()), 'the menu says the agents keep running where many close');
  await shoot('open');
  await choose('Close other tabs');
  await page.waitForFunction(() => document.querySelectorAll('main [role=tab], main [data-pane-label]').length === 1);
  const left = (await page.locator('main [data-pane-label], main [role=tab]').first().textContent()).trim();
  check(!!keepName && left.includes(keepName), `Close other tabs keeps the tab it was chosen on (${keepName})`);
  check(run(['agent', 'list']).trim().split('\n').length === before, 'every agent still runs after Close other tabs');

  // Reopen closed tab: from the menu, then with Ctrl+Shift+T.
  const bar = page.locator('main [data-pane-label], main [role=tab]').first();
  await bar.click({ button: 'right' });
  await choose('Reopen closed tab');
  await page.waitForFunction(() => document.querySelectorAll('main [role=tab]').length === 2);
  check(true, 'Reopen closed tab brings one back as a tab');
  await page.locator('main [role=tab]').first().click();
  await page.keyboard.press('Control+Shift+T');
  await page.waitForFunction(() => document.querySelectorAll('main [role=tab]').length === 3);
  check(true, 'Ctrl+Shift+T reopens the next one');

  // Shift+F10 on the focused tab opens the same menu; Close all empties the window, and the agents still run.
  await page.locator('main [role=tab][aria-selected=true]').focus();
  await page.keyboard.press('Shift+F10');
  await menu.waitFor();
  check(/^Tab options: /.test((await menu.getAttribute('aria-label')) ?? ''), 'Shift+F10 opens the focused tab\'s menu');
  await choose('Close all');
  await page.waitForFunction(() => document.querySelectorAll('main [role=tab]').length === 0);
  check(run(['agent', 'list']).trim().split('\n').length === before, 'every agent still runs after Close all');
  await shoot('closed-all');

  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join(' | ')}` : ''}`);
} catch (e) {
  console.error(e);
  failed = true;
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);

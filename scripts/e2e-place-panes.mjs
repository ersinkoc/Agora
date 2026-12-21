// t-11609 (the maintainer, 2026-12-19, ADR-0024 Amendment C's C4 reversed): every subject that has a place of its own (Overview, Needs
// you, Projects, Team chat, Usage, Map) and the theme editor open as panes in Agents again, beside the places. Against a throw-away hub
// and node, in a real browser:
//   P1  a tab's empty pane offers Map and Theme in its chooser, and Map opens in that tab;
//   P2  Tools ▾ offers them too, and Theme opens beside the Map, in a split;
//   P3  the + of a tab group and the empty pane's Show… list them all;
//   P4  a reload draws both panes again from the saved layout, with no "moved" note;
//   P5  the palette's Map entry brings the Map pane forward.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-place-panes.mjs   (E2E_ENGINE=webkit runs it in WebKit;
//   AGORA_SCREENSHOTS=<dir> saves the tab and the split in both themes; AGORA_E2E_AXE=1 checks the two panes with axe-core)
//
// Uses a throw-away folder; changes nothing else.
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { checkA11y, startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

const pane = (id, panel) => ({ type: 'pane', id, panel });
const layout = (root, focus) => JSON.stringify({ version: 1, layout: { version: 1, root }, focus, touched: true });
const PLACE_PANES = ['Overview', 'Needs you', 'Projects', 'Team chat', 'Usage', 'Map', 'Theme'];

let stack;
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
try {
  stack = await startStack();
  const { page, origin, errors } = stack;
  page.setDefaultTimeout(20000);
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(shots, `place-panes-${name}-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: 'dark' });
  };

  await page.goto(`${origin}/#/`);
  await page.waitForSelector('nav.shell-bar, [data-layout-root]', { timeout: 60000 });
  // A layout is seeded for the next load by an init script that writes it before the page's own code runs (as e2e-pane-move): a tab group
  // of Usage and an empty pane, the empty one in front.
  await page.addInitScript(() => {
    if (window !== window.top) return;
    const next = sessionStorage.getItem('place-panes-layout');
    if (next) { localStorage.setItem('agora.workspace.v1', next); sessionStorage.removeItem('place-panes-layout'); }
  });
  await page.evaluate((v) => sessionStorage.setItem('place-panes-layout', v),
    layout({ type: 'tabs', active: 1, children: [pane('p1', 'usage'), pane('p2', 'empty')] }, 'p2'));
  await page.reload();
  await goPlace(page, 'Agents');
  await page.waitForSelector('#pane-p2', { timeout: 60000 });

  // P1: the chooser of the empty tab lists every place subject; Map opens in that tab.
  const chips = await page.locator('#pane-p2 .ide-chip').allTextContents();
  check(PLACE_PANES.every((n) => chips.includes(n)), `the empty tab's chooser offers ${PLACE_PANES.join(', ')} (it shows: ${chips.join(', ')})`);
  await page.locator('#pane-p2 .ide-chip', { hasText: /^Map$/ }).click();
  const mapGroup = page.locator('#pane-p2 [role=group][aria-label="Map"]');
  await mapGroup.waitFor();
  const tabs = await page.locator('[data-layout-root]').getByRole('tab').allTextContents();
  check(tabs.some((t) => t.trim() === 'Map') && tabs.some((t) => t.trim() === 'Usage'), `Map opens as a tab beside Usage (tabs: ${tabs.map((t) => t.trim()).join(', ')})`);
  check(await page.locator('[data-pane-moved]').count() === 0, 'no pane says it moved');
  await shoot('tab');

  // P2: Tools (a row of the top bar's More since ADR-0024 Amendment D move 3) lists them as well; Theme opens beside the Map, as a
  // second pane in a split.
  await page.locator('.shell-top__more button').first().click();
  await page.locator('[role="menu"] [role^="menuitem"][data-label="Tools"]').click();
  const tools = await page.getByRole('menuitem').allTextContents();
  check(PLACE_PANES.every((n) => tools.some((t) => t.trim().startsWith(n))), `Tools ▾ offers ${PLACE_PANES.join(', ')}`);
  await page.getByRole('menuitem', { name: /^Theme/ }).click();
  const theme = page.locator('section[aria-label="Theme"]');
  await theme.waitFor();
  const [mb, tb] = [await mapGroup.boundingBox(), await theme.boundingBox()];
  check(!!mb && !!tb && tb.x >= mb.x + mb.width - 2, `the theme editor opens beside the Map, in a split (map x ${mb?.x}..${mb ? mb.x + mb.width : '?'}, theme x ${tb?.x})`);
  await shoot('split');
  if (process.env.AGORA_E2E_AXE) {
    await checkA11y(page, { include: '#pane-p2', label: 'the Map pane', themes: ['dark', 'light'] });
    // The terminal sample draws the theme's own terminal colours as a terminal would (bright black on its background is 4.06:1 in the
    // dark theme): a preview of the palette, not the window's text. Its contrast is a follow-up of its own (docs/backlog/follow-ups.md).
    await checkA11y(page, { include: '[data-layout-root] section[aria-label="Theme"]', label: 'the theme editor pane', themes: ['dark', 'light'] });
  }

  // P3: the tab group's + lists them too.
  await page.locator('[data-layout-root]').getByRole('tab', { name: /^Map/ }).click();
  // The + sits at the end of the focused tab group's strip (its name is "Start an agent", as the shell's own button).
  const plus = page.locator('[data-bar-frame]').getByRole('button', { name: 'Start an agent', exact: true }).first();
  if (await plus.count()) {
    await plus.click();
    const items = await page.getByRole('menuitem').allTextContents();
    check(PLACE_PANES.every((n) => items.some((t) => t.trim().startsWith(n))), `the tab group's + offers ${PLACE_PANES.join(', ')} (it shows: ${items.map((t) => t.trim()).join(', ')})`);
    await page.keyboard.press('Escape');
  } else check(false, "the tab group's + is there");

  // P4: a reload draws both from the saved layout (the page saves its layout 200 ms after a change).
  await page.waitForTimeout(600);
  await page.reload();
  await goPlace(page, 'Agents');
  await page.locator('[role=group][aria-label="Map"]').waitFor({ timeout: 60000 });
  await page.locator('section[aria-label="Theme"]').waitFor();
  check(await page.locator('[data-pane-moved]').count() === 0, 'after a reload the Map and the theme editor are drawn again, no "moved" note');

  // P5: the palette's "Map pane" entry brings the Map pane forward rather than opening a second one.
  await page.locator('[data-layout-root]').getByRole('tab', { name: /^Usage/ }).click();
  await page.keyboard.press('Control+k');
  await page.keyboard.type('Map pane');
  // Its row says it is a pane, apart from the Map place's own row (agent-272's read).
  const entry = page.getByRole('option', { name: /^Map pane\b/ }).first();
  const offered = await entry.count() > 0;
  check(offered, 'the palette offers "Map pane"');
  if (offered) {
    await entry.click();
    await page.waitForTimeout(300);
    check(await page.locator('[role=group][aria-label="Map"]').count() === 1 && await page.locator('[data-layout-root]').getByRole('tab', { name: /^Map/ }).getAttribute('aria-selected') === 'true',
      'the palette brings the Map tab forward, with one Map pane');
  }

  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join(' | ')}` : ''}`);
} catch (e) {
  console.log(`FAIL ${e.stack ?? e}`);
  failed++;
} finally {
  await stack?.close();
}
console.log(failed ? `${failed} FAIL` : 'all ok');
process.exit(failed ? 1 : 0);

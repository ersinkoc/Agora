// t-11613, the lasting guard (the maintainer, 2026-12-19: "every improvement must not break something"): every place, tab, settings
// section, right sidebar subject, key, menu and phone screen listed in scripts/reachable.json is opened in a real window, at desktop
// width and then as a phone, and must show what its entry expects with no page error. A UI slice runs this before its push and adds
// what it adds to the list; an entry leaves the list only with the maintainer's OK.
// See browser-harness.mjs for prerequisites. REACH_ONLY=<id prefix> runs only the matching entries.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { root, startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

const list = JSON.parse(readFileSync(join(root, 'scripts/reachable.json'), 'utf8'));
const only = process.env.REACH_ONLY ?? '';
let failed = 0;
let passed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (ok) passed++; else failed++; };

let stack;
try {
  stack = await startStack({ groupBy: 'project' });
  const { page, origin, errors, proj, run } = stack;
  page.setDefaultTimeout(8000);
  // Something in every list: an agent in a project (a board, a change, a workspace) and a plain shell.
  run(['agent', 'start', 'fake-adapter', '--cwd', proj]);
  run(['agent', 'start', 'shell', '--cwd', proj]);

  let projectId;
  const step = async (s) => {
    if (s.hash !== undefined) {
      if (s.hash.includes('{project}') && !projectId) {
        await goPlace(page, 'Projects');
        projectId = await page.locator('[data-board-projects] [data-shell-project]').first().getAttribute('data-shell-project');
        if (!projectId) throw new Error('The scratch project is missing');
      }
      const hash = projectId ? s.hash.replace('{project}', encodeURIComponent(projectId)) : s.hash;
      await page.evaluate((h) => { window.location.hash = h; }, hash);
    } else if (s.place) await goPlace(page, s.place);
    else if (s.click) await page.locator(s.click).locator('visible=true').first().click();
    // A tab or toggle that is already chosen is left alone, so a second click does not close it.
    else if (s.select) {
      const el = page.locator(s.select).locator('visible=true').first();
      if ((await el.getAttribute('aria-selected')) !== 'true' && (await el.getAttribute('aria-current')) !== 'page') await el.click();
    }
    else if (s.key) await page.keyboard.press(s.key);
    else throw new Error(`unknown step ${JSON.stringify(s)}`);
    await page.waitForTimeout(150);
  };
  const closeOverlays = async () => {
    for (let i = 0; i < 3 && (await page.locator('[role="dialog"], [role="menu"]').count()); i++) await page.keyboard.press('Escape');
  };

  const walk = async (entries, label) => {
    for (const e of entries) {
      if (only && !e.id.startsWith(only)) continue;
      const before = errors.length;
      let ok = true;
      let why = '';
      try {
        await closeOverlays();
        for (const s of e.steps) await step(s);
        if (e.expect) {
          ok = await page.locator(e.expect).first().waitFor({ state: 'visible', timeout: e.wait ?? 6000 }).then(() => true, () => false);
          if (!ok) why = `"${e.expect}" is not shown`;
        }
        if (ok && e.menuHas) {
          const [button, names] = e.menuHas;
          await page.locator(button).locator('visible=true').first().click();
          const menu = page.locator('[role="menu"]').last();
          await menu.waitFor({ state: 'visible', timeout: 4000 });
          const offered = (await menu.locator('[role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"]').allInnerTexts()).map((x) => x.trim());
          const missing = names.filter((n) => !offered.some((o) => o.toLowerCase().includes(n.toLowerCase())));
          ok = missing.length === 0;
          if (!ok) why = `the menu lacks ${missing.join(', ')} (it offers ${offered.join(' | ')})`;
          await page.keyboard.press('Escape');
        }
      } catch (err) {
        ok = false;
        why = String(err?.message ?? err).split('\n')[0];
      }
      const newErrors = errors.slice(before);
      if (ok && newErrors.length) { ok = false; why = `page error: ${newErrors.join(' | ')}`; }
      // What the window shows instead, so a failure says where it ended.
      if (!ok) why += ` (at ${await page.evaluate(() => `${location.hash}, ${[...document.body.querySelectorAll('body > div > *, main')].slice(0, 6).map((el) => `${el.tagName.toLowerCase()}.${[...el.classList].slice(0, 2).join('.')}`).join(' ')}`).catch(() => '?')})`;
      check(ok, `${label} ${e.id}${why ? `: ${why}` : ''}`);
    }
  };

  await page.goto(`${origin}/#/`);
  await page.locator('nav.shell-bar').waitFor({ timeout: 30000 });
  await walk(list.desktop, 'desktop');

  // The phone: its own frame at a phone's size with a touch screen.
  const cdp = await page.context().newCDPSession(page);
  await page.setViewportSize({ width: 390, height: 844 });
  await cdp.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  await page.goto(`${origin}/#/`);
  await page.reload();
  await page.locator('.phone').first().waitFor({ timeout: 30000 });
  await walk(list.phone, 'phone');
} catch (err) {
  console.log(`FAIL the run stopped: ${err?.stack ?? err}`);
  failed++;
} finally {
  await stack?.close();
}
console.log(`${failed ? 'FAIL' : 'ok  '} reachable: ${passed} reached, ${failed} not`);
process.exit(failed ? 1 : 0);

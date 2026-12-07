// t-3078: panes move by pointer events (press, move, release), not HTML5 drag and drop, so the desktop app's native drop handler (a
// dropped file's path) can stay on everywhere. Real mouse events in a real browser, against a throw-away hub and node:
//   M1  a pane's name dragged to another pane's start edge puts it before that pane;
//   M2  dragged into another pane's middle, the two become one tab group;
//   M3  a click on a tab (no drag) only selects it;
//   M4  Escape during a drag puts nothing anywhere;
//   M5  a press that moves less than the threshold is a click, not a drag;
//   M6  a tab released on the other tab of its group takes that tab's place;
//   M7  a mouse click on a tab's × closes the tab (a press on a control inside a tab starts no drag and holds no pointer);
//   M8  a mouse click on the pane bar's × closes the pane.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-pane-move.mjs   (E2E_ENGINE=webkit runs it in WebKit;
//   AGORA_SCREENSHOTS=<dir> saves a drag in progress, its drop target shown, in both themes)
//
// Uses a throw-away folder; changes nothing else.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

const pane = (id, panel) => ({ type: 'pane', id, panel });
const split = (...children) => ({ type: 'split', direction: 'row', ratios: children.map(() => 1 / children.length), children });
const layout = (root) => JSON.stringify({ version: 1, layout: { version: 1, root }, focus: 'p1', touched: true });

let stack;
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
try {
  stack = await startStack();
  const { page, origin } = stack;
  page.setDefaultTimeout(20000);
  await page.goto(`${origin}/#/`);
  // The first load can be slow in WebKit (seen once on Windows): the setup waits longer than the checks.
  await page.waitForSelector('[data-layout-root]', { timeout: 60000 });
  // p1 is Usage, not the fleet: the window shell closes fleet panes (Home is its own place), and no check reads p1's kind.
  await page.evaluate((v) => localStorage.setItem('agora.workspace.v1', v), layout(split(pane('p1', 'usage'), pane('p2', 'tasks'), pane('p3', 'messages'))));
  await page.reload();
  await page.waitForSelector('#pane-p1', { timeout: 60000 });
  await page.waitForSelector('#pane-p2');
  await page.waitForSelector('#pane-p3');

  const box = async (sel) => { const b = await page.locator(sel).first().boundingBox(); assert.ok(b, `no box for ${sel}`); return b; };
  const centre = (b) => ({ x: b.x + b.width / 2, y: b.y + b.height / 2 });
  // A press on `from`, moved in steps to `to`, then released (or, with `escape`, Escape before the release).
  const drag = async (from, to, { escape = false, steps = 12, shoot } = {}) => {
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(to.x, to.y, { steps });
    if (shoot && process.env.AGORA_SCREENSHOTS) {
      for (const scheme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme: scheme });
        await page.waitForTimeout(300);
        await page.screenshot({ path: join(process.env.AGORA_SCREENSHOTS, `pane-move-${shoot}-${scheme}.png`) });
      }
    }
    if (escape) await page.keyboard.press('Escape');
    await page.mouse.up();
    await page.waitForTimeout(300);
  };
  const left = async (id) => (await box(`#pane-${id}`)).x;
  const label = (id) => `[data-pane="${id}"]`;
  // The pane bar's name over each body: the element with data-pane-label in the bar drawn for that frame.
  const nameOf = async (id) => {
    const body = await box(`#pane-${id}`);
    const labels = await page.locator('[data-pane-label]').all();
    for (const l of labels) {
      const b = await l.boundingBox();
      if (b && b.x >= body.x - 2 && b.x < body.x + body.width && Math.abs(b.y + b.height - body.y) < body.height) return centre(b);
    }
    throw new Error(`no pane name over ${label(id)}`);
  };

  // M8: a mouse click on the pane bar's × closes that pane (p3, the last of the row); the two others stay for the moves below.
  const p3 = await box('#pane-p3');
  const closers = await page.locator('[data-layout-root] button[aria-label="Close pane"]').all();
  let closer;
  for (const c of closers) { const b = await c.boundingBox(); if (b && b.x >= p3.x - 2 && b.x < p3.x + p3.width) closer = b; }
  assert.ok(closer, 'no Close pane button over p3');
  await page.mouse.click(centre(closer).x, centre(closer).y);
  await page.waitForTimeout(300);
  check((await page.locator('#pane-p3').count()) === 0 && (await page.locator('#pane-p1').count()) === 1 && (await page.locator('#pane-p2').count()) === 1,
    'M8: a mouse click on p3\'s pane bar × closes it');

  // M1: p2's name to p1's start edge puts p2 first.
  check((await left('p1')) < (await left('p2')), 'p1 starts on the left of p2');
  const p1 = await box('#pane-p1');
  await drag(await nameOf('p2'), { x: p1.x + 8, y: p1.y + p1.height / 2 }, { shoot: 'edge' });
  check((await left('p2')) < (await left('p1')), 'M1: p2 dragged to p1\'s start edge is now before it');

  // M5: a press that moves 2 px is no drag.
  const before = await page.evaluate(() => document.querySelector('[data-layout-root]')?.innerHTML.length);
  const n2 = await nameOf('p2');
  await drag(n2, { x: n2.x + 2, y: n2.y }, { steps: 2 });
  check((await left('p2')) < (await left('p1')) && (await page.locator('[data-drop]').count()) === 0, 'M5: a 2 px press moves nothing and shows no drop targets');
  void before;

  // M4: Escape during a drag puts nothing anywhere.
  const p2 = await box('#pane-p2');
  await drag(await nameOf('p1'), { x: p2.x + 8, y: p2.y + p2.height / 2 }, { escape: true });
  check((await left('p2')) < (await left('p1')) && (await page.locator('[data-drop]').count()) === 0, 'M4: Escape cancels the drag');

  // M2: p1 into p2's middle: one tab group of two.
  await drag(await nameOf('p1'), centre(await box('#pane-p2')));
  const tabs = page.locator('[role=tab][id^="tab-p"]');
  check((await tabs.count()) === 2, `M2: dropped in the middle, the two are one tab group (${await tabs.count()} tabs)`);

  // M3: a click on the tab that is not in front selects it, and moves nothing.
  const back = (await page.locator('[role=tab][id^="tab-p"][aria-selected=false]').first().getAttribute('id')) ?? '';
  await page.locator(`#${back}`).click();
  check((await page.locator(`#${back}`).getAttribute('aria-selected')) === 'true' && (await tabs.count()) === 2, `M3: a click selects ${back} and moves nothing`);

  // M6: the first tab released on the second takes its place.
  const order = async () => page.locator('[role=tab][id^="tab-p"]').evaluateAll((ts) => ts.map((t) => t.id));
  const [first, second] = await order();
  await drag(centre(await box(`#${first}`)), centre(await box(`#${second}`)));
  const after = await order();
  check(after.length === 2 && after[0] === second && after[1] === first, `M6: ${first} released on ${second} takes its place (${after.join(', ')})`);

  // M7: a mouse click on a tab's × closes that tab (the press is the ×'s, not the start of a drag that holds the pointer on the tab).
  const closeTab = page.locator('#tab-p1 button').first();
  const x = centre(await closeTab.boundingBox());
  await page.mouse.move(x.x, x.y);
  await page.mouse.down();
  await page.mouse.up();
  await page.waitForTimeout(300);
  check((await page.locator('#tab-p1').count()) === 0 && (await page.locator('#pane-p1').count()) === 0 && (await page.locator('#pane-p2').count()) === 1,
    'M7: a mouse click on tab-p1\'s × closes it');


  check(stack.errors.length === 0, `no page errors${stack.errors.length ? `: ${stack.errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message.split('\n')[0]);
} finally {
  await stack?.close();
}
console.log(failed ? `${failed} failed` : 'PASS: panes move by pointer events: to an edge, into a group, reordered among tabs; a click selects, Escape and a small press move nothing, and a mouse click on a × closes.');
process.exit(failed ? 1 : 0);

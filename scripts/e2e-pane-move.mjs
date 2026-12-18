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
//   M9  an active agent tab docks at any edge of its own unsplit group, in the Agents place.
//   M10 a lone pane has no drop preview on itself.
//   M11 tabs dock over a terminal and a Preview iframe with pointer capture intact.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-pane-move.mjs   (E2E_ENGINE=webkit runs it in WebKit;
//   AGORA_SCREENSHOTS=<dir> saves a drag in progress, its drop target shown, in both themes)
//
// Uses a throw-away folder; changes nothing else.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { createServer } from 'node:http';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

const pane = (id, panel) => ({ type: 'pane', id, panel });
const split = (...children) => ({ type: 'split', direction: 'row', ratios: children.map(() => 1 / children.length), children });
const layout = (root) => JSON.stringify({ version: 1, layout: { version: 1, root }, focus: 'p1', touched: true });

let stack;
let previewServer;
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
try {
  stack = await startStack();
  const { page, origin, run, proj } = stack;
  page.setDefaultTimeout(20000);
  await page.goto(`${origin}/#/`);
  // The first load can be slow in WebKit (seen once on Windows): the setup waits longer than the checks.
  await page.waitForSelector('[data-layout-root]', { timeout: 60000 });
  // p1 is Usage, not the fleet: the window shell closes fleet panes (Home is its own place), and no check reads p1's kind.
  // A layout is seeded for the next load by an init script that writes it before the page's own code runs (t-10669): the page saves its
  // own layout 200 ms after it changes, and under load that save landed between a direct localStorage write and the reload, so the
  // reload showed the page's layout (60 s wait for #pane-p1, 2 of 6 parallel runs on the Mac at load ~40).
  await page.addInitScript(() => {
    if (window !== window.top) return;
    const next = sessionStorage.getItem('pane-move-layout');
    if (next) {
      localStorage.setItem('agora.workspace.v1', next);
      sessionStorage.removeItem('pane-move-layout');
    }
  });
  await page.evaluate((v) => sessionStorage.setItem('pane-move-layout', v), layout(split(pane('p1', 'usage'), pane('p2', 'tasks'), pane('p3', 'messages'))));
  await page.reload();
  await page.waitForSelector('#pane-p1', { timeout: 60000 });
  await page.waitForSelector('#pane-p2');
  await page.waitForSelector('#pane-p3');

  const box = async (sel) => { const b = await page.locator(sel).first().boundingBox(); assert.ok(b, `no box for ${sel}`); return b; };
  const centre = (b) => ({ x: b.x + b.width / 2, y: b.y + b.height / 2 });
  const shootThemes = async (name) => {
    const dir = process.env.AGORA_SCREENSHOTS;
    if (!dir) return;
    mkdirSync(dir, { recursive: true });
    for (const scheme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: scheme });
      await page.waitForFunction((theme) => document.documentElement.dataset.theme === theme, scheme);
      await page.screenshot({ path: join(dir, `pane-move-${name}-${scheme}.png`), animations: 'disabled' });
    }
  };
  // A press on `from`, moved in steps to `to`, then released (or, with `escape`, Escape before the release).
  const drag = async (from, to, { escape = false, steps = 12, shoot, preview } = {}) => {
    await page.mouse.move(from.x, from.y);
    await page.mouse.down();
    await page.mouse.move(to.x, to.y, { steps });
    if (preview) await preview();
    if (shoot) await shootThemes(shoot);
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


  // Seed the same workspace shown in Agents (or the old frame when explicitly requested). Start real fake agents so the shell has
  // live panes, and seed on reload before the open page's save timer can race the write. Normal reloads exercise persistence.
  const agentPane = (id, kind = 'fake-adapter', panel = 'agent') => {
    const local = run(['agent', 'start', kind, '--cwd', proj]).match(/agent-\d+/)?.[0];
    assert.ok(local, `a ${kind} agent started`);
    return { ...pane(id, panel), bind: { agent: `laptop/${local}` } };
  };
  const docked = agentPane('p1');
  const sibling = agentPane('p2');
  const third = agentPane('p3');
  await goPlace(page, 'Agents');
  const seed = async (root) => {
    await page.evaluate((next) => sessionStorage.setItem('pane-move-layout', next), layout(root));
    await page.reload();
    await page.locator(`#pane-p1[data-agent="${docked.bind.agent}"]`).waitFor({ timeout: 60000 });
  };
  const group = { type: 'tabs', active: 0, children: [docked, sibling, third] };
  const savedRoot = () => page.evaluate(() => JSON.parse(localStorage.getItem('agora.workspace.v1')).layout.root);
  // The saved layout once `done` holds of it (up to 5 s), else as it is: a drop is saved when the page has applied it, and how long that
  // takes depends on the machine's load (t-10647: a fixed 300 ms after the release was the only wait, then the check read the old layout).
  const savedRootWhen = async (done) => {
    const until = Date.now() + 5000;
    for (;;) {
      const root = await savedRoot();
      if (done(root) || Date.now() > until) return root;
      await page.waitForTimeout(100);
    }
  };
  const edgeCases = [
    { edge: 'left', direction: 'row', before: true, x: 0.1, y: 0.5 },
    { edge: 'right', direction: 'row', before: false, x: 0.9, y: 0.5 },
    { edge: 'top', direction: 'column', before: true, x: 0.5, y: 0.18 },
    { edge: 'bottom', direction: 'column', before: false, x: 0.5, y: 0.9 },
  ];
  for (const { edge, direction, before, x, y } of edgeCases) {
    await seed(group);
    const area = await box('[data-layout-root]');
    const activeTab = '#tab-p1[aria-selected=true]';
    await drag(centre(await box(activeTab)), { x: area.x + area.width * x, y: area.y + area.height * y }, {
      shoot: edge === 'left' ? 'agents-1440-preview' : undefined,
      preview: async () => {
        const preview = await page.locator('[data-drop] > .border-accent').first().boundingBox();
        const span = direction === 'row' ? 'width' : 'height';
        check(!!preview && Math.abs(preview[span] - area[span] / 2) <= 2, `M9: ${edge} shows a half-pane preview`);
      },
    });
    const saved = await savedRoot();
    const [separate, rest] = saved.type === 'split' ? (before ? saved.children : [...saved.children].reverse()) : [];
    check(saved.type === 'split' && saved.direction === direction && separate?.id === docked.id && rest?.type === 'tabs'
      && rest.children.map((p) => p.id).join() === [sibling.id, third.id].join(),
      `M9: the active tab docks ${edge} in the saved layout (${saved.type})`);
    if (saved.type === 'split' && edge === 'left') {
      await page.reload();
      await page.locator('#pane-p2').waitFor();
      check((await left('p1')) < (await left('p2')), 'M9: the Agents split survives reload');
      await shootThemes('agents-1440-result');
    }
  }

  await seed(docked);
  const area = await box('[data-layout-root]');
  await drag(await nameOf('p1'), { x: area.x + 8, y: area.y + area.height / 2 }, {
    preview: async () => check((await page.locator('[data-drop]').count()) === 0, 'M10: a lone pane shows no preview on its own edge'),
  });

  // Chromium can send trusted pen events through CDP. WebKit runs the same four-edge cases above with its mouse.
  if (process.env.E2E_ENGINE !== 'webkit') {
    await seed(group);
    const area = await box('[data-layout-root]');
    const from = centre(await box('#tab-p1[aria-selected=true]'));
    const to = { x: area.x + area.width / 2, y: area.y + area.height * 0.9 };
    const pen = await page.context().newCDPSession(page);
    try {
      await pen.send('Input.dispatchMouseEvent', { type: 'mousePressed', ...from, button: 'left', buttons: 1, pointerType: 'pen' });
      await pen.send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...to, buttons: 1, pointerType: 'pen' });
      await pen.send('Input.dispatchMouseEvent', { type: 'mouseReleased', ...to, button: 'left', pointerType: 'pen' });
      await page.locator('#pane-p2').waitFor({ timeout: 5000 }).catch(() => {});
      check(await page.locator('#pane-p2').count() === 1, 'M9: a pen docks the active tab below its group');
    } finally { await pen.detach(); }
  }

  const terminal = agentPane('p4', 'shell', 'terminal');
  await seed(split(group, terminal));
  const checkCapture = async (id, target, over, overPane) => {
    const tab = page.locator(`#tab-${id}`);
    await tab.evaluate((el) => el.addEventListener('pointerdown', (ev) => { el.dataset.testPointer = ev.pointerId; }, { once: true }));
    const source = await box(`#tab-${id}`);
    await drag({ x: source.x + 8, y: source.y + source.height / 2 }, target, {
      preview: async () => {
        // The release must come once the page has the drop target under the pointer (`data-drop` names its pane): under load the page
        // handles the moves late, and a release before that drops on whatever it last had (t-10669: M11 red in 1 of 6 runs at load ~40).
        await page.locator(`[data-drop="${overPane}"]`).waitFor({ timeout: 10000 }).catch(() => {});
        const { captured, cursor, pointer } = await tab.evaluate((el) => ({
          captured: el.hasPointerCapture(Number(el.dataset.testPointer)), cursor: getComputedStyle(el).cursor, pointer: el.dataset.testPointer,
        }));
        check(captured, `M11: tab keeps pointer capture over ${over} (pointer ${pointer})`);
        check(cursor === 'grabbing', `M11: grabbing cursor persists over ${over} (${cursor})`);
      },
    });
  };
  // The terminal's pane frame, not its `.xterm-screen`: the screen is sized by the terminal's own fit after the pane is drawn, and under
  // load a box read before that put the release beside the pane, so the tab docked to its right (t-10669: M11 red in 1 of 36 runs, target
  // (1078, 481) against the settled (921, 783)). The pane's frame is laid out by the window alone, and its lower part is over the terminal.
  const terminalFrame = await box('#pane-p4');
  await checkCapture('p1', { x: terminalFrame.x + terminalFrame.width / 2, y: terminalFrame.y + terminalFrame.height * 0.9 }, 'the terminal', 'p4');
  const dockedBelow = (root) => root.children?.[1]?.type === 'split' && root.children[1].direction === 'column' && root.children[1].children?.[1]?.id === 'p1';
  const withTerminal = await savedRootWhen(dockedBelow);
  const terminalColumn = withTerminal.children[1];
  check(terminalColumn.type === 'split' && terminalColumn.direction === 'column' && terminalColumn.children[1]?.id === 'p1',
    'M11: the tab docks below the terminal');

  if (!process.env.AGORA_REMOTE_ORIGIN) {
    await seed(split(group, pane('p5', 'preview')));
    previewServer = createServer((_req, res) => {
      res.writeHead(200, { 'content-type': 'text/html' });
      res.end('<!doctype html><title>Drag fixture</title><h1>Preview fixture</h1>');
    });
    await new Promise((resolve) => previewServer.listen(0, '127.0.0.1', resolve));
    const preview = page.locator('#pane-p5');
    await preview.getByText('Open a port manually', { exact: true }).click();
    const form = preview.getByRole('form', { name: 'Open a port manually' });
    await form.getByRole('textbox', { name: 'Port' }).fill(String(previewServer.address().port));
    await form.getByRole('button', { name: 'Open', exact: true }).click();
    await preview.frameLocator('iframe').getByRole('heading', { name: 'Preview fixture' }).waitFor({ timeout: 30000 });
    const iframe = await box('#pane-p5 iframe');
    await checkCapture('p1', { x: iframe.x + iframe.width * 0.9, y: iframe.y + iframe.height / 2 }, 'the Preview iframe', 'p5');
    const withPreview = await savedRootWhen((root) => root.type === 'split' && root.children?.[1]?.id === 'p5' && root.children[2]?.id === 'p1');
    check(withPreview.type === 'split' && withPreview.children[1]?.id === 'p5' && withPreview.children[2]?.id === 'p1',
      'M11: the tab docks to the right of the Preview iframe');
  }

  if (process.env.AGORA_SCREENSHOTS) {
    await page.setViewportSize({ width: 1024, height: 768 });
    await seed(group);
    const area = await box('[data-layout-root]');
    await drag(centre(await box('#tab-p1')), { x: area.x + area.width / 2, y: area.y + area.height * 0.9 }, { shoot: 'agents-1024-preview' });
    await shootThemes('agents-1024-result');
    await page.setViewportSize({ width: 390, height: 844 });
    await page.locator('.phone__bottom [data-phone-tab="agents"]').click();
    await page.locator('.phone__bottom [data-phone-tab="agents"][aria-current="page"]').waitFor();
    check((await savedRoot()).type === 'split', 'switching to the phone view keeps the saved split');
    await shootThemes('agents-phone');
  }

  check(stack.errors.length === 0, `no page errors${stack.errors.length ? `: ${stack.errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message.split('\n')[0]);
} finally {
  await stack?.close();
  if (previewServer) await new Promise((resolve) => previewServer.close(resolve));
}
console.log(failed ? `${failed} failed` : 'PASS: panes move by pointer events: to an edge, into a group, reordered among tabs; a click selects, Escape and a small press move nothing, and a mouse click on a × closes.');
process.exit(failed ? 1 : 0);

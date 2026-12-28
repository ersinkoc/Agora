// Real pointer events on the Board with fixture APIs that record every command.
// cd apps/web && npm ci && npm run gen
// PW_DIR=<dir containing playwright-core in node_modules> node scripts/e2e-board-drag.mjs
// Optional: CHROME=<executable>, E2E_ENGINE=webkit, AGORA_SCREENSHOTS=<dir>.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer } from './vite-server.mjs';

const web = fileURLToPath(new URL('../apps/web/', import.meta.url));
const playwright = createRequire(resolve(process.env.PW_DIR ?? '.', 'loader.cjs'))('playwright-core');
const engine = process.env.E2E_ENGINE ?? 'chromium';
assert.ok(engine === 'chromium' || engine === 'webkit');
const shots = process.env.AGORA_SCREENSHOTS ? resolve(process.env.AGORA_SCREENSHOTS) : undefined;
if (shots) mkdirSync(shots, { recursive: true });

const html = '<!doctype html><html lang="en"><head><meta name="viewport" content="width=device-width, initial-scale=1"></head><body><main id="root"></main><script type="module" src="/__board_drag_fixture.tsx"></script></body></html>';
// Vite names a module with forward slashes, on Windows too.
const fixtureId = join(web, '__board_drag_fixture.tsx').replaceAll('\\', '/');
const fixture = `
import React from 'react';
import { createRoot } from 'react-dom/client';
import '/src/design/app.css';
import { BoardColumns } from '/src/components/BoardBody';
import { BoardEditContext } from '/src/components/boardContexts';
import { BoardReviewContext } from '/src/components/BoardReview';
import { GiveContext, GiveDialog } from '/src/components/GiveTask';
import { ContextMenuHost } from '/src/layout/ContextMenu';
import { giveAsk, useGiveAsk } from '/src/net/give';
import { setLanguage } from '/src/i18n';
import { themeStore } from '/src/themes/store';
setLanguage('en');
themeStore.apply();
const record = window.boardDragCommands = [];
const card = (id, status, extra) => ({ id, taskId:id, title:'Task '+id, status, owner:'', ...extra });
const board = { projectId:'fixture', project:'Fixture', shared:true, reviewEnabled:true, folders:[], leases:[], tasks:[
  card('one','open'), card('two','open'), card('three','open'),
  card('doing','claimed',{owner:'Fixture agent',ownerId:'n/a'}),
  card('review','review',{review:{state:'pending',revision:1}}),
  card('done','done'),
  card('next','open',{fields:{stage:1}}), card('waiting','open',{fields:{waits:true}}),
] };
const edit = { stage: true, edit: async (_project, change) => { record.push(['edit',change]); },
  read: async () => ({detail:'Details',claimRevision:2}), takeBack: async (...args) => { record.push(['take-back',...args]); } };
const review = { read: async () => ({summary:'Fixture review summary'}), decide: async data => { record.push(['review',data]); } };
const give = { agents:[{id:'n/a',name:'Fixture agent',kind:'codex',machine:'Mac',machineId:'n',projectId:'fixture',workspace:'/fixture',state:'idle',preview:'',accent:'var(--agent-teal)'}],
  online:new Set(['n']), machines:[{id:'n',name:'Mac'}], send:async (...args) => { record.push(['give',...args]); return {ok:true,queued:false}; } };
function Fixture() {
  const asking = useGiveAsk();
  return <GiveContext.Provider value={give}><BoardReviewContext.Provider value={review}><BoardEditContext.Provider value={edit}>
    <div className="mx-auto flex h-dvh max-w-[74rem] flex-col bg-surface-0 p-4" style={{maxWidth: new URLSearchParams(location.search).has('tabs') ? 360 : undefined}}><BoardColumns board={board}/></div>
    <ContextMenuHost />
    {asking && <GiveDialog key={asking.key} task={asking} give={give} onClose={giveAsk.cancel} />}
  </BoardEditContext.Provider></BoardReviewContext.Provider></GiveContext.Provider>;
}
createRoot(document.querySelector('#root')).render(<Fixture/>);
`;

const server = await createServer({ root: web, server: { host: '127.0.0.1', port: 0, hmr: false }, plugins: [{
  name: 'board-drag-fixture',
  resolveId(id) { return id === '/__board_drag_fixture.tsx' || id === fixtureId ? fixtureId : undefined; },
  load(id) { return id === fixtureId ? fixture : undefined; },
  configureServer(dev) {
    dev.middlewares.use('/__board_drag', async (_req, res, next) => {
      try { res.setHeader('content-type', 'text/html'); res.end(await dev.transformIndexHtml('/__board_drag', html)); }
      catch (error) { next(error); }
    });
  },
}] });
let browser;
try {
  await server.listen();
  const port = server.httpServer.address().port;
  // WEBKIT names WebKit's executable, as in browser-harness.mjs and e2e-engine.mjs (t-12166: it was read for Chromium only).
  browser = await playwright[engine].launch({ ...(process.env.CHROME && engine === 'chromium' ? { executablePath: process.env.CHROME } : {}), ...(process.env.WEBKIT && engine === 'webkit' ? { executablePath: process.env.WEBKIT } : {}) });
  const page = await browser.newPage();
  page.setDefaultTimeout(6000);
  const commands = () => page.evaluate(() => window.boardDragCommands);
  // `?tabs` (the 1024 case): a desktop window whose board is narrower than one column and the row's 1.5rem padding (ADR-0163, t-11729:
  // tabs below one column, two before): 360 px less the frame's 2rem padding is 328 px, under max(280 px, 20rem) + 1.5rem = 344 px.
  let compact = false;
  let holds = 0;
  const reset = async () => {
    await page.evaluate(() => localStorage.clear());
    await page.goto(`http://127.0.0.1:${port}/__board_drag${compact ? "?tabs" : ""}`);
    await page.locator('[data-task-id="one"]').waitFor();
    if (compact || page.viewportSize().width < 400) await tab('backlog').waitFor();
  };
  const tab = column => page.locator(`[data-lane-tab="${column}"]`);
  const lane = column => page.locator(`[data-column="${column}"]`);
  const card = id => page.locator(`[data-task-id="${id}"]`);
  // Blocked and Done start as strips (t-16326); a drop on a strip still counts, but a card in one is dragged only once it is open.
  const unfold = async (column) => { const strip = lane(column).locator('[data-lane-unfold]'); if (await strip.count()) await strip.click(); };
  const point = async (loc, offset = 0.5) => {
    const box = await loc.boundingBox();
    assert.ok(box);
    return { x: box.x + box.width - 12, y: box.y + box.height * offset };
  };
  const drag = async (id, from, to, { before, cancel, screenshot, refused } = {}) => {
    const tabs = await tab(from).count() > 0;
    if (tabs) await tab(from).click();
    // ADR-0163: six columns scroll sideways at these widths; the drag starts and ends where the person can see both columns.
    if (!tabs) { await lane(to).scrollIntoViewIfNeeded(); await card(id).scrollIntoViewIfNeeded(); }
    const first = await point(card(id));
    await page.mouse.move(first.x, first.y);
    await page.mouse.down();
    // t-12166: a board narrower than one column has more tabs than its row shows. Like a person, the drag holds at the row's end until
    // the tab is in view (the drag scrolls the row there), then goes onto it.
    const hidden = tabs && !before && await tab(to).evaluate((t) => { const a = t.getBoundingClientRect(), l = t.parentElement.getBoundingClientRect(); return a.left < l.left || a.right > l.right; });
    if (hidden) {
      holds += 1;
      const row = await tab(to).evaluate((t) => { const a = t.getBoundingClientRect(), l = t.parentElement.getBoundingClientRect(); return { x: a.left < l.left ? l.left + 6 : l.right - 6, y: l.top + l.height / 2 }; });
      await page.mouse.move(row.x, row.y, { steps: 10 });
      await page.waitForFunction(column => { const t = document.querySelector(`[data-lane-tab="${column}"]`), a = t.getBoundingClientRect(), l = t.parentElement.getBoundingClientRect(); return a.left >= l.left - 0.5 && a.right <= l.right + 0.5; }, to);
    }
    const end = await point(before ? card(before) : tabs ? tab(to) : lane(to), before ? 0.25 : 0.5);
    await page.mouse.move(end.x, end.y, { steps: 10 });
    if (screenshot) {
      await page.locator('[data-board-drag-ghost]').waitFor();
      await page.screenshot({ path: screenshot });
    }
    if (tabs && to !== from && !cancel && !refused) {
      await page.waitForFunction(column => document.querySelector(`[data-lane-tab="${column}"]`)?.getAttribute('aria-selected') === 'true', to);
    }
    if (cancel) await page.keyboard.press('Escape');
    await page.mouse.up();
  };
  // The first page is slow on a cold machine: Vite prepares the packages for it. Only this one may take longer.
  await page.goto(`http://127.0.0.1:${port}/__board_drag`, { timeout: 60_000 });
  await card('one').waitFor({ timeout: 60_000 });
  for (const [size, viewport] of [['1440', { width: 1440, height: 900 }], ['1024', { width: 1024, height: 768 }], ['phone', { width: 390, height: 844 }]]) {
    compact = size === '1024';
    for (const colorScheme of ['dark', 'light']) {
      await page.setViewportSize(viewport);
      await page.emulateMedia({ colorScheme });
      await reset();
      assert.equal(await tab('backlog').count(), size === '1440' ? 0 : 1);
      if (shots) await page.screenshot({ path: join(shots, `board-drag-${engine}-${size}-${colorScheme}.png`) });
      if (size === 'phone') {
        const source = card('one');
        await source.dispatchEvent('pointerdown', { pointerType: 'touch', pointerId: 7, isPrimary: true, clientX: 60, clientY: 210, button: 0 });
        await source.dispatchEvent('pointermove', { pointerType: 'touch', pointerId: 7, isPrimary: true, clientX: 220, clientY: 310 });
        await source.dispatchEvent('pointerup', { pointerType: 'touch', pointerId: 7, isPrimary: true, clientX: 220, clientY: 310 });
        assert.deepEqual(await commands(), []);
        const held = await point(source);
        await source.dispatchEvent('pointerdown', { pointerType: 'touch', pointerId: 8, isPrimary: true, clientX: held.x, clientY: held.y, button: 0 });
        await page.getByText('Move down', { exact: true }).click();
        await source.dispatchEvent('pointerup', { pointerType: 'touch', pointerId: 8, isPrimary: true });
        assert.deepEqual(await commands(), [['edit', { place: { taskId: 'one', beforeTaskId: 'three' } }]]);
      } else {
        await drag('three', 'backlog', 'backlog', { before: 'one', screenshot: shots && join(shots, `board-drag-active-${engine}-${size}-${colorScheme}.png`) });
        assert.deepEqual(await commands(), [['edit', { place: { taskId: 'three', beforeTaskId: 'one' } }]]);
        await reset();
        await drag('one', 'backlog', 'review', { refused: true });
        await page.getByRole('status').filter({ hasText: 'can’t move' }).waitFor();
        assert.deepEqual(await commands(), []);
        // ADR-0163: Backlog ↔ To do changes the stage; a waiting task is not given; Doing → To do takes back, then the stage.
        await reset();
        await drag('one', 'backlog', 'todo');
        assert.deepEqual(await commands(), [['edit', { change: { taskId: 'one', stage: 1 } }]]);
        await reset();
        await drag('next', 'todo', 'backlog');
        assert.deepEqual(await commands(), [['edit', { change: { taskId: 'next', stage: 0 } }]]);
        await reset();
        await unfold('blocked');
        await drag('waiting', 'blocked', 'doing', { refused: true });
        await page.getByRole('status').filter({ hasText: 'can’t move' }).waitFor();
        assert.deepEqual(await commands(), []);
        await reset();
        await drag('doing', 'doing', 'todo');
        await page.getByText('Take this task back from its agent and put it in To do?', { exact: true }).waitFor();
        assert.deepEqual(await commands(), []);
        await page.getByRole('button', { name: 'Take back', exact: true }).click();
        await page.waitForFunction(() => window.boardDragCommands.length === 2);
        const [taken, staged] = await commands();
        assert.deepEqual(taken.slice(0, 3), ['take-back', 'fixture', 'doing']);
        assert.deepEqual(staged, ['edit', { change: { taskId: 'doing', stage: 1 } }]);
        await page.keyboard.press('Escape');
        // Reopen, from the keyboard's Move to.
        await reset();
        if (await tab('done').count()) await tab('done').click(); else await unfold('done');
        await card('done').locator('[data-task-select]').press('Shift+F10');
        await page.getByText('Move to', { exact: true }).click();
        await page.getByRole('menuitem').filter({ hasText: 'reopen' }).filter({ hasText: 'To do' }).click();
        assert.deepEqual(await commands(), [['edit', { reopen: { taskId: 'done', stage: 1 } }]]);
        await reset();
        await drag('one', 'backlog', 'doing', { cancel: true });
        assert.deepEqual(await commands(), []);
        await drag('one', 'backlog', 'doing');
        await page.getByRole('dialog', { name: 'Give to an agent' }).waitFor();
        assert.deepEqual(await commands(), []);
        await reset();
        await drag('doing', 'doing', 'backlog');
        await page.getByText('Take this task back from its agent and return it to Backlog?', { exact: true }).waitFor();
        assert.deepEqual(await commands(), []);
        await reset();
        await drag('review', 'review', 'backlog');
        await page.waitForFunction(() => document.activeElement?.textContent?.trim() === 'Return to Backlog');
        assert.deepEqual(await commands(), []);
        await reset();
        await drag('review', 'review', 'done');
        await page.waitForFunction(() => document.activeElement?.textContent?.trim() === 'Accept');
        assert.deepEqual(await commands(), []);
        await reset();
        await card('one').locator('[data-task-select]').press('Shift+F10');
        await page.getByText('Move down', { exact: true }).click();
        assert.deepEqual(await commands(), [['edit', { place: { taskId: 'one', beforeTaskId: 'three' } }]]);
      }
      // The 1024 board shows fewer tabs than it has: at least one drag held at the row's end to bring its tab into view.
      if (size === '1024') assert.ok(holds > 0, `${size} ${colorScheme}: no drag needed a tab out of view, so the tab row's scroll went unchecked`);
      holds = 0;
      console.log(`${size} ${colorScheme}: passed`);
    }
  }
} finally {
  await browser?.close();
  await server.close();
}

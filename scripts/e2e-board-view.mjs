// ADR-0095 step 1: the read-only board view (Backlog, Doing, Done) over real mesh tasks, with disposable shell agents.
// No live hub or real coding agent/account is used. Needs the normal browser-harness prerequisites.
// AGORA_SCREENSHOTS=<dir> also saves screenshots in both themes and at phone width.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { relaySocket, startStack } from './browser-harness.mjs';
import { openProjectTab } from './e2e-frame.mjs';

async function mesh(bin, env, socket) {
  const child = spawn(bin, ['mesh', 'stdio', '--socket', socket], { env, stdio: ['pipe', 'pipe', 'ignore'] });
  const pending = new Map();
  let next = 0;
  createInterface({ input: child.stdout }).on('line', line => {
    const reply = JSON.parse(line);
    const request = pending.get(reply.id);
    if (!request) return;
    pending.delete(reply.id);
    clearTimeout(request.timer);
    if (reply.error) request.reject(new Error(JSON.stringify(reply.error)));
    else request.resolve(reply.result);
  });
  const call = (method, params) => new Promise((resolve, reject) => {
    const id = ++next;
    const timer = setTimeout(() => { pending.delete(id); reject(new Error(`MCP timed out: ${method}`)); }, 15000);
    pending.set(id, { resolve, reject, timer });
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
  });
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'board-view-fixture', version: '1' } });
  return {
    tool: async (name, args) => {
      const result = await call('tools/call', { name, arguments: args });
      assert.equal(!!result.isError, false, JSON.stringify(result));
      return JSON.parse(result.content.find(item => item.type === 'text').text);
    },
    close: () => child.kill(),
  };
}

let stack;
const clients = [];
try {
  stack = await startStack({ meshRelay: true, binary: process.env.AGORA_TEST_BINARY, ...(process.env.AGORA_TEST_EMBEDDED_WEB ? { web: '' } : {}) });
  const { page, run, bin, env, home, proj, errors } = stack;
  page.setDefaultTimeout(12000);
  const ids = [];
  for (let i = 0; i < 2; i++) {
    const out = run(['agent', 'start', 'shell', '--cwd', proj]);
    const id = out.match(/agent-\d+/)?.[0];
    assert.ok(id, out);
    ids.push(id);
  }
  await page.waitForFunction(() => document.querySelectorAll('aside button[aria-pressed]').length >= 2);
  for (const id of ids) clients.push(await mesh(bin, env, await relaySocket(home, id)));
  const [a, b] = clients;
  const mk = async (c, title, detail) => (await c.tool('task_create', { title, detail, depends_on: [] })).task_id;
  await mk(a, 'Write the release notes', 'plain detail');
  await mk(a, '<img src=x onerror=alert(1)> [click me](https://evil.example) <b>bold</b>');
  // Long, yet within the mesh's 512-byte bound for a title (`MAX_TITLE_BYTES`): 504 bytes.
  await mk(a, 'A very long title '.repeat(28));
  const doing = await mk(b, 'Port the parser to the new API');
  await b.tool('task_claim', { task_id: doing });
  await b.tool('lease_acquire', { paths: ['src/parser.rs', 'src/lexer.rs'], ttl_s: 300, reason: 'fixture' });
  const done = await mk(a, 'Fix the flaky test');
  await a.tool('task_claim', { task_id: done });
  await a.tool('task_complete', { task_id: done, summary: 'fixed' });

  await page.getByRole('tab', { name: /^(Projects|Projeler)$/ }).click();
  await page.locator('button[data-project-id]:visible').click();
  const dialog = page.getByRole('dialog');
  await dialog.waitFor();
  const col = id => dialog.locator(`[data-column="${id}"]`);
  await col('backlog').getByText('Write the release notes', { exact: true }).waitFor();
  await col('doing').getByText('Port the parser to the new API').waitFor();
  // Done starts as a strip with its count (t-16326).
  await col('done').locator('[data-lane-unfold]').click();
  await col('done').getByText('Fix the flaky test').waitFor();
  assert.equal(await dialog.locator('[data-task-id][data-selected]').count(), 0, 'cards start without a selection ring');
  assert.equal(await dialog.getByRole('radio', { name: 'Machine', exact: true }).count(), 0, 'a one-machine board does not offer machine grouping');
  assert.equal(await col('doing').locator('[data-board-holder] .kit-word').count(), 1);
  assert.equal(await col('done').locator('[data-board-holder] .kit-word').count(), 0);

  const screenshots = process.env.AGORA_SCREENSHOTS;
  if (screenshots) {
    mkdirSync(screenshots, { recursive: true });
    const shot = (name) => page.screenshot({ path: join(screenshots, name), animations: 'disabled' });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      // Colours fade over 150 ms when the theme changes (`transition-colors`): wait for the theme, two frames and the fade.
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.waitForTimeout(300);
      await shot(`board-view-${theme}.png`);
    }
  }

  const hostile = col('backlog').locator('[data-task-id]').filter({ hasText: '<img src=x' });
  assert.equal(await hostile.locator('img, a, b').count(), 0, 'task text never becomes markup');
  assert.ok((await hostile.innerText()).includes('<img src=x'));
  const claimed = col('doing').locator('[data-task-id]');
  const held = claimed.locator('summary');
  assert.equal(await held.innerText(), '2 files held');
  assert.equal(await claimed.getByText('src/parser.rs').isVisible(), false);
  await held.click();
  await claimed.getByText('src/parser.rs').waitFor();
  await held.click();

  const title = claimed.locator('[data-task-select]');
  // t-16326: Files and History are in the card's menu.
  const more = claimed.locator('.board-card__head [aria-haspopup=menu]');
  await more.click();
  for (const label of ['Files', 'History']) await page.getByRole('menuitem', { name: label, exact: true }).waitFor();
  await page.keyboard.press('Escape');
  for (const key of ['Enter', 'Space']) {
    await title.focus();
    await title.press(key);
    // The title opens the task's details, and closing them gives the focus back.
    await page.locator('[data-board-task-dialog]').waitFor();
    await page.keyboard.press('Escape');
    await page.locator('[data-board-task-dialog]').waitFor({ state: 'detached' });
    // The dialog's library gives the focus back in a task of its own, right after the dialog has left the page.
    await page.waitForFunction(() => document.activeElement?.matches('[data-column=doing] [data-task-select]'), null, { timeout: 2000 });
  }
  await col('backlog').getByRole('button', { name: 'Details for Write the release notes', exact: true }).click();
  await page.locator('[data-board-task-dialog]').waitFor();
  await page.keyboard.press('Escape');
  assert.equal(await col('backlog').locator('[data-task-id][data-selected]').count(), 1);

  // ADR-0163: the columns are one row, each at least `--board-column-min` (240 px) wide, that scrolls sideways inside the board when they do
  // not all fit; only where one column and the row's 1.5rem padding do not fit (t-11729: two, before), or on a phone-narrow window, is each
  // column a tab, whose cards scroll by themselves. A column the whole board has nothing in starts folded, a 2.75rem strip saying 0. The page never
  // scrolls sideways. Checked by the board's own width: at the window's size here, then at 720 and 800 px, where the window takes its
  // narrower layout and the board is its own page (the Projects tab's dialog belongs to the wide one, from 1024 px). At 720 px, beside
  // the page's list of projects, the board is narrower than one column, so its columns are tabs (a desktop window, not a phone-narrow
  // one); at 800 px, beside the list and without it, its columns are one row that scrolls sideways (t-11729).
  const measure = (lanes) => page.evaluate((selector) => {
    const el = document.querySelector(selector);
    if (!el) return undefined;
    const box = (e) => e.getBoundingClientRect();
    const cols = [...el.querySelectorAll(':scope > section')].filter((c) => box(c).height > 1);
    const root = getComputedStyle(document.documentElement);
    const start = el.scrollLeft;
    el.scrollLeft = el.scrollWidth;
    const last = cols.length ? box(cols[cols.length - 1]) : undefined;
    const shown = !!last && last.left >= box(el).left - 1 && last.right <= box(el).right + 1;
    el.scrollLeft = start;
    const frame = el.closest('[data-board-frame]') ?? el.parentElement;
    const cards = cols[0]?.querySelector(':scope > [data-lane-scroll]');
    return {
      rem: parseFloat(getComputedStyle(document.documentElement).fontSize) || 16,
      columns: cols.map((c) => [c.dataset.column, Math.round(box(c).width), c.hasAttribute('data-folded') ? c.querySelector('.board-lane-strip__count')?.textContent ?? '?' : '', c.querySelectorAll('[data-task-id]').length]),
      columnMin: parseFloat(root.getPropertyValue('--board-column-min')) || 0,
      narrow: matchMedia('(max-width: 699px)').matches,
      overflowX: getComputedStyle(el).overflowX,
      scrollbar: getComputedStyle(el).scrollbarColor,
      scrollbarWidth: getComputedStyle(el).scrollbarWidth,
      // The window's own bar (t-15768) is drawn by the pseudo-element; there a colour on the row itself would bring the system's back.
      ownBar: CSS.supports('selector(::-webkit-scrollbar)') ? [parseFloat(getComputedStyle(el, '::-webkit-scrollbar').height) || 0,
        parseFloat(root.getPropertyValue('--scrollbar-size')), getComputedStyle(el, '::-webkit-scrollbar-thumb').backgroundColor] : undefined,
      fits: el.scrollWidth <= el.clientWidth + 1,
      lastShown: shown,
      board: Math.round(box(frame).width),
      tabs: frame.querySelectorAll('[role=tablist] [role=tab]').length,
      cardsScroll: cards ? getComputedStyle(cards).overflowY : '',
      pageSideways: document.scrollingElement.scrollWidth > innerWidth + 1,
    };
  }, lanes);
  const checkBoard = (m, where) => {
    assert.ok(m, `${where}: no board columns`);
    assert.equal(m.pageSideways, false, `${where}: the page scrolls sideways`);
    const minimum = m.columnMin;
    const tabsDue = m.narrow || m.board < Math.max(minimum, 20 * m.rem) + 1.5 * m.rem;
    if (tabsDue) {
      assert.ok(m.tabs >= 4 && m.columns.length === 1, `${where}: a ${m.board} px board shows ${m.tabs} tabs and ${m.columns.length} columns`);
      assert.equal(m.cardsScroll, 'auto', `${where}: the column's cards do not scroll`);
    } else {
      assert.equal(m.tabs, 0, `${where}: a ${m.board} px board shows tabs`);
      assert.ok(m.columns.length >= 3, `${where}: ${JSON.stringify(m.columns)}`);
      for (const [id, width, folded, cards] of m.columns) {
        // And one the board has nothing in starts folded (a fresh browser: no fold kept), except To do.
        assert.ok(folded || cards > 0 || id === 'todo', `${where}: ${id} has no cards but is not folded`);
        // A folded column is one the board has nothing in (never To do), a 2.75rem strip saying 0; every other column keeps its minimum.
        if (folded) assert.ok(folded === '0' && id !== 'todo' && Math.abs(width - 2.75 * m.rem) <= 1, `${where}: ${id} is folded, ${width} px saying ${folded}`);
        else assert.ok(width >= minimum - 1, `${where}: ${id} is ${width} px, under ${minimum} px`);
      }
      assert.ok(/^(auto|scroll)$/.test(m.overflowX), `${where}: the columns' row does not scroll sideways (overflow-x ${m.overflowX})`);
      assert.notEqual(m.scrollbarWidth, 'none', where);
      if (m.ownBar === undefined) assert.notEqual(m.scrollbar, 'auto', where);
      else {
        const [height, token, thumb] = m.ownBar;
        assert.ok(m.scrollbar === 'auto' && height > 0 && height === token, `${where}: the row's bar is ${height} px, not ${token} (scrollbar-color ${m.scrollbar})`);
        assert.ok(thumb && !/^(transparent|rgba\(.*, 0\)|.* \/ 0\))$/.test(thumb), `${where}: the row's bar has no colour (${thumb})`);
      }
      assert.ok(m.lastShown, `${where}: the last column cannot be scrolled into view`);
    }
    console.log(`${where}: board ${m.board} px, ${tabsDue ? `${m.tabs} tabs` : `${m.columns.map(([id, w]) => `${id} ${w}`).join(', ')}${m.fits ? '' : ', scrolling sideways'}${m.ownBar ? `, bar ${m.ownBar[0]} px ${m.ownBar[2]}` : ''}`}`);
    return tabsDue;
  };
  checkBoard(await measure('[role=dialog] [data-board-lanes]'), `${page.viewportSize().width} px`);
  await page.keyboard.press('Escape');
  await dialog.waitFor({ state: 'detached' });
  await page.setViewportSize({ width: 800, height: 844 });
  const bar = page.locator('nav.shell-bar').getByRole('button', { name: /^Projects/ });
  if ((await bar.getAttribute('aria-current')) !== 'page') await bar.click();
  await openProjectTab(page, 'columns');
  const lanes = '[data-board-frame] [data-board-lanes]';
  await page.waitForFunction((l) => document.querySelector(`${l} [data-task-id]`), lanes);
  // A new window width: wait for the board's frame to take it (its width moves, then two frames pass), not for tabs to come or go, so a
  // wrong tab rule fails on checkBoard's named assert below rather than on a wait.
  const resize = async (width) => {
    const frame = () => page.evaluate((l) => document.querySelector(l)?.closest('[data-board-frame]')?.getBoundingClientRect().width ?? 0, lanes);
    const before = await frame();
    await page.setViewportSize({ width, height: 844 });
    await page.waitForFunction(([l, b]) => (document.querySelector(l)?.closest('[data-board-frame]')?.getBoundingClientRect().width ?? 0) !== b, [lanes, before]);
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
    await page.waitForFunction((l) => document.querySelector(`${l} [data-task-id]`), lanes);
  };
  // 720 px beside the list: the desktop's tabs, by the board's width alone.
  await resize(720);
  for (const theme of ['dark', 'light']) {
    await page.emulateMedia({ colorScheme: theme });
    await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
    const m = await measure(lanes);
    assert.equal(m.narrow, false, '720 px is a desktop window, not a phone-narrow one');
    assert.equal(checkBoard(m, `720 px beside the list ${theme}`), true, `720 px beside the list ${theme}: a ${m.board} px board shows its row`);
  }
  await resize(800);
  for (const listed of [true, false]) {
    if (!listed) {
      const before = (await measure(lanes)).board;
      await page.getByRole('button', { name: 'Hide this panel', exact: true }).click();
      await page.waitForFunction(([l, b]) => document.querySelector(l)?.closest('[data-board-frame]')?.getBoundingClientRect().width > b + 100, [lanes, before]);
    }
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      const where = `800 px ${listed ? 'beside the list' : 'without the list'} ${theme}`;
      const m = await measure(lanes);
      const tabs = checkBoard(m, where);
      assert.equal(tabs, false, `${where}: a ${m.board} px board shows tabs`);
      assert.equal(m.fits, false, `${where}: ${m.columns.length} columns fit, so nothing here scrolls sideways`);
      if (screenshots) await page.screenshot({ path: join(screenshots, `board-view-narrow${listed ? '' : '-unlisted'}-${theme}.png`), animations: 'disabled' });
    }
  }
  if (screenshots) {
    // The same board with the text at 150 %.
    await page.evaluate(() => { document.documentElement.style.zoom = '1.5'; });
    await page.setViewportSize({ width: 1024, height: 768 });
    await page.waitForTimeout(300);
    await page.screenshot({ path: join(screenshots, 'board-view-zoom150-light.png'), animations: 'disabled' });
    await page.evaluate(() => { document.documentElement.style.zoom = ''; });
  }
  assert.deepEqual(errors, []);
  console.log('PASS: the board view shows Backlog, Doing and Done over real tasks, with inert task text, selectable cards, keyboard actions and a held-files disclosure; at 720 px beside the list of projects its columns are tabs, and at 800 px, beside the list or without it, they scroll sideways.');
} finally {
  for (const c of clients) c.close();
  await stack?.close();
}

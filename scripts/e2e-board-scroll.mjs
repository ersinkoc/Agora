// t-5499 (the maintainer): the Board never scrolls as a page. Backlog, Doing and Done each scroll their own cards under a head that stays
// and page them 50 at a time with Show more; where the board is too narrow for its columns side by side they are tabs, one whole column
// at a time. A real hub and node with 150 mesh tasks (100 in Backlog, 10 in Doing, 40 in Done, made by six disposable agents: an agent
// makes at most 30 a minute), at 1440 × 900 and 1024 × 768 (the second area and the right sidebar as they open) and a 390 × 844 phone,
// dark and light. Checks, at each:
//   1. Nothing around the board scrolls: the page, the main area, the board's frame and its lanes have no more height than they show.
//   2. Each column is inside the window, and a column with more cards than it shows scrolls them itself.
//   3. The wheel over Backlog scrolls Backlog alone: the title, the filter and the column heads (or the tabs) keep their place.
//   4. Backlog shows 50 cards and "Show more (50 of 100)" at the end of its scroll; Show more adds 50, then the rest.
//   5. Tabs exactly where one column and the row's 1.5rem padding do not fit (a column's minimum: `--board-column-min` or 20rem,
//      ADR-0163, t-11729), and on a phone-narrow window (under 700 px); none at 1440 and 1024, where the columns are one row that
//      scrolls sideways.
//   7. A column the whole board has nothing in (Blocked here) starts folded: a 2.75rem strip saying its count, 0 (t-11729,
//      docs/ux/task-board.md); unfolded, it is a column as wide as the others whose cards scroll by themselves.
//   6. Grouped by agent (1440): the lanes are one row that scrolls sideways if it must, and the page still does not scroll.
//
//   cd apps/web && npm ci && npm run gen && npm run build
//   AGORA_TEST_BINARY=target/debug/agora PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-board-scroll.mjs
//   AGORA_SCREENSHOTS=<dir> …   also writes board-scroll-{1440,1024,phone}-{dark,light}.png
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { relaySocket, startStack } from './browser-harness.mjs';
import { openProjectTab } from './e2e-frame.mjs';

const shots = process.env.AGORA_SCREENSHOTS ? resolve(process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });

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
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'board-scroll-fixture', version: '1' } });
  return {
    tool: async (name, args) => {
      const result = await call('tools/call', { name, arguments: args });
      assert.equal(!!result.isError, false, JSON.stringify(result));
      return JSON.parse(result.content.find(item => item.type === 'text').text);
    },
    close: () => child.kill(),
  };
}

// What scrolls, and where things are, in CSS pixels.
const MEASURE = () => {
  const r = (e) => e.getBoundingClientRect();
  const frame = document.querySelector('[data-board-frame]');
  const lanes = frame?.querySelector('[data-board-lanes]');
  const over = (e) => Math.round(e.scrollHeight - e.clientHeight);
  // 1. The frame, the lanes and every ancestor up to the page: none holds more height than it shows.
  const around = [];
  if (lanes) around.push(['lanes', lanes]);
  for (let e = frame; e; e = e.parentElement) around.push([e.tagName.toLowerCase() + (e.className && typeof e.className === 'string' ? '.' + e.className.split(/\s+/)[0] : ''), e]);
  around.push(['page', document.scrollingElement]);
  // Only what a person can scroll counts: an element that clips (overflow hidden) shows no more than its box.
  const canScroll = (e) => e === document.scrollingElement || /^(auto|scroll)$/.test(getComputedStyle(e).overflowY);
  const scrolls = around.filter(([, e]) => over(e) > 1 && canScroll(e)).map(([name, e]) => `${name} ${over(e)} px`);
  const sections = lanes ? [...lanes.querySelectorAll(':scope > section')].filter((s) => r(s).height > 1) : [];
  return {
    board: frame ? Math.round(r(frame).width) : 0,
    rem: parseFloat(getComputedStyle(document.documentElement).fontSize) || 16,
    columnMin: parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--board-column-min')) || 0,
    narrow: matchMedia('(max-width: 699px)').matches,
    tabs: frame ? [...frame.querySelectorAll('[role=tablist] [role=tab]')].map((t) => t.textContent) : [],
    scrolls,
    clipped: around.filter(([, e]) => over(e) > 1 && !canScroll(e)).map(([name, e]) => `${name} ${over(e)} px (${getComputedStyle(e).overflowY})`),
    height: innerHeight,
    lanes: sections.map((s) => {
      const sc = s.querySelector(':scope > [data-lane-scroll]');
      const last = sc?.lastElementChild;
      return {
        id: s.dataset.column ?? s.dataset.lane, top: Math.round(r(s).top), bottom: Math.round(r(s).bottom), left: Math.round(r(s).left),
        width: Math.round(r(s).width), folded: s.hasAttribute('data-folded'), strip: s.querySelector('.board-lane-strip__count')?.textContent ?? '',
        cards: sc ? sc.querySelectorAll('[data-task-id]').length : -1, over: sc ? over(sc) : -1, overflowY: sc ? getComputedStyle(sc).overflowY : '',
        more: last?.tagName === 'BUTTON' ? last.textContent : '',
      };
    }),
  };
};

// The parts that must keep their place while a column scrolls.
const PLACES = () => {
  const frame = document.querySelector('[data-board-frame]');
  const y = (e) => (e ? Math.round(e.getBoundingClientRect().top) : null);
  return {
    title: y(document.querySelector('main[data-place] .shell-main__title') ?? document.querySelector('[data-phone-board-top]')),
    tools: y(frame?.querySelector('[data-board-tools]')),
    heads: [...(frame?.querySelectorAll('[data-board-lanes] > section > h3, [role=tablist]') ?? [])].map(y),
  };
};

let stack;
const clients = [];
const failures = [];
const check = (ok, msg) => { if (!ok) { failures.push(msg); console.log(`FAIL ${msg}`); } };
try {
  stack = await startStack({ meshRelay: true, binary: process.env.AGORA_TEST_BINARY, ...(process.env.AGORA_TEST_EMBEDDED_WEB ? { web: '' } : {}) });
  const { page, run, bin, env, home, proj, origin } = stack;
  page.setDefaultTimeout(15000);
  await page.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* as it is */ } });
  const ids = [];
  for (let i = 0; i < 6; i++) {
    const out = run(['agent', 'start', 'shell', '--cwd', proj]);
    const id = out.match(/agent-\d+/)?.[0];
    assert.ok(id, out);
    ids.push(id);
  }
  for (const id of ids) clients.push(await mesh(bin, env, await relaySocket(home, id)));
  // 25 tasks from each of six agents (30 a minute each): 100 stay open, 10 are held, 40 are done.
  let n = 0;
  for (const c of clients) {
    for (let i = 0; i < 25; i++) {
      n += 1;
      const { task_id } = await c.tool('task_create', { title: `Task ${String(n).padStart(3, '0')}: ${n % 3 ? 'tidy the parser' : 'write the release notes for the next version'}`, depends_on: [] });
      if (n > 100 && n <= 110) await c.tool('task_claim', { task_id });
      if (n > 110) { await c.tool('task_claim', { task_id }); await c.tool('task_complete', { task_id, summary: 'done' }); }
    }
  }
  assert.equal(n, 150);

  const open = async (viewport, phone) => {
    await page.setViewportSize(viewport);
    await page.goto(`${origin}/#/${phone ? 'board' : ''}`);
    // A new page each time: the same address with a hash would keep the last size's Show more.
    // t-11729: folds and widths are kept on this device; each size starts from the board's own (an empty column folded).
    await page.evaluate(() => localStorage.removeItem('agora.board.lanes.v1'));
    await page.reload();
    if (!phone) {
      await page.waitForSelector('nav.shell-bar', { timeout: 30000 });
      const b = page.locator('nav.shell-bar').getByRole('button', { name: /^Projects/ });
      if ((await b.getAttribute('aria-current')) !== 'page') await b.click();
      await openProjectTab(page, 'columns');
    }
    await page.waitForFunction(() => {
      const f = document.querySelector('[data-board-frame]');
      const lanes = f?.querySelectorAll('[data-board-lanes] [data-task-id]').length ?? 0;
      const counts = [...(f?.querySelectorAll('h3 .kit-tag, .board-lane-strip__count, [role=tab] .board-lane-tabs__count') ?? [])].map((e) => Number(e.textContent));
      return lanes > 0 && counts.reduce((a, b) => a + b, 0) === 150;
    }, null, { timeout: 30000 });
    await page.waitForTimeout(600);
  };

  for (const [size, viewport] of [['1440', { width: 1440, height: 900 }], ['1024', { width: 1024, height: 768 }], ['phone', { width: 390, height: 844 }], ['phone360', { width: 360, height: 740 }]]) {
    const phone = size.startsWith('phone');
    await open(viewport, phone);
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForTimeout(400);
      const where = `${size} ${theme}`;
      const m = await page.evaluate(MEASURE);
      const one = Math.max(m.columnMin, 20 * m.rem) + 1.5 * m.rem;
      const tabsDue = m.narrow || m.board < one;
      console.log(`${where}: board ${m.board} px, ${m.tabs.length ? `tabs ${m.tabs.join(' · ')}` : `${m.lanes.length} columns`}, lanes ${JSON.stringify(m.lanes.map((l) => [l.id, l.cards, l.over]))}${m.clipped.length ? `, clipped (no scroll): ${m.clipped.join(', ')}` : ''}`);
      // 1.
      check(m.scrolls.length === 0, `${where}: something around the board scrolls: ${m.scrolls.join(', ')}`);
      // 2.
      for (const l of m.lanes) {
        check(l.top >= 0 && l.bottom <= m.height + 0.5, `${where}: ${l.id} lies ${l.top}–${l.bottom} px, outside the ${m.height} px window`);
        // 7. The folded columns are the one the board has nothing in, a 2.75rem strip saying 0, and Done with its count (t-16326); every other column scrolls its cards.
        if (l.folded) check(l.strip === { blocked: '0', done: '40' }[l.id] && Math.abs(l.width - 2.75 * m.rem) <= 1, `${where}: ${l.id} is folded (${l.width} px, count ${l.strip})`);
        else check(l.overflowY === 'auto', `${where}: ${l.id}'s cards do not scroll (overflow-y ${l.overflowY})`);
      }
      if (!m.tabs.length) {
        const folded = m.lanes.filter((l) => l.folded).map((l) => l.id).join(',');
        check(folded === 'blocked,done', `${where}: the folded columns are "${folded}", not Blocked and Done`);
      }
      // 5.
      check(!!m.tabs.length === tabsDue, `${where}: a ${m.board} px board ${m.tabs.length ? 'shows tabs' : 'shows no tabs'} (${tabsDue ? 'due' : 'not due'}: below ${one} px or a phone-narrow window)`);
      if (size === '1440') check(m.lanes.length >= 4 && new Set(m.lanes.map((l) => l.left)).size === m.lanes.length && new Set(m.lanes.map((l) => l.top)).size === 1, `${where}: the columns are not one row`);
      if (phone) check(m.tabs.length >= 4, `${where}: the phone shows no column tabs`);
      // To do shows where the hub keeps the stage (board.stage.v1); nothing here puts a task there.
      if (m.tabs.length) check(m.tabs.filter((tab) => tab !== 'To do 0').join('|') === 'Backlog 100|Doing 10|Blocked 0|Done 40', `${where}: tabs say ${m.tabs.join('|')}`);
      if (shots) await page.screenshot({ path: join(shots, `board-scroll-${size}-${theme}.png`), animations: 'disabled' });
    }

    // 3. and 4., once per size: the wheel over Backlog, then Show more.
    if ((await page.evaluate(MEASURE)).tabs.length) await page.getByRole('tab', { name: /^Backlog/ }).click();
    const backlog = page.locator('[data-board-lanes] > section[data-column=backlog]');
    const scroller = backlog.locator(':scope > [data-lane-scroll]');
    assert.equal(await scroller.locator('[data-task-id]').count(), 50, `${size}: Backlog shows ${await scroller.locator('[data-task-id]').count()} cards, not 50`);
    const before = await page.evaluate(PLACES);
    const box = await scroller.boundingBox();
    await page.mouse.move(box.x + box.width / 2, box.y + Math.min(box.height / 2, 120));
    for (let i = 0; i < 40; i++) await page.mouse.wheel(0, 600);
    await page.waitForTimeout(500);
    const after = await page.evaluate(PLACES);
    const top = await scroller.evaluate((e) => e.scrollTop);
    check(top > 0, `${size}: the wheel over Backlog did not scroll it`);
    check(JSON.stringify(after) === JSON.stringify(before), `${size}: parts moved while Backlog scrolled: ${JSON.stringify(before)} → ${JSON.stringify(after)}`);
    check((await page.evaluate(MEASURE)).scrolls.length === 0, `${size}: something around the board scrolls after the wheel`);
    const more = scroller.locator(':scope > button');
    check((await more.textContent()) === 'Show more (50 of 100)', `${size}: Show more says ${await more.textContent()}`);
    check(await more.isVisible() && await more.evaluate((b) => { const a = b.getBoundingClientRect(), s = b.parentElement.getBoundingClientRect(); return a.top >= s.top - 0.5 && a.bottom <= s.bottom + 0.5; }),
      `${size}: Show more is not in view at the end of Backlog's scroll`);
    await more.click();
    await page.waitForFunction(() => document.querySelectorAll('[data-board-lanes] > section[data-column=backlog] [data-task-id]').length === 100);
    // 100 open tasks: the second page is the last, so Show more is gone.
    check(await scroller.locator(':scope > button').count() === 0, `${size}: Show more is still offered with every card shown`);
    check((await page.evaluate(MEASURE)).scrolls.length === 0, `${size}: something around the board scrolls after Show more`);

    // 7., once per size with columns, after 3. and 4. (unfolding scrolls the row to Blocked): the folded Blocked unfolds into a column like the others, whose cards scroll by themselves.
    if (!(await page.evaluate(MEASURE)).tabs.length) {
      await page.locator('[data-board-lanes] > section[data-column=blocked] [data-lane-unfold]').click();
      await page.waitForFunction(() => !document.querySelector('[data-board-lanes] > section[data-column=blocked]')?.hasAttribute('data-folded'));
      const m = await page.evaluate(MEASURE);
      const blocked = m.lanes.find((l) => l.id === 'blocked');
      check(!!blocked && !blocked.folded && blocked.overflowY === 'auto' && blocked.width >= m.columnMin - 1,
        `${size}: Blocked unfolded is ${JSON.stringify(blocked)}, not a column at least ${m.columnMin} px whose cards scroll`);
      check(m.scrolls.length === 0, `${size}: something around the board scrolls with Blocked unfolded: ${m.scrolls.join(', ')}`);
    }
  }

  // 6. Grouped by agent, at 1440: one row of lanes as tall as the board.
  await open({ width: 1440, height: 900 }, false);
  // In the window the grouping is the second area's (a select under its Show disclosure).
  const group = page.getByRole('combobox', { name: 'Columns by' });
  if (!(await group.isVisible())) await page.getByText('Show', { exact: true }).first().click();
  await group.selectOption('agent');
  await page.waitForFunction(() => document.querySelectorAll('[data-board-lanes] > section[data-lane]').length > 1);
  await page.waitForTimeout(400);
  const g = await page.evaluate(MEASURE);
  console.log(`1440 by agent: ${g.lanes.length} lanes, ${JSON.stringify(g.lanes.map((l) => [l.id, l.cards, l.top]))}`);
  check(g.scrolls.length === 0, `1440 by agent: something around the board scrolls: ${g.scrolls.join(', ')}`);
  check(new Set(g.lanes.map((l) => l.top)).size === 1, '1440 by agent: the lanes are not one row');
  for (const l of g.lanes) check(l.bottom <= g.height + 0.5 && l.overflowY === 'auto', `1440 by agent: ${l.id} passes the window or does not scroll`);
  if (shots) await page.screenshot({ path: join(shots, 'board-scroll-1440-agents-dark.png'), animations: 'disabled' });

  check(stack.errors.length === 0, `page errors: ${stack.errors.join(' | ')}`);
} finally {
  for (const c of clients) c.close();
  await stack?.close();
}
if (failures.length) { console.log(`${failures.length} failed`); process.exit(1); }
console.log('board scroll: all ok');

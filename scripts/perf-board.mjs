// The project's board with many cards in a window that knows many agents (docs/design/performance.md): opening the board, a card dragged
// for 60 frames, opening and closing a card, and a minute of watching it while agents work. At 1440 and 390 px, with the processor as it
// is and slowed four times. A real hub and node: 12 disposable mesh agents make the 300 cards (160 open, 40 in Doing, 100 done), and the
// other agents are seeded into the stopped hub (scripts/perf-seed-agents.py), so their machines are offline. While "agents work", the 12
// take and give back a file five times a second in all, which reaches the window as any change of the project does.
//
//   cargo build --release -p agora && (cd apps/web && npm ci && npm run gen && npm run build)
//   AGORA_PERF_BIN=<agora> PW_DIR=<dir with node_modules/playwright-core> node scripts/perf-board.mjs
// The fake agent stands beside the binary. AGORA_PERF_WEB_DIR: another built window. AGORA_PERF_FLEET="nodes projects agents" (10 5 10).
// AGORA_PERF_SIZES (1440,390), AGORA_PERF_CPU (1,4) and AGORA_PERF_WATCH_S (60) make a shorter run. PYTHON as in perf-tree.mjs.
// `busy` is the page's main thread in ms a frame or a second (its tasks), `script`, `style` and `layout` are parts of it.
import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { fileURLToPath } from 'node:url';
import { relaySocket, startStack } from './browser-harness.mjs';
import { openProjectTab, goPlace } from './e2e-frame.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const fleet = (process.env.AGORA_PERF_FLEET ?? '10 5 10').split(/\s+/);
const numbers = (name, or) => (process.env[name] ?? or).split(',').map(Number);
const sizes = numbers('AGORA_PERF_SIZES', '1440,390'), rates = numbers('AGORA_PERF_CPU', '1,4'), watch = Number(process.env.AGORA_PERF_WATCH_S ?? 60);
const AGENTS = 12, EACH = 25, OPEN = 160, DOING = 40, CARDS = AGENTS * EACH;
const pct = (xs, q) => Number([...xs].sort((a, b) => a - b)[Math.floor(q * (xs.length - 1))].toFixed(1));
const spread = (xs) => ({ p50: pct(xs, 0.5), p95: pct(xs, 0.95), max: pct(xs, 1) });
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

async function mesh(bin, env, socket) {
  const child = spawn(bin, ['mesh', 'stdio', '--socket', socket], { env, stdio: ['pipe', 'pipe', 'ignore'] });
  const pending = new Map();
  let next = 0;
  createInterface({ input: child.stdout }).on('line', (line) => {
    const reply = JSON.parse(line), request = pending.get(reply.id);
    if (!request) return;
    pending.delete(reply.id);
    clearTimeout(request.timer);
    if (reply.error) request.reject(new Error(JSON.stringify(reply.error))); else request.resolve(reply.result);
  });
  const call = (method, params) => new Promise((resolve, reject) => {
    const id = ++next;
    const timer = setTimeout(() => { pending.delete(id); reject(new Error(`MCP timed out: ${method}`)); }, 15000);
    pending.set(id, { resolve, reject, timer });
    child.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id, method, params })}\n`);
  });
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'board-perf-fixture', version: '1' } });
  return {
    tool: async (name, args) => {
      const result = await call('tools/call', { name, arguments: args });
      assert.equal(!!result.isError, false, JSON.stringify(result));
      return JSON.parse(result.content.find((item) => item.type === 'text').text);
    },
    close: () => child.kill(),
  };
}

const clients = [];
const stack = await startStack({ meshRelay: true, ...(process.env.AGORA_PERF_WEB_DIR ? { web: process.env.AGORA_PERF_WEB_DIR } : {}) });
try {
  const { page: first, run, bin, env, home, proj, origin, hubDir, stopHub, startHub } = stack;
  const ids = Array.from({ length: AGENTS }, () => run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)[0]);
  for (const id of ids) clients.push(await mesh(bin, env, await relaySocket(home, id)));
  let n = 0;
  for (const c of clients) for (let i = 0; i < EACH; i++) {
    n += 1;
    const { task_id } = await c.tool('task_create', { title: `Task ${String(n).padStart(3, '0')}: ${n % 3 ? 'tidy the parser' : 'write the release notes for the next version'}`, depends_on: [] });
    if (n > OPEN) await c.tool('task_claim', { task_id });
    if (n > OPEN + DOING) await c.tool('task_complete', { task_id, summary: 'done' });
  }
  await stopHub();
  execFileSync(process.env.PYTHON ?? 'python3', ['-I', join(root, 'scripts/perf-seed-agents.py'), join(hubDir, 'hub.db'), ...fleet], { stdio: 'ignore' });
  await startHub();
  await pause(3000);
  const browser = first.context().browser(), storageState = await first.context().storageState();
  await first.close();

  for (const width of sizes) for (const rate of rates) {
    const phone = width < 700;
    const context = await browser.newContext({ ignoreHTTPSErrors: true, storageState, viewport: { width, height: phone ? 844 : 900 } });
    await context.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* as it is */ } });
    const page = await context.newPage();
    page.setDefaultTimeout(30000);
    await page.goto(`${origin}/#/${phone ? 'board' : ''}`);
    if (!phone) { await page.waitForSelector('nav.shell-bar'); await goPlace(page, 'Projects'); await openProjectTab(page, 'columns'); }
    // The window opens on the project the agents work in, or names it in its list of projects.
    const cards = '[data-board-lanes] [data-task-id]';
    if (!await page.locator(cards).first().waitFor({ timeout: 5000 }).then(() => true, () => false)) {
      await page.getByRole('button', { name: /^proj\b/ }).first().click();
      if (!phone) await openProjectTab(page, 'columns');
    }
    const counted = () => page.evaluate(() => [...document.querySelectorAll('[data-board-frame] h3 .kit-tag, .board-lane-strip__count, [role=tab] .board-lane-tabs__count')].reduce((a, e) => a + Number(e.textContent), 0));
    for (let i = 0; i < 100 && await counted() !== CARDS; i++) await pause(200);
    assert.equal(await counted(), CARDS, 'the board shows every card');
    await page.waitForTimeout(1500);
    const cdp = await context.newCDPSession(page);
    await cdp.send('Performance.enable');
    await cdp.send('Emulation.setCPUThrottlingRate', { rate });
    const metrics = async () => Object.fromEntries((await cdp.send('Performance.getMetrics')).metrics.map((m) => [m.name, m.value]));
    const cost = async (act, per) => {
      const from = await metrics(), t = performance.now();
      const result = await act();
      const to = await metrics(), by = typeof per === 'function' ? per(performance.now() - t) : per;
      const ms = (name) => Number(((to[name] - from[name]) * 1000 / by).toFixed(1));
      return { ...result, busy: ms('TaskDuration'), script: ms('ScriptDuration'), style: ms('RecalcStyleDuration'), layout: ms('LayoutDuration') };
    };
    await page.evaluate(() => {
      window.__long = [];
      new PerformanceObserver((l) => window.__long.push(...l.getEntries().map((e) => e.duration))).observe({ entryTypes: ['longtask'] });
    });
    const long = async () => { const all = await page.evaluate(() => window.__long.splice(0)); return { longTasks: all.length, longest: Math.round(Math.max(0, ...all)) }; };
    const say = async (act, result) => console.log(JSON.stringify({ width, cpu: `x${rate}`, act, ...result, ...await long() }));
    const shown = await page.evaluate((s) => ({ cards: document.querySelectorAll(s).length, nodes: document.querySelectorAll('body *').length }), cards);
    await say('the board', shown);

    // 1. From Home to the board's cards, by address: the way back to a board the window has shown.
    const at = await page.evaluate(() => location.hash);
    const opening = await cost(() => page.evaluate(async ([s, at]) => {
      const frame = () => new Promise((ok) => requestAnimationFrame(() => setTimeout(ok, 0)));
      const until = async (f) => { const t = performance.now(); while (!f()) { if (performance.now() - t > 20000) throw new Error(`never: ${location.hash}`); await frame(); } };
      const took = [];
      for (let i = 0; i < 8; i++) {
        location.hash = '#/home';
        await until(() => !document.querySelector(s));
        await new Promise((ok) => setTimeout(ok, 600));
        const t = performance.now();
        location.hash = at;
        await until(() => document.querySelector(s));
        await frame();
        took.push(performance.now() - t);
        await new Promise((ok) => setTimeout(ok, 400));
      }
      return { took };
    }, [cards, at]), 8);
    await say('open the board', { ms: spread(opening.took) });

    // 2. A Backlog card dragged for 60 frames down its column and over to the next one (a phone's own column only), then Escape.
    const drag = await cost(() => page.evaluate(async () => {
      const lane = document.querySelector('[data-column="backlog"]'), card = lane.querySelectorAll('[data-task-id]')[1];
      const from = card.querySelector('.board-card__head').getBoundingClientRect(), box = lane.getBoundingClientRect();
      const point = (type, x, y, target) => target.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, composed: true, pointerId: 1, pointerType: 'mouse', isPrimary: true, button: type === 'pointermove' ? -1 : 0, buttons: 1, clientX: x, clientY: y }));
      const x0 = from.left + from.width / 2, y0 = from.top + from.height / 2;
      point('pointerdown', x0, y0, card.querySelector('.board-card__head'));
      const gaps = [];
      let ghost = 0, targets = new Set();
      let last = await new Promise((ok) => requestAnimationFrame(ok));
      for (let i = 1; i <= 60; i++) {
        const x = x0 + (i > 40 ? (i - 40) * box.width / 20 * (innerWidth < 700 ? 0.1 : 1) : i % 7), y = y0 + Math.min(i, 40) * (box.bottom - y0 - 60) / 40;
        point('pointermove', x, y, document.elementFromPoint(x, y) ?? document.body);
        const now = await new Promise((ok) => requestAnimationFrame(ok));
        gaps.push(now - last);
        last = now;
        if (document.querySelector('[data-board-drag-ghost]')) ghost++;
        const mark = document.querySelector('[data-task-id][class*="border-t-2"], [data-task-id][class*="border-b-2"]');
        const over = document.querySelector('[data-lane-frame][class*="ring-accent"], [role=tabpanel][class*="ring-accent"]');
        if (over) targets.add(`${over.dataset.column} ${mark?.dataset.taskId ?? ''}`);
      }
      dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
      await new Promise((ok) => setTimeout(ok, 300));
      return { gaps, ghost, targets: targets.size };
    }), 60);
    assert.ok(drag.ghost > 50, `the card was dragged: its picture stood in ${drag.ghost} of 60 frames`);
    const { gaps, ...dragCost } = drag;
    await say('drag, 60 frames', { frameMs: spread(gaps), ...dragCost });

    // 3. A card's details opened by its title and closed by Escape.
    const card = await cost(() => page.evaluate(async (s) => {
      const frame = () => new Promise((ok) => requestAnimationFrame(() => setTimeout(ok, 0)));
      const until = async (f, w) => { const t = performance.now(); while (!f()) { if (performance.now() - t > 20000) throw new Error(`never ${w}`); await frame(); } };
      const open = [], close = [];
      for (let i = 0; i < 10; i++) {
        const button = document.querySelectorAll(`${s} [data-task-select]`)[i % 5];
        let t = performance.now();
        button.click();
        await until(() => document.querySelector('[role=dialog]'), 'opened');
        await frame();
        open.push(performance.now() - t);
        await new Promise((ok) => setTimeout(ok, 500));
        t = performance.now();
        document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
        await until(() => !document.querySelector('[role=dialog]'), 'closed');
        await frame();
        close.push(performance.now() - t);
        await new Promise((ok) => setTimeout(ok, 300));
      }
      return { open, close };
    }, cards), 10);
    const { open: opened, close: closed, ...cardCost } = card;
    await say('open a card', { ms: spread(opened) });
    await say('close a card', { ms: spread(closed) });
    await say('open and close, once', cardCost);

    // 4. The board watched while the agents work; the same beside it with the board closed, so that the window's own share is known.
    const work = async (seconds) => {
      const end = performance.now() + seconds * 1000;
      let changes = 0;
      await Promise.all(clients.map(async (c, i) => {
        await pause(i * 400);
        while (performance.now() < end) {
          const { lease_id } = await c.tool('lease_acquire', { paths: [`src/part-${i}.rs`], ttl_s: 60, reason: 'measuring' });
          await pause(2400);
          await c.tool('lease_release', { lease_id });
          await pause(2400);
          changes += 2;
        }
      }));
      return { changes };
    };
    await say('agents work, board open, a second', await cost(() => work(watch), (ms) => ms / 1000));
    await page.evaluate(() => { location.hash = '#/home'; });
    await page.waitForTimeout(1500);
    await long();
    await say('agents work, Home open, a second', await cost(() => work(Math.ceil(watch / 3)), (ms) => ms / 1000));
    await context.close();
  }
} finally {
  for (const c of clients) c.close();
  await stack.close();
}

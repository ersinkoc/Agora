// The reconnect burst (ADR-0100 Amendment B, t-8862): PERF_PANES shells in a grid (default 20), each with PERF_LINES lines of 78 digits
// (default 1500), then the hub restarts. It counts the bytes the window receives from the hub restart until 20 s after a key typed into
// the first pane shows again, and how long that key took to show: a reconnect that rebuilds every pane from the node's history sends
// more than one that repaints the screens only, and this says how much more and whether input waits behind it.
//
//   PW_DIR=<dir with node_modules/playwright-core> [AGORA_TEST_WEB=<dist>] [PERF_PANES=20] [PERF_LINES=1500] node scripts/perf-reconnect.mjs
// Uses only a throw-away project and shells. See browser-harness.mjs for prerequisites.
import { setTimeout as sleep } from 'node:timers/promises';
import { startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

const n = Number(process.env.PERF_PANES ?? 20);
const lines = Number(process.env.PERF_LINES ?? 1500);
const stack = await startStack({ ...(process.env.AGORA_TEST_WEB ? { web: process.env.AGORA_TEST_WEB } : {}) });
const { page, start, stopHub, startHub, origin } = stack;
let failed = false;
try {
  page.setDefaultTimeout(30_000);
  for (let i = 0; i < n; i++) await start('Shell');
  await page.addInitScript(() => {
    window.__paneText = (id) => [...(document.querySelector(`#${id} .xterm-rows`)?.children ?? [])].map((r) => r.textContent).join('\n');
  });
  // The shells as a grid of panes (rows of at most 4), written as the window's own layout and loaded by a reload.
  // Each shell's pane binding: a binding the window already wrote for one gives the form; the others follow it by agent id.
  const bound = await page.evaluate(() => {
    const found = new Set();
    const walk = (x) => { if (x && typeof x === 'object') { if (x.type === 'pane' && x.bind?.agent) found.add(x.bind.agent); Object.values(x).forEach(walk); } };
    try { walk(JSON.parse(localStorage.getItem('agora.workspace.v1') ?? 'null')); } catch { /* none */ }
    return [...found];
  });
  const sample = bound[0] ?? '';
  const agentIds = [...new Set(stack.run(['agent', 'list']).match(/agent-\d+/g) ?? [])];
  const agents = agentIds.map((a) => sample.replace(/agent-\d+/, a));
  if (agents.length < n) throw new Error(`${n} panes need ${n} shells in the layout, the window has ${agents.length}`);
  const cols = Math.min(4, n);
  let id = 0;
  const cell = (agent) => ({ type: 'pane', id: `g${id++}`, panel: 'terminal', bind: { agent } });
  const row = (list) => (list.length === 1 ? cell(list[0]) : { type: 'split', direction: 'row', ratios: list.map(() => 1 / list.length), children: list.map(cell) });
  const rows = Array.from({ length: Math.ceil(n / cols) }, (_, r) => agents.slice(r * cols, Math.min(n, (r + 1) * cols)));
  const root = rows.length === 1 ? row(rows[0]) : { type: 'split', direction: 'column', ratios: rows.map(() => 1 / rows.length), children: rows.map(row) };
  await page.evaluate((w) => localStorage.setItem('agora.workspace.v1', JSON.stringify(w)), { version: 1, layout: { version: 1, root }, focus: 'g0', touched: true });
  await page.goto(`${origin}/#/`);
  await page.reload();
  await goPlace(page, 'Agents');
  await page.waitForFunction((k) => document.querySelectorAll('[data-pane] .xterm').length === k, n).catch(async (e) => {
    console.log(`panes drawn: ${await page.evaluate(() => document.querySelectorAll('[data-pane] .xterm').length)}; data-pane ${await page.evaluate(() => document.querySelectorAll('[data-pane]').length)}; layout ${await page.evaluate(() => (localStorage.getItem('agora.workspace.v1') ?? '').slice(0, 300))}; url ${page.url()}; body ${(await page.locator('body').innerText()).replace(/\s+/g, ' ').slice(0, 300)}`);
    throw e;
  });
  const ids = await page.evaluate(() => [...document.querySelectorAll('[data-pane]')].filter((p) => p.querySelector('.xterm'))
    .map((p) => [p.id, p.getBoundingClientRect()]).sort(([, a], [, b]) => a.top - b.top || a.left - b.left).map(([x]) => x));
  const type = async (pane, text) => { await page.locator(`#${pane} .xterm`).click(); await page.keyboard.type(text, { delay: 0 }); };
  const shows = (pane, text) => page.evaluate(([x, t]) => window.__paneText(x).split('\n').some((l) => l.trim() === t), [pane, text]);
  for (const pane of ids) await type(pane, `seq -f '%078g' 1 ${lines}; echo FILL-DONE\n`);
  for (const pane of ids) await page.waitForFunction((x) => window.__paneText(x).split('\n').some((l) => l.trim() === 'FILL-DONE'), pane, { timeout: 120_000 });
  await sleep(2000);
  // Every frame the hub sends from the restart on.
  let counting = false;
  let bytes = 0;
  let frames = 0;
  const watch = (ws) => ws.on('framereceived', (f) => { if (counting) { frames++; bytes += typeof f.payload === 'string' ? f.payload.length : f.payload.byteLength; } });
  page.on('websocket', watch);
  await stopHub();
  counting = true;
  const restarted = Date.now();
  startHub();
  // The first pane answers again: a key typed into it shows (retried, since keys typed while the link is down are not sent).
  let back = 0;
  for (let k = 0; !back && Date.now() - restarted < 120_000; k++) {
    await type(ids[0], `echo BACK${k}\n`);
    for (let w = 0; w < 20 && !back; w++) { await sleep(100); if (await shows(ids[0], `BACK${k}`)) back = Date.now(); }
  }
  if (!back) { failed = true; console.log('FAIL the first pane never answered after the hub restart'); }
  const answeredAt = bytes;
  await sleep(20_000);
  counting = false;
  console.log(`panes ${n}, lines ${lines} each: first pane answers ${back ? back - restarted : '-'} ms after the hub restart; the window received ${(answeredAt / 1e6).toFixed(2)} MB by then and ${(bytes / 1e6).toFixed(2)} MB in ${frames} frames until 20 s later`);
} catch (e) {
  failed = true;
  console.log(`FAIL ${e.message.split('\n').slice(0, 8).join(' | ')}`);
  console.log(`     load notes ${await page.locator('[data-load-note]').count()}; ${(await page.locator('[data-load-note]').first().innerText().catch(() => '')).replace(/\s+/g, ' ')}`);
  await page.screenshot({ path: `${process.env.TMPDIR ?? '/tmp'}/perf-reconnect-fail.png` }).catch(() => {});
} finally {
  await stack.close();
}
process.exit(failed ? 1 : 0);

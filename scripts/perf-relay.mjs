// The terminal path through the hub relay (ADR-0023's constraint: "the relay path through the hub must be working and benchmarked first";
// roadmap M3.8; docs/design/performance.md, "Through the hub relay"). A hub and a node on this machine and headless Chromium:
// 1. keystroke to echo: the wire round trip (the key's frame sent to the first frame back, browser - TLS WebSocket - hub - node - PTY and
//    back) and the time until the screen text grows, p50, p95 and p99;
// 2. output through the relay: one pane, then four, flooding at once, in MB/s at the page, with the hub's and the node's CPU time per MB;
// 3. clients: one pane watched by 1, 2 and 4 pages (each its own WebSocket client), the hub's CPU time per MB it delivered.
//
//   PW_DIR=<dir with node_modules/playwright-core> [AGORA_PERF_BIN=target/release/agora] [PERF_KEYS=500] node scripts/perf-relay.mjs [MB, default 20]
// Linux only for the CPU figures (it reads /proc). Uses only a throw-away project and shells. See browser-harness.mjs for prerequisites.
import { readFileSync, readdirSync } from 'node:fs';
import { startStack } from './browser-harness.mjs';

const megabytes = Number(process.argv[2] ?? 20);
const keys = Number(process.env.PERF_KEYS ?? 500);
const floodWait = Number(process.env.PERF_FLOOD_WAIT ?? 300_000);
const pct = (xs, p) => [...xs].sort((a, b) => a - b)[Math.min(xs.length - 1, Math.floor((p / 100) * xs.length))] ?? NaN;
const ms = (x) => (Number.isFinite(x) ? x.toFixed(2) : '-');
const stats = (xs) => `p50 ${ms(pct(xs, 50))} ms, p95 ${ms(pct(xs, 95))} ms, p99 ${ms(pct(xs, 99))} ms, max ${ms(Math.max(...xs))} ms (${xs.length} samples)`;
const line = '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';

// The pid of the process whose command line holds every one of `parts`, and its CPU time in seconds (user + system, all threads).
const pidOf = (...parts) => {
  for (const d of readdirSync('/proc')) {
    if (!/^\d+$/.test(d)) continue;
    let cmd;
    try { cmd = readFileSync(`/proc/${d}/cmdline`, 'utf8').split('\0'); } catch { continue; }
    if (parts.every((p) => cmd.includes(p))) return Number(d);
  }
  return undefined;
};
const cpu = (pid) => {
  if (!pid) return NaN;
  try {
    const f = readFileSync(`/proc/${pid}/stat`, 'utf8').split(') ')[1].split(' ');
    return (Number(f[11]) + Number(f[12])) / 100; // utime + stime, in clock ticks of 1/100 s (CLK_TCK on Linux)
  } catch { return NaN; }
};
// Bytes the process handed to write calls, sockets included (`wchar` of /proc/<pid>/io): what the hub actually sent its clients and node.
const wrote = (pid) => {
  try { return Number(/wchar:\s+(\d+)/.exec(readFileSync(`/proc/${pid}/io`, 'utf8'))[1]) / 1e6; } catch { return NaN; }
};
const rss = (pid) => {
  try { return Number(/VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${pid}/status`, 'utf8'))[1]) / 1024; } catch { return NaN; }
};

let stack;
try {
  stack = await startStack();
  const { page, start, hubDir, proj } = stack;
  page.setDefaultTimeout(30_000);
  const hub = pidOf('hub', 'run', hubDir);
  const node = pidOf('node', 'run', proj);
  console.log(`hub pid ${hub}, node pid ${node}, binary ${stack.bin}`);
  await start('Shell');
  const agentUrl = page.url();
  await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 10000 });
  await page.focus('.xterm-helper-textarea');
  await page.waitForTimeout(1000);

  // 1. Keystroke to echo. The page's own socket: every frame it sends or gets is timed (the first send names the socket).
  const echo = await page.evaluate(async (n) => {
    const proto = WebSocket.prototype;
    let lastSend = 0; let firstBack = 0; let socket;
    const send = proto.send;
    proto.send = function (data) {
      if (!socket) { socket = this; this.addEventListener('message', () => { if (lastSend && !firstBack) firstBack = performance.now(); }); }
      lastSend = performance.now(); firstBack = 0;
      return send.call(this, data);
    };
    const input = document.querySelector('.xterm-helper-textarea');
    const rows = document.querySelector('.xterm-rows');
    const text = () => rows.innerText.length;
    const out = [];
    for (let i = 0; i < n; i++) {
      const before = text();
      const t0 = performance.now();
      const shown = await new Promise((resolve) => {
        const mo = new MutationObserver(() => { if (text() > before) { mo.disconnect(); resolve(performance.now() - t0); } });
        mo.observe(rows, { subtree: true, childList: true, characterData: true });
        setTimeout(() => { mo.disconnect(); resolve(-1); }, 2000);
        input.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', code: 'KeyA', keyCode: 65, bubbles: true }));
      });
      out.push([shown, lastSend >= t0 && firstBack ? firstBack - lastSend : -1]);
      await new Promise((r) => setTimeout(r, 20));
    }
    proto.send = send;
    return out;
  }, keys);
  console.log(`keystroke -> echo frame back (wire, through the hub relay): ${stats(echo.map((e) => e[1]).filter((x) => x >= 0))}`);
  console.log(`keystroke -> screen text grows:                         ${stats(echo.map((e) => e[0]).filter((x) => x >= 0))}`);
  await page.keyboard.press('Control+u');

  // 2. Output through the relay, one pane then four, with the processes' CPU time over it.
  const flood = async (pages, panes, mb) => {
    const tag = `DONE${Date.now() % 100000}`;
    const [h0, n0, w0] = [cpu(hub), cpu(node), wrote(hub)];
    const t0 = Date.now();
    const areas = Math.min(panes, await pages[0].locator('.xterm-helper-textarea').count());
    for (let i = 0; i < areas; i++) {
      await pages[0].locator('.xterm-helper-textarea').nth(i).focus();
      await pages[0].keyboard.type(`yes ${line} | head -c ${mb * 1_000_000}; echo; echo ${tag}\n`, { delay: 0 });
    }
    // Done when every pane of every page shows the tag on a line of its own (not the typed command).
    await Promise.all(pages.map((p) => p.waitForFunction(([t, n]) => [...document.querySelectorAll('.xterm-rows')]
      .filter((r) => r.innerText.split('\n').some((l) => l.trim() === t)).length >= n, [tag, areas], { timeout: floodWait })
      .catch(async (e) => {
        const tails = await p.evaluate(() => [...document.querySelectorAll('.xterm-rows')].map((r) => r.innerText.slice(-200)));
        console.log('pane tails:', JSON.stringify(tails));
        throw e;
      })));
    const secs = (Date.now() - t0) / 1000;
    const [h, n, w] = [cpu(hub) - h0, cpu(node) - n0, wrote(hub) - w0];
    const total = mb * areas;
    return { secs, total, sent: w, rate: total / secs, hubPerMb: (h / w) * 1000, nodePerMb: (n / total) * 1000, hub: h, node: n };
  };
  const say = (what, r) => console.log(`${what}: ${r.total} MB in ${r.secs.toFixed(1)} s (${r.rate.toFixed(1)} MB/s at the page); hub wrote ${r.sent.toFixed(1)} MB `
    + `in ${r.hub.toFixed(2)} CPU-s (${r.hubPerMb.toFixed(1)} ms per MB it sent), node ${r.node.toFixed(2)} CPU-s (${r.nodePerMb.toFixed(1)} ms per MB of output)`);
  say('1 pane, 1 client', await flood([page], 1, megabytes));
  for (let i = 0; i < 3; i++) await start('Shell');
  // Four panes on screen, from Home and the layout menu's 2 x 2 preset (as perf-panes.mjs does).
  await page.goto(`${stack.origin}/#/`);
  await page.waitForFunction(() => document.querySelectorAll('main [role=tab]').length >= 2);
  const fleetTab = page.locator('main [role=tab]').filter({ hasText: /^\s*Fleet\s*$/ });
  if (await fleetTab.count()) await fleetTab.locator('button').click();
  await page.getByRole('button', { name: 'Layout', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Four (2 × 2)', exact: true }).or(page.getByRole('menuitemradio', { name: 'Four (2 × 2)', exact: true })).first().click();
  await page.waitForFunction(() => document.querySelectorAll('[data-pane] .xterm').length === 4);
  await page.waitForTimeout(1500);
  say('4 panes on screen, 1 client', await flood([page], 4, megabytes / 2));
  console.log(`hub RSS ${rss(hub).toFixed(0)} MB, node RSS ${rss(node).toFixed(0)} MB`);

  // 3. More clients of the same terminal: each page is its own WebSocket client of the hub, all showing the first agent's pane.
  await page.goto(agentUrl);
  await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 15000 });
  const pages = [page];
  for (const n of [2, 4]) {
    while (pages.length < n) {
      const p = await page.context().newPage();
      await p.goto(agentUrl);
      await p.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 15000 });
      pages.push(p);
    }
    await page.waitForTimeout(1500);
    say(`1 pane, ${n} clients`, await flood(pages, 1, megabytes / 2));
  }
  console.log(`hub RSS ${rss(hub).toFixed(0)} MB with ${pages.length} clients`);
} finally {
  await stack?.close();
}

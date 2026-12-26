// Window first load against the 1.5 s (cold) / 500 ms (cached) budgets (ADR-0022, docs/design/performance.md): a real hub and node, a
// signed-in session copied into fresh contexts. Cold = a new context (empty HTTP cache). Then two reloads of the same page (t-10969):
// "first reload" is the one on which Chrome's V8 writes its code cache for the window's scripts, on the main thread (~150 ms at CPU x4
// on blackview and gmktec), which it does once per browser profile and build; "cached" is the reload after it, the steady state every
// later start sees, and the one the 500 ms budget is held to (performance.md "Which load is the cached first load"). The time of the
// first drawn window element, FCP and LCP, at CPU x1 and x4 (a slow laptop's proxy), seven rounds each.
//
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chromium> [AGORA_PERF_BIN=<release agora>] node scripts/perf-first-load.mjs
//   PERF_WIDTH=390 measures a phone's window, PERF_LATENCY=100 adds that many ms to every request (a far or a mobile line).
import { startStack } from './browser-harness.mjs';
const WIDTH = Number(process.env.PERF_WIDTH ?? 1440), LATENCY = Number(process.env.PERF_LATENCY ?? 0);
const pct = (xs, p) => [...xs].sort((a, b) => a - b)[Math.min(xs.length - 1, Math.floor((p / 100) * xs.length))];
let stack;
try {
  stack = await startStack();
  const { page, origin } = stack;
  await page.goto(`${origin}/#/`);
  await page.waitForSelector('main, aside', { timeout: 20000 });
  const state = await page.context().storageState();
  const browser = page.context().browser();
  const one = async (ctx, p, throttle) => {
    const cdp = await ctx.newCDPSession(p);
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: throttle });
    if (LATENCY) { await cdp.send('Network.enable'); await cdp.send('Network.emulateNetworkConditions', { offline: false, latency: LATENCY, downloadThroughput: -1, uploadThroughput: -1 }); }
    await p.addInitScript(() => {
      window.__m = { fcp: 0, lcp: 0 };
      const look = () => { if (document.querySelector('aside.shell-side') || document.querySelector('main [role=tab]') || document.querySelector('.phone__main')) window.__shellAt = performance.now(); else requestAnimationFrame(look); };
      requestAnimationFrame(look);
      new PerformanceObserver((l) => l.getEntries().forEach((e) => { if (e.name === 'first-contentful-paint') window.__m.fcp = e.startTime; })).observe({ type: 'paint', buffered: true });
      new PerformanceObserver((l) => l.getEntries().forEach((e) => { window.__m.lcp = e.startTime; })).observe({ type: 'largest-contentful-paint', buffered: true });
    });
    return cdp;
  };
  // The pause after each load lets the page finish what follows its first paint (the code cache is written after the scripts ran), so
  // the next load starts from a settled page.
  const measure = async (p) => {
    await p.waitForFunction(() => window.__shellAt, null, { timeout: 30000 });
    await p.waitForTimeout(1500);
    return p.evaluate(() => ({ shell: window.__shellAt, fcp: performance.getEntriesByName('first-contentful-paint')[0]?.startTime ?? 0, lcp: window.__m.lcp }));
  };
  const rows = {};
  for (const throttle of [1, 4]) {
    const cold = [], first = [], cached = [];
    for (let i = 0; i < 7; i++) {
      const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: WIDTH, height: 900 }, storageState: state });
      const p = await ctx.newPage();
      await one(ctx, p, throttle);
      await p.goto(`${origin}/#/`, { waitUntil: 'commit' });
      cold.push(await measure(p));
      await p.reload({ waitUntil: 'commit' });
      first.push(await measure(p));
      await p.reload({ waitUntil: 'commit' });
      cached.push(await measure(p));
      await ctx.close();
    }
    rows[throttle] = { cold, 'first reload': first, cached };
  }
  for (const t of [1, 4]) for (const k of ['cold', 'first reload', 'cached']) {
    const r = rows[t][k]; const f = (key) => `${pct(r.map((x) => x[key]), 50).toFixed(0)} (min ${Math.min(...r.map((x) => x[key])).toFixed(0)}, max ${Math.max(...r.map((x) => x[key])).toFixed(0)})`;
    console.log(`CPU x${t} ${k}: window drawn p50 ${f('shell')} ms; FCP ${f('fcp')}; LCP ${f('lcp')} (n=${r.length})`);
  }
} finally { await stack?.close(); }

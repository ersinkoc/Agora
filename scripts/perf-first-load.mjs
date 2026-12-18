// Window first load against the 1.5 s (cold) / 500 ms (cached) budgets (ADR-0022, docs/design/performance.md): a real hub and node, a
// signed-in session copied into fresh contexts. Cold = a new context (empty HTTP cache); cached = a reload of the same page. The time of
// the first drawn window element, FCP and LCP, at CPU x1 and x4 (a slow laptop's proxy), seven rounds each.
//
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chromium> [AGORA_PERF_BIN=<release agora>] node scripts/perf-first-load.mjs
import { startStack } from './browser-harness.mjs';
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
    await p.addInitScript(() => {
      window.__m = { fcp: 0, lcp: 0 };
      const look = () => { if (document.querySelector('aside.shell-side') || document.querySelector('main [role=tab]')) window.__shellAt = performance.now(); else requestAnimationFrame(look); };
      requestAnimationFrame(look);
      new PerformanceObserver((l) => l.getEntries().forEach((e) => { if (e.name === 'first-contentful-paint') window.__m.fcp = e.startTime; })).observe({ type: 'paint', buffered: true });
      new PerformanceObserver((l) => l.getEntries().forEach((e) => { window.__m.lcp = e.startTime; })).observe({ type: 'largest-contentful-paint', buffered: true });
    });
    return cdp;
  };
  const measure = async (p) => {
    await p.waitForFunction(() => window.__shellAt, null, { timeout: 30000 });
    await p.waitForTimeout(400);
    return p.evaluate(() => ({ shell: window.__shellAt, fcp: performance.getEntriesByName('first-contentful-paint')[0]?.startTime ?? 0, lcp: window.__m.lcp }));
  };
  const rows = {};
  for (const throttle of [1, 4]) {
    const cold = [], cached = [];
    for (let i = 0; i < 7; i++) {
      const ctx = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 }, storageState: state });
      const p = await ctx.newPage();
      await one(ctx, p, throttle);
      await p.goto(`${origin}/#/`, { waitUntil: 'commit' });
      cold.push(await measure(p));
      await p.reload({ waitUntil: 'commit' });
      cached.push(await measure(p));
      await ctx.close();
    }
    rows[throttle] = { cold, cached };
  }
  for (const t of [1, 4]) for (const k of ['cold', 'cached']) {
    const r = rows[t][k]; const f = (key) => `${pct(r.map((x) => x[key]), 50).toFixed(0)} (min ${Math.min(...r.map((x) => x[key])).toFixed(0)}, max ${Math.max(...r.map((x) => x[key])).toFixed(0)})`;
    console.log(`CPU x${t} ${k}: window drawn p50 ${f('shell')} ms; FCP ${f('fcp')}; LCP ${f('lcp')} (n=${r.length})`);
  }
} finally { await stack?.close(); }

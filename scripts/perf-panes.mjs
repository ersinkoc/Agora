// Frame times with many panes in a real browser (ADR-0022, docs/design/performance.md, roadmap M1.3): one, four and six terminal
// panes on screen, every one of them flooding output at once, while the page counts the time between animation frames and the
// long main-thread tasks. Then input against output: a key typed into one pane while the other five flood, timed until it shows.
//
//   PW_DIR=<dir with node_modules/playwright-core> [PERF_SCALE=1.25] node scripts/perf-panes.mjs [megabytes per pane, default 4]
// PERF_SCALE is the page's device scale factor (Windows display scaling: 1.25 and 1.5); the default is 1.
// Uses only a throw-away project and shells. See browser-harness.mjs for prerequisites.
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

const megabytes = Number(process.argv[2] ?? 4);
const scale = Number(process.env.PERF_SCALE ?? 1);
const pct = (xs, p) => [...xs].sort((a, b) => a - b)[Math.min(xs.length - 1, Math.floor((p / 100) * xs.length))] ?? NaN;
const ms = (x) => (Number.isFinite(x) ? x.toFixed(1) : '-');
const line = '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef';
// On Windows the shell is MSYS `sh`, whose `head` writes to the pseudoconsole at about 0.6 MB/s (WHITE, with no window showing it):
// that would time `head`, not the window. `cat` of a file of the same lines writes at about 8 MB/s there, so Windows uses it.
const windows = process.platform === 'win32';
const output = (bytes) => (windows ? `cat flood-${bytes}.txt` : `yes ${line} | head -c ${bytes}`);
const flood = (tag, bytes = megabytes * 1_000_000) => `${output(bytes)}; echo; echo ${tag}-DONE\n`;

let stack;
try {
  stack = await startStack({ scale });
  const { page, origin, start, proj } = stack;
  if (windows) for (const bytes of [megabytes * 1_000_000, megabytes * 10_000_000]) writeFileSync(join(proj, `flood-${bytes}.txt`), `${line}\n`.repeat(Math.ceil(bytes / (line.length + 1))).slice(0, bytes));
  page.setDefaultTimeout(20_000);
  for (let i = 0; i < 6; i++) await start('Shell');
  await page.goto(`${origin}/#/`);
  // The window opens the Fleet panel beside the first agents (ADR-0129); close it so the panes hold only the shells.
  await page.waitForFunction(() => document.querySelectorAll('main [role=tab]').length >= 2);
  const fleetTab = page.locator('main [role=tab]').filter({ hasText: /^\s*Fleet\s*$/ });
  if (await fleetTab.count()) await fleetTab.locator('button').click();

  const layout = async (item) => {
    await page.getByRole('button', { name: 'Layout', exact: true }).click();
    await page.getByRole('menuitem', { name: item, exact: true }).or(page.getByRole('menuitemradio', { name: item, exact: true })).first().click();
  };
  // Panes in reading order, each waiting at its prompt.
  const panes = async (n) => {
    await page.waitForFunction((k) => document.querySelectorAll('[data-pane] .xterm').length === k, n);
    const ids = await page.evaluate(() => [...document.querySelectorAll('[data-pane]')].filter((p) => p.querySelector('.xterm'))
      .map((p) => [p.id, p.getBoundingClientRect()]).sort(([, a], [, b]) => a.top - b.top || a.left - b.left).map(([id]) => id));
    for (const id of ids) {
      await page.waitForFunction((x) => /\$\s*$/.test((document.querySelector(`#${x} .xterm-rows`)?.innerText ?? '').trim()), id, { timeout: 30000 }).catch(() => {});
    }
    return ids;
  };
  // Frame intervals and long tasks from now until `stop()`.
  const watch = () => page.evaluate(() => {
    window.__frames = [];
    window.__long = [];
    window.__watching = true;
    let last = performance.now();
    const tick = (t) => { window.__frames.push(t - last); last = t; if (window.__watching) requestAnimationFrame(tick); };
    requestAnimationFrame(tick);
    window.__obs?.disconnect();
    window.__obs = new PerformanceObserver((l) => l.getEntries().forEach((e) => window.__long.push(e.duration)));
    window.__obs.observe({ entryTypes: ['longtask'] });
  });
  const stop = () => page.evaluate(() => { window.__watching = false; return { frames: window.__frames.slice(1), long: window.__long }; });
  const type = async (id, text) => {
    await page.locator(`#${id} .xterm`).click();
    await page.keyboard.type(text, { delay: 0 });
  };
  const done = (ids, tag) => page.waitForFunction(([xs, t]) => xs.every((x) => (document.querySelector(`#${x} .xterm-rows`)?.innerText ?? '')
    .split('\n').some((line) => line.trim() === `${t}-DONE`)), [ids, tag], { timeout: 300000 }).catch(async (e) => {
    for (const x of ids) console.log(`pane ${x} tail:`, JSON.stringify((await page.evaluate((y) => document.querySelector(`#${y} .xterm-rows`)?.innerText ?? '(none)', x)).slice(-300)));
    await page.screenshot({ path: `${process.env.PERF_SHOT ?? '/tmp'}/perf-panes-timeout.png` });
    throw e;
  });
  const clear = async (ids) => { for (const id of ids) await type(id, 'clear\n'); await page.waitForTimeout(300); };

  console.log(`headless Chromium (software frames), viewport 1440x900 at scale ${scale}, ${megabytes} MB of output per pane`);
  // Idle baseline with six panes: what the frame clock gives with nothing to draw.
  await layout('Six (3 × 2)');
  await panes(6);
  await watch();
  await page.waitForTimeout(3000);
  const idle = await stop();
  console.log(`idle, 6 panes: frame p50 ${ms(pct(idle.frames, 50))} ms, p95 ${ms(pct(idle.frames, 95))} ms, max ${ms(Math.max(...idle.frames))} ms (${idle.frames.length} frames)`);

  for (const [n, item] of [[1, 'One pane with tabs'], [4, 'Four (2 × 2)'], [6, 'Six (3 × 2)']]) {
    await layout(item);
    const ids = await panes(n);
    await clear(ids);
    const tag = `F${n}`;
    await watch();
    const t0 = Date.now();
    for (const id of ids) await type(id, flood(tag));
    await done(ids, tag);
    const secs = (Date.now() - t0) / 1000;
    const { frames, long } = await stop();
    const over = (limit) => frames.filter((f) => f > limit).length;
    console.log(`${n} pane(s) flooding (${n * megabytes} MB, ${(n * megabytes / secs).toFixed(1)} MB/s together, ${secs.toFixed(1)} s): ` +
      `frame p50 ${ms(pct(frames, 50))} ms, p95 ${ms(pct(frames, 95))} ms, p99 ${ms(pct(frames, 99))} ms, max ${ms(Math.max(...frames))} ms; ` +
      `frames > 33 ms: ${over(33)}/${frames.length}, > 50 ms: ${over(50)}; long tasks ${long.length}, longest ${long.length ? Math.max(...long).toFixed(0) : 0} ms`);
  }

  // Input against output: a key typed into one pane, timed from the key until its echo is on screen, first with the other five
  // panes quiet, then while they flood (enough output that they are still flooding when the last key is typed).
  const ids = await panes(6);
  await clear(ids);
  const [mine, ...others] = ids;
  const echoes = (n) => page.evaluate(async ([id, count]) => {
    const input = document.querySelector(`#${id} .xterm-helper-textarea`);
    const rows = document.querySelector(`#${id} .xterm-rows`);
    const text = () => rows.innerText;
    const key = (init) => input.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, ...init }));
    const out = [];
    for (let i = 0; i < count; i++) {
      // A short line, so the echo never wraps: Ctrl-U empties it every 20 keys (not timed).
      if (i % 20 === 0) { key({ key: 'u', code: 'KeyU', keyCode: 85, ctrlKey: true }); await new Promise((r) => setTimeout(r, 200)); }
      const before = text();
      const t0 = performance.now();
      const shown = new Promise((resolve) => {
        const mo = new MutationObserver(() => { if (text() !== before) { mo.disconnect(); requestAnimationFrame(() => resolve(performance.now() - t0)); } });
        mo.observe(rows, { subtree: true, childList: true, characterData: true });
        setTimeout(() => { mo.disconnect(); resolve(-1); }, 2000);
      });
      key({ key: 'a', code: 'KeyA', keyCode: 65 });
      out.push(await shown);
      (window.__at ??= []).push([performance.now(), out.at(-1)]);
      await new Promise((r) => setTimeout(r, 30));
    }
    return out;
  }, [mine, n]);
  const report = (what, echo) => {
    const good = echo.filter((x) => x >= 0);
    console.log(`key -> echo frame in one pane, ${what} (${good.length}/${echo.length} shown within 2 s): p50 ${ms(pct(good, 50))} ms, p95 ${ms(pct(good, 95))} ms, max ${ms(Math.max(...good))} ms   [budget p95 <= 16 ms + headless frame pacing]`);
  };
  await page.locator(`#${mine} .xterm`).click();
  await page.waitForTimeout(500);
  report('the other five quiet', await echoes(60));
  const big = (tag) => flood(tag, megabytes * 10_000_000);
  await page.evaluate((xs) => {
    window.__at = [];
    window.__doneAt = {};
    const t0 = performance.now();
    window.__t0 = t0;
    const poll = () => {
      for (const x of xs) if (!window.__doneAt[x] && (document.querySelector(`#${x} .xterm-rows`)?.innerText ?? '').split('\n').some((l) => l.trim() === 'BG-DONE')) window.__doneAt[x] = performance.now() - t0;
      if (Object.keys(window.__doneAt).length < xs.length) requestAnimationFrame(poll);
    };
    requestAnimationFrame(poll);
  }, others);
  for (const id of others) await type(id, big('BG'));
  await page.locator(`#${mine} .xterm`).click();
  await page.waitForTimeout(300);
  const busy = await echoes(60);
  const still = await page.evaluate((xs) => xs.filter((x) => !(document.querySelector(`#${x} .xterm-rows`)?.innerText ?? '').split('\n').some((l) => l.trim() === 'BG-DONE')).length, others);
  report(`while five flood (${still} of 5 still flooding at the end)`, busy);
  if (process.env.PERF_TRACE) console.log(JSON.stringify(await page.evaluate(() => ({ samples: window.__at.map(([t, v]) => [Math.round(t - window.__t0), Math.round(v)]), done: window.__doneAt }))));
  await done(others, 'BG');
  const heap = await page.evaluate(() => (performance.memory ? performance.memory.usedJSHeapSize / 1e6 : -1));
  console.log(`page JS heap with 6 panes after ${megabytes * (1 + 4 + 6 + 50)} MB drawn: ${heap.toFixed(0)} MB`);
} finally {
  await stack?.close();
}

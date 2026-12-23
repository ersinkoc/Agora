// Frame times with many panes in a real browser (ADR-0022, docs/design/performance.md, roadmap M1.3): one, four and six terminal
// panes on screen, every one of them flooding output at once, while the page counts the time between animation frames and the
// long main-thread tasks. Then input against output: a key typed into one pane while the other five flood, timed until it shows.
//
//   PW_DIR=<dir with node_modules/playwright-core> [PERF_SCALE=1.25] [PERF_ECHO_PANES=4|6] node scripts/perf-panes.mjs [megabytes per pane, default 4]
// PERF_ECHO_PANES is how many panes the echo steps (one key against the others' output) have on screen: 6 (the default, a 3 × 2 layout) or 4.
// PERF_SCALE is the page's device scale factor (Windows display scaling: 1.25 and 1.5); the default is 1. PERF_HEADED=1 draws in a
// Chromium window with the GPU (browser-harness.mjs) instead of headless software frames.
// PERF_PANES=<n> runs the idle baseline and the quiet echo step in a grid of n shells (12, 20, ...); with PERF_FANOUT=1 it also times one
// flooding pane against the others printing a line a second.
// PERF_WRITERS=<n> times one echo pane with n other panes writing until the last key (1 to 16). Add PERF_REDRAW=1
// for staggered ~1 KB coloured redraws at up to 10 Hz or PERF_RATE=1 to cap each writer at 1 MB/s.
// These modes need Node on the test shells' PATH and local headless Chromium.
// PERF_SPLIT=<file> times each key of the echo steps on the wire too: when its frame left the page, when the first frame of that pane's
// stream came back, and when the row changed (wall-clock milliseconds, so they line up with an `strace -tt` of the hub or the node), and
// writes them to <file> as JSON.
// PERF_GPU=1 turns on the graphics-card renderer (Settings → Terminal) and reads the panes from xterm's own buffer, through the
// terminals the window hands to a page that defines `window.__agoraTerminals` (renderer.ts); an echo is then timed to the frame after
// xterm drew it. PERF_HOOK=1 reads the buffer that way with the page's drawing, to compare the two ways of reading. Headless Chromium on
// Linux draws WebGL in software (SwiftShader, named in the first line): real graphics-card figures need PERF_HEADED=1 on a screen.
// PERF_CHROME_TRACE=<prefix> writes a Chromium performance trace of the four-pane flood and of the keys typed while the others flood.
// A step "while N flood" whose floods ended before its last key is refused (the exit status is 1): it would time a quiet window.
// Uses only a throw-away project and shells. See browser-harness.mjs for prerequisites.
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { openLayout } from './e2e-frame.mjs';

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

const writers = Number(process.env.PERF_WRITERS ?? 0);
if (!Number.isInteger(writers) || writers < 0 || writers > 16) throw new Error('PERF_WRITERS must be 0 to 16');
const redraw = writers > 0 && process.env.PERF_REDRAW === '1';

const mode = redraw ? 'redraw' : writers && process.env.PERF_RATE === '1' ? 'rate' : 'flood';

// Sample only the processes belonging to this stack. Report percent of one logical CPU.
// On Windows the service interval includes the second PowerShell launch. Time it separately.
function serviceTimes(pids) {
  if (!pids.every((pid) => Number.isSafeInteger(pid) && pid > 0)) throw new Error('Expected local test processes');
  if (windows) {
    const script = `$ids=@(${pids.join(',')});$cpu=foreach($n in $ids){(Get-Process -Id $n -ErrorAction Stop).TotalProcessorTime.TotalSeconds};ConvertTo-Json -Compress @([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds(),$cpu)`;
    const [at, seconds] = JSON.parse(execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], { windowsHide: true, encoding: 'utf8' }));
    if (seconds.length !== pids.length || !seconds.every(Number.isFinite)) throw new Error('Missing CPU sample');
    return { at, seconds };
  }
  if (process.platform !== 'linux') return null;
  const seconds = pids.map((pid) => {
    const fields = readFileSync(`/proc/${pid}/stat`, 'utf8').split(') ')[1].split(' ');
    return (Number(fields[11]) + Number(fields[12])) / 100;
  });
  return { at: Date.now(), seconds };
}

async function browserTimes(cdp) {
  const { processInfo } = await cdp.send('SystemInfo.getProcessInfo');
  return { at: Date.now(), cpu: new Map(processInfo.map(({ id, cpuTime }) => [id, cpuTime])) };
}

function reportCpu(before, after, first, last) {
  const elapsed = last.at - first.at;
  let browser = 0;
  for (const [id, seconds] of last.cpu) if (first.cpu.has(id)) browser += seconds - first.cpu.get(id);
  const parts = [`Chromium ${ms(browser * 100000 / elapsed)}% over ${elapsed} ms`];
  if (before && after) {
    const span = after.at - before.at;
    if (span <= 0 || after.seconds.some((s, i) => s < before.seconds[i])) throw new Error('Invalid CPU interval');
    const [hub, node, ...background] = after.seconds.map((seconds, i) => (seconds - before.seconds[i]) * 100000 / span);
    parts.push(`hub ${ms(hub)}%, node ${ms(node)}%, writers ${ms(background.reduce((a, b) => a + b, 0))}% over ${span} ms`);
  }
  console.log(`CPU during keys (% of one core): ${parts.join(', ')}`);
}

let stack;
try {
  stack = await startStack({ scale });
  const { page, origin, start, proj } = stack;
  if (windows && !writers) for (const bytes of [megabytes * 1_000_000, megabytes * 10_000_000]) writeFileSync(join(proj, `flood-${bytes}.txt`), `${line}\n`.repeat(Math.ceil(bytes / (line.length + 1))).slice(0, bytes));
  page.setDefaultTimeout(20_000);
  // PERF_PANES=<n>: a grid of n shells (12, 20, ...) instead of the 1/4/6 presets; see `grid` below.
  const gridMode = writers ? writers + 1 : Number(process.env.PERF_PANES ?? 0);
  for (let i = 0; i < Math.max(6, gridMode); i++) await start('Shell');
  if (process.env.PERF_SPLIT) {
    // Every frame the page sends or gets: wall-clock time (the event's own time for one that arrives), direction, stream, payload size
    // and whether the payload holds an `a` (the typed key). One frame per WebSocket message (net/frame.ts).
    await page.addInitScript(() => {
      const log = (window.__wire = []);
      const head = (data) => {
        const b = new Uint8Array(data);
        let stream = 0; let i = 0; let mul = 1;
        for (; i < 5; i++) { stream += (b[i] & 0x7f) * mul; mul *= 128; if (!(b[i] & 0x80)) break; }
        i += 1;
        const flags = b[i + 1]; i += 2;
        if (flags & 1) { while (b[i] & 0x80) i++; i++; }
        let len = 0; mul = 1;
        for (let j = 0; j < 5; j++, i++) { len += (b[i] & 0x7f) * mul; mul *= 128; if (!(b[i] & 0x80)) { i++; break; } }
        const payload = b.subarray(i);
        return [stream, len, payload.includes(0x61) ? 1 : 0, len === 1 ? payload[0] : -1];
      };
      const watched = new WeakSet();
      const send = WebSocket.prototype.send;
      WebSocket.prototype.send = function (data) {
        if (!watched.has(this)) {
          watched.add(this);
          this.addEventListener('message', (e) => { if (e.data instanceof ArrayBuffer) log.push([performance.timeOrigin + e.timeStamp, 1, ...head(e.data)]); });
        }
        const bytes = data instanceof ArrayBuffer ? data : data.buffer ? data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength) : null;
        if (bytes) log.push([performance.timeOrigin + performance.now(), 0, ...head(bytes)]);
        return send.call(this, data);
      };
    });
    await page.reload();
  }
  // The moment each small frame from the hub reaches the page (the echo of a key), so a key's echo can be split into "until its bytes
  // arrived" and "from arrival until drawn" (the arrival frame: was the echo drawn in the first frame after its bytes came?).
  await page.addInitScript(() => {
    const seen = new WeakSet();
    window.__arrivals = [];
    // Whether the code now running is an animation-frame callback: a change made there is painted in that same frame.
    window.__inRaf = false;
    const raf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = (cb) => raf((t) => { window.__inRaf = true; try { cb(t); } finally { queueMicrotask(() => { window.__inRaf = false; }); } });  // after the observers the callback's changes queued
    const send = WebSocket.prototype.send;
    WebSocket.prototype.send = function (data) {
      if (!seen.has(this)) {
        seen.add(this);
        this.addEventListener('message', (e) => { if (e.data instanceof ArrayBuffer && e.data.byteLength < 200 && window.__arrivals.length < 5000) window.__arrivals.push(e.timeStamp); });
      }
      return send.call(this, data);
    };
  });
  const gpu = process.env.PERF_GPU === '1';
  const hook = gpu || process.env.PERF_HOOK === '1';
  await page.addInitScript(([useHook, useGpu]) => {
    if (useGpu) {
      try { const key = 'agora.terminal.prefs'; localStorage.setItem(key, JSON.stringify({ ...JSON.parse(localStorage.getItem(key) ?? '{}'), gpu: true })); } catch { /* the page's default */ }
    }
    if (useHook) window.__agoraTerminals = new Map();
    window.__paneTerm = (id) => { const el = document.querySelector(`#${id} .xterm`); return el ? window.__agoraTerminals?.get(el) : undefined; };
    // What a pane shows, a line per row: from xterm's buffer when the window handed over its terminal, else from the drawn rows.
    window.__paneText = (id) => {
      const t = useHook ? window.__paneTerm(id) : undefined;
      if (t) {
        const b = t.buffer.active;
        const out = [];
        for (let y = b.viewportY; y < b.viewportY + t.rows; y++) out.push(b.getLine(y)?.translateToString(true) ?? '');
        return out.join('\n');
      }
      return [...(document.querySelector(`#${id} .xterm-rows`)?.children ?? [])].map((r) => r.textContent).join('\n');
    };
  }, [hook, gpu]);
  // The page is already open (the harness signed it in): reload it so the script above runs before the window does.
  await page.reload();
  await page.goto(`${origin}/#/`);
  // The window opens the Fleet panel beside the first agents (ADR-0129); close it so the panes hold only the shells.
  await page.waitForFunction(() => document.querySelectorAll('main [role=tab]').length >= 2);
  const fleetTab = page.locator('main [role=tab]').filter({ hasText: /^\s*Fleet\s*$/ });
  if (await fleetTab.count()) await fleetTab.locator('button').click();

  const layout = async (item) => {
    await openLayout(page);
    await page.getByRole('menuitem', { name: item, exact: true }).or(page.getByRole('menuitemradio', { name: item, exact: true })).first().click();
  };
  // PERF_PANES=<n>: n terminal panes in a grid (rows of at most 4 columns), written as the window's own layout (the shells' agents are
  // read from the layout the starts left) and loaded by a reload, as an imported layout would be.
  const grid = async (n) => {
    const agents = await page.evaluate(() => {
      const found = new Set();
      const walk = (x) => { if (x && typeof x === 'object') { if (x.type === 'pane' && x.bind?.agent) found.add(x.bind.agent); Object.values(x).forEach(walk); } };
      for (const key of ['agora.workspace.v1']) { try { walk(JSON.parse(localStorage.getItem(key) ?? 'null')); } catch { /* none */ } }
      return [...found];
    });
    if (agents.length < n) throw new Error(`PERF_PANES=${n} needs ${n} shells in the layout, the window has ${agents.length}`);
    const cols = Math.min(4, n);
    const rows = Math.ceil(n / cols);
    let id = 0;
    const cell = (agent) => ({ type: 'pane', id: `g${id++}`, panel: 'terminal', bind: { agent } });
    const row = (list) => (list.length === 1 ? cell(list[0]) : { type: 'split', direction: 'row', ratios: list.map(() => 1 / list.length), children: list.map(cell) });
    const lines = Array.from({ length: rows }, (_, r) => agents.slice(r * cols, Math.min(n, (r + 1) * cols)));
    const root = lines.length === 1 ? row(lines[0]) : { type: 'split', direction: 'column', ratios: lines.map(() => 1 / lines.length), children: lines.map(row) };
    await page.evaluate((w) => localStorage.setItem('agora.workspace.v1', JSON.stringify(w)), { version: 1, layout: { version: 1, root }, focus: 'g0', touched: true });
    await page.reload();
  };
  // Panes in reading order, each waiting at its prompt.
  const panes = async (n) => {
    await page.waitForFunction((k) => document.querySelectorAll('[data-pane] .xterm').length === k, n);
    const ids = await page.evaluate(() => [...document.querySelectorAll('[data-pane]')].filter((p) => p.querySelector('.xterm'))
      .map((p) => [p.id, p.getBoundingClientRect()]).sort(([, a], [, b]) => a.top - b.top || a.left - b.left).map(([id]) => id));
    for (const id of ids) {
      await page.waitForFunction((x) => /\$\s*$/.test(window.__paneText(x).trim()), id, { timeout: 30000 }).catch(() => {});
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
  // Rows are read with `textContent` (`__paneText`), never `innerText`: `innerText` makes the page compute style and layout, and
  // polled every frame of a flood (as `waitForFunction` does) it added that work to the very frames being measured (t-10970).
  const done = (ids, tag) => page.waitForFunction(([xs, t]) => xs.every((x) => window.__paneText(x)
    .split('\n').some((line) => line.trim() === `${t}-DONE`)), [ids, tag], { timeout: 300000 }).catch(async (e) => {
    for (const x of ids) console.log(`pane ${x} tail:`, JSON.stringify((await page.evaluate((y) => window.__paneText(y), x)).slice(-300)));
    await page.screenshot({ path: `${process.env.PERF_SHOT ?? '/tmp'}/perf-panes-timeout.png` });
    throw e;
  });
  // PERF_CHROME_TRACE=<prefix>: a Chromium performance trace (timeline and the JS sampler) of the four-pane flood and of the keys
  // typed while the others flood, written to <prefix>-flood4.json and <prefix>-echo.json.
  const traceStart = async (step) => {
    if (process.env.PERF_CHROME_TRACE) await page.context().browser().startTracing(page, { path: `${process.env.PERF_CHROME_TRACE}-${step}.json`, categories: ['devtools.timeline', 'disabled-by-default-devtools.timeline', 'v8.execute', 'disabled-by-default-v8.cpu_profiler', 'toplevel'] });
  };
  const traceStop = async () => { if (process.env.PERF_CHROME_TRACE) await page.context().browser().stopTracing(); };
  const clear = async (ids) => { for (const id of ids) await type(id, 'clear\n'); await page.waitForTimeout(300); };

  // Idle baseline with six panes: what the frame clock gives with nothing to draw.
  await layout('Six (3 × 2)');
  await panes(6);
  // Which drawing the panes really use: the graphics-card renderer goes back to the page's drawing where it cannot start.
  const drawing = await page.evaluate(() => {
    const panes = [...document.querySelectorAll('[data-pane] .xterm')];
    const onCard = panes.filter((x) => x.querySelector('.xterm-screen canvas:not(.xterm-link-layer)')).length;
    const gl = document.createElement('canvas').getContext('webgl2');
    const info = gl?.getExtension('WEBGL_debug_renderer_info');
    return { panes: panes.length, onCard, webgl: gl ? String(gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER)) : 'none' };
  });
  const drawnBy = drawing.onCard ? `terminals drawn by the graphics card in ${drawing.onCard} of ${drawing.panes} panes (WebGL: ${drawing.webgl})` : 'terminals drawn by the page (DOM)';
  console.log(`${process.env.PERF_HEADED === '1' ? 'Chromium in a window (GPU frames)' : 'headless Chromium (software frames)'}, ${drawnBy}, read ${hook ? "from xterm's buffer" : 'from the drawn rows'}, viewport 1440x900 at scale ${scale}, ${writers ? `${writers} background writer(s), ${mode}` : `${megabytes} MB of output per pane`}`);
  if (gpu && drawing.onCard < drawing.panes) console.log(`NOTE: PERF_GPU=1 but ${drawing.panes - drawing.onCard} of ${drawing.panes} panes draw with the page`);
  await watch();
  await page.waitForTimeout(3000);
  const idle = await stop();
  console.log(`idle, 6 panes: frame p50 ${ms(pct(idle.frames, 50))} ms, p95 ${ms(pct(idle.frames, 95))} ms, max ${ms(Math.max(...idle.frames))} ms (${idle.frames.length} frames)`);

  for (const [n, item] of gridMode ? [] : [[1, 'One pane with tabs'], [4, 'Four (2 × 2)'], [6, 'Six (3 × 2)']]) {
    await layout(item);
    const ids = await panes(n);
    await clear(ids);
    const tag = `F${n}`;
    await watch();
    if (n === 4) await traceStart('flood4');
    const t0 = Date.now();
    for (const id of ids) await type(id, flood(tag));
    await done(ids, tag);
    const secs = (Date.now() - t0) / 1000;
    const { frames, long } = await stop();
    if (n === 4) await traceStop();
    const over = (limit) => frames.filter((f) => f > limit).length;
    console.log(`${n} pane(s) flooding (${n * megabytes} MB, ${(n * megabytes / secs).toFixed(1)} MB/s together, ${secs.toFixed(1)} s): ` +
      `frame p50 ${ms(pct(frames, 50))} ms, p95 ${ms(pct(frames, 95))} ms, p99 ${ms(pct(frames, 99))} ms, max ${ms(Math.max(...frames))} ms; ` +
      `frames > 33 ms: ${over(33)}/${frames.length}, > 50 ms: ${over(50)}; long tasks ${long.length}, longest ${long.length ? Math.max(...long).toFixed(0) : 0} ms`);
  }

  // Input against output: a key typed into one pane, timed from the key until its echo is on screen, first with the other five
  // panes quiet, then while they flood (enough output that they are still flooding when the last key is typed).
  const echoPanes = gridMode || Number(process.env.PERF_ECHO_PANES ?? 6);
  if (gridMode) await grid(gridMode);
  else if (echoPanes === 4) await layout('Four (2 × 2)');
  const ids = await panes(echoPanes);
  await clear(ids);
  const [mine, ...others] = ids;
  const quiet = others.length === 5 ? 'five' : others.length === 3 ? 'three' : String(others.length);
  const echoes = (n) => page.evaluate(async ([id, count, limit]) => {
    const input = document.querySelector(`#${id} .xterm-helper-textarea`);
    const rows = document.querySelector(`#${id} .xterm-rows`);
    const term = window.__paneTerm(id);
    const text = () => window.__paneText(id);
    const key = (init) => input.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, ...init }));
    const out = [];
    for (let i = 0; i < count; i++) {
      // A short line, so the echo never wraps: Ctrl-U empties it every 20 keys (not timed).
      if (i % 20 === 0) { key({ key: 'u', code: 'KeyU', keyCode: 85, ctrlKey: true }); await new Promise((r) => setTimeout(r, 200)); }
      const before = text();
      const t0 = performance.now();
      const keyAt = performance.timeOrigin + t0;
      const shown = new Promise((resolve) => {
        // `painted`: the frame whose paint carries the change: the current one when the change was made inside an animation-frame
        // callback (xterm draws in one), else the next one. The reported figure waits for the frame after that, as before.
        const settle = () => {
          const inFrame = window.__inRaf;
          const at = performance.now() - t0;
          if (inFrame) window.__painted = at;
          requestAnimationFrame(() => { const now = performance.now() - t0; if (!inFrame) window.__painted = now; resolve(now); });
        };
        // Reading xterm's buffer: the echo is in once a draw (xterm's onRender) follows the change; else the drawn rows changing.
        if (term) {
          const drawn = term.onRender(() => { if (text() !== before) { drawn.dispose(); settle(); } });
          setTimeout(() => { drawn.dispose(); resolve(-1); }, limit);
          return;
        }
        const mo = new MutationObserver(() => { if (text() !== before) { mo.disconnect(); settle(); } });
        mo.observe(rows, { subtree: true, childList: true, characterData: true });
        setTimeout(() => { mo.disconnect(); resolve(-1); }, limit);
      });
      key({ key: 'a', code: 'KeyA', keyCode: 65 });
      out.push(await shown);
      (window.__at ??= []).push([performance.now(), out.at(-1)]);
      (window.__keys ??= []).push([keyAt, out.at(-1), window.__painted]);
      { const arrived = (window.__arrivals ?? []).find((a) => a >= t0); (window.__arr ??= []).push(arrived === undefined || out.at(-1) < 0 ? null : [arrived - t0, t0 + out.at(-1) - arrived, t0 + (window.__painted ?? out.at(-1)) - arrived]); }
      await new Promise((r) => setTimeout(r, 30));
    }
    return out;
  }, [mine, n, writers === 16 && mode === 'flood' ? 10000 : 2000]);
  const report = (what, echo) => {
    const good = echo.filter((x) => x >= 0);
    if (writers && good.length !== echo.length) throw new Error('A key missed the observation deadline');
    // The timeout can itself run late when the renderer is busy.
    const timely = good.filter((x) => x <= 2000).length;
    console.log(`key -> echo frame in one pane, ${what} (${timely}/${echo.length} shown within 2 s): p50 ${ms(pct(good, 50))} ms, p95 ${ms(pct(good, 95))} ms, max ${ms(Math.max(...good))} ms   [budget p95 <= 16 ms${process.env.PERF_HEADED === '1' ? '' : ' + headless frame pacing'}]`);
  };
  await page.locator(`#${mine} .xterm`).click();
  await page.waitForTimeout(500);
  // PERF_SPLIT: each key's way, from the page's own log: key -> its frame out, frame out -> the pane's first frame back, back -> drawn.
  let echoStream;
  const split = async (what) => {
    if (!process.env.PERF_SPLIT) return;
    const { wire, keys } = await page.evaluate(() => { const r = { wire: window.__wire ?? [], keys: window.__keys ?? [] }; window.__keys = []; return r; });
    // A re-subscription can replace the stream during the first echo. Choose by the whole quiet sample.
    if (writers && what === 'quiet') {
      const byStream = new Map();
      for (const [at, duration] of keys) {
        const ids = new Set(wire.filter(([t, dir, stream, len, hasKey]) =>
          dir === 1 && stream > 2 && len < 64 && hasKey && t >= at && t <= at + duration).map((w) => w[2]));
        for (const id of ids) byStream.set(id, (byStream.get(id) ?? 0) + 1);
      }
      const top = [...byStream.entries()].sort((a, b) => b[1] - a[1])[0];
      if (!top || top[1] <= keys.length / 2) throw new Error('No consistent echo stream in the quiet sample');
      echoStream = top[0];
    }
    const rows = [];
    for (const [keyAt, drawnAfter, paintedAfter] of keys) {
      // The key leaves as a `terminalInput` command (stream 1); its echo comes back on the pane's relayed stream as a frame of a few
      // bytes holding the `a` (the floods' frames are kilobytes); the command's answer comes back on stream 1.
      const out = wire.find((w) => w[1] === 0 && w[0] >= keyAt - 1 && w[2] === 1);
      const back = out && wire.find((w) => w[1] === 1 && w[2] > 2 && w[0] >= out[0] && w[3] < 64 && w[4] === 1 && (!echoStream || (w[2] === echoStream && w[0] <= keyAt + drawnAfter)));
      const answer = out && wire.find((w) => w[1] === 1 && w[2] === 1 && w[0] >= out[0]);
      rows.push({ keyAt, painted: drawnAfter >= 0 ? keyAt + paintedAfter : undefined, out: out?.[0], back: back?.[0], backBytes: back?.[3], answer: answer?.[0], drawn: drawnAfter >= 0 ? keyAt + drawnAfter : undefined });
    }
    const leg = (f) => rows.map(f).filter((x) => Number.isFinite(x));
    const show = (name, xs) => `${name} p50 ${ms(pct(xs, 50))} p95 ${ms(pct(xs, 95))} max ${ms(Math.max(...xs))} (${xs.length}/${rows.length})`;
    console.log(`split, ${what} (${rows.length} keys, ms): ${show('key->out', leg((r) => r.out - r.keyAt))}; ${show('out->back', leg((r) => r.back - r.out))}; ${show('back->drawn', leg((r) => r.drawn - r.back))}; ${show('out->answer', leg((r) => r.answer - r.out))}`);
    const file = process.env.PERF_SPLIT;
    const all = (() => { try { return JSON.parse(readFileSync(file, 'utf8')); } catch { return {}; } })();
    all[what] = rows;
    writeFileSync(file, JSON.stringify(all));
  };
  report(`the other ${quiet} quiet`, await echoes(60));
  {
    // The arrival frame: from the echo's bytes reaching the page to the frame that drew it. One display frame is the floor.
    const arr = (await page.evaluate(() => { const r = window.__arr ?? []; window.__arr = []; return r; })).filter(Boolean);
    const frame = await page.evaluate(() => new Promise((res) => { let n = 0; const t = []; const f = (x) => { t.push(x); if (++n < 31) requestAnimationFrame(f); else res((t[30] - t[0]) / 30); }; requestAnimationFrame(f); }));
    const toArrive = arr.map((x) => x[0]);
    const toDraw = arr.map((x) => x[1]);
    const toPaint = arr.map((x) => x[2]);
    const keyToPaint = arr.map((x) => x[0] + x[2]);
    console.log(`key -> echo split, the other ${quiet} quiet (${arr.length} keys with an arrival seen; frame ${ms(frame)} ms): key -> bytes arrived p50 ${ms(pct(toArrive, 50))} p95 ${ms(pct(toArrive, 95))} max ${ms(Math.max(...toArrive))} ms; bytes arrived -> drawn p50 ${ms(pct(toDraw, 50))} p95 ${ms(pct(toDraw, 95))} max ${ms(Math.max(...toDraw))} ms; drawn within one frame (+2 ms) of arrival: ${toDraw.filter((x) => x <= frame + 2).length}/${toDraw.length}; bytes arrived -> the frame that paints the change p50 ${ms(pct(toPaint, 50))} p95 ${ms(pct(toPaint, 95))} max ${ms(Math.max(...toPaint))} ms, within one frame (+2 ms): ${toPaint.filter((x) => x <= frame + 2).length}/${toPaint.length}; KEY -> the frame that paints the echo p50 ${ms(pct(keyToPaint, 50))} p95 ${ms(pct(keyToPaint, 95))} max ${ms(Math.max(...keyToPaint))} ms`);
  }
  await split('quiet');
  if (gridMode && !writers) {
    // PERF_FANOUT=1: every other pane prints a line a second and the pane the keys went to floods at the full rate; the page's frame clock
    // for 10 s (the audit's "one noisy terminal and 20 active", t-9977). The echo steps against a flood are the 6-pane run's.
    if (process.env.PERF_FANOUT === '1') {
      await clear(ids);
      for (const id of others) await type(id, 'while true; do echo tick; sleep 1; done\n');
      await page.waitForTimeout(1500);
      await watch();
      const t0 = Date.now();
      // 100 MB from the one pane (the audit's producer offered 10 MB/s): the window is the time the pane takes to print it, so the
      // rate it achieved is printed with the frames.
      await type(mine, flood('FO', 100_000_000));
      await done([mine], 'FO');
      const { frames, long } = await stop();
      const secs = (Date.now() - t0) / 1000;
      const fps = frames.length / secs;
      console.log(`one noisy pane (100 MB, ${(100 / secs).toFixed(1)} MB/s) and ${others.length} ticking, ${secs.toFixed(1)} s: ${fps.toFixed(1)} frames/s, frame p50 ${ms(pct(frames, 50))} ms, p95 ${ms(pct(frames, 95))} ms, max ${ms(Math.max(...frames))} ms; frames > 25 ms: ${frames.filter((f) => f > 25).length}/${frames.length}; long tasks ${long.length}, longest ${long.length ? Math.max(...long).toFixed(0) : 0} ms`);
      for (const id of ids) { await page.locator(`#${id} .xterm`).click(); await page.keyboard.press('Control+C'); }
    }
    await stack.close();
    process.exit(process.exitCode ?? 0);
  }
  if (writers) {
    // All writers start together, except the staggered redraws. No new process per redraw.
    writeFileSync(join(proj, 'writer.cjs'), String.raw`
const fs = require('node:fs');
const [mode, index, offset] = process.argv.slice(2);
const burst = '0123456789012345678901234567890123456789012345678901234567890123\n'.repeat(1024);
const chunk = mode === 'rate' ? burst.slice(0, 20000) : burst;
let end = Date.now() + 120000;
let i = 0;
function write() {
  if (Date.now() > end) process.exit(1);
  if (fs.existsSync('stop')) {
    // A multiline shell prompt can scroll the marker out of a short pane before the page reads it.
    process.stdout.write('\r\nBG-DONE');
    const until = Date.now() + 300000;
    const hold = setInterval(() => {
      if (fs.existsSync('finish') || Date.now() > until) clearInterval(hold);
    }, 100);
    return;
  }
  const text = mode === 'redraw'
    ? '\x1b[H' + ('\x1b[36mworking...\x1b[0m ' + '1234567890'.repeat(7) + '\x1b[K\r\n').repeat(10) + 'step ' + (++i)
    : chunk;
  const next = () => mode === 'flood' ? setImmediate(write) : setTimeout(write, mode === 'rate' ? 20 : 100);
  if (process.stdout.write(text)) next();
  else process.stdout.once('drain', next);
}
fs.writeFileSync('pid-' + index, String(process.pid));
console.log('READY');
function wait() {
  if (Date.now() > end) process.exit(1);
  if (!fs.existsSync('go')) return setTimeout(wait, 50);
  const start = Number(fs.readFileSync('go', 'utf8'));
  if (!start) return setTimeout(wait, 50);
  end = start + 300000;
  setTimeout(write, Math.max(0, start + Number(offset) - Date.now()));
}
wait();
`);
  }
  const big = (tag) => flood(tag, megabytes * 10_000_000);
  await page.evaluate((xs) => {
    window.__at = [];
    window.__doneAt = {};
    const t0 = performance.now();
    window.__t0 = t0;
    const poll = () => {
      for (const x of xs) if (!window.__doneAt[x] && window.__paneText(x).split('\n').some((l) => l.trim() === 'BG-DONE')) window.__doneAt[x] = performance.now() - t0;
      if (Object.keys(window.__doneAt).length < xs.length) requestAnimationFrame(poll);
    };
    requestAnimationFrame(poll);
  }, others);
  for (const [i, id] of others.entries()) {
    const offset = redraw ? Math.floor(100 * i / writers) : 0;
    await type(id, writers ? `node writer.cjs ${mode} ${i} ${offset}\n` : big('BG'));
  }
  if (writers) {
    await page.waitForFunction((ids) => ids.every((id) => window.__paneText(id).includes('READY')), others);
    writeFileSync(join(proj, 'go'), String(Date.now() + 500));
    await page.waitForFunction(([ids, text]) => ids.every((id) => window.__paneText(id).includes(text)), [others, redraw ? 'step ' : '123456789']).catch(async (err) => {
      console.log('Writer tails:', await page.evaluate((ids) => ids.map((id) => window.__paneText(id).slice(-100)), others));
      throw err;
    });
  }
  await page.locator(`#${mine} .xterm`).click();
  await page.waitForTimeout(300);
  await traceStart('echo');
  const cdp = writers ? await page.context().browser().newBrowserCDPSession() : null;
  const pids = writers ? [stack.hubPid, stack.nodePid, ...others.map((_, i) => Number(readFileSync(join(proj, `pid-${i}`), 'utf8')))] : [];
  const before = writers && serviceTimes(pids);
  const first = cdp && await browserTimes(cdp);
  const busy = await echoes(60);
  if (cdp) {
    const last = await browserTimes(cdp);
    reportCpu(before, serviceTimes(pids), first, last);
    await cdp.detach();
  }
  await traceStop();
  const still = await page.evaluate((xs) => xs.filter((x) => !window.__paneText(x).split('\n').some((l) => l.trim() === 'BG-DONE')).length, others);
  if (writers) writeFileSync(join(proj, 'stop'), '');
  const activity = mode === 'rate' ? 'write at up to 1 MB/s each' : mode;
  report(`while ${quiet} ${activity} (${still} of ${others.length} still ${redraw ? 'writing' : 'flooding'} at the end)`, busy);
  // A flood that ended before the last key leaves keys typed into a quiet window: the step would time the quiet case again under the
  // flooding one's name (a fast machine drains 4 MB per pane in under two seconds). Refuse it rather than report it.
  if (still < others.length) {
    if (writers) throw new Error('A writer stopped before the last key');
    console.log(`REFUSED: ${others.length - still} of ${others.length} floods ended before the last key, so the step above is not a measurement under flooding; run again with more megabytes per pane (now ${megabytes}; the floods here are ${megabytes * 10} MB each)`);
    process.exitCode = 1;
  }
  await split(mode === 'flood' ? 'flooding' : mode);
  if (process.env.PERF_TRACE) console.log(JSON.stringify(await page.evaluate(() => ({ samples: window.__at.map(([t, v]) => [Math.round(t - window.__t0), Math.round(v)]), done: window.__doneAt }))));
  try { await done(others, 'BG'); }
  finally { if (writers) writeFileSync(join(proj, 'finish'), ''); }
  const heap = await page.evaluate(() => (performance.memory ? performance.memory.usedJSHeapSize / 1e6 : -1));
  if (writers) console.log(`page JS heap with ${echoPanes} panes: ${heap.toFixed(0)} MB`);
  else console.log(`page JS heap with 6 panes after ${megabytes * (1 + 4 + 6 + 50)} MB drawn: ${heap.toFixed(0)} MB`);
} finally {
  await stack?.close();
}

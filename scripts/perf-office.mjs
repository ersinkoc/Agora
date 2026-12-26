// The 3D Office's drawing cost while agents change state (t-635; docs/design/performance.md, "3D Office"). A throw-away hub and node
// (browser-harness), N agents that flip between working and idle every 1.2-2.1 s (a shell loop whose bottom line the manifest's
// screen rules read), the window's map button (Map and 3D Office), then every requestAnimationFrame callback timed for SECONDS.
// Prints the callbacks' p50/p95/max and how many took longer than 8 ms, and the long tasks. Needs what browser-harness needs.
//   PW_DIR=<dir with node_modules/playwright-core> AGORA_PERF_BIN=<agora> node scripts/perf-office.mjs [agents=6] [seconds=10]
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { openOffice } from './e2e-frame.mjs';

const agents = Number(process.argv[2] ?? 6);
const seconds = Number(process.argv[3] ?? 10);
// AGORA_PERF_NEEDS_YOU=1 reserves one agent for a pending approval on the measured floor.
const needsYou = process.env.AGORA_PERF_NEEDS_YOU === '1';
// AGORA_PERF_WEB: another built window (a base to compare with).
const [vw, vh] = (process.env.AGORA_PERF_VIEW ?? '1440x900').split('x').map(Number);
const stack = await startStack({ viewport: { width: vw, height: vh }, ...(process.env.AGORA_PERF_WEB ? { web: process.env.AGORA_PERF_WEB } : {}) });
const { page, run, home, proj, origin } = stack;
const pct = (xs, p) => [...xs].sort((a, b) => a - b)[Math.min(xs.length - 1, Math.floor((p / 100) * xs.length))] ?? 0;
try {
  const loop = "while true; do echo WORKING; sleep $(awk 'BEGIN{srand(); print 1.2+rand()*0.9}'); echo IDLE; sleep $(awk 'BEGIN{srand(); print 1.2+rand()*0.9}'); done";
  writeFileSync(join(home, 'manifests/flip.toml'), [
    'kind = "flip"', 'display_name = "Flip"', 'version = "1"', 'min_engine = 1',
    '[process]', `launch = ["sh", "-c", ${JSON.stringify(loop)}]`,
    '[[rules]]', 'id = "working"', 'state = "working"', 'priority = 800', 'region = "bottom_non_empty_lines(1)"', 'contains = "WORKING"',
    '[[rules]]', 'id = "idle"', 'state = "idle"', 'priority = 100', 'region = "bottom_non_empty_lines(1)"', 'contains = "IDLE"', '',
  ].join('\n'));
  for (let i = Number(needsYou); i < agents; i++) run(['agent', 'start', 'flip', '--cwd', proj]);
  if (needsYou) {
    const id = run(['agent', 'start', 'fake-adapter', '--cwd', proj]).match(/agent-\d+/)?.[0];
    if (!id) throw new Error('The approval fixture agent did not start');
    run(['agent', 'prompt', id, 'ask']);
  }
  // AGORA_PERF_NARROW=1 (with a phone-sized AGORA_PERF_VIEW, such as 360x780): the window keeps its desktop layout instead of the phone's
  // (which leaves the Office out), so the Office's narrow stage is measured: its insets and the label placement that keeps tags clear of
  // the title bar and the controls (t-3145).
  if (process.env.AGORA_PERF_NARROW) await page.addInitScript(() => {
    const own = window.matchMedia.bind(window);
    const phone = '(max-width: 699px), (max-height: 500px) and (pointer: coarse)'; // PHONE_QUERY, apps/web/src/phone/nav.ts
    window.matchMedia = (query) => query === phone
      ? { matches: false, media: query, onchange: null, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, dispatchEvent: () => false }
      : own(query);
  });
  // AGORA_PERF_LABELS=<busiest|every|needs-you|none>: the floor's Labels choice (t-3116; a base before t-3116 knows "all" for its cap).
  if (process.env.AGORA_PERF_LABELS) await page.addInitScript((mode) => localStorage.setItem('agora.office.labels', mode), process.env.AGORA_PERF_LABELS);
  // Every animation frame callback timed, and long tasks counted, from the first script on the page.
  await page.addInitScript(() => {
    const w = window;
    w.__rafTimes = [];
    w.__longTasks = [];
    w.__measure = false;
    const raf = w.requestAnimationFrame.bind(w);
    w.requestAnimationFrame = (cb) => raf((t) => { const s = performance.now(); cb(t); if (w.__measure) w.__rafTimes.push(performance.now() - s); });
    try { new PerformanceObserver((l) => { if (w.__measure) for (const e of l.getEntries()) w.__longTasks.push(e.duration); }).observe({ entryTypes: ['longtask'] }); } catch { /* not offered */ }
  });
  await page.goto(`${origin}/#/`);
  await page.reload();
  if (needsYou) await page.getByRole('button', { name: 'Later', exact: true }).click({ timeout: 15000 });
  await openOffice(page);
  await page.locator('[data-office-views] [role=radio][aria-checked=true]').filter({ hasText: '3D' }).first().waitFor({ timeout: 15000 });
  // AGORA_PERF_FLOOR=1: visit the agents' floor so the close-up figure animation is measured.
  if (process.env.AGORA_PERF_FLOOR) {
    const building = page.locator('[data-point]').filter({ visible: true });
    await building.filter({ hasText: 'laptop' }).last().waitFor();
    await building.evaluateAll((buttons) =>
      buttons.find((button) => button.dataset.point === '["laptop"]').click());
    // A machine of one floor opens on that floor; a window from before that (a base) shows the building and its floor tags first.
    await page.locator('.office-breadcrumb').waitFor();
    if ((await page.locator('.office-breadcrumb button').count()) < 3) {
      await page.locator('[data-point]').evaluateAll((buttons) =>
        buttons.find((button) => button.dataset.point.startsWith('["laptop",')).click());
    }
    // A narrow stage keeps Walk inside in its View menu: the floor's breadcrumb says it is there.
    if (process.env.AGORA_PERF_NARROW) await page.locator('.office-breadcrumb button').nth(2).waitFor();
    else await page.getByRole('button', { name: 'Walk inside' }).last().waitFor();
    if (needsYou) await page.locator('.office-agent-tag[data-state="needs-you"]:visible').waitFor();
  }
  // AGORA_PERF_PANE=1: back to the window first, so the office is measured in its pane (a smaller canvas) instead of the whole window.
  if (process.env.AGORA_PERF_PANE) { await page.keyboard.press('Escape'); await page.locator('.map-window').waitFor({ state: 'detached' }); }
  await page.waitForTimeout(5000);
  // Clear the hub address confirmation on builds that show it.
  const addressLater = page.getByRole('button', { name: 'Not now', exact: true });
  if (await addressLater.isVisible()) await addressLater.click();
  await page.evaluate(() => { window.__measure = true; });
  await page.waitForTimeout(seconds * 1000);
  const { raf, long, canvas } = await page.evaluate(() => { const c = document.querySelector('.office-viewport canvas'); return { raf: window.__rafTimes, long: window.__longTasks, canvas: c ? `${c.width}x${c.height}` : 'none' }; });
  const states = run(['agent', 'list']).split('\n').filter((l) => l.includes('flip')).map((l) => l.split('\t')[2]);
  console.log(`canvas ${canvas}, agents ${agents} (${[...states, ...(needsYou ? ['needs-you'] : [])].join(' ')}), ${seconds} s: rAF callbacks ${raf.length}, p50 ${pct(raf, 50).toFixed(2)} ms, p95 ${pct(raf, 95).toFixed(2)} ms, max ${Math.max(0, ...raf).toFixed(2)} ms, over 8 ms ${raf.filter((x) => x > 8).length}; long tasks ${long.length}${long.length ? ` (max ${Math.max(...long).toFixed(0)} ms)` : ''}`);
} finally {
  await stack.close();
}

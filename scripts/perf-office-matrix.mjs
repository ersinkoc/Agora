// What the 3D Office draws per second at a given fleet size, on this machine's GPU (t-6313; docs/reviews/2026-12-11-office-review.md
// §6). It opens the window from a vite dev server with the Office's scale fixture (`?office-fleet=`, fixtures.ts, dev server only),
// lets the scene settle, then counts for a window: renders, shadow-map passes, the page's rAF callbacks, and the render time
// (p50/p95/max of `renderer.render`). It also prints the last render's draw calls and triangles and the GPU the page got.
//
//   cd apps/web && npx vite --port 5295 --strictPort    (another shell)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/perf-office-matrix.mjs http://localhost:5295/ one-8,one-8+working+floor
//
// Arguments: <dev url> <scenarios> [settle seconds = 25] [window seconds = 10]. A scenario is `fleet[+state][+floor]`:
// - fleet: a name from fixtures.ts (one-1, one-8, one-9, one-10, one-30, one-100, one-100x10, floors-4, floors-5, m4, m5, m8, m12,
//   m13, m20, spread);
// - state: `mixed` (the default: states cycle and one agent needs you), `working` or `idle` (every agent, no approval);
// - `floor`: the first building's first floor, not the campus. The line's `entered` lists the tags clicked on the way in (a building of
//   one floor opens on its floor). A phone's campus shows no tags, so there `entered` stays empty and the count is the campus's.
// Environment:
// - AGORA_PERF_THEME: dark (default), light, or both.
// - AGORA_PERF_TIME: the Office's time of day, day (default), evening, night or auto (by the clock), so runs at different hours match.
// - AGORA_PERF_VIEW: the viewport, default 1440x900. AGORA_PERF_PHONE=1 is a 390x844 phone at device scale 3 with touch, and opens the
//   Office from the phone's own route.
// - AGORA_PERF_GL: the ANGLE back end, e.g. gl-egl (Linux), metal (macOS), d3d11 (Windows); `none` leaves Chromium's own choice, and
//   `swiftshader` is software (counts stay exact, times do not). Default: Chromium's own choice.
// - AGORA_PERF_CHROME: the Chromium to launch; default playwright-core's own.
// One JSON line per scenario and theme. `hooked: false` means the page had no `__officeRenderer` (not a dev server), so the counts are 0.
// The fixture and `__officeRenderer` are in the dev server only (`import.meta.env.DEV`): after `npm run build`,
// `grep -rlE '__officeRenderer|office-fleet|OFFICE_FLEETS' apps/web/dist` finds nothing.
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { openOffice } from './e2e-frame.mjs';

const [base, only, settle = '25', secs = '10'] = process.argv.slice(2);
if (!base || !only) {
  console.error('usage: node scripts/perf-office-matrix.mjs <dev url> <fleet[+state][+floor],...> [settle=25] [seconds=10]');
  process.exit(2);
}
const { chromium } = createRequire(join(process.env.PW_DIR ?? process.cwd(), 'x.js'))('playwright-core');
const angle = process.env.AGORA_PERF_GL ?? 'none';
const args = angle === 'none' ? [] : [`--use-angle=${angle}`, '--ignore-gpu-blocklist'];
const browser = await chromium.launch({ ...(process.env.AGORA_PERF_CHROME ? { executablePath: process.env.AGORA_PERF_CHROME } : {}), args });
const phone = process.env.AGORA_PERF_PHONE === '1';
const [vw, vh] = (process.env.AGORA_PERF_VIEW ?? '1440x900').split('x').map(Number);
const viewport = phone ? { viewport: { width: 390, height: 844 }, deviceScaleFactor: 3, isMobile: true, hasTouch: true }
  : { viewport: { width: vw, height: vh }, deviceScaleFactor: 1 };
const theme = process.env.AGORA_PERF_THEME ?? 'dark';
const themes = theme === 'both' ? ['dark', 'light'] : [theme];
const timeOfDay = process.env.AGORA_PERF_TIME ?? 'day';

// Counts every rAF callback of the page, and wraps the scene's renderer once the dev build exposes it (`window.__officeRenderer`):
// a render counts as a shadow pass when the shadow map was due (`autoUpdate` or `needsUpdate`) as it began.
const probe = () => {
  const w = window;
  w.__perf = { cb: 0, renders: 0, shadows: 0, ms: [] };
  const raf = w.requestAnimationFrame.bind(w);
  w.requestAnimationFrame = (fn) => raf((t) => { w.__perf.cb++; fn(t); });
  setInterval(() => {
    const r = w.__officeRenderer;
    if (!r || r.__perfHooked) return;
    r.__perfHooked = true;
    const render = r.render.bind(r);
    r.render = (scene, camera) => {
      if (r.shadowMap.enabled && (r.shadowMap.autoUpdate || r.shadowMap.needsUpdate)) w.__perf.shadows++;
      w.__perf.renders++;
      const s = performance.now();
      render(scene, camera);
      w.__perf.ms.push(performance.now() - s);
    };
  }, 50);
};

async function measure(page) {
  await page.waitForTimeout(Number(settle) * 1000);
  await page.evaluate(() => { const p = window.__perf; p.cb = 0; p.renders = 0; p.shadows = 0; p.ms = []; });
  await page.waitForTimeout(Number(secs) * 1000);
  const r = await page.evaluate(() => {
    const p = window.__perf;
    const t = [...p.ms].sort((a, b) => a - b);
    const q = (x) => (t.length ? +t[Math.min(t.length - 1, Math.floor(x * t.length))].toFixed(2) : 0);
    const info = window.__officeRenderer?.info.render;
    const gl = window.__officeRenderer?.getContext();
    const ext = gl?.getExtension('WEBGL_debug_renderer_info');
    return { renders: p.renders, shadows: p.shadows, cb: p.cb, p50: q(0.5), p95: q(0.95), max: +(t.at(-1) ?? 0).toFixed(2),
      calls: info?.calls, triangles: info?.triangles, hooked: !!window.__officeRenderer?.__perfHooked,
      gpu: ext ? gl.getParameter(ext.UNMASKED_RENDERER_WEBGL) : gl?.getParameter(gl.RENDERER) };
  });
  const n = Number(secs);
  return { renders: +(r.renders / n).toFixed(1), shadows: +(r.shadows / n).toFixed(1), raf: +(r.cb / n).toFixed(1),
    renderMs: { p50: r.p50, p95: r.p95, max: r.max }, calls: r.calls, triangles: r.triangles, hooked: r.hooked, gpu: r.gpu };
}

for (const s of only.split(',')) {
  const [fleet, ...rest] = s.split('+');
  const floor = rest.includes('floor');
  const state = rest.find((x) => x !== 'floor') ?? 'mixed';
  for (const colorScheme of themes) {
    const ctx = await browser.newContext({ ...viewport, colorScheme });
    await ctx.addInitScript(probe);
    await ctx.addInitScript((mode) => { try { localStorage.setItem('agora.office.timeOfDay', mode); } catch { /* about:blank */ } }, timeOfDay);
    const page = await ctx.newPage();
    const query = `?office-fleet=${fleet}${state === 'mixed' ? '' : `&office-state=${state}`}`;
    await page.goto(`${base}${query}${phone ? '#/office' : '#/'}`);
    if (!phone) await openOffice(page);
    else await page.locator('[data-office-views] [role=radio]').first().click();
    await page.locator('.office-viewport canvas').waitFor({ timeout: 30000 });
    // `entered` says which tags were clicked on the way in: a building of one floor opens on its floor.
    const entered = [];
    if (floor) {
      const building = page.locator('.office-building-tag').first();
      await building.waitFor({ timeout: 10000 }).catch(() => {});
      if (await building.isVisible()) { await building.click(); entered.push('building'); await page.waitForTimeout(1500); }
      const storey = page.locator('.office-floor-tag').first();
      if (await storey.isVisible()) { await storey.click(); entered.push('floor'); await page.waitForTimeout(1500); }
    }
    const row = await measure(page);
    console.log(JSON.stringify({ scenario: s, view: floor ? 'floor' : 'campus', entered, theme: colorScheme, timeOfDay, phone, angle, settle: Number(settle),
      seconds: Number(secs), ...row }));
    await ctx.close();
  }
}
await browser.close();

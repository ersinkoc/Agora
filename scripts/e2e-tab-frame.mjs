// Real-DOM check that nothing in a tab crosses the tab's frame (t-5159, the maintainer 2026-12-09: in a pane's tab strip the close ×
// and the marks sometimes lay outside the tab). Part 1 draws the window's own Workspace (no hub) with tabs that carry every mark at
// once: an agent number that names its machine ("Laptop #12", two agents share 12), the acts-without-asking bolt, the finished-unseen
// check, the state's shape and the ×, beside a plugin's panel (its "plugin" marker). Cases: one tab group across the window at 1440,
// 1024 and 390 px; a window split narrow (a 22 % group of two tabs at 1024 px); a lone tab in a 15 % group. Each with the tab of most
// marks in front; a hidden × is measured where it lies (it keeps its room). Part 2 opens the development page (#/demo) and checks every other
// tab-like row the window has: the left list's group tabs, Team chat's rooms, the Board's lanes, Settings' sections, at 1440 and 390 px.
// Checks, for every tab in view (not behind "+N"):
//   1. Every part of the tab (avatar, name, each mark, the ×, hidden by opacity or not) lies inside the tab's box.
//   2. A pane tab lies inside its strip.
//   3. A pane tab's name is whole unless the tab is the lone one of a group too narrow for it (then it ends in an ellipsis).
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-tab-frame.mjs
//   E2E_ENGINE=webkit PW_DIR=… node scripts/e2e-tab-frame.mjs
//   AGORA_SCREENSHOTS=<dir> PW_DIR=… node scripts/e2e-tab-frame.mjs     # also writes tab-frame-<engine>-<case>-{dark,light}.png
//
// Runs the web app's own Vite dev server on a free port with a page of its own made in memory (no files are added to apps/web).
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { mkdirSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { engine, launch } from './e2e-engine.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const requireWeb = createRequire(join(web, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')).href);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });

const virtual = `
import { createElement as h, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Workspace } from '/src/layout/Workspace.tsx';
import { barePanels } from '/src/layout/testPanels.tsx';
import { reduce, workspaceOf } from '/src/layout/engine.ts';
import { LAYOUT_VERSION } from '/src/layout/tree.ts';
import { panelRegistry, BUILTIN_PANELS } from '/src/layout/panels.ts';
import { finishedMarks } from '/src/net/finished.ts';
import { setLanguage } from '/src/i18n.ts';
import '/src/design/app.css';
import '/src/shell/shell.css';
import { initTheme } from '/src/themes/store.ts';
initTheme();
setLanguage('en');
const now = Date.now();
const base = { workspace: '/w/webshop', project: 'webshop', projectId: 'id:webshop', preview: '', since: now - 60000 };
const fleet = [
  { ...base, id: 'laptop/agent-12', name: 'claude-code · sky', kind: 'claude-code', accent: 'var(--agent-sky)', machine: 'Laptop', machineId: 'laptop', state: 'finished', skipsPermissions: true, exitCode: 0 },
  { ...base, id: 'build/agent-12', name: 'codex · amber', kind: 'codex', accent: 'var(--agent-amber)', machine: 'Build server', machineId: 'build', state: 'needs-you', skipsPermissions: true },
  { ...base, id: 'laptop/agent-7', name: 'claude · teal', kind: 'claude', accent: 'var(--agent-teal)', machine: 'Laptop', machineId: 'laptop', state: 'working' },
  { ...base, id: 'laptop/agent-300', name: 'gemini · rose', kind: 'gemini', accent: 'var(--agent-rose)', machine: 'Laptop', machineId: 'laptop', state: 'idle', skipsPermissions: true },
];
finishedMarks.set(['laptop/agent-12', 'laptop/agent-300']);
const bare = barePanels(fleet, () => null);
const plugin = { id: 'plugin.sample-agents.list', label: 'plugin', kind: 'tool', binds: 'nothing', streams: false, plugin: { name: 'Agent list', dev: true }, render: () => null };
const panels = panelRegistry([...BUILTIN_PANELS.map((p) => bare.panels.get(p.id)).filter(Boolean), plugin]);
const pane = (id, agent) => agent ? { type: 'pane', id, panel: 'agent', bind: { agent } } : { type: 'pane', id, panel: plugin.id };
const all = [pane('p1', 'laptop/agent-12'), pane('p2', 'build/agent-12'), pane('p3', 'laptop/agent-7'), pane('p4', 'laptop/agent-300'), pane('p5')];
const params = new URLSearchParams(location.search);
const layout = params.get('case') ?? 'one';
const rootNode = layout === 'split'
  ? { type: 'split', direction: 'row', ratios: [0.78, 0.22], children: [{ type: 'tabs', active: 1, children: all.slice(1) }, { type: 'tabs', active: 0, children: [all[0], pane('p6', 'build/agent-12')] }] }
  : layout === 'lone'
  ? { type: 'split', direction: 'row', ratios: [0.85, 0.15], children: [{ type: 'tabs', active: 0, children: all.slice(1) }, { type: 'tabs', active: 0, children: [all[0]] }] }
  : { type: 'tabs', active: 0, children: all };
function Harness() {
  const [ws, set] = useState(() => workspaceOf({ version: LAYOUT_VERSION, root: rootNode }));
  return h('div', { id: 'frame', style: { position: 'relative', display: 'flex', flexDirection: 'column', width: '100vw', height: '480px' } },
    h(Workspace, { ws, dispatch: (a) => set((cur) => reduce(cur, a)), fleet, bindings: { attention: new Map() }, narrow: false, ...bare, panels, welcome: null }));
}
createRoot(document.getElementById('root')).render(h(Harness));
window.__ready = true;
`;
const server = await createServer({
  root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { port: 0, host: '127.0.0.1', watch: null },
  plugins: [{
    name: 'tab-frame-page',
    resolveId: (id) => (id === 'virtual:tab-frame' ? '\0virtual:tab-frame' : undefined),
    load: (id) => (id === '\0virtual:tab-frame' ? virtual : undefined),
    configureServer(s) {
      s.middlewares.use('/__tab-frame.html', async (req, res) => {
        const html = await s.transformIndexHtml('/__tab-frame.html', '<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"></head><body><div id="root"></div><script type="module">import "virtual:tab-frame";</script></body></html>');
        res.setHeader('content-type', 'text/html'); res.end(html);
      });
    },
  }],
});
await server.listen();
const { port } = server.httpServer.address();
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
const failures = [];
const fail = (msg) => { failures.push(msg); console.log(`FAIL ${msg}`); };
let checked = 0;

// Every tab in view under `sel`: its parts inside its box; with `strip`, the tab inside its strip and its name whole (check 3).
const MEASURE = ({ sel, pane, debug }) => {
  const r = (e) => e.getBoundingClientRect();
  const out = [];
  let tabs = 0;
  for (const tab of document.querySelectorAll(sel)) {
    if (tab.hasAttribute('data-cut') || getComputedStyle(tab).visibility === 'hidden' || r(tab).width < 1) continue;
    tabs++;
    const box = r(tab);
    const name = (tab.getAttribute('title') || tab.textContent || '').trim().slice(0, 40);
    // The one exception: the rail's count badge hangs over its button's corner by design (app.css `.rail__badge`, a corner badge;
    // agent-204, t-5159), which is not content crossing a frame.
    const parts = [...tab.querySelectorAll('*')].filter((p) => r(p).width >= 1 && getComputedStyle(p).position !== 'fixed' && !p.closest('[role=menu]') && !p.closest('.rail__badge'));
    for (const p of parts) {
      const b = r(p);
      // A part cut by an ellipsis inside a box of its own is inside when that box is: check boxes that clip nothing first.
      const clippedBy = p.parentElement?.closest('.truncate, [data-pane-name]');
      if (clippedBy && clippedBy !== p && tab.contains(clippedBy)) continue;
      const over = Math.max(box.left - b.left, b.right - box.right, box.top - b.top, b.bottom - box.bottom);
      if (over > 0.5) out.push(`"${name}": ${p.tagName.toLowerCase()}.${[...p.classList].slice(0, 2).join('.')} crosses the tab's frame by ${Math.round(over)} px`);
    }
    if (pane) {
      const strip = tab.closest('.tab-strip');
      const s = r(strip);
      const over = Math.max(s.left - box.left, box.right - s.right);
      if (over > 0.5) out.push(`"${name}": the tab crosses its strip by ${Math.round(over)} px`);
      const nameEl = tab.querySelector('[data-pane-name]');
      // The tab in front alone in view (the others behind "+N") may cut its name: there is nowhere else for it to go.
      const lone = [...strip.querySelectorAll('[role=tab]')].filter((x) => !x.hasAttribute('data-cut')).length === 1;
      if (debug && tab.getAttribute("aria-selected") === "true") out.push(`~ "${name}" squeeze ${tab.dataset.squeeze ?? 0}, tab ${Math.round(box.width)} px (scroll ${tab.scrollWidth}), strip ${Math.round(s.width)} px, row ${Math.round(r(strip.parentElement).width)} px`);
      const cutPart = nameEl && [nameEl, ...nameEl.querySelectorAll('*')].find((part) => part.scrollWidth > part.clientWidth + 1 && getComputedStyle(part).overflow !== 'visible');
      if (cutPart && !lone) out.push(`"${name}": the name is cut (${cutPart.clientWidth} of ${cutPart.scrollWidth} px)`);
      // Where the name is cut, the agent's number and the finished check have given way first (t-5159).
      if (cutPart && !(Number(tab.dataset.squeeze) >= 2)) out.push(`"${name}": the name is cut while the number or the finished check still shows (give-way level ${tab.dataset.squeeze ?? 0})`);
    }
  }
  return { tabs, problems: out };
};

async function paneCase(scheme, width, layout) {
  const label = `${engine} ${scheme} ${width} px ${layout}`;
  const ctx = await browser.newContext({ viewport: { width, height: 560 }, colorScheme: scheme, reducedMotion: 'reduce' });
  const page = await ctx.newPage();
  await page.addInitScript((s) => { localStorage.setItem('agora.theme', s); }, scheme);
  await page.goto(`http://127.0.0.1:${port}/__tab-frame.html?case=${layout}`);
  await page.waitForFunction(() => window.__ready === true && document.querySelectorAll('.pane-tab').length > 0);
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(400);
  const marks = await page.$$eval('.pane-tab', (tabs) => Math.max(...tabs.map((t) => t.querySelectorAll(':scope > :not([data-pane-name])').length)));
  if (marks < 6) fail(`${label}: the richest tab holds ${marks} parts besides its name, not 6 (avatar, number, bolt, finished, state, ×)`);
  const front = await page.evaluate(MEASURE, { sel: '.pane-tab', pane: true, debug: !!process.env.TAB_FRAME_DEBUG });
  if (front.tabs < 1) fail(`${label}: no pane tab in view`);
  for (const p of front.problems) if (p.startsWith('~')) console.log(`   ${label}: ${p.slice(2)}`); else fail(`${label}: ${p}`);
  // The × of a tab not in front is hidden by its opacity only, so it is measured where it is, hidden or not (no hover needed).
  checked += 1;
  console.log(`${label}: ${front.tabs} tabs in view, the richest with ${marks} parts, ${front.problems.length} problems`);
  if (shots) {
    await page.mouse.move(2, 540);
    await page.waitForTimeout(150);
    const bars = await page.$$eval('.pane-tab', (els) => els.map((e) => { const r = e.getBoundingClientRect(); return { top: r.top, bottom: r.bottom }; }));
    const top = Math.max(0, Math.min(...bars.map((b) => b.top)) - 8);
    const bottom = Math.max(...bars.map((b) => b.bottom)) + 8;
    await page.screenshot({ path: join(shots, `tab-frame-${engine}-${layout}-${width}-${scheme}.png`), clip: { x: 0, y: top, width, height: bottom - top } });
  }
  await ctx.close();
}

// The other tab-like rows of the window, on its development page.
const OTHER = [
  ['agents', '[role=tablist] [role=tab]'],
  ['chat', '[role=tablist] [role=tab], [data-chat-room]'],
  ['board', '.board-lane-tabs [role=tab]'],
  ['settings', '[role=tablist] [role=tab]'],
];
async function otherCase(scheme, width) {
  const ctx = await browser.newContext({ viewport: { width, height: 860 }, colorScheme: scheme, reducedMotion: 'reduce' });
  const page = await ctx.newPage();
  await page.goto(`http://127.0.0.1:${port}/#/demo`);
  for (const [place, sel] of OTHER) {
    await page.evaluate((p) => { localStorage.setItem('agora.shell', 'on'); localStorage.setItem('agora.shell.place', p); localStorage.removeItem('agora.shell.item'); localStorage.setItem('agora.theme', document.documentElement.dataset.theme || 'dark'); }, place);
    await page.reload();
    // The window is drawn by a chunk loaded after the entry (t-6575), slower on a busy machine: wait until the place is drawn (the
    // shell's main area names it; the phone draws its bar), then for a tab where one is looked for, then fonts and two frames.
    // Not a fixed time: 1.2 s was too short once the dev server served the window's modules after the entry under load.
    const label = `${engine} ${scheme} ${width} px ${place}`;
    await page.waitForSelector(`[data-place="${place}"], .phone__bottom`, { timeout: 30000 }).catch(() => fail(`${label}: the place was not drawn`));
    if (width >= 1024 && place !== 'board') await page.waitForFunction((q) => document.querySelectorAll(q).length > 0, sel, { timeout: 15000 }).catch(() => {});
    await page.evaluate(() => document.fonts.ready.then(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))));
    const m = await page.evaluate(MEASURE, { sel, pane: false });
    console.log(`${label}: ${m.tabs} tabs, ${m.problems.length} problems`);
    if (width >= 1024 && place !== 'board' && m.tabs === 0) fail(`${label}: no tab found to check`);
    for (const p of m.problems) fail(`${label}: ${p}`);
    checked++;
  }
  await ctx.close();
}

try {
  for (const scheme of ['dark', 'light']) {
    for (const width of [1440, 1024, 390]) await paneCase(scheme, width, 'one');
    await paneCase(scheme, 1024, 'split');
    await paneCase(scheme, 1024, 'lone');
    for (const width of [1440, 390]) await otherCase(scheme, width);
  }
} finally {
  await browser.close();
  await server.close();
}
if (failures.length) { console.log(`${failures.length} failed of ${checked} looks`); process.exit(1); }
console.log(`tab frames: all ${checked} looks ok`);

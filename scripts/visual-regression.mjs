// Visual regression: the component gallery, Home (the demo window's fleet console), the window with one empty pane, a plugin's panel, the theme packs' dialogs, the sign-in page and the Settings page on demo data (#/gallery/settings), in both themes on a desktop and a phone viewport, compared with
// the committed baselines in apps/web/visual/. A pull request that changes how a screen looks updates them on purpose.
//
// Run it through scripts/visual-regression-docker.mjs, which compares and rewrites in the pinned container (scripts/visual/Dockerfile):
// a screen's pixels follow the fonts and the Chromium build, so the baselines are made and checked in that one setup, here and in CI.
//
//   cd apps/web && npm ci && npm run build
//   node scripts/visual-regression-docker.mjs            # compare, exit 1 on a difference
//   node scripts/visual-regression-docker.mjs --update   # rewrite the baselines
//
// Differences are written to apps/web/visual/diff/ (ignored by git), and so is each screen's page as HTML: `<name>.html` from the last run
// that matched, `<name>.actual.html` beside a difference, so a screen that fails now and then names what moved (follow-ups.md). Run
// directly (PW_DIR=<dir with node_modules/playwright-core>), it uses this machine's fonts and Chromium, which differ from the container's
// anywhere but by chance.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { extname, join } from 'node:path';
import { hubHeaders } from './hub-headers.mjs';
import { pack } from './pack-plugin.mjs';
import { fileURLToPath, pathToFileURL } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const dist = join(root, 'apps/web/dist');
const visual = join(root, 'apps/web/visual');
const update = process.argv.includes('--update');
const tolerance = Number(process.env.VISUAL_TOLERANCE ?? 0.0005); // share of pixels allowed to differ
const web = createRequire(join(root, 'apps/web/package.json'));
const { PNG } = web('pngjs');
const pixelmatch = (await import(pathToFileURL(web.resolve('pixelmatch')).href)).default;
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.svg': 'image/svg+xml' };

// Every answer carries the headers the hub sends for its path (scripts/hub-headers.mjs, from web.rs), so the pages are captured under
// the hub's real page policies, the plugin frame page's own included.
const server = createServer((req, res) => {
  const url = (req.url ?? '/').split('?')[0];
  const path = join(dist, url === '/' ? 'index.html' : url);
  if (!existsSync(path)) { res.writeHead(404, hubHeaders(url, false)).end(); return; }
  res.writeHead(200, { ...hubHeaders(url, true, req.headers.host), 'content-type': types[extname(path)] ?? 'application/octet-stream' }).end(readFileSync(path));
}).listen(0, '127.0.0.1');
await new Promise((r) => server.once('listening', r));
const base = `http://127.0.0.1:${server.address().port}/`;

// `quiet`: the attention dialog stays shut (its own setting, as a person can choose), so Home is captured as it is under it.
const pages = [
  // The gallery is quiet too: its demo has a request waiting, and the dialog over it blurred the widget kit's top, so a change there went
  // unseen; and whether the full-page capture kept it differed between runs (2026-12-19).
  { name: 'gallery', hash: '#/gallery', ready: '.gallery', quiet: true },
  // Home: the window shell's agents (t-4241), the phone's list (t-4269); neither has stat tiles.
  // Home opens on the page of every request as a card (t-16411); the phone keeps its own Home list.
  { name: 'home', hash: '#/demo', ready: '[data-home-asks], .phone-list', quiet: true },
  // The window with one empty pane: the welcome alone, with no pane bar (layout.md). Its background is the window's, never the line colour
  // between tiled panes (the review of #1206).
  // A phone has no panes (phone.md), so it is captured on a desktop only. The window shell (t-3703) shows the panes in its Agents place.
  { name: 'welcome', hash: '#/demo', ready: '[data-layout-root]:not([data-tiled])', quiet: true, only: 'desktop',
    storage: { 'agora.shell.place': 'agents', 'agora.workspace.v1': JSON.stringify({ version: 1, layout: { version: 1, root: { type: 'pane', id: 'p1', panel: 'empty' } }, focus: 'p1', touched: true }) } },
  // A plugin's panel (ADR-0114, docs/ux/plugins.md): the sample plugin, loaded for development and granted, beside Usage; the window's
  // pane bar with the plugin's name and its marker above the sandboxed frame. Captured once the plugin has drawn.
  { name: 'plugin', hash: '#/demo', ready: 'iframe[data-plugin-frame]', frameReady: 'body[data-ready]', quiet: true, only: 'desktop',
    // The login-fix counts are measured after the first draw and may fold; a head of another height moves every row below it (10,897
    // changed pixels in dark). The plugin frame can be ready before the sidebar has finished.
    act: countsSettled,
    storage: {
      'agora.shell.place': 'agents',
      'agora.plugins.dev.v1': JSON.stringify([{ text: pack(join(root, 'apps/web/plugins/sample')) }]),
      'agora.plugins.grants.v1': JSON.stringify({ 'sample-agents': { version: '0.1.0', seen: ['agents.read', 'theme.read'], granted: ['agents.read', 'theme.read'] } }),
      'agora.workspace.v1': JSON.stringify({ version: 1, layout: { version: 1, root: { type: 'split', direction: 'row', ratios: [0.6, 0.4], children: [{ type: 'pane', id: 'p1', panel: 'plugin.sample-agents.list' }, { type: 'pane', id: 'p2', panel: 'usage' }] } }, focus: 'p1', touched: true }),
    } },
  // "Follow the theme" (t-11470 step 5, ADR-0113 amendment of 2026-12-20): the Agents list's cards in the look the starter theme of each
  // scheme suggests, Aurora (dark) and Lagoon (light). A desktop only: the phone's Agents list has no address in the built demo (`#/demo`
  // is its Home), so e2e-card-editor checks it at 390 px on the development server.
  { name: 'cards-theme', hash: '#/demo', ready: '[data-agent-row][data-frame]', quiet: true, only: 'desktop',
    // As `plugin` above: the login-fix counts settle after measurement (CI run 51499857285).
    act: countsSettled,
    storage: {
      'agora.shell.place': 'agents',
      'agora.theme.choice.v1': JSON.stringify({ dark: 'starter-aurora', light: 'starter-lagoon' }),
      'fleet.cardThemes.v1': JSON.stringify({ custom: [], selected: 'theme' }),
    } },
  // Theme packs (ADR-0113 decision 5, docs/ux/themes.md "Theme packs"): the theme editor's three dialogs, opened by `act` (a desktop only:
  // the editor is a pane). One of the person's themes, a saved layout and a key of their own, so each part has something to list.
  ...packPages(),
  { name: 'signin', hash: '', ready: 'form' },
  // Its dates are written in the browser's zone and language, so both are fixed; notifications are allowed so the switch is enabled.
  { name: 'settings', hash: '#/gallery/settings', ready: '[data-settings] .set-kind', context: { locale: 'en-US', timezoneId: 'UTC', permissions: ['notifications'] } },
];
/** The login-fix head has its counts, folded or whole, and neither they nor its height changed for 20 frames. */
async function countsSettled(page) {
  const head = page.locator('[data-project-row="demo-login"]');
  await head.locator('[data-group-counts]').waitFor();
  await head.evaluate((row) => new Promise((done) => {
    let last = '', same = 0;
    const look = () => {
      const counts = row.querySelector('[data-group-counts]');
      const now = `${counts?.dataset.folded} ${counts?.parentElement.getBoundingClientRect().height}`;
      same = now === last ? same + 1 : 0;
      last = now;
      if (same >= 20) done(); else requestAnimationFrame(look);
    };
    look();
  }));
}
function packPages() {
  const harbour = { 'agora-theme': 2, name: 'Harbour', inherits: 'slate', dark: { tokens: { accent: '#5cc8c2' } }, light: { tokens: { accent: '#0b6e69', 'on-accent': '#ffffff' } } };
  const review = { version: 1, root: { type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [{ type: 'pane', id: 'p1', panel: 'changes', bind: { follow: 'selection' } }, { type: 'pane', id: 'p2', panel: 'plugin.clock.face' }] } };
  const storage = {
    'agora.shell.place': 'agents',
    'agora.workspace.v1': JSON.stringify({ version: 1, layout: { version: 1, root: { type: 'pane', id: 'p1', panel: 'theme' } }, focus: 'p1', touched: true }),
    'agora.themes.v1': JSON.stringify([{ id: 'user-1', file: harbour }]),
    'agora.layouts.v1': JSON.stringify({ version: 1, items: [{ name: 'Review', layout: review }] }),
    'agora.keybindings.v1': JSON.stringify({ version: 1, bindings: [{ command: 'palette.open', keys: ['ctrl+o'] }, { command: 'go.home', keys: ['ctrl+k 2'] }] }),
  };
  const pack = JSON.stringify({
    'agora-pack': 1, name: 'Harbour set', themes: [{ ...harbour, name: 'Harbour night' }],
    layouts: [{ name: 'Review', layout: review }],
    keybindings: { version: 1, bindings: [{ command: 'palette.open', keys: ['ctrl+p'] }, { command: 'layout.preset-2x2', keys: ['ctrl+k 2'] }] },
  });
  const preview = async (page) => {
    await page.getByRole('button', { name: 'Import pack…' }).click();
    await page.locator('[data-pack-dialog="read"] textarea').fill(pack);
    await page.getByRole('button', { name: "See what's in it" }).click();
    await page.waitForSelector('[data-pack-dialog="preview"]');
  };
  const base = { hash: '#/demo', ready: '[data-theme-preview]', quiet: true, only: 'desktop', storage };
  return [
    { ...base, name: 'pack-export', act: async (page) => { await page.getByRole('button', { name: 'Export as pack…' }).click(); await page.waitForSelector('[data-pack-dialog="export"]'); } },
    { ...base, name: 'pack-import', act: preview },
    { ...base, name: 'pack-keys', act: async (page) => {
      await preview(page);
      await page.locator('[data-pack-dialog="preview"] input[type="checkbox"]').last().check();
      await page.getByRole('button', { name: 'Next' }).click();
      await page.waitForSelector('[data-pack-dialog="keys"]');
    } },
  ];
}
const viewports = [['desktop', { width: 1280, height: 900 }], ['phone', { width: 390, height: 844 }]];

// A page is captured once it has settled, so two runs of the same UI match (#1023): its fonts have loaded, every dwell has passed and
// the DOM is quiet. An approval's Allow waits ATTENTION_DWELL_MS (600 ms): the attention dialog's buttons are aria-disabled until then, and
// SkipApproval's "read it first" hint goes, which moves everything below it. A chat log follows its newest entry, so it sits at its
// bottom with no "Jump to latest". The real dwell is never shortened; this only waits for it, judged from the DOM rather than elapsed time
// (on a busy machine the dialog mounts late).
const QUIET_MS = 700;
async function settle(page) {
  await page.evaluate(() => document.fonts.ready);
  await page.evaluate(() => {
    window.__vrLast = performance.now();
    new MutationObserver(() => { window.__vrLast = performance.now(); }).observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
  });
  const start = Date.now();
  let last = -1;
  let same = 0;
  for (;;) {
    await page.waitForTimeout(150);
    const s = await page.evaluate(() => ({
      height: document.documentElement.scrollHeight,
      quiet: performance.now() - window.__vrLast,
      dwelling: !!document.querySelector('.attention-card [aria-disabled="true"], [id^="skip-wait-"]:not(.invisible)'),
      // BoardView's ResizeObserver can still be pending on a quiet page (t-15068). Its input has no border or padding.
      filtersReady: [...document.querySelectorAll('[data-board-tools] input[type="search"][aria-description]')].every((field) => {
        const style = getComputedStyle(field);
        const compact = parseFloat(style.width) < 27 * parseFloat(style.fontSize);
        return field.placeholder === field.getAttribute(compact ? 'aria-label' : 'aria-description');
      }),
      following: [...document.querySelectorAll('[role="log"]')].every((e) => e.scrollHeight - e.scrollTop - e.clientHeight <= 1)
        && !document.querySelector('.terminal-jump'),
    }));
    same = s.height === last ? same + 1 : 0;
    last = s.height;
    if (same >= 3 && s.quiet >= QUIET_MS && !s.dwelling && s.following && s.filtersReady) return;
    if (Date.now() - start > 15_000) { console.log(`     ${JSON.stringify(s)}: not settled, compared as it is`); return; }
  }
}

// t-14125: a token size must set all four corners. A chat bubble still has its smaller trailing corner.
async function checkCorners(page) {
  const radii = await page.evaluate(() => {
    const probe = document.createElement('div');
    probe.hidden = true;
    probe.dir = 'ltr';
    document.body.append(probe);
    const corners = (classes) => {
      probe.className = classes;
      const s = getComputedStyle(probe);
      return [s.borderTopLeftRadius, s.borderTopRightRadius, s.borderBottomRightRadius, s.borderBottomLeftRadius];
    };
    const result = ['rounded-s', 'rounded-l', 'rounded-l rounded-ee-xs', 'rounded-xs'].map(corners);
    probe.remove();
    return result;
  });
  const [small, large, bubble, extraSmall] = radii;
  for (const row of [small, large]) assert.deepEqual(row, Array(4).fill(row[0]));
  assert.notEqual(small[0], large[0]);
  assert.notEqual(large[0], extraSmall[0]);
  assert.deepEqual(bubble, [large[0], large[0], extraSmall[0], large[0]]);
}

// A phone's own page is a fixed frame whose main part scrolls, so a full-page capture would end at the first screen. The window is made as
// tall as the content: the whole page is in the picture, in the layout the phone draws.
async function growToContent(page, viewport) {
  const more = await page.evaluate(() => {
    const main = document.querySelector('.page-frame--phone > main, .page-frame--phone > .contents > main');
    return main ? main.scrollHeight - main.clientHeight : 0;
  });
  if (more > 0) await page.setViewportSize({ ...viewport, height: viewport.height + more });
  return more > 0;
}

// A full-page capture lays the page out beyond the viewport, which resizes the window under it (innerHeight goes 900 → 1 → 900). Two
// things then move, and whether the frame shows them depends on how busy the machine is:
// - page script reacts: the attention dialog unmounts and remounts with its dwell restarted, and each chat log, seeing a scroll away from
//   its bottom, stops following and shows "Jump to latest". Page script is held for the capture.
// - layout itself: a scrolled box (a chat log at its bottom) is shorter and its content taller for that moment, so its offset is clamped
//   and stays clamped (about 66 px up) after the window comes back. Each scrolled box is drawn at its offset by a transform instead, with
//   its own offset 0, which nothing can clamp; it looks the same. Its scroll events are swallowed so the page does not take it for the
//   reader scrolling.
// The caret is hidden and motion is off as well.
async function capture(page, cdp) {
  await page.addStyleTag({ content: '*, *::before, *::after { caret-color: transparent !important; }' });
  await page.evaluate(() => {
    window.addEventListener('scroll', (e) => e.stopImmediatePropagation(), true);
    for (const el of document.querySelectorAll('*')) {
      const y = el.scrollTop;
      if (y <= 0 || el === document.scrollingElement) continue;
      el.style.overflowAnchor = 'none';
      el.scrollTop = 0;
      for (const child of el.children) child.style.transform = `translateY(${-y}px)`;
    }
  });
  await cdp.send('Emulation.setScriptExecutionDisabled', { value: true });
  try {
    return await page.screenshot({ fullPage: true, animations: 'disabled', caret: 'hide' });
  } finally {
    await cdp.send('Emulation.setScriptExecutionDisabled', { value: false });
  }
}

// The gallery's demo data is relative to the clock (an agent started 12 minutes ago, a machine heard 4 seconds ago): Date is pinned so a
// slow load or a run near a minute boundary draws the same words. Timers stay real, so every dwell still takes its full time.
const CLOCK = new Date('2026-11-20T10:00:00Z');

mkdirSync(join(visual, 'diff'), { recursive: true });
// Whole tiles: Chromium else draws a small change into the old tile, and a round edge on that seam comes out a shade different from one run
// to the next (t-13513: the rings round the agents' logos, 2 to 10 pixels in most runs; none in 18 captures with this).
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox', '--font-render-hinting=none', '--disable-partial-raster'] });
let failed = 0;
for (const p of pages) {
  for (const [vname, viewport] of viewports) {
    if (p.only && p.only !== vname) continue;
    for (const scheme of ['dark', 'light']) {
      const name = `${p.name}-${vname}-${scheme}`;
      // The zone too: a page writes times in the browser's own (the gallery's "Resets … (GMT+2)" was the baseline machine's).
      const ctx = await browser.newContext({ viewport, colorScheme: scheme, reducedMotion: 'reduce', locale: 'en-US', timezoneId: 'UTC', ...p.context });
      if (p.quiet) await ctx.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* captured as it is */ } });
      if (p.storage) await ctx.addInitScript((kv) => { try { for (const [k, v] of Object.entries(kv)) localStorage.setItem(k, v); } catch { /* captured as it is */ } }, p.storage);
      const page = await ctx.newPage();
      const cdp = await ctx.newCDPSession(page);
      await page.clock.setFixedTime(CLOCK);
      await page.goto(base + p.hash);
      await page.waitForSelector(p.ready);
      if (p.frameReady) await page.frameLocator(p.ready).locator(p.frameReady).waitFor();
      if (p.act) await p.act(page);
      await settle(page);
      if (p.name === 'gallery') await checkCorners(page);
      if (vname === 'phone' && await growToContent(page, viewport)) await settle(page);
      // The page as it was drawn, for a difference that comes and goes: compared with the last matching run's, it says what moved.
      const html = await page.content();
      const shot = await capture(page, cdp);
      await ctx.close();
      const file = join(visual, `${name}.png`);
      if (update || !existsSync(file)) {
        writeFileSync(file, shot);
        console.log(`${update ? 'updated' : 'created'} ${name}`);
        continue;
      }
      const a = PNG.sync.read(readFileSync(file));
      const b = PNG.sync.read(shot);
      if (a.width !== b.width || a.height !== b.height) {
        console.log(`FAIL ${name}: size ${a.width}x${a.height} became ${b.width}x${b.height}`);
        writeFileSync(join(visual, 'diff', `${name}.actual.png`), shot);
        writeFileSync(join(visual, 'diff', `${name}.actual.html`), html);
        failed++;
        continue;
      }
      const diff = new PNG({ width: a.width, height: a.height });
      // 0.02, not pixelmatch's 0.1: at 0.1 a pane moved one step of the surface ramp (#0b0b10 to #13131b) counted as no change, so a
      // tone change passed unseen. One ramp step needs 0.0275 to be missed; the renderer's anti-aliasing noise (a channel off by up to 4,
      // follow-ups.md) needs 0.0157 to count. All 26 baselines pass at 0.02 (agent-272, 2026-12-17).
      const n = pixelmatch(a.data, b.data, diff.data, a.width, a.height, { threshold: 0.02 });
      const share = n / (a.width * a.height);
      if (share > tolerance) {
        console.log(`FAIL ${name}: ${n} pixels differ (${(share * 100).toFixed(2)}%, allowed ${(tolerance * 100).toFixed(2)}%)`);
        writeFileSync(join(visual, 'diff', `${name}.diff.png`), PNG.sync.write(diff));
        writeFileSync(join(visual, 'diff', `${name}.actual.png`), shot);
        writeFileSync(join(visual, 'diff', `${name}.actual.html`), html);
        failed++;
      } else {
        console.log(`ok   ${name} (${n} pixels differ)`);
        writeFileSync(join(visual, 'diff', `${name}.html`), html);
      }
    }
  }
}
await browser.close();
server.close();
process.exit(failed ? 1 : 0);

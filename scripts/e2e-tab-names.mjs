// Real-DOM check for a frame's pane tabs (t-4664, UI round 8 gap 1). At 1440 px beside the sidebar, with four agent tabs, Chromium shrank
// the tabs behind the front one until their names lost the kind ("teal" and "amber", next to the front tab "claude · teal", with the
// kind's room left empty), while WebKit at the same width kept three whole names and put the fourth behind "+1": the strip decided
// whether to shrink from a width that its own "+N" button changed, so either answer held. A tab's name is now whole, or the tab is
// behind "+N". The window's own demo page (#/demo) is drawn on the Agents place, the right sidebar open and closed: loaded fresh at six
// widths from 1100 to 1920 px in both themes, then swept from 1100 to 1640 px and back in 10 px steps (a window made wider or narrower).
// Checks, for every tab in view:
//   1. Its name is whole: the kind stays on the name's line and no part of it is cut with an ellipsis, unless the tab is at its largest
//      width (10rem, app.css `.pane-tab > [data-pane-name]`, t-5159), or the tab in front fills its strip; then it may cut the kind to
//      "claude-co… · sky" but never drops it.
//   2. Its parts (avatar, name, marks, close) lie inside the tab.
//   3. "+N" counts exactly the tabs out of view, and shows only when one is.
//   4. "+N" shows only when the tabs do not fit the row without it: a window made wider again lets it go.
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-tab-names.mjs
//   E2E_ENGINE=webkit PW_DIR=… node scripts/e2e-tab-names.mjs                    # the desktop app's engine
//   AGORA_SCREENSHOTS=<dir> PW_DIR=… node scripts/e2e-tab-names.mjs              # also writes tab-names-<engine>-{1440,1280}-{dark,light}.png
//
// Runs the web app's own Vite dev server on a free port (no files are added to apps/web).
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

const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { port: 0, host: '127.0.0.1', watch: null } });
await server.listen();
const { port } = server.httpServer.address();
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
const failures = [];
const fail = (msg) => { failures.push(msg); console.log(`FAIL ${msg}`); };

const MEASURE = () => {
  const strip = document.querySelector('main .tab-strip');
  if (!strip) return { tabs: 0, problems: ['no tab strip'] };
  const r = (e) => e.getBoundingClientRect();
  const problems = [];
  const all = [...strip.querySelectorAll('[role=tab]')];
  const shown = all.filter((t) => !t.hasAttribute('data-cut'));
  for (const tab of shown) {
    const name = tab.querySelector('[data-pane-name]');
    const text = (tab.getAttribute('title') ?? '').trim();
    if (!name) continue;
    const front = name.querySelector('.pane-name__front');
    const last = name.querySelector('.pane-name__last');
    // 1. The kind stays on the name's line (it wraps to a hidden second line when it does not fit) and nothing in the name is cut.
    if (front && last && front.offsetTop !== last.offsetTop) problems.push(`"${text}" shows only "${last.textContent}"`);
    //    A tab at its largest width may cut the kind with an ellipsis ("claude-co… · sky"); one with room may not.
    const atMost = r(name).width >= parseFloat(getComputedStyle(name).maxWidth) - 1
      || (tab.getAttribute('aria-selected') === 'true' && r(tab).width >= strip.clientWidth - 1);
    for (const part of [name, ...name.querySelectorAll('*')]) {
      if (!atMost && part.scrollWidth > part.clientWidth + 1 && getComputedStyle(part).overflow !== 'visible') problems.push(`"${text}" is cut (${part.clientWidth} of ${part.scrollWidth} px)`);
    }
    // 2. The tab's parts lie inside it, the × too while it is hidden (it keeps its room, t-5159).
    const box = r(tab);
    for (const part of tab.children) {
      const b = r(part);
      if (b.width < 1) continue;
      if (b.left < box.left - 0.5 || b.right > box.right + 0.5) problems.push(`"${text}": a part runs past its tab by ${Math.round(Math.max(box.left - b.left, b.right - box.right))} px`);
    }
  }
  // 3. "+N" names the tabs out of view.
  const count = strip.parentElement?.querySelector('.tab-more__count')?.textContent ?? '';
  const out = all.length - shown.length;
  if (count !== (out ? `+${out}` : '')) problems.push(`"+N" says "${count}" with ${out} tabs out of view`);
  // 4. The "more" button shows only when the tabs would not fit the row without it.
  const more = strip.parentElement?.querySelector('.tab-more')?.parentElement;
  const total = all.reduce((sum, t) => sum + r(t).width, 0);
  const room = strip.clientWidth + (more ? r(more).width : 0);
  if (more && total <= room + 1) problems.push(`"+N" stays though the ${Math.round(total)} px of tabs fit the ${Math.round(room)} px row without it`);
  return { tabs: all.length, shown: shown.length, strip: Math.round(strip.clientWidth), widths: all.map((t) => Math.round(r(t).width)), names: shown.map((t) => t.getAttribute('title')), problems };
};

async function open(ctx, sidebar) {
  const page = await ctx.newPage();
  await page.goto(`http://127.0.0.1:${port}/#/demo`);
  await page.evaluate(() => {
    localStorage.setItem('agora.shell', 'on');
    localStorage.setItem('agora.shell.place', 'agents');
    localStorage.removeItem('agora.shell.item');
    localStorage.setItem('agora.attention.mode', 'off');
  });
  await page.reload();
  await page.locator('main .tab-strip [role=tab]').first().waitFor({ timeout: 30000 });
  const toggle = page.locator('[data-sidebar-switch]');
  if ((await toggle.getAttribute('aria-pressed')) !== String(sidebar)) await toggle.click();
  await page.waitForFunction((want) => document.querySelector('[data-sidebar-switch]')?.getAttribute('aria-pressed') === String(want), sidebar);
  await page.waitForTimeout(800);
  return page;
}

function report(where, m, quiet = false) {
  if (!quiet || m.problems.length) console.log(`${where}: ${m.shown} of ${m.tabs} tabs in view in ${m.strip} px (${(m.names ?? []).join(', ')}; widths ${(m.widths ?? []).join('/')}), ${m.problems.length} problems`);
  if (m.tabs < 4) fail(`${where}: the demo's frame shows ${m.tabs} tabs, not 4`);
  for (const p of m.problems) fail(`${where}: ${p}`);
}

try {
  // Fresh loads, both themes.
  for (const scheme of ['dark', 'light']) {
    for (const width of [1920, 1600, 1440, 1366, 1280, 1100]) {
      for (const sidebar of [true, false]) {
        const ctx = await browser.newContext({ viewport: { width, height: 900 }, colorScheme: scheme, reducedMotion: 'reduce' });
        const page = await open(ctx, sidebar);
        report(`${engine} ${scheme} ${width} sidebar ${sidebar ? 'open' : 'closed'}`, await page.evaluate(MEASURE));
        if (shots && sidebar && (width === 1440 || width === 1280)) {
          const b = await page.locator('main .tab-row').first().boundingBox();
          if (b) await page.screenshot({ path: join(shots, `tab-names-${engine}-${width}-${scheme}.png`), clip: { x: b.x, y: b.y, width: b.width, height: b.height + 40 } });
        }
        await ctx.close();
      }
    }
  }
  // A window made wider and narrower again, in steps.
  for (const sidebar of [true, false]) {
    const ctx = await browser.newContext({ viewport: { width: 1100, height: 900 }, colorScheme: 'dark', reducedMotion: 'reduce' });
    const page = await open(ctx, sidebar);
    const steps = [];
    for (let w = 1110; w <= 1640; w += 10) steps.push(w);
    for (let w = 1630; w >= 1100; w -= 10) steps.push(w);
    let bad = 0;
    let late = 0;
    for (const width of steps) {
      await page.setViewportSize({ width, height: 900 });
      await page.waitForTimeout(120);
      // The strip follows the window's new width in the browser's next frame, which a busy machine draws late (up to 412 ms seen in WebKit):
      // what is wrong gets 2 s to mend itself, and fails when it stays.
      let m = await page.evaluate(MEASURE);
      const since = Date.now();
      while (m.problems.length && Date.now() - since < 2000) { await page.waitForTimeout(50); m = await page.evaluate(MEASURE); late = Math.max(late, Date.now() - since); }
      if (m.problems.length) bad += 1;
      report(`${engine} sweep ${width} sidebar ${sidebar ? 'open' : 'closed'}`, m, true);
    }
    console.log(`${engine} sweep sidebar ${sidebar ? 'open' : 'closed'}: ${steps.length} widths, ${bad} with problems${late ? `, the slowest settled after ${late} ms` : ''}`);
    await ctx.close();
  }
} finally {
  await browser.close();
  await server.close();
}
if (failures.length) { console.log(`${failures.length} failed`); process.exit(1); }
console.log('tab names: all ok');

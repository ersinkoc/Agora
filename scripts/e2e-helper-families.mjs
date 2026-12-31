// Real Explorer, production styles and a disposable virtual page: no product sample or application file is changed.
// PW_DIR=<playwright-core parent> CHROME=<executable> AGORA_SCREENSHOTS=<output> node scripts/e2e-helper-families.mjs
// Project, machine and tiles at 1440/390/320 px, plus desktop Table, Turkish, light/dark. Checks family order, drawn indentation,
// live branch lines, folding without hiding a waiting descendant, phone focus, and table target retention.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { launch } from './e2e-engine.mjs';
import { createServer } from './vite-server.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const requireWeb = createRequire(join(web, 'package.json'));
const react = (await import(pathToFileURL(requireWeb.resolve('@vitejs/plugin-react')).href)).default;
const tailwind = (await import(pathToFileURL(requireWeb.resolve('@tailwindcss/vite')).href)).default;
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });
const virtual = `
import { createElement as h } from 'react';
import { createRoot } from 'react-dom/client';
import { Explorer } from '/src/components/Explorer.tsx';
import { chooseListView, sortTable } from '/src/net/listView.ts';
import { unfoldAll } from '/src/net/foldedGroups.ts';
import { toggleHelperFold } from '/src/net/helperFolds.ts';
import { setLanguage, languageReady } from '/src/i18n.ts';
import { initTheme } from '/src/themes/store.ts';
import '/src/design/app.css';
import '/src/shell/shell.css';
import '/src/phone/phone.css';
setLanguage('tr'); await languageReady(); initTheme();
const params = new URLSearchParams(location.search);
const scene = params.get('scene'), phone = innerWidth < 600;
let by = scene === 'machine' ? 'machine' : 'project';
const now = Date.now();
const base = { machine: 'Laptop', machineId: 'laptop', project: 'Mağaza', projectId: 'p-shop', workspace: '/work/shop', branch: 'main', preview: '', accent: 'var(--agent-teal)', kind: 'codex', state: 'idle', since: now - 90000 };
let fleet = [
  { ...base, id: 'laptop/captain', name: 'Kaptan', kind: 'claude', state: 'working' },
  { ...base, id: 'laptop/design', name: 'Tasarımcı', state: 'working', parentId: 'laptop/captain', parentName: 'Kaptan' },
  { ...base, id: 'laptop/tests', name: 'Testçi', state: 'needs-you', parentId: 'laptop/design', parentName: 'Tasarımcı' },
  { ...base, id: 'laptop/docs', name: 'Yazar', state: 'idle', parentId: 'laptop/captain', parentName: 'Kaptan' },
  { ...base, machine: 'Build', machineId: 'build', id: 'build/check', name: 'Linux kontrolü', state: 'working', parentId: 'laptop/captain', parentName: 'Kaptan', workspace: '/build/shop' },
  { ...base, id: 'laptop/work', name: 'Bağımsız çalışma', state: 'working' },
  { ...base, id: 'laptop/other', name: 'Belgeler', project: 'Kılavuz', projectId: 'p-docs', workspace: '/work/docs' },
];
if (scene === 'cpu') fleet = fleet.map((a, i) => ({ ...a, resources: { cpuPermille: [50, 700, 900, 100, 600, 800, 0][i], memoryBytes: 1024, memoryPeakBytes: 1024, processes: 1, outliving: 0, children: [], atMs: now } }));
const machines = [{ id: 'laptop', name: 'Laptop', os: 'windows', online: true, agentsRunning: 6, lastSeenMs: now }, { id: 'build', name: 'Build', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: now }];
const noop = () => {};
const mount = createRoot(document.getElementById('root'));
const draw = () => mount.render(h('div', { id: 'list', className: (phone ? 'phone-agents' : 'shell-side') + ' bg-surface-1 text-ink', style: { width: phone ? '100%' : scene === 'tiles' || scene === 'table' || scene === 'cpu' ? '960px' : '420px', height: '100dvh', display: 'flex', flexDirection: 'column' } }, h(Explorer, { embedded: true, sheet: phone, by, onBy: noop, fleet, machines, spread: new Map(), open: [], current: '', projects: [], project: '', onProject: noop, onToggle: noop, onCollapse: noop, onDismiss: noop })));
chooseListView(scene === 'cpu' ? 'table' : scene === 'tiles' || scene === 'table' ? scene : 'card');
if (scene === 'table' || scene === 'cpu') sortTable('agent');
if (scene === 'cpu') { toggleHelperFold('laptop/captain'); sortTable('cpu'); }
draw();
window.__helpers = {
  state: () => { by = 'state'; draw(); },
  resume: () => { fleet = fleet.map(a => a.id === 'laptop/tests' ? { ...a, state: 'working' } : a); draw(); },
  table: () => { unfoldAll(); chooseListView('table'); fleet = fleet.filter(a => a.id === 'laptop/captain' || a.id === 'laptop/work').map(a => ({ ...a, name: a.id === 'laptop/captain' ? 'A Kaptan' : 'Z Bağımsız çalışma' })); draw(); },
  arrive: () => { fleet = [...fleet, { ...base, id: 'laptop/new', name: 'Yeni yardımcı', parentId: 'laptop/captain', parentName: 'Kaptan' }]; draw(); },
};
window.__ready = true;
`;
const server = await createServer({ root: web, configFile: false, logLevel: 'error', server: { port: 0, host: '127.0.0.1' }, plugins: [react(), tailwind(), {
  name: 'helper-families-page', resolveId: id => id === 'virtual:helper-families' ? '\0virtual:helper-families' : undefined,
  load: id => id === '\0virtual:helper-families' ? virtual : undefined,
  configureServer(s) { s.middlewares.use('/__helper-families.html', async (req, res) => {
    const html = await s.transformIndexHtml('/__helper-families.html', '<!doctype html><html lang="tr"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"></head><body style="margin:0"><div id="root"></div><script type="module">import "virtual:helper-families";</script></body></html>');
    res.setHeader('content-type', 'text/html'); res.end(html);
  }); },
}] });
let browser;
let checks = 0;
const images = [], errors = [];
try {
  await server.listen();
  const url = `http://127.0.0.1:${server.httpServer.address().port}/__helper-families.html`;
  browser = await launch(pw, { executablePath: process.env.CHROME, args: ['--no-sandbox'] });
  const columnFocus = process.env.HELPER_SCREEN_FOCUS === 'v14';
  const focused = columnFocus || process.env.HELPER_SCREEN_FOCUS === 'v10';
  const cases = columnFocus ? [{ width: 1440, scene: 'table' }, { width: 1440, scene: 'cpu' }]
    : focused ? [{ width: 1440, scene: 'project' }, { width: 1440, scene: 'table' }]
    : [1440, 390, 320].flatMap(width => ['project', 'machine', 'tiles'].map(scene => ({ width, scene }))).concat([{ width: 1440, scene: 'table' }, { width: 1440, scene: 'cpu' }]);
  for (const { width, scene } of cases) for (const scheme of ['light', 'dark']) {
    const phone = width < 600;
    const ctx = await browser.newContext({ viewport: { width, height: 900 }, colorScheme: scheme, reducedMotion: 'reduce', isMobile: phone, hasTouch: phone });
    try {
      await ctx.addInitScript(s => { localStorage.setItem('agora.theme', s); }, scheme);
      const page = await ctx.newPage();
      page.setDefaultTimeout(10000);
      page.on('pageerror', e => errors.push(String(e)));
      await page.goto(`${url}?scene=${scene}`);
      await page.waitForSelector('[data-agent-row="laptop/tests"]');
      await page.evaluate(() => document.fonts.ready);
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      assert.equal(await page.evaluate(() => document.documentElement.lang), 'tr'); checks++;
      const rows = page.locator('[data-agent-row]');
      const ids = await rows.evaluateAll(es => es.map(e => e.dataset.agentRow));
      if (scene === 'cpu') {
        const high = ['laptop/tests', 'laptop/work', 'laptop/design', 'build/check', 'laptop/docs', 'laptop/captain', 'laptop/other'];
        assert.deepEqual(ids, high); checks++;
        assert.equal(await page.locator('[data-helper], [data-helper-toggle], [data-helper-summary], .helper-stem, .helper-continuation').count(), 0); checks++;
        assert.ok(await page.locator('[data-agent-row="laptop/design"]').locator('xpath=ancestor::li[1]').textContent().then(text => text.includes('Kaptan'))); checks++;
        if (shots) { const name = `helper-families-cpu-${width}-${scheme}.png`; await page.screenshot({ path: join(shots, name) }); images.push(name); }
        await page.locator('[data-sort="cpu"]').click();
        assert.deepEqual(await rows.evaluateAll(es => es.map(e => e.dataset.agentRow)), [...high].reverse()); checks++;
        assert.equal(errors.length, 0, errors.join('\n'));
        console.log(`ok cpu ${width} ${scheme}`);
        continue;
      }
      const at = ids.indexOf('laptop/captain');
      if (scene === 'table') {
        assert.deepEqual(new Set(ids.slice(at, at + 5)), new Set(['laptop/captain', 'laptop/design', 'laptop/tests', 'laptop/docs', 'build/check']));
        assert.ok(ids.indexOf('laptop/design') < ids.indexOf('laptop/tests')); checks += 2;
      } else {
      assert.deepEqual(ids.slice(at, at + 4), ['laptop/captain', 'laptop/design', 'laptop/tests', 'laptop/docs']); checks++;
      if (scene !== 'machine') { assert.equal(ids[at + 4], 'build/check'); checks++; }
      else { assert.equal(await page.locator('[data-agent-row="build/check"]').locator('xpath=ancestor::li[1]').getAttribute('data-helper'), null); checks++; }
      }
      const geometry = await page.locator('[data-agent-row="laptop/captain"]').evaluate(el => {
        const helper = document.querySelector('[data-agent-row="laptop/design"]');
        const grandchild = document.querySelector('[data-agent-row="laptop/tests"]');
        const branch = getComputedStyle(helper.closest('li').querySelector(':scope > .group'), '::after');
        const anchor = row => (row.querySelector('[data-agent-name]') ?? row).getBoundingClientRect().left;
        return { starter: anchor(el), helper: anchor(helper), grandchild: anchor(grandchild), line: branch.content !== 'none' && parseFloat(branch.borderTopWidth) > 0, wide: document.documentElement.scrollWidth > innerWidth };
      });
      assert.ok(geometry.helper > geometry.starter && geometry.grandchild > geometry.helper, JSON.stringify(geometry)); assert.ok(geometry.line, JSON.stringify(geometry)); assert.equal(geometry.wide, false); checks += 3;
      const segments = await page.locator('.helper-row[data-helper-next]').evaluateAll(es => es.map(el => {
        const line = getComputedStyle(el, '::before'), list = getComputedStyle(el.parentElement);
        const alpha = line.borderInlineStartColor.match(/\/\s*([\d.]+)\s*\)$/)?.[1];
        return { id: el.dataset.agentEntry, row: el.getBoundingClientRect().height, gap: parseFloat(list.rowGap) || 0,
          height: parseFloat(line.height), top: parseFloat(line.top), layer: Number(line.zIndex), alpha: alpha === undefined ? 1 : Number(alpha) };
      }));
      assert.ok(segments.length > 0);
      for (const segment of segments) {
        assert.ok(Math.abs(segment.height - segment.row - segment.gap) < 1, JSON.stringify(segment));
        assert.equal(segment.top, 0, JSON.stringify(segment)); assert.ok(segment.layer > 0, JSON.stringify(segment));
        assert.equal(segment.alpha, 1, JSON.stringify(segment)); checks += 4;
      }
      const footer = await page.locator('[data-helper-toggle="laptop/captain"]').boundingBox();
      const starterBox = await page.locator('[data-agent-row="laptop/captain"]').boundingBox();
      const ordinaryBox = await page.locator('[data-agent-row="laptop/work"]').boundingBox();
      assert.ok(Math.abs(starterBox.x - ordinaryBox.x) < 1); assert.ok(footer.y >= starterBox.y + starterBox.height - .5); checks += 2;
      if (scene === 'tiles') {
        const family = page.locator('[data-helper-family="laptop/captain"]');
        const box = await family.boundingBox(), listBox = await family.locator('xpath=..').boundingBox();
        assert.ok(Math.abs(box.width - listBox.width) < 1); assert.ok(ordinaryBox.y >= box.y + box.height - .5); checks += 2;
      }
      if (phone) {
        const bounds = await rows.evaluateAll(es => es.map(el => {
          const entry = el.closest('li'), more = entry.querySelector('[data-agent-more]'), rename = entry.querySelector('[data-agent-rename]');
          const button = more.getBoundingClientRect(), clashes = [];
          // A tile's tools share the card, above its name. Judge painted text against the tools, rather than the card's border.
          const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
          for (let text; (text = walker.nextNode());) {
            if (!text.textContent.trim()) continue;
            let hidden = false, left = -Infinity, top = -Infinity, right = Infinity, bottom = Infinity;
            for (let parent = text.parentElement; parent && parent !== el.parentElement; parent = parent.parentElement) {
              const style = getComputedStyle(parent), box = parent.getBoundingClientRect();
              if (style.display === 'none' || style.visibility !== 'visible' || style.clipPath !== 'none' || style.clip !== 'auto') { hidden = true; break; }
              if (['hidden', 'clip', 'auto', 'scroll'].includes(style.overflowX)) { left = Math.max(left, box.left); right = Math.min(right, box.right); }
              if (['hidden', 'clip', 'auto', 'scroll'].includes(style.overflowY)) { top = Math.max(top, box.top); bottom = Math.min(bottom, box.bottom); }
            }
            if (hidden) continue;
            const range = document.createRange(); range.selectNodeContents(text);
            for (const rect of range.getClientRects()) {
              const painted = { left: Math.max(rect.left, left), top: Math.max(rect.top, top), right: Math.min(rect.right, right), bottom: Math.min(rect.bottom, bottom) };
              if (Math.min(painted.right, button.right) - Math.max(painted.left, button.left) > .5 && Math.min(painted.bottom, button.bottom) - Math.max(painted.top, button.top) > .5) clashes.push({ text: text.textContent.trim(), ...painted });
            }
          }
          const card = el.getBoundingClientRect(), avatar = el.querySelector('.state-ring, .kit-avatar')?.getBoundingClientRect();
          if (avatar && Math.min(avatar.right, button.right) - Math.max(avatar.left, button.left) > .5 && Math.min(avatar.bottom, button.bottom) - Math.max(avatar.top, button.top) > .5) clashes.push({ avatar: true });
          return { id: el.dataset.agentRow, clashes, inside: button.left >= card.left - .5 && button.right <= card.right + .5, width: button.width, height: button.height, renameHidden: getComputedStyle(rename).display === 'none', title: el.title };
        }));
        for (const bound of bounds) { assert.deepEqual(bound.clashes, [], JSON.stringify(bound)); assert.ok(bound.inside, JSON.stringify(bound)); assert.ok(bound.width >= 44 && bound.height >= 44, JSON.stringify(bound)); assert.ok(bound.renameHidden, JSON.stringify(bound)); checks += 4; }
        const toggle = await page.locator('[data-helper-toggle="laptop/captain"]').boundingBox();
        assert.ok(toggle.width >= 44 && toggle.height >= 44, JSON.stringify(toggle)); checks++;
        assert.ok(bounds.find(b => b.id === 'laptop/design').title.includes('Kaptan')); checks++;
      }
      const parentNote = page.locator('[data-agent-row="laptop/design"] [data-agent-parent]');
      if (await parentNote.count()) { assert.equal(await parentNote.evaluate(el => getComputedStyle(el).display), 'none'); checks++; }
      assert.ok(await page.locator('[data-agent-row="laptop/design"] [data-helper-started-by]').textContent()); checks++;
      const name = `helper-families-${scene}-${width}-${scheme}.png`;
      if (shots) { await page.screenshot({ path: join(shots, name) }); images.push(name); }
      assert.equal(await page.locator('[data-helper-toggle="laptop/captain"] .helper-waiting').count(), 0); checks++;
      await page.locator('[data-helper-toggle="laptop/captain"]').click();
      assert.equal(await page.locator('[data-agent-row="laptop/design"]').count(), 0);
      assert.equal(await page.locator('[data-agent-row="laptop/tests"]').count(), 1); checks += 2;
      assert.equal(await page.locator('[data-helper-toggle="laptop/captain"] .helper-waiting').count(), 1); checks++;
      if (focused && scene === 'project' && shots) {
        const foldedName = `helper-families-${scene}-${width}-${scheme}-folded.png`;
        await page.screenshot({ path: join(shots, foldedName) }); images.push(foldedName);
      }
      await page.locator('[data-helper-toggle="laptop/captain"]').click();
      if (phone) {
        await page.evaluate(() => window.__helpers.state());
        await page.locator('[data-agent-more="laptop/tests"]').click();
        const close = page.locator('[data-agent-sheet] [data-agent-less]');
        await close.focus();
        await page.evaluate(() => window.__helpers.resume());
        assert.ok(await close.evaluate(el => el === document.activeElement)); checks++;
        await page.keyboard.press('Escape');
        await page.waitForSelector('[data-agent-sheet]', { state: 'detached' }); checks++;
      } else {
        await page.evaluate(() => window.__helpers.table());
        await page.locator('[data-sort="state"]').click();
        await page.locator('[data-sort="agent"]').click();
        const before = await rows.evaluateAll(es => es.map(e => e.dataset.agentRow));
        await page.locator('[data-agent-row="laptop/work"]').hover();
        await page.evaluate(() => window.__helpers.arrive());
        await page.waitForSelector('[data-agent-row="laptop/new"]');
        assert.deepEqual(await rows.evaluateAll(es => es.map(e => e.dataset.agentRow)), [...before, 'laptop/new']); checks++;
        await page.mouse.move(1400, 890);
        await page.waitForFunction(() => { const ids = [...document.querySelectorAll('[data-agent-row]')].map(e => e.dataset.agentRow); return ids[ids.indexOf('laptop/captain') + 1] === 'laptop/new'; }); checks++;
      }
      assert.equal(errors.length, 0, errors.join('\n'));
      console.log(`ok ${scene} ${width} ${scheme}`);
    } finally { await ctx.close(); }
  }
  const result = { checks, images, pageErrors: errors };
  if (shots) writeFileSync(join(shots, 'results.json'), JSON.stringify(result, null, 2) + '\n');
  console.log(JSON.stringify(result));
} finally { await browser?.close(); await server.close(); }

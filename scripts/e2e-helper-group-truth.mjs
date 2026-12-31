// Real Explorer, Turkish production styles, state/project at desktop/phone widths in both themes.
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
import { chooseListView } from '/src/net/listView.ts';
import { setLanguage, languageReady } from '/src/i18n.ts';
import { initTheme } from '/src/themes/store.ts';
import '/src/design/app.css';
import '/src/shell/shell.css';
import '/src/phone/phone.css';
setLanguage('tr'); await languageReady(); initTheme(); chooseListView('card');
const by = new URLSearchParams(location.search).get('by'), phone = innerWidth < 600, now = Date.now();
const base = { machine: 'Laptop', machineId: 'laptop', project: 'Proje A', projectId: 'project-a', workspace: '/a', branch: 'main', preview: '', accent: 'var(--agent-teal)', kind: 'claude', state: 'idle' };
const starter = { ...base, id: 'laptop/starter', name: 'Başlatan' };
const helper = { ...base, id: 'laptop/helper', name: 'Çalışan yardımcı', state: 'working', kind: 'codex', project: 'Proje B', projectId: 'project-b', workspace: '/b', parentId: starter.id, parentName: starter.name };
const fleet = [starter, helper, { ...helper, id: 'laptop/waiting', name: 'Yanıt bekleyen', state: 'needs-you' }, { ...base, id: 'laptop/other', name: 'Bağımsız çalışma', state: 'working' }];
const machines = [{ id: 'laptop', name: 'Laptop', os: 'windows', online: true, agentsRunning: fleet.length, lastSeenMs: now }];
const noop = () => {};
createRoot(document.getElementById('root')).render(h('div', { className: (phone ? 'phone-agents' : 'shell-side') + ' bg-surface-1 text-ink', style: { width: phone ? '100%' : '420px', height: '100dvh', display: 'flex', flexDirection: 'column' } }, h(Explorer, { embedded: true, sheet: phone, by, onBy: noop, fleet, machines, spread: new Map(), open: [], current: '', projects: [], project: '', onProject: noop, onToggle: noop, onCollapse: noop, onDismiss: noop })));
`;
const server = await createServer({ root: web, configFile: false, logLevel: 'error', server: { port: 0, host: '127.0.0.1' }, plugins: [react(), tailwind(), {
  name: 'helper-group-truth-page', resolveId: id => id === 'virtual:helper-group-truth' ? '\0virtual:helper-group-truth' : undefined,
  load: id => id === '\0virtual:helper-group-truth' ? virtual : undefined,
  configureServer(s) { s.middlewares.use('/__helper-group-truth.html', async (req, res) => {
    const html = await s.transformIndexHtml('/__helper-group-truth.html', '<!doctype html><html lang="tr"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"></head><body style="margin:0"><div id="root"></div><script type="module">import "virtual:helper-group-truth";</script></body></html>');
    res.setHeader('content-type', 'text/html'); res.end(html);
  }); },
}] });
let browser;
let checks = 0;
const images = [], errors = [];
try {
  await server.listen();
  const url = `http://127.0.0.1:${server.httpServer.address().port}/__helper-group-truth.html`;
  browser = await launch(pw, { executablePath: process.env.CHROME, args: ['--no-sandbox'] });
  for (const width of [1440, 390]) for (const by of ['state', 'project']) for (const scheme of ['light', 'dark']) {
    const phone = width < 600;
    const ctx = await browser.newContext({ viewport: { width, height: 900 }, colorScheme: scheme, reducedMotion: 'reduce', isMobile: phone, hasTouch: phone });
    try {
      await ctx.addInitScript(s => { localStorage.setItem('agora.theme', s); }, scheme);
      const page = await ctx.newPage();
      page.setDefaultTimeout(10000);
      page.on('pageerror', e => errors.push(String(e)));
      await page.goto(`${url}?by=${by}`);
      await page.waitForSelector('[data-agent-row="laptop/helper"]');
      await page.evaluate(() => document.fonts.ready);
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      assert.equal(await page.evaluate(() => document.documentElement.lang), 'tr'); checks++;
      const rows = page.locator('[data-agent-row]');
      const actual = await rows.evaluateAll(es => es.map(el => ({ id: el.dataset.agentRow,
        group: el.closest('[data-project-row]')?.getAttribute('data-project-row') ?? el.closest('[data-group]')?.getAttribute('data-group') })));
      assert.equal(actual.length, 4); assert.equal(new Set(actual.map(a => a.id)).size, 4); checks += 2;
      const expected = by === 'state' ? ['idle', 'working', 'needs-you', 'working'] : ['project-a', 'project-b', 'project-b', 'project-a'];
      for (const [i, id] of ['laptop/starter', 'laptop/helper', 'laptop/waiting', 'laptop/other'].entries()) {
        assert.equal(actual.find(a => a.id === id)?.group, expected[i], JSON.stringify(actual)); checks++;
      }
      assert.equal(await page.locator('[data-helper], [data-helper-toggle], [data-helper-summary]').count(), 0); checks++;
      for (const id of ['laptop/helper', 'laptop/waiting']) {
        const note = page.locator(`[data-agent-row="${id}"] [data-agent-parent]`);
        assert.ok((await note.textContent()).includes('Başlatan')); assert.notEqual(await note.evaluate(el => getComputedStyle(el).display), 'none'); checks += 2;
      }
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth), false); checks++;
      if (phone) for (const box of await page.locator('[data-agent-more]').evaluateAll(es => es.map(el => ({ width: el.getBoundingClientRect().width, height: el.getBoundingClientRect().height })))) {
        assert.ok(box.width >= 44 && box.height >= 44, JSON.stringify(box)); checks++;
      }
      if (shots) { const name = `helper-groups-${by}-${width}-${scheme}.png`; await page.screenshot({ path: join(shots, name) }); images.push(name); }
      const toggleHandle = await page.locator('[data-agent-row="laptop/starter"]').evaluateHandle(el => el.closest('section')?.querySelector('.ide-group__head [aria-expanded]'));
      const toggle = toggleHandle.asElement();
      assert.ok(toggle); checks++;
      await toggle.click();
      await page.waitForSelector('[data-agent-row="laptop/starter"]', { state: 'detached' });
      assert.equal(await page.locator('[data-agent-row="laptop/helper"]').count(), 1);
      assert.equal(await page.locator('[data-agent-row="laptop/waiting"]').count(), 1); checks += 2;
      await toggle.click();
      await page.waitForSelector('[data-agent-row="laptop/starter"]'); checks++;
      await toggleHandle.dispose();
      assert.equal(errors.length, 0, errors.join('\n'));
      console.log(`ok ${by} ${width} ${scheme}`);
    } finally { await ctx.close(); }
  }
  const result = { checks, images, pageErrors: errors };
  if (shots) writeFileSync(join(shots, 'results.json'), JSON.stringify(result, null, 2) + '\n');
  console.log(JSON.stringify(result));
} finally { await browser?.close(); await server.close(); }

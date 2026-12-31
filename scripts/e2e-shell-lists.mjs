// The second area's lists keep each row's own height, however many rows they hold (t-18300). Real rows, production styles, a disposable page.
// PW_DIR=<playwright-core parent> CHROME=<executable> [E2E_ENGINE=webkit] node scripts/e2e-shell-lists.mjs
// Five and fifty rows, with one line of words and with two, at 1440 and 390 px, with the text at 100 and 200 %: no words stand outside
// their row, a row among fifty is as high as one among five, and the list scrolls to its last row.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { launch } from './e2e-engine.mjs';
import { createServer } from './vite-server.mjs';

const web = join(fileURLToPath(new URL('..', import.meta.url)), 'apps/web');
const requireWeb = createRequire(join(web, 'package.json'));
const react = (await import(pathToFileURL(requireWeb.resolve('@vitejs/plugin-react')).href)).default;
const tailwind = (await import(pathToFileURL(requireWeb.resolve('@tailwindcss/vite')).href)).default;
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const virtual = `
import { createElement as h } from 'react';
import { createRoot } from 'react-dom/client';
import { ListRow } from '/src/components/kit/Card.tsx';
import { initTheme } from '/src/themes/store.ts';
import '/src/design/app.css';
import '/src/shell/shell.css';
initTheme();
const two = (i) => ({ label: h('span', { className: 'shell-two' }, h('b', null, 'machine-' + i), h('span', null, '10 agents')) });
const shapes = { two, sub: (i) => ({ label: 'Project ' + i, sub: '3 tasks, 1 doing' }), one: (i) => ({ label: 'Project ' + i }) };
createRoot(document.getElementById('root')).render(Object.entries(shapes).flatMap(([name, of]) => [5, 50].map((n) =>
  h('div', { key: name + n, className: 'shell-side bg-surface-1 text-ink', style: { height: '100dvh', display: 'flex', flexDirection: 'column' } },
    h('div', { className: 'shell-list', 'data-shape': name, 'data-rows': n }, Array.from({ length: n }, (_, i) => h(ListRow, { key: i, onClick: () => {}, ...of(i) })))))));
window.__ready = true;
`;
const PAGE = '/__shell-lists.html', ID = '\0virtual:shell-lists';
const server = await createServer({ root: web, configFile: false, logLevel: 'error', server: { port: 0, host: '127.0.0.1' }, plugins: [react(), tailwind(), {
  name: 'shell-lists-page', resolveId: id => id === 'virtual:shell-lists' ? ID : undefined, load: id => id === ID ? virtual : undefined,
  configureServer(s) { s.middlewares.use(PAGE, async (_req, res) => {
    const html = await s.transformIndexHtml(PAGE, '<!doctype html><html lang="en"><head><meta charset="utf-8"></head><body style="margin:0;overflow:auto"><div id="root"></div><script type="module" src="/@id/__x00__virtual:shell-lists"></script></body></html>');
    res.setHeader('content-type', 'text/html'); res.end(html);
  }); },
}] });
let browser, checks = 0;
const failed = [];
const check = (ok, words) => { checks++; if (!ok) failed.push(words); console.log(ok ? 'ok  ' : 'FAIL', words); };
try {
  await server.listen();
  browser = await launch(pw, { executablePath: process.env.CHROME, args: ['--no-sandbox'] });
  for (const [width, height] of [[1440, 900], [390, 844]]) for (const text of [100, 200]) {
    const page = await (await browser.newContext({ viewport: { width, height } })).newPage();
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}${PAGE}`);
    await page.waitForFunction(() => window.__ready && document.querySelectorAll('.shell-list').length === 6);
    await page.evaluate((t) => { document.documentElement.style.fontSize = `${t}%`; return document.fonts.ready; }, text);
    const lists = await page.evaluate(() => [...document.querySelectorAll('.shell-list')].map((list) => {
      const rows = [...list.children].map((row) => {
        const box = row.getBoundingClientRect(), words = document.createRange(); words.selectNodeContents(row);
        const lines = [...words.getClientRects()].filter((r) => r.height);
        return { high: box.height, out: Math.max(box.top - Math.min(...lines.map((r) => r.top)), Math.max(...lines.map((r) => r.bottom)) - box.bottom) };
      });
      list.scrollTop = list.scrollHeight;
      return { shape: list.dataset.shape, n: rows.length, high: Math.round(rows[1].high), out: Math.max(...rows.map((r) => r.out)), scrolls: list.scrollHeight > list.clientHeight + 1,
        end: list.lastElementChild.getBoundingClientRect().bottom <= list.getBoundingClientRect().bottom + 1 };
    }));
    for (const shape of ['two', 'sub', 'one']) {
      const [few, many] = [5, 50].map((n) => lists.find((l) => l.shape === shape && l.n === n));
      check(many.out <= 1 && few.out <= 1, `${width} px, text ${text} %, ${shape}: no words outside their row (${Math.max(0, Math.round(many.out))} px)`);
      check(many.high === few.high && many.scrolls && many.end, `${width} px, text ${text} %, ${shape}: a row among fifty is ${many.high} px, among five ${few.high} px, and the list scrolls to its last`);
    }
    await page.context().close();
  }
} finally { await browser?.close(); await server.close(); }
assert.deepEqual(failed, []);
console.log(`PASS: ${checks} checks`);

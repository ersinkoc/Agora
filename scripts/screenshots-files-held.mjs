// t-4158: the file browser marks a file another agent of the project holds (a mesh lease) with a lock at the end of its row, its tooltip
// and name saying who holds it and until when. Renders the real FilesView with the demo workspace through the web app's own Vite (no
// hub), opens src/, checks in Chromium that src/session.rs has the lock with its words and that no other row has one, then writes
// docs/ux/screens/files-held-{dark,light}.png. Exit 1 on a failed check.
//   cd apps/web && npm ci
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-files-held.mjs [--check-only]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const out = fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const checkOnly = process.argv.includes('--check-only');
const requireWeb = createRequire(join(web, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')).href);
const react = (await import(pathToFileURL(requireWeb.resolve('@vitejs/plugin-react')).href)).default;
const tailwind = (await import(pathToFileURL(requireWeb.resolve('@tailwindcss/vite')).href)).default;
const { chromium } = createRequire(join(process.env.PW_DIR, 'x.js'))('playwright-core');
const virtual = `
import { createElement as h } from 'react';
import { createRoot } from 'react-dom/client';
import { FilesView } from '/src/components/FilesView.tsx';
import { demoFiles } from '/src/demoWorkspace.ts';
import '/src/design/app.css';
import { initTheme } from '/src/themes/store.ts';
initTheme();
// 14:05 today, so the words are the same on every run.
const until = new Date(); until.setHours(14, 5, 0, 0);
const held = [{ path: 'src/session.rs', holder: 'claude · teal', untilMs: until.getTime() }];
document.body.style.margin = '0';
createRoot(document.getElementById('root')).render(h('div', { className: 'bg-surface-1', style: { height: '100vh' } },
  h(FilesView, { files: demoFiles, held })));
window.__ready = true;
`;
const server = await createServer({ root: web, configFile: false, logLevel: 'error', server: { port: 0, host: '127.0.0.1', watch: null, fs: { allow: [join(web, '../..')] } },
  plugins: [react(), tailwind(), { name: 'held', resolveId: (id) => (id === 'virtual:held' ? '\0virtual:held' : undefined), load: (id) => (id === '\0virtual:held' ? virtual : undefined),
    configureServer(s) { s.middlewares.use('/__held.html', async (req, res) => { const html = await s.transformIndexHtml('/__held.html', '<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"></head><body><div id="root"></div><script type="module">import "virtual:held";</script></body></html>'); res.setHeader('content-type', 'text/html'); res.end(html); }); } }] });
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/__held.html`;
const browser = await chromium.launch({ executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox', '--font-render-hinting=none'] });
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
try {
  for (const theme of ['dark', 'light']) {
    const ctx = await browser.newContext({ viewport: { width: 1100, height: 560 }, colorScheme: theme, reducedMotion: 'reduce' });
    const page = await ctx.newPage(); page.on('pageerror', (e) => { console.log('ERR', e.message); failed++; });
    await page.goto(base); await page.waitForFunction(() => window.__ready === true, null, { timeout: 30000 });
    await page.locator('[role="treeitem"][data-path="src"]').click();
    const row = page.locator('[role="treeitem"][data-path="src/session.rs"]');
    await row.waitFor({ timeout: 10000 });
    const lock = row.locator('[role="img"]');
    const label = (await lock.getAttribute('aria-label')) ?? '';
    check(/^claude · teal holds it until \d{1,2}[:.]05/.test(label), `${theme}: the lock on src/session.rs says "${label}"`);
    check((await lock.getAttribute('title')) === label, `${theme}: its tooltip says the same`);
    check((await page.locator('[role="treeitem"] [role="img"]').count()) === 1, `${theme}: no other row has a lock`);
    if (!checkOnly) await page.screenshot({ path: `${out}/files-held-${theme}.png`, animations: 'disabled' });
    await ctx.close();
  }
} finally { await browser.close(); await server.close(); }
console.log(failed ? `FAIL ${failed}` : 'PASS');
process.exit(failed ? 1 : 0);

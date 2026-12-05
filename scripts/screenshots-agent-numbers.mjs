// Each agent's number after its name (t-2346): the real left list (grouped by project) and the Fleet console side by side, through the
// web app's own Vite (no hub), with agents whose ids are as machines give them, two of them sharing a number on two machines. Checks
// that every numbered agent shows its number after its name ("mac #40" on the clash), with the full id in its tooltip, that the search
// finds "#113", that the text uses no other internal words and that nothing scrolls sideways; writes
// docs/ux/screens/agent-numbers-{dark,light}.png (1280 px) and agent-numbers-{dark,light}-narrow.png (900 px). Exit 1 on a failed check.
//   cd apps/web && npm ci
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/screenshots-agent-numbers.mjs [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const out = process.argv[2] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const requireWeb = createRequire(join(web, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')).href);
const react = (await import(pathToFileURL(requireWeb.resolve('@vitejs/plugin-react')).href)).default;
const tailwind = (await import(pathToFileURL(requireWeb.resolve('@tailwindcss/vite')).href)).default;
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');

const virtual = `
import { createElement as h } from 'react';
import { createRoot } from 'react-dom/client';
import { Explorer } from '/src/components/Explorer.tsx';
import { FleetConsole } from '/src/components/FleetConsole.tsx';
import '/src/design/app.css';
import { initTheme } from '/src/themes/store.ts';
import { setLanguage } from '/src/i18n.ts';
initTheme();
setLanguage(new URLSearchParams(location.search).get('lang') || 'en');
try { localStorage.setItem('agora.attention.mode', 'off'); } catch {}
const now = Date.now();
const agent = (node, machine, local, name, kind, accent, extra = {}) => ({ id: node + '/' + local, name, kind, accent: 'var(--agent-' + accent + ')', machine, machineId: node,
  workspace: '/home/dev/agora', project: 'agora', projectId: 'id:agora', state: 'working', preview: '', startedMs: now - 3_600_000, since: now - 600_000, ...extra });
const fleet = [
  agent('blackview', 'blackview', 'agent-113', 'claude · amber', 'claude', 'amber', { state: 'needs-you', preview: '> Allow editing src/auth.rs?' }),
  agent('blackview', 'blackview', 'agent-40', 'codex · teal', 'codex', 'teal', { preview: 'Running 128 tests…', branch: 'fix/login' }),
  agent('mac', 'mac', 'agent-40', 'claude · sky', 'claude', 'sky', { preview: 'Editing src/session.rs…' }),
  agent('mac', 'mac', 'agent-59', 'claude · violet', 'claude', 'violet', { state: 'idle', workspace: '/Users/dev/docs', project: 'docs', projectId: 'id:docs' }),
  agent('gmktec', 'gmktec', 'agent-2', 'codex · mint', 'codex', 'mint', { workspace: '/home/dev/docs', project: 'docs', projectId: 'id:docs' }),
];
const machines = ['blackview', 'mac', 'gmktec'].map((id) => ({ id, name: id, os: 'linux', online: true, agentsRunning: 2, lastSeenMs: now }));
const approvals = [{ id: 'blackview/1', node: 'blackview', localId: '1', agentId: 'blackview/agent-113', agentName: 'claude · amber', action: 'Edit src/auth.rs', detail: '+12 −3', expiresAtMs: 0 }];
const noop = () => {};
document.body.style.margin = '0';
createRoot(document.getElementById('root')).render(h('div', { className: 'bg-surface-0 text-ink', style: { display: 'grid', gridTemplateColumns: '17rem 1fr', height: '100vh' } },
  h(Explorer, { by: 'project', onBy: noop, spread: new Map(), fleet, machines, open: [], current: undefined, projects: [], project: '', onProject: noop, onToggle: noop, onCollapse: noop, onDismiss: noop }),
  h('div', { className: 'min-w-0 overflow-auto' }, h(FleetConsole, { fleet, machines, approvals, link: 'live', now, onOpen: noop, onResolve: noop }))));
window.__ready = true;
`;
const server = await createServer({ root: web, configFile: false, logLevel: 'error', server: { port: 0, host: '127.0.0.1', fs: { allow: [join(web, '../..')] } },
  plugins: [react(), tailwind(), { name: 'numbers', resolveId: (id) => (id === 'virtual:numbers' ? '\0virtual:numbers' : undefined), load: (id) => (id === '\0virtual:numbers' ? virtual : undefined),
    configureServer(s) { s.middlewares.use('/__numbers.html', async (req, res) => { const html = await s.transformIndexHtml('/__numbers.html', '<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"></head><body><div id="root"></div><script type="module">import "virtual:numbers";</script></body></html>'); res.setHeader('content-type', 'text/html'); res.end(html); }); } }] });
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/__numbers.html`;
const browser = await chromium.launch({ executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox', '--font-render-hinting=none'] });
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const internal = /\b(grant|binding|mesh|node|hub|run id|checkout|workspace)\b/i;
try {
  for (const [width, suffix] of [[1280, ''], [900, '-narrow']]) for (const theme of ['dark', 'light']) {
    const ctx = await browser.newContext({ viewport: { width, height: 820 }, colorScheme: theme, reducedMotion: 'reduce', locale: 'en-US' });
    const page = await ctx.newPage();
    page.on('pageerror', (e) => { console.log('ERR', e.message); failed++; });
    await page.goto(base);
    await page.waitForFunction(() => window.__ready === true, null, { timeout: 30000 });
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(300);
    const what = `${theme}${suffix}`;
    const side = page.locator('[data-region="sidebar"]');
    const cards = await side.locator('[data-group] [data-agent-row]').evaluateAll((rows) => rows.map((r) => {
      const name = r.querySelector('[data-agent-name]');
      const mark = r.querySelector('[data-agent-number]');
      return [name?.textContent, mark?.querySelector('[aria-hidden]')?.textContent, mark?.getAttribute('title'), !!mark && name?.nextElementSibling === mark,
        !!mark && mark.getBoundingClientRect().right <= r.getBoundingClientRect().right + 0.5];
    }));
    const want = { 'claude · amber': ['#113', 'blackview/agent-113'], 'codex · teal': ['blackview #40', 'blackview/agent-40'], 'claude · sky': ['mac #40', 'mac/agent-40'],
      'claude · violet': ['#59', 'mac/agent-59'], 'codex · mint': ['#2', 'gmktec/agent-2'] };
    check(cards.length === 5 && cards.every(([name, text, full, after, inside]) => want[name]?.[0] === text && want[name]?.[1] === full && after && inside),
      `${what}: every list card has its number right after its name, in view, the full id in its tooltip (${JSON.stringify(cards)})`);
    const needs = await side.locator('[data-needs-you] [data-agent-number] [aria-hidden]').allTextContents();
    check(JSON.stringify(needs) === '["#113"]', `${what}: Needs you has the number too (${needs})`);
    const tiles = await page.locator('.tile [data-agent-number] [aria-hidden]').allTextContents();
    check(['#113', 'blackview #40', 'mac #40', '#59', '#2'].every((x) => tiles.includes(x)), `${what}: every Fleet tile has its number (${tiles})`);
    const asks = await page.locator('.fleet-ask [data-agent-number] [aria-hidden]').allTextContents();
    check(asks.includes('#113'), `${what}: the request card has its agent's number (${asks})`);
    const text = (await page.locator('#root').textContent()) ?? '';
    check(!internal.test(text), `${what}: no other internal words`);
    check(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${what}: nothing scrolls sideways`);
    const path = join(out, `agent-numbers-${theme}${suffix}.png`);
    await page.screenshot({ path });
    console.log(path);
    if (!suffix) {
      await side.locator('input[type=search]').fill('#113');
      const found = await side.locator('[data-agent-row]').evaluateAll((rows) => [...new Set(rows.map((r) => r.getAttribute('data-agent-row')))]);
      check(JSON.stringify(found) === '["blackview/agent-113"]', `${what}: the search finds "#113" (${found})`);
    }
    await ctx.close();
  }
} finally {
  await browser.close();
  await server.close();
}
if (failed) process.exit(1);

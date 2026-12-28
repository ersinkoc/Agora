// What a long conversation costs in the window (docs/design/performance.md, "The conversation's log"; t-16198): the real message view
// (`PromptBox`) with a made-up conversation, in a production build, without a hub or a node. Prints
// - the first drawing, and the elements in the log,
// - one more piece of an answer (what streaming does): the time to draw it and lay it out, p50/p95/max,
// - the same with every held entry drawn that "Show earlier" can draw in PAGES presses,
// - and how many elements of the log changed for one piece: a view that draws the whole log again shows here first.
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/perf-chat-log.mjs [entries=5000] [pieces=200] [pages=10]
// AGORA_PERF_TREE=<another checkout with node_modules and the generated files> measures that one, for a before and after.
// AGORA_PERF_READABLE=1 builds without shortening names, to read the stack of an error.
// AGORA_PERF_STEP=<file.mjs> is a step of its own: `export default async ({ page, stream, report }) => …`, run with the page open.
import { createServer } from 'node:http';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const [entries, pieces, pages] = [5000, 200, 10].map((d, i) => Number(process.argv[2 + i] ?? d));
const tree = resolve(process.env.AGORA_PERF_TREE ?? fileURLToPath(new URL('..', import.meta.url)));
const web = join(tree, 'apps/web');
const vite = await import(pathToFileURL(join(web, 'node_modules/vite/dist/node/index.js')).href);
const out = mkdtempSync(join(tmpdir(), 'agt-perf-chat-'));
const ENTRY = join(web, 'src/perf-chat-log-entry.tsx'); // never on disk: the plugin below answers for it

// The conversation: a question, thinking, two calls, and an answer in three pieces with a list and a code block, over and over.
const entry = `
import { createRoot } from 'react-dom/client';
import './design/app.css';
import { languageReady } from './i18n';
import { PromptBox } from './components/PromptBox';
const N = ${entries};
const at = Date.UTC(2026, 11, 1, 8);
const line = (id) => {
  const base = { id, atMs: at + id * 4000, role: 'agent', kind: 'text', text: '', path: '' };
  const turn = Math.floor((id - 1) / 8) + 1;
  switch ((id - 1) % 8) {
    case 0: return { ...base, role: 'user', text: 'Question ' + turn + ': why does the basket total differ from the invoice for order ' + (turn * 37) + '?' };
    case 1: return { ...base, kind: 'thought', text: 'The total is made in two places. I look at both. ' };
    case 2: return { ...base, kind: 'tool', text: 'Read src/basket/total.ts', callId: 'c' + id, status: 'completed', startedMs: base.atMs, endedMs: base.atMs + 40 };
    case 3: return { ...base, kind: 'tool', text: 'npm test', callId: 'c' + id, status: 'completed', output: 'ok 12\\nok 13\\n', startedMs: base.atMs, endedMs: base.atMs + 900 };
    case 4: return { ...base, text: 'The **basket** rounds each line and the invoice rounds the sum, so order ' + (turn * 37) + ' differs by a cent.\\n\\n- line totals: \`round(price * count)\`\\n- invoice: one rounding\\n\\n' };
    case 5: return { ...base, text: '\`\`\`ts\\nexport const total = (lines: Line[]) =>\\n  round(lines.reduce((sum, l) => sum + l.price * l.count, 0));\\n\`\`\`\\n\\n' };
    case 6: return { ...base, text: 'With this one change both say the same. I ran the tests of the basket and of the invoice.' };
    default: return { ...base, kind: 'notice', text: 'The turn ended.' };
  }
};
let push;
const lines = Array.from({ length: N }, (_, i) => line(i + 1));
const source = { connect(onLines) { push = onLines; onLines(lines, true); return { close() {} }; }, older: async () => ({ lines: [], more: false }) };
const agent = { id: 'demo/perf', name: 'probe', kind: 'probe', accent: '#4a8', machine: 'desk', workspace: '/w/shop', preview: '', state: 'working', terminal: false };
let next = N;
window.perfChat = {
  /** One more piece of the newest answer, as the node sends it. */
  piece() { next += 1; push([{ id: next, atMs: at + next * 4000, role: 'agent', kind: 'text', text: 'and one more piece of the answer, ', path: '' }], false); },
};
void languageReady().then(() => {
  window.perfChat.started = performance.now();
  createRoot(document.getElementById('root')).render(<PromptBox agent={agent} source={source} send={async () => true} />);
});
`;

const types = { '.js': 'text/javascript', '.css': 'text/css', '.html': 'text/html', '.woff2': 'font/woff2' };
const pct = (xs, p) => [...xs].sort((a, b) => a - b)[Math.min(xs.length - 1, Math.floor((p / 100) * xs.length))] ?? NaN;
const ms = (x) => x.toFixed(1);
let server, browser;
try {
  const { config } = await vite.loadConfigFromFile({ command: 'build', mode: 'production' }, join(web, 'vite.config.ts'), web);
  const plugins = (await Promise.all((config.plugins ?? []).flat(Infinity))).flat(Infinity).filter((p) => p && !['window-in-two-chunks', 'theme-first'].includes(p.name));
  const built = await vite.build({
    ...config, configFile: false, root: web, logLevel: 'error', publicDir: false,
    plugins: [{ name: 'perf-chat-entry', enforce: 'pre', resolveId: (id) => (id === ENTRY ? ENTRY : null), load: (id) => (id === ENTRY ? entry : null) }, ...plugins],
    build: { outDir: out, emptyOutDir: false, minify: !process.env.AGORA_PERF_READABLE, rolldownOptions: { input: ENTRY, output: { entryFileNames: 'entry.js' } } },
  });
  const css = [built].flat().flatMap((b) => b.output).map((f) => f.fileName).filter((f) => f.endsWith('.css'));
  writeFileSync(join(out, 'index.html'), `<!doctype html><html lang="en"><head><meta charset="utf-8">${css.map((f) => `<link rel="stylesheet" href="/${f}">`).join('')}</head><body style="margin:0"><div id="root" style="display:flex;flex-direction:column;height:100vh"></div><script type="module" src="/entry.js"></script></body></html>`);
  server = createServer((req, res) => {
    const file = join(out, req.url === '/' ? 'index.html' : decodeURIComponent(new URL(req.url, 'http://x').pathname));
    try { const body = file.startsWith(out) ? readFileSync(file) : undefined; if (!body) throw new Error('outside'); res.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream' }).end(body); } catch { res.writeHead(404).end(); }
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  const pw = createRequire(join(process.env.PW_DIR ?? web, 'package.json'))('playwright-core');
  browser = await pw.chromium.launch(process.env.CHROME ? { executablePath: process.env.CHROME } : {});
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  const errors = [];
  let failed;
  const broke = new Promise((_, no) => { failed = no; });
  broke.catch(() => {});
  page.on('pageerror', (e) => { errors.push(String(e)); failed(new Error(`the page reported: ${e.stack ?? e}`)); });
  await page.goto(`http://127.0.0.1:${server.address().port}/`);
  await Promise.race([broke, page.locator('[role=log] pre').last().waitFor({ timeout: 20000 })]);
  const first = await page.evaluate(() => performance.now() - window.perfChat.started);
  const elements = () => page.evaluate(() => document.querySelectorAll('[role=log] *').length);
  // One piece at a time, each in a frame of its own: from the call to the end of the layout it causes.
  const stream = (count) => page.evaluate(async (n) => {
    const log = document.querySelector('[role=log]');
    let changed = 0;
    const seen = new MutationObserver((all) => { for (const m of all) changed += m.type === 'childList' ? m.addedNodes.length + m.removedNodes.length : 1; });
    seen.observe(log, { childList: true, subtree: true, characterData: true, attributes: true });
    const times = [];
    for (let i = 0; i < n; i++) {
      await new Promise((ok) => requestAnimationFrame(ok));
      const from = performance.now();
      let done = false;
      const drawn = new MutationObserver(() => { done = true; });
      drawn.observe(log, { childList: true, subtree: true, characterData: true });
      window.perfChat.piece();
      while (!done && performance.now() - from < 2000) await new Promise((ok) => { const c = new MessageChannel(); c.port1.onmessage = ok; c.port2.postMessage(0); });
      if (!done) throw new Error('a piece was not drawn within 2 s');
      void log.scrollHeight;
      times.push(performance.now() - from);
      drawn.disconnect();
    }
    await new Promise((ok) => requestAnimationFrame(ok));
    seen.disconnect();
    return { times, changed: changed / n };
  }, count);
  const report = (name, { times, changed }) => console.log(`${name}: p50 ${ms(pct(times, 50))} ms, p95 ${ms(pct(times, 95))} ms, max ${ms(Math.max(...times))} ms; ${changed.toFixed(1)} changes in the log a piece`);
  console.log(`${entries} entries; first drawing ${ms(first)} ms, ${await elements()} elements in the log`);
  await stream(20); // warm
  report(`a piece, newest page drawn (${pieces})`, await stream(pieces));
  if (process.env.AGORA_PERF_STEP) await (await import(pathToFileURL(resolve(process.env.AGORA_PERF_STEP)).href)).default({ page, stream, report, elements, pieces });
  for (let i = 0; i < pages; i++) {
    const more = page.locator('[role=log] button').first();
    if (!(await more.count())) break;
    const before = await elements();
    await more.evaluate((b) => b.click());
    await page.waitForFunction((n) => document.querySelectorAll('[role=log] *').length > n, before, { timeout: 5000 }).catch(() => {});
  }
  console.log(`after ${pages} times "Show earlier": ${await elements()} elements in the log`);
  report(`a piece, those drawn (${pieces})`, await stream(pieces));
  if (errors.length) throw new Error(`the page reported: ${errors.join('; ')}`);
} finally {
  await browser?.close();
  server?.close();
  rmSync(out, { recursive: true, force: true });
}

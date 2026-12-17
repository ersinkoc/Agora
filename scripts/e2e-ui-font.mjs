// Real-browser check of the shipped UI font (ADR-0024 Amendment B). The window's demo page (#/demo) in dark and light, English and
// Turkish. Checks:
//   1. The body draws in Inter Variable (the bundled face is loaded, not the system font).
//   2. Digits are tabular (the body sets `tabular-nums`: a 1 is as wide as a 0), but a hyphen, a space and a comma keep their own
//      widths: on 0.3.83's font Inter's `tnum` made them figure-wide and names read "login - fix" (S7, scripts/vendor-font-tnum.py).
//   3. In Turkish the Latin Extended face is requested (resource timing) before the first text with one of its letters enters the
//      page (design/fontWarm.ts), so ğ ş İ do not wait for layout to ask for their face.
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-ui-font.mjs
//   E2E_ENGINE=webkit PW_DIR=… node scripts/e2e-ui-font.mjs                      # the desktop app's engine on macOS
//
// Runs the web app's own Vite dev server on a free port (no files are added to apps/web).
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { engine, launch } from './e2e-engine.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const requireWeb = createRequire(join(web, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')).href);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;

const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { port: 0, host: '127.0.0.1' } });
await server.listen();
const { port } = server.httpServer.address();
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
const failures = [];
const fail = (msg) => { failures.push(msg); console.log(`FAIL ${msg}`); };
const ok = (msg) => console.log(`ok   ${msg}`);

try {
  for (const scheme of ['dark', 'light']) {
    for (const lang of ['en', 'tr']) {
      const where = `${engine} ${scheme} ${lang}`;
      const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 }, colorScheme: scheme });
      await ctx.addInitScript((l) => {
        try { localStorage.setItem('ui.language', l); localStorage.setItem('agora.attention.mode', 'off'); } catch { /* measured as it is */ }
        // When the first text with a letter of the Latin Extended face enters the page (its request's start is in resource timing).
        const log = { text: null };
        window.__fontLog = log;
        new MutationObserver((records) => {
          if (log.text !== null) return;
          for (const r of records) for (const n of r.addedNodes) if (/[ğĞşŞİ]/.test(n.textContent ?? '')) { log.text = performance.now(); return; }
        }).observe(document, { childList: true, subtree: true });
      }, lang);
      const page = await ctx.newPage();
      await page.goto(`http://127.0.0.1:${port}/#/demo`);
      await page.locator('main').first().waitFor({ timeout: 30000 });
      await page.evaluate(() => document.fonts.ready);
      const log = await page.evaluate(() => ({
        ...window.__fontLog,
        faces: [...document.fonts].filter((f) => /U\+100-/i.test(f.unicodeRange)).length,
        face: performance.getEntriesByType('resource').find((r) => /inter-latin-ext[^/]*\.woff2/.test(r.name))?.startTime ?? null,
      }));
      const m = await page.evaluate(() => {
        const host = document.createElement('div');
        host.style.cssText = 'position:absolute;inset-inline-start:-9999px;top:0;white-space:pre';
        document.body.append(host);
        const w = (text) => { const s = document.createElement('span'); s.textContent = text; host.append(s); const r = s.getBoundingClientRect().width; s.remove(); return r; };
        const out = {
          family: getComputedStyle(document.body).fontFamily,
          inter: document.fonts.check('1em "Inter Variable"', 'a'),
          zero: w('0000000000') / 10, one: w('1111111111') / 10,
          hyphen: w('----------') / 10, space: w('a          b') - w('ab'), comma: w(',,,,,,,,,,') / 10,
          joined: w('login-fix') - w('loginfix'),
        };
        host.remove();
        return out;
      });
      if (!m.inter || !/Inter Variable/.test(m.family)) fail(`${where}: the body is not drawn in Inter Variable (${m.family})`);
      else ok(`${where}: the body draws in Inter Variable`);
      if (Math.abs(m.zero - m.one) > 0.01) fail(`${where}: digits are not tabular (0 ${m.zero.toFixed(2)} px, 1 ${m.one.toFixed(2)} px)`);
      else ok(`${where}: digits are tabular (${m.zero.toFixed(2)} px)`);
      if (m.hyphen > 0.8 * m.zero) fail(`${where}: a hyphen is ${m.hyphen.toFixed(2)} px, figure-wide beside a ${m.zero.toFixed(2)} px digit`);
      else ok(`${where}: a hyphen is ${m.hyphen.toFixed(2)} px beside a ${m.zero.toFixed(2)} px digit ("login-fix" adds ${m.joined.toFixed(2)} px)`);
      if (m.space / 10 > 0.6 * m.zero || m.comma > 0.6 * m.zero) fail(`${where}: a space (${(m.space / 10).toFixed(2)} px) or a comma (${m.comma.toFixed(2)} px) is figure-wide`);
      const ms = (v) => (v === null ? 'never' : `${Math.round(v)} ms`);
      if (!log.faces) fail(`${where}: no Latin Extended @font-face`);
      else if (lang === 'tr') {
        if (log.face === null || log.text === null || log.face > log.text) fail(`${where}: the Latin Extended face was requested at ${ms(log.face)}, the first Turkish letter came at ${ms(log.text)}`);
        else ok(`${where}: the Latin Extended face was requested at ${ms(log.face)}, before the first Turkish letter at ${ms(log.text)}`);
      }
      await ctx.close();
    }
  }
} finally {
  await browser.close();
  await server.close();
}
if (failures.length) { console.log(`${failures.length} failed`); process.exit(1); }
console.log('ui font: all ok');

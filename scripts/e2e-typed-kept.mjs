// A field never loses what was just typed (t-18744), in the real window with real keys: every text field in sight on the pages below is
// typed into while the whole window is drawn anew between the browser's `input` event and React's own listener, as an answer of a machine
// that ends in that moment does. React alone then writes the old value back and tells nobody; `keys/keepTyped.ts` gives the words back.
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<executable> [E2E_ENGINE=webkit] node scripts/e2e-typed-kept.mjs
//   TYPED_KEPT=off … leaves the mend out: then every field the window's drawing reaches must lose its words, which shows that the check sees it.
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from './e2e-engine.mjs';
import { createServer } from './vite-server.mjs';

const web = join(fileURLToPath(new URL('..', import.meta.url)), 'apps/web');
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const off = process.env.TYPED_KEPT === 'off';
// The pages of the sample that have a field, and the gallery, which holds the fields of the dialogs and the flow's set-up.
const PAGES = ['#/agents', '#/agent/a9', '#/messages', '#/projects/demo-login/tasks', '#/settings/appearance', '#/settings/keyboard', '#/gallery'];
// The gallery's late parts add fields and take the focus: nothing is counted before the number of fields has stood for two seconds.
const settled = async (page, fields) => { let last = -1, since = Date.now(); const end = since + 60_000;
  while (Date.now() - since < 2000) { if (Date.now() > end) throw new Error('the page does not stand still'); const n = await fields.count(); if (n !== last) { last = n; since = Date.now(); } await page.waitForTimeout(200); } return last; };
const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { host: '127.0.0.1', port: 0, hmr: false, watch: null },
  plugins: off ? [{ name: 'without-the-mend', enforce: 'pre', transform: (code, id) => (id.split('?')[0].endsWith('/src/main.tsx') ? code.replace('keepTyped(window);', '') : undefined) }] : [] });
let browser, failed = 0, kept = 0, lost = 0;
const fail = (words) => { failed++; console.log(`FAIL ${words}`); };
try {
  await server.listen();
  const origin = `http://127.0.0.1:${server.httpServer.address().port}`;
  browser = await launch(pw, { executablePath: process.env.CHROME, args: ['--no-sandbox'] });
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.addInitScript(() => {
    localStorage.setItem('ui.language', 'en');
    // What React's development build tells its tools: enough to have the whole window drawn anew, at once.
    let tell, root, count = 0;
    window.__REACT_DEVTOOLS_GLOBAL_HOOK__ = { supportsFiber: true, renderers: new Map(), inject: (r) => { tell = r; return 1; }, onCommitFiberRoot: (_id, r) => { root = r; }, onCommitFiberUnmount() {}, onPostCommitFiberRoot() {}, onScheduleFiberRoot() {} };
    window.__drawn = 0;
    window.__draw = () => {
      let app; const look = (f) => { for (let x = f; x && !app; x = x.sibling) { if (typeof x.type === 'function' && x.type.name === 'App') app = x; else look(x.child); } };
      look(root?.current); if (!app || !tell) return;
      tell.overrideProps(app, ['drawn'], ++count); window.__drawn++;
    };
    // A browser runs waiting work between two listeners of one event; a page's own script cannot.
    // On the document: after the window has heard the event, as every listener and every answer of the app's own comes.
    document.addEventListener('input', () => { if (window.__between) void Promise.resolve().then(window.__draw); }, true);
  });
  for (const hash of PAGES) {
    const page = await context.newPage(); const errors = []; page.on('pageerror', (e) => errors.push(String(e).slice(0, 160)));
    await page.goto(`${origin}/#/demo`); await page.locator('footer').first().waitFor({ timeout: 20000 }); await page.evaluate((to) => { location.hash = to; }, hash);
    await page.waitForLoadState('networkidle'); await page.waitForTimeout(600); await page.keyboard.press('Escape');
    const fields = page.locator('input:not([type=checkbox], [type=radio], [type=file], [type=range], [type=color], [type=hidden]):visible, textarea:visible:not(.xterm-helper-textarea)');
    const count = await settled(page, fields), said = [], seen = new Map(); let shut = 0;
    for (let i = 0; i < count; i++) {
      const field = fields.nth(i);
      const name = await field.evaluate((el) => el.getAttribute('aria-label') || el.labels?.[0]?.textContent?.trim().slice(0, 40) || el.placeholder || el.name || el.tagName).catch(() => undefined);
      if (name === undefined) { fail(`${hash} field ${i + 1} of ${count} went away`); continue; }
      if (!(await field.isEditable().catch(() => false))) { shut++; continue; }
      seen.set(name, (seen.get(name) ?? 0) + 1); if (seen.get(name) > 2) continue; // the gallery shows one field many times
      const type = async (between) => { await field.fill(''); await field.focus(); await page.evaluate((b) => { window.__between = b; window.__drawn = 0; }, between); await page.keyboard.type('123', { delay: 30 }); await page.evaluate(() => { window.__between = false; }); await page.waitForTimeout(60);
        return [await field.inputValue().catch(() => ''), await page.evaluate(() => window.__drawn)]; };
      const [plain] = await type(false); if (plain !== '123') { said.push(`${name}: takes other words (${plain})`); continue; }
      const [value, drawn] = await type(true); await field.fill('').catch(() => {});
      if (drawn < 3) fail(`${hash} ${name}: the window was drawn ${drawn} times, not 3`);
      if (value === '123') kept++; else { lost++; if (!off) fail(`${hash} ${name}: typed 123, left "${value}"`); }
      said.push(`${name}: ${value === '123' ? 'kept' : `LOST, left "${value}"`}`);
    }
    console.log(`${hash}: ${count} fields${shut ? `, ${shut} shut` : ''}; ${said.join('; ')}`);
    if (errors.length) fail(`${hash}: ${errors[0]}`);
    await page.close();
  }
  if (off ? lost < 8 : kept < 8) fail(`only ${off ? lost : kept} fields ${off ? 'lost their words' : 'were typed into'}`);
} finally { await browser?.close(); await server.close(); }
console.log(`${failed ? 'FAIL' : 'PASS'}: ${kept} fields kept what was typed, ${lost} lost it`);
process.exit(failed ? 1 : 0);

// A long list of agents is drawn in parts near what is in sight (t-18060). Real Explorer, production styles, a disposable page.
// PW_DIR=<playwright-core parent> CHROME=<executable> [E2E_ENGINE=webkit] node scripts/e2e-long-list.mjs
// 500 agents, five of them with 13 helpers and one with 60, in every view, the last one with reduced motion: sent to its end the
// list stands at its end; scrolled back up from there the rows move with the wheel and never otherwise; Tab in both
// directions, as fast as a held key, passes every row once and keeps the focused control in sight across the borders of the parts; a focused
// row keeps the focus when it is scrolled away and nothing pulls the list back to it; a filter typed at the end shows its match at once.
// Then "asks" (t-18714), 40 and 200 agents on a phone and in the side panel: an agent above the view that begins to ask takes more lines, and
// gives them back once answered; the rows in sight stay, also when the first of them asks and goes up, alone, with its helpers or with the next one, with the browser's own hold on them and without (Safari has none). VIEWS=asks: only this.
// Then "folds" (VIEWS=folds): an agent's helpers folded away and opened again while it is the first in sight; the pressed button stays.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { tabKey } from './browser-harness.mjs';
import { launch } from './e2e-engine.mjs';
import { createServer } from './vite-server.mjs';

const web = join(fileURLToPath(new URL('..', import.meta.url)), 'apps/web');
const requireWeb = createRequire(join(web, 'package.json'));
const react = (await import(pathToFileURL(requireWeb.resolve('@vitejs/plugin-react')).href)).default;
const tailwind = (await import(pathToFileURL(requireWeb.resolve('@tailwindcss/vite')).href)).default;
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const TAB = tabKey();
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
setLanguage('en'); await languageReady(); initTheme();
const now = Date.now(), base = { machine: 'Laptop', machineId: 'laptop', project: 'Shop', projectId: 'p-shop', workspace: '/work/shop', branch: 'main', preview: '', accent: 'var(--agent-teal)', kind: 'codex', state: 'working', since: now - 90000 };
const fleet = [];
const few = Number(new URLSearchParams(location.search).get('few')), phone = new URLSearchParams(location.search).has('phone');
for (let u = 0; fleet.length < few; u++) { fleet.push({ ...base, id: 'laptop/u' + u, name: 'Agent ' + u, state: 'idle' });
  if (u % 8 === 4) for (let i = 1; i < 4; i++) fleet.push({ ...base, id: 'laptop/u' + u + '-h' + i, name: 'Helper ' + u + '.' + i, state: 'idle', parentId: 'laptop/u' + u, parentName: 'Agent ' + u }); }
for (let u = 0; !few && fleet.length < 500; u++) {
  fleet.push({ ...base, id: 'laptop/u' + u, name: 'Agent ' + u });
  if ([11, 36, 60, 61, 130, 240].includes(u)) for (let i = 1; i < (u === 130 ? 61 : 14); i++) fleet.push({ ...base, id: 'laptop/u' + u + '-h' + i, name: 'Helper ' + u + '.' + i, parentId: 'laptop/u' + u, parentName: 'Agent ' + u });
}
const machines = [{ id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 500, lastSeenMs: now }], noop = () => {};
chooseListView(new URLSearchParams(location.search).get('view'));
const root = createRoot(document.getElementById('root')), ask = 'Run npm publish with the release notes of the shop and push the tag to the origin';
const draw = agents => root.render(h('div', { className: phone ? 'phone-agents' : 'shell-side bg-surface-1 text-ink', style: { width: phone ? 'auto' : few ? '280px' : '960px', height: '100dvh', boxSizing: 'border-box', display: 'flex', flexDirection: 'column' } },
  h(Explorer, { embedded: true, sheet: phone, by: 'project', onBy: noop, doingOf: a => a.state === 'needs-you' ? ask : undefined, fleet: agents, machines, spread: new Map(), open: [], current: '', projects: [], project: '', onProject: noop, onToggle: noop, onCollapse: noop, onDismiss: noop })));
draw(fleet);
window.__state = (ids, state) => { for (const id of [ids].flat()) { const i = fleet.findIndex(a => a.id === id); fleet[i] = { ...fleet[i], state }; } draw([...fleet]); };
window.__ready = true;
`;
const PAGE = '/__long-list.html', ID = '\0virtual:long-list';
const server = await createServer({ root: web, configFile: false, logLevel: 'error', server: { port: 0, host: '127.0.0.1' }, plugins: [react(), tailwind(), {
  name: 'long-list-page', resolveId: id => id === 'virtual:long-list' ? ID : undefined, load: id => id === ID ? virtual : undefined,
  configureServer(s) { s.middlewares.use(PAGE, async (_req, res) => {
    const html = await s.transformIndexHtml(PAGE, '<!doctype html><html lang="en"><head><meta charset="utf-8"></head><body style="margin:0"><div id="root"></div><script type="module" src="/@id/__x00__virtual:long-list"></script></body></html>');
    res.setHeader('content-type', 'text/html'); res.end(html);
  }); },
}] });
let browser, checks = 0;
const errors = [], failed = [];
const check = (ok, words) => { checks++; if (!ok) failed.push(words); console.log(ok ? 'ok  ' : 'FAIL', words); };
const rest = page => page.evaluate(() => new Promise(done => { let last = '', same = 0; const nav = document.querySelector('nav[data-agent-count]'), first = nav.firstElementChild;
  const step = () => { const now = `${nav.scrollTop}/${nav.scrollHeight}/${first?.style.marginTop}`; same = now === last ? same + 1 : 0; last = now; same > 2 && !first?.style.marginTop ? done() : requestAnimationFrame(step); }; requestAnimationFrame(step); }));
const at = page => page.evaluate(() => { const nav = document.querySelector('nav[data-agent-count]'), n = nav.getBoundingClientRect(), e = document.activeElement, b = e.getBoundingClientRect();
  return { top: nav.scrollTop, left: nav.scrollHeight - nav.clientHeight - nav.scrollTop, row: e.closest('li')?.querySelector('[data-agent-row]')?.dataset.agentRow, n: Number(e.closest('li')?.getAttribute('aria-posinset')), seen: b.top >= n.top - 1 && b.bottom <= n.bottom + 2, off: `${Math.round(b.top - n.top)}..${Math.round(b.bottom - n.bottom)}` }; });
try {
  await server.listen();
  const url = `http://127.0.0.1:${server.httpServer.address().port}${PAGE}`;
  browser = await launch(pw, { executablePath: process.env.CHROME, args: ['--no-sandbox'] });
  const views = process.env.VIEWS?.split(',') ?? ['card', 'line', 'detail', 'tiles', 'table', 'design', 'asks', 'folds'];
  if (views.includes('asks')) for (const phone of [true, false]) for (const few of [40, 200]) for (const view of ['card', 'detail', 'tiles']) for (const holds of [true, false]) {
    const words = `asks, ${phone ? 'phone' : 'side panel'}, ${few} agents, ${view}, ${holds ? "the browser's own hold" : 'no hold of the browser'}`;
    const page = await (await browser.newContext({ viewport: { width: phone ? 390 : 1280, height: 700 }, hasTouch: phone })).newPage(); page.on('pageerror', e => errors.push(String(e)));
    await page.goto(`${url}?view=${view}&few=${few}${phone ? '&phone' : ''}`); await page.waitForFunction(() => window.__ready && document.querySelector('[data-agent-row]')); await page.evaluate(() => document.fonts.ready);
    if (!holds) await page.addStyleTag({ content: '* { overflow-anchor: none !important; }' });
    const nav = page.locator('nav[data-agent-count]'), to = async top => { await nav.evaluate((e, v) => { e.scrollTop = v < 0 ? e.scrollHeight : v; }, top); await rest(page); };
    const place = id => page.evaluate(id => document.querySelector(`[data-agent-row="laptop/u${id}"]`)?.getBoundingClientRect().top ?? NaN, id);
    const high = () => nav.evaluate(e => e.scrollHeight), off = []; let grew;
    // With `first` at the top of the view (none: the view at its end), those in `who` begin to ask and are answered; `seen` stays where it is.
    // (Tiles are all of one height. There the next one may take the free place beside another, and the one after it goes a line down: the
    // next one is what stays.)
    for (const [scene, first, who, seen] of [['above', 10, ['u8'], 11], ['the first in sight', 10, ['u10'], 11], ['the first with its helpers', 12, ['u12'], 13],
      ['one of its helpers too', 12, ['u12', 'u12-h1'], 13], ['two neighbours', 17, ['u17', 'u18'], 19], ['above, at the end', undefined, ['u8'], few === 40 ? 28 : 144]]) {
      await to(first === undefined ? -1 : 700); if (first !== undefined) { await nav.evaluate((e, id) => { e.scrollTop += document.querySelector(`[data-agent-row="laptop/u${id}"]`).getBoundingClientRect().top - e.getBoundingClientRect().top - 2; }, first); await rest(page); }
      for (const state of ['needs-you', 'idle']) { const top = await place(seen), was = await high(); await page.evaluate(([who, state]) => window.__state(who.map(w => `laptop/${w}`), state), [who, state]); await rest(page);
        const by = Math.round(await place(seen) - top); grew ??= await high() - was; if (!(Math.abs(by) <= 1)) off.push(`${scene}, ${state}: ${by} px`); }
    }
    check((view === 'tiles' || grew >= 20) && !off.length, `${words}: the rows in sight stay (${off.length ? off.join('; ') : `the list grew by ${Math.round(grew)} px`})`);
    await to(0); await page.evaluate(() => window.__state('laptop/u3', 'needs-you')); await rest(page); check(await nav.evaluate(e => e.scrollTop) === 0, `${words}: at its top the list stays at its top`);
    await page.context().close();
  }
  // An agent's helpers folded away and opened again while the agent is the first in sight: the button that was pressed stays under the pointer.
  if (views.includes('folds')) for (const phone of [true, false]) for (const view of ['card', 'line', 'detail', 'tiles']) for (const holds of [true, false]) {
    const words = `folds, ${phone ? 'phone' : 'side panel'}, ${view}, ${holds ? "the browser's own hold" : 'no hold of the browser'}`;
    const page = await (await browser.newContext({ viewport: { width: phone ? 390 : 1280, height: 700 }, hasTouch: phone })).newPage(); page.on('pageerror', e => errors.push(String(e)));
    await page.goto(`${url}?view=${view}&few=40${phone ? '&phone' : ''}`); await page.waitForFunction(() => window.__ready && document.querySelector('[data-agent-row]')); await page.evaluate(() => document.fonts.ready);
    if (!holds) await page.addStyleTag({ content: '* { overflow-anchor: none !important; }' });
    const nav = page.locator('nav[data-agent-count]'), button = page.locator('[data-helper-toggle="laptop/u12"]'), top = () => button.evaluate(e => e.getBoundingClientRect().top);
    await nav.evaluate(e => { e.scrollTop += document.querySelector('[data-agent-row="laptop/u12"]').getBoundingClientRect().top - e.getBoundingClientRect().top - 2; }); await rest(page);
    const by = [], scrolled = await nav.evaluate(e => e.scrollTop);
    for (const open of ['false', 'true']) { const was = await top(); await button.evaluate(e => e.click()); await rest(page); by.push(await button.getAttribute('aria-expanded') === open ? Math.round(await top() - was) : NaN); }
    check(scrolled > 0 && Math.abs(by[0]) <= 1 && Math.abs(by[1]) <= 1, `${words}: the pressed button stays (folded ${by[0]} px, opened again ${by[1]} px)`);
    await page.context().close();
  }
  for (const view of views.filter(v => v !== 'asks' && v !== 'folds')) {
    const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 }, reducedMotion: view === 'design' ? 'reduce' : 'no-preference' })).newPage(); page.on('pageerror', e => errors.push(String(e)));
    await page.goto(`${url}?view=${view}`); await page.waitForFunction(() => window.__ready && document.querySelector('[data-agent-row]')); await page.evaluate(() => document.fonts.ready); await page.mouse.move(400, 500);
    const nav = page.locator('nav[data-agent-count]');
    await nav.evaluate(e => { e.scrollTop = e.scrollHeight; }); await rest(page);
    check((await at(page)).left <= 1, `${view}: sent to its end, the list stands at its end`);
    // Up again, from the end for certain: by each turn of the wheel the rows in sight go down by its 240 px in all, and in no frame back. (How
    // a browser deals one turn out over its frames is its own: WebKit glides.)
    await nav.evaluate(e => { e.scrollTop = e.scrollHeight; }); await rest(page);
    const from = await at(page);
    await nav.evaluate(e => { let was; window.__back = []; window.__tops = () => { const v = e.getBoundingClientRect(); return new Map([...e.querySelectorAll('[data-agent-row]')].map(r => [r.dataset.agentRow, r.getBoundingClientRect().top]).filter(([, t]) => t >= v.top && t < v.bottom)); };
      window.__by = (old, now) => { for (const [id, t] of now) if (old.has(id)) return Math.round(t - old.get(id)); };
      const step = () => { const now = window.__tops(), by = was && window.__by(was, now); if (by < -1) window.__back.push(by); was = now; requestAnimationFrame(step); }; requestAnimationFrame(step); });
    const odd = [];
    // A place written while the view glides ends the glide early in WebKit: the list writes none until it rests.
    await nav.evaluate(e => { const own = Object.getOwnPropertyDescriptor(Element.prototype, 'scrollTop'); let last = -1000; window.__cuts = []; window.__turn = [];
      e.addEventListener('scroll', () => { if (!window.__ours) { const now = performance.now(); window.__turn.push(`${Math.round(now - window.__from)}:${Math.round(e.scrollTop)}/${e.scrollHeight - e.clientHeight}`); last = now; } window.__ours = false; });
      e.addEventListener('scrollend', () => { last = -1000; }, { capture: true }); // before the list's own
      Object.defineProperty(e, 'scrollTop', { configurable: true, get() { return own.get.call(this); }, set(v) { const since = performance.now() - last, was = own.get.call(this); own.set.call(this, v); window.__turn.push(`${Math.round(performance.now() - window.__from)}:wrote ${Math.round(was)}>${Math.round(own.get.call(this))}/${e.scrollHeight - e.clientHeight}`); if (since < 60) window.__cuts.push(Math.round(own.get.call(this) - was)); window.__ours = own.get.call(this) !== was; } }); });
    for (let i = 0; i < 30; i++) {
      const top = await nav.evaluate(e => { window.__old = window.__tops(); window.__turn = []; window.__from = performance.now(); return e.scrollTop; });
      await page.mouse.wheel(0, -240); await page.waitForFunction(was => document.querySelector('nav[data-agent-count]').scrollTop !== was, top, { timeout: 2000 }).catch(() => {}); await rest(page);
      const by = await page.evaluate(() => window.__by(window.__old, window.__tops())); if (!(Math.abs(by - 240) <= 1)) { odd.push(by ?? 'no row left in sight');
        console.log(`     turn ${i + 1}: ${by} from ${Math.round(top)}, ms:place/end ${await page.evaluate(() => window.__turn.join(' '))}`); }
    }
    const back = await page.evaluate(() => window.__back), cuts = await page.evaluate(() => window.__cuts);
    await nav.evaluate(e => { delete e.scrollTop; });
    check(!cuts.length, `${view}: no place is written while the list glides (${cuts.length ? `${cuts.length} times, by ${cuts.slice(0, 6)} px` : 'never'})`);
    check(from.left <= 1 && !odd.length && !back.length, `${view}: up from the end (${Math.round(from.left)} px from it) the rows go only as far as the wheel (${odd.length || back.length ? `in all ${odd.slice(0, 6)}; back ${back.slice(0, 6)}` : 'always'})`);
    // The browser glides to where the end was when the key went down; the parts drawn on the way move it.
    await nav.evaluate(e => { e.scrollTop = 0; }); await rest(page); await nav.evaluate(e => { e.querySelector('[data-agent-row]').focus({ preventScroll: true }); });
    await page.keyboard.press('End'); await page.waitForTimeout(400); await rest(page); { const left = (await at(page)).left; check(left <= 1, `${view}: the End key goes to the end (${Math.round(left)} px from it)`); }
    // Tab and Shift+Tab over more than two parts, from the end.
    await nav.evaluate(e => { e.scrollTop = e.scrollHeight; }); await rest(page);
    await nav.evaluate(e => { const v = e.getBoundingClientRect(); [...e.querySelectorAll('[data-agent-row]')].findLast(r => r.getBoundingClientRect().bottom <= v.bottom).focus({ preventScroll: true }); });
    for (const [key, words] of [[`Shift+${TAB}`, 'back'], [TAB, 'on']]) {
      const rows = [], lost = [];
      for (let i = 0; i < 110; i++) { await page.keyboard.press(key); await page.waitForTimeout(33); const a = await at(page); if (words === 'on' && !a.row) break; if (!a.row) continue; if (rows.at(-1) !== a.n) rows.push(a.n); if (!a.seen) lost.push(`${i}: ${a.row} ${a.off}`); }
      const gaps = rows.slice(1).filter((n, i) => Math.abs(n - rows[i]) !== 1);
      check(rows.length >= 26 && !gaps.length && !lost.length, `${view}: Tab goes ${words} over ${rows.length} rows, none left out (${gaps.length} gaps), each in sight when it has the focus (${lost.length ? lost.join(', ') : 'always'})`);
    }
    await nav.evaluate(e => { e.scrollTop = e.scrollHeight / 2; }); await rest(page);
    await nav.evaluate(e => { const v = e.getBoundingClientRect(); [...e.querySelectorAll('[data-agent-row]')].find(r => r.getBoundingClientRect().top >= v.top).focus({ preventScroll: true }); });
    const before = await at(page); for (let i = 0; i < 12; i++) { await page.mouse.wheel(0, -240); await rest(page); } const after = await at(page);
    check(after.row === before.row && !after.seen && after.top < before.top - 1500, `${view}: a row scrolled away keeps the focus and does not pull the list back`);
    await nav.evaluate(e => { e.scrollTop = e.scrollHeight; }); await rest(page);
    const search = page.locator('.shell-side input').first(); await search.fill('Agent 200'); const quick = [];
    for (let i = 0; i < 12 && !quick.at(-1)?.row; i++) { await page.waitForTimeout(33); await page.keyboard.press(TAB); quick.push(await at(page)); }
    await rest(page); const first = await at(page);
    const found = await nav.evaluate(e => { const v = e.getBoundingClientRect(); return [...e.querySelectorAll('[data-agent-row]')].map(r => [r.dataset.agentRow, r.getBoundingClientRect().top >= v.top - 1 && r.getBoundingClientRect().bottom <= v.bottom + 1]); });
    check(JSON.stringify(found) === '[["laptop/u200",true]]' && first?.row === 'laptop/u200' && first.seen, `${view}: a filter typed at the end shows its one match, and Tab at once goes to it (${JSON.stringify(found)}, ${first?.row})`);
    await page.context().close();
  }
  check(errors.length === 0, `no page errors ${errors.slice(0, 3)}`);
} finally { await browser?.close(); await server.close(); }
assert.deepEqual(failed, []);
console.log(`PASS: ${checks} checks`);

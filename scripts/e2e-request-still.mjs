// A request that waits for its moment of reading never moves what is pressed (t-18823). The card of a switch to act without asking says
// "Read it first" while its answers wait (600 ms); that line left whole at the end, everything below it jumped up (129 px with large text in
// Turkish on a narrow phone), and a press under way landed on the next answer. Each request is drawn with the app's own styles in the phone's
// list, with others under it, and in Review's dialog; its height, and the place of every answer on the page, are read in each frame from the
// moment it stands there until well after its answers are ready.
// And what a person allows can be read (t-18873, t-18886, t-19032): every fact and every text of the card stands whole in its box, once it is scrolled to, and a
// value never gets a column of a letter or two; where something is still below the edge, its answers are below it too, or the card shows
// that there is more.
//   PW_DIR=<playwright-core parent> CHROME=<executable> [E2E_ENGINE=webkit] node scripts/e2e-request-still.mjs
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
import { flushSync } from 'react-dom';
import { PhoneRequest, useAskGuard } from '/src/phone/PhoneRequests.tsx';
import { ReviewDialog } from '/src/components/ReviewRequest.tsx';
import { NeedsRequest } from '/src/shell/NeedsRequest.tsx';
import { demoApprovals, demoSkipApproval, demoStartApproval, demoStartSettingsApproval } from '/src/fixtures.ts';
import { markSkipCapable } from '/src/net/skipApproval.ts';
import { setLanguage, languageReady } from '/src/i18n.ts';
import { AttentionLayer } from '/src/components/AttentionLayer.tsx';
import { PairRequest } from '/src/components/PairRequest.tsx';
import { initTheme } from '/src/themes/store.ts';
import '/src/design/app.css';
import '/src/phone/phone.css';
const q = new URLSearchParams(location.search);
setLanguage(q.get('lang')); await languageReady(); initTheme(); markSkipCapable('demo');
document.documentElement.style.setProperty('--text-scale', q.get('scale'), 'important');
const first = { skip: demoSkipApproval, start: demoStartApproval, plain: demoApprovals[0] }, settings = demoStartSettingsApproval, prompt = Array.from({ length: 60 }, (_, i) => 'Line ' + (i + 1) + ' of a long first message.').join('\\n');
const long = { ...demoStartApproval, start: { ...demoStartApproval.start, prompt } }, wordy = { ...demoApprovals[0], id: 'demo/wordy', action: 'run_command', detail: 'npm run check -- ' + Array.from({ length: 24 }, (_, i) => '--part-' + (i + 1)).join(' ') };
localStorage.setItem('agora.attention.mode', 'modal');
const floating = { plain: first.plain, wordy };
const no = () => new Promise(() => {});
function List({ kind }) {
  const asks = [first[kind], ...Object.entries(first).filter(([k]) => k !== kind).map(([, x]) => x)].map(approval => ({ approval, machine: 'Laptop', docked: false }));
  const guard = useAskGuard(asks, false, '');
  return h('div', { className: 'phone-asks', style: { maxHeight: 'none' } }, asks.map(ask => h(PhoneRequest, { key: ask.approval.id, ask, guard, onResolve: no })));
}
let root;
window.__draw = (place, kind) => { root?.unmount(); root = createRoot(document.getElementById('root')); flushSync(() => root.render(place === 'list' ? h(List, { kind }) : place === 'page' ? h('main', { style: { height: '100vh', overflowY: 'auto' } }, h('div', { style: { height: 1200 } }), h(NeedsRequest, { approval: kind === 'long' ? long : first[kind], stale: false, onResolve: no }), h('div', { style: { height: 1200 } })) : place === 'floating' ? h(AttentionLayer, { items: [{ kind: 'approval', key: floating[kind].id, approval: floating[kind] }], onResolve: no, onReview() {} })
  : place === 'join' ? h(PairRequest, { request: { id: 'p1', kind: 'machine', name: 'test-workstation-of-the-office', os: 'linux', address: '192.0.2.24', number: '482193', expiresMs: Date.now() + 600000 }, onLater() {}, onAnswer: no }) : h(ReviewDialog, { approval: kind === 'settings' ? settings : kind === 'long' ? long : first[kind], stale: false, onResolve: no, onClose() {} }))); };
window.__ready = true;
`;
const PAGE = '/__request-still.html', ID = '\0virtual:request-still';
const server = await createServer({ root: web, configFile: false, logLevel: 'error', server: { port: 0, host: '127.0.0.1' }, plugins: [react(), tailwind(), {
  name: 'request-still-page', resolveId: id => id === 'virtual:request-still' ? ID : undefined, load: id => id === ID ? virtual : undefined,
  configureServer(s) { s.middlewares.use(PAGE, async (_req, res) => {
    const html = await s.transformIndexHtml(PAGE, '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"></head><body style="margin:0"><div id="root"></div><script type="module" src="/@id/__x00__virtual:request-still"></script></body></html>');
    res.setHeader('content-type', 'text/html'); res.end(html);
  }); },
}] });
// Runs in the page: what stands there in every frame for 1.5 s, and the most each thing moved or changed its height.
const watch = async ([place, kind]) => {
  window.__draw(place, kind); await new Promise(done => setTimeout(done, 1000)); // once for what loads late
  window.__draw(place, kind);
  const card = () => document.querySelector(place === 'list' ? '.phone-asks > :first-child' : '[data-review-dialog]');
  const shown = el => !!el && el.checkVisibility({ visibilityProperty: true }), line = () => card().querySelector('.approval-req__foot');
  const read = () => ({ high: card().getBoundingClientRect().height, at: [...document.querySelectorAll('.kit-callout__actions button')].map(b => b.getBoundingClientRect().top),
    waits: [...card().querySelectorAll('.kit-callout__actions button')].filter(b => b.getAttribute('aria-disabled') === 'true' || b.disabled).length, line: shown(line()?.firstElementChild) });
  const from = read(); let high = 0, moved = 0, last = from; const began = performance.now();
  while (performance.now() - began < 1500) {
    await new Promise(done => requestAnimationFrame(done)); last = read();
    high = Math.max(high, Math.abs(last.high - from.high)); last.at.forEach((y, i) => { moved = Math.max(moved, Math.abs(y - from.at[i])); });
  }
  return { high: Math.round(high), moved: Math.round(moved), buttons: from.at.length, same: from.at.length === last.at.length, waited: from.waits, waits: last.waits, lineBefore: from.line, lineAfter: last.line };
};
// Runs in the page once the request stands there: the texts cut off at a side or never to be reached, and whether what is out of sight shows.
const readable = async (place) => {
  const card = document.querySelector({ list: '.phone-asks > :first-child', dialog: '[data-review-dialog]', floating: '[role=alertdialog]', join: '.pair-card' }[place]), cut = [];
  const boxes = el => { const out = []; for (let e = el.parentElement; e && e !== document.body; e = e.parentElement) if (getComputedStyle(e).overflowX !== 'visible' || getComputedStyle(e).overflowY !== 'visible') out.push(e); return out; };
  const inside = (r, el, both) => r.left >= -1 && r.right <= innerWidth + 1 && (!both || (r.top >= -1 && r.bottom <= innerHeight + 1)) && boxes(el).every(e => { const b = e.getBoundingClientRect(); return r.left >= b.left - 1 && r.right <= b.right + 1 && (!both || (r.top >= b.top - 1 && r.bottom <= b.bottom + 1)); });
  const rects = el => { const range = document.createRange(); range.selectNodeContents(el); return [...range.getClientRects()].filter(r => r.width > 0 && r.height > 0); };
  const parts = [...card.querySelectorAll('.kit-callout__title, .kit-callout__body :is(p, dt, dd, pre, label), .pair-card :is(h2, dt, dd, p)')].filter(el => el.textContent.trim() && el.checkVisibility({ visibilityProperty: true }) && !el.closest('.sr-only'));
  const allow = [...card.querySelectorAll('.kit-callout__actions button, .pair-card__decide button')].at(-1);
  const body = card.querySelector('.kit-callout__body') ?? card, b0 = allow.getBoundingClientRect();
  const below = parts.filter(el => rects(el).some(r => !inside(r, el, true))).length, answers = inside(b0, allow, true);
  const sign = () => { const el = card.querySelector('[data-more-below] > span'); const edge = el && boxes(el)[0].getBoundingClientRect().bottom; return !!el && inside(el.getBoundingClientRect(), el, true) && Math.abs(el.getBoundingClientRect().bottom - edge) <= 2; }, tops = () => [...card.querySelectorAll('.kit-callout__actions button, .pair-card__decide button')].map(b => b.getBoundingClientRect().top);
  const scroller = [card.querySelector('#attention-what'), body, card.querySelector('.approval-req')].find(el => el && /auto|scroll/.test(getComputedStyle(el).overflowY) && el.scrollHeight > el.clientHeight + 1);
  // What of the text itself is below the edge: a card that scrolls as one has its answers below the text too. (Without an end mark, all that scrolls.)
  const scrolls = scroller ? scroller.scrollHeight - scroller.clientHeight : 0, last = (scroller?.id === 'attention-what' ? scroller : body).querySelector('.more-below__end');
  const more = !scroller ? 0 : last ? Math.max(0, Math.round(last.getBoundingClientRect().top - scroller.getBoundingClientRect().bottom)) : scrolls, fits = (() => { const t = last?.parentElement ?? body, a = t.getBoundingClientRect(), b = (scroller ?? t).getBoundingClientRect(); return Math.min(a.bottom, b.bottom, innerHeight) - Math.max(a.top, b.top, 0) >= 3.5 * parseFloat(getComputedStyle(card.querySelector('.pair-card dl') ?? t).fontSize) + (card.matches('.pair-card') ? card.querySelector('dl').getBoundingClientRect().top - a.top : 0) - 1; })(), signBefore = sign(), high0 = card.getBoundingClientRect().height; let signAfter = false, still = true;
  if (scroller) { const before = tops(), by = scroller.contains(allow) ? scrolls : 0; scroller.scrollTop = scroller.scrollHeight; await new Promise(done => setTimeout(done, 200)); signAfter = sign();
    still = card.getBoundingClientRect().height === high0 && tops().every((y, i) => Math.abs(before[i] - by - y) <= 1); scroller.scrollTop = 0; await new Promise(done => setTimeout(done, 100)); signAfter ||= sign(); }
  for (const el of parts) {
    // (WebKit counts the spaces that hang out at a line's end into the line: a `pre`'s first line goes to its own box's edge at most.)
    el.scrollIntoView({ block: 'start' }); const first = rects(el)[0], head = first && el.tagName === 'PRE' ? { left: first.left, top: first.top, bottom: first.bottom, right: Math.min(first.right, el.getBoundingClientRect().right) } : first; if (head && !inside(head, el, true)) cut.push(`${el.tagName.toLowerCase()} "${el.textContent.trim().slice(0, 24)}" is never in sight`);
    el.scrollIntoView({ block: 'nearest' }); const name = `${el.tagName.toLowerCase()} "${el.textContent.trim().slice(0, 24)}"`, em = parseFloat(getComputedStyle(el).fontSize);
    // (Spaces at a line's end hang out of a `pre`: its own box and its overflow tell there.)
    if (!rects(el).length || (el.tagName === 'PRE' ? [el.getBoundingClientRect()].some(r => !inside(r, el, false)) || el.scrollWidth > el.clientWidth + 1 : rects(el).some(r => !inside(r, el, false)))) cut.push(`${name} is cut`);
    else if (el.tagName === 'DD' && el.getBoundingClientRect().width < 6 * em && rects(el).length > 4) cut.push(`${name} has ${Math.round(el.getBoundingClientRect().width)} px, ${rects(el).length} lines`);
  }
  return { more, fits, signBefore, signAfter, still, cut, below, answers, parts: parts.length, room: Math.round(body.clientHeight), high: Math.round(body.scrollHeight) };
};
// Runs in the page: whether the sign lies over the title or leaves no line of the text above it.
const covers = () => {
  const sign = document.querySelector('[data-more-below] > span'), title = document.querySelector('.kit-callout__title, .pair-card h2'), body = document.querySelector('.kit-callout__body, .pair-card dl');
  if (!sign) return { said: false, bad: false };
  const s = sign.getBoundingClientRect(), edge = Math.min(innerHeight, ...[...document.querySelectorAll('main, [data-review-dialog], [role=alertdialog], .approval-req, .pair-card')].filter(e => getComputedStyle(e).overflowY !== 'visible').map(e => e.getBoundingClientRect().bottom));
  const top = Math.max(title.getBoundingClientRect().bottom, body.getBoundingClientRect().top);
  return { said: true, bad: s.top < edge - 1 && s.bottom > 0 && s.top < top + parseFloat(getComputedStyle(body).fontSize) - 1, by: Math.round(top - s.top) };
};
// After 80 ms (150 where the card is drawn anew, as its sign comes only then) the sign should stand right; WebKit needed up to 90 ms, so a wrong one is asked again until it is right or a second has gone.
const settled = async (page, wrong, first = 80) => {
  const from = Date.now(); await page.waitForTimeout(first);
  for (;;) {
    const r = await page.evaluate(covers), ms = Date.now() - from; if (!wrong(r)) return { ...r, wrong: '' };
    if (ms >= 1000) return { ...r, wrong: `${r.by} px over, still after ${ms} ms` };
    await page.waitForTimeout(50);
  }
};
let browser, failed = 0, checks = 0;
const check = (ok, words) => { checks++; if (!ok) failed++; console.log(ok ? 'ok  ' : 'FAIL', words); };
try {
  await server.listen();
  const url = `http://127.0.0.1:${server.httpServer.address().port}${PAGE}`;
  browser = await launch(pw, { executablePath: process.env.CHROME, args: ['--no-sandbox'] });
  for (const lang of ['en', 'tr']) for (const scale of [1, 1.25, 1.5]) for (const width of [320, 1280]) {
    const page = await (await browser.newContext({ viewport: { width, height: 900 }, hasTouch: width === 320 })).newPage(); const errors = []; page.on('pageerror', e => errors.push(String(e)));
    await page.goto(`${url}?lang=${lang}&scale=${scale}`); await page.waitForFunction(() => window.__ready); await page.evaluate(() => document.fonts.ready);
    if (scale !== 1.25) for (const place of width === 320 ? ['list', 'dialog'] : ['dialog']) for (const kind of place === 'list' ? ['skip', 'start', 'plain'] : ['skip', 'start']) {
      const r = await page.evaluate(watch, [place, kind]), words = `${lang}, ${width} px, text ${scale}, ${place}, ${kind}`;
      check(r.high <= 0.5 && r.moved <= 0.5 && r.same && r.buttons > 1, `${words}: nothing moves while its answers get ready (height ${r.high} px, ${r.buttons} buttons ${r.moved} px)`);
      check(r.waited > 0 && r.waits === 0, `${words}: its answers waited and then are ready (${r.waited}, then ${r.waits})`);
      if (kind === 'skip') check(r.lineBefore && !r.lineAfter, `${words}: "Read it first" stands there while they wait and is not seen after`);
    }
    for (const high of [900, 568]) for (const [place, kind] of [['dialog', 'skip'], ['dialog', 'start'], ['dialog', 'settings'], ['dialog', 'long'], ...(width > 320 ? [['floating', 'plain'], ['floating', 'wordy']] : []), ['join', ''], ...(width === 320 && high === 900 ? [['list', 'skip'], ['list', 'start']] : [])]) {
      await page.setViewportSize({ width, height: high }); await page.evaluate(([p, k]) => window.__draw(p, k), [place, kind]);
      if (place === 'floating') await page.locator('[role=alertdialog]').waitFor({ timeout: 5000 }); await page.waitForTimeout(700);
      const r = await page.evaluate(readable, place), words = `${lang}, ${width} x ${high} px, text ${scale}, ${place}, ${kind}`;
      check(r.parts > 1 && !r.cut.length, `${words}: every word can be read (${r.cut.length ? r.cut.slice(0, 4).join('; ') : `${r.parts} texts`})`);
      if (place !== 'list') check(r.more > 0 && r.fits ? r.signBefore && !r.signAfter && r.still : !r.signBefore, `${words}: ${r.more > 0 && !r.fits ? `no room for a line above the sign, nothing said (${r.signBefore})` : r.more > 0 ? `${r.more} px of text below are said, until its end was in sight, and nothing moves (${r.signBefore}, ${r.signAfter}, ${r.still})` : `nothing below, nothing said (${r.signBefore})`}`);
      if (place === 'dialog' && width - 32 <= 17 * 16 * scale) check(!r.below || !r.answers, `${words}: no answer stands there before the text has been scrolled through (${r.below} texts out of sight)`);
      console.log(`     ${words}: ${r.below} texts out of sight, answers ${r.answers ? 'in sight' : 'below'}, body ${r.room} of ${r.high} px`);
    }
    // The lower edge at 0 to 90 px under the title: on a page that scrolls (Needs you) no sign is due at all, in a window never over the title.
    for (const [place, kind] of [['page', 'skip'], ['page', 'long'], ['dialog', 'skip'], ['dialog', 'long'], ['join', '']]) {
      await page.setViewportSize({ width, height: 900 }); await page.evaluate(([p, k]) => window.__draw(p, k), [place, kind]); await page.waitForTimeout(150);
      const bad = []; let said = 0;
      for (const under of [0, 6, 12, 18, 24, 30, 45, 60, 90]) {
        if (place === 'page') await page.evaluate(px => { const box = document.querySelector('main'); box.scrollTop += document.querySelector('.kit-callout__title').getBoundingClientRect().bottom + px - box.getBoundingClientRect().bottom; }, under);
        // (A window keeps its margins and, where its text scrolls alone, its answers: it is made lower until so much of the text is left.)
        else { let high = 900; for (let i = 0; i < 12; i++) { const off = await page.evaluate(px => { const body = document.querySelector('.kit-callout__body, .pair-card dl'), card = document.querySelector('.approval-req, .pair-card'); return Math.min(body.getBoundingClientRect().bottom, card.getBoundingClientRect().bottom) - document.querySelector('.kit-callout__title, .pair-card h2').getBoundingClientRect().bottom - px; }, under); if (Math.abs(off) <= 1 || high - off < 120) break; high = Math.round(high - off); await page.setViewportSize({ width, height: high }); } }
        const r = await settled(page, r => r.bad || (place === 'page' && r.said)); said += r.said; if (r.wrong) bad.push(`${under} px: ${r.wrong}`);
        // And a window that is as low from its first drawing.
        if (place !== 'page' && [6, 24, 45].includes(under)) {
          await page.evaluate(([p, k]) => window.__draw(p, k), [place, kind]);
          const first = await settled(page, r => r.bad, 150); if (first.wrong) bad.push(`${under} px, low from the start: ${first.wrong}`);
        }
      }
      check(!bad.length, `${lang}, ${width} px, text ${scale}, ${place}, ${kind}: the sign never lies over the title or the only line (${bad.join('; ') || `said at ${said} of 9`})`);
    }
    await page.setViewportSize({ width, height: 900 });
    check(!errors.length, `${lang}, ${width} px, text ${scale}: no page error${errors.length ? ` (${errors[0].slice(0, 200)})` : ''}`);
    await page.context().close();
  }
} finally { await browser?.close(); await server.close(); }
console.log(`${failed ? 'FAIL' : 'PASS'}: ${checks} checks${failed ? `, ${failed} red` : ''}`);
process.exit(failed ? 1 : 0);

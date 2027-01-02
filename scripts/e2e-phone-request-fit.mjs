// A request in the phone's bar on a small phone with large letters (t-19310): what is asked and both answers stand in sight together; what
// is too long for that has its answers under it, never before it; the box to write in stays. And where the machine does not trust the
// phone (t-19125), the way to be trusted. The agent's screen is drawn alone with the app's own styles. With the keyboard open the bar is one line, and no tap meant for
// something else answers (t-19410).
//   PW_DIR=<playwright-core parent> CHROME=<executable> [AGORA_SCREENSHOTS=<folder>] node scripts/e2e-phone-request-fit.mjs
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { mkdirSync } from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { launch } from './e2e-engine.mjs';
import { createServer } from './vite-server.mjs';

const shots = process.env.AGORA_SCREENSHOTS, web = join(fileURLToPath(new URL('..', import.meta.url)), 'apps/web'); if (shots) mkdirSync(shots, { recursive: true });
const at = (p) => import(pathToFileURL(p).href), need = createRequire(join(web, 'package.json'));
const react = (await at(need.resolve('@vitejs/plugin-react'))).default, tailwind = (await at(need.resolve('@tailwindcss/vite'))).default;
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const virtual = `
import { createElement as h } from 'react';
import { createRoot } from 'react-dom/client';
import { flushSync } from 'react-dom';
import { PhoneAgent } from '/src/phone/Phone.tsx';
import { AnswerHoldsProvider } from '/src/components/useAnswerGuard.ts';
import { MachineTrust } from '/src/components/TrustHint.tsx';
import { setLanguage, languageReady } from '/src/i18n.ts';
import { initTheme } from '/src/themes/store.ts';
import '/src/design/app.css';
import '/src/phone/phone.css';
const q = new URLSearchParams(location.search);
setLanguage(q.get('lang')); await languageReady(); initTheme();
document.documentElement.style.setProperty('--text-scale', q.get('scale'), 'important');
const agent = { id: 'n1/a1', name: 'claude · amber', accent: '', machine: 'office-workstation', machineId: 'n1', workspace: 'w', project: 'login-fix', state: 'needs-you', preview: '', terminal: false };
const machines = [{ id: 'n1', name: 'office-workstation', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }];
const plain = { id: 'n1/r1', node: 'n1', localId: 'r1', agentId: 'n1/a1', agentName: 'amber', action: 'Edit', detail: 'src/auth.rs', requestedAtMs: Date.now() - 120000, expiresAtMs: Date.now() + 600000 };
const long = { ...plain, action: 'Edit', detail: Array.from({ length: 6 }, (_, i) => 'src/a-folder-' + i).join('/') + '/auth.rs' };
const lines = Array.from({ length: 12 }, (_, i) => ({ id: i + 1, atMs: Date.now(), role: 'agent', kind: 'text', text: 'Line ' + (i + 1) + ' of the conversation.', path: '' })).concat({ id: 20, atMs: Date.now(), role: 'agent', kind: 'permission', text: 'Edit', path: '', approvalId: 'r1', outcome: 'pending' });
const source = { connect(on) { on(lines, true); return { close() {} }; } };
const hint = { machine: 'office-workstation', os: 'linux', binary: '/opt/agora/bin/agora', fingerprint: '3f:a1:9c:52:7e:d0:44:b8' };
let root;
window.__answers = []; window.__sent = [];
window.__draw = (kind) => { window.__answers = []; window.__sent = []; root?.unmount(); root = createRoot(document.getElementById('root')); const no = kind === 'ask' || kind === 'command';
  const trust = { ...hint, ...(kind === 'command' ? {} : { askApproval: async () => true }) };
  flushSync(() => root.render(h(MachineTrust.Provider, { value: () => no ? trust : undefined }, h(AnswerHoldsProvider, { listed: ['n1/r1'] }, h(PhoneAgent, { agent, agents: [agent], machines, approvals: kind === 'answered' ? [] : [kind === 'long' ? long : plain], untrusted: () => no, onResolve(x, ok) { window.__answers.push(ok); }, chatSource: source, sendPrompt: async (...a) => { window.__sent.push(1); return true; }, onOpen() {}, onBack() {} }))))); };
window.__ready = true;
`;
const PAGE = '/__phone-request-fit.html', ID = '\0virtual:phone-request-fit';
const server = await createServer({ root: web, configFile: false, logLevel: 'error', server: { port: 0, host: '127.0.0.1' }, plugins: [react(), tailwind(), { name: 'phone-request-fit-page', resolveId: (id) => id === 'virtual:phone-request-fit' ? ID : undefined, load: (id) => id === ID ? virtual : undefined,
  configureServer(s) { s.middlewares.use(PAGE, async (_q, res) => { const html = await s.transformIndexHtml(PAGE, '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"></head><body style="margin:0"><div id="root"></div><script type="module" src="/@id/__x00__virtual:phone-request-fit"></script></body></html>'); res.setHeader('content-type', 'text/html'); res.end(html); }); } }] });
const read = () => {
  const box = document.querySelector('.phone-dock') ?? document.querySelector('.phone-asks'), b = box.getBoundingClientRect();
  const seen = (el) => { const r = el?.getBoundingClientRect(); return !!r && r.top >= b.top - 1 && r.bottom <= Math.min(b.bottom, innerHeight) + 1; };
  const answers = [...box.querySelectorAll('.kit-callout__actions .kit-btn')], ask = [...box.querySelectorAll('.approval-req__ask, .approval-req__where, .approval-req__cmd')];
  const text = document.querySelector('.phone-pane form textarea').getBoundingClientRect(), top = document.querySelector('.phone__top').getBoundingClientRect().bottom;
  return { high: Math.round(b.height), of: innerHeight, more: box.scrollHeight - box.clientHeight, wide: Math.max(document.documentElement.scrollWidth - innerWidth, box.scrollWidth - box.clientWidth),
    answers: answers.length, answersSeen: answers.every(seen), asks: ask.length, askSeen: ask.every(seen), first: seen(box.querySelector('[data-trust-first] .kit-btn')), box: Math.round(Math.min(text.bottom, b.top) - Math.max(text.top, top)) };
};
// The round buttons of the composer: in sight as it stands, or a scroll of the screen away, never out of reach under the bar.
const buttons = () => {
  const list = [...document.querySelectorAll('.phone-pane form button')].filter((e) => e.getClientRects().length), edge = (document.querySelector('.phone-dock') ?? document.querySelector('.phone-asks'))?.getBoundingClientRect().top ?? innerHeight;
  const within = (e) => { const r = e.getBoundingClientRect(); return r.top >= document.querySelector('.phone__top').getBoundingClientRect().bottom - 1 && r.bottom <= Math.min(edge, innerHeight) + 1 && e.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)); };
  const now = list.every(within), main = document.querySelector('.phone__main'), was = main.scrollTop;
  const reached = list.every((e) => { e.scrollIntoView({ block: 'nearest' }); return within(e); }), by = main.scrollTop - was; main.scrollTop = was;
  return { count: list.length, now, reached, by };
};
const field = () => { const r = document.querySelector('.phone-pane form textarea').getBoundingClientRect(), edge = document.querySelector('.phone-dock').getBoundingClientRect().top; return Math.round(Math.min(r.bottom, edge) - Math.max(r.top, document.querySelector('.phone__top').getBoundingClientRect().bottom)); };
let browser, bad = 0; const check = (ok, what) => { if (!ok) bad++; console.log(ok ? 'ok  ' : 'FAIL', what); };
try {
  await server.listen(); browser = await launch(pw, { executablePath: process.env.CHROME, args: ['--no-sandbox'] });
  for (const lang of ['tr', 'en']) for (const [width, height] of [[320, 568], [320, 640], [360, 640], [375, 667], [390, 844]]) for (const scale of [1, 1.25, 1.5]) for (const colorScheme of ['light', 'dark']) {
    if ((width === 360 || width === 375) && scale > 1) continue; // these two at the normal size only
    const page = await (await browser.newContext({ viewport: { width, height }, hasTouch: true, colorScheme })).newPage(); const errors = []; page.on('pageerror', (e) => errors.push(String(e)));
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}${PAGE}?lang=${lang}&scale=${scale}`); await page.waitForFunction(() => window.__ready); await page.evaluate(() => document.fonts.ready);
    for (const kind of ['trusted', 'long', 'ask', 'command']) {
      await page.evaluate((k) => window.__draw(k), kind); await page.waitForTimeout(300);
      const r = await page.evaluate(read), what = `${lang} ${width}x${height} text ${scale} ${colorScheme} ${kind}`;
      console.log(`     ${what}: ${JSON.stringify(r)}`);
      if (shots) await page.screenshot({ path: join(shots, `phone-request-${what.replaceAll(' ', '-')}.png`) });
      check(r.wide <= 1, `${what}: nothing is wider than the screen (${r.wide})`);
      const c = await page.evaluate(buttons); console.log(`     ${what}: composer buttons ${JSON.stringify(c)}`);
      if (kind === 'trusted' || kind === 'long') check(c.count > 0 && c.reached, `${what}: the composer's buttons are in sight or a scroll away`);
      check(r.box >= 40, `${what}: the box to write in is still there (${r.box} px)`);
      if (kind === 'trusted') check(r.answers === 2 && r.answersSeen && r.asks >= 3 && r.askSeen, `${what}: what is asked and both answers stand in sight together (${r.high} of ${r.of} px, ${r.more} to scroll)`);
      if (kind === 'long') check(r.answers === 2 && (r.askSeen || !r.answersSeen), `${what}: no answer in sight before what is asked`);
      if (kind === 'ask' && scale === 1) check(r.first, `${what}: the way to be trusted stands in sight`);
      if (kind === 'ask' || kind === 'command') check(r.answers === 0, `${what}: no Allow and no Deny where the machine would refuse them`);
    }
    const at = `${lang} ${width}x${height} text ${scale} ${colorScheme}`;
    // A finger's own swipe, not the page's scroll: from the field upward (80 px), and the buttons are there to press.
    await page.evaluate(() => window.__draw('trusted')); await page.waitForTimeout(300);
    if (process.env.E2E_ENGINE === 'webkit') console.log(`     ${at}: no swipe tried, only Chromium takes one from a script`);
    else if (!(await page.evaluate(buttons)).now) {
      const y = await page.evaluate(() => Math.round(document.querySelector('.phone-pane form textarea').getBoundingClientRect().top + 20)), cdp = await page.context().newCDPSession(page);
      // The finger rests before it is lifted: a page that still glides takes the next tap as a stop, and the field gets no focus from it.
      // Touch events, not Input.synthesizeScrollGesture: that one moves nothing in the headless shell, not even a list that surely scrolls.
      const touch = (type, by) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x: width / 2, y: y - by }] });
      await touch('touchStart', 0); for (let by = 8; by <= 80; by += 8) { await touch('touchMove', by); await page.waitForTimeout(16); } for (let n = 0; n < 10; n++) { await touch('touchMove', 80); await page.waitForTimeout(16); } await touch('touchEnd'); await page.waitForTimeout(400);
      check((await page.evaluate(buttons)).now, `${at}: a swipe brings the composer's buttons into sight`);
      if (shots) await page.screenshot({ path: join(shots, `phone-request-${at.replaceAll(' ', '-')}-swiped.png`) });
    }
    // The keyboard open (t-19410), where the browser makes the page shorter (Android) and where it lies over it and only the seen part is
    // shorter (iOS, as the app hears of it: visualViewport). The seen height is made by hand: a headless browser has no keyboard.
    const board = height > 700 ? 336 : 260; // about the keyboard of such a phone
    const keys = (ios, open) => page.evaluate(([ios, h]) => { if (ios) { Object.defineProperty(window.visualViewport, 'height', { configurable: true, get: () => h }); window.visualViewport.dispatchEvent(new Event('resize')); } }, [ios, open ? height - board : height])
      .then(() => (ios ? undefined : page.setViewportSize({ width, height: open ? height - board : height }))).then(() => page.waitForTimeout(250));
    const state = () => page.evaluate(() => { const d = document.querySelector('.phone-dock'), b = d.querySelector('[data-dock-brief]'), r = b?.getBoundingClientRect(); const allow = [...d.querySelectorAll('.kit-callout__actions .kit-btn')].at(-1)?.getBoundingClientRect();
      return { line: !!b, focus: document.activeElement?.tagName, seen: Math.round(window.visualViewport.height), hit: !!b && b.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)), high: r?.height, answers: window.__answers.length, sent: window.__sent.length, top: d.scrollTop, allow: allow && [allow.left + allow.width / 2, allow.top + allow.height / 2] }; });
    const text = page.locator('.phone-pane form textarea');
    for (const ios of [false, true]) {
      const on = `${at} keyboard ${ios ? 'over' : 'under'} the page`;
      const open = async (kind) => { await page.evaluate((k) => window.__draw(k), kind); await page.waitForTimeout(900); if (kind === 'long') await page.evaluate(() => { const d = document.querySelector('.phone-dock'); d.scrollTop = d.scrollHeight; }); await text.tap(); await page.waitForFunction(() => document.activeElement?.tagName === 'TEXTAREA'); await keys(ios, true); };
      const tapAllow = async (s) => { if (s.allow) await page.touchscreen.tap(...s.allow); };
      await open('trusted'); let s = await state(); const px = await page.evaluate(field), c = await page.evaluate(buttons);
      console.log(`     ${on}: field ${px} px, line ${s.high} px, focus ${s.focus}, seen ${s.seen}, buttons ${JSON.stringify(c)}`);
      if (shots) await page.screenshot({ path: join(shots, `phone-request-${at.replaceAll(' ', '-')}-keys-${ios ? 'ios' : 'android'}.png`) });
      check(s.line && s.hit && s.high >= 44 && px >= 40 && c.reached, `${on}: the bar is one line, the field has room, its buttons are in sight or a scroll away`);
      await text.fill('hello'); const send = page.locator('.phone-pane form button[type=submit]'); await send.evaluate((e) => e.scrollIntoView({ block: 'nearest' })); await send.tap(); await page.waitForTimeout(200); s = await state();
      check(s.sent === 1 && s.answers === 0, `${on}: a tap on Send sends the text once and answers nothing (${s.sent}, ${s.answers})`);
      await open('trusted'); await page.locator('[data-dock-brief]').tap(); await keys(ios, false); await page.waitForFunction(() => !document.querySelector('[data-dock-brief]')); s = await state(); await tapAllow(s); let now = await state();
      check(!s.line && !!s.allow && now.answers === 0, `${on}: a tap on the line brings the request back, and a tap at once where Allow stands answers nothing`);
      await page.waitForTimeout(900); await tapAllow(await state()); now = await state(); check(now.answers === 1, `${on}: after the pause Allow answers, once (${now.answers})`);
      await open('long'); s = await state(); check(s.line && s.hit, `${on}: after a scroll to the answers of a long request the line in sight is still the first`);
      const log = await page.evaluate(() => { const r = document.querySelector('.phone__main').getBoundingClientRect(); return [r.left + r.width / 2, r.top + 6]; });
      await page.touchscreen.tap(...log); await page.evaluate(() => document.activeElement?.blur()); await keys(ios, false); await page.waitForFunction(() => !document.querySelector('[data-dock-brief]')); s = await state(); await tapAllow(s); now = await state();
      check(s.top === 0 && now.answers === 0, `${on}: a tap on the conversation brings it back from its top, and answers nothing`);
      await keys(ios, false); if (ios) await page.evaluate(() => { delete window.visualViewport.height; });
    }
    await page.evaluate(() => window.__draw('answered')); await page.waitForTimeout(300);
    check((await page.evaluate(buttons)).now, `${at}: once it is answered the composer is whole again without a scroll`);
    check(!errors.length, `${lang} ${width}x${height} text ${scale} ${colorScheme}: no page error ${errors[0]?.slice(0, 200) ?? ''}`); await page.context().close();
  }
} finally { await browser?.close(); await server.close(); }
console.log(bad ? `FAIL ${bad}` : 'PASS'); process.exit(bad ? 1 : 0);

// A request in the phone's bar on a small phone with large letters (t-19310): what is asked and both answers stand in sight together; what
// is too long for that has its answers under it, never before it; the box to write in stays. And where the machine does not trust the
// phone (t-19125), the way to be trusted. The agent's screen is drawn alone with the app's own styles.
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
window.__draw = (kind) => { root?.unmount(); root = createRoot(document.getElementById('root')); const no = kind === 'ask' || kind === 'command';
  const trust = { ...hint, ...(kind === 'command' ? {} : { askApproval: async () => true }) };
  flushSync(() => root.render(h(MachineTrust.Provider, { value: () => no ? trust : undefined }, h(PhoneAgent, { agent, agents: [agent], machines, approvals: kind === 'answered' ? [] : [kind === 'long' ? long : plain], untrusted: () => no, onResolve() {}, chatSource: source, sendPrompt: async () => true, onOpen() {}, onBack() {} })))); };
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
let browser, bad = 0; const check = (ok, what) => { if (!ok) bad++; console.log(ok ? 'ok  ' : 'FAIL', what); };
try {
  await server.listen(); browser = await launch(pw, { executablePath: process.env.CHROME, args: ['--no-sandbox'] });
  for (const lang of ['tr', 'en']) for (const [width, height] of [[320, 568], [320, 640], [390, 844]]) for (const scale of [1, 1.25, 1.5]) for (const colorScheme of ['light', 'dark']) {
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
      // Touch events, not Input.synthesizeScrollGesture: that one moves nothing in the headless shell, not even a list that surely scrolls.
      const touch = (type, by) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: type === 'touchEnd' ? [] : [{ x: width / 2, y: y - by }] });
      await touch('touchStart', 0); for (let by = 8; by <= 80; by += 8) { await touch('touchMove', by); await page.waitForTimeout(16); } await touch('touchEnd'); await page.waitForTimeout(400);
      check((await page.evaluate(buttons)).now, `${at}: a swipe brings the composer's buttons into sight`);
      if (shots) await page.screenshot({ path: join(shots, `phone-request-${at.replaceAll(' ', '-')}-swiped.png`) });
    }
    await page.evaluate(() => window.__draw('answered')); await page.waitForTimeout(300);
    check((await page.evaluate(buttons)).now, `${at}: once it is answered the composer is whole again without a scroll`);
    check(!errors.length, `${lang} ${width}x${height} text ${scale} ${colorScheme}: no page error ${errors[0]?.slice(0, 200) ?? ''}`); await page.context().close();
  }
} finally { await browser?.close(); await server.close(); }
console.log(bad ? `FAIL ${bad}` : 'PASS'); process.exit(bad ? 1 : 0);

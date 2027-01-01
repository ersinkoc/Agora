// t-16991: a request answered with the keyboard goes, and the keyboard keeps its place: the next card itself takes the focus (never one
// of its answers), and the page's title when none is left. The real window with made-up requests on Home, All, one request's page, the
// side panel, Machines and the phone; answers go to this page only. Enter is pressed again out of habit, at once and after the dwell:
// it must answer nothing, and neither does Enter held down. A press of the pointer moves nothing. `real` is Home with a real hub, node and (fake) agents: there the page
// changes once more after the last answer, when the agent does not wait any more.
//
//   cargo build --bins --locked
//   (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir containing node_modules/playwright-core> CHROME=<chromium> [E2E_ENGINE=webkit] [AGORA_TEST_BINARY=<agora>] node scripts/e2e-request-focus.mjs
import { createRequire } from 'node:module';
import { pressAnswer } from './e2e-frame.mjs';
import { writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { engine, launch } from './e2e-engine.mjs';
import { serveBuild } from './vite-server.mjs';

const pw = createRequire(join(resolve(process.env.PW_DIR ?? '.'), 'x.js'))('playwright-core');
const html = `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Request focus</title><link rel="icon" href="data:,"><script>localStorage.setItem('ui.language','en');</script></head>
<body><div id="root"></div><script type="module">
import { createElement as h, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { Shell } from '/src/shell/Shell.tsx';
import { PLACES } from '/src/shell/places.tsx';
import { AnswerHoldsProvider } from '/src/components/useAnswerGuard.ts';
import { Details } from '/src/components/Inspector.tsx';
import { NetworkView } from '/src/components/NetworkView.tsx';
import { PhoneHome } from '/src/phone/PhoneHome.tsx';
import { HOME_NEEDS_ALL, homeNeedsItem } from '/src/net/homeQueue.ts';
import { demoAgents, demoMachines, galleryPairing } from '/src/fixtures.ts';
import { initTheme } from '/src/themes/store.ts';
import { setLanguage } from '/src/i18n.ts';
import '/src/design/app.css';
initTheme(); setLanguage('en');
const at = new URLSearchParams(location.search).get('at');
const t0 = Date.now();
window.calls = [];
const ask = (n, d) => ({ id: 'n1/p' + n, node: 'n1', localId: 'p' + n, agentId: 'a1', agentName: 'claude · amber', machineName: 'laptop',
  action: 'run_command', detail: d, expiresAtMs: t0 + 600000 + n });
const fleet = demoAgents.filter((a) => a.id === 'a1').map((a) => ({ ...a, state: 'needs-you' }));
const later = () => new Promise((done) => setTimeout(done, 150));
function Fixture() {
  const [asks, setAsks] = useState(at === 'machines' ? [] : [ask(1, 'cargo test'), ask(2, 'npm test')]);
  const [joins, setJoins] = useState(at === 'one' ? [] : galleryPairing.cards.slice(0, 1).flatMap((c) => (at === 'machines' ? [c, { ...c, id: c.id + '-2', name: 'desk' }] : [c]))
    .map((c) => ({ ...c, nameTaken: false, expiresMs: t0 + 600000 })));
  const resolve = async (a) => { window.calls.push(a.id); await later(); setAsks((all) => all.filter((x) => x.id !== a.id)); return true; };
  const pairing = { ...galleryPairing, cards: joins, onAnswer: async (c) => { window.calls.push(c.id); await later(); setJoins((all) => all.filter((x) => x.id !== c.id)); return 'ok'; } };
  const own = { agents: fleet, machines: demoMachines, approvals: asks, pairing, onResolve: resolve };
  const body = at === 'phone' ? h(PhoneHome, { ...own, link: 'live', onOpen() {} })
    : at === 'side' ? h('main', null, h('h2', null, 'Agents'), h('aside', null, h('h2', null, 'Needs you'), h(Details, { tab: 'needs', attention: [], changed: [], boards: [], messages: [], onOpen() {}, ...own })))
    : h(Shell, { places: PLACES, start: null, end: null, props: {
      state: { fleet, machines: demoMachines, approvals: asks, attention: [], changed: [], messages: [], boards: [], projects: [], now: t0, link: 'live' }, sources: {},
      actions: { openAgent() {}, pairing, resolve }, host: { workspace: () => null, panel: () => null, agentList: () => null,
        machine: () => h(NetworkView, { machines: demoMachines, agents: fleet, hubName: 'localhost', pairing, fleetLines: true }), machineList: (list) => h(NetworkView, { machines: demoMachines, agents: fleet, hubName: 'localhost', pairing, fleetLines: true, list }) },
      nav: { place: at === 'machines' ? 'machines' : 'home', item: at === 'all' ? HOME_NEEDS_ALL : at === 'one' ? homeNeedsItem('n1/p1') : undefined, go() {} } } });
  return h(AnswerHoldsProvider, { listed: asks.map((a) => a.id) }, body);
}
createRoot(document.getElementById('root')).render(h(Fixture));
</script></body></html>`;

const server = await serveBuild({ name: 'request-focus', html });
const browser = await launch(pw, { executablePath: process.env.CHROME, headless: true });
const CARD = '.approval-req, .pair-card, [data-needs-page]';
let bad = 0;
const check = (ok, what, got) => { if (!ok) bad++; console.log(`${ok ? 'ok  ' : 'FAIL'} ${engine}: ${what}${ok ? '' : ` (${JSON.stringify(got)})`}`); };

const where = (page) => page.evaluate((cards) => {
  const el = document.activeElement;
  return { tag: el.tagName, card: el.matches(cards), inCard: !!el.closest(cards), text: (el.textContent ?? '').slice(0, 40), calls: window.calls.length, left: document.querySelectorAll(cards).length };
}, CARD);
const open = async (at) => {
  const page = await browser.newPage({ viewport: at === 'phone' ? { width: 390, height: 844 } : { width: 1440, height: 900 } });
  page.on('pageerror', (e) => check(false, `${at}: page error`, e.message));
  await page.goto(`http://127.0.0.1:${server.port}/__request-focus.html?at=${at}`);
  await page.locator(CARD).first().waitFor();
  return page;
};
const ready = (button) => button.evaluate(async (el) => {
  const until = performance.now() + 5000;
  while ((el.disabled || el.getAttribute('aria-disabled') === 'true') && performance.now() < until) await new Promise(requestAnimationFrame);
});
// The first card's answer, reached and pressed with the keyboard.
const answer = async (page) => {
  const card = page.locator(CARD).first();
  const join = await card.evaluate((el) => el.matches('.pair-card'));
  const deny = card.getByRole('button', { name: 'Deny', exact: true });
  await ready(deny);
  await page.keyboard.press('Shift');
  await deny.focus();
  await page.keyboard.press('Enter');
  return join;
};
const gone = (page, left) => page.waitForFunction(([cards, n]) => document.querySelectorAll(cards).length === n, [CARD, left], { timeout: 5000 });

// Two real requests on the real Home, each denied with Enter. The focus is read when everything the answer changes has been drawn.
const real = async () => {
  const stack = await startStack({ binary: process.env.AGORA_TEST_BINARY });
  try {
    const { page, run, home, proj, origin, bin, errors } = stack;
    page.setDefaultTimeout(20_000);
    const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
    writeFileSync(join(home, 'manifests/request-focus.toml'),
      `kind = "request-focus"\ndisplay_name = "Focus fixture"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = ${JSON.stringify([fake, '--adapter', '--scopes'])}\n`);
    for (const word of ['one', 'two']) {
      const id = run(['agent', 'start', 'request-focus', '--cwd', proj]).match(/agent-\d+/)?.[0];
      run(['agent', 'prompt', id, `ask:run_command echo ${word}`]);
    }
    await page.goto(`${origin}/#/home`);
    const cards = page.locator('main .approval-req');
    await cards.nth(1).waitFor();
    for (let left = 1; left >= 0; left--) {
      const deny = cards.first().getByRole('button', { name: 'Deny', exact: true });
      await ready(deny);
      await page.keyboard.press('Shift');
      await deny.focus();
      await page.keyboard.press('Enter');
      await page.waitForFunction((n) => document.querySelectorAll('main .approval-req').length === n && !document.querySelector('.home-asks__waiting'), left);
      await page.waitForTimeout(500);
      const then = await page.evaluate(() => { const el = document.activeElement; return { tag: el.tagName, card: el.matches('.approval-req'), text: (el.textContent ?? '').slice(0, 40) }; });
      check(left ? then.card : ['H1', 'H2'].includes(then.tag), `real: ${left} left, the focus is on ${left ? 'the next card' : 'the title of the page that stays'}`, then);
    }
    check(!errors.length, 'real: no page error', errors);
  } finally {
    await stack.close();
  }
};

const places = (process.env.ONLY ?? 'home,all,one,side,machines,phone,real').split(',');
try {
  if (places.includes('real')) await real();
  for (const at of places.filter((p) => p !== 'real')) {
    const page = await open(at);
    const total = at === 'one' ? 2 : await page.locator(CARD).count();
    for (let left = total - 1; left >= 0; left--) {
      const calls = await page.evaluate(() => window.calls.length);
      await answer(page);
      await page.keyboard.press('Enter');
      if (left === 0 || at !== 'one') await gone(page, left);
      else await page.locator('[data-needs-page]').waitFor({ state: 'detached' });
      await page.keyboard.press('Enter');
      const then = await where(page);
      check(left ? then.card : ['H1', 'H2', 'MAIN'].includes(then.tag), `${at}: ${left} left, the focus is on ${left ? 'the next card' : `the page (${then.tag})`}`, then);
      await page.waitForTimeout(800);
      await page.keyboard.press('Enter');
      await page.keyboard.press('Space');
      const after = await where(page);
      check(after.calls === calls + 1, `${at}: ${left} left, Enter pressed again answered nothing`, after);
      if (left) {
        await page.keyboard.press(engine === 'webkit' && process.platform === 'darwin' ? 'Alt+Tab' : 'Tab');
        const next = await where(page);
        check(next.inCard && !next.card, `${at}: ${left} left, Tab goes on inside that card`, next);
      }
    }
    await page.close();

    // Enter held down on the first card's answer (a keyboard repeats it), through the change to the next card: that answers one request only.
    const held = await open(at);
    const first = held.locator(CARD).first().getByRole('button', { name: 'Deny', exact: true });
    await ready(first);
    await held.keyboard.press('Shift');
    await first.focus();
    for (let i = 0; i < 60; i++) { await held.keyboard.down('Enter'); await held.waitForTimeout(35); }
    await held.keyboard.up('Enter');
    const one = await where(held);
    check(one.calls === 1 && (at === 'one' || one.left === total - 1), `${at}: Enter held down for 2 s answers one request only`, one);
    await held.close();

    const mouse = await open(at);
    const deny = mouse.locator(CARD).first().getByRole('button', { name: 'Deny', exact: true });
    await ready(deny);
    await pressAnswer(deny);
    if (at === 'one') await mouse.locator('[data-needs-page]').waitFor({ state: 'detached' });
    else await gone(mouse, total - 1);
    const then = await where(mouse);
    check(!then.card && !['H1', 'H2'].includes(then.tag), `${at}: a press of the pointer moves nothing`, then);
    await mouse.close();
  }
} finally {
  await browser.close();
  await server.close?.();
}
console.log(bad ? `FAILED: ${bad}` : 'PASS');
process.exit(bad ? 1 : 0);

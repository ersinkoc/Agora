// t-959 / macOS F2: the real request components share one floating slot. A local Vite fixture supplies fake requests and answer
// callbacks only: no hub, node, saved browser profile or device key is used. It checks join -> approval -> address, a join arriving
// behind an open approval/address, Later, failed answers and the count of other requests, then captures each state in both themes.
// t-969 also checks the join switch's advisory for a loopback-only listener, including older hubs that report no listener information.
//
//   (cd apps/web && npm ci)
//   PW_DIR=<dir containing node_modules/playwright-core> CHROME=<chromium> node scripts/e2e-request-cards.mjs [proof-directory]
// PW_DIR and CHROME default to this Mac's Codex runtime and Google Chrome. AGORA_PROOF_DIR (or AGORA_SCREENSHOTS) sets the output;
// otherwise receipts and screenshots go under ~/.cache/request-cards/. The temporary HTML under apps/web is removed in finally.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, unlinkSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { launch } from './e2e-engine.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const out = resolve(process.env.AGORA_PROOF_DIR ?? process.env.AGORA_SCREENSHOTS ?? process.argv[2]
  ?? join(homedir(), '.cache/request-cards', `${Date.now()}-${process.pid}`));
const pwDir = process.env.PW_DIR ?? join(homedir(), '.cache/codex-runtimes/codex-primary-runtime/dependencies/node');
const chrome = process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const requireWeb = createRequire(join(web, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')).href);
const pw = createRequire(join(resolve(pwDir), 'x.js'))('playwright-core');
const fixtureName = `request-cards-${process.pid}-${randomUUID()}.html`;
const fixtureFile = join(web, fixtureName);
const dialogs = '[role="dialog"]:visible, [role="alertdialog"]:visible';
const joinTitle = 'A new machine wants to join';
const addressTitle = "Confirm your Agora's address";
const checks = [];
const shots = [];
const errors = [];
const unexpectedRequests = [];
let server;
let browser;
let fixtureWritten = false;

const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Request cards</title><link rel="icon" href="data:,">
<script>localStorage.setItem('agora.attention.mode','modal');localStorage.setItem('agora.attention.notify','off');localStorage.setItem('ui.language','en');</script>
</head><body><div id="root"></div><script type="module">
import { createElement as h, useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { AttentionLayer } from '/src/components/AttentionLayer.tsx';
import { PairRequest } from '/src/components/PairRequest.tsx';
import { PairWindowControl } from '/src/components/Pairing.tsx';
import { HubRecordCard } from '/src/components/HubRecordCard.tsx';
import { initTheme } from '/src/themes/store.ts';
import { setLanguage } from '/src/i18n.ts';
import '/src/design/app.css';
initTheme();
setLanguage('en');
const scenario = new URLSearchParams(location.search).get('scenario') || 'order';
const makePair = (id) => ({ id, kind: 'machine', name: id === 'join-one' ? 'test-laptop' : 'test-workstation',
  os: 'linux', address: '192.0.2.24', number: '482193', expiresMs: Date.now() + 600000 });
const draft = { groupId: 'fixture-group', epoch: 1, serial: 1, hubName: 'workspace-hub',
  addresses: ['wss://192.0.2.10:7444'], caFingerprint: 'a1'.repeat(32), issuedAtMs: 1 };
const agent = { id: 'fixture/agent-one', name: 'codex · teal', kind: 'codex', accent: 'var(--agent-teal)',
  machine: 'test-machine', workspace: '/fixture/work', project: 'fixture', state: 'needs-you', preview: '' };
const approval = { id: 'fixture/request-one', node: 'fixture', localId: 'request-one', agentId: agent.id,
  agentName: agent.name, machineName: agent.machine, action: 'run_command', detail: 'npm test', expiresAtMs: 0 };
function Fixture() {
  const [pairs, setPairs] = useState(() => scenario === 'order' ? [makePair('join-one')] : []);
  const [calls, setCalls] = useState([]);
  const [attempts, setAttempts] = useState(0);
  const record = (value) => setCalls((old) => [...old, value]);
  useEffect(() => {
    window.__requestCards = {
      addJoin: (id) => setPairs((old) => [...old, makePair(id)]),
      state: { pairs: pairs.map((p) => p.id), calls, attempts },
    };
  }, [pairs, calls, attempts]);
  const before = pairs.map((request) => ({ key: 'pair:' + request.id, render: (more, done) => h(PairRequest, {
    request, moreWaiting: more,
    onLater: () => { record('later:' + request.id); done(); },
    onAnswer: async (approved, replace) => { record('pair:' + request.id + ':' + approved + ':' + replace); done(true); return 'ok'; },
  }) }));
  // The pair is deliberately in both inputs, as in the actual app: only its full card may render or count in the queue.
  const items = [...pairs.map((card) => ({ kind: 'pair', key: 'pair:' + card.id, card })),
    ...(scenario === 'address-later' ? [] : [{ kind: 'approval', key: approval.id, approval, agent }])];
  const after = { key: 'address:fixture:1:1', render: (more, done) => h(HubRecordCard, {
    draft, moreWaiting: more,
    onLater: () => { record('later:address'); done(); },
    onConfirm: async () => { record('address'); done(true); return undefined; },
  }) };
  return h('main', { className: 'min-h-screen bg-surface-0 p-8 text-ink' },
    h('header', { className: 'mb-6 border-b border-line pb-4' }, h('h1', { className: 'm-0 text-xl font-semibold' }, 'Request cards'),
      h('p', { className: 'mt-2 text-sm text-muted' }, 'A test workspace with local sample requests. No machine is contacted.')),
    h('section', { className: 'max-w-xl rounded-m border border-line bg-surface-1 p-4' },
      h('h2', { className: 'm-0 text-sm font-semibold' }, 'Workspace'),
      h('p', { className: 'mt-2 text-sm text-muted' }, 'One request stays in place while other requests wait.')),
    h('output', { id: 'fixture-proof', hidden: true }, JSON.stringify({ calls, attempts })),
    h(AttentionLayer, { items, before, after,
      onResolve: async (_approval, approved) => {
        const next = attempts + 1; setAttempts(next);
        if (scenario === 'failed-answer' && next === 1) { record('approval:failed'); return false; }
        record('approval:' + approved); return true;
      },
      onReview: () => record('unexpected-review'),
    }));
}
function PairWindowFixture() {
  const [, binding, initial] = scenario.split('-');
  const [open, setOpen] = useState(initial === 'open');
  const [calls, setCalls] = useState([]);
  const record = (value) => setCalls((old) => [...old, value]);
  useEffect(() => { window.__requestCards = { state: { open, calls } }; }, [open, calls]);
  const ui = { cards: [], recent: [], offline: false,
    ...(binding === 'absent' ? {} : { loopbackOnly: binding === 'true' }),
    window: { open, closesAtMs: Date.now() + 600000, pending: 0 },
    onAnswer: async () => 'ok',
    onOpen: async () => { record('open'); setOpen(true); return true; },
    onClose: async () => { record('close'); setOpen(false); return true; },
  };
  return h('main', { className: 'min-h-screen bg-surface-0 p-8 text-ink' },
    h('header', { className: 'mb-6 border-b border-line pb-4' }, h('h1', { className: 'm-0 text-xl font-semibold' }, 'Join a machine'),
      h('p', { className: 'mt-2 text-sm text-muted' }, 'A test switch with sample listener information. No machine is contacted.')),
    h('section', { className: 'max-w-xl rounded-m border border-line bg-surface-1 p-4' }, h(PairWindowControl, { ui, intro: true })));
}
createRoot(document.getElementById('root')).render(h(scenario.startsWith('loopback-') ? PairWindowFixture : Fixture));
window.__requestCardsOverlaps = [];
const observe = () => {
  const shown = [...document.querySelectorAll('[role="dialog"], [role="alertdialog"]')]
    .filter((e) => e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden');
  if (shown.length > 1) window.__requestCardsOverlaps.push(shown.map((e) => e.textContent));
};
new MutationObserver(observe).observe(document.body, { childList: true, subtree: true, attributes: true });
observe();
</script></body></html>`;

const check = (condition, name) => {
  assert.ok(condition, name);
  checks.push(name);
  console.log('ok  ' + name);
};
const settle = (page) => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
const state = (page) => page.evaluate(() => window.__requestCards.state);
const screenshot = async (page, name, theme) => {
  await page.evaluate(() => document.fonts.ready);
  await settle(page);
  const file = join(out, `${name}-${theme}.png`);
  await page.screenshot({ path: file, animations: 'disabled' });
  shots.push(file);
};
const one = async (page, name, label) => {
  const card = page.getByRole('dialog', { name, exact: true });
  await card.waitFor();
  check(await page.locator(dialogs).count() === 1, label + ': exactly one request dialog');
  return card;
};
const approvalCard = async (page, label) => {
  const card = page.getByRole('alertdialog');
  await card.waitFor();
  check(await page.locator(dialogs).count() === 1 && await card.getByRole('button', { name: 'Allow', exact: true }).count() === 1,
    label + ': the plain approval is the only dialog');
  return card;
};
const waiting = async (card, count) => {
  const text = `${count} more waiting`;
  await card.getByText(text, { exact: true }).waitFor();
};
const noOverlap = async (page, label) => {
  check((await page.evaluate(() => window.__requestCardsOverlaps)).length === 0, label + ': no transient overlapping dialogs');
};
const open = async (theme, scenario) => {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: theme,
    reducedMotion: 'reduce', locale: 'en-US' });
  await context.route('**/*', (route) => {
    const url = new URL(route.request().url());
    if (url.origin === server.resolvedUrls.local[0].replace(/\/$/, '') || ['data:', 'blob:'].includes(url.protocol)) return route.continue();
    unexpectedRequests.push(url.href);
    return route.abort();
  });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  page.on('pageerror', (e) => errors.push(`${theme}/${scenario}: ${e.message}`));
  await page.goto(`${server.resolvedUrls.local[0]}${fixtureName}?scenario=${scenario}`);
  await page.bringToFront();
  await page.waitForFunction(() => !!window.__requestCards);
  await page.waitForFunction((wanted) => document.documentElement.dataset.theme === wanted, theme);
  return { context, page };
};

mkdirSync(out, { recursive: true });
try {
  writeFileSync(fixtureFile, html, { flag: 'wx' });
  fixtureWritten = true;
  server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error',
    server: { host: '127.0.0.1', port: 0, fs: { allow: [root] } } });
  await server.listen();
  browser = await launch(pw, { executablePath: chrome, args: ['--no-sandbox'] });
  for (const theme of ['dark', 'light']) {
    const normal = await open(theme, 'order');
    try {
      const { page } = normal;
      const joinCard = await one(page, joinTitle, `${theme}/join`);
      await waiting(joinCard, 2);
      check(await page.getByRole('alertdialog').count() === 0 && await page.getByRole('dialog', { name: addressTitle }).count() === 0,
        theme + ': duplicate pair attention and address cards stay hidden');
      await screenshot(page, 'queue-join', theme);
      await joinCard.getByRole('button', { name: 'Numbers match…', exact: true }).click();
      await joinCard.getByRole('button', { name: 'Yes, the numbers match', exact: true }).click();
      const approval = await approvalCard(page, `${theme}/approval`);
      await waiting(approval, 1);
      await screenshot(page, 'queue-approval', theme);
      await approval.getByRole('button', { name: 'Allow', exact: true }).click();
      const address = await one(page, addressTitle, `${theme}/address`);
      await screenshot(page, 'queue-address', theme);
      await address.getByRole('button', { name: 'Confirm', exact: true }).click();
      await page.waitForFunction(() => document.querySelectorAll('[role="dialog"], [role="alertdialog"]').length === 0);
      assert.deepEqual((await state(page)).calls, ['pair:join-one:true:false', 'approval:true', 'address']);
      check(true, theme + ': successful callbacks advance join -> approval -> address once');
      await noOverlap(page, theme + '/order');
    } finally { await normal.context.close(); }

    const arrivals = await open(theme, 'arrival');
    try {
      const { page } = arrivals;
      let approval = await approvalCard(page, `${theme}/arrival-start`);
      await waiting(approval, 1);
      await page.evaluate(() => window.__requestCards.addJoin('join-two'));
      await waiting(approval, 2);
      await settle(page);
      check(await page.locator('.pair-card').count() === 0 && await page.locator(dialogs).count() === 1,
        theme + ': an arriving join does not replace an open approval');
      await screenshot(page, 'arrival-behind-approval', theme);
      await approval.getByRole('button', { name: 'Allow', exact: true }).click();
      const joinCard = await one(page, joinTitle, `${theme}/arrival-next`);
      await waiting(joinCard, 1);
      await joinCard.getByRole('button', { name: 'Later', exact: true }).click();
      const address = await one(page, addressTitle, `${theme}/arrival-address`);
      await page.evaluate(() => window.__requestCards.addJoin('join-three'));
      await waiting(address, 1);
      await settle(page);
      check(await page.locator('.pair-card').count() === 0 && await page.locator(dialogs).count() === 1,
        theme + ': an arriving join does not replace the address card');
      await screenshot(page, 'arrival-behind-address', theme);
      await address.getByRole('button', { name: 'Confirm', exact: true }).click();
      const nextJoin = await one(page, joinTitle, `${theme}/arrival-after-address`);
      await nextJoin.getByRole('button', { name: 'Later', exact: true }).click();
      await page.waitForFunction(() => document.querySelectorAll('[role="dialog"], [role="alertdialog"]').length === 0);
      assert.deepEqual((await state(page)).calls, ['approval:true', 'later:join-two', 'address', 'later:join-three']);
      check(true, theme + ': Later advances the queue without answering a join');
      await noOverlap(page, theme + '/arrival');
    } finally { await arrivals.context.close(); }

    const failed = await open(theme, 'failed-answer');
    try {
      const { page } = failed;
      let approval = await approvalCard(page, `${theme}/failed-start`);
      await approval.getByRole('button', { name: 'Allow', exact: true }).click();
      await page.waitForFunction(() => window.__requestCards.state.attempts === 1);
      await settle(page);
      approval = await approvalCard(page, `${theme}/failed-stays`);
      check(await page.getByRole('dialog', { name: addressTitle }).count() === 0,
        theme + ': a failed approval keeps its place');
      await approval.getByRole('button', { name: 'Allow', exact: true }).click();
      await one(page, addressTitle, `${theme}/retry-succeeded`);
      assert.deepEqual((await state(page)).calls, ['approval:failed', 'approval:true']);
      await noOverlap(page, theme + '/failed-answer');
    } finally { await failed.context.close(); }

    const addressLater = await open(theme, 'address-later');
    try {
      const { page } = addressLater;
      const address = await one(page, addressTitle, `${theme}/address-later`);
      await address.getByRole('button', { name: 'Not now', exact: true }).click();
      await page.waitForFunction(() => document.querySelectorAll('[role="dialog"], [role="alertdialog"]').length === 0);
      assert.deepEqual((await state(page)).calls, ['later:address']);
      check(true, theme + ': Not now dismisses the address card without confirming it');
      await noOverlap(page, theme + '/address-later');
    } finally { await addressLater.context.close(); }

    for (const binding of ['true', 'false', 'absent']) {
      for (const initial of ['closed', 'open']) {
        const scenario = `loopback-${binding}-${initial}`;
        const switched = await open(theme, scenario);
        try {
          const { page } = switched;
          const control = page.getByRole('group', { name: 'New machines', exact: true });
          await control.waitFor();
          const advice = control.locator('[data-pair-loopback]');
          const shown = binding === 'true';
          check(await advice.count() === (shown ? 1 : 0)
            && (!shown || (await advice.textContent()).startsWith('Your Agora accepts direct connections only from the computer it runs on.')),
          `${theme}/${scenario}: advisory appears only for reported loopback-only listeners`);
          const initiallyOpen = initial === 'open';
          const button = control.getByRole('button', { name: initiallyOpen ? 'Close' : 'Allow a new machine to join', exact: true });
          check(await button.isEnabled(), `${theme}/${scenario}: the advisory leaves the switch enabled`);
          if (shown) await screenshot(page, `pair-window-loopback-${initial}`, theme);
          await button.click();
          await page.waitForFunction((wanted) => window.__requestCards.state.open === wanted, !initiallyOpen);
          await settle(page);
          assert.deepEqual((await state(page)).calls, [initiallyOpen ? 'close' : 'open']);
          check(await advice.count() === (shown ? 1 : 0)
            && await control.getByRole('button', { name: initiallyOpen ? 'Allow a new machine to join' : 'Close', exact: true }).isEnabled(),
          `${theme}/${scenario}: Open and Close keep their behavior and advisory state`);
        } finally { await switched.context.close(); }
      }
    }
  }
  assert.deepEqual(errors, [], 'fixture page errors');
  assert.deepEqual(unexpectedRequests, [], 'requests outside the disposable fixture origin');
  writeFileSync(join(out, 'proof.json'), JSON.stringify({ passed: true, checks, screenshots: shots, errors, unexpectedRequests }, null, 2) + '\n');
  console.log(`PASS: ${checks.length} request-card checks; ${shots.length} screenshots; ${out}`);
} catch (error) {
  writeFileSync(join(out, 'proof.json'), JSON.stringify({ passed: false, error: String(error.stack ?? error), checks, screenshots: shots,
    errors, unexpectedRequests }, null, 2) + '\n');
  throw error;
} finally {
  try { await browser?.close(); } finally {
    try { await server?.close(); } finally {
      if (fixtureWritten && existsSync(fixtureFile)) unlinkSync(fixtureFile);
    }
  }
}

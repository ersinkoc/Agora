// t-1125: real TerminalView + xterm with an in-memory source. No hub, node, agent, account, saved browser profile or clipboard is used.
// Synthetic paste events exercise both xterm's helper textarea and outer element; mode changes arrive as terminal output.
//
//   (cd apps/web && npm ci)
//   PW_DIR=<dir containing node_modules/playwright-core> CHROME=<chromium> node scripts/e2e-terminal-paste.mjs [proof-directory]
// PW_DIR and CHROME default to this Mac's Codex runtime and Google Chrome. AGORA_PROOF_DIR (or AGORA_SCREENSHOTS) sets the output;
// otherwise receipts and both-theme screenshots go under ~/.cache/terminal-paste/. The temporary HTML is removed in finally.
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
  ?? join(homedir(), '.cache/terminal-paste', `${Date.now()}-${process.pid}`));
const pwDir = process.env.PW_DIR ?? join(homedir(), '.cache/codex-runtimes/codex-primary-runtime/dependencies/node');
const chrome = process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const requireWeb = createRequire(join(web, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')).href);
const pw = createRequire(join(resolve(pwDir), 'x.js'))('playwright-core');
const fixtureName = `terminal-paste-${process.pid}-${randomUUID()}.html`;
const fixtureFile = join(web, fixtureName);
const dialogSelector = '[data-terminal-paste-confirm]';
const acceptSelector = '[data-terminal-paste-accept]';
const cancelSelector = '[data-terminal-paste-cancel]';
const targets = { textarea: '.xterm-helper-textarea', outer: '.xterm' };
const checks = [];
const failures = [];
const shots = [];
const errors = [];
const unexpectedRequests = [];
const focusResults = [];
let server;
let browser;
let fixtureWritten = false;

const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Terminal paste</title><link rel="icon" href="data:,">
<script>localStorage.setItem('ui.language','en');</script>
</head><body><div id="root"></div><script type="module">
import { createElement as h, useEffect, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { TerminalView } from '/src/terminal/TerminalView.tsx';
import { initTheme } from '/src/themes/store.ts';
import { setLanguage } from '/src/i18n.ts';
import '/src/design/app.css';
initTheme();
setLanguage('en');
const encoder = new TextEncoder();
const decoder = new TextDecoder();
const sent = [];
const sessions = [];
const listeners = new Map();
let clipboardText = '';
let delayClipboard = false;
let resolveClipboard;
// Even the touch button reads only this fixture-owned value, never the operating system clipboard.
Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
  readText: () => delayClipboard ? new Promise((resolve) => { resolveClipboard = resolve; }) : Promise.resolve(clipboardText),
} });
const sources = Object.fromEntries(['A', 'B'].map((target) => [target, {
  connect(receive) {
    const state = { target, closed: false };
    sessions.push(state);
    listeners.set(target, receive);
    receive({ type: 'snapshot', bytes: encoder.encode('Paste safety fixture\\r\\n$ ') });
    receive({ type: 'resize', cols: 100, rows: 22 });
    return {
      // Closed-session calls stay in the log: stale routing must be detected rather than hidden by the fake source.
      sendInput(bytes, options) { sent.push({ target, text: decoder.decode(bytes), automatic: !!options?.automatic, closed: state.closed }); },
      resize(cols, rows) { receive({ type: 'resize', cols, rows }); },
      close() { state.closed = true; },
    };
  },
}]));
function Fixture() {
  const [target, setTarget] = useState('A');
  useEffect(() => {
    window.__terminalPaste = {
      target,
      sent: () => sent.slice(),
      clear: () => { sent.length = 0; },
      sessions: () => sessions.map((session) => ({ ...session })),
      swap: () => setTarget((old) => old === 'A' ? 'B' : 'A'),
      clipboard: (text, delayed = false) => { clipboardText = text; delayClipboard = delayed; },
      releaseClipboard: () => { const resolve = resolveClipboard; resolveClipboard = undefined; delayClipboard = false; resolve?.(clipboardText); },
      emit: (text) => new Promise((done) => listeners.get(target)({ type: 'data', bytes: encoder.encode(text), done })),
    };
  }, [target]);
  return h('main', { className: 'min-h-screen bg-surface-0 p-8 text-ink' },
    h('header', { className: 'mb-6 border-b border-line pb-4' },
      h('h1', { className: 'm-0 text-xl font-semibold' }, 'Terminal paste'),
      h('p', { className: 'mt-2 text-sm text-muted' }, 'A local terminal fixture. Pasted input is recorded in memory. No program runs.')),
    h('section', { className: 'h-[28rem] max-w-5xl rounded-m border border-line bg-surface-1 p-4' },
      h(TerminalView, { source: sources[target], label: 'Paste test terminal ' + target })));
}
createRoot(document.getElementById('root')).render(h(Fixture));
</script></body></html>`;

const check = (condition, name, detail) => {
  if (condition) { checks.push(name); console.log('ok  ' + name); }
  else { failures.push({ name, ...(detail === undefined ? {} : { detail }) }); console.log('not ok  ' + name); }
};
const settle = (page) => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
const sent = (page) => page.evaluate(() => window.__terminalPaste.sent());
const clear = (page) => page.evaluate(() => window.__terminalPaste.clear());
const emit = (page, text) => page.evaluate((value) => window.__terminalPaste.emit(value), text);
const noDialog = async (page, label) => check(await page.locator(dialogSelector).count() === 0, label);
const expectedSent = async (page, text, label, target = 'A') => {
  const received = await sent(page);
  const expected = text === undefined ? [] : [{ target, text, automatic: false, closed: false }];
  check(JSON.stringify(received) === JSON.stringify(expected), label, { expected, received });
};
const paste = async (page, selector, text) => page.locator(selector).evaluate((element, value) => {
  const clipboard = new DataTransfer();
  clipboard.setData('text/plain', value);
  return element.dispatchEvent(new ClipboardEvent('paste', { clipboardData: clipboard, bubbles: true, cancelable: true }));
}, text);
const question = async (page, lines, label) => {
  const card = page.locator(dialogSelector);
  await card.waitFor();
  check(await card.count() === 1, label + ': one confirmation');
  check(await card.getByRole('heading').textContent() === `Paste ${lines} ${lines === 1 ? 'line' : 'lines'}?`, label + ': correct line count');
  check(await card.getByText('The program treats line breaks as Enter. Commands can run one by one.', { exact: true }).count() === 1,
    label + ': explains line-by-line execution');
  return card;
};
const focusRestored = async (page, label) => {
  await page.waitForFunction(() => !document.querySelector('[data-terminal-paste-confirm]'));
  // Radix restores focus after its unmount callback, which may run after the render that removes the dialog.
  const focused = await page.waitForFunction(() => document.activeElement?.matches('.xterm-helper-textarea'), undefined, { timeout: 1000 })
    .then(() => true, () => false);
  const active = await page.evaluate(() => ({ tag: document.activeElement?.tagName, className: document.activeElement?.className }));
  focusResults.push({ label, focused, active });
  check(focused, label + ': terminal keyboard focus returns', active);
};
const confirm = async (page) => {
  await page.waitForFunction(() => !document.querySelector('[data-terminal-paste-accept]')?.disabled);
  await page.locator(acceptSelector).click();
  await page.waitForFunction(() => !document.querySelector('[data-terminal-paste-confirm]'));
};
const screenshot = async (page, name, theme) => {
  await page.evaluate(() => document.fonts.ready);
  await settle(page);
  const file = join(out, `${name}-${theme}.png`);
  await page.screenshot({ path: file, animations: 'disabled' });
  shots.push(file);
};
const open = async (theme, touch = false) => {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: theme,
    reducedMotion: 'reduce', locale: 'en-US', hasTouch: touch });
  await context.route('**/*', (route) => {
    const url = new URL(route.request().url());
    if (url.origin === server.resolvedUrls.local[0].replace(/\/$/, '') || ['data:', 'blob:'].includes(url.protocol)) return route.continue();
    unexpectedRequests.push(url.href);
    return route.abort();
  });
  const page = await context.newPage();
  page.setDefaultTimeout(15000);
  page.on('pageerror', (error) => errors.push(`${theme}: ${error.message}`));
  await page.goto(`${server.resolvedUrls.local[0]}${fixtureName}`);
  await page.bringToFront();
  // The first load after a build may wait for vite's cold dependency bundle (follow-ups, t-4097's leftovers): it gets a minute, the rest
  // keep the page's 15 s. Two runs on an empty cache dir took 26 s each on blackview, so this is headroom, not a measured need.
  await page.waitForFunction(() => !!window.__terminalPaste && !!document.querySelector('.terminal-host[data-cols] .xterm-helper-textarea'), undefined, { timeout: 60000 });
  await page.waitForFunction((wanted) => document.documentElement.dataset.theme === wanted, theme);
  await page.locator(targets.textarea).focus();
  await emit(page, '\x1b[?2004l');
  await clear(page);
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
    const fixture = await open(theme);
    try {
      const { page } = fixture;
      for (const [targetName, selector] of Object.entries(targets)) {
        const label = `${theme}/${targetName}`;
        await clear(page);
        await page.locator(targets.textarea).focus();
        check(await paste(page, selector, 'first\nsecond') === false, label + ': host intercepts native paste');
        const card = await question(page, 2, label);
        check(await card.locator('button').first().getAttribute('data-terminal-paste-cancel') !== null,
          label + ': Cancel is first');
        check(await page.locator(cancelSelector).evaluate((button) => button === document.activeElement), label + ': Cancel has default focus');
        check(await page.locator(acceptSelector).isDisabled(), label + ': Paste starts disabled');
        await page.locator(acceptSelector).evaluate((button) => button.click());
        await expectedSent(page, undefined, label + ': no bytes before explicit confirmation');
        if (targetName === 'textarea') {
          const layout = await card.evaluate((element) => {
            const title = element.querySelector('h2').getBoundingClientRect();
            const body = element.querySelector('p').getBoundingClientRect();
            const cancel = element.querySelector('[data-terminal-paste-cancel]').getBoundingClientRect();
            const accept = element.querySelector('[data-terminal-paste-accept]').getBoundingClientRect();
            return { stacked: title.bottom <= body.top && body.bottom <= cancel.top, safeFirst: cancel.right <= accept.left };
          });
          check(layout.stacked && layout.safeFirst, theme + ': title, explanation and safe-first actions form a single-column dialog', layout);
          await screenshot(page, 'paste-confirm', theme);
        }
        await confirm(page);
        await expectedSent(page, 'first\rsecond', label + ': explicit Paste sends normalized bytes once');
        await focusRestored(page, label + '/paste');

        for (const dismissal of ['Cancel', 'Escape', 'outside']) {
          await clear(page);
          await page.locator(targets.textarea).focus();
          await paste(page, selector, 'cancel\nthis');
          await page.locator(dialogSelector).waitFor();
          if (dismissal === 'Cancel') await page.locator(cancelSelector).click();
          else if (dismissal === 'Escape') await page.keyboard.press('Escape');
          else await page.mouse.click(12, 12);
          await page.waitForFunction(() => !document.querySelector('[data-terminal-paste-confirm]'));
          await expectedSent(page, undefined, label + '/' + dismissal + ': cancellation sends no bytes');
          await focusRestored(page, label + '/' + dismissal);
        }
      }

      for (const [name, text, expected, lines] of [
        ['LF', 'one\ntwo', 'one\rtwo', 2],
        ['CR', 'one\rtwo', 'one\rtwo', 2],
        ['CRLF', 'one\r\ntwo', 'one\rtwo', 2],
        ['trailing LF', 'one\n', 'one\r', 1],
        ['trailing CR', 'one\r', 'one\r', 1],
        ['trailing CRLF', 'one\r\n', 'one\r', 1],
        ['empty trailing line', 'one\n\n', 'one\r\r', 2],
        ['ESC sanitization', 'one\x1b[201~\ntwo', 'one[201~\rtwo', 2],
      ]) {
        const label = `${theme}/${name}`;
        await clear(page);
        await paste(page, targets.textarea, text);
        await question(page, lines, label);
        await expectedSent(page, undefined, label + ': no premature bytes');
        await confirm(page);
        await expectedSent(page, expected, label + ': exact normalized sanitized bytes');
      }

      await clear(page);
      await paste(page, targets.textarea, 'one line\tunchanged');
      await noDialog(page, theme + ': mode-off single line needs no dialog');
      await expectedSent(page, 'one line\tunchanged', theme + ': mode-off single line bytes stay unchanged');

      await clear(page);
      await page.locator(targets.textarea).focus();
      await page.keyboard.type('x');
      await expectedSent(page, 'x', theme + ': ordinary terminal typing still reaches its source');
      for (const [targetName, selector] of Object.entries(targets)) {
        for (const kind of ['image', 'missing clipboard data']) {
          await clear(page);
          const dispatched = await page.locator(selector).evaluate((element, type) => {
            const clipboard = type === 'image' ? new DataTransfer() : null;
            clipboard?.items.add(new File(['fixture'], 'fixture.png', { type: 'image/png' }));
            return element.dispatchEvent(new ClipboardEvent('paste', { clipboardData: clipboard, bubbles: true, cancelable: true }));
          }, kind);
          check(dispatched === false, `${theme}/${targetName}/${kind}: host blocks alternate paste handlers`);
          await noDialog(page, `${theme}/${targetName}/${kind}: no empty confirmation`);
          await expectedSent(page, undefined, `${theme}/${targetName}/${kind}: no bytes`);
        }
      }

      await emit(page, '\x1b[?2004h');
      for (const [targetName, selector] of Object.entries(targets)) {
        for (const text of ['one\ntwo', 'one\r\ntwo', 'one\r', 'single line']) {
          await clear(page);
          await paste(page, selector, text);
          await noDialog(page, `${theme}/${targetName}/bracketed ${JSON.stringify(text)}: immediate, no dialog`);
          await expectedSent(page, '\x1b[200~' + text.replace(/\r?\n/g, '\r') + '\x1b[201~',
            `${theme}/${targetName}/bracketed ${JSON.stringify(text)}: wrapped exact bytes`);
        }
      }
      await emit(page, '\x1b[?2004l');

      await clear(page);
      await paste(page, targets.textarea, 'original\npending');
      await page.locator(dialogSelector).waitFor();
      await paste(page, targets.outer, 'replacement\nmust not win');
      check(await page.locator(dialogSelector).count() === 1, theme + ': second pending paste cannot stack dialogs');
      await expectedSent(page, undefined, theme + ': second pending paste sends nothing');
      await confirm(page);
      await expectedSent(page, 'original\rpending', theme + ': second pending paste cannot replace the first');

      await clear(page);
      await paste(page, targets.textarea, 'only\nonce');
      await page.locator(dialogSelector).waitFor();
      await page.waitForFunction(() => !document.querySelector('[data-terminal-paste-accept]')?.disabled);
      await page.locator(acceptSelector).evaluate((button) => { button.click(); button.click(); });
      await page.waitForFunction(() => !document.querySelector('[data-terminal-paste-confirm]'));
      await expectedSent(page, 'only\ronce', theme + ': double confirmation sends once');

      await clear(page);
      await paste(page, targets.textarea, 'stale\nsource');
      await page.locator(dialogSelector).waitFor();
      await page.evaluate(() => window.__terminalPaste.swap());
      await page.waitForFunction(() => window.__terminalPaste.target === 'B' && !document.querySelector('[data-terminal-paste-confirm]'));
      await emit(page, '\x1b[?2004l');
      await expectedSent(page, undefined, theme + ': source change cancels pending paste without old or new input');
      check(await page.evaluate(() => window.__terminalPaste.sessions().some((session) => session.target === 'A' && session.closed)),
        theme + ': old source session is closed');
      await paste(page, targets.textarea, 'new\nsource');
      await question(page, 2, theme + '/new source');
      check(await page.locator(acceptSelector).isDisabled(), theme + ': new source request starts a fresh dwell');
      await expectedSent(page, undefined, theme + ': new source request waits for its own answer');
      await confirm(page);
      await expectedSent(page, 'new\rsource', theme + ': fresh request sends only to the new source', 'B');
    } finally { await fixture.context.close(); }

    const touchFixture = await open(theme, true);
    try {
      const { page } = touchFixture;
      const keyPaste = page.getByRole('toolbar', { name: 'Terminal keys' }).getByRole('button', { name: 'Paste', exact: true });
      await keyPaste.waitFor();
      check(await page.evaluate(() => matchMedia('(pointer: coarse)').matches), theme + ': touch fixture uses the real key bar');
      await page.evaluate(() => window.__terminalPaste.clipboard('touch\ncancel'));
      await keyPaste.click();
      await question(page, 2, theme + '/touch Cancel');
      await expectedSent(page, undefined, theme + ': touch paste waits for confirmation');
      await page.locator(cancelSelector).click();
      await focusRestored(page, theme + '/touch Cancel');
      await expectedSent(page, undefined, theme + ': touch Cancel sends no bytes');

      await page.evaluate(() => window.__terminalPaste.clipboard('touch\r\nconfirm'));
      await keyPaste.click();
      await question(page, 2, theme + '/touch Paste');
      check(await page.locator(acceptSelector).isDisabled(), theme + ': touch request starts a fresh dwell');
      await screenshot(page, 'touch-paste-confirm', theme);
      await confirm(page);
      await expectedSent(page, 'touch\rconfirm', theme + ': touch Paste sends normalized bytes once');
      await focusRestored(page, theme + '/touch Paste');

      await clear(page);
      await emit(page, '\x1b[?2004h');
      await page.evaluate(() => window.__terminalPaste.clipboard('touch\nbracketed'));
      await keyPaste.click();
      await noDialog(page, theme + ': bracketed touch paste is immediate');
      await expectedSent(page, '\x1b[200~touch\rbracketed\x1b[201~', theme + ': bracketed touch paste sends exact wrapped bytes');

      await clear(page);
      await page.evaluate(() => window.__terminalPaste.clipboard('late single line', true));
      await keyPaste.click();
      await page.evaluate(() => window.__terminalPaste.swap());
      await page.waitForFunction(() => window.__terminalPaste.target === 'B');
      await emit(page, '\x1b[?2004l');
      await page.evaluate(() => window.__terminalPaste.releaseClipboard());
      await settle(page);
      await noDialog(page, theme + ': a late touch clipboard read cannot question the new source');
      await expectedSent(page, undefined, theme + ': a late touch clipboard read sends to neither old nor new source');
    } finally { await touchFixture.context.close(); }
  }
  check(errors.length === 0, 'no browser page errors', errors);
  check(unexpectedRequests.length === 0, 'fixture makes no external requests', unexpectedRequests);
  assert.equal(failures.length, 0, `${failures.length} browser checks failed`);
} catch (error) {
  errors.push(error.stack ?? String(error));
  console.error(error);
  process.exitCode = 1;
} finally {
  writeFileSync(join(out, 'proof.json'), JSON.stringify({ checks, failures, shots, errors, unexpectedRequests, focusResults }, null, 2) + '\n');
  if (browser) await browser.close();
  if (server) await server.close();
  if (fixtureWritten && existsSync(fixtureFile)) unlinkSync(fixtureFile);
  console.log(`Proof: ${out} (${checks.length} passed, ${failures.length} failed, ${shots.length} screenshots)`);
}

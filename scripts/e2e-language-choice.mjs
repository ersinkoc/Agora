// #284 / LAN L19: change language in a real browser without losing a terminal, form or connection. The window's title bar has no
// language menu (visual pass 2026-11, finding 13): the choice is in Settings, in the command palette and on the sign-in page, and
// every open tab follows it, so this page's own changes are made as another tab's are (the browser's storage event).
// Uses a disposable hub/node and a shell, never a real coding agent or account.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { openStart, startStack } from './browser-harness.mjs';
import { chooseFrame, goPlace, shellShown } from './e2e-frame.mjs';

let stack;
try {
  stack = await startStack({ binary: process.env.AGORA_TEST_BINARY, ...(process.env.AGORA_TEST_EMBEDDED_WEB ? { web: '' } : {}) });
  const { page, start, errors, origin } = stack;
  page.setDefaultTimeout(10000);
  // A choice made in another tab of this browser, as Settings or the palette there makes it.
  const choose = (lang) => page.evaluate((l) => {
    if (l === 'system') localStorage.removeItem('ui.language'); else localStorage.setItem('ui.language', l);
    window.dispatchEvent(new StorageEvent('storage', { key: 'ui.language' }));
  }, lang);
  assert.equal(await page.locator('header select').count(), 0, 'The title bar has no language menu');
  await start('Shell');
  // Starting opens the agent full size; the checks below run in the window with its pane open. Under the old frame a row of the Agents
  // list opens it on Home; under the window shell the Agents place already shows the pane the start opened, and a click on its row
  // would fold it.
  const agentAddress = new URL(page.url()).hash;
  await page.goto(`${origin}/#/`);
  const shell = await shellShown(page);
  if (!shell) await page.locator('[data-region="sidebar"]').getByText(/^shell · /).first().click();
  // What names the window's view: the old frame's h1, the window shell's place in its top bar.
  const heading = shell ? '.shell-crumb__place' : 'h1';
  const xterm = page.locator('.xterm').first();
  await xterm.waitFor();
  assert.equal(await xterm.locator('.xterm-helper-textarea').getAttribute('aria-label'), 'Terminal input');
  await xterm.evaluate(el => { el.dataset.languageProbe = 'original-terminal'; });
  let reconnects = 0;
  page.on('websocket', () => { reconnects++; });

  // The start window is modal (#332), so the page's own language choice is out of reach while it is open: the language is
  // changed in a second tab, which every open tab follows.
  const other = await page.context().newPage();
  await other.goto(`${origin}/#/device`);
  const fromOtherTab = async lang => {
    await other.getByRole('combobox', { name: /^(Language|Dil)$/ }).selectOption(lang);
    await page.waitForFunction(want => document.documentElement.lang === want, lang);
  };
  await openStart(page);
  const folder = page.locator('[role=dialog] input:not([type=checkbox])');
  await folder.fill('/some/chosen/folder');
  await fromOtherTab('tr');
  await page.getByRole('button', { name: 'Bu klasörü kullan', exact: true }).waitFor();
  assert.equal(await folder.inputValue(), '/some/chosen/folder');
  await page.getByRole('button', { name: 'Bu klasörü kullan', exact: true }).click();
  const folderError = page.locator('[role=dialog] [role=alert]');
  await folderError.waitFor();
  const turkishError = await folderError.innerText();
  await fromOtherTab('en');
  await page.waitForFunction(previous => document.querySelector('[role=dialog] [role=alert]')?.textContent !== previous, turkishError);
  await fromOtherTab('tr');
  await other.close();
  assert.equal(await folderError.innerText(), turkishError);
  assert.equal(await xterm.getAttribute('data-language-probe'), 'original-terminal');
  assert.equal(await xterm.locator('.xterm-helper-textarea').getAttribute('aria-label'), 'Terminal girişi');
  assert.equal(await page.locator('html').getAttribute('lang'), 'tr');
  assert.equal(await page.locator('html').getAttribute('dir'), 'ltr');
  assert.equal(reconnects, 0, 'Language choice must not reconnect a terminal or the hub');
  // The text button, not the window's close icon, which has the same name.
  await page.getByRole('dialog').getByText('Vazgeç', { exact: true }).click();
  await page.keyboard.press('Control+k');
  await page.getByRole('option', { name: 'Ana sayfaya git', exact: true }).waitFor();
  await page.keyboard.press('Escape');

  const screenshots = process.env.AGORA_SCREENSHOTS;
  // What each shot waits for after its reload: the phone's frame with the agent in its list, the shell's Home place (named `home`, in
  // the language shown) with its agent card, or the old frame's terminal. The shell never draws a terminal on Home, and a reload opens
  // the place the window last showed (Settings, after the other tab's #/device above), so each shot goes to Home itself.
  const homeReady = async home => {
    const shellNow = await shellShown(page);
    if (await page.locator('.phone').count()) {
      await page.locator('.phone').getByText(/^shell · /).first().waitFor();
    } else if (shellNow) {
      await goPlace(page, home);
      await page.waitForFunction(({ sel, want }) => document.querySelector(sel)?.textContent === want, { sel: heading, want: home });
      await page.locator('main').getByText(/^shell · /).first().waitFor();
    } else {
      await page.locator('.xterm').first().waitFor();
    }
  };
  const shoot = async (name, home) => {
    if (!screenshots) return;
    mkdirSync(screenshots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      // A reload mounts every part, a terminal's canvas included, with this theme; changing only the page's tokens would leave it as it was.
      await page.emulateMedia({ colorScheme: theme });
      await page.reload();
      await homeReady(home);
      await page.screenshot({ path: join(screenshots, `${name}-${theme}.png`), fullPage: true, animations: 'disabled' });
    }
  };
  await shoot('home-tr-desktop', 'Ana sayfa');
  await page.setViewportSize({ width: 390, height: 844 });
  await shoot('home-tr-phone', 'Ana sayfa');
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true, 'Home must fit on a phone');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.reload();
  // Under the window shell the other tab's #/device above opened the Settings place, which this window takes on reload: back to Agents.
  await goPlace(page, 'Ajanlar');
  await page.locator('.xterm').first().waitFor();
  assert.equal(await page.evaluate(() => localStorage.getItem('ui.language')), 'tr');
  assert.equal(await page.locator('html').getAttribute('lang'), 'tr');

  // Focus labels change without disposing the existing renderer either.
  // The pane's own Full size button went with the pane strip (t-3977); the agent's address is still its full-size view.
  await page.evaluate((address) => { window.location.hash = address; }, agentAddress);
  // The full-size view is drawn (its Back), so the terminal found is its own and not Home's pane on its way out.
  await page.locator('header').getByRole('button', { name: /^Ana sayfa/ }).waitFor();
  const focusTerminal = page.locator('.xterm');
  await focusTerminal.waitFor();
  assert.equal(await focusTerminal.locator('.xterm-helper-textarea').getAttribute('aria-label'), 'Terminal girişi');
  await focusTerminal.evaluate(el => { el.dataset.languageProbe = 'focused-terminal'; });
  await choose('en');
  await page.getByRole('button', { name: 'Back to Home', exact: true }).waitFor();
  assert.equal(await focusTerminal.getAttribute('data-language-probe'), 'focused-terminal');
  assert.equal(await focusTerminal.locator('.xterm-helper-textarea').getAttribute('aria-label'), 'Terminal input');
  await page.getByRole('button', { name: 'Back to Home', exact: true }).click();
  // Under the window shell the window comes back to the place it showed (Agents); Home is a place of its own. The full-size view may
  // still be on screen for a moment, without the shell's bar, so wait for the bar before going.
  if (shell) {
    await page.locator('nav.shell-bar').waitFor();
    await goPlace(page, 'Home');
  }
  // Home is drawn: until then the first h1 is still the agent's name, which the timing below would wait on for ever (macOS).
  await page.waitForFunction((sel) => document.querySelector(sel)?.textContent === 'Home', heading);
  await shoot('home-en-desktop', 'Home');
  await choose('system');
  assert.equal(await page.evaluate(() => localStorage.getItem('ui.language')), null);
  assert.equal(await page.locator('html').getAttribute('lang'), 'en');

  const samples = await page.evaluate(async (sel) => {
    const times = [];
    for (let i = 0; i < 20; i++) {
      const lang = i % 2 ? 'en' : 'tr';
      const started = performance.now();
      await new Promise((resolve, reject) => {
        // A sample that never arrives fails with what was shown, instead of hanging the script.
        const late = setTimeout(() => { observer.disconnect(); reject(new Error(`no ${lang} heading, ${sel}: ${document.querySelector(sel)?.textContent}`)); }, 5000);
        const observer = new MutationObserver(() => {
          if (document.querySelector(sel)?.textContent === (lang === 'tr' ? 'Ana sayfa' : 'Home')) {
            clearTimeout(late); observer.disconnect(); resolve();
          }
        });
        observer.observe(document.getElementById('root'), { childList: true, subtree: true, characterData: true });
        localStorage.setItem('ui.language', lang);
        window.dispatchEvent(new StorageEvent('storage', { key: 'ui.language' }));
      });
      times.push(performance.now() - started);
    }
    return times.sort((a, b) => a - b);
  }, heading);
  console.log(`Language render, one live shell, 20 samples: p95 ${samples[19].toFixed(1)} ms (local render target 50 ms).`);

  // Choices made in another tab are reflected without a page reload.
  const otherTab = await page.context().newPage();
  await otherTab.goto(`${origin}/#/device`);
  await otherTab.getByRole('combobox', { name: 'Language', exact: true }).selectOption('tr');
  await page.waitForFunction(() => document.documentElement.lang === 'tr');
  await otherTab.close();

  // Browser storage can be blocked: still change the current page and explain that it will not be saved (Settings' menu says so).
  await page.goto(`${origin}/#/device`);
  await page.getByRole('combobox', { name: /^(Language|Dil)$/ }).waitFor();
  await page.evaluate(() => {
    const original = Storage.prototype.setItem;
    Storage.prototype.setItem = function(key, value) {
      if (key === 'ui.language') throw new DOMException('Storage refused', 'SecurityError');
      return original.call(this, key, value);
    };
  });
  await page.getByRole('combobox', { name: /^(Language|Dil)$/ }).selectOption('en');
  await page.getByRole('status').filter({ hasText: 'Your browser could not save the preference.' }).waitFor();
  assert.equal(await page.locator('html').getAttribute('lang'), 'en');

  // A fresh, signed-out tab can choose its language before typing a code. It persists through reload.
  const signedOut = await page.context().browser().newContext({ ignoreHTTPSErrors: true, locale: 'en-US' });
  await chooseFrame(signedOut);
  const login = await signedOut.newPage();
  login.on('pageerror', error => errors.push(error.message));
  await login.goto(origin);
  const loginChoice = () => login.getByRole('combobox', { name: /^(Language|Dil)$/ });
  await login.getByRole('textbox').fill('UNSUBMITTED');
  await loginChoice().selectOption('tr');
  assert.equal(await login.getByRole('textbox').inputValue(), 'UNSUBMITTED');
  await login.reload();
  assert.equal(await loginChoice().inputValue(), 'tr');
  assert.equal(await login.locator('html').getAttribute('lang'), 'tr');
  await login.evaluate(() => { localStorage.setItem('ui.language', 'unsupported-old-preference'); });
  await login.reload();
  assert.equal(await loginChoice().inputValue(), 'system');
  assert.equal(await login.locator('html').getAttribute('lang'), 'en');
  await loginChoice().selectOption('tr');
  for (const [name, viewport] of [['desktop', { width: 1280, height: 900 }], ['phone', { width: 390, height: 844 }]]) {
    await login.setViewportSize(viewport);
    for (const theme of ['dark', 'light']) {
      await login.evaluate(value => { document.documentElement.dataset.theme = value; }, theme);
      if (screenshots) await login.screenshot({ path: join(screenshots, `signin-tr-${name}-${theme}.png`), fullPage: true, animations: 'disabled' });
    }
  }
  await login.getByRole('textbox').fill('AAAA-BBBB');
  await login.locator('button[type=submit]').click();
  await login.getByRole('alert').waitFor();
  const loginError = await login.getByRole('alert').innerText();
  await loginChoice().selectOption('en');
  await login.waitForFunction(previous => document.querySelector('[role=alert]')?.textContent !== previous, loginError);
  await signedOut.close();
  if (errors.length) throw new Error(errors.join('\n'));
  console.log('PASS: language changes preserve terminal renderer, connection and working-folder form; palette updates, saved choice survives reload, browser default returns, and sign-in choice is available before authentication.');
} catch (error) {
  console.error(error.stack || error);
  if (stack) console.error((await stack.page.locator('body').innerText()).slice(0, 2000));
  process.exitCode = 1;
} finally { await stack?.close(); }

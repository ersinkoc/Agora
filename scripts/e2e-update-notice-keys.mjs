// t-6414: "Agora was updated" is drawn after the panes, and a terminal keeps Tab for its program, so Tab alone never reaches the notice's
// Reload while a terminal has the keyboard. "Go to the notice" in the command palette (Ctrl+Shift+K, which a terminal lets through)
// moves the keyboard to it. Here, by keyboard alone from a shell's terminal, against the production build and a disposable hub that is
// restarted on the next build (`nextBuild`, as e2e-hub-update-notice does): Tab stays in the terminal; the palette closed with Esc gives the keyboard
// back to the terminal, and Start an agent chosen there leaves it in its own dialog; Ctrl+Shift+K, the command's name and Enter put
// the keyboard on Reload; Tab reaches Close and Shift+Tab Reload again; Enter on Reload reloads. At 1440 × 900 and in the phone frame
// (390 × 844), in English and Turkish.
// t-18591: the same command for "Agora X is available", in the sample window: alone it goes to Open, Tab on to Later; with both notices
// there it goes to Reload, and to Open once "Agora was updated" is closed; Enter on Later and on Open does the work of each.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run gen && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-update-notice-keys.mjs
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { nextBuild, root, startStack } from './browser-harness.mjs';

if (process.env.AGORA_REMOTE_ORIGIN) throw new Error('the script restarts its own hub: AGORA_REMOTE_ORIGIN is not supported');
const web = join(root, 'apps/web/dist');
const html = readFileSync(join(web, 'index.html'), 'utf8');
const entry = /\/assets\/index-[\w-]+\.js/.exec(html)?.[0];
if (!entry) throw new Error('build the production web app first');

// Safari on macOS leaves buttons out of the Tab order unless Full Keyboard Access is on; the notice's two buttons carry a tabindex (t-10851),
// so plain Tab walks from Reload to Close and back there too.
const tab = 'Tab';
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const WORDS = {
  en: { command: 'Go to the notice', reload: 'Reload', close: 'Close', start: 'Start an agent', open: 'Open', later: 'Later', office: 'Office' },
  tr: { command: 'Bildirime geç', reload: 'Yeniden yükle', close: 'Kapat', start: 'Ajan başlat', open: 'Aç', later: 'Sonra', office: 'Ofis' },
};
/** What has the keyboard: the terminal, the notice's Reload or Close, or something else (named). */
const focused = (page) => page.evaluate(() => {
  const el = document.activeElement;
  if (!el || el === document.body) return 'nothing';
  if (el.closest('.xterm')) return 'terminal';
  if (el.closest('[data-release-toast]')) return `release: ${el.textContent}`;
  if (el.closest('[data-updated-notice]')) return el.hasAttribute('data-updated-reload') ? 'reload' : `notice: ${el.getAttribute('aria-label') ?? el.textContent}`;
  return `${el.tagName.toLowerCase()} ${(el.getAttribute('aria-label') ?? el.textContent ?? '').trim().slice(0, 40)}`;
});

/** "Agora X is available" by keyboard, in the sample window of the same build. */
async function releaseKeys(browser, origin, lang, words) {
  const tag = `release ${lang}`;
  const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } });
  try {
    await context.addInitScript((l) => localStorage.setItem('ui.language', l), lang);
    const page = await context.newPage();
    const release = page.locator('[data-release-toast]'), updated = page.locator('[data-updated-notice]');
    const fresh = async () => {
      await page.goto('about:blank');
      await page.goto(`${origin}/?demo-machines&demo-release=available#/demo`);
      await release.waitFor({ timeout: 30000 });
    };
    const go = async () => {
      await page.keyboard.press('Control+Shift+K');
      await page.locator('.palette input').waitFor({ timeout: 5000 });
      await page.keyboard.type(words.command);
      await page.keyboard.press('Enter');
      await page.waitForFunction(() => !document.querySelector('.palette') && document.activeElement?.closest('[data-release-toast], [data-updated-notice]'), null, { timeout: 5000 }).catch(() => {});
      return focused(page);
    };
    await fresh();
    let at = await go();
    check(at === `release: ${words.open}`, `${tag}: alone, "${words.command}" puts the keyboard on ${words.open} (${at})`);
    await page.keyboard.press(tab);
    at = await focused(page);
    check(at === `release: ${words.later}`, `${tag}: Tab goes on to ${words.later} (${at})`);

    // A part of the window that is gone from the hub, whose page names another build: "Agora was updated" is there too. (A file that only
    // did not come is no update: the window asks the hub's page before it says so, t-19463.)
    await page.route('**/assets/*.js', (route) => route.abort());
    const hubPage = (url) => url.origin === origin && url.pathname === '/' && !url.search;
    await page.route(hubPage, async (route) => {
      const response = await route.fetch(), html = await response.text();
      const another = html.replace(/(<script type="module"[^>]* src="\/assets\/)/, '$1another-');
      if (another === html) throw Error('the page names no entry to change');
      await route.fulfill({ response, body: another });
    });
    await page.locator('nav.shell-bar').getByRole('button', { name: words.office }).click();
    await updated.waitFor({ timeout: 15000 });
    check(!(await release.isVisible()), `${tag}: with both, "Agora was updated" comes first`);
    at = await go();
    check(at === 'reload', `${tag}: with both, the command goes to ${words.reload} (${at})`);
    await page.keyboard.press(tab);
    await page.keyboard.press('Enter');
    await updated.waitFor({ state: 'detached', timeout: 5000 });
    at = await go();
    check(await release.isVisible() && at === `release: ${words.open}`, `${tag}: once that one is closed, the command goes to ${words.open} (${at})`);
    await page.keyboard.press(tab);
    await page.keyboard.press('Enter');
    await release.waitFor({ state: 'detached', timeout: 5000 });
    check(true, `${tag}: Enter on ${words.later} closes it`);
    await page.unroute('**/assets/*.js');
    await page.unroute(hubPage);
    await page.evaluate(() => localStorage.clear());
    await fresh();
    await go();
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => /settings\/about|device\/about/.test(location.hash), null, { timeout: 5000 }).catch(() => {});
    check(/about$/.test(new URL(page.url()).hash) && await release.count() === 0, `${tag}: Enter on ${words.open} opens Settings, About (${new URL(page.url()).hash})`);
  } finally {
    await context.close();
  }
}

for (const [frame, viewport] of [['desktop', { width: 1440, height: 900 }], ['phone', { width: 390, height: 844 }]]) {
  for (const lang of ['en', 'tr']) {
    const tag = `${frame} ${lang}`;
    const words = WORDS[lang];
    const stack = await startStack({ viewport: { width: 1440, height: 900 } });
    try {
      const { page, origin, start, errors } = stack;
      // The next build, as a real update makes it: every chunk renamed (nextBuild).
      const updated = join(stack.work, 'updated-web');
      const { newer } = nextBuild(web, updated);
      await start('Shell');
      const shell = decodeURIComponent(page.url().split('#/agent/')[1]);
      await page.waitForFunction(() => /\$\s*$/.test((document.querySelector('.xterm-rows')?.innerText ?? '').trim()), null, { timeout: 30000 });
      await page.setViewportSize(viewport);
      await page.goto(`${origin}/#/agent/${encodeURIComponent(shell)}`);
      await page.waitForSelector(frame === 'phone' ? '.phone .xterm-rows' : '.xterm-rows', { timeout: 30000 });
      // The language as another tab of this window would choose it (e2e-hub-update-notice does the same).
      await page.evaluate((l) => { localStorage.setItem('ui.language', l); window.dispatchEvent(new StorageEvent('storage', { key: 'ui.language', newValue: l })); }, lang);
      await page.waitForFunction((l) => document.documentElement.lang === l, lang, { timeout: 5000 });
      await page.locator('.xterm-screen').first().click();
      check(await focused(page) === 'terminal', `${tag}: the terminal has the keyboard`);

      // A command that opens a dialog of its own keeps the keyboard there: the palette gives it back to the terminal only when nothing
      // else took it.
      await page.keyboard.press('Control+Shift+K');
      await page.locator('.palette input').waitFor({ timeout: 5000 });
      await page.keyboard.type(words.start);
      await page.keyboard.press('Enter');
      const startDialog = page.getByRole('dialog', { name: words.start });
      await startDialog.waitFor({ timeout: 10000 });
      await page.waitForTimeout(300);
      check(await startDialog.evaluate((d) => d.contains(document.activeElement)), `${tag}: "${words.start}" from the palette leaves the keyboard in its dialog (${await focused(page)})`);
      await page.keyboard.press('Escape');
      await startDialog.waitFor({ state: 'detached', timeout: 5000 });
      // The phone shows the place the Start window came from, not the terminal: open the terminal again.
      if (!(await page.locator('.xterm-screen').count())) {
        await page.goto(`${origin}/#/agent/${encodeURIComponent(shell)}`);
        await page.waitForSelector('.xterm-screen', { timeout: 30000 });
      }
      await page.locator('.xterm-screen').first().click();
      check(await focused(page) === 'terminal', `${tag}: the terminal has the keyboard again`);

      // The hub comes back with a renamed build: the window finds its entry gone and says so.
      const notice = page.locator('[data-updated-notice]');
      const missing = page.waitForResponse((r) => r.url() === origin + entry && r.request().method() === 'HEAD', { timeout: 30000 });
      await stack.stopHub();
      stack.startHub(updated);
      check((await missing).status() === 404, `${tag}: the hub came back without the window's build`);
      await notice.waitFor({ timeout: 30000 });
      check(await focused(page) === 'terminal', `${tag}: the notice does not take the keyboard from the terminal`);

      await page.keyboard.press('Tab');
      check(await focused(page) === 'terminal', `${tag}: Tab stays in the terminal (its program's key)`);
      // Esc closes the palette and gives the keyboard back to the terminal (it was left on nothing before t-6414).
      await page.keyboard.press('Control+Shift+K');
      await page.locator('.palette input').waitFor({ timeout: 5000 });
      await page.keyboard.press('Escape');
      await page.waitForFunction(() => !document.querySelector('.palette') && document.activeElement !== document.body, null, { timeout: 5000 }).catch(() => {});
      check(await focused(page) === 'terminal', `${tag}: Esc closes the palette and the terminal has the keyboard again (${await focused(page)})`);
      await page.keyboard.press('Control+Shift+K');
      await page.locator('.palette input').waitFor({ timeout: 5000 });
      await page.keyboard.type(words.command);
      const options = await page.locator('.palette [role=option]').allInnerTexts();
      check(options[0]?.includes(words.command), `${tag}: the palette offers "${words.command}" first (${options.join(' | ') || 'nothing'}; lang ${await page.locator('html').getAttribute('lang')})`);
      await page.keyboard.press('Enter');
      // The command runs as the palette closes (its focus hand-back comes a moment after it is gone).
      await page.waitForFunction(() => !document.querySelector('.palette') && document.activeElement !== document.body, null, { timeout: 5000 }).catch(() => {});
      check(await focused(page) === 'reload', `${tag}: "${words.command}" puts the keyboard on ${words.reload} (${await focused(page)})`);
      await page.keyboard.press(tab);
      check(await focused(page) === `notice: ${words.close}`, `${tag}: Tab goes on to ${words.close} (${await focused(page)})`);
      await page.keyboard.press(`Shift+${tab}`);
      check(await focused(page) === 'reload', `${tag}: Shift+Tab comes back to ${words.reload}`);
      await Promise.all([page.waitForNavigation({ waitUntil: 'domcontentloaded', timeout: 30000 }), page.keyboard.press('Enter')]);
      await page.waitForSelector(`script[type="module"][src="${newer}"]`, { state: 'attached', timeout: 30000 });
      check(true, `${tag}: Enter on ${words.reload} reloads into the new build`);
      if (frame === 'desktop') await releaseKeys(stack.page.context().browser(), origin, lang, words);
      check(errors.length === 0, `${tag}: no page errors${errors.length ? `: ${errors.join(' | ')}` : ''}`);
    } finally {
      await stack.close();
    }
  }
}
console.log(failed ? `${failed} failed` : 'all ok');
process.exit(failed ? 1 : 0);

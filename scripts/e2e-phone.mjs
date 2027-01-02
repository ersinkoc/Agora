// End-to-end check of the phone-sized window (ADR-0067 rung 2) in a real browser: a shell agent and a chat agent asking permission,
// then at 360 × 740, 390 × 844, 844 × 390 (a phone held sideways) and 768 × 1024 (a tablet) on a touch screen: the list shows what
// needs you first with Allow in reach, every control is at least 44 px, an agent opens in one column with Back, the key bar sends
// Esc, an arrow and Ctrl+C to the shell, and Allow answers the request (signed by this browser, as anywhere else). With the High
// contrast and Large text themes the 44 px targets and the key bar still hold, and the theme editor opens as a screen.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-phone.mjs
//   AGORA_SCREENSHOTS=<dir> node scripts/e2e-phone.mjs   # also writes phone-*.png in both themes
//
// Needs git, sh and a Chromium (CHROME=<path>, default: Playwright's cache). Uses a throw-away folder; changes nothing else.
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { pressAnswer } from './e2e-frame.mjs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { engine } from './e2e-engine.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });
let stack;
// Machines says "this Agora keeps no release" only while a machine takes updates, so this node is told that a supervisor runs it, as an
// installed one is. The program an update would swap is a path in a folder of this run, where nothing stands; never the real program. This
// process starts the node, so its own number is the supervisor's: a node on Linux and macOS believes the two words only beside it, as
// `agora supervise` gives them.
const programs = mkdtempSync(join(tmpdir(), 'agt-program-'));
const nodeEnv = { AGORA_SUPERVISOR: 'update-v1', AGORA_SUPERVISOR_PID: String(process.pid), AGORA_PROGRAM: join(programs, 'agora') };

// Whether the phone's screen scrolls sideways (something wider than the phone pushes the rest off it).
const sideways = (page) => page.evaluate(() => { const m = document.querySelector('.phone__main'); return !!m && m.scrollWidth > m.clientWidth + 1; });

// Controls a finger presses in the phone window (and the key bar) that are smaller than 44 px.
const tooSmall = (page) => page.evaluate(() => [...document.querySelectorAll('.phone button, .phone a[href], .key-bar button')]
  .filter((e) => e.offsetParent && !e.closest('[role=dialog]'))
  .map((e) => [e, e.getBoundingClientRect()])
  .filter(([, r]) => r.width > 0 && (r.width < 43.5 || r.height < 43.5))
  .map(([e, r]) => `${e.getAttribute('aria-label') || e.textContent.trim().slice(0, 20)} ${Math.round(r.width)}×${Math.round(r.height)}`));

const screen = (page) => page.evaluate(() => document.querySelector('.xterm-rows')?.innerText ?? '');

try {
  stack = await startStack({ viewport: { width: 1440, height: 900 }, nodeEnv });
  const { start, errors, origin } = stack;
  let { page } = stack;
  await start('Shell');
  const shell = decodeURIComponent(page.url().split('#/agent/')[1]);
  await page.waitForFunction(() => /\$\s*$/.test((document.querySelector('.xterm-rows')?.innerText ?? '').trim()), null, { timeout: 30000 });
  await start('Fake chat agent');
  await page.waitForSelector('form textarea', { timeout: 10000 });
  await page.fill('form textarea', 'ask');
  await page.click('button:has-text("Send")');

  // A desktop window is the window it was: no phone column, no key bar.
  await page.goto(`${origin}/#/agent/${encodeURIComponent(shell)}`);
  await page.waitForSelector('.xterm-rows', { timeout: 10000 });
  check(!(await page.locator('.phone, .key-bar').count()), 'a desktop window has neither the phone column nor the key bar');

  // A touch screen, as a phone's browser reports it. Chromium turns it on in this page (CDP). WebKit has no CDP: there the same
  // signed-in window opens again in a context with a touch screen (`hasTouch`), with the sign-in but not the device (its signing key
  // cannot be copied: the browser keeps it non-extractable). That window makes a device of its own, which the node trusts as the
  // harness does for the first one.
  if (engine === 'chromium') {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  } else {
    const signedIn = await page.context().storageState();
    const touchCtx = await page.context().browser().newContext({ ignoreHTTPSErrors: true, viewport: page.viewportSize(), hasTouch: true, storageState: signedIn });
    page = await touchCtx.newPage();
    page.on('pageerror', (e) => errors.push(e.message));
    // The trust command is in Settings › Devices and trust: the old frame's page section, or under the shell (t-3703) the Settings
    // place's section, which a bare #/device does not choose.
    await page.goto(`${origin}/#/device/devices`);
    await page.waitForSelector('.codebox');
    const trust = (await page.locator('.codebox').innerText()).trim().split(/\s+/);
    stack.run(['node', 'trust', trust[3], trust[4]]);
    await page.goto(`${origin}/#/agent/${encodeURIComponent(shell)}`);
    await page.waitForSelector('.xterm-rows', { timeout: 10000 });
  }
  check(await page.evaluate(() => matchMedia('(pointer: coarse)').matches), 'the browser reports a touch screen');

  for (const [w, h] of [[360, 740], [390, 844], [844, 390], [768, 1024]]) {
    await page.setViewportSize({ width: w, height: h });
    const tag = `${w}x${h}`;
    await page.goto(`${origin}/#/`);
    if (w === 768) {
      // A tablet keeps the full window (either frame: the shell, t-3703, or the old one); its terminals get the key bar.
      await page.waitForSelector('.ide, .shell', { timeout: 10000 });
      check(!(await page.locator('.phone').count()), `${tag}: a tablet keeps the full window`);
      await page.goto(`${origin}/#/agents`);
      // The touch sidebar can still be resizing when its first row appears. Measure the name and its own arrow together.
      const fits = await page.waitForFunction(() => {
        const row = document.querySelector('.shell-side [data-agent-row]');
        const name = row?.querySelector('[data-agent-name]')?.getBoundingClientRect();
        const more = row?.parentElement?.querySelector('[data-agent-more]')?.getBoundingClientRect();
        return name?.width >= 44 && more?.width >= 44 && more.height >= 44;
      }, null, { timeout: 5000 }).then(() => true, () => false);
      check(fits, `${tag}: room for a name and a full touch target`);
      await page.goto(`${origin}/#/agent/${encodeURIComponent(shell)}`);
      await page.waitForSelector('.key-bar', { timeout: 10000 });
      check(true, `${tag}: the terminal has the key bar`);
      for (const scheme of ['light', 'dark']) {
        await page.emulateMedia({ colorScheme: scheme });
        await page.waitForTimeout(400);
        if (shots) await page.screenshot({ path: join(shots, `phone-${tag}-agent-${scheme}.png`) });
      }
      continue;
    }
    await page.waitForSelector('.phone', { timeout: 10000 });
    const allow = page.locator('.phone').getByRole('button', { name: 'Allow', exact: true });
    await allow.first().waitFor({ timeout: 15000 });
    // The phone window takes its height from the visual viewport's resize event, which comes a moment after the window changed size
    // (Phone.tsx `useVisibleHeight`). Turned from 390×844 to 844×390, it was still 844 px tall when looked at at once in 10 of 27 runs
    // in Chrome on the Mac (the visual viewport already said 390), and fit 135 to 237 ms later. So it is measured once it fits the window.
    await page.waitForFunction(() => Math.abs((document.querySelector('.phone')?.getBoundingClientRect().height ?? 0) - innerHeight) < 1, null, { timeout: 5000 });
    const box = await allow.first().boundingBox();
    check(!!box && box.y + box.height <= h, `${tag}: Allow is on the first screen, before any scrolling`);
    // t-4479: the requests come first, with no heading over their card (the section keeps the name for a screen reader).
    const first = page.locator('.phone-section').first();
    const label = await first.getAttribute('aria-label');
    const cardFirst = await first.evaluate((s) => !!s.querySelector('[id^="phone-ask-"]') && !s.querySelector(':scope > .phone-section__title'));
    check(label === 'Needs you' && cardFirst, `${tag}: the requests come first, their card with no heading over it (${label}, ${cardFirst})`);
    const small = await tooSmall(page);
    check(small.length === 0, `${tag}: every control on the list is at least 44 px${small.length ? `: ${small.join(', ')}` : ''}`);
    check(!(await sideways(page)), `${tag}: nothing on the list is wider than the screen`);
    for (const scheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme: scheme });
      await page.waitForTimeout(400); // colours change with a short transition
      if (shots) await page.screenshot({ path: join(shots, `phone-${tag}-home-${scheme}.png`) });
    }

    // One tap on the agent opens it, in one column, with Back.
    await page.locator('.phone-row', { hasText: 'shell' }).first().click();
    await page.waitForSelector('.key-bar', { timeout: 10000 });
    await page.waitForFunction(() => /\$\s*$/.test((document.querySelector('.xterm-rows')?.innerText ?? '').trim()), null, { timeout: 30000 });
    const small2 = await tooSmall(page);
    check(small2.length === 0, `${tag}: every control on the agent is at least 44 px${small2.length ? `: ${small2.join(', ')}` : ''}`);
    const fits = await page.evaluate(() => { const b = document.querySelector('.key-bar'); return !!b && b.scrollWidth <= b.clientWidth; });
    check(fits, `${tag}: the whole key bar fits the width`);
    const term = await page.locator('.phone [role=region].terminal-host').boundingBox();
    check(!!term && term.width >= w - 40, `${tag}: the terminal takes the width (${Math.round(term?.width ?? 0)} px)`);
    for (const scheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme: scheme });
      await page.waitForTimeout(400); // colours change with a short transition
      if (shots) await page.screenshot({ path: join(shots, `phone-${tag}-agent-${scheme}.png`) });
    }
    await page.getByRole('button', { name: 'Back to the list', exact: true }).click();
    await page.waitForFunction(() => location.hash === '#/', null, { timeout: 5000 });
    check(true, `${tag}: Back returns to the list`);
    if (w <= 390) {
      // t-19033: what the hub answers about releases is drawn above the machines; it came a moment after them and pushed every row down. The
      // first look at Machines and a later one: where the row stands, frame by frame, from its first drawing on.
      for (const look of ['the first look', 'opened again']) {
        // From Settings, once it can check for a release: a window that has just been loaded (WebKit loads it anew here) has the hub's first
        // answer about releases then.
        await page.goto(`${origin}/#/settings/about`);
        await page.locator('[data-release-check]').waitFor({ timeout: 10000 });
        await page.locator('.machine-card__actions').first().waitFor({ state: 'detached' });
        const at = await page.evaluate(async () => {
          const seen = []; location.hash = '#/machines';
          for (let from = 0, now = performance.now(); !from || now - from < 1500; now = performance.now()) {
            await new Promise(done => requestAnimationFrame(done));
            const row = document.querySelector('[data-phone-machine-row]');
            if (row) { from ||= now; const top = Math.round(row.getBoundingClientRect().top); if (seen.at(-1) !== top) seen.push(top); }
          }
          return seen;
        });
        check(at.length === 1, `${tag}: a machine's row stays where it is first drawn, ${look} (${at.join(', then ')} px)`);
      }
      check(await page.locator('.machines-updates-none').count() === 1, `${tag}: this Agora keeps no release, and Machines says so`);
      const actions = page.locator('.machine-card__actions:has(> a):has(button)').first();
      await actions.waitFor();
      await page.evaluate(() => document.fonts.ready);
      const compact = await actions.locator('xpath=ancestor::*[@data-phone-machine-row]').count();
      // Read in one go: the page above may still grow by a line, and three readings of their own would see the row at two places.
      const [manage, start, terminal] = compact ? await actions.evaluate(row => ['a', '[data-machine-start]', '[data-machine-terminal]']
        .map(one => row.querySelector(one).getBoundingClientRect().toJSON())) : await actions.locator('a, button').evaluateAll(nodes =>
        nodes.map(node => node.getBoundingClientRect().toJSON()));
      if (compact) {
        // M7c: the maintainer's compact phone row keeps all three direct actions on its second line.
        check(manage.top === start.top && start.top === terminal.top && manage.right <= start.left && start.right <= terminal.left,
          `${tag}: compact row keeps Manage, Start and New terminal together`);
        for (const [action, box] of [['Manage', manage], ['Start an agent', start], ['New terminal', terminal]]) {
          check(box.width >= 44 && box.height >= 44, `${tag}: ${action} takes at least 44 px (${box.width} x ${box.height})`);
        }
      } else {
        check(manage.bottom <= start.top && start.top === terminal.top && start.right <= terminal.left,
          `${tag}: Manage above Start and New terminal on one line`);
      }
    }
  }

  // The window's other pages keep their own page on a phone, under the phone's bar, with a Back a finger can press. On a phone Settings is reached from
  // Home's header (S7a, t-11055; t-3703: without the shell it is still a page), so its Back leads to Home.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${origin}/#/device`);
  await page.waitForSelector('.codebox, header.ide-bar', { timeout: 10000 });
  const backButton = page.getByRole('button', { name: 'Back to Home', exact: true });
  const back = await backButton.boundingBox();
  check(!!back && back.height >= 43.5, `a page's Back is at least 44 px tall (${Math.round(back?.height ?? 0)})`);
  for (const scheme of ['light', 'dark']) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.waitForTimeout(400);
    if (shots) await page.screenshot({ path: join(shots, `phone-390x844-device-${scheme}.png`) });
  }
  await backButton.click();
  await page.waitForFunction(() => location.hash === '#/', null, { timeout: 5000 });
  check(true, "a page's Back returns to Home");

  // ADR-0068 themes on a phone: High contrast and Large text keep 44 px targets and a key bar that fits; the theme editor is a
  // screen of its own with Back.
  const pickTheme = async (name) => {
    await page.goto(`${origin}/#/`);
    // Search is in the top bar of every list screen (t-4361; More is a page since t-4421, without a second Search).
    await page.locator('.phone__top').getByRole('button', { name: 'Search', exact: true }).click();
    await page.keyboard.type(name);
    await page.keyboard.press('Enter');
    await page.waitForTimeout(400);
  };
  await page.emulateMedia({ colorScheme: 'dark' });
  for (const [theme, file] of [['Theme: High contrast', 'high-contrast'], ['Theme: Large text', 'large-text']]) {
    for (const [w, h] of [[360, 740], [390, 844]]) {
      const tag = `${w}x${h} ${file}`;
      await page.setViewportSize({ width: w, height: h });
      await pickTheme(theme);
      await page.waitForSelector('.phone', { timeout: 10000 });
      const small = await tooSmall(page);
      check(small.length === 0, `${tag}: every control on the list is at least 44 px${small.length ? `: ${small.join(', ')}` : ''}`);
      check(!(await sideways(page)), `${tag}: nothing on the list is wider than the screen`);
      if (shots) await page.screenshot({ path: join(shots, `phone-${w}x${h}-home-${file}.png`) });
      await page.goto(`${origin}/#/agent/${encodeURIComponent(shell)}`);
      await page.waitForSelector('.key-bar', { timeout: 10000 });
      await page.waitForTimeout(300);
      const small2 = await tooSmall(page);
      check(small2.length === 0, `${tag}: every control on the agent is at least 44 px${small2.length ? `: ${small2.join(', ')}` : ''}`);
      const fits = await page.evaluate(() => { const b = document.querySelector('.key-bar'); return !!b && b.scrollWidth <= b.clientWidth; });
      check(fits, `${tag}: the whole key bar fits the width`);
      if (shots) await page.screenshot({ path: join(shots, `phone-${w}x${h}-agent-${file}.png`) });
    }
  }
  await page.setViewportSize({ width: 390, height: 844 });
  await pickTheme('Edit theme');
  await page.locator('[data-settings-section="appearance"] section[aria-label="Theme"]').waitFor();
  check(true, 'on a phone, Edit theme opens the editor inside Appearance');
  if (shots) await page.screenshot({ path: join(shots, 'phone-390x844-theme-editor-large-text.png') });
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await page.locator('[data-settings-section="appearance"] [data-settings-only]').waitFor();
  check(true, 'Back leaves the theme editor for Appearance');
  await page.goto(`${origin}/#/`);
  await pickTheme('Theme: Dark');

  // The key bar's bytes reach the program: `cat -v` shows Esc and an arrow as text; Ctrl then c ends it.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(`${origin}/#/agent/${encodeURIComponent(shell)}`);
  await page.waitForSelector('.key-bar', { timeout: 10000 });
  await page.focus('.xterm-helper-textarea');
  await page.keyboard.type('cat -v\n', { delay: 5 });
  await page.waitForTimeout(500);
  const bar = page.getByRole('toolbar', { name: 'Terminal keys' });
  await bar.getByRole('button', { name: 'Esc', exact: true }).click();
  await bar.getByRole('button', { name: 'Left', exact: true }).click();
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => (document.querySelector('.xterm-rows')?.innerText ?? '').includes('^[^[[D'), null, { timeout: 5000 }).catch(() => {});
  check((await screen(page)).includes('^[^[[D'), 'Esc and Left from the key bar reach the program as ESC and ESC [ D');
  const focused = await page.evaluate(() => document.activeElement?.classList.contains('xterm-helper-textarea'));
  check(focused, 'pressing a key bar key keeps the focus in the terminal (the touch keyboard stays open)');
  await bar.getByRole('button', { name: 'Ctrl', exact: true }).click();
  check((await bar.getByRole('button', { name: 'Ctrl', exact: true }).getAttribute('aria-pressed')) === 'true', 'Ctrl shows that it is on');
  await page.keyboard.type('c');
  await page.waitForTimeout(300);
  check((await bar.getByRole('button', { name: 'Ctrl', exact: true }).getAttribute('aria-pressed')) === 'false', 'Ctrl lets go after one key');
  await page.keyboard.type('echo after-ctrl-c\n', { delay: 5 });
  await page.waitForFunction(() => (document.querySelector('.xterm-rows')?.innerText ?? '').split('after-ctrl-c').length > 2, null, { timeout: 5000 }).catch(() => {});
  check((await screen(page)).split('after-ctrl-c').length > 2, 'Ctrl then c ends `cat` (the shell runs the next command)');

  // Allow on the list answers the request, signed by this browser like anywhere else.
  await page.goto(`${origin}/#/`);
  const allow = page.locator('.phone').getByRole('button', { name: 'Allow', exact: true });
  // T44: Allow does nothing for its dwell after the screen is drawn (aria-disabled meanwhile); wait it out, as a person reading it does.
  await page.locator('.phone button.kit-btn--primary:not([aria-disabled])', { hasText: /^Allow$/ }).first().waitFor({ timeout: 10000 });
  await pressAnswer(allow.first());
  await page.waitForFunction(() => !document.querySelector('.phone .kit-btn--primary'), null, { timeout: 10000 }).catch(() => {});
  check((await allow.count()) === 0, 'one tap on Allow answers the request and it leaves the list');
  check((await page.locator('[role=alert]').count()) === 0, 'no error is shown');

  // A notice's link to an approval opens the agent that asks (here: answered already, so the list).
  await page.goto(`${origin}/#/approvals/laptop%2Fnone`);
  await page.waitForFunction(() => location.hash === '#/', null, { timeout: 5000 }).catch(() => {});
  check(await page.evaluate(() => location.hash === '#/'), 'a link to an approval that is already answered opens the list');

  // The install manifest names icons the hub serves.
  const manifest = await (await page.request.get(`${origin}/manifest.webmanifest`)).json();
  for (const icon of manifest.icons) {
    const r = await page.request.get(`${origin}${icon.src}`);
    check(r.ok() && (r.headers()['content-type'] ?? '').startsWith(icon.type), `the manifest's ${icon.src} is served as ${icon.type}`);
  }
  check(manifest.icons.some((i) => i.purpose === 'maskable'), 'the manifest has a maskable icon');
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  console.log('FAIL', e.message);
  failed = true;
} finally {
  await stack?.close();
  rmSync(programs, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);

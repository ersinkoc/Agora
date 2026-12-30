// ADR-0140 Amendment A: a disposable local hub/node and two independent browser stores.
// Build agora + agora-fake-agent and apps/web first. PW_DIR points to playwright-core.
// AGORA_TEST_BINARY=<supported agora> node scripts/e2e-agent-looks-sync.mjs
// AGORA_LOOKS_OLD_HUB=1 checks the older-hub fallback instead of supported sync.
// AGORA_LOOKS_LANG=tr AGORA_SCREENSHOTS=<folder> captures four actual views for the Turkish proof sheet.
import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { connect } from 'node:net';
import { join, resolve } from 'node:path';
import { startStack, settleHubRecord, root } from './browser-harness.mjs';
import { chooseFrame, goPlace } from './e2e-frame.mjs';

if (process.env.AGORA_REMOTE_ORIGIN) throw Error('This check needs its own disposable local hub');
const KEY = 'agora.agentLooks.v1', GENERAL = 'agora.agent.look.v1';
const lang = process.env.AGORA_LOOKS_LANG === 'tr' ? 'tr' : 'en';
const oldHub = process.env.AGORA_LOOKS_OLD_HUB === '1';
const shots = process.env.AGORA_SCREENSHOTS && resolve(process.env.AGORA_SCREENSHOTS);
if (shots) mkdirSync(shots, { recursive: true });
const word = (file, key) => {
  const source = readFileSync(join(root, 'locales', lang, file), 'utf8');
  const found = source.match(new RegExp(`^${key} = ([^\\r\\n]+)$`, 'm'));
  assert.ok(found, `plain fixture word ${key}`); return found[1];
};
const w = {
  agents: lang === 'tr' ? 'Ajanlar' : 'Agents', choose: word('web.ftl', 'agent-look-choose'),
  save: word('web.ftl', 'layout-save'), cancel: word('web.ftl', 'layout-cancel'),
  scope: word('agent-choice.ftl', 'look-choice-scope'), snail: word('agent-choice.ftl', 'look-choice-snail'),
  emoji: word('agent-choice.ftl', 'look-choice-emoji'), general: word('agent-choice.ftl', 'look-choice-general'),
  closed: word('web.ftl', 'closed-section'), forget: word('web.ftl', 'closed-forget'),
};
const report = { engine: process.env.E2E_ENGINE ?? 'chromium', lang, oldHub, source: process.env.AGORA_LOOKS_SOURCE ?? null, status: 'running', checks: [], frames: [], focusChecks: [], focusEvidence: 'Trusted keyboard focus between a same-origin child frame and its parent; no OS window activation claim' };
let stack, phoneContext;
try {
  stack = await startStack({ binary: process.env.AGORA_TEST_BINARY, ...(process.env.AGORA_TEST_EMBEDDED_WEB ? { web: '' } : {}), shellLaunch: [process.execPath, '-e', 'setTimeout(() => {}, 600000)'] });
  const { page: laptop, run, proj, origin, hubDir, errors } = stack;
  const id = run(['agent', 'start', 'fake-adapter', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(id, 'the fake adapter started');
  const elsewhere = [], navigation = new Map();
  const watch = page => {
    page.setDefaultTimeout(20000); navigation.set(page, 0);
    page.on('request', request => {
      if (request.isNavigationRequest() && request.frame() === page.mainFrame()) navigation.set(page, navigation.get(page) + 1);
      const url = new URL(request.url());
      if (url.origin !== new URL(origin).origin && !['data:', 'blob:', 'about:'].includes(url.protocol)) elsewhere.push(request.url());
    });
    page.on('websocket', socket => {
      const url = new URL(socket.url()); url.protocol = url.protocol === 'wss:' ? 'https:' : 'http:';
      if (url.origin !== new URL(origin).origin) elsewhere.push(socket.url());
    });
  };
  watch(laptop);
  await laptop.evaluate(({ key, lang }) => { localStorage.setItem(key, 'logo'); localStorage.setItem('ui.language', lang); }, { key: GENERAL, lang });
  await laptop.reload(); await goPlace(laptop, w.agents);
  const row = laptop.locator(`[data-agent-row$="/${id}"]`).first(); await row.waitFor();
  const agent = await row.getAttribute('data-agent-row'); assert.ok(agent);
  // Give the fake agent a readable personal name through the real control, not a seeded name/appearance cache.
  await row.hover(); await laptop.locator(`[data-agent-rename="${agent}"]`).first().click();
  const naming = laptop.locator(`[data-agent-naming="${agent}"] input`).first();
  await naming.fill('Deniz'); await naming.press('Enter'); await row.waitFor();
  await laptop.waitForTimeout(2500); // existing keyed settings wait 1.5 s before writing
  const read = page => page.evaluate(({ key, agent }) => JSON.parse(localStorage.getItem(key) ?? '{}').looks?.[agent], { key: KEY, agent });
  const text = page => page.evaluate(key => localStorage.getItem(key), KEY);
  const dialog = page => page.locator('[data-agent-choice-dialog]');
  let phone;
  const phoneRow = () => phone.locator(`[data-agent-row="${agent}"]`).first();
  const signInPhone = async () => {
    phoneContext = await laptop.context().browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 390, height: 844 }, reducedMotion: 'reduce' });
    await chooseFrame(phoneContext);
    await phoneContext.addInitScript(key => {
      if (localStorage.getItem(key) === null) localStorage.setItem(key, 'emoji');
      if (localStorage.getItem('ui.language') === null) localStorage.setItem('ui.language', 'en');
    }, GENERAL);
    phone = await phoneContext.newPage(); phone.on('pageerror', error => errors.push(error.message)); watch(phone);
    await phone.goto(`${origin}/`);
    const code = run(['hub', 'login', '--hub-dir', hubDir]).match(/app: (\S+) \(/)?.[1]; assert.ok(code);
    let typed = '';
    for (let attempt = 0; attempt < 20 && typed !== code; attempt++) {
      await phone.fill('input', code); await phone.waitForTimeout(100); typed = await phone.inputValue('input');
    }
    assert.equal(typed, code, 'the sign-in field keeps the fixture code'); await phone.click('button[type=submit]');
    await settleHubRecord(phone); // the initial sign-in is English; the fixture then chooses its UI language
    await phone.evaluate(lang => localStorage.setItem('ui.language', lang), lang);
    await phone.goto(`${origin}/#/agents`); await phone.reload(); await phoneRow().waitFor();
  };
  await signInPhone();
  assert.equal(await read(phone), undefined, 'the second independent store starts with no appearance');
  const open = async (page, narrow = false) => {
    await page.bringToFront();
    if (narrow) {
      await page.locator(`.phone-agents [data-agent-more="${agent}"]`).first().click();
      await page.locator('[data-agent-sheet] [data-back-action]').filter({ hasText: w.choose }).click();
    } else {
      await goPlace(page, w.agents); await row.click({ button: 'right' });
      await page.getByRole('menuitem', { name: w.choose, exact: true }).click();
    }
    await dialog(page).waitFor();
    assert.ok((await dialog(page).locator('.kit-dialog__title').textContent()).includes('Deniz'));
    assert.equal(await dialog(page).locator('[data-agent-choice-scope]').textContent(), w.scope);
  };
  const close = async (page, action) => {
    await dialog(page).getByRole('button', { name: action, exact: true }).click();
    await dialog(page).waitFor({ state: 'detached' });
  };
  const chooseSnail = page => dialog(page).locator('[data-agent-choice-characters]').getByRole('radio', { name: w.snail, exact: true }).click();
  // Headless WebKit keeps both pages visible/focused: bringToFront emits no focus event there.
  // Tab through a real same-origin frame produces trusted blur/focus in the browser engine, with no synthetic event or reload.
  // This exercises the product's focus handler; it does not prove a desktop OS window switch.
  const keyboardFocus = async target => {
    const nav = navigation.get(target); await target.bringToFront();
    await target.evaluate(() => {
      const host = document.createElement('div'); host.id = 'test-keyboard-focus';
      host.innerHTML = '<input><iframe srcdoc="<input>"></iframe><input>';
      document.body.append(host); window.testEvents = [];
      const track = event => window.testEvents.push([event.type, event.isTrusted]);
      for (const kind of ['blur', 'focus']) window.addEventListener(kind, track, { once: true });
      host.firstElementChild.focus({ preventScroll: true });
    });
    const child = target.frameLocator('#test-keyboard-focus iframe').locator('input'); await child.waitFor({ state: 'attached' });
    await target.locator('#test-keyboard-focus > input').first().press('Tab');
    assert.equal(await child.evaluate(element => document.activeElement === element), true);
    await child.press('Tab');
    assert.equal(await target.locator('#test-keyboard-focus > input').last().evaluate(element => document.activeElement === element), true);
    const events = await target.evaluate(() => { document.querySelector('#test-keyboard-focus').remove(); return window.testEvents; });
    assert.deepEqual(events, [['blur', true], ['focus', true]]); assert.equal(navigation.get(target), nav);
    report.focusChecks.push({ events, topDocumentLoads: navigation.get(target) - nav });
  };
  const received = async (target, wanted, source) => {
    if ((await read(target))?.id !== wanted) await keyboardFocus(target);
    for (let n = 0; n < 40; n++) {
      if ((await read(target))?.id === wanted) return;
      await source.bringToFront(); await target.bringToFront(); await target.waitForTimeout(500);
    }
    assert.equal((await read(target))?.id, wanted, `the other browser received ${wanted || 'the reset'}`);
  };
  await open(laptop); const before = await text(laptop); await chooseSnail(laptop); await close(laptop, w.cancel);
  assert.equal(await text(laptop), before, 'Cancel writes no choice'); report.checks.push('Cancel writes no choice');
  const beforeFirstTransfer = navigation.get(phone);
  await open(laptop); await chooseSnail(laptop); await close(laptop, w.save);
  assert.equal((await read(laptop))?.id, 'character:snail'); await row.locator('[data-agent-look=character]').waitFor();
  const snailMask = await row.locator('[data-agent-look=character]').getAttribute('style');
  await laptop.waitForTimeout(2500);
  if (oldHub) {
    await laptop.bringToFront(); await phone.bringToFront(); await phone.waitForTimeout(2000);
    assert.equal(await read(phone), undefined, 'an older hub has no shared choice');
    await laptop.reload(); await row.waitFor();
    assert.equal((await read(laptop))?.id, 'character:snail', 'the older hub leaves the browser copy across reload');
    await open(laptop); assert.equal(await dialog(laptop).locator('[role=alert]').count(), 0); await close(laptop, w.cancel);
    for (const page of [laptop, phone]) assert.deepEqual((await page.getByRole('alert').allTextContents()).filter(text => text.trim()), [], 'older hub key rejection shows no global error');
    report.checks.push('older hub keeps local choice across reload without an error');
  } else {
    await received(phone, 'character:snail', laptop);
    assert.equal(navigation.get(phone), beforeFirstTransfer, 'an already-open receiver updated without a document load');
    await phoneRow().locator('[data-agent-look=character]').waitFor();
    assert.equal(await phoneRow().locator('[data-agent-look=character]').getAttribute('style'), snailMask);
    report.checks.push('already-open second browser draws the same character without reload, using trusted frame focus');
    await open(phone, true); await dialog(phone).getByRole('radio', { name: w.emoji, exact: true }).click();
    const emoji = dialog(phone).locator('[data-agent-choice-emojis] button').nth(1), glyph = await emoji.textContent();
    await emoji.click(); await close(phone, w.save); const emojiChoice = (await read(phone))?.id; assert.match(emojiChoice, /^emoji:/);
    await phone.waitForTimeout(2500); await received(laptop, emojiChoice, phone);
    assert.equal(await row.locator('[data-agent-look=emoji]').textContent(), glyph); report.checks.push('phone emoji reaches desktop');
    await open(phone, true); await dialog(phone).getByRole('button', { name: w.general, exact: true }).click(); await close(phone, w.save);
    await phone.waitForTimeout(2500); await received(laptop, '', phone);
    assert.ok((await read(laptop)).at > 0); assert.equal(await row.locator('[data-agent-look]').count(), 0);
    await phoneRow().locator('[data-agent-look=emoji]').waitFor();
    assert.equal(await laptop.evaluate(key => localStorage.getItem(key), GENERAL), 'logo');
    assert.equal(await phone.evaluate(key => localStorage.getItem(key), GENERAL), 'emoji');
    report.checks.push('reset propagates; general preferences stay device-local');
    // Keep a character on the server for the persistence, image and removal checks.
    await open(laptop); await chooseSnail(laptop); await close(laptop, w.save);
    await laptop.waitForTimeout(2500); await received(phone, 'character:snail', laptop);
    await stack.stopHub(); stack.startHub();
    await new Promise((resolveReady, reject) => {
      const deadline = Date.now() + 30000;
      const attempt = () => {
        const socket = connect({ port: stack.port, host: '127.0.0.1' });
        socket.once('connect', () => { socket.destroy(); resolveReady(); });
        socket.once('error', () => { socket.destroy(); if (Date.now() >= deadline) reject(Error('fixture hub did not restart')); else setTimeout(attempt, 200); });
      }; attempt();
    });
    // A genuinely fresh browser after restart proves the value survived in the hub, not just in two local caches.
    await phoneContext.close(); phoneContext = undefined; await signInPhone();
    await received(phone, 'character:snail', laptop); await row.waitFor();
    assert.equal((await read(laptop))?.id, 'character:snail');
    report.checks.push('same hub data survives process restart and reaches a fresh browser without seeding');
    for (const scheme of ['dark', 'light']) {
      for (const [label, page, narrow] of [['first', laptop, false], ['second', phone, true]]) {
        await page.emulateMedia({ colorScheme: scheme, reducedMotion: 'reduce' }); await open(page, narrow);
        await page.waitForFunction(scheme => document.documentElement.dataset.theme === scheme, scheme);
        assert.equal(await dialog(page).getByRole('radio', { name: w.snail, exact: true }).getAttribute('aria-checked'), 'true');
        if (shots) {
          const path = join(shots, `agent-looks-same-${lang}-${label}-${scheme}.png`);
          await dialog(page).screenshot({ path, animations: 'disabled' }); report.frames.push({ label, scheme, path });
        }
        await close(page, w.cancel);
      }
    }
    // Use the real owner action for the closed fake agent; the reset mark then follows the second browser.
    run(['agent', 'stop', id]); await laptop.bringToFront(); await goPlace(laptop, w.agents);
    const ended = laptop.getByRole('region', { name: w.closed, exact: true }).first(); await ended.waitFor();
    const fold = ended.locator('button[aria-expanded]').first(); if (await fold.getAttribute('aria-expanded') === 'false') await fold.click();
    await ended.getByRole('button', { name: w.forget, exact: true }).first().click();
    await laptop.waitForFunction(({ key, agent }) => JSON.parse(localStorage.getItem(key) ?? '{}').looks?.[agent]?.id === '', { key: KEY, agent });
    await laptop.waitForTimeout(2500); await received(phone, '', laptop);
    assert.ok((await read(phone)).at > 0); await ended.waitFor({ state: 'detached' });
    await phone.reload(); await phone.waitForSelector('.phone');
    assert.equal((await read(phone))?.id, '', 'the removed agent does not revive its character');
    report.checks.push('UI removal writes a shared reset and a fresh read does not revive the removed choice');
  }
  // Older-hub mode still captures its neutral scope text in both themes.
  if (oldHub) for (const scheme of ['dark', 'light']) {
    await laptop.emulateMedia({ colorScheme: scheme, reducedMotion: 'reduce' }); await open(laptop);
    await laptop.waitForFunction(scheme => document.documentElement.dataset.theme === scheme, scheme);
    if (shots) await dialog(laptop).screenshot({ path: join(shots, `agent-looks-sync-older-${lang}-${scheme}.png`), animations: 'disabled' });
    await close(laptop, w.cancel);
  }
  assert.deepEqual(elsewhere, [], 'HTTP and WebSocket requests stay on this hub'); assert.deepEqual(errors, [], 'no page errors');
  Object.assign(report, { status: 'passed', pageErrors: errors.length, otherOrigins: elsewhere.length });
  console.log(JSON.stringify(report));
} catch (error) {
  report.status = 'failed'; report.failure = error.message; throw error;
} finally {
  await phoneContext?.close(); await stack?.close();
  if (shots) writeFileSync(join(shots, 'agent-looks-sync-report.json'), JSON.stringify(report, null, 2));
}

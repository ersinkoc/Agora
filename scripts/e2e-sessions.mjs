// Where you're signed in (ADR-0067 rung 5) and the public address (rung 4) in a real browser: a throw-away hub, a laptop window
// and a phone signed in as the same owner. The laptop lists both, signs the phone out (its session is refused at once), and once a
// public name is turned on (`agora remote proxy`) every window says the hub is reachable from the internet.
//
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-sessions.mjs
// See browser-harness.mjs for prerequisites. AGORA_SCREENSHOTS=<dir> saves the list and the status line in both themes.
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import assert from 'node:assert/strict';
import { startStack } from './browser-harness.mjs';

const PHONE_UA = 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1';
const PUBLIC = 'agora.example.com';
const token = (page) => page.evaluate(() => sessionStorage.getItem('agora.hubToken') ?? localStorage.getItem('agora.hubToken'));
const sessionsStatus = (page, tok) => page.evaluate(async (t) => (await fetch('/api/sessions', { headers: { authorization: `Bearer ${t}` } })).status, tok);

let stack;
try {
  stack = await startStack();
  const { page, origin, errors, run, hubDir } = stack;
  page.setDefaultTimeout(20_000);
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.screenshot({ path: join(shots, `sessions-${name}-${theme}.png`) });
    }
  };

  // A screen password first (the public name needs one), set from this window so its own session stays.
  const laptopToken = await token(page);
  assert.ok(laptopToken, 'the laptop window holds a session');
  const set = await page.evaluate(async (t) => (await fetch('/api/password', { method: 'POST', headers: { 'content-type': 'application/json', authorization: `Bearer ${t}` }, body: JSON.stringify({ password: 'a long enough password' }) })).status, laptopToken);
  assert.equal(set, 200);

  // The phone: another browser of the same owner.
  const ctx = await page.context().browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 390, height: 844 }, userAgent: PHONE_UA });
  const phone = await ctx.newPage();
  phone.on('pageerror', (e) => errors.push(e.message));
  phone.setDefaultTimeout(20_000);
  await phone.goto(`${origin}/`);
  await phone.fill('input', run(['hub', 'login', '--hub-dir', hubDir]).match(/app: (\S+) \(/)[1]);
  await phone.click('button[type=submit]');
  await phone.waitForFunction(() => !!(sessionStorage.getItem('agora.hubToken') ?? localStorage.getItem('agora.hubToken')));
  const phoneToken = await token(phone);
  assert.equal(await sessionsStatus(phone, phoneToken), 200);

  // The public name, as the owner turns it on at the hub's machine; the windows ask at sign-in and every minute, so load again.
  run(['remote', 'proxy', '--trust-header', 'CF-Connecting-IP', '--host', PUBLIC, '--hub-dir', hubDir]);
  await page.waitForTimeout(2500); // the hub reads the file again every 2 s
  await page.goto(`${origin}/#/`);
  await page.reload();
  const reach = page.locator('[data-region="status-line"] [data-public-reach]');
  await reach.waitFor();
  assert.equal((await reach.innerText()).trim(), `Reachable from the internet at ${PUBLIC}`);
  console.log('ok   the status line says the hub is reachable from the internet, at its public name');
  await shoot('status-line');

  // It stays on every screen: following it to Settings keeps it in the page's header, and the phone says it on its own screens.
  await reach.click();
  // The old frame opens the Settings page there; the window shell opens its Settings place on Sign-in and lock, under its status line.
  await page.waitForFunction(() => location.hash === '#/device/sessions' || !!document.querySelector('main[data-place="settings"] [data-settings-section="sign-in"]'));
  await page.locator('header [data-public-reach], [data-region="status-line"] [data-public-reach]').first().waitFor();
  await phone.reload();
  await phone.locator('[data-public-reach]').first().waitFor();
  assert.match(await phone.locator('[data-public-reach]').first().innerText(), new RegExp(`Reachable from the internet at ${PUBLIC.replace(/\./g, '\\.')}`));
  if (shots) { mkdirSync(shots, { recursive: true }); for (const theme of ['dark', 'light']) { await phone.emulateMedia({ colorScheme: theme }); await phone.waitForTimeout(300); await phone.screenshot({ path: join(shots, `sessions-phone-${theme}.png`) }); } }
  console.log('ok   it stays in Settings after following it, and the phone says it too');

  await page.goto(`${origin}/#/device/sessions`);
  const card = page.locator('#settings-sessions');
  await card.locator('[data-sessions="2"]').waitFor();
  const text = await card.innerText();
  assert.match(text, /This window/);
  assert.match(text, /Safari on iOS/);
  console.log('ok   the laptop lists both sessions: this window, and Safari on iOS');
  await card.scrollIntoViewIfNeeded();
  await shoot('list');

  await card.getByRole('button', { name: 'Sign out Safari on iOS' }).click();
  await card.locator('[data-sessions="1"]').waitFor();
  assert.equal(await sessionsStatus(phone, phoneToken), 401, 'the phone\'s session is refused at once');
  assert.equal(await sessionsStatus(page, laptopToken), 200, 'the laptop\'s own session goes on');
  // t-5516: one session is said by its count ("1 session") and its row, "This window"; the sentence under it went.
  const left = await card.innerText();
  assert.match(left, /This window/);
  assert.doesNotMatch(left, /Safari on iOS/);
  console.log('ok   Sign out ends the phone\'s session at once and keeps this one');

  run(['remote', 'off', '--hub-dir', hubDir]);
  await page.waitForTimeout(2500);
  await page.goto(`${origin}/#/`);
  await page.reload();
  await page.locator('[data-region="status-line"]').waitFor();
  await page.waitForTimeout(1000);
  assert.equal(await reach.count(), 0, 'with the public name off the status line says nothing about it');
  console.log('ok   once it is off the status line no longer says it');

  await ctx.close();
  assert.deepEqual(errors, []);
  console.log('PASS: where you are signed in, Sign out, and the public address in the window.');
} catch (e) {
  if (stack) console.error(`window: ${(await stack.page.locator('body').innerText().catch(() => '')).replace(/\s+/g, ' ').slice(-1500)}`);
  throw e;
} finally {
  await stack?.close();
}

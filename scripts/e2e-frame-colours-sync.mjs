// ADR-0113 ("frame colours are kept the same on a person's devices") in a real browser on a real hub: the same person signed in in two
// browsers (each with its own storage) sees a colour chosen for a machine in one appear in the other, the later choice win, and a removal
// mark reach the other. The hub keeps it as the person's own opaque `frame_colours` value; every request stays on the hub's origin.
// Uses a disposable hub and node, never a real account.
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-frame-colours-sync.mjs
import assert from 'node:assert/strict';
import { startStack } from './browser-harness.mjs';
import { goPlace, shellShown } from './e2e-frame.mjs';

let stack;
try {
  stack = await startStack({ binary: process.env.AGORA_TEST_BINARY, ...(process.env.AGORA_TEST_EMBEDDED_WEB ? { web: '' } : {}) });
  const { page: laptop, run, hubDir, origin, errors } = stack;
  // A colour is only shown and chosen with two machines or more.
  await stack.addNode({ id: 'desktop', project: stack.proj });
  laptop.setDefaultTimeout(15000);
  const elsewhere = [];
  const watch = (page) => page.on('request', (r) => { const u = new URL(r.url()); if (u.origin !== new URL(origin).origin && !['data:', 'blob:'].includes(u.protocol)) elsewhere.push(r.url()); });
  watch(laptop);
  const chosen = (page) => page.evaluate(() => JSON.parse(localStorage.getItem('agora.machineColours.v1') ?? '{"machines":{}}').machines);
  const times = (page) => page.evaluate(() => JSON.parse(localStorage.getItem('agora.frameColours.at.v1') ?? '{"machines":{}}').machines);
  const comeBack = (page) => page.evaluate(() => document.dispatchEvent(new Event('visibilitychange')));
  const openMachines = async (page) => {
    await page.goto(`${origin}/#/`);
    const shot = async (e) => { if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT }); throw e; };
    if (await shellShown(page)) {
      // S3: the Machines place, the first machine in its list, then that machine's Settings tab (where its frame colour is).
      await goPlace(page, 'Machines');
      await page.locator('.shell-list .kit-row').nth(1).click().catch(shot);
      await page.locator('main nav.kit-tabs button', { hasText: 'Settings' }).click().catch(shot);
    } else {
      await page.goto(`${origin}/#/machines`);
      await page.getByRole('link', { name: /^Manage/ }).first().click().catch(shot);
      // t-12192: Manage opens the machine's page, whose frame colour is under its Settings tab (docs/ux/main-window.md, Machines), as
      // on the wide window; the list card's own swatches leave with the list, so waiting on them clicked a detached one.
      await page.locator('[data-machine-part=settings]').click().catch(shot);
      await page.waitForFunction(() => /^#\/machines\/[^/]+\/settings$/.test(location.hash)).catch(shot);
    }
    await page.locator('.machine-colour').first().waitFor().catch(async (e) => { if (process.env.SHOT) await page.screenshot({ path: process.env.SHOT }); throw e; });
  };
  const swatch = (page, colour) => page.locator('.machine-colour').first().locator(`[data-colour=${colour}]`);

  // The laptop chooses violet for the machine; the write waits 1.5 s after the change.
  await openMachines(laptop);
  await swatch(laptop, 'violet').click();
  await laptop.waitForFunction(() => Object.values(JSON.parse(localStorage.getItem('agora.machineColours.v1') ?? '{"machines":{}}').machines).includes('violet'));
  const [machine] = Object.keys(await chosen(laptop));
  assert.ok(machine, 'a machine id');
  await laptop.waitForTimeout(3000);

  // The phone: another browser, its own storage, the same person. It reads on sign-in and shows the laptop's colour.
  const ctx = await laptop.context().browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 390, height: 844 } });
  const phone = await ctx.newPage();
  watch(phone);
  phone.on('pageerror', (e) => errors.push(e.message));
  phone.setDefaultTimeout(15000);
  await phone.goto(`${origin}/`);
  await phone.fill('input', run(['hub', 'login', '--hub-dir', hubDir]).match(/app: (\S+) \(/)[1]);
  await phone.click('button[type=submit]');
  await phone.waitForFunction((m) => JSON.parse(localStorage.getItem('agora.machineColours.v1') ?? '{"machines":{}}').machines[m] === 'violet', machine, { timeout: 20000 });
  console.log('phone shows the laptop\'s choice:', JSON.stringify(await chosen(phone)));

  // The phone chooses sky later: the laptop shows it when its window comes back into view.
  await phone.waitForTimeout(1200);
  await phone.goto(`${origin}/#/`);
  await phone.waitForSelector('.ide, .phone', { timeout: 15000 }).catch(() => {});
  await phone.evaluate(() => { document.dispatchEvent(new Event('visibilitychange')); });
  // The phone chooses on its machine page's Settings tab, as the doc says (docs/ux/main-window.md, Machines), in the phone frame too
  // (t-12192: it was written into storage when the swatch was not found, so the phone's own choice went unchecked; the phone frame's
  // machine page has the same tabs as the wide window's).
  await openMachines(phone);
  await swatch(phone, 'sky').click();
  await phone.waitForTimeout(3000);
  const later = Object.entries(await chosen(phone)).find(([, c]) => c === 'sky')?.[0];
  assert.ok(later, 'the phone chose sky for a machine');
  if (process.env.DEBUG_E2E) console.log('phone after choosing:', JSON.stringify(await chosen(phone)), JSON.stringify(await times(phone)), 'swatch', await swatch(phone, 'sky').count());
  await comeBack(laptop);
  await laptop.waitForFunction((m) => JSON.parse(localStorage.getItem('agora.machineColours.v1') ?? '{"machines":{}}').machines[m] === 'sky', later, { timeout: 15000 });
  console.log('laptop shows the phone\'s later choice (another machine):', JSON.stringify(await chosen(laptop)), 'at', JSON.stringify(await times(laptop)));

  // A removal mark: the phone's choice is taken back (a time and no colour, as a sync from another device would leave it).
  await phone.evaluate((m) => {
    localStorage.setItem('agora.frameColours.at.v1', JSON.stringify({ v: 1, machines: { [m]: Date.now() + 1000 }, projects: {} }));
    localStorage.setItem('agora.machineColours.v1', JSON.stringify({ v: 1, machines: {} }));
    window.dispatchEvent(new StorageEvent('storage', { key: 'agora.machineColours.v1', newValue: localStorage.getItem('agora.machineColours.v1') }));
  }, later);
  await phone.waitForTimeout(3000);
  await comeBack(laptop);
  await laptop.waitForFunction((m) => !(m in JSON.parse(localStorage.getItem('agora.machineColours.v1') ?? '{"machines":{}}').machines), later, { timeout: 15000 });
  console.log('laptop took the mark:', JSON.stringify(await chosen(laptop)), 'times', JSON.stringify(await times(laptop)));

  // Any colour: the laptop types a code in the dialog, the phone shows it; the phone goes back to the automatic one, the laptop follows.
  await openMachines(laptop);
  await swatch(laptop, 'custom').click();
  const dialog = laptop.locator('[data-colour-dialog]');
  await dialog.locator('input:not([type=color])').fill('FFFF00');
  if (process.env.SHOT) await laptop.screenshot({ path: process.env.SHOT });
  await dialog.locator('button[type=submit]').click();
  await dialog.waitFor({ state: 'detached' });
  assert.equal(await swatch(laptop, 'custom').getAttribute('aria-checked'), 'true');
  const yellow = Object.entries(await chosen(laptop)).find(([, c]) => c === '#ffff00')?.[0];
  assert.ok(yellow, 'the laptop chose a custom colour');
  await laptop.waitForTimeout(3000);
  await comeBack(phone);
  await phone.waitForFunction((m) => JSON.parse(localStorage.getItem('agora.machineColours.v1')).machines[m] === '#ffff00', yellow, { timeout: 15000 });
  // The same machine there: the two windows may list them in another order.
  await phone.goto(`${origin}/#/machines/${encodeURIComponent(yellow)}/settings`);
  await phone.locator('.machine-colour').first().locator('[data-colour=custom][aria-checked=true]').waitFor();
  await swatch(phone, 'auto').click();
  await phone.waitForTimeout(3000);
  await comeBack(laptop);
  await laptop.waitForFunction((m) => !(m in JSON.parse(localStorage.getItem('agora.machineColours.v1')).machines), yellow, { timeout: 15000 });
  console.log('a custom colour reached the phone, and its way back to the automatic one the laptop');

  // The write is in the owner's Activity, with no part of the value.
  const audit = run(['hub', 'audit', 'export', '--hub-dir', hubDir]);
  assert.match(audit, /settings\.set/, audit);
  assert.doesNotMatch(audit, /violet|sky|ffff00/, 'the audit trail holds nothing of the value');

  assert.deepEqual(elsewhere, [], 'the windows asked no other origin');
  assert.deepEqual(errors, []);
  console.log('ok: a frame colour chosen in one browser, a later choice, a removal mark and a custom colour reached the other through the hub, same origin only');
} finally {
  await stack?.close();
}

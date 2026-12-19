// t-11050 (ADR-0024 Amendment C, S1) in a real browser: every old address of a place opens that place (and the address goes back to
// the window); the new addresses too; and on a phone Settings' Flows row (#/device/flows) opens the board screen, not a blank page.
// See browser-harness.mjs for prerequisites. E2E_SHOTS=<dir> is not used.
import { startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };

let stack;
try {
  stack = await startStack({ meshRelay: true });
  const { page, origin, errors, proj, run } = stack;
  page.setDefaultTimeout(15000);
  run(['agent', 'start', 'shell', '--cwd', proj]);
  await page.goto(`${origin}/#/`);
  await goPlace(page, 'Home');
  const here = () => page.locator('nav.shell-bar [aria-current="page"]').first().innerText().then((s) => s.split('\n')[0].trim(), () => '');
  const hashNow = () => page.evaluate(() => window.location.hash);
  // Old and new addresses, each from the window: the place it names is the one marked, and the address is back at the window.
  const table = [['#/board', 'Projects'], ['#/projects', 'Projects'], ['#/changes', 'Changes'], ['#/messages', 'Team chat'], ['#/chat', 'Team chat'],
    ['#/usage', 'Usage'], ['#/office', 'Map'], ['#/needs', 'Needs you'], ['#/home', 'Home'], ['#/agents', 'Agents']];
  for (const [address, place] of table) {
    await page.evaluate(() => { window.location.hash = '#/'; });
    await goPlace(page, 'Home');
    await page.evaluate((a) => { window.location.hash = a; }, address);
    await page.waitForFunction((p) => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith(p), place).catch(() => {});
    const at = await here();
    check(at.startsWith(place), `${address} opens ${place} (the icon bar marks "${at}")`);
    check((await hashNow()) === '#/', `${address} goes back to the window's address (${await hashNow()})`);
  }
  // The phone: Settings' Flows row used to land on a blank #/device/flows.
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto(`${origin}/#/device/flows`);
  await page.waitForTimeout(800);
  const body = (await page.locator('body').innerText()).trim();
  check((await hashNow()) === '#/board', `#/device/flows on a phone goes to the board screen (${await hashNow()})`);
  check(body.length > 20, 'and the page is not blank');
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join(' | ')}` : ''}`);
} catch (e) {
  console.log(`FAIL ${e.stack ?? e}`);
  failed = true;
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);

// t-11050 (ADR-0024 Amendment C, S1) in a real browser: every old address of a place opens that place and takes its new form; the new
// addresses open theirs; moving between places writes each one's address and Back returns (S2); on a phone Settings' Flows row
// (#/device/flows) opens the project's Flow and a phone widened into the window opens its place.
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
  // Old and new addresses, each from Home: the place it names is the one marked, and the address is the place's new one.
  const table = [['#/board', 'Projects', '#/projects'], ['#/projects', 'Projects', '#/projects'], ['#/changes', 'Projects', '#/projects'],
    ['#/messages', 'Team chat', '#/chat'], ['#/chat', 'Team chat', '#/chat'], ['#/usage', 'Usage', '#/usage'], ['#/office', 'Map', '#/office'],
    ['#/needs', 'Needs you', '#/home/needs'], ['#/home', 'Home', '#/home'], ['#/agents', 'Agents', '#/agents']];
  for (const [address, place, written] of table) {
    await goPlace(page, 'Home');
    await page.evaluate((a) => { window.location.hash = a; }, address);
    await page.waitForFunction((p) => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith(p), place).catch(() => {});
    const at = await here();
    check(at.startsWith(place), `${address} opens ${place} (the icon bar marks "${at}")`);
    // Projects opens on a project of its own choosing, so its address gains the project (replaced, not a step for Back).
    const reads = (h) => h === written || (written === '#/projects' && h.startsWith('#/projects/'));
    await page.waitForFunction(([w, p]) => window.location.hash === w || (p && window.location.hash.startsWith(`${w}/`)), [written, written === '#/projects'], { timeout: 3000 }).catch(() => {});
    check(reads(await hashNow()), `${address} then reads ${written} (${await hashNow()})`);
    if (address === '#/changes') check(await page.locator('main [data-project-view="changes"][aria-current="page"]').count() === 1, '#/changes opens All projects on its Changes tab');
  }
  // S2: a move through the icon bar writes the place's address, and Back and Forward walk them, the place following.
  await goPlace(page, 'Home');
  check((await hashNow()) === '#/home', `Home writes #/home (${await hashNow()})`);
  await goPlace(page, 'Team chat');
  check((await hashNow()) === '#/chat', `Team chat writes #/chat (${await hashNow()})`);
  await goPlace(page, 'Projects');
  check((await hashNow()).startsWith('#/projects'), `Projects writes #/projects (${await hashNow()})`);
  await page.goBack();
  await page.waitForFunction(() => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith('Team chat')).catch(() => {});
  check((await here()).startsWith('Team chat') && (await hashNow()) === '#/chat', `Back returns to Team chat (${await here()}, ${await hashNow()})`);
  await page.goBack();
  await page.waitForFunction(() => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith('Home')).catch(() => {});
  check((await here()).startsWith('Home') && (await hashNow()) === '#/home', `Back again returns Home (${await here()}, ${await hashNow()})`);
  await page.goForward();
  await page.waitForFunction(() => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith('Team chat')).catch(() => {});
  check((await here()).startsWith('Team chat'), `Forward goes to Team chat again (${await here()})`);
  // A reload keeps the place its address names.
  await page.evaluate(() => { window.location.hash = '#/projects'; });
  await page.waitForFunction(() => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith('Projects')).catch(() => {});
  await page.reload();
  await page.waitForFunction(() => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith('Projects')).catch(() => {});
  check((await here()).startsWith('Projects') && (await hashNow()).startsWith('#/projects'), `a reload stays in Projects (${await here()}, ${await hashNow()})`);
  // The phone: Settings' Flows row used to land on a blank #/device/flows.
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto(`${origin}/#/device/flows`);
  await page.waitForTimeout(800);
  const body = (await page.locator('body').innerText()).trim();
  check((await hashNow()) === '#/board/flow', `#/device/flows on a phone goes to the board screen (${await hashNow()})`);
  check(body.length > 20, 'and the page is not blank');
  // A phone writes no place address of its own; widened into the window, the phone's Team chat address opens Team chat and takes its new form.
  await page.goto(`${origin}/#/messages`);
  await page.waitForTimeout(800);
  check((await hashNow()) === '#/messages', `the phone keeps its own address (${await hashNow()})`);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.waitForFunction(() => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith('Team chat')).catch(() => {});
  await page.waitForFunction(() => window.location.hash.startsWith('#/chat'), null, { timeout: 3000 }).catch(() => {});
  check((await here()).startsWith('Team chat') && (await hashNow()).startsWith('#/chat'), `widened, it opens Team chat at #/chat (${await here()}, ${await hashNow()})`);
  // The retired preference cannot take a person out of the shell on reload.
  await page.evaluate(() => localStorage.setItem('agora.shell', 'off'));
  await page.goto(`${origin}/#/device/terminal/terminal-history`);
  await page.reload();
  await page.locator('main[data-place="settings"] [data-settings-section="terminal"]').waitFor();
  await page.waitForURL('**/#/settings/terminal/terminal-history');
  check((await here()).startsWith('Settings'), 'the old preference keeps the bookmarked setting in the shell');
  await page.evaluate(() => localStorage.removeItem('agora.shell'));
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join(' | ')}` : ''}`);
} catch (e) {
  console.log(`FAIL ${e.stack ?? e}`);
  failed = true;
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);

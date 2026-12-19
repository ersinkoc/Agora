// t-11050 (ADR-0024 Amendment C, S1) in a real browser: every old address of a place opens that place and takes its new form; the new
// addresses open theirs; moving between places writes each one's address and Back returns (S2); on a phone Settings' Flows row
// (#/device/flows) opens the project's Flow and a phone widened into the window opens its place.
// See browser-harness.mjs for prerequisites. E2E_SHOTS=<dir> is not used.
import { startStack } from './browser-harness.mjs';
import { goPlace, openProjectTab } from './e2e-frame.mjs';
import { meshRelay } from './mesh-relay.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };

let stack;
let relay;
try {
  stack = await startStack({ meshRelay: true });
  const { page, origin, errors, proj, run, bin, home } = stack;
  page.setDefaultTimeout(15000);
  const agent = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  if (!agent) throw new Error('The scratch agent did not start');
  relay = await meshRelay(bin, home, agent, 'place-addresses');
  const task = await relay.tool('task_create', { title: 'Address test project task' });
  if (!task?.task_id) throw new Error('The scratch project task was not created');
  await page.goto(`${origin}/#/`);
  await goPlace(page, 'Home');
  const here = () => page.locator('nav.shell-bar [aria-current="page"]').first().innerText().then((s) => s.split('\n')[0].trim(), () => '');
  const hashNow = () => page.evaluate(() => window.location.hash);
  // Old and new addresses, each from Home: the place it names is the one marked, and the address is the place's new one.
  const table = [['#/board', 'Projects', '#/projects'], ['#/projects', 'Projects', '#/projects'], ['#/changes', 'Projects', '#/projects/*/changes'],
    ['#/messages', 'Team chat', '#/chat'], ['#/chat', 'Team chat', '#/chat'], ['#/usage', 'Usage', '#/usage'], ['#/office', 'Map', '#/office'],
    ['#/needs', 'Home', '#/home'], ['#/approvals/gone', 'Home', '#/home'], ['#/home', 'Home', '#/home'], ['#/agents', 'Agents', '#/agents'], ['#/machines', 'Machines', '#/machines']];
  for (const [address, place, written] of table) {
    await goPlace(page, 'Home');
    await page.evaluate((a) => { window.location.hash = a; }, address);
    await page.waitForFunction((p) => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith(p), place).catch(() => {});
    const at = await here();
    check(at.startsWith(place), `${address} opens ${place} (the icon bar marks "${at}")`);
    // Projects opens on a project of its own choosing and Home on what waits first, else its Overview (t-11053), so their address gains
    // that item (replaced, not a step for Back).
    const chooses = written === '#/projects' || written === '#/home';
    const reads = (h) => h === written || (chooses && h.startsWith(`${written}/`));
    await page.waitForFunction(([w, p]) => window.location.hash === w || (p && window.location.hash.startsWith(`${w}/`)), [written, chooses], { timeout: 3000 }).catch(() => {});
    check(reads(await hashNow()), `${address} then reads ${written} (${await hashNow()})`);
    if (address === '#/changes') check(await page.locator('main [data-project-view="changes"][aria-current="page"]').count() === 1, '#/changes opens All projects on its Changes tab');
  }
  // t-11532: a click on a place and an address set in the same moment are two changes, and the window goes where the last one says, even
  // back to the address it had (both hashchange events then read the location after the second change).
  await page.evaluate(() => { window.location.hash = '#/chat'; });
  await page.waitForFunction(() => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith('Team chat')).catch(() => {});
  const clicked = await page.evaluate(() => {
    const home = [...document.querySelectorAll('nav.shell-bar button')].find((b) => /^Home\b/.test(b.getAttribute('aria-label') ?? b.textContent?.trim() ?? ''));
    home?.click();
    window.location.hash = '#/chat';
    return home !== undefined;
  });
  check(clicked, 'the icon bar has Home to click');
  await page.waitForFunction(() => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith('Team chat'), undefined, { timeout: 3000 }).catch(() => {});
  check((await here()).startsWith('Team chat') && (await hashNow()) === '#/chat', `a click on Home and #/chat in one moment end on Team chat (${await here()}, ${await hashNow()})`);
  // S2: a move through the icon bar writes the place's address, and Back and Forward walk them, the place following.
  await goPlace(page, 'Home');
  check((await hashNow()) === '#/home', `Home writes #/home, its Overview with nothing waiting (${await hashNow()})`);
  await goPlace(page, 'Team chat');
  check((await hashNow()) === '#/chat', `Team chat writes #/chat (${await hashNow()})`);
  await page.locator('nav.shell-bar').getByRole('button', { name: /^Projects\b/ }).click();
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
  // A project's tabs are history entries. A copied Tasks URL opens Tasks again, including after reload.
  await goPlace(page, 'Home');
  await page.locator('nav.shell-bar').getByRole('button', { name: /^Projects\b/ }).click();
  const projectRow = page.locator('[data-board-projects] [data-shell-project]').first();
  const projectId = await projectRow.getAttribute('data-shell-project');
  if (!projectId) throw new Error('The address test project is missing');
  const projectAddress = `#/projects/${encodeURIComponent(projectId)}`;
  await page.waitForURL(`**/${projectAddress}`);
  const goToProjectTab = async (tab, address) => {
    await openProjectTab(page, tab);
    await page.waitForURL(`**/${address}`);
  };
  const tabIs = (tab) => page.locator(`main [data-project-view="${tab}"][aria-current="page"]`).count();
  await goToProjectTab('columns', `${projectAddress}/tasks`);
  check(await tabIs('columns') === 1, 'Tasks writes the project’s /tasks address');
  await goToProjectTab('changes', `${projectAddress}/changes`);
  check(await tabIs('changes') === 1, 'Changes writes the project’s /changes address');
  await page.goBack();
  await page.waitForURL(`**/${projectAddress}/tasks`);
  await page.locator('main [data-project-view="columns"][aria-current="page"]').waitFor();
  await page.goBack();
  await page.waitForURL(`**/${projectAddress}`);
  await page.locator('main [data-project-view="overview"][aria-current="page"]').waitFor();
  await page.goBack();
  await page.waitForURL('**/#/home');
  check(await hashNow() === '#/home', 'Back walks the project tabs, then goes to Home without an extra entry');
  await page.goForward();
  await page.waitForURL(`**/${projectAddress}`);
  await page.goForward();
  await page.waitForURL(`**/${projectAddress}/tasks`);
  await page.locator('main [data-project-view="columns"][aria-current="page"]').waitFor();
  await page.reload();
  await page.locator('main [data-project-view="columns"][aria-current="page"]').waitFor();
  check(await tabIs('columns') === 1, 'Forward and reload keep the project’s Tasks tab');
  await page.goto(`${origin}/${projectAddress}/unknown-tab`);
  await page.waitForURL(`**/${projectAddress}`);
  await page.locator('main [data-project-view="overview"][aria-current="page"]').waitFor();
  check(await tabIs('overview') === 1, 'An unknown project tab falls back to Overview');
  await goToProjectTab('changes', `${projectAddress}/changes`);
  await goPlace(page, 'Home');
  await page.locator('nav.shell-bar').getByRole('button', { name: /^Projects\b/ }).click();
  await page.waitForURL(`**/${projectAddress}/changes`);
  check(await tabIs('changes') === 1, 'The Projects icon restores the last project tab');
  await goPlace(page, 'Settings');
  const settingsAddress = await hashNow();
  await page.locator('[data-settings-flows-link]').click();
  await page.waitForURL(`**/${projectAddress}/flow`);
  await page.reload();
  await page.locator('main [data-project-view="flow"][aria-current="page"]').waitFor();
  check(await tabIs('flow') === 1, 'A cold reload of the project’s Flow link opens Flow as its data arrives');
  await page.goBack();
  await page.waitForURL(`**/${settingsAddress}`);
  await page.waitForFunction(() => document.querySelector('nav.shell-bar [aria-current="page"]')?.textContent?.trim().startsWith('Settings'));
  check((await here()).startsWith('Settings') && (await hashNow()) === settingsAddress, 'Back from the Settings Flows button returns to Settings');
  // S3: Machines writes its machine and the tab chosen (`#/machines/<id>/updates`), the id as one part; a reload opens that tab again.
  await goPlace(page, 'Machines');
  check((await hashNow()) === '#/machines', `Machines writes #/machines (${await hashNow()})`);
  const machineRow = page.locator('.shell-list .kit-row').nth(1);
  await machineRow.click();
  await page.waitForFunction(() => /^#\/machines\/[^/]+$/.test(window.location.hash), null, { timeout: 3000 }).catch(() => {});
  const machineAddress = await hashNow();
  check(/^#\/machines\/[^/]+$/.test(machineAddress), `a machine writes #/machines/<id> (${machineAddress})`);
  const machineId = decodeURIComponent(machineAddress.split('/')[2] ?? '');
  await page.locator('main nav.kit-tabs button', { hasText: 'Updates' }).click();
  await page.waitForFunction((a) => window.location.hash === `${a}/updates`, machineAddress, { timeout: 3000 }).catch(() => {});
  check((await hashNow()) === `${machineAddress}/updates`, `its Updates tab writes ${machineAddress}/updates (${await hashNow()})`);
  await page.reload();
  await page.locator('main nav.kit-tabs [aria-current="page"]').first().waitFor({ timeout: 8000 }).catch(() => {});
  const tabNow = (await page.locator('main nav.kit-tabs [aria-current="page"]').first().innerText().catch(() => '')).trim();
  check((await here()).startsWith('Machines') && tabNow.startsWith('Updates'), `a reload opens the machine on Updates again (${await here()}, "${tabNow}")`);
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
  // The shell's address of a machine's tab, opened on a phone: the Machines page, on that machine.
  await page.goto(`${origin}/${machineAddress}/updates`);
  await page.locator(`[id="machine-${machineId}"]`).waitFor({ timeout: 8000 }).catch(() => {});
  check(await page.locator(`[id="machine-${machineId}"]`).count() === 1, `${machineAddress}/updates on a phone shows that machine on the Machines page`);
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
  relay?.close();
  await stack?.close();
}
process.exit(failed ? 1 : 0);

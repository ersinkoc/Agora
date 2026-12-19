// t-10920 (0.3.87's manual, t-10730) in a real browser: Settings → About and updates has a Manual row, and the command palette's "Open
// the manual" opens the same page: the release page of the hub's version (`<releases>/tag/v<version>`), or the newest release's when
// the hub's version names no release (a development build). The releases address is read from apps/web/src/net/manualLink.ts, so the
// one line to change there stays the only one. Requests to it are answered here (nothing leaves the machine); only the new tab's address
// is checked. Only agora-fake-agent is used; see browser-harness.mjs for prerequisites.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { root, startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const releases = readFileSync(join(root, 'apps/web/src/net/manualLink.ts'), 'utf8').match(/RELEASES_ADDRESS = '([^']+)'/)?.[1];
const RELEASE_VERSION = /^\d+\.\d+\.\d+(-preview\.\d+)?$/;

let stack;
try {
  if (!releases) throw new Error('RELEASES_ADDRESS not found in manualLink.ts');
  stack = await startStack();
  const { page, origin, errors } = stack;
  page.setDefaultTimeout(15000);
  const context = page.context();
  await context.route(`${releases}/**`, route => route.fulfill({ status: 200, contentType: 'text/html', body: '<title>manual</title>' }));
  // The address of the tab that `act` opens.
  const opened = async act => {
    const [tab] = await Promise.all([context.waitForEvent('page', { timeout: 15000 }), act()]);
    const url = tab.url() === 'about:blank' ? await tab.waitForURL(u => u.href !== 'about:blank').then(() => tab.url()) : tab.url();
    await tab.close();
    return url;
  };

  await page.goto(`${origin}/#/settings/about`);
  const hubBuild = (await page.locator('[data-about="hub"] bdi').first().innerText()).trim();
  check(hubBuild !== '', `About and updates names the hub's version (${hubBuild})`);
  const expected = RELEASE_VERSION.test(hubBuild) ? `${releases}/tag/v${hubBuild}` : `${releases}/latest`;
  const row = page.locator('[data-about="manual"]');
  check((await row.innerText()).includes('Manual'), 'it has a Manual row');
  const link = row.locator('[data-about-manual-link]');
  check((await link.innerText()).trim() === 'Open the manual for this version', 'with "Open the manual for this version"');
  check(await link.getAttribute('href') === expected, `which links to ${expected}`);
  const fromRow = await opened(() => link.click());
  check(fromRow === expected, `and opens it in a new tab (${fromRow})`);

  await page.goto(`${origin}/#/`);
  // The tab the row opened took the focus; WebKit gives it back late, and a key pressed before then is lost. Press again until the
  // palette is there (the window leaves it open once it is).
  await page.bringToFront();
  const palette = page.getByRole('combobox');
  for (let i = 0; i < 6 && !(await palette.count()); i++) {
    await page.keyboard.press('Control+k');
    await palette.waitFor({ timeout: 1500 }).catch(() => {});
  }
  await page.keyboard.type('Open the manual');
  const item = page.getByRole('option', { name: 'Open the manual' });
  await item.waitFor();
  const fromPalette = await opened(() => page.keyboard.press('Enter'));
  check(fromPalette === expected, `the palette's "Open the manual" opens the same page (${fromPalette})`);
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message.split('\n')[0]);
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);

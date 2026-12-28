// Settings links inside the shell and on a phone (ADR-0024 Amendment C, S6). See browser-harness.mjs.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { goPlace } from './e2e-frame.mjs';
import { checkA11y, startStack } from './browser-harness.mjs';

const stack = await startStack({ meshRelay: true });
try {
  const { page, origin, errors, proj, run } = stack;
  // The fake shell gives search a project with an actual Flow page to open.
  run(['agent', 'start', 'shell', '--cwd', proj]);
  const shots = process.env.AGORA_SCREENSHOTS;
  page.setDefaultTimeout(12_000);
  const visit = async (path, section, scope) => {
    await page.goto(`${origin}/#/${path}`);
    const main = page.locator(`[data-settings-section="${section}"]`);
    await main.waitFor();
    assert.equal(await main.locator('[data-applies-to] b').innerText(), scope);
    if (page.viewportSize().width >= 700) assert.equal(await page.locator('nav.shell-bar').count(), 1);
    console.log('ok', path, section, scope);
    return main;
  };
  const capture = async (name, width) => {
    if (width !== 1024) await checkA11y(page, { include: '[data-settings-section]', label: name, themes: ['dark', 'light'] });
    if (!shots) return;
    await page.mouse.move(0, 0);
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(300);
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth), false);
      await page.screenshot({ path: join(shots, `settings-${name}-${width}-${theme}.png`), animations: 'disabled' });
    }
  };
  for (const width of [1440, 1024, 390]) {
    await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
    await visit('device/terminal/terminal-history', 'terminal', 'this window on this device');
    await page.locator('[data-setting-revealed]').waitFor();
    await capture('terminal', width);
    await visit('device/passkeys', 'sign-in', 'your account');
    await visit('theme', 'appearance', 'this window on this device');
    await capture('appearance', width);
    const themes = await visit('catalog', 'appearance', 'this window on this device');
    await themes.getByRole('searchbox', { name: 'Search themes' }).waitFor();
    const plugins = await visit('catalog/plugins', 'plugins', 'your Agora');
    await plugins.getByRole('searchbox', { name: 'Search plugins' }).waitFor();
    await capture('plugins', width);
    if (width === 1440) {
      await page.waitForURL('**/#/settings/plugins/catalog');
      await page.goBack();
      await page.waitForURL('**/#/settings/appearance/catalog');
      await themes.getByRole('searchbox', { name: 'Search themes' }).waitFor();
      await page.goForward();
      await page.waitForURL('**/#/settings/plugins/catalog');
      await page.reload();
      await plugins.getByRole('searchbox', { name: 'Search plugins' }).waitFor();
    }
    const audit = await visit('audit', 'audit', 'your Agora');
    await audit.locator('#settings-audit').waitFor();
    await capture('activity', width);
    for (const [query, label, place, path] of [
      ['account', 'Accounts', 'usage', 'usage'],
      ['update', 'Machine updates', 'machines', 'machines'],
      ['flow', 'Flows', 'board', 'board/flow'],
    ]) {
      // A search can leave the shell. Inside it, use the bar to reopen Settings (including
      // its search pane) instead of racing a second hash change against the previous click.
      if (width !== 390 && await page.locator('nav.shell-bar').count()) await goPlace(page, 'Settings');
      else await page.goto(`${origin}/#/settings`);
      await page.locator('input[data-settings-find]').fill(query);
      await page.locator('.settings-find-results').getByRole('button', { name: label, exact: true }).click();
      if (width === 390 || place === 'machines') await page.waitForURL(`**/#/${path}`);
      else await page.locator(`main[data-place="${place}"]`).waitFor();
      // All machines in the shell draws its machines view as lines only, each there when it applies (a release to offer, the steps
      // of a join, no release kept once the hub has answered), so it can have no height yet: drawn is enough (CI 50613528688).
      if (place === 'machines') await page.locator(width === 390 ? 'main .machines' : 'main .machines--list').waitFor({ state: 'attached' });
      if (place === 'board') await page.locator('[data-flow-page]').first().waitFor();
      console.log('ok search', width, query, place);
    }
  }
  assert.deepEqual(errors, []);
  console.log('PASS: Settings scopes, bookmarks, embedded catalogs, activity and search.');
} finally {
  await stack.close();
}

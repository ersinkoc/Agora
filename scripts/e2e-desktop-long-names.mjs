// t-9756, t-9774. Use the local browser harness binaries and production web build.
import './own-git.mjs';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

assert(!process.env.AGORA_REMOTE_ORIGIN, 'Use a disposable local stack');
const folder = 'AnadoluInternationalPaymentsAndTransactionsWithoutAnySpacesForAnExample';
const root = mkdtempSync(join(tmpdir(), 'window-fit-'));
const project = join(root, folder);
const shots = process.env.AGORA_SCREENSHOTS;
let stack;
try {
  if (shots) mkdirSync(shots, { recursive: true });
  mkdirSync(project);
  execFileSync('git', ['init', '-q', '-b', 'main', project]);
  execFileSync('git', ['-C', project, '-c', 'user.name=Tester', '-c', 'user.email=t@x', 'commit', '-q', '--allow-empty', '-m', 'init']);
  stack = await startStack({ hostname: 'long-development-machine-for-payment-processing', projects: [project], groupBy: 'project' });
  const { page, run } = stack;
  page.setDefaultTimeout(10000);
  run(['agent', 'start', 'shell', '--cwd', project]);
  await page.evaluate(() => localStorage.setItem('ui.language', 'en'));
  await page.reload();
  const failures = [];
  const nav = page.locator('.shell-bar');
  for (const width of [800, 1024, 1280]) {
    await page.setViewportSize({ width, height: 720 });
    const shot = async name => {
      if (shots) await page.screenshot({ path: join(shots, name + '-' + width + '.png'), animations: 'disabled' });
    };
    await nav.getByRole('button', { name: /^Projects/ }).press('Enter');
    const heading = page.locator('main[data-place="board"] h2').filter({ hasText: folder });
    await heading.waitFor();
    // The shipped UI font (ADR-0024 Amendment B) loads with `swap`: measure only once it is in, not the system font's widths.
    await page.evaluate(() => document.fonts.ready);
    await shot('board');
    if (!await heading.evaluate(el => {
      const area = el.closest('.shell-scroll');
      const count = area.querySelector('.shell-main-head .shell-meta');
      return area.scrollWidth <= area.clientWidth + 1 && count.getBoundingClientRect().right <= area.getBoundingClientRect().right;
    })) failures.push('board ' + width);
    await nav.getByRole('button', { name: /^Agents/ }).press('Enter');
    for (const [label, opener] of [
      ['start', page.locator('.shell-side .kit-btn--primary').first()],
      ['project', page.getByRole('menuitem', { name: 'Add a project' })],
    ]) {
      if (label === 'project') await page.locator('.shell-side button:has([data-project-picked])').press('Enter');
      await opener.waitFor();
      await opener.press('Enter');
      const dialog = page.locator(label === 'start' ? '.start-window' : '[data-project-add]');
      const row = dialog.locator('li').filter({ hasText: folder }).first();
      await row.waitFor();
      await shot(label);
      const forget = row.locator('button').last();
      assert.equal(await row.locator('button').count(), 2);
      if (!await forget.evaluate(el => {
        const list = el.closest('ul');
        return list.scrollWidth <= list.clientWidth + 1 &&
          el.getBoundingClientRect().right <= el.closest('[role="dialog"]').getBoundingClientRect().right;
      })) failures.push(label + ' ' + width);
      await page.keyboard.press('Escape');
      await dialog.waitFor({ state: 'detached' });
    }
  }
  // Keep the distinguishing words of commands visible, even beside shortcut badges.
  for (const language of ['en', 'tr']) {
    await page.evaluate(lang => localStorage.setItem('ui.language', lang), language);
    await page.reload();
    await page.waitForFunction(lang => document.documentElement.lang === lang, language);
    for (const width of [800, 1024, 1280]) {
      await page.setViewportSize({ width, height: 720 });
      const readable = async (label, items) => {
        await items.first().waitFor();
        const cut = await items.evaluateAll(els => els.filter(el => el.scrollWidth > el.clientWidth + 1)
          .map(el => el.textContent));
        if (cut.length) failures.push({ label, language, width, cut });
        if (shots) await page.screenshot({ path: join(shots, [label, language, width].join('-') + '.png'), animations: 'disabled' });
      };
      await nav.getByRole('button', { name: /^(Agents|Ajanlar)/ }).press('Enter');
      await page.locator('.shell-top__search button').first().press('Enter');
      await page.locator('.palette__input').fill('Anadolu');
      await readable('search', page.locator('.palette__label').filter({ hasText: folder }));
      await page.keyboard.press('Escape');
      await page.locator('.palette__list').waitFor({ state: 'detached' });
      await nav.getByRole('button', { name: /^(Settings|Ayarlar)/ }).press('Enter');
      await page.locator('.shell-settings__group button').filter({ hasText: /^(Keyboard|Klavye)$/ }).press('Enter');
      await page.locator('[data-command="project.start-here"]').waitFor();
      await readable('keyboard', page.locator('.keys-row .set-item__name'));
    }
  }
  assert.deepEqual(failures, []);
  assert.deepEqual(stack.errors, []);
  console.log('ok long names at 800, 1024 and 1280');
} finally {
  await stack?.close();
  rmSync(root, { recursive: true, force: true });
}

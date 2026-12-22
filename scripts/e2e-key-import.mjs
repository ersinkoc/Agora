// t-9913. Exercise rejected keybindings only, on a disposable local browser stack.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

assert(!process.env.AGORA_REMOTE_ORIGIN, 'Use a disposable local stack');
const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const stack = await startStack({ hostname: 'laptop' });
try {
  const { page } = stack;
  page.setDefaultTimeout(7000);
  const failures = [];
  for (const width of [800, 1024, 1280, 360, 390]) {
    await page.setViewportSize({ width, height: 740 });
    for (const lang of ['en', 'tr']) {
      await page.evaluate(lang => localStorage.setItem('ui.language', lang), lang);
      await page.reload();
      await page.waitForFunction(lang => document.documentElement.lang === lang, lang);
      const keyboard = lang === 'en' ? 'Keyboard' : 'Klavye';
      if (width < 700) {
        await page.evaluate(() => { location.hash = '#/device'; });
        await page.getByText(keyboard, { exact: true }).last().click();
      } else {
        await page.locator('.shell-bar').getByRole('button', { name: /^(Agents|Ajanlar)/ }).press('Enter');
        await page.locator('.shell-bar').getByRole('button', { name: /^(Settings|Ayarlar)/ }).press('Enter');
        await page.locator('.shell-settings__group button').filter({ hasText: keyboard }).press('Enter');
      }
      const opener = page.getByRole('button', { name: lang === 'en' ? 'Import…' : 'İçe aktar…', exact: true });
      const dialog = page.locator('.keys-import');
      for (const colorScheme of ['light', 'dark']) {
        await page.emulateMedia({ colorScheme });
        await page.waitForFunction(theme => document.documentElement.dataset.theme === theme, colorScheme);
        await opener.click();
        const field = dialog.locator('textarea');
        const submit = dialog.locator('.kit-dialog__actions .kit-btn--primary');
        const alert = dialog.getByRole('alert');
        for (const [kind, text] of [
          ['syntax', '{'],
          ['field', JSON.stringify({ version: 1, bindings: [], ['W'.repeat(64)]: true })],
        ]) {
          await field.fill(text);
          await submit.click();
          await alert.waitFor();
          assert.equal(await field.getAttribute('aria-invalid'), 'true');
          const overflow = await dialog.evaluate(el => el.scrollWidth - el.clientWidth);
          if (overflow > 1) failures.push({ width, lang, colorScheme, kind, overflow });
          if (shots) await page.screenshot({ path: join(shots, [width, lang, colorScheme, kind].join('-') + '.png'), animations: 'disabled' });
        }
        await page.keyboard.press('Escape');
        await dialog.waitFor({ state: 'detached' });
        // On a phone the closed dialog's history entry goes a moment later, and a reload in that moment is dropped by the browser.
        await page.waitForFunction(() => !history.state?.agoraSheet);
      }
    }
  }
  assert.deepEqual(failures, []);
  assert.deepEqual(stack.errors, []);
  console.log('ok keyboard import errors');
} finally {
  await stack.close();
}

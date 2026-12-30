// t-9692. A disposable owner window (browser-harness.mjs prerequisites). No agent prompts.
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import assert from 'node:assert/strict';
import { startStack } from './browser-harness.mjs';

assert(!process.env.AGORA_REMOTE_ORIGIN, 'Use a disposable local stack');
const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const stack = await startStack({ hostname: 'laptop', viewport: { width: 360, height: 800 } });
try {
  const { page, run, proj } = stack;
  page.setDefaultTimeout(10000);
  run(['agent', 'start', 'fake-adapter', '--cwd', proj]);
  await page.evaluate(() => localStorage.setItem('ui.language', 'en'));
  await page.reload();
  // On a phone what is open stands on a history entry of its own, taken off a moment after it closed (net/backCloses.ts): let that
  // traversal finish between independent checks. The second-tap race itself is covered in backCloses.test.tsx.
  const go = async path => {
    await page.waitForFunction(() => !history.state?.agoraSheet);
    await page.evaluate(path => { location.hash = '#/' + path; }, path);
  };
  const failures = [];
  for (const [width, height] of [[360, 800], [390, 844]]) {
    await page.setViewportSize({ width, height });
    const check = async (label, selector, count) => {
      const controls = page.locator(selector);
      await controls.nth(count - 1).waitFor();
      const small = await controls.evaluateAll(items => items.flatMap(el => {
        const r = el.getBoundingClientRect();
        if (!r.width || (r.width >= 44 && r.height >= 44)) return [];
        return [[el.getAttribute('aria-label') || el.textContent, r.width, r.height]];
      }));
      if (small.length) failures.push({ width, label, small });
    };

    const readable = async (label, selector) => {
      const items = page.locator(selector);
      await items.first().waitFor();
      const cut = await items.evaluateAll(els => els.filter(el => el.clientWidth && el.scrollWidth > el.clientWidth + 1)
        .map(el => el.textContent.trim().slice(0, 60)));
      if (cut.length) failures.push({ width, label, cut });
    };

    await go('agents');
    await page.getByRole('button', { name: 'Search', exact: true }).click();
    await readable('search', '.palette__label');
    await page.keyboard.press('Escape');
    await page.locator('.palette__label').first().waitFor({ state: 'hidden' });
    await go('device');
    await page.getByText('Keyboard', { exact: true }).last().click();
    await readable('keyboard', '.keys-row .set-item__name');
    await go('agents');
    await page.getByRole('button', { name: /fake-adapter/ }).first().click();
    // t-11614 slice 2 (M6): no chat bar on a phone; its usage and History are the top bar's usage button and ⋯ menu.
    await check('chat', 'button[aria-label^="Plan limits"], button[aria-label^="Actions for"], [data-phone-find]:visible', 3);
    await go('agents');
    await page.getByRole('button', { name: 'Start an agent', exact: true }).click();
    await check('folders', '.start-tabs [role="tab"]:visible', 3);
    await page.getByRole('tab', { name: 'Browse' }).click();
    await check('path', '.folder-browser__trail button', 2);
    await page.getByRole('tab', { name: 'Known' }).click();
    await page.getByRole('button', { name: 'Use proj', exact: true }).click();
    const card = page.getByRole('radio', { name: 'New conversation' });
    await card.waitFor();
    if (await card.locator('span').evaluateAll(items => items.some(el => el.scrollWidth > el.clientWidth + 1))) {
      failures.push({ width, label: 'New conversation' });
    }
    if (shots) await page.screenshot({ path: join(shots, `start-choice-${width}.png`), animations: 'disabled' });
    await page.keyboard.press('Escape');
    await page.locator('.start-window').waitFor({ state: 'hidden' });

    await go('device');
    await page.getByText('Terminal', { exact: true }).first().click();
    await check('settings', '.page-frame .kit-seg__item', 3);
    await go('more');
    await go('device');
    await page.getByText('Agents', { exact: true }).last().click();
    await page.locator('.set-kinds-wrap').first().waitFor();
    // The local registry and updater links depend on the machine's installed agents.
    for (const selector of ['[data-self-update-link] a', '.set-kind__link']) {
      const link = page.locator(selector).first();
      if (!await link.count()) continue;
      await link.evaluate(el => {
        for (let parent = el.parentElement; parent; parent = parent.parentElement) {
          if (parent instanceof HTMLDetailsElement) parent.open = true;
        }
      });
      await check('agent links', selector + ':visible', 1);
    }
    // The theme editor is Settings → Appearance → editor (t-11054 moved it into the settings shell, which is not the `.phone` screen).
    await go('settings/appearance/editor');
    const editor = page.locator('section[aria-label="Theme"]');
    const choices = editor.locator('select');
    await choices.nth(1).waitFor();
    for (const select of (await choices.all()).slice(0, 2)) {
      if (!await select.evaluate(el => el.getBoundingClientRect().right <= innerWidth &&
        el.getBoundingClientRect().left >= 0)) failures.push({ width, label: 'theme selector' });
    }
    await check('theme', 'section[aria-label="Theme"] .kit-seg__item', 2);
    await readable('theme colours', 'section[aria-label="Theme"] label[for][title]');

    // The gallery includes a long status beside a version action without installing anything.
    await go('gallery/settings');
    await readable('install name', '.install-row > span:first-child > span:first-child');
    await readable('install details', '.install-row > span:first-child > span:nth-child(2)');
    await check('install actions', '.install-row button', 1);
  }
  assert.deepEqual(failures, []);
  assert.deepEqual(stack.errors, []);
  console.log('ok phone controls at 360 and 390');
} finally {
  await stack.close();
}

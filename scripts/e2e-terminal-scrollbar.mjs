// A fresh terminal has no native gutter. The terminal's own history still scrolls in both directions.
// Uses the same local build and PW_DIR as e2e-terminal-wheel.mjs. Needs sh and seq on the test machine.
import assert from 'node:assert/strict';
import { startStack } from './browser-harness.mjs';

// Headless Chromium normally hides classic scrollbars, which would mask the extra strip on desktop.
process.env.AGORA_SCROLLBARS = '1';
const stack = await startStack({ viewport: { width: 1280, height: 800 } });
try {
  const { page, start } = stack;
  await start('Shell');
  const host = page.locator('.terminal-host:visible').first();
  await host.locator('.xterm-rows').getByText(/\$\s*$/).first().waitFor();
  const rail = await host.locator('.xterm-viewport').evaluate((el) => ({
    overflow: getComputedStyle(el).overflowY, gutter: el.offsetWidth - el.clientWidth,
  }));
  assert.deepEqual(rail, { overflow: 'hidden', gutter: 0 }, 'unexpected browser scrollbar on an empty terminal');

  await host.locator('.xterm-helper-textarea').focus();
  await page.keyboard.type('seq 1 200\n', { delay: 4 });
  const rows = host.locator('.xterm-rows');
  await rows.getByText('200', { exact: true }).waitFor();
  const bottom = await rows.innerText();
  await host.locator('.xterm-screen').hover();
  await page.mouse.wheel(0, -360);
  await rows.getByText('200', { exact: true }).waitFor({ state: 'hidden' });
  await page.mouse.wheel(0, 480);
  await rows.getByText('200', { exact: true }).waitFor();
  assert.equal(await rows.innerText(), bottom, 'the terminal should return to live output');
  console.log('PASS: no native scrollbar and terminal history scrolls both ways.');
} finally {
  await stack.close();
}

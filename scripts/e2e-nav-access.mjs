// t-10062. Desktop and phone navigation in a disposable owner window (browser-harness.mjs).
import assert from 'node:assert/strict';
import { startStack } from './browser-harness.mjs';

assert(!process.env.AGORA_REMOTE_ORIGIN, 'Use a disposable local stack');
const stack = await startStack({ fresh: true });
try {
  const { page } = stack;
  const failures = [];
  for (const [width, height] of [[1280, 800], [800, 600], [390, 844], [360, 740], [195, 422], [180, 370]]) {
    await page.setViewportSize({ width, height });
    const phone = width < 700;
    const places = page.locator(phone ? '[data-phone-tab]' : '.shell-place');
    await places.first().waitFor();
    // The shipped UI font (ADR-0024 Amendment B) loads with `swap`: measure only once it is in, not the system font's widths.
    await page.evaluate(() => document.fonts.ready);
    for (const forcedColors of ['active', 'none']) {
      await page.emulateMedia({ forcedColors, contrast: 'more', reducedMotion: 'reduce' });
      // Wait for the media query and the phone's visualViewport resize handler.
      await page.waitForFunction(({ phone, height }) =>
        matchMedia('(prefers-contrast: more)').matches &&
        (!phone || document.querySelector('.phone')?.clientHeight === height), { phone, height });
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const result = await places.evaluateAll((items, phone) => {
        const current = items.filter(el => el.hasAttribute('aria-current'));
        const marked = items.filter(el => {
          const mark = getComputedStyle(el, '::after');
          return mark.content !== 'none' && parseFloat(mark.borderBottomWidth) > 0;
        });
        const fits = items.every(el => {
          const r = el.getBoundingClientRect();
          return r.left >= 0 && r.right <= innerWidth + 1 && (!phone || (r.width >= 44 && r.height >= 44 && r.bottom <= innerHeight + 1));
        });
        return { fits, marked: current.length === 1 && marked.length === 1 && current[0] === marked[0], count: items.length };
      }, phone);
      if (!result.fits || !result.marked || (phone && result.count !== 5)) failures.push({ width, forcedColors, ...result });
    }
  }
  assert.deepEqual(failures, []);
  assert.deepEqual(stack.errors, []);
  console.log('ok navigation fits and marks the current page in high contrast');
} finally {
  await stack.close();
}

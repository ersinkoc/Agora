// A new person's first window (follow-ups, t-4097's leftovers): every other browser script starts its shell on Agents (`chooseFrame`),
// so none sees the window a person gets with nothing stored but the sign-in. Here a real hub and node, and a window with no frame, place
// or grouping chosen: it must draw the window shell (the default, t-3703) on Home, with Home in front in the icon bar and its main area
// drawn, and no page error.
// The sign-in screen comes from the entry alone (t-6575): before the code is typed, the window is not drawn, its chunk is fetched only
// after the form's first paint (in idle time, so before the sign-in), and once; after the sign-in the window draws from it; after a
// reload with the session stored the sign-in screen is never drawn. Run at 1440 × 900 and in the phone frame (390 × 844).
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run gen && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-first-load.mjs
// E2E_ENGINE=webkit runs it in WebKit (browser-harness.mjs).
import { startStack } from './browser-harness.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };

/** The page's first contentful paint and the window chunk's fetches, from the page's own timing entries (they hold every fetch since
 *  the page loaded, so nothing fetched before a listener could be added is missed). */
const timing = (page) => page.evaluate(() => {
  const paint = performance.getEntriesByType('paint').find((e) => e.name === 'first-contentful-paint')?.startTime;
  const window = performance.getEntriesByType('resource').filter((e) => /\/assets\/windowMain-[\w-]+\.js$/.test(e.name)).map((e) => e.startTime);
  const gallery = performance.getEntriesByType('resource').filter((e) => /\/assets\/galleryScreens-[\w-]+\.js$/.test(e.name));
  return { paint, window, gallery: gallery.length };
});

for (const { label, viewport } of [{ label: 'desktop', viewport: { width: 1440, height: 900 } }, { label: 'phone', viewport: { width: 390, height: 844 } }]) {
  const atSignIn = async (page) => {
    await page.locator('.signin__form').waitFor({ timeout: 30000 });
    check(await page.locator('nav.shell-bar, .ide').count() === 0, `${label}: the sign-in screen is drawn, the window is not`);
    // The prefetch waits for idle time once the form is drawn (at most 2 s); the sign-in does not wait for it.
    let t = await timing(page);
    for (let i = 0; i < 50 && t.window.length === 0; i++) { await page.waitForTimeout(100); t = await timing(page); }
    // Within a frame of the paint: headless Chromium draws frames with no vsync (two frame callbacks can pass in a millisecond) and dates
    // the first paint when the frame is shown, so the order inside one frame cannot be seen from here; a fetch that held the paint back
    // would come long before it.
    check(t.paint !== undefined && t.window.length === 1 && t.window[0] >= t.paint - 16,
      `${label}: the window's chunk is fetched once, after the form's first paint (paint ${t.paint?.toFixed(0)} ms, fetched at ${t.window.map((x) => x.toFixed(0)).join(', ') || 'never'} ms)`);
    const card = await page.locator('.signin__card').boundingBox();
    check(!!card && card.x >= 0 && card.x + card.width <= viewport.width, `${label}: the sign-in card fits the width (${card ? `${card.x.toFixed(0)}..${(card.x + card.width).toFixed(0)}` : 'none'} of ${viewport.width})`);
  };
  const stack = await startStack({ fresh: true, viewport, atSignIn });
  try {
    const { page, errors } = stack;
    // A page with the session stored never draws the sign-in screen, not even for a frame: it loads the window at once.
    await page.addInitScript(() => {
      new MutationObserver(() => { if (document.querySelector('.signin')) window.__signInDrawn = true; }).observe(document, { childList: true, subtree: true });
    });
    if (label === 'phone') {
      await page.locator('.phone').waitFor({ timeout: 30000 });
      check(true, 'phone: after the sign-in the window draws the phone frame');
      await page.reload();
      await page.locator('.phone').waitFor({ timeout: 30000 });
    } else {
      await page.locator('nav.shell-bar, .ide').first().waitFor({ timeout: 30000 });
      const stored = await page.evaluate(() => ({ frame: localStorage.getItem('agora.shell'), place: localStorage.getItem('agora.shell.place') }));
      check(stored.frame === null, `no frame was chosen before the window opened (agora.shell ${stored.frame})`);
      check(await page.locator('nav.shell-bar').count() === 1 && await page.locator('.ide').count() === 0, 'the window draws the shell, its default');
      const current = await page.locator('nav.shell-bar [aria-current="page"]').first().getAttribute('aria-label');
      check(/^Home\b/.test(current ?? ''), `Home is the place in front (${current})`);
      const main = page.locator('main[data-place="home"]');
      check(await main.count() === 1, 'the main area draws Home');
      check(((await main.innerText()).trim().length) > 0, 'Home says something (not an empty main area)');
      await page.reload();
      await page.locator('nav.shell-bar').waitFor({ timeout: 30000 });
      const again = await page.locator('nav.shell-bar [aria-current="page"]').first().getAttribute('aria-label');
      check(/^Home\b/.test(again ?? ''), `after a reload it is still Home (${again})`);
    }
    check(!(await page.evaluate(() => window.__signInDrawn === true)), `${label}: after a reload with the session stored the sign-in screen is never drawn`);
    check((await timing(page)).window.length === 1, `${label}: after the reload the window's chunk is fetched once`);
    check((await timing(page)).gallery === 0, `${label}: Home loads no gallery samples`);
    await page.evaluate(() => { location.hash = '#/gallery'; });
    const gallery = page.locator('main.gallery [data-approval-sizes]').first();
    await gallery.waitFor({ timeout: 30000 });
    check((await timing(page)).gallery === 1, `${label}: navigating to the gallery loads its samples once`);
    await page.reload();
    await gallery.waitFor({ timeout: 30000 });
    check((await timing(page)).gallery === 1, `${label}: opening the gallery directly loads its samples once`);
    check(errors.length === 0, `${label}: no page errors${errors.length ? `: ${errors.join(' | ')}` : ''}`);
  } finally {
    await stack.close();
  }
}
console.log(failed ? `${failed} failed` : 'all ok');
process.exit(failed ? 1 : 0);

// A page whose window script the browser drops (WebKit was seen to cancel it by itself) starts again once, by itself, and never in a loop
// (apps/web/src/entryCheck.js). The drop is made here with the harness's routes; a file that is gone, a script that throws and one the
// browser kept from the last visit reload nothing, and neither does a hub that is away.
//
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-entry-lost.mjs      (E2E_ENGINE=webkit WEBKIT=<MiniBrowser> for WebKit)
import { startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const stack = await startStack({ hostname: 'Laptop' });
try {
  const browser = stack.page.context().browser();
  const visit = async (answer, files = /\/assets\/index-[^/]+\.js$/) => {
    const context = await browser.newContext({ ignoreHTTPSErrors: true });
    const page = await context.newPage();
    let documents = 0;
    await page.route(files, (route) => answer(route, documents));
    page.on('request', (r) => { if (r.isNavigationRequest()) documents += 1; });
    await page.goto(`${stack.origin}/#/demo`);
    const drawn = await page.locator('#root > :not(button)').first().waitFor({ state: 'attached', timeout: 8000 }).then(() => true, () => false);
    const button = await page.locator('#root > button').count();
    const seen = { documents, drawn, button, name: button ? await page.locator('#root > button').getAttribute('aria-label') : undefined };
    if (button) {
      await page.unroute(files);
      await page.locator('#root > button').click();
      seen.after = await page.locator('#root > :not(button)').first().waitFor({ state: 'attached', timeout: 15000 }).then(() => true, () => false);
    }
    await context.close();
    return seen;
  };
  const say = (s) => JSON.stringify(s);
  // Both engines ask for the script a second time by themselves: here every such request of the first page is dropped. The check's own
  // question to the hub, a fetch, is answered.
  const asks = (route) => route.request().resourceType() === 'fetch';
  const once = await visit((route, document) => document === 1 && !asks(route) ? route.abort('aborted') : route.continue());
  check(once.documents === 2 && once.drawn, `dropped once: one reload, and the window is drawn ${say(once)}`);
  const always = await visit((route) => asks(route) ? route.continue() : route.abort('aborted'));
  check(always.documents === 2 && !always.drawn && always.button === 1 && always.name === 'Reload' && always.after, `dropped again: no second reload, a button that works ${say(always)}`);
  const away = await visit((route) => route.abort('failed'));
  check(away.documents === 1 && !away.drawn && away.button === 1 && away.after, `the hub does not answer: no reload, a button that works ${say(away)}`);
  // A slow line: the window's script, and then the piece it draws with, each three seconds late.
  const late = (route) => new Promise((r) => setTimeout(r, 3000)).then(() => route.continue());
  const slow = await visit(late);
  check(slow.documents === 1 && slow.drawn, `a window script that comes late is waited for ${say(slow)}`);
  const piece = await visit(late, /\/assets\/windowMain-[^/]+\.js$/);
  check(piece.documents === 1 && piece.drawn, `a later piece that comes late reloads nothing ${say(piece)}`);
  const gone = await visit((route) => route.fulfill({ status: 404, body: '' }));
  check(gone.documents === 1 && gone.button === 0, `a file that is gone reloads nothing ${say(gone)}`);
  const throws = await visit((route) => route.fulfill({ contentType: 'text/javascript', body: 'throw new Error("broken")' }));
  check(throws.documents === 1 && throws.button === 0, `a script that throws reloads nothing ${say(throws)}`);
  // The second visit: the script comes from the browser's kept files. No route here, as a route switches those off; React's first drawing
  // is held back past the load event, so that only the page's list of loaded files speaks for the window.
  const context = await browser.newContext({ ignoreHTTPSErrors: true });
  await context.addInitScript(() => {
    const post = MessagePort.prototype.postMessage;
    MessagePort.prototype.postMessage = function (...a) { setTimeout(() => post.apply(this, a), Math.max(0, 3000 - performance.now())); };
    addEventListener('load', () => {
      const listed = (x) => performance.getEntriesByName(document.querySelector(x).src, 'resource').map((e) => e.transferSize);
      window.atLoad = { drawn: document.getElementById('root').childElementCount, entry: listed('script[src*="/index-"]'), check: listed('script[src*="/entryCheck-"]') };
    });
  });
  const page = await context.newPage();
  let documents = 0;
  page.on('request', (r) => { if (r.isNavigationRequest()) documents += 1; });
  for (const [what, go] of [['first visit', () => page.goto(`${stack.origin}/#/demo`)], ['second visit', () => page.reload()], ['third visit', () => page.reload()]]) {
    documents = 0;
    await go();
    const buttons = await page.locator('#root > button').count();
    const drawn = await page.locator('#root > :not(button)').first().waitFor({ state: 'attached', timeout: 15000 }).then(() => true, () => false);
    const seen = { documents, drawn, buttons, ...await page.evaluate(() => window.atLoad) };
    const kept = what === 'first visit' || (seen.entry[0] === 0 && seen.check[0] === 0);
    check(documents === 1 && drawn && !buttons && seen.drawn === 0 && seen.entry.length > 0 && seen.check.length > 0 && kept, `${what}: both files in the page's list, no reload, no button ${say(seen)}`);
  }
  await context.close();
} finally {
  await stack.close();
}
process.exit(failed ? 1 : 0);

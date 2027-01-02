// t-15604: the phone's screens are a part of their own (apps/web/src/phone/DeferredPhone.tsx). Against the production web build and a
// disposable hub, node and fake agent:
// 1. a wide window fetches them once it is idle, so made narrow while the hub is away it draws the phone at once and keeps what is typed,
//    there and back;
// 2. a window opened as narrow as a phone asks for them beside the window's own code, and never shows its frame without its screen;
// 3. a first visit whose fetch of them fails says so in the screen's place, and its button brings them (the same build: no update, t-19463);
// 4. a wide window whose fetch ahead failed says nothing; made narrow after the hub was updated, it says so in the screen's place, with
//    the bar still there, and Reload brings the draft back.
// Green in Playwright's WebKit on a Mac (build 2388) says nothing about Reload after a file that truly answered 404: that build asks again
// by itself. Build 2370 on Linux and the system's own WKWebView (the desktop app's engine, macOS 27.2) keep the failed load past a reload,
// so a change to `net/reloadPage.ts` is tried there, with the file taken out of the built page and put back.
// PW_DIR=<playwright directory> AGORA_TEST_BINARY=<binary> node scripts/e2e-phone-part.mjs [screenshots directory]
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { bringPart, nextBuild, root, startStack } from './browser-harness.mjs';

const web = join(root, 'apps/web/dist');
const shots = process.argv[2] ? resolve(process.argv[2]) : undefined;
if (shots) mkdirSync(shots, { recursive: true });
const PART = /\/assets\/Phone-[\w-]+\.js$/;
const WIDE = { width: 1440, height: 900 }, NARROW = { width: 390, height: 844 };
const stack = await startStack();
try {
  const { page, origin, start } = stack;
  const context = page.context();
  // What the hub itself answers for a file it does not have, headers and all (never kept, so a Reload asks again).
  const none = await context.request.get(`${origin}/assets/not-there.js`);
  assert.equal(none.status(), 404);
  const GONE = { status: 404, headers: none.headers(), body: await none.body() };
  const shot = (p, name) => (shots ? p.screenshot({ path: join(shots, `${name}.png`), animations: 'disabled' }) : undefined);
  const composer = (p) => p.locator('form textarea');

  await start('Fake chat agent');
  await composer(page).waitFor();
  const address = page.url();

  // 4, first half: a page whose fetch ahead finds nothing.
  const missed = await context.newPage();
  let refused = 0;
  await missed.route(PART, (r) => { refused += 1; return r.fulfill(GONE); });
  await missed.goto(address);
  await composer(missed).waitFor();
  while (!refused) await missed.waitForTimeout(100);
  await missed.waitForTimeout(500);
  assert.equal(await missed.locator('[data-updated-notice], [data-part-updated]').count(), 0, 'A failed fetch ahead says nothing');
  await composer(missed).fill('Draft over an update');
  await missed.unroute(PART);

  // 2: opened narrow. Every frame until it is drawn is looked at.
  const narrow = await context.newPage();
  await narrow.setViewportSize(NARROW);
  await narrow.addInitScript(() => {
    window.__bare = 0;
    const look = () => { if (document.querySelector('.phone__bottom') && !document.querySelector('.phone__main')) window.__bare += 1; requestAnimationFrame(look); };
    requestAnimationFrame(look);
  });
  for (const hash of ['#/', '#/board', '#/agents']) {
    await narrow.goto(`${origin}/${hash}`);
    await narrow.reload();
    await narrow.locator('.phone__main').waitFor();
    assert.equal(await narrow.evaluate(() => window.__bare), 0, `${hash}: the phone's frame was drawn without its screen`);
  }
  await shot(narrow, 'opened-narrow');
  await narrow.close();
  // A first visit, its cache empty. The window's code is held back until the part is asked for: one after the other, the page never comes.
  const first = await context.browser().newContext({ ignoreHTTPSErrors: true, viewport: NARROW, storageState: await context.storageState() });
  const visit = await first.newPage();
  let asked = false;
  await visit.route(PART, (r) => { asked = true; return r.continue(); });
  await visit.route(/\/assets\/windowMain-[\w-]+\.js$/, async (r) => { for (let i = 0; !asked && i < 50; i += 1) await new Promise((ok) => setTimeout(ok, 100)); return asked ? r.continue() : r.abort(); });
  await visit.goto(`${origin}/#/`);
  await visit.locator('.phone__main, .signin').first().waitFor();
  assert.ok(asked, "The phone part waits for the window's code");
  await visit.locator('.phone__main').waitFor();
  await first.close();
  console.log("PASS: a first visit asks for the phone's screens beside the window's code.");

  // The same first visit with the part's file not there: the page says so, all of it, and Reload brings the screens once it is.
  for (const [why, refuse] of [['refused', (r) => r.fulfill(GONE)], ['the network away', (r) => r.abort('connectionfailed')]]) {
    const other = await context.browser().newContext({ ignoreHTTPSErrors: true, viewport: NARROW, storageState: await context.storageState() });
    const gone = await other.newPage();
    let tries = 0;
    await gone.route(PART, (r) => { tries += 1; return refuse(r); });
    await gone.goto(`${origin}/#/`);
    const note = gone.locator('[data-part-unavailable]');
    await note.waitFor();
    assert.equal(await gone.locator('[data-part-updated], [data-updated-notice]').count(), 0, `${why}: a file that did not come was called an update`);
    assert.ok(await gone.locator('.phone__bottom').isVisible(), `${why}: the bar went with the screen`);
    await shot(gone, `opened-narrow-${why.replaceAll(' ', '-')}`);
    console.log(`  ${why}: asked ${tries} time(s) before it was said`);
    await gone.unroute(PART);
    console.log(`  ${why}: ${await bringPart(note, gone.locator('.phone__main'))} press(es) brought the screens`);
    assert.equal(await note.count(), 0, `${why}: still said after the screens came`);
    await other.close();
  }
  console.log('PASS: a first visit whose phone screens do not come says so, and its button brings them.');
  console.log('PASS: a narrow window asks for its screen beside its code and draws it with its frame.');

  // 1: narrowed while the hub is away.
  const got = () => page.evaluate(() => performance.getEntriesByType('resource').some((e) => /\/assets\/Phone-[\w-]+\.js$/.test(e.name)));
  for (let i = 0; !(await got()); i += 1) { assert.ok(i < 100, 'The phone part was not fetched in idle time'); await page.waitForTimeout(100); }
  await composer(page).fill('Half a sentence');
  await stack.stopHub();
  await page.evaluate(() => {
    window.__bare = 0;
    const look = () => { if (document.querySelector('.phone__top') === null && innerWidth < 700) window.__bare += 1; requestAnimationFrame(look); };
    requestAnimationFrame(look);
  });
  await page.setViewportSize(NARROW);
  await page.locator('.phone__main').waitFor({ timeout: 3000 });
  assert.equal(await composer(page).inputValue(), 'Half a sentence');
  assert.ok((await page.evaluate(() => window.__bare)) <= 2, 'The phone was drawn at once');
  await shot(page, 'narrowed-hub-away');
  await composer(page).fill('Half a sentence, and the rest');
  await page.setViewportSize(WIDE);
  await page.locator('.phone__main').waitFor({ state: 'detached' });
  assert.equal(await composer(page).inputValue(), 'Half a sentence, and the rest');
  console.log('PASS: narrowed and widened with the hub away, the draft stays.');

  // 4, second half: the hub comes back as the next version, without the old file.
  const updated = join(stack.work, 'updated-web');
  nextBuild(web, updated);
  stack.startHub(updated);
  await missed.locator('[data-updated-notice]').first().waitFor({ timeout: 40000 });
  await missed.setViewportSize(NARROW);
  const note = missed.locator('[data-part-updated]');
  await note.waitFor({ timeout: 10000 });
  await shot(missed, 'part-gone');
  const free = await note.getByRole('button').evaluate((b) => {
    const r = b.getBoundingClientRect();
    return [[0.2, 0.15], [0.8, 0.15], [0.2, 0.85], [0.8, 0.85]].every(([x, y]) => b.contains(document.elementFromPoint(r.x + r.width * x, r.y + r.height * y)));
  });
  assert.ok(free, "The note's button is under nothing");
  assert.ok((await missed.locator('body').innerText()).trim().length > 0, 'Never a blank page');
  await Promise.all([missed.waitForNavigation({ waitUntil: 'domcontentloaded' }), note.getByRole('button').click()]);
  await missed.locator('.phone__main').waitFor({ timeout: 30000 });
  await missed.waitForFunction(() => document.querySelector('form textarea')?.value === 'Draft over an update', null, { timeout: 30000 });
  await shot(missed, 'after-reload');
  console.log('PASS: a part that is gone says so in its place, and Reload brings the draft back.');
} finally { await stack.close(); }

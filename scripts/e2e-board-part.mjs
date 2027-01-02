// t-15604: a project's own pages (its tasks, Flow, Team, ...) are a part of their own (apps/web/src/shell/DeferredBoard.tsx). Against the
// production web build and a disposable hub, node and shell agent:
// 1. a window opened elsewhere fetches them once it is idle, so its first way to a project's Tasks works also while the hub is away;
// 2. a window opened at a project asks for them beside its own code, not after it, at a computer's width and a phone's;
// 3. where their file does not come, the page says so under the project's name and tabs, and Reload brings them.
// 4. the project's dialog answers a press before they are in, and says so, closable, where their file is gone.
// Green in Playwright's WebKit on a Mac (build 2388) says nothing about Reload after a file that truly answered 404: that build asks again
// by itself. Build 2370 on Linux and the system's own WKWebView (the desktop app's engine, macOS 27.2) keep the failed load past a reload,
// so a change to `net/reloadPage.ts` is tried there, with the file taken out of the built page and put back.
// PW_DIR=<playwright directory> AGORA_TEST_BINARY=<binary> node scripts/e2e-board-part.mjs [screenshots directory]
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { bringPart, startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

const shots = process.argv[2] ? resolve(process.argv[2]) : undefined;
if (shots) mkdirSync(shots, { recursive: true });
const PART = /\/assets\/(boardProject|ProjectTeam)-[\w-]+\.js$/, WINDOW = /\/assets\/windowMain-[\w-]+\.js$/;
const WIDE = { width: 1440, height: 900 }, NARROW = { width: 390, height: 844 };
/** The part's file and all that it loads with it. */
const assets = join(import.meta.dirname, '../apps/web/dist/assets');
const partFiles = [];
const add = (name) => {
  if (partFiles.includes(name)) return;
  partFiles.push(name);
  for (const [, next] of readFileSync(join(assets, name), 'utf8').matchAll(/(?:from|import)\s*"\.\/([^"]+\.js)"/g)) add(next);
};
add(readdirSync(assets).find((name) => /^boardProject-[\w-]+\.js$/.test(name)));
// A second project: All projects, whose cards open a project's dialog, is there only with more than one.
const second = join(mkdtempSync(join(tmpdir(), 'agt-board-part-')), 'second');
mkdirSync(second);
const stack = await startStack({ projects: [second] });
try {
  const { page, origin, proj, run } = stack;
  const context = page.context();
  // What the hub itself answers for a file it does not have, headers and all (never kept, so a Reload asks again).
  const none = await context.request.get(`${origin}/assets/not-there.js`);
  assert.equal(none.status(), 404);
  const GONE = { status: 404, headers: none.headers(), body: await none.body() };
  const shot = (p, name) => (shots ? p.screenshot({ path: join(shots, `${name}.png`), animations: 'disabled' }) : undefined);
  // The disposable project has no task: its columns, or the line that stands in their place.
  const columns = (p) => p.locator('[data-board-frame]').or(p.getByText('No tasks yet', { exact: true }));
  run(['agent', 'start', 'shell', '--cwd', proj]);
  run(['agent', 'start', 'shell', '--cwd', second]);
  await goPlace(page, 'Projects');
  await columns(page).waitFor();
  const address = page.url();
  assert.match(address, /#\/projects\/.+\/tasks$/, 'The address of a project\'s Tasks');
  const visit = async (viewport) => {
    const own = await context.browser().newContext({ ignoreHTTPSErrors: true, viewport, storageState: await context.storageState() });
    return { own, p: await own.newPage() };
  };

  // 2: the window's code is held back until the part is asked for: one after the other, the page never comes.
  for (const [name, viewport] of [['wide', WIDE], ['narrow', NARROW]]) {
    const { own, p } = await visit(viewport);
    let asked = false;
    await p.route(PART, (r) => { asked = true; return r.continue(); });
    await p.route(WINDOW, async (r) => { for (let i = 0; !asked && i < 50; i += 1) await new Promise((ok) => setTimeout(ok, 100)); return asked ? r.continue() : r.abort(); });
    await p.goto(address);
    await columns(p).or(p.locator('.signin')).first().waitFor();
    assert.ok(asked, `${name}: the project's pages wait for the window's code`);
    await columns(p).waitFor();
    await shot(p, `opened-at-a-project-${name}`);
    await own.close();
  }
  console.log("PASS: a window opened at a project asks for its pages beside the window's code.");

  // 3: their file is not there, then it is.
  for (const [name, viewport] of [['wide', WIDE], ['narrow', NARROW]]) {
    const { own, p } = await visit(viewport);
    await p.route(PART, (r) => r.fulfill(GONE));
    await p.goto(address);
    // The hub has the same build, so this is no update (t-19463): the place says so and its button brings the pages.
    const note = p.locator('[data-part-unavailable]');
    await note.waitFor();
    assert.equal(await p.locator('[data-part-updated], [data-updated-notice]').count(), 0, `${name}: a file that did not come was called an update`);
    assert.equal(await note.count(), 1, `${name}: said once in the page`);
    assert.ok(await p.locator('[data-project-view="columns"]').isVisible(), `${name}: the project's tabs went with its page`);
    await shot(p, `part-refused-${name}`);
    await p.unroute(PART);
    console.log(`  ${name}: ${await bringPart(note, columns(p))} press(es) brought the pages`);
    assert.equal(await note.count(), 0, `${name}: still said after the pages came`);
    await own.close();
  }
  console.log("PASS: a project whose pages do not come says so, and its button brings them.");

  // 4: the project's dialog, pressed before the part is in: its frame answers the press, with the project's name and a close; the dialog
  // takes its place when the part comes. Its file not there, the frame says so and closes.
  {
    let { own, p } = await visit(WIDE);
    let letThrough = () => {};
    const held = new Promise((ok) => { letThrough = ok; });
    await p.route(PART, async (r) => { await held; return r.continue(); });
    const press = async () => {
      const place = p.locator('nav.shell-bar').getByRole('button', { name: /^Projects/ });
      // A press on the place that is shown folds its list.
      if ((await place.getAttribute('aria-current')) !== 'page' || (await place.getAttribute('aria-expanded')) === 'false') await place.click();
      await p.locator('aside.shell-side button').filter({ hasText: /^All projects/ }).first().click();
      const button = p.locator('main button[data-project-id]:visible').first();
      await button.waitFor();
      await button.click();
      return button;
    };
    let frame = p.locator('[data-project-dialog-frame]');
    await p.goto(`${origin}/#/`);
    let button = await press();
    await frame.waitFor({ timeout: 1000 });
    assert.match(await frame.innerText(), /proj|second/, 'The frame names the project');
    await shot(p, 'dialog-waits');
    await p.keyboard.press('Escape');
    await frame.waitFor({ state: 'detached' });
    // The dialog hands the focus on in a task of its own, after it is gone from the page.
    const mark = await button.elementHandle();
    await p.waitForFunction((x) => x === document.activeElement, mark, { timeout: 1000 }).catch(() => assert.fail('Closed, it gives the focus back'));
    await button.click();
    await frame.waitFor();
    letThrough();
    await p.getByRole('dialog').getByRole('tablist').waitFor();
    assert.equal(await frame.count(), 0, 'The dialog takes the place of its frame');
    await p.waitForTimeout(200);
    assert.ok(await p.getByRole('dialog').evaluate((x) => x.contains(document.activeElement)), 'and has the focus');
    await own.close();
    // A window that never had the part: one that did may take its file from the browser's own memory, as WebKit does.
    ({ own, p } = await visit(WIDE));
    frame = p.locator('[data-project-dialog-frame]');
    await p.route(PART, (r) => r.fulfill(GONE));
    await p.goto(`${origin}/#/`);
    button = await press();
    await frame.locator('[data-part-unavailable] button').waitFor();
    await shot(p, 'dialog-unavailable');
    await frame.getByRole('button', { name: 'Close', exact: true }).click();
    await frame.waitFor({ state: 'detached' });
    assert.ok(await p.locator('nav.shell-bar').isVisible(), 'The window stays');
    await own.close();
  }
  console.log("PASS: a project's dialog answers a press before its part is in, and says when the part is gone.");

  // 1: opened at Home, then the hub goes.
  const { own, p } = await visit(WIDE);
  await p.goto(`${origin}/#/`);
  await p.locator('aside.shell-side').waitFor();
  // Every file of the part: the hub must not go while one of them is on its way. The project is there too.
  const came = () => p.evaluate(() => performance.getEntriesByType('resource').filter((e) => e.responseEnd > 0).map((e) => e.name.split('/').pop()));
  const missing = async () => { const have = await came(); return partFiles.filter((f) => !have.includes(f)); };
  for (let i = 0; (await missing()).length > 0; i += 1) { assert.ok(i < 100, `Not fetched in idle time: ${await missing()}`); await p.waitForTimeout(100); }
  await p.locator('aside.shell-side').getByText('proj', { exact: true }).first().waitFor();
  await stack.stopHub();
  await goPlace(p, 'Projects');
  await columns(p).waitFor({ timeout: 5000 });
  assert.equal(await p.locator('[data-part-updated], [data-updated-notice]').count(), 0, 'Nothing is missing');
  await shot(p, 'opened-hub-away');
  await own.close();
  console.log("PASS: a project's Tasks open for the first time with the hub away.");
} finally { await stack.close(); rmSync(dirname(second), { recursive: true, force: true }); }

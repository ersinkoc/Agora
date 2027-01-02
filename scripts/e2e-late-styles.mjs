// t-19508: a late part of the window brings a stylesheet of its own. One refused request for it left the part without its styles for the
// rest of the visit (apps/web/src/net/lateStyles.ts asks again). Against the production web build and a disposable hub, each on a first visit:
// 1. refused once, and refused three times with the hub's own 404: the Office has its styles, its link stands where it stood, nothing is said;
// 2. the same after a mailto: link, which begins to leave the page and stays;
// 3. refused while fetched ahead of its use (the stylesheet of a project's pages): it is there before anyone opens them;
// 4. refused while the page really leaves: no error and no word on the next page;
// 5. refused for good: a bounded number of requests, and once more when the hub is back after a restart;
// 6. the hub has another build: the file is not asked for again, and the window says that Agora was updated.
// PW_DIR=<playwright directory> AGORA_TEST_BINARY=<binary> node scripts/e2e-late-styles.mjs [screenshots directory]
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { collectPageErrors, nextBuild, root, startStack } from './browser-harness.mjs';

const web = join(root, 'apps/web/dist');
const shots = process.argv[2] ? resolve(process.argv[2]) : undefined;
if (shots) mkdirSync(shots, { recursive: true });
const OFFICE = /\/assets\/Office-[\w-]+\.css$/, PROJECT = /\/assets\/FlowBoard-[\w-]+\.css$/;
const stack = await startStack();
try {
  const { page, origin } = stack;
  const context = page.context();
  const none = await context.request.get(`${origin}/assets/not-there.css`);
  assert.equal(none.status(), 404);
  const GONE = { status: 404, headers: none.headers(), body: await none.body() };
  const storageState = await context.storageState();
  const said = (p) => p.locator('[data-part-unavailable], [data-part-updated], [data-updated-notice]').count();
  /** The stylesheet links in order, each with its rules (0: it stands there without its styles). */
  const styles = (p) => p.evaluate(() => [...document.querySelectorAll('link[rel="stylesheet"]')].map((l) => {
    let rules = 0;
    try { rules = l.sheet?.cssRules.length ?? 0; } catch { /* a refused one in some engines */ }
    return { file: new URL(l.href).pathname, rules };
  }));
  const styled = async (p, file, why, wait = 8000) => {
    const end = Date.now() + wait;
    for (;;) {
      const all = await styles(p), its = all.filter((l) => file.test(l.file));
      if (its.length === 1 && its[0].rules > 0) return all.map((l) => l.file);
      if (Date.now() > end) assert.fail(`${why}: without its styles: ${JSON.stringify(all)}`);
      await p.waitForTimeout(50);
    }
  };
  /** A first visit whose stylesheet `file` is refused as `refuse` says, `times` times. */
  const visit = async (file, times, refuse = (r) => r.abort('failed')) => {
    const own = await context.browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 }, storageState });
    const p = await own.newPage(), v = { own, p, asked: 0, left: times, errors: [] };
    collectPageErrors(p, v.errors);
    await p.addInitScript(() => { window.addEventListener('beforeunload', () => { window.__began = true; }); });
    await p.route(file, (r) => { v.asked += 1; if (v.left <= 0) return r.continue(); v.left -= 1; return refuse(r); });
    await p.goto(`${origin}/#/`);
    await p.locator('.shell').waitFor();
    return v;
  };
  const openOffice = async (p) => {
    await p.keyboard.press('Control+k');
    await p.locator('.palette input').fill('office');
    await p.locator('#palette-place-office').first().click();
  };
  const shot = (p, name) => (shots ? p.screenshot({ path: join(shots, `${name}.png`), animations: 'disabled' }) : undefined);

  // The order a visit without any trouble has.
  const calm = await visit(OFFICE, 0);
  await openOffice(calm.p);
  const order = await styled(calm.p, OFFICE, 'no trouble');
  assert.equal(calm.asked, 1, 'no trouble: asked once');
  await calm.own.close();

  // 1 and 2.
  for (const [why, times, refuse, leave] of [['refused once', 1], ['the hub said no three times', 3, (r) => r.fulfill(GONE)], ['after a mailto: link', 1, undefined, true]]) {
    const v = await visit(OFFICE, times, refuse);
    if (leave) {
      await v.p.evaluate(() => { const a = document.createElement('a'); a.href = 'mailto:nobody@example.invalid'; document.body.append(a); a.click(); a.remove(); });
      await v.p.waitForTimeout(500);
      assert.ok(await v.p.evaluate(() => window.__began), `${why}: the page did not begin to leave, so this proves nothing`);
    }
    await openOffice(v.p);
    assert.deepEqual(await styled(v.p, OFFICE, why), order, `${why}: the order of the styles`);
    assert.equal(v.asked, times + 1, `${why}: requests`);
    assert.equal(await said(v.p), 0, `${why}: nothing is said`);
    assert.deepEqual(v.errors, [], why);
    await shot(v.p, why.replace(/\W+/g, '-'));
    await v.own.close();
    console.log(`PASS: ${why}: the Office has its styles after ${times + 1} requests.`);
  }

  // 3.
  {
    const v = await visit(PROJECT, 1);
    await styled(v.p, PROJECT, 'fetched ahead', 20000);
    assert.equal(v.asked, 2, 'fetched ahead: requests');
    assert.equal(await said(v.p), 0, 'fetched ahead: nothing is said');
    assert.deepEqual(v.errors, []);
    await v.own.close();
    console.log("PASS: a stylesheet refused while fetched ahead is there before the project's pages are opened.");
  }

  // 4: the request is still on its way when the page is loaded anew.
  {
    const v = await visit(OFFICE, 0);
    let hold = true;
    await v.p.unroute(OFFICE);
    await v.p.route(OFFICE, async (r) => { v.asked += 1; while (hold) await new Promise((ok) => setTimeout(ok, 50)); await r.continue().catch(() => {}); });
    await openOffice(v.p);
    while (!v.asked) await v.p.waitForTimeout(50);
    const again = v.p.reload();
    await v.p.waitForTimeout(100);
    hold = false;
    await again;
    await v.p.locator('.shell').waitFor();
    await v.p.waitForTimeout(1500);
    assert.equal(await said(v.p), 0, 'a real leave: nothing is said');
    assert.deepEqual(v.errors, [], 'a real leave');
    await v.own.close();
    console.log('PASS: a page that really leaves says nothing.');
  }

  // 5 and 6 share the hub's restarts.
  const away = await visit(OFFICE, Infinity), old = await visit(OFFICE, 0);
  await openOffice(away.p);
  while (away.asked < 5) await away.p.waitForTimeout(50);
  await away.p.waitForTimeout(4000);
  assert.equal(away.asked, 5, 'refused for good: the first request and four more');
  assert.equal(await said(away.p), 0);
  await stack.stopHub();
  await away.p.waitForTimeout(1000);
  away.left = 0;
  stack.startHub();
  await styled(away.p, OFFICE, 'the hub is back', 60000);
  assert.equal(away.asked, 6, 'the hub is back: one more request');
  await away.own.close();
  console.log('PASS: refused for good it is asked for five times, and once more when the hub is back.');

  await stack.stopHub();
  const updated = join(stack.work, 'updated-web');
  nextBuild(web, updated);
  stack.startHub(updated);
  await old.p.locator('[data-updated-notice]').first().waitFor({ timeout: 60000 });
  await openOffice(old.p);
  await old.p.locator('[data-part-updated]').first().waitFor();
  await old.p.waitForTimeout(4000);
  assert.equal(old.asked, 1, 'another build: asked once');
  await shot(old.p, 'another-build');
  await old.own.close();
  console.log('PASS: on another build it is not asked for again, and the window says so.');
} finally { await stack.close(); }

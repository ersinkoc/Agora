// t-19508: a late part of the window brings a stylesheet of its own. One refused request for it left the part without its styles for the
// rest of the visit (apps/web/src/net/lateStyles.ts asks again). Against the production web build and a disposable hub, each on a first visit:
// 1. refused once, and refused three times with the hub's own 404: the Office has its styles, its link stands where it stood, nothing is said;
// 2. the same after a mailto: link, which begins to leave the page and stays, and with one pressed while the stylesheet is on its way (WebKit
//    drops the request then, by itself);
// 3. refused while fetched ahead of its use (the stylesheet of a project's pages): it is there before anyone opens them;
// 4. refused while the page really leaves: no error and no word on the next page;
// 5. refused for good: a bounded number of requests, and once more when the hub is back after a restart;
// 6. the hub has another build: the file is not asked for again, and the window says that Agora was updated;
// 7. a terminal, which measures its letters and rows when it opens: refused once and three times, it has the columns, the rows, the size
//    and the cursor's place of a visit without trouble.
// PW_DIR=<playwright directory> AGORA_TEST_BINARY=<binary> node scripts/e2e-late-styles.mjs [screenshots directory]
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { collectPageErrors, nextBuild, root, startStack } from './browser-harness.mjs';

const web = join(root, 'apps/web/dist');
const shots = process.argv[2] ? resolve(process.argv[2]) : undefined;
if (shots) mkdirSync(shots, { recursive: true });
const OFFICE = /\/assets\/Office-[\w-]+\.css$/, PROJECT = /\/assets\/FlowBoard-[\w-]+\.css$/, TERMINAL = /\/assets\/TerminalView-[\w-]+\.css$/;
const webkit = process.env.E2E_ENGINE === 'webkit';
const stack = await startStack();
try {
  const { page, origin, start } = stack;
  const context = page.context();
  const none = await context.request.get(`${origin}/assets/not-there.css`);
  assert.equal(none.status(), 404);
  const GONE = { status: 404, headers: none.headers(), body: await none.body() };
  const storageState = await context.storageState();
  await start('Shell');
  await page.locator('.xterm').first().waitFor();
  const shell = new URL(page.url()).hash;
  // A terminal has the size of the smallest window that shows it: this one shows it no more.
  await page.goto('about:blank');
  const said = (p) => p.locator('[data-part-unavailable], [data-part-updated], [data-updated-notice]').count();
  /** The stylesheet links in order, each with its rules (0: it stands there without its styles). */
  const styles = (p) => p.evaluate(() => [...document.querySelectorAll('link[rel="stylesheet"]')].map((l) => {
    let rules = 0;
    try { rules = l.sheet?.cssRules.length ?? 0; } catch { /* a refused one in some engines */ }
    return { file: new URL(l.href).pathname, rules };
  }));
  // Without a graphics card the Office's first picture holds the page's own timers, and with them the next request: 20 s with two processors,
  // 36 s with one (agent-304). So the limit is long; it ends at once when the styles are there.
  const LONG = 60000;
  const styled = async (p, file, why) => {
    const end = Date.now() + LONG;
    for (;;) {
      const all = await styles(p), its = all.filter((l) => file.test(l.file));
      if (its.length === 1 && its[0].rules > 0) return all.map((l) => l.file);
      if (Date.now() > end) assert.fail(`${why}: without its styles: ${JSON.stringify(all)}`);
      await p.waitForTimeout(50);
    }
  };
  /** A first visit whose stylesheet `file` is refused as `refuse` says, `times` times. */
  const visit = async (file, times, refuse = (r) => r.abort('failed'), hash = '#/') => {
    const own = await context.browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 }, storageState });
    const p = await own.newPage(), v = { own, p, asked: 0, left: times, errors: [] };
    collectPageErrors(p, v.errors);
    await p.addInitScript(() => { window.addEventListener('beforeunload', () => { window.__began = true; }); });
    await p.route(file, (r) => { v.asked += 1; if (v.left <= 0) return r.continue(); v.left -= 1; return refuse(r); });
    await p.goto(`${origin}/${hash}`);
    // An agent's own address shows its terminal alone, without the window's frame.
    await p.locator(hash === '#/' ? '.shell' : '.xterm').first().waitFor();
    return v;
  };
  // After the project's pages and the terminal are fetched ahead: else their stylesheets stand now before the Office's and now after it.
  const openOffice = async (p) => {
    for (const file of [PROJECT, TERMINAL]) await styled(p, file, 'the fetch ahead');
    await p.keyboard.press('Control+k');
    await p.locator('.palette input').fill('office');
    await p.locator('#palette-place-office').first().click();
  };
  /** What stands before the Office's stylesheet and what after it. Two that are fetched ahead come in either order, so each side is sorted. */
  const around = (files) => {
    const at = files.findIndex((f) => OFFICE.test(f));
    return { before: files.slice(0, at).sort(), after: files.slice(at + 1).sort() };
  };
  const mailto = (p) => p.evaluate(() => { const a = document.createElement('a'); a.href = 'mailto:nobody@example.invalid'; document.body.append(a); a.click(); a.remove(); });
  // While the Office stands without its styles its parts change size in the middle of a frame: the engine's note on that is no fault.
  const faults = (v) => v.errors.filter((e) => e !== 'ResizeObserver loop completed with undelivered notifications.');
  const shot = (p, name) => (shots ? p.screenshot({ path: join(shots, `${name}.png`), animations: 'disabled' }) : undefined);

  // The place the Office's stylesheet has in a visit without any trouble.
  const calm = await visit(OFFICE, 0);
  await openOffice(calm.p);
  const place = around(await styled(calm.p, OFFICE, 'no trouble'));
  assert.equal(calm.asked, 1, 'no trouble: asked once');
  await calm.own.close();

  // 1 and 2.
  for (const [why, times, refuse, leave] of [['refused once', 1], ['the hub said no three times', 3, (r) => r.fulfill(GONE)], ['after a mailto: link', 1, undefined, true]]) {
    const v = await visit(OFFICE, times, refuse);
    if (leave) {
      await mailto(v.p);
      await v.p.waitForTimeout(500);
      // WebKit says nothing of it to the page; the case below is the one that counts there.
      if (!webkit) assert.ok(await v.p.evaluate(() => window.__began), `${why}: the page did not begin to leave, so this proves nothing`);
    }
    await openOffice(v.p);
    assert.deepEqual(around(await styled(v.p, OFFICE, why)), place, `${why}: the place of the Office's stylesheet`);
    assert.equal(v.asked, times + 1, `${why}: requests`);
    assert.equal(await said(v.p), 0, `${why}: nothing is said`);
    assert.deepEqual(faults(v), [], why);
    await shot(v.p, why.replace(/\W+/g, '-'));
    await v.own.close();
    console.log(`PASS: ${why}: the Office has its styles after ${times + 1} requests.`);
  }

  {
    const v = await visit(OFFICE, 0);
    let hold = true;
    await v.p.unroute(OFFICE);
    await v.p.route(OFFICE, async (r) => { v.asked += 1; while (hold) await new Promise((ok) => setTimeout(ok, 50)); await r.continue().catch(() => {}); });
    await openOffice(v.p);
    while (!v.asked) await v.p.waitForTimeout(50);
    await mailto(v.p);
    await v.p.waitForTimeout(300);
    hold = false;
    assert.deepEqual(around(await styled(v.p, OFFICE, 'a mailto: link meanwhile')), place, 'a mailto: link meanwhile: the place of the Office\'s stylesheet');
    assert.ok(v.asked <= 2, `a mailto: link meanwhile: ${v.asked} requests`);
    assert.equal(await said(v.p), 0, 'a mailto: link meanwhile: nothing is said');
    assert.deepEqual(faults(v), []);
    await v.own.close();
    console.log(`PASS: a mailto: link while the stylesheet is on its way: the Office has its styles after ${v.asked} request(s).`);
  }

  // 3.
  {
    const v = await visit(PROJECT, 1);
    await styled(v.p, PROJECT, 'fetched ahead');
    assert.equal(v.asked, 2, 'fetched ahead: requests');
    assert.equal(await said(v.p), 0, 'fetched ahead: nothing is said');
    assert.deepEqual(faults(v), []);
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
    assert.deepEqual(faults(v), [], 'a real leave');
    await v.own.close();
    console.log('PASS: a page that really leaves says nothing.');
  }

  // 7. Before the hub's restarts: it needs the machine at once.
  {
    /** The terminal once it stands still for a second: what it says of its size, and where its screen and its cursor are. */
    const shape = async (p) => {
      let last = '', since = Date.now();
      for (const end = Date.now() + LONG; ;) {
        const now = await p.evaluate(() => {
          const at = (e) => { const r = e?.getBoundingClientRect(); return r ? [r.x, r.y, r.width, r.height].map((n) => Math.round(n * 10) / 10) : null; };
          const box = document.querySelector('[data-cols][data-rows]'), cursor = box?.querySelector('.xterm-cursor');
          return cursor ? JSON.stringify({ cols: box.dataset.cols, rows: box.dataset.rows, box: at(box), screen: at(box.querySelector('.xterm-screen')), cursor: at(cursor), line: cursor.parentElement.textContent.trim() }) : '';
        });
        if (now !== last) { last = now; since = Date.now(); }
        if (now && Date.now() - since > 1000) return JSON.parse(now);
        if (Date.now() > end) assert.fail(`the terminal never stood still: ${now || 'no cursor'}`);
        await p.waitForTimeout(100);
      }
    };
    let quiet;
    for (const [why, times, refuse] of [['no trouble', 0], ['refused once', 1], ['the hub said no three times', 3, (r) => r.fulfill(GONE)]]) {
      const v = await visit(TERMINAL, times, refuse, shell);
      await styled(v.p, TERMINAL, `terminal, ${why}`);
      const its = await shape(v.p);
      quiet ??= its;
      // Places to half a pixel: WebKit can measure a letter 1/32 px narrower with a late stylesheet (agent-69).
      const places = ({ box, screen, cursor }) => [...box, ...screen, ...cursor], now = places(its), then = places(quiet);
      assert.deepEqual([its.cols, its.rows, its.line], [quiet.cols, quiet.rows, quiet.line], `terminal, ${why}`);
      assert.ok(now.every((n, i) => Math.abs(n - then[i]) <= 0.5), `terminal, ${why}: ${JSON.stringify(its)}, without trouble ${JSON.stringify(quiet)}`);
      assert.equal(v.asked, times + 1, `terminal, ${why}: requests`);
      assert.equal(await said(v.p), 0, `terminal, ${why}: nothing is said`);
      await shot(v.p, `terminal-${why.replace(/\W+/g, '-')}`);
      await v.own.close();
      console.log(`PASS: terminal, ${why}: ${its.cols} by ${its.rows}, cursor at ${its.cursor.slice(0, 2).join(', ')}.`);
    }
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
  await styled(away.p, OFFICE, 'the hub is back');
  assert.equal(away.asked, 6, 'the hub is back: one more request');
  await away.own.close();
  console.log('PASS: refused for good it is asked for five times, and once more when the hub is back.');

  await stack.stopHub();
  const updated = join(stack.work, 'updated-web');
  nextBuild(web, updated);
  stack.startHub(updated);
  await old.p.locator('[data-updated-notice]').first().waitFor({ timeout: 60000 });
  await openOffice(old.p);
  await old.p.locator('[data-part-updated]').first().waitFor({ timeout: LONG });
  await old.p.waitForTimeout(4000);
  assert.equal(old.asked, 1, 'another build: asked once');
  await shot(old.p, 'another-build');
  await old.own.close();
  console.log('PASS: on another build it is not asked for again, and the window says so.');
} finally { await stack.close(); }

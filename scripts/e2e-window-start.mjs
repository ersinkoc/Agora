// t-19524: a window whose first files did not come said "Agora was updated" on a hub that had not changed. Against the production web build
// and a disposable hub, in both widths and languages, each on a page of its own:
// 1. refused once: the window opens, and nothing is said (WebKit keeps the failed load: there it asks for a reload);
// 2. the network is gone for the files and for the question about the build: the window cannot reach Agora, it does not speak of an update,
//    and it opens by itself when the network is back, in its own language, without a reload; **Retry now** does the same at once;
// 3. refused for good while the hub answers with the same build: a reload is offered, and brings the window;
// 4. the hub answers with another build: this, and only this, is an update.
// 5. a sign-in on the entry's own screen opens the window without the sample data, which only a window with no session shows.
// Every red is printed, so a build without the mend shows all of them.
// PW_DIR=<playwright directory> AGORA_TEST_BINARY=<binary> node scripts/e2e-window-start.mjs [screenshots directory]
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { withUpdatedResponse } from './update-notice-fixture.mjs';

const shots = process.argv[2] ? resolve(process.argv[2]) : undefined;
if (shots) mkdirSync(shots, { recursive: true });
const webkit = process.env.E2E_ENGINE === 'webkit';
const WORDS = {
  en: { updated: 'Agora was updated', away: 'Cannot reach your Agora', lost: 'Something in this window went wrong' },
  tr: { updated: 'Agora güncellendi', away: 'Agora’nıza ulaşılamıyor', lost: 'Bu pencerede bir şeyler ters gitti' },
};
const SHELL = '.shell, .phone, .page-frame__phonebar';
const stack = await startStack();
let reds = 0;
try {
  const { page, origin } = stack;
  const storageState = await page.context().storageState(), browser = page.context().browser();
  {
    const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } });
    const p = await context.newPage(), files = [];
    p.on('request', (r) => { const at = new URL(r.url()).pathname; if (at.startsWith('/assets/')) files.push(at); });
    await p.goto(`${origin}/`);
    await p.fill('.signin__card input', stack.run(['hub', 'login', '--hub-dir', stack.hubDir]).match(/app: (\S+) \(/)[1]);
    await p.click('.signin__card button[type=submit]');
    await p.locator(SHELL).first().waitFor();
    await p.waitForTimeout(1500);
    const sample = files.filter((at) => /\/fixtures-/.test(at));
    const ok = files.some((at) => /\/windowMain-/.test(at)) && !sample.length;
    if (!ok) reds += 1;
    console.log(`${ok ? 'PASS' : 'FAIL'}: a sign-in fetches no sample data${sample.length ? `: ${sample.join(', ')}` : ''}`);
    await context.close();
  }
  const first = (url) => /\/assets\/(windowMain|Phone|localeTr)-[\w-]+\.js$/.test(url.pathname);
  const question = (request) => request.resourceType() === 'fetch' && new URL(request.url()).pathname === '/';

  for (const width of [1440, 390]) for (const language of ['en', 'tr']) {
    const words = WORDS[language];
    const check = async (name, run) => {
      const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width, height: 844 }, hasTouch: width === 390, isMobile: width === 390, storageState });
      await context.addInitScript((language) => localStorage.setItem('ui.language', language), language);
      const p = await context.newPage(), v = { p, loads: 0, asked: 0 };
      p.on('load', () => { v.loads += 1; });
      const why = `${width} ${language}: ${name}`;
      try { console.log(`PASS: ${why}${((s) => (s ? `: ${s}` : ''))(await run(v))}`); }
      catch (error) { reds += 1; console.log(`FAIL: ${why}: ${error.message.split('\n')[0]}`); }
      finally { await context.close(); }
    };
    const there = async (p) => { await p.locator(SHELL).first().waitFor(); assert.equal(await p.locator('.signin__card').count(), 0, 'the card still stands'); };
    const card = async (p) => { await p.locator('.signin__card [role=alert], .signin__card[role=alert]').first().waitFor(); return p.locator('.signin__card').innerText(); };
    const refuse = (v, when) => v.p.route((url) => first(url), (r) => { v.asked += 1; return when() ? r.abort('failed') : r.continue(); });
    const open = (p) => p.goto(`${origin}/#/machines`);
    const shot = (p, name) => shots && p.screenshot({ path: join(shots, `${name}-${language}-${width}.png`) });

    await check('refused once', async (v) => {
      const gone = new Set();
      await v.p.route((url) => first(url), (r) => { const url = r.request().url(); if (gone.has(url)) return r.continue(); gone.add(url); return r.abort('failed'); });
      await open(v.p);
      if (webkit) { await v.p.locator(`${SHELL}, .signin__card`).first().waitFor(); assert.ok(!(await v.p.locator('body').innerText()).includes(words.updated), 'it speaks of an update'); return undefined; }
      await there(v.p);
      assert.ok(gone.size > 0, 'nothing was refused, so this proves nothing');
      return undefined;
    });
    for (const how of ['by itself', 'by the button']) await check(`the network is gone, then back, ${how}`, async (v) => {
      let gone = true;
      await refuse(v, () => gone);
      await v.p.route((url) => url.pathname === '/', (r) => (gone && question(r.request()) ? r.abort('failed') : r.continue()));
      await open(v.p);
      const said = await card(v.p);
      await shot(v.p, 'away');
      // Its own language's words may be among the files that did not come: then English says it.
      assert.ok(Object.values(WORDS).every((x) => !said.includes(x.updated)), `it speaks of an update: ${said}`);
      assert.ok(Object.values(WORDS).some((x) => said.includes(x.away)), `it says: ${said}`);
      const before = v.asked;
      await v.p.waitForTimeout(4000);
      assert.ok(v.asked > before, 'it does not try again by itself');
      gone = false;
      if (how === 'by the button') await v.p.locator('.signin__card button').click({ timeout: 2000 }).catch(() => {});
      if (webkit) { await v.p.locator(`${SHELL}, [data-window-missing=lost]`).first().waitFor(); return undefined; }
      await there(v.p);
      assert.equal(v.loads, 1, 'it took a reload');
      assert.equal(await v.p.evaluate(() => document.documentElement.lang), language, 'another language');
      return undefined;
    });
    await check('refused for good on the same build', async (v) => {
      let gone = true;
      await v.p.route(/\/assets\/windowMain-[\w-]+\.js$/, (r) => { v.asked += 1; return gone ? r.abort('failed') : r.continue(); });
      await open(v.p);
      const said = await card(v.p);
      await shot(v.p, 'lost');
      assert.ok(said.includes(words.lost), `it says: ${said}`);
      const before = v.asked;
      await v.p.waitForTimeout(4000);
      assert.equal(v.loads, 1, 'it reloaded by itself');
      assert.equal(v.asked, before, 'it went on asking');
      gone = false;
      await Promise.all([v.p.waitForEvent('load'), v.p.locator('.signin__card button').click()]);
      await there(v.p);
      return undefined;
    });
    await check('another build', async (v) => {
      await v.p.route(/\/assets\/windowMain-[\w-]+\.js$/, (r) => r.abort('failed'));
      await withUpdatedResponse(v.p, origin, async () => {
        await open(v.p);
        const said = await card(v.p);
        await shot(v.p, 'updated');
        assert.ok(said.includes(words.updated), `it says: ${said}`);
      });
    });
  }
} finally { await stack.close(); }
if (reds) { console.log(`${reds} red`); process.exitCode = 1; }

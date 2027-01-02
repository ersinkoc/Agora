// t-19513: a part of the window whose script did not come, or came as half a file, emptied the whole window where nothing stood around it,
// without any update. Against the production web build and a disposable hub, each on a page of its own:
// 1. refused once: the part comes by itself (WebKit keeps the failed load: there its place says so), and the window stands;
// 2. refused for good: a dialog says it in a small dialog that has the keyboard, closes with Escape and gives the keyboard back; its button
//    brings the real one without a reload; a part inside a page says it in its place;
// 3. half a file, once: the window stands, and the button, at the latest the Reload it offers, brings the part;
// 4. the hub has another build: the small dialog says that Agora was updated;
// 5. an error that nothing in the window caught: the window says so with Reload, nothing reloads by itself, and a draft comes back.
// Every red is printed, so a build without the mend shows all of them.
// PW_DIR=<playwright directory> AGORA_TEST_BINARY=<binary> node scripts/e2e-late-parts.mjs [screenshots directory]
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { collectPageErrors, nextBuild, root, startStack } from './browser-harness.mjs';

const web = join(root, 'apps/web/dist');
const shots = process.argv[2] ? resolve(process.argv[2]) : undefined;
if (shots) mkdirSync(shots, { recursive: true });
const webkit = process.env.E2E_ENGINE === 'webkit';
const script = (name) => new RegExp(`/assets/${name}-[\\w-]+\\.js$`);
const stack = await startStack();
let reds = 0;
try {
  const { page, origin, start } = stack;
  const context = page.context();
  await start('Fake chat agent');
  await page.locator('form textarea').waitFor();
  const chat = new URL(page.url()).hash;
  await page.goto('about:blank');

  const press = (p, css) => p.locator(css).locator('visible=true').first().click({ timeout: 10000 });
  const titles = async (p) => { await press(p, '[data-list-view-menu] button'); await press(p, '[role=menuitem][data-label="Colours and more…"], [role=menuitem][data-label="Renkler ve diğerleri…"]'); };
  /** Each: where it is, the script it needs, the way to it, what shows once it is there. `inside`: not a dialog. */
  const PARTS = {
    'Pause all agents': ['#/machines', 'PauseAgentsDialog', async (p) => {
      await press(p, 'main [data-machine-health-row] [data-machine-page]');
      await press(p, '.kit-tabs [data-tab="updates"]');
      await press(p, '.machine-card__actions button:has-text("Pause all agents"), .machine-card__actions button:has-text("Tüm ajanları duraklat")');
    }, '[data-pause-agents]'],
    'Colours and more': ['#/agents', 'GroupTitles', titles, '[data-group-titles]'],
    'a custom colour': ['#/agents', 'ColourDialog', async (p) => {
      await titles(p);
      await press(p, '[data-title-choice=card]');
      await press(p, '[data-state-colour=working] [data-colour=custom]');
    }, '[data-colour-dialog]'],
    'Card designs': ['#/agents', 'CardThemes', async (p) => {
      await press(p, '[data-list-view-menu] button');
      await press(p, '[role=menuitem][data-label="Card designs…"]');
    }, '.card-editor'],
    'Choose character': ['#/agents', 'AgentLookDialog', async (p) => {
      await p.locator('[data-agent-row]').locator('visible=true').first().click({ button: 'right' });
      await press(p, '[role=menuitem][data-label="Choose character…"]');
    }, '[data-agent-choice-dialog]'],
    'the address settings': ['#/settings/sign-in', 'ReachProxy', async () => {}, '[data-reach-proxy]', true],
  };
  const open = async (hash, more = {}) => {
    const p = await context.newPage(), v = { p, errors: [], said: [], loads: 0 };
    collectPageErrors(p, v.errors);
    p.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') v.said.push(m.text()); });
    p.on('load', () => { v.loads += 1; });
    await p.addInitScript(({ language }) => { if (language) localStorage.setItem('ui.language', language); else localStorage.removeItem('ui.language'); }, more);
    if (more.theme) await p.emulateMedia({ colorScheme: more.theme, reducedMotion: 'reduce' });
    await more.before?.(p);
    await p.goto(`${origin}/${hash}`);
    await p.locator('.shell, form textarea').first().waitFor();
    return v;
  };
  const stands = async (p, why) => assert.ok(await p.locator('#root *').count() > 20, `${why}: the window is empty`);
  const NOTE = '[data-part-unavailable], [data-part-updated]';
  const came = (p, there) => p.locator(there).first().waitFor({ timeout: 15000 });
  /** Waits for the part, its words, or the emptied window. */
  const settled = async (p, there, why) => {
    for (const end = Date.now() + 15000; Date.now() < end; await p.waitForTimeout(50)) {
      if (await p.locator(there).count()) return 'there';
      if (await p.locator(NOTE).count()) return 'says so';
      if (await p.locator('#root *').count() === 0) break;
    }
    await stands(p, why);
    assert.fail(`${why}: neither the part nor a word`);
  };
  const shot = (p, name) => (shots ? p.screenshot({ path: join(shots, `${name.replace(/\W+/g, '-')}.png`), animations: 'disabled' }) : undefined);
  const check = async (why, run) => {
    const before = context.pages().length;
    try { const said = await run(); console.log(`PASS: ${why}${said ? `: ${said}` : ''}.`); } catch (error) {
      reds += 1;
      console.log(`RED: ${why}: ${String(error.message).replace(/\u001b\[\d+m/g, '').split('\n').slice(0, 40).join(' | ')}`);
      await shot(context.pages().at(-1), `red-${why}`).catch(() => {});
    }
    for (const p of context.pages().slice(before)) await p.close();
  };
  /** Away and back, so the place is as on a first visit. */
  const elsewhere = async (p, hash) => {
    await p.evaluate(() => { location.hash = '#/'; });
    await p.waitForTimeout(300);
    await p.evaluate((h) => { location.hash = h; }, hash);
    await p.waitForTimeout(500);
  };
  const again = (p) => p.locator('[data-part-again]').first();
  /** Presses the note's button until the part is there; a Reload opens the page anew, and the way is gone once more. */
  const bring = async (v, hash, go, there, why) => {
    for (let n = 1; n <= 3; n += 1) {
      const loads = v.loads;
      // Opened again, or with the network back, it tries once more by itself: then there is no button any more.
      if (await v.p.locator(there).count()) return 'by itself';
      await again(v.p).click({ timeout: 3000 }).catch(async (error) => { if (!await v.p.locator(there).count()) throw error; });
      await v.p.waitForTimeout(1500);
      if (v.loads > loads) { await v.p.locator('.shell').waitFor(); await elsewhere(v.p, hash); await go(v.p); }
      if (await settled(v.p, there, why) === 'there') return `${n} press(es)${v.loads > 1 ? ', with a reload' : ''}`;
    }
    return assert.fail(`${why}: three presses did not bring it`);
  };

  for (const [name, [hash, file, go, there, inside]] of Object.entries(PARTS)) {
    await check(`${name}, refused once`, async () => {
      let left = 1;
      const v = await open(hash, { before: (p) => p.route(script(file), (r) => (left-- > 0 ? r.abort('failed') : r.continue())) });
      await go(v.p);
      const how = await settled(v.p, there, 'refused once');
      await stands(v.p, 'refused once');
      assert.ok(left < 1, 'the script was never asked for, so this proves nothing');
      if (!webkit) assert.equal(how, 'there', 'it did not come by itself');
      return how;
    });
    await check(`${name}, refused for good, then there`, async () => {
      let refuse = true;
      const v = await open(hash, { before: (p) => p.route(script(file), (r) => (refuse ? r.abort('failed') : r.continue())) });
      await go(v.p);
      assert.equal(await settled(v.p, there, 'refused for good'), 'says so');
      await stands(v.p, 'refused for good');
      if (!inside) {
        const small = v.p.locator('[data-part-dialog]');
        assert.equal(await small.count(), 1, 'no small dialog');
        assert.ok(await small.evaluate((d) => d.contains(document.activeElement)), 'the small dialog does not have the keyboard');
        await shot(v.p, `small ${name}`);
        await v.p.keyboard.press('Escape');
        await small.waitFor({ state: 'detached' });
        await v.p.waitForTimeout(200);
        assert.notEqual(await v.p.evaluate(() => document.activeElement?.tagName), 'BODY', 'Escape left the keyboard nowhere');
        // Opened once more, from a page that stands as it stood.
        if (await v.p.locator('[role=dialog]').count()) await v.p.keyboard.press('Escape');
        await elsewhere(v.p, hash);
        await go(v.p);
        assert.equal(await settled(v.p, there, 'opened again'), 'says so');
      } else if (shots) await v.p.locator(NOTE).first().screenshot({ path: join(shots, `place-${name.replace(/\W+/g, '-')}.png`) });
      refuse = false;
      const how = await bring(v, hash, go, there, 'there again');
      if (!webkit) assert.equal(v.loads, 1, 'it took a reload');
      assert.equal(await v.p.locator('[data-part-dialog]').count(), 0);
      if (!inside) assert.ok(await v.p.locator(there).first().evaluate((d) => d.contains(document.activeElement)), 'the real dialog does not have the keyboard');
      return how;
    });
    await check(`${name}, half a file once`, async () => {
      let left = 1;
      const v = await open(hash, { before: (p) => p.route(script(file), async (r) => {
        if (left-- <= 0) return r.continue();
        const whole = await r.fetch(), body = await whole.text();
        return r.fulfill({ status: 200, contentType: 'text/javascript', body: body.slice(0, Math.floor(body.length / 2)) });
      }) });
      await go(v.p);
      const how = await settled(v.p, there, 'half a file');
      await stands(v.p, 'half a file');
      return how === 'there' ? 'by itself' : bring(v, hash, go, there, 'half a file');
    });
  }

  // The one small thing with a size of its own: the QR code beside the window's address. An address of this machine alone has none, so the
  // page is told that localhost is another machine.
  const beside = async (p) => p.locator('[data-reach-open] .set-item__main').evaluate((e) => { const r = e.getBoundingClientRect(), row = e.parentElement.getBoundingClientRect(); return [r.x, r.width, row.height]; });
  const qr = async (why, more) => check(why, async () => {
    let refuse = true;
    const v = await open('#/settings/sign-in', { ...more, before: async (p) => {
      await p.route(/\/assets\/[\w-]+\.js$/, async (r) => {
        const whole = await r.fetch(), body = await whole.text();
        return r.fulfill({ response: whole, body: body.replace(/(\w+)===`localhost`\|\|\1\.endsWith\(`\.localhost`\)(?=\|\|\1===`::1`)/, '!1') });
      });
      await p.route(script('QrAddress'), (r) => (refuse ? r.abort('failed') : r.continue()));
    } });
    const row = v.p.locator('[data-reach-open]'), note = row.locator('[data-part-unavailable]');
    await note.waitFor();
    await row.scrollIntoViewIfNeeded();
    const words = await beside(v.p);
    const spill = await note.evaluate((e) => [e.scrollWidth - e.clientWidth, e.scrollHeight - e.clientHeight]);
    assert.ok(spill.every((n) => n <= 1), `the words spill over the square: ${spill}`);
    assert.ok((await row.locator('.set-item__main').innerText()).includes('localhost'), 'the address is not beside it');
    if (shots) await row.screenshot({ path: join(shots, `${why.replace(/\W+/g, '-')}.png`) });
    refuse = false;
    await again(v.p).click();
    await v.p.waitForTimeout(1500);
    if (await note.count()) { assert.ok(webkit, 'it did not come'); return 'its square says so'; }
    await row.locator('[data-qr]').waitFor();
    const real = await beside(v.p);
    assert.ok(words.every((n, i) => Math.abs(n - real[i]) <= 1), `the address moved: ${words} with the words, ${real} with the code`);
    return 'the address stands where it stood';
  });
  await qr('the QR square', {});
  if (shots) for (const theme of ['dark', 'light']) await qr(`the QR square tr ${theme}`, { language: 'tr', theme });

  // 5. The script of a part comes, and throws as soon as it is drawn: an error of the window's own, past every boundary for late parts.
  const broken = (on, file = 'GroupTitles') => (p) => p.route(script(file), async (r) => {
    if (!on.now) return r.continue();
    const body = await (await r.fetch()).text(), names = body.match(/export\s*\{([^}]*)\}/)[1].split(',').map((x) => x.trim().split(/\s+as\s+/).pop());
    return r.fulfill({ status: 200, contentType: 'text/javascript', body: `const f=()=>{throw new Error('a mistake in a part')};export{${names.map((n) => `f as ${n}`).join(',')}};` });
  });
  await check('an error nothing caught', async () => {
    const on = { now: true }, v = await open('#/', { before: broken(on) });
    await v.p.evaluate((h) => { location.hash = h; }, chat);
    await v.p.locator('form textarea').first().fill('Half a sentence');
    if (!await v.p.locator('[data-list-view-menu] button').locator('visible=true').count()) await v.p.evaluate(() => { location.hash = '#/agents'; });
    const at = await v.p.evaluate(() => location.hash);
    await titles(v.p);
    const lost = v.p.locator('[data-window-lost]');
    await lost.waitFor();
    await v.p.waitForTimeout(3000);
    assert.equal(v.loads, 1, 'it reloaded by itself');
    assert.ok(v.said.some((e) => e.includes('a mistake in a part')), `the error is not in the console: ${JSON.stringify(v.said)}`);
    on.now = false;
    await lost.getByRole('button').first().click();
    await v.p.locator('.shell').waitFor();
    await v.p.evaluate((h) => { location.hash = h; }, chat);
    await v.p.waitForFunction(() => document.querySelector('form textarea')?.value === 'Half a sentence');
    return at === chat ? 'the open draft came back' : 'the left draft came back';
  });

  await check('an address that fails at every load', async () => {
    const v = await open('#/settings/sign-in', { before: broken({ now: true }, 'ReachProxy') });
    const lost = v.p.locator('[data-window-lost]');
    await lost.waitFor();
    await Promise.all([v.p.waitForEvent('load'), lost.getByRole('button').first().click()]);
    await lost.waitFor();
    await Promise.all([v.p.waitForEvent('load'), v.p.locator('[data-window-home]').click()]);
    await v.p.locator('.shell').waitFor();
    await v.p.waitForTimeout(2000);
    assert.equal(await lost.count(), 0);
    assert.equal(await v.p.evaluate(() => location.hash), '#/home');
    return 'Reload shows it again, Back to Home leads out';
  });

  if (shots) for (const [language, theme] of [['en', 'dark'], ['en', 'light'], ['tr', 'dark'], ['tr', 'light']]) for (const narrow of [false, true]) {
    const size = narrow ? '-phone' : '', dress = async (p) => { if (narrow) await p.setViewportSize({ width: 390, height: 844 }); };
    await check(`pictures ${language} ${theme}${size}`, async () => {
      const [hash, file, go, there] = PARTS['Pause all agents'];
      const off = (p) => p.route(script(file), (r) => r.abort('failed'));
      const v = await open(narrow ? '#/' : hash, { language, theme, before: off });
      if (!narrow) { await go(v.p); assert.equal(await settled(v.p, there, 'picture'), 'says so'); await shot(v.p, `pause-${language}-${theme}`); }
      const n = await open('#/agents', { language, theme, before: broken({ now: true }) });
      await titles(n.p);
      await n.p.locator('[data-window-lost]').waitFor();
      await dress(n.p);
      await shot(n.p, `net-${language}-${theme}${size}`);
    });
  }

  // 4. Last: the hub starts again with another build.
  const [hash, , go, there] = PARTS['Pause all agents'];
  const old = await open(hash);
  // Connected: only a window that comes back asks whether the hub has another build.
  await old.p.locator('main [data-machine-health-row] [data-machine-page]').first().waitFor();
  await stack.stopHub();
  const updated = join(stack.work, 'updated-web');
  nextBuild(web, updated);
  stack.startHub(updated);
  await old.p.locator('[data-updated-notice]').first().waitFor({ timeout: 60000 });
  await check('another build', async () => {
    await old.p.route(script('PauseAgentsDialog'), (r) => r.abort('failed'));
    await go(old.p);
    assert.equal(await settled(old.p, there, 'another build'), 'says so');
    assert.equal(await old.p.locator('[data-part-dialog] [data-part-updated]').count(), 1);
    await stands(old.p, 'another build');
    await shot(old.p, 'another-build');
  });
} finally { await stack.close(); }
if (reds) { console.log(`${reds} red`); process.exitCode = 1; }

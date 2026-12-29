// t-10761: every agent card design fits at 320 px, in English and Turkish, and in forced colours: in the phone's Agents list and in
// the design editor's previews. No fact leaves its card, the rail and the state, permission and confinement words are never cut, and a
// context bar keeps a visible fill where forced colours drop backgrounds. Chromium only (forced colours are emulated through it).
// With apps/web's dependencies installed: PW_DIR=<dir containing node_modules/playwright-core> node scripts/e2e-card-fit.mjs
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { pageSilent, watchNetwork, within } from './e2e-network.mjs';
import { serveBuild } from './vite-server.mjs';

const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const executablePath = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const server = await serveBuild({
  demoRoutes: true, name: 'card-presets',
  source: "import { presets } from '/src/components/cardLayouts.ts'; window.designs = Object.keys(presets);",
});
const base = `http://127.0.0.1:${server.port}/`;
const browser = await pw.chromium.launch({ executablePath, args: ['--no-sandbox'] });
// t-12441: this script loads the window more than a hundred times in one browser, so it meets a dead network process first.
const net = watchNetwork(browser);

// What is wrong with the cards under `root` (each `[data-agent-row]` or `.card-preview`), as short words; empty when they all fit.
function problems(selector) {
  const status = '.card-spine, [data-fact=state] bdi, [data-fact=permissions] bdi, [data-fact=allowed] bdi, [data-fact=confined] bdi, [data-fact=reach] bdi';
  const bad = [];
  for (const card of document.querySelectorAll(selector)) {
    const box = card.getBoundingClientRect();
    if (!box.width) continue;
    const name = card.closest('[data-preset]')?.getAttribute('data-preset') ?? card.getAttribute('data-agent-row') ?? 'preview';
    for (const el of card.querySelectorAll('[data-fact], .card-spine, [data-no-ask], [data-request]')) {
      const r = el.getBoundingClientRect();
      if ((r.width || r.height) && (r.left < box.left - 0.5 || r.right > box.right + 0.5 || r.top < box.top - 0.5 || r.bottom > box.bottom + 0.5)) {
        bad.push(`${name}: ${el.getAttribute('data-fact') ?? el.className} leaves its card`);
      }
    }
    for (const el of card.querySelectorAll(status)) {
      if (el.scrollWidth > el.clientWidth + 1 || el.scrollHeight > el.clientHeight + 1) bad.push(`${name}: "${el.textContent}" is cut`);
    }
    for (const fill of card.querySelectorAll('.context-fill')) {
      if (fill.getBoundingClientRect().width > 0 && getComputedStyle(fill).backgroundColor === getComputedStyle(fill.parentElement).backgroundColor) {
        bad.push(`${name}: its context bar's fill cannot be seen`);
      }
    }
  }
  return bad;
}

try {
  // Read the same list as the editor, from its real module in the same build.
  const list = await browser.newPage();
  await list.goto(base + '__card-presets.html');
  const designs = ['classic', ...await list.evaluate(() => window.designs)];
  await list.close();
  for (const [lang, forced] of [['en', false], ['tr', false], ['en', true]]) {
    const label = `${lang}${forced ? ' forced colours' : ''}`;
    const ctx = await browser.newContext({ viewport: { width: 320, height: 800 }, locale: lang, forcedColors: forced ? 'active' : 'none' });
    // What the page did is kept, and printed with the design it was on if a wait fails.
    const seen = [];
    const note = (line) => { seen.push(`${new Date().toISOString().slice(11, 23)} ${line}`); if (seen.length > 200) seen.shift(); };
    const open = async () => {
      const p = await ctx.newPage();
      p.on('pageerror', (e) => note(`page error: ${e.message}`));
      p.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') note(`console ${m.type()}: ${m.text().slice(0, 300)}`); });
      p.on('framenavigated', (f) => { if (f === p.mainFrame()) note(`navigated: ${f.url()}`); });
      p.on('load', () => note('load'));
      // A page that starts to leave drops its requests with the same ERR_ABORTED (CI run 50942254515: the network process lived).
      p.on('request', (q) => { if (q.isNavigationRequest() && q.frame() === p.mainFrame()) note(`asks for a page: ${q.url()}`); });
      p.on('crash', () => note('the page crashed'));
      p.on('websocket', (w) => w.on('close', () => note(`socket closed: ${w.url().split('?')[0]}`)));
      p.on('requestfailed', (q) => note(`request failed: ${q.url()} ${q.failure()?.errorText ?? ''}`));
      p.on('response', (q) => { if (q.status() >= 400) note(`response ${q.status()}: ${q.url()}`); });
      return p;
    };
    let page = await open();
    await page.goto(`${base}#/agents`);
    // Runs one step on the page. A step that fails after Chromium's network process died in it or in the step before is done again on a new
    // page, and so is one step in a run whose page answers nothing (t-13114); any other failure says what the page did, and stands. A page that answers nothing for a minute has failed too. Every step sets the state it needs
    // (the design, the language, the dialog it opens), so a step done again starts clean.
    const step = (what, run) => net.step(`${label} ${what}`,
      () => within(run(), 60_000, () => { throw new Error(`${label} ${what}: the page did not answer in 60 s`); }), {
        silent: () => pageSilent(page, base),
        again: async () => {
          void page.close().catch(() => {});
          page = await open();
          await page.goto(`${base}#/agents`).catch((e) => note(`goto: ${e.message}`));
        },
        failed: async (ids, anew) => {
          console.log(`${anew ? 'note:' : 'FAIL'} ${label} ${what} (${ids}): the page did this (last ${seen.length} events):\n  ${seen.join('\n  ')}`);
          const body = await within(page.evaluate(() => document.body?.innerText ?? '').catch(() => '?'), 5000, () => 'the page did not answer in 5 s');
          console.log(`  its body: ${JSON.stringify(body.slice(0, 600))}`);
          // Which side went silent: the server, or the page alone.
          const at = Date.now();
          const server = await fetch(base, { signal: AbortSignal.timeout(5000) }).then((a) => `answers ${a.status} in ${Date.now() - at} ms`, (e) => `does not answer: ${e.message}`);
          const other = await within(ctx.newPage().then((q) => q.goto(base)).then((a) => `loads (${a?.status()})`, (e) => `does not load: ${e.message.split('\n')[0]}`), 5000, () => 'does not load in 5 s');
          console.log(`  the server ${server}; a new page beside it ${other}`);
        },
      });
    const failures = [];
    for (const [i, id] of designs.entries()) {
      // t-13114: a new tab every ten designs. One tab reloaded 39 times kept the documents of about 37 loads (109, 340 MB) until Chromium's
      // first big clean-up, which came during the last design and at times cut that load or crashed the tab.
      if (i % 10 === 9) {
        await page.close();
        page = await open();
        await page.goto(`${base}#/agents`);
      }
      const found = await step(`design ${id}`, async () => {
        await page.evaluate(([id, lang]) => {
          localStorage.setItem('fleet.cardThemes.v1', JSON.stringify({ selected: id, custom: [] }));
          localStorage.setItem('ui.language', lang);
        }, [id, lang]);
        note(`design ${id}: reload`);
        await page.reload();
        await page.locator('[data-agent-row]').first().waitFor();
        await page.evaluate(() => document.fonts.ready);
        assert.ok(await page.locator('[data-agent-row]').count() > 3, `${label} ${id}: the Agents list shows the demo agents`);
        return page.evaluate(problems, '[data-agent-row]');
      });
      failures.push(...found.map((p) => `${id}: ${p}`));
      if (shots && ['trace', 'monitor', 'headroom', 'pulse'].includes(id)) await page.screenshot({ path: join(shots, `card-fit-${lang}${forced ? '-forced' : ''}-${id}.png`) });
    }
    assert.deepEqual(failures, [], `${label}: every design fits the Agents list at 320 px`);
    console.log(`ok  ${label}: ${designs.length} designs fit the Agents list at 320 px`);

    // The editor's previews: each design drawn on the sample agent, the gallery scrolling sideways inside the dialog.
    const { editor, cut } = await step('the editor', async () => {
      await page.locator('[data-list-view-menu] button').filter({ visible: true }).first().click();
      await page.locator('[role=menuitem]:is([data-label="Card designs…"], [data-label="Kart tasarımları…"])').click();
      const dialog = page.locator('[role=dialog]').first();
      await dialog.locator('.card-preview').first().waitFor();
      const editor = await dialog.evaluate((d) => {
        const r = d.getBoundingClientRect();
        const gallery = d.querySelector('.card-gallery')?.getBoundingClientRect();
        return { previews: d.querySelectorAll('.card-preview').length, fits: d.scrollWidth <= d.clientWidth + 1 && r.left >= -0.5 && r.right <= innerWidth + 0.5,
          galleryInside: !gallery || gallery.right <= r.right + 0.5 };
      });
      return { editor, cut: await page.evaluate(problems, '[role=dialog] .card-preview') };
    });
    assert.ok(editor.previews > designs.length, `${label}: the editor previews every design (${editor.previews})`);
    assert.ok(editor.fits && editor.galleryInside, `${label}: the editor fits 320 px (${JSON.stringify(editor)})`);
    assert.deepEqual(cut, [], `${label}: every preview fits its card`);
    if (shots) await page.screenshot({ path: join(shots, `card-fit-${lang}${forced ? '-forced' : ''}-editor.png`) });
    console.log(`ok  ${label}: the editor's ${editor.previews} previews fit at 320 px`);
    await ctx.close();
  }
} finally {
  await browser.close();
  await server.close();
}

// t-10761: every agent card design fits at 320 px, in English and Turkish, and in forced colours: in the phone's Agents list and in
// the design editor's previews. No fact leaves its card, the rail and the state, permission and confinement words are never cut, and a
// context bar keeps a visible fill where forced colours drop backgrounds. Chromium only (forced colours are emulated through it).
// With apps/web's dependencies installed: PW_DIR=<dir containing node_modules/playwright-core> node scripts/e2e-card-fit.mjs
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const { createServer } = await import(pathToFileURL(createRequire(join(web, 'package.json')).resolve('vite')).href);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const executablePath = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { host: '127.0.0.1', port: 0, watch: null } });
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/`;
const { presets } = await server.ssrLoadModule('/src/components/cardLayouts.ts');
const designs = ['classic', ...Object.keys(presets)];
const browser = await pw.chromium.launch({ executablePath, args: ['--no-sandbox'] });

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
  for (const [lang, forced] of [['en', false], ['tr', false], ['en', true]]) {
    const label = `${lang}${forced ? ' forced colours' : ''}`;
    const ctx = await browser.newContext({ viewport: { width: 320, height: 800 }, locale: lang, forcedColors: forced ? 'active' : 'none' });
    const page = await ctx.newPage();
    // CI 50873374283 (2026-12-21): once, in Turkish, a reload drew no agent row and the wait timed out, with a navigation still under
    // way; 8 local runs did not repeat it. What the page did is kept, and printed with the design it was on if a wait fails.
    const seen = [];
    const note = (line) => { seen.push(`${new Date().toISOString().slice(11, 23)} ${line}`); if (seen.length > 200) seen.shift(); };
    page.on('pageerror', (e) => note(`page error: ${e.message}`));
    page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') note(`console ${m.type()}: ${m.text().slice(0, 300)}`); });
    page.on('framenavigated', (f) => { if (f === page.mainFrame()) note(`navigated: ${f.url()}`); });
    page.on('load', () => note('load'));
    page.on('requestfailed', (q) => note(`request failed: ${q.url()} ${q.failure()?.errorText ?? ''}`));
    page.on('response', (q) => { if (q.status() >= 400) note(`response ${q.status()}: ${q.url()}`); });
    const waitOrSay = async (locator, what) => {
      try {
        await locator.waitFor();
      } catch (e) {
        console.log(`FAIL ${label} ${what}: the page did this (last ${seen.length} events):\n  ${seen.join('\n  ')}`);
        console.log(`  its body: ${JSON.stringify((await page.evaluate(() => document.body?.innerText ?? '').catch(() => '?')).slice(0, 600))}`);
        throw e;
      }
    };
    await page.goto(`${base}#/agents`);
    const failures = [];
    for (const id of designs) {
      await page.evaluate(([id, lang]) => {
        localStorage.setItem('fleet.cardThemes.v1', JSON.stringify({ selected: id, custom: [] }));
        localStorage.setItem('ui.language', lang);
      }, [id, lang]);
      note(`design ${id}: reload`);
      await page.reload();
      await waitOrSay(page.locator('[data-agent-row]').first(), `design ${id}`);
      await page.evaluate(() => document.fonts.ready);
      assert.ok(await page.locator('[data-agent-row]').count() > 3, `${label} ${id}: the Agents list shows the demo agents`);
      failures.push(...(await page.evaluate(problems, '[data-agent-row]')).map((p) => `${id}: ${p}`));
      if (shots && ['trace', 'monitor', 'headroom', 'pulse'].includes(id)) await page.screenshot({ path: join(shots, `card-fit-${lang}${forced ? '-forced' : ''}-${id}.png`) });
    }
    assert.deepEqual(failures, [], `${label}: every design fits the Agents list at 320 px`);
    console.log(`ok  ${label}: ${designs.length} designs fit the Agents list at 320 px`);

    // The editor's previews: each design drawn on the sample agent, the gallery scrolling sideways inside the dialog.
    await page.locator('[data-card-themes]').filter({ visible: true }).first().click();
    const dialog = page.locator('[role=dialog]').first();
    await waitOrSay(dialog.locator('.card-preview').first(), 'the editor');
    const editor = await dialog.evaluate((d) => {
      const r = d.getBoundingClientRect();
      const gallery = d.querySelector('.card-gallery')?.getBoundingClientRect();
      return { previews: d.querySelectorAll('.card-preview').length, fits: d.scrollWidth <= d.clientWidth + 1 && r.left >= -0.5 && r.right <= innerWidth + 0.5,
        galleryInside: !gallery || gallery.right <= r.right + 0.5 };
    });
    assert.ok(editor.previews > designs.length, `${label}: the editor previews every design (${editor.previews})`);
    assert.ok(editor.fits && editor.galleryInside, `${label}: the editor fits 320 px (${JSON.stringify(editor)})`);
    assert.deepEqual(await page.evaluate(problems, '[role=dialog] .card-preview'), [], `${label}: every preview fits its card`);
    if (shots) await page.screenshot({ path: join(shots, `card-fit-${lang}${forced ? '-forced' : ''}-editor.png`) });
    console.log(`ok  ${label}: the editor's ${editor.previews} previews fit at 320 px`);
    await ctx.close();
  }
} finally {
  await browser.close();
  await server.close();
}

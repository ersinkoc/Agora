// Real-DOM check for the Board's columns (t-4304, UI round 3, R3-11). On 0.3.60 the Board chose four columns from the window's width, so
// at 1280 px with the right sidebar open each column was 134 px: a card's Working chip ran past its card and the Backlog count was cut.
// The columns now follow the board's own width. The window's own demo page (#/demo) is drawn on the Board place at 1000, 1280, 1440 and
// 1920 px, the right sidebar open and closed, dark and light. Checks:
//   1. Every column head, card and chip lies inside its column, and every part of a card inside the card.
//   2. No two columns overlap, and they are one row, each at least 240px or 15rem wide, whichever is larger (ADR-0163: six columns scroll sideways; before, four
//      columns from 54rem, t-4499; t-11729: 20rem; t-16326: 15rem again, as the holder has lines of its own, and an empty column is a strip, folded, that is not measured as one).
//   4. t-11729: the row fades its end only while more columns lie past it, and a folded column's strip shows its name and count.
//   5. t-11729, reachable: a column folds from its head to a strip and the board keeps it folded after a reload, the strip unfolds it, and
//      its edge widens it from the keyboard (End), back to the usual width (Enter). The reachable list's stack has no tasks, so this runs here.
//   3. A holder chip names its agent whole (t-4477: at 1440 px beside the sidebar it showed the avatar and the state alone; t-4499:
//      then "claude · …" and "claude-c…", two holders that could not be told apart).
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-board-fit.mjs
//   E2E_ENGINE=webkit PW_DIR=… node scripts/e2e-board-fit.mjs                      # the desktop app's engine
//   AGORA_SCREENSHOTS=docs/ux/screens PW_DIR=… node scripts/e2e-board-fit.mjs      # also writes board-fit-{1280,1440}-{open,closed}-{dark,light}.png
//
// Runs the web app's own Vite dev server on a free port (no files are added to apps/web).
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { mkdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { launch } from './e2e-engine.mjs';
import { watchNetwork } from './e2e-network.mjs';
import { createServer } from './vite-server.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });

// No file watcher: the pages are only read, and a busy machine's inotify limit would stop the server serving them (t-11729).
const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { port: 0, host: '127.0.0.1', watch: null } });
await server.listen();
const { port } = server.httpServer.address();
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
const failures = [];
const fail = (msg) => { failures.push(msg); console.log(`FAIL ${msg}`); };
const net = watchNetwork(browser);
const tally = { count: () => failures.length, reset: (n) => { failures.length = n; } };
// The Projects place opens a project on its Overview: the columns are its Tasks tab.
const toTasks = async (page) => {
  await page.locator('main [data-project-view="columns"]').first().click({ timeout: 30000 });
  await page.locator('main [data-board-lanes] section').first().waitFor({ timeout: 30000 });
};

// Rectangles in CSS pixels; "inside" allows half a pixel for rounding. Screen-reader-only parts (1 px or less) are skipped.
const MEASURE = () => {
  const r = (e) => e.getBoundingClientRect();
  const shown = (e) => { const b = r(e); return b.width > 1 && b.height > 1 && getComputedStyle(e).visibility !== 'hidden'; };
  const inside = (a, b) => a.left >= b.left - 0.5 && a.right <= b.right + 0.5;
  const name = (e) => (e.textContent ?? '').replace(/\s+/g, ' ').trim().slice(0, 40);
  const lanes = document.querySelector('main [data-board-lanes]');
  const out = { board: lanes ? Math.round(r(lanes.parentElement).width) : 0, columns: 0, rows: 0, narrowest: 0, cards: 0, parts: 0, problems: [] };
  if (!lanes) return out;
  const sections = [...lanes.querySelectorAll(':scope > section')].filter(shown);
  out.columns = new Set(sections.map((s) => Math.round(r(s).left))).size;
  out.rows = new Set(sections.map((s) => Math.round(r(s).top))).size;
  const open = sections.filter((s) => !s.hasAttribute('data-folded'));
  out.narrowest = Math.round(Math.min(...open.map((s) => r(s).width)));
  out.fade = { end: lanes.hasAttribute('data-fade-end'), more: lanes.scrollWidth - lanes.clientWidth - Math.abs(lanes.scrollLeft) > 1 };
  out.strips = sections.filter((s) => s.hasAttribute('data-folded')).map((s) => {
    const strip = s.querySelector('[data-lane-unfold]');
    const label = strip?.getAttribute('title') ?? '';
    return { label, fits: !!strip && inside(r(strip), r(s)) && /\d/.test(strip.textContent ?? '') };
  });
  out.rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  for (let i = 0; i < sections.length; i++) for (let j = i + 1; j < sections.length; j++) {
    const a = r(sections[i]), b = r(sections[j]);
    if (Math.min(a.right, b.right) - Math.max(a.left, b.left) > 0.5 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 0.5) out.problems.push(`columns ${i} and ${j} overlap`);
  }
  for (const section of open) {
    const column = name(section.querySelector('h3') ?? section);
    for (const e of section.querySelectorAll('h3 *, li.kit-card')) {
      if (!shown(e)) continue;
      out.parts += 1;
      if (!inside(r(e), r(section))) out.problems.push(`${column}: "${name(e)}" passes its column by ${Math.round(Math.max(r(section).left - r(e).left, r(e).right - r(section).right))} px`);
    }
    for (const card of section.querySelectorAll('li.kit-card')) {
      if (!shown(card)) continue;
      out.cards += 1;
      // 3. t-4477 (R6-3), t-4499 (R7-1): a holder chip names its agent whole: two holders cut to "claude · …" and "claude-c…" can
      //    not be told apart. The columns wrap two by two before a chip would cut its name. Only the name: the state's ring has a title too,
      //    and while it turns, its box's empty corners count as overflow (t-13513).
      for (const label of card.querySelectorAll('[data-board-holder] b[title]')) {
        out.names = (out.names ?? 0) + 1;
        if (label.scrollWidth > label.clientWidth + 1) out.problems.push(`${column}: the holder chip shows ${Math.round(r(label).width)} of ${label.scrollWidth} px of "${label.title}"`);
      }
      for (const e of card.querySelectorAll('*')) {
        if (!shown(e)) continue;
        out.parts += 1;
        if (!inside(r(e), r(card))) out.problems.push(`${column} / ${name(card.querySelector('button') ?? card)}: "${name(e)}" passes its card by ${Math.round(Math.max(r(card).left - r(e).left, r(e).right - r(card).right))} px`);
      }
    }
  }
  return out;
};

try {
  for (const scheme of ['dark', 'light']) {
    for (const width of [1000, 1280, 1440, 1920]) {
      for (const sidebar of [true, false]) await net.part(`${scheme} ${width} sidebar ${sidebar ? 'open' : 'closed'}`, async () => {
        const ctx = await browser.newContext({ viewport: { width, height: 900 }, colorScheme: scheme });
        const page = await ctx.newPage();
        // The first page is slow on a cold machine: Vite prepares the packages for it.
        await page.goto(`http://127.0.0.1:${port}/#/demo`, { timeout: 90_000 });
        await page.evaluate(() => {
          localStorage.setItem('agora.shell', 'on');
          localStorage.setItem('agora.shell.place', 'board');
          localStorage.removeItem('agora.shell.item');
          localStorage.setItem('agora.attention.mode', 'off');
        });
        await page.reload();
        await toTasks(page);
        const toggle = page.locator('[data-sidebar-switch]');
        if ((await toggle.getAttribute('aria-pressed')) !== String(sidebar)) await toggle.click();
        await page.waitForFunction((want) => document.querySelector('[data-sidebar-switch]')?.getAttribute('aria-pressed') === String(want), sidebar);
        await page.waitForTimeout(800);
        // The shipped UI font (ADR-0024 Amendment B) loads with `swap`: measure only once it is in, not the system font's widths.
        await page.evaluate(() => document.fonts.ready);
        const m = await page.evaluate(MEASURE);
        const where = `${scheme} ${width} sidebar ${sidebar ? 'open' : 'closed'}`;
        console.log(`${where}: board ${m.board} px, ${m.columns} columns, ${m.cards} cards, ${m.parts} parts, ${m.problems.length} problems`);
        if (!m.cards || !m.parts) fail(`${where}: nothing to measure (${JSON.stringify(m)})`);
        if (!m.names) fail(`${where}: no holder's name to measure`);
        if (m.rows !== 1) fail(`${where}: the columns are ${m.rows} rows, not one`);
        if (m.columns > 1 && m.narrowest < Math.max(240, 15 * m.rem) - 0.5) fail(`${where}: a column is ${m.narrowest} px, under the column minimum`);
        if (m.fade.end !== m.fade.more) fail(`${where}: the row's end fade is ${m.fade.end ? 'on' : 'off'} while ${m.fade.more ? 'more' : 'nothing more'} lies past it`);
        for (const strip of m.strips) if (!strip.fits) fail(`${where}: the folded column "${strip.label}" does not show its name and count inside its strip`);
        for (const p of m.problems) fail(`${where}: ${p}`);
        if (shots && (width === 1280 || width === 1440)) await page.screenshot({ path: join(shots, `board-fit-${width}-${sidebar ? 'open' : 'closed'}-${scheme}.png`) });
        await ctx.close();
      }, tally);
    }
  }
  await net.part('reach', async () => {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: 'dark' });
    const page = await ctx.newPage();
    await page.goto(`http://127.0.0.1:${port}/#/demo`);
    await page.evaluate(() => {
      localStorage.setItem('agora.shell', 'on');
      localStorage.setItem('agora.shell.place', 'board');
      localStorage.removeItem('agora.shell.item');
      localStorage.setItem('agora.attention.mode', 'off');
    });
    await page.reload();
    await toTasks(page);
    const backlog = page.locator('main [data-board-lanes] > section[data-column="backlog"]');
    await backlog.locator('[data-lane-fold]').click();
    const strip = backlog.locator('[data-lane-unfold]');
    await strip.waitFor({ timeout: 3000 }).catch(() => {});
    if (!(await strip.count())) fail('reach: Fold does not fold Backlog to its strip');
    await page.reload();
    await toTasks(page);
    if (!(await backlog.getAttribute('data-folded') !== null)) fail('reach: a folded Backlog is not kept after a reload');
    await strip.click().catch(() => fail('reach: the folded Backlog has no strip to unfold it'));
    if ((await backlog.getAttribute('data-folded')) !== null) fail('reach: the strip does not unfold Backlog');
    const edge = backlog.locator('[data-lane-edge]');
    await edge.focus();
    await page.keyboard.press('End');
    const wide = await backlog.evaluate((e) => e.getBoundingClientRect().width);
    const rem = await page.evaluate(() => parseFloat(getComputedStyle(document.documentElement).fontSize) || 16);
    if (Math.abs(wide - 40 * rem) > 1) fail(`reach: End on Backlog's edge makes it ${Math.round(wide)} px, not 40rem`);
    await page.keyboard.press('Enter');
    const usual = await backlog.evaluate((e) => e.style.flex);
    if (usual !== '1 0 15rem') fail(`reach: Enter on Backlog's edge leaves it at "${usual}", not the usual width`);
    console.log('reach: fold, keep, unfold and widen a column');
    await ctx.close();
  }, tally);
} finally {
  await browser.close();
  await server.close();
}
if (failures.length) { console.log(`${failures.length} failed`); process.exit(1); }
console.log('board fit: all ok');

// Real-browser check of the phone as the frame draws it (t-4269, UI round 3, R3-8), on the built demo window on a touch screen.
// Demo data stays at every address, so Needs you and Agents open as they do with a hub:
//   1. The bottom bar is the six places' five (ADR-0024 Amendment C, S7a, t-11055): Home (with the Needs you count), Agents, Projects,
//      Team chat and Machines; they fit the width (none wider than its cell, nothing past the screen) and each takes a finger (44 px),
//      at 360 × 740, 390 × 844 and 844 × 390, in English and Turkish, and in the Large text theme.
//   2. Home starts with every request (the first three, then "Show N more" in place: t-11613), each its card with its first answer (Allow, or Review on a card with something to read,
//      which starts short: t-4419), on the first screen and above the bars at the bottom; there is no bar repeating it and there are no
//      stat tiles. A low disk is one line under the agents, its machine link 44 px.
//   3. Home's header has Settings and More, and every place of the bar has More (t-11613); More (t-4421) keeps what it listed before
//      S7a but Team chat and Machines (Changes, Clipboard, Usage, Office, Settings, then Start, Preview and Lock where offered), each row a
//      finger tall and none cut, with no Search; Changes opens from it and its Back returns to More, and More's to Home; More marks no place of the bar. Needs you
//      (#/needs) is Home with every request as a card, Home marked, no Back. Agents lists the agents and no request. Team chat and
//      Machines are places of the bar, marked and with no Back. An agent's screen has the Clipboard, whose Back returns to the agent.
//   4. Projects' top bar is the project's own (t-16326): the arrow to the list of projects, its name, + where it can be written, and
//      Search, as tall as Agents'. The list, one step back, has the other tabs' bar (t-4501): its title, Search and the theme button.
//      Agents' has one button more, the + that starts an agent.
//   5. Agents' grouping tabs and Board's column tabs each take a finger, 44 px both ways (t-5395).
//   6. Team chat's All messages lists a flow's message to the person and an accepted task's notice among the messages, newest first,
//      none wider than the screen (t-6613, the demo's `?demo-flow-message`), at every size and in both languages.
//   7. The t-11020 walk's small faults (t-11071): at 320 × 640 and 360 × 740, in English and Turkish, every key of the terminal's key
//      bar is on the screen and a finger wide (two rows when one does not fit), and the file browser shows no key hints; at 390 × 844 a card's
//      task number is a finger wide, and with Update machines… offered the Machines intro keeps its width.
//   8. At 320 × 640 and 340 × 740, in both themes, every demo agent's screen keeps its name readable in the top bar (t-12184): the whole
//      name or its first 12 characters, nothing past the screen, every button of the bar a finger (Next is its arrow and count there).
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-phone-frame.mjs
//   AGORA_SCREENSHOTS=docs/ux/screens PW_DIR=… node scripts/e2e-phone-frame.mjs   # also writes phone-frame-{home,needs,agents,more,board,chat,machines}-{dark,light}.png
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from './e2e-engine.mjs';
import { watchNetwork } from './e2e-network.mjs';
import { serveBuild } from './vite-server.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });
const server = await serveBuild({ demoRoutes: true });
const base = `http://127.0.0.1:${server.port}/`;

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const touchTargets = async (buttons, what, minimum = 1) => {
  const measured = await buttons.evaluateAll(items => items.map(el => {
    const { width, height } = el.getBoundingClientRect();
    return { label: el.getAttribute('aria-label') || el.getAttribute('title') || el.textContent?.trim(), width, height };
  }));
  const small = measured.filter(r => r.width < 44 || r.height < 44);
  check(measured.length >= minimum && !small.length, `${what} at least 44 px (${measured.length} targets): ${JSON.stringify(small)}`);
};
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
const net = watchNetwork(browser);
const tally = { count: () => failed, reset: (n) => { failed = n; } };
const open = async (ctx, hash) => {
  const page = await ctx.newPage();
  await page.goto(`${base}${hash}`);
  await page.waitForSelector('.phone__bottom', { timeout: 60000 });
  // The shipped UI font (ADR-0024 Amendment B) loads with `swap`: measure only once it is in, not the system font's widths.
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(600);
  return page;
};
try {
  // t-12457: the visible dot and the text stay small. Measure the button that takes the touch.
  for (const width of [320, 390]) for (const scheme of ['dark', 'light']) {
    const ctx = await browser.newContext({ viewport: { width, height: 844 }, colorScheme: scheme, hasTouch: true, isMobile: true, locale: 'en-US' });
    const page = await ctx.newPage();
    for (const [name, path, selector] of [
      ['safe', '?safe#/demo', '[data-safe-mode="bar"] button'],
      ['machines', '#/machines', '[data-phone-machine-row] .kit-btn:visible'],
      ['settings', '#/gallery/settings', '.kit-seg__item:has-text("Off")'],
    ]) {
      await page.goto(base + path);
      const buttons = page.locator(selector);
      await buttons.first().waitFor();
      await page.evaluate(() => document.fonts.ready);
      await buttons.first().scrollIntoViewIfNeeded();
      const small = await buttons.evaluateAll((items) => items.map(el => el.getBoundingClientRect())
        .filter(r => r.width && (r.width < 43.5 || r.height < 43.5)).map(r => [r.width, r.height]));
      check(!small.length, `${name} ${width} ${scheme} touch targets at least 44 px: ${JSON.stringify(small)}`);
      if (shots) await page.screenshot({ path: join(shots, `targets-${name}-${width}-${scheme}.png`), animations: 'disabled' });
      if (name === 'machines') {
        const row = page.locator('[data-phone-machine-row="laptop"]');
        for (const [action, target] of [
          ['Manage', '.machine-card__actions > a'],
          ['Frame colour', '[data-machine-frame-colour]'],
          ['More', '.machine-phone-row__head > button[aria-haspopup="menu"]'],
        ]) {
          const button = row.locator(target);
          check(await button.count() === 1 && await button.isVisible(), `machines ${width} ${scheme}: ${action} remains directly available`);
          await touchTargets(button, `machines ${width} ${scheme}: ${action}`);
        }
        // The demo has no onStart/onNewTerminal callbacks. e2e-phone checks those real connected actions.
        await touchTargets(buttons, `machines ${width} ${scheme}: all visible row buttons`, 3);
        await row.locator('[data-machine-frame-colour]').tap();
        const palette = page.getByRole('menu');
        await palette.getByRole('menuitemradio').first().waitFor();
        check(await palette.locator('.project-colour__swatch').count() >= 4 && await palette.getByRole('menuitemradio').count() >= 5,
          `machines ${width} ${scheme}: the opened palette offers four colours and a custom colour`);
        // The small swatch is decoration; the surrounding menu row takes the touch.
        await touchTargets(palette.locator('[role^="menuitem"]'), `machines ${width} ${scheme}: opened palette buttons`, 5);
        if (shots) await page.screenshot({ path: join(shots, `targets-machines-palette-${width}-${scheme}.png`), animations: 'disabled' });
        await page.keyboard.press('Escape');
        await palette.waitFor({ state: 'hidden' });
        // The build server has a low-disk warning. Its last words include the free space, also at 200% text.
        const reason = page.locator('[data-phone-machine-row="build"] .machine-phone-row__reason');
        await reason.waitFor();
        const large = await page.addStyleTag({ content: 'html { --text-scale: 2 !important; }' });
        await reason.scrollIntoViewIfNeeded();
        const whole = await reason.evaluate(el => {
          const box = el.getBoundingClientRect();
          return parseFloat(getComputedStyle(el).fontSize) >= 24 && el.scrollWidth <= el.clientWidth + 1 &&
            el.scrollHeight <= el.clientHeight + 1 && box.left >= -1 && box.right <= innerWidth + 1;
        });
        check(whole, `machines ${width} ${scheme}: the whole warning fits at 200% text`);
        if (shots) await page.screenshot({ path: join(shots, `machine-reason-200-${width}-${scheme}.png`), animations: 'disabled' });
        await large.evaluate(el => el.remove());
        // Keep the original swatch-button check too, on the Settings page where those buttons still live.
        await page.goto(base + '#/machines/laptop/settings');
        const swatches = page.locator('.machine-colour__swatch');
        await swatches.first().waitFor();
        await page.evaluate(() => document.fonts.ready);
        await touchTargets(swatches, `machines ${width} ${scheme}: Settings swatch buttons`, 5);
      }
    }
    await ctx.close();
  }
  // t-12411: the last tool must be reachable without scrolling the whole page.
  for (const width of [320, 360, 390]) await net.part(`${width}: the tools`, async () => {
    const ctx = await browser.newContext({ viewport: { width, height: 844 }, isMobile: true, hasTouch: true });
    const page = await ctx.newPage();
    for (const id of ['a1', 'a8']) {
      await page.goto(`${base}#/agent/${id}`);
      const row = page.locator('.phone-tools--compact');
      await row.waitFor();
      await page.evaluate(() => document.fonts.ready);
      // Scroll events arrive on the next frame, after scrollLeft itself changes.
      const scroll = end => row.evaluate((el, end) => {
        el.scrollLeft = end ? el.scrollWidth : 0;
        return new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
      }, end);
      await scroll(false);
      const read = () => row.evaluate(el => {
        const buttons = [...el.querySelectorAll('button')].map(b => b.getBoundingClientRect());
        return { count: buttons.length, first: buttons[0].left, last: buttons.at(-1).right,
          wide: el.scrollWidth > el.clientWidth + 1, start: el.hasAttribute('data-fade-start'), end: el.hasAttribute('data-fade-end'),
          mask: getComputedStyle(el).maskImage !== 'none', taps: buttons.every(b => b.width >= 43.5 && b.height >= 43.5) };
      });
      if (id === 'a1') {
        // The bar holds the request alone; Review and decide opens its card in place, and folding it brings the bar back.
        check(await page.locator('.phone-fold__btn').count() === 0, `${width}: the bar's request has no second copy above`);
        await page.locator('.phone-dock .phone-dock__btn').click();
        const card = page.locator('.phone-asks .phone-req').first();
        await card.waitFor();
        const open = await card.boundingBox();
        check(open && open.x > 0 && Math.abs(width - open.x * 2 - open.width) <= 1 && await page.locator('.phone-dock').count() === 0,
          `${width}: the open request keeps both margins and has the bar's room`);
        await card.locator('.phone-req__open').click();
        await page.locator('.phone-dock').waitFor();
      }
      const before = await read();
      check(before.count === 7 && (width < 390 || !before.wide) && before.taps && before.first >= 0 && before.wide === before.end && before.mask === before.end,
        `${width} ${id}: seven tools, all in view at 390, fade only on overflow ${JSON.stringify(before)}`);
      if (shots && id === 'a1') for (const colorScheme of ['dark', 'light']) {
        await page.emulateMedia({ colorScheme });
        await page.waitForFunction(t => document.documentElement.dataset.theme === t, colorScheme);
        await page.screenshot({ path: join(shots, `phone-tools-${width}-${colorScheme}.png`), animations: 'disabled' });
      }
      await scroll(true);
      const after = await read();
      check(after.last <= width + 0.5 && !after.end && after.start === before.wide && after.mask === after.start,
        `${width} ${id}: last tool in view ${JSON.stringify(after)}`);
    }
    await ctx.close();
  }, tally);
  for (const [w, h] of [[360, 740], [390, 844], [844, 390]]) {
    for (const [lang, choice] of [['en', ''], ['tr', ''], ['en', 'large-text']]) {
      for (const scheme of choice ? ['dark'] : ['dark', 'light']) {
        const tag = `${w}×${h} ${lang}${choice ? ` ${choice}` : ''} ${scheme}`;
        await net.part(tag, async () => {
        const ctx = await browser.newContext({ viewport: { width: w, height: h }, colorScheme: scheme, isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
        // Both tabs can pass their layout checks while a background task throws, even as the tab closes.
        ctx.on('weberror', (event) => check(false, `${tag}: uncaught page error: ${event.error()}`));
        await ctx.addInitScript(([l, c, s, origin]) => {
          // Chromium also runs this on the initial about:blank document, which has no storage.
          if (location.origin !== origin) return;
          localStorage.setItem('ui.language', l);
          localStorage.setItem('agora.attention.mode', 'off');
          if (c) { localStorage.setItem('agora.theme', s); localStorage.setItem('agora.theme.choice.v1', JSON.stringify({ dark: c, light: 'light' })); }
        }, [lang, choice, scheme, new URL(base).origin]);
        const page = await open(ctx, '#/');
        const bar = await page.$eval('.phone__bottom', (nav) => {
          const box = nav.getBoundingClientRect();
          const cells = [...nav.children].map((c) => {
            const el = c.matches('a, button') ? c : c.querySelector('a, button');
            const r = el.getBoundingClientRect();
            const label = el.querySelector('.truncate');
            return { tab: c.getAttribute('data-phone-tab'), w: r.width, h: r.height, inside: r.left >= box.left - 0.5 && r.right <= box.right + 0.5, cut: !!label && label.scrollWidth > label.clientWidth + 1, text: label?.textContent };
          });
          return { cells, wide: nav.scrollWidth > nav.clientWidth + 1, right: box.right, screen: document.documentElement.clientWidth };
        });
        check(bar.cells.map((c) => c.tab).join(',') === 'home,agents,projects,chat,machines', `${tag}: the bar is Home, Agents, Projects, Team chat, Machines (S7a)`);
        check(!bar.wide && bar.right <= bar.screen + 0.5 && bar.cells.every((c) => c.inside), `${tag}: the bar fits the width`);
        check(bar.cells.every((c) => c.w >= 43.5 && c.h >= 43.5), `${tag}: every place takes a finger (${bar.cells.map((c) => `${Math.round(c.w)}×${Math.round(c.h)}`).join(' ')})`);
        const cut = bar.cells.filter((c) => c.cut).map((c) => c.text);
        check(cut.length === 0, `${tag}: no label is cut${cut.length ? ` (${cut.join(', ')})` : ''}`);
        const home = await page.evaluate(() => {
          // t-4419: a request with something to read starts short, with Review (and Deny) and no Allow until it is unfolded.
          const allows = [...document.querySelectorAll('.phone__main .phone-req button')].filter((b) => (b.closest('.phone-req--short') ? /^(Review|İncele)$/ : /^(Allow|İzin ver)$/).test(b.textContent ?? ''));
          const foot = document.querySelector('.phone__foot')?.getBoundingClientRect();
          const a = allows[0]?.getBoundingClientRect();
          const link = document.querySelector('[data-disk-line] a.link')?.getBoundingClientRect();
          return { allows: allows.length, above: !!a && !!foot && a.bottom <= foot.top + 0.5, dock: !!document.querySelector('.phone-dock'), tiles: document.querySelectorAll('.kit-stat').length,
            disk: link ? { w: link.width, h: link.height } : undefined };
        });
        check(home.allows === 1 && !home.dock && home.tiles === 0, `${tag}: Home shows the request once, as its card (its answer ${home.allows}, bar ${home.dock}, tiles ${home.tiles})`);
        check(home.above, `${tag}: the request's answer is on the first screen, above the bars at the bottom`);
        if (home.disk) check(home.disk.w >= 43.5 && home.disk.h >= 43.5, `${tag}: the disk line's machine link takes a finger (${Math.round(home.disk.w)}×${Math.round(home.disk.h)})`);
        if (w === 390 && lang === 'en' && !choice) {
          if (shots) await page.screenshot({ path: join(shots, `phone-frame-home-${scheme}.png`) });
          // The other places are reached through the bar, as a person does.
          const go = async (tab) => { await page.locator(`.phone__bottom [data-phone-tab="${tab}"]`).click(); await page.waitForTimeout(500); return page; };
          // S7a (t-11055): More and Settings are in Home's header, and More leads back to Home; Needs you is Home's list (t-11613).
          const hashOf = (p) => p.evaluate(() => location.hash);
          const currentOf = (p) => p.evaluate(() => document.querySelector('.phone__bottom [aria-current="page"]')?.getAttribute('data-phone-tab'));
          const backHome = async (p) => { await p.locator('.phone__top a[href="#/"]').click(); await p.waitForTimeout(400); return hashOf(p); };
          await page.locator('.phone__top [data-phone-more-link]').click();
          await page.waitForTimeout(500);
          const more = page;
          const m = await more.evaluate(() => {
            const rows = [...document.querySelectorAll('[data-phone-more] [data-more-row]')];
            return { names: rows.map((r) => r.querySelector('b')?.textContent), facts: rows.map((r) => r.querySelector('[data-more-fact]')?.textContent ?? ''),
              short: rows.filter((r) => r.getBoundingClientRect().height < 43.5).length, cut: rows.flatMap((r) => [...r.querySelectorAll('b, [data-more-fact]')]).filter((x) => x.scrollWidth > x.clientWidth + 1).map((x) => x.textContent),
              search: (document.querySelector('[data-phone-more]')?.textContent ?? '').includes('Search'), current: document.querySelector('.phone__bottom [aria-current="page"]')?.getAttribute('data-phone-tab') };
          });
          check(m.names.slice(0, 5).join(',') === 'Changes,Clipboard,Usage,Office,Settings' && !m.search && !m.current, `${tag}: More keeps what it listed before S7a and marks no place (t-11613, N3; ${m.names.join(' | ')}, ${m.current})`);
          check(!!m.facts[0], `${tag}: Changes says its live fact (${m.facts.join(' | ')})`);
          check(m.short === 0 && m.cut.length === 0, `${tag}: every row takes a finger and none is cut${m.cut.length ? ` (${m.cut.join(', ')})` : ''}`);
          if (shots) await more.screenshot({ path: join(shots, `phone-frame-more-${scheme}.png`) });
          await more.locator('[data-phone-more] [data-more-row]').first().click();
          await more.waitForTimeout(400);
          const changes = await hashOf(more);
          await more.locator('.phone__top button.phone-iconbtn').first().click();
          await more.waitForTimeout(400);
          check(changes === '#/changes' && await hashOf(more) === '#/more', `${tag}: Changes opens from More and its Back returns to More (${changes})`);
          check(await backHome(more) === '#/', `${tag}: More's Back returns to Home`);
          await page.locator('.phone__top [data-phone-settings]').click();
          await page.waitForTimeout(500);
          check(await hashOf(page) === '#/device', `${tag}: Settings opens from Home's header`);
          await page.goto(`${base}#/`);
          await page.waitForTimeout(400);
          await page.evaluate(() => { location.hash = '#/needs'; });
          await page.waitForTimeout(500);
          const needs = page;
          const n = await needs.evaluate(() => ({ cards: document.querySelectorAll('[id^="phone-ask-"]').length, current: document.querySelector('.phone__bottom [aria-current="page"]')?.getAttribute('data-phone-tab'), dock: !!document.querySelector('.phone-dock') }));
          const nb = await needs.evaluate(() => ({ title: document.querySelector('.phone__top h1')?.textContent, back: !!document.querySelector('.phone__top a[href="#/"]') }));
          check(n.cards >= 1 && n.current === 'home' && !n.dock && nb.title === 'Home' && !nb.back, `${tag}: Needs you (#/needs) is Home with its requests as cards (${n.cards}, ${nb.title}), Home marked, no Back`);
          if (shots) await needs.screenshot({ path: join(shots, `phone-frame-needs-${scheme}.png`) });
          await page.goto(`${base}#/`);
          await page.waitForTimeout(400);
          for (const [tab, hash] of [['chat', '#/messages'], ['machines', '#/machines']]) {
            const p = await go(tab);
            const back = await p.locator('.phone__top button[aria-label^="Back"], .page-frame__phonebar button[aria-label^="Back"]').count();
            check(await hashOf(p) === hash && await currentOf(p) === tab && back === 0, `${tag}: ${tab} is a place of the bar, marked, with no Back (${await hashOf(p)})`);
            // t-11613: More is one tap away on every place of the bar, in its header.
            check(await p.locator('.phone__top [data-phone-more-link], .page-frame__phonebar [data-phone-more-link]').count() === 1, `${tag}: ${tab} has More in its header`);
            if (shots) await p.screenshot({ path: join(shots, `phone-frame-${tab}-${scheme}.png`) });
          }
          const agents = await go('agents');
          const g = await agents.evaluate(() => ({ cards: document.querySelectorAll('[id^="phone-ask-"]').length, rows: document.querySelectorAll('[data-agent-row]').length, current: document.querySelector('.phone__bottom [aria-current="page"]')?.getAttribute('data-phone-tab') }));
          check(g.cards === 0 && g.rows > 0 && g.current === 'agents', `${tag}: Agents lists ${g.rows} agents and no request, marked in the bar`);
          // t-5395: the grouping tabs (Machine, Project, Agent, State) and Board's column tabs take a finger both ways.
          const tapsOf = (p, sel) => p.evaluate((s) => [...document.querySelectorAll(s)].map((x) => { const r = x.getBoundingClientRect(); return [Math.round(r.width), Math.round(r.height)]; }), sel);
          const groupTabs = await tapsOf(agents, '.agent-list-head__tabs [role="tab"]');
          check(groupTabs.length === 4 && groupTabs.every(([w, h]) => w >= 44 && h >= 44), `${tag}: the grouping tabs take a finger (${groupTabs.map(([w, h]) => `${w}×${h}`).join(' ')})`);
          if (shots) await agents.screenshot({ path: join(shots, `phone-frame-agents-${scheme}.png`) });
          const topOf = (p) => p.evaluate(() => ({ h: Math.round(document.querySelector('.phone__top')?.getBoundingClientRect().height ?? 0),
            buttons: [...document.querySelectorAll('.phone__top button')].map((b) => b.getAttribute('aria-label')) }));
          const agentsTop = await topOf(agents);
          check(await agents.locator('.phone__top [data-phone-more-link]').count() === 1, `${tag}: agents has More in its header`);
          const board = await go('projects');
          check(await board.locator('[data-phone-board] [data-project-view="team"]').count() === 0, `${tag}: the demo without a team source offers no Team view`);
          const b = await topOf(board);
          check(await board.locator('.phone__top [data-phone-more-link]').count() === 1, `${tag}: projects has More in its header`);
          check(agentsTop.buttons[0] === 'Start an agent' && b.buttons.length === 2 && b.buttons[1] === 'Search' && b.h === agentsTop.h,
            `${tag}: a project's top bar has the arrow to the list and Search (${b.buttons.join(' | ')}, ${b.h} px; Agents ${agentsTop.buttons.join(' | ')}, ${agentsTop.h} px)`);
          const list = await open(ctx, '#/projects/*');
          const l = await topOf(list);
          check(l.buttons.join(',') === agentsTop.buttons.slice(1).join(',') && l.h === agentsTop.h && await list.locator('[data-phone-project-list] button').count() > 0,
            `${tag}: the list of projects has the other tabs' bar (${l.buttons.join(' | ')}, ${l.h} px)`);
          await list.close();
          const laneTabs = await tapsOf(board, '.board-lane-tabs [role="tab"]');
          check(laneTabs.length > 0 && laneTabs.every(([w, h]) => w >= 44 && h >= 44), `${tag}: Board's column tabs take a finger (${laneTabs.map(([w, h]) => `${w}×${h}`).join(' ')})`);
          if (shots) await board.screenshot({ path: join(shots, `phone-frame-board-${scheme}.png`) });
          // S7a: Clipboard and Preview sit in an agent's screen; the Clipboard's Back returns to that agent.
          await page.goto(`${base}#/agent/a1`);
          await page.waitForSelector('.phone-tools [data-phone-clipboard]', { timeout: 60000 }).catch(() => {});
          const tools = await page.evaluate(() => [...document.querySelectorAll('.phone-tools [data-phone-clipboard], .phone-tools [data-phone-preview]')].map((b) => { const r = b.getBoundingClientRect(); return [b.getAttribute('aria-label'), Math.round(r.width), Math.round(r.height)]; }));
          check(tools.length >= 1 && tools[0][0] === 'Clipboard' && tools.every(([, w, h]) => w >= 44 && h >= 44), `${tag}: an agent's screen has the Clipboard (and Preview where offered), a finger wide (${tools.map((x) => x.join(' ')).join(', ')})`);
          const preview = '.phone-tools [data-phone-preview]';
          check(await page.locator(preview + '[aria-label*="5173"] .ide-iconbtn__dot').count() === 1,
            `${tag}: the Preview button marks this agent's new suggestion and names the port`);
          if (shots) await page.screenshot({ path: join(shots, `phone-preview-${scheme}.png`) });
          const other = await ctx.newPage();
          await other.goto(base + '#/agent/a2');
          await other.waitForSelector(preview);
          check(await other.locator(preview).getAttribute('aria-label') === 'Preview' && await other.locator(preview + ' .ide-iconbtn__dot').count() === 0,
            `${tag}: another agent has a plain Preview button`);
          await other.close();
          if (tools.length) {
            await page.locator('.phone-tools [data-phone-clipboard]').click();
            await page.waitForTimeout(400);
            const clip = await hashOf(page);
            await page.locator('.phone__top button.phone-iconbtn').first().click();
            await page.waitForTimeout(400);
            check(clip === '#/clipboard' && await hashOf(page) === '#/agent/a1', `${tag}: the Clipboard opens from the agent and its Back returns there (${clip})`);
          }
        }
  // t-6613: All messages lists a flow's message to the person and an accepted task's notice among the messages, newest first, as
  // the window's side panel does, and no row is wider than the screen, at every size and in both languages.
  const mail = await ctx.newPage();
  await mail.goto(`${base}?demo-flow-message#/messages/all`);
  await mail.waitForSelector('.chat-mailbox [data-notice-id]', { timeout: 60000 }).catch(() => {});
  const nr = await mail.evaluate(() => {
    const list = document.querySelector('.chat-mailbox__list');
    const kids = list ? [...list.children].filter((c) => !c.matches('[aria-hidden="true"]')) : [];
    return { order: kids.map((c) => c.querySelector('[data-notice-id]')?.getAttribute('data-notice-id') ?? 'message'),
      wide: kids.filter((c) => c.getBoundingClientRect().right > innerWidth + 0.5).length, scrolls: (list?.scrollWidth ?? 0) > (list?.clientWidth ?? 0) + 1 };
  });
  check(nr.order[0] === 'flow-demo' && nr.order.at(-1) === 'personal-demo' && nr.order.filter((x) => x === 'message').length >= 1 && nr.wide === 0 && !nr.scrolls,
    `${tag}: All messages lists the flow's message and the accepted task among the messages, newest first, none wider than the screen (${nr.order.join(' ')})`);
  await mail.close();
        await ctx.close();
        }, tally);
      }
    }
  }
  // t-11071 (the t-11020 phone walk's small faults), on an emulated touch screen.
  for (const [w, h] of [[320, 640], [360, 740]]) {
    for (const lang of ['en', 'tr']) {
      const tag = `${w}×${h} ${lang}`;
      await net.part(tag, async () => {
      const ctx = await browser.newContext({ viewport: { width: w, height: h }, colorScheme: 'dark', isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
      ctx.on('weberror', (event) => check(false, `${tag}: uncaught page error: ${event.error()}`));
      await ctx.addInitScript(([l, origin]) => { if (location.origin !== origin) return; localStorage.setItem('ui.language', l); localStorage.setItem('agora.attention.mode', 'off'); }, [lang, new URL(base).origin]);
      const page = await ctx.newPage();
      await page.goto(`${base}#/agent/a1`);
      await page.waitForSelector('.key-bar', { timeout: 60000 });
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(400);
      // Every key of the terminal's key bar is on the screen and a finger wide: when one row does not fit, it takes two rather than scroll Paste
      // past the edge.
      const bar = await page.$eval('.key-bar', (b) => ({ scrolls: b.scrollWidth > b.clientWidth + 1, screen: document.documentElement.clientWidth,
        keys: [...b.querySelectorAll('button')].map((k) => { const r = k.getBoundingClientRect(); return { name: k.getAttribute('aria-label') ?? k.textContent, l: r.left, r: r.right, w: r.width, h: r.height }; }) }));
      const off = bar.keys.filter((k) => k.l < -0.5 || k.r > bar.screen + 0.5).map((k) => k.name);
      const small = bar.keys.filter((k) => k.w < 43.5 || k.h < 43.5).map((k) => `${k.name} ${Math.round(k.w)}×${Math.round(k.h)}`);
      check(!bar.scrolls && off.length === 0 && small.length === 0 && bar.keys.length >= 7,
        `${tag}: every key of the key bar is on the screen and takes a finger${off.length ? ` (off: ${off.join(', ')})` : ''}${small.length ? ` (small: ${small.join(', ')})` : ''}`);
      if (shots && w === 320 && lang === 'en') await page.screenshot({ path: join(shots, 'phone-keybar-320-dark.png') });
      // The file browser's key hints (/ and Ctrl F) are for a keyboard; a touch screen does not show them.
      await page.locator('.phone__main button[aria-label="Files"], .phone__main button[aria-label="Dosyalar"]').first().click();
      await page.waitForTimeout(800);
      const hints = await page.evaluate(() => [...document.querySelectorAll('.ide-kbd')].filter((k) => k.getClientRects().length > 0).map((k) => k.textContent));
      check(hints.length === 0, `${tag}: the file browser shows no key hints on a touch screen${hints.length ? ` (${hints.join(', ')})` : ''}`);
      await ctx.close();
      }, tally);
    }
  }
  // t-12184: at 320 and 340 px, in both themes, every demo agent's screen keeps the agent's name readable in its top bar (the whole
  // name, or at least its first 12 characters' width), nothing past the screen, and Back, Next, the quota and the menu a finger each:
  // under 360 px Next is its arrow and count.
  for (const [w, h] of [[320, 640], [340, 740]]) {
    for (const scheme of ['dark', 'light']) {
      const tag = `${w}×${h} ${scheme}`;
      await net.part(tag, async () => {
      const ctx = await browser.newContext({ viewport: { width: w, height: h }, colorScheme: scheme, isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
      ctx.on('weberror', (event) => check(false, `${tag}: uncaught page error: ${event.error()}`));
      await ctx.addInitScript((origin) => { if (location.origin !== origin) return; localStorage.setItem('ui.language', 'en'); localStorage.setItem('agora.attention.mode', 'off'); }, new URL(base).origin);
      const page = await ctx.newPage();
      for (const id of ['a1', 'a2', 'a3', 'a4', 'a5', 'a6', 'a7', 'a8', 'a9']) {
        await page.goto(`${base}#/agent/${id}`);
        await page.waitForSelector('.phone__top .phone-title', { timeout: 60000 });
        await page.evaluate(() => document.fonts.ready);
        await page.waitForTimeout(300);
        const m = await page.evaluate(() => {
          const title = document.querySelector('.phone__top .phone-title');
          const text = title?.textContent ?? '';
          const style = getComputedStyle(title);
          const probe = document.createElement('span');
          probe.style.cssText = 'position:absolute;visibility:hidden;white-space:nowrap';
          probe.style.font = style.font;
          probe.style.letterSpacing = style.letterSpacing;
          probe.textContent = [...text].slice(0, 12).join('');
          document.body.append(probe);
          const need = probe.getBoundingClientRect().width;
          probe.remove();
          const top = document.querySelector('.phone__top');
          const right = Math.max(...[...top.querySelectorAll('*')].map((e) => e.getBoundingClientRect().right));
          const small = [...top.querySelectorAll('.phone-iconbtn, .phone-next, [aria-haspopup]')].filter((b) => b.getClientRects().length > 0)
            .map((b) => b.getBoundingClientRect()).filter((r) => r.width < 43.5 || r.height < 43.5).length;
          return { text, shown: title.clientWidth, whole: title.scrollWidth, need, right, screen: document.documentElement.clientWidth, small };
        });
        const readable = m.shown + 0.5 >= m.whole || m.shown + 0.5 >= m.need;
        check(readable && m.right <= m.screen + 0.5 && m.small === 0,
          `${tag} ${id}: the name "${m.text}" is readable in the top bar (${m.shown} of ${m.whole} px; 12 characters take ${Math.round(m.need)}), nothing past the screen (${Math.round(m.right)} of ${m.screen}), every button a finger${m.small ? ` (${m.small} small)` : ''}`);
      }
      await ctx.close();
      }, tally);
    }
  }
  // S7b (t-11055): a project's tabs are the window's one row. Opened by the window's address, the tab it names is current and in
  // sight; every tab takes a finger; Overview and Changes are phone layouts that never scroll sideways, at 390 and 320, in Turkish
  // (the longest words) and both themes.
  for (const [w, h] of [[390, 844], [320, 640]]) {
    for (const scheme of ['light', 'dark']) {
      const tag = `${w}×${h} tr ${scheme}`;
      await net.part(tag, async () => {
      const ctx = await browser.newContext({ viewport: { width: w, height: h }, colorScheme: scheme, isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
      ctx.on('weberror', (event) => check(false, `${tag}: uncaught page error: ${event.error()}`));
      await ctx.addInitScript((origin) => { if (location.origin !== origin) return; localStorage.setItem('ui.language', 'tr'); localStorage.setItem('agora.attention.mode', 'off'); }, new URL(base).origin);
      for (const [view, hash] of [['overview', '#/projects/demo-login'], ['changes', '#/projects/demo-login/changes'], ['columns', '#/board']]) {
        const page = await open(ctx, hash);
        await page.locator(`[data-phone-board] [data-project-view="${view}"][aria-current="page"]`).waitFor({ timeout: 10000 }).catch(() => {});
        const m = await page.evaluate(() => {
          const row = document.querySelector('[data-phone-board] nav.kit-tabs');
          const box = row?.getBoundingClientRect();
          const tabs = [...(row?.querySelectorAll('[data-project-view]') ?? [])].map((a) => { const r = a.getBoundingClientRect(); return { id: a.getAttribute('data-project-view'), w: r.width, h: r.height, l: r.left, r: r.right, on: a.getAttribute('aria-current') === 'page' }; });
          const pageEl = document.querySelector('[data-phone-board] .phone-board__page');
          return { tabs, left: box?.left ?? 0, right: box?.right ?? 0, fade: !!row?.hasAttribute('data-fade-end') || !!row?.hasAttribute('data-fade-start'),
            scrolls: row ? row.scrollWidth > row.clientWidth + 1 : false, pageWide: document.documentElement.scrollWidth > innerWidth + 0.5,
            bodyWide: pageEl ? pageEl.scrollWidth > pageEl.clientWidth + 1 : false, menu: !!document.querySelector('[data-phone-board] [aria-haspopup]:not([data-phone-board-show], [data-task-id] *)') };
        });
        const on = m.tabs.find((x) => x.on);
        const small = m.tabs.filter((x) => x.w < 43.5 || x.h < 43.5).map((x) => `${x.id} ${Math.round(x.w)}×${Math.round(x.h)}`);
        check(on?.id === view && on.l >= m.left - 0.5 && on.r <= m.right + 0.5, `${tag} ${hash}: ${view} is the current tab and in sight`);
        check(small.length === 0 && m.tabs.length >= 4 && !m.menu, `${tag} ${hash}: ${m.tabs.length} tabs, each a finger, none in a menu${small.length ? ` (small: ${small.join(', ')})` : ''}`);
        check(!m.scrolls || m.fade, `${tag} ${hash}: a row that scrolls shows its fade`);
        check(!m.pageWide && !m.bodyWide, `${tag} ${hash}: nothing scrolls sideways`);
        // t-11858 (S7b's N2): under the project's underlined tab row, Tasks' column tabs are filled chips, not a second underlined row:
        // no tab underlines, the chosen one is filled, and each still takes a finger.
        if (view === 'columns') {
          const lanes = await page.evaluate(() => [...document.querySelectorAll('[data-phone-board] .board-lane-tabs [role="tab"]')].map((b) => {
            const s = getComputedStyle(b); const chip = getComputedStyle(b, '::before'); const r = b.getBoundingClientRect();
            return { on: b.getAttribute('aria-selected') === 'true', line: parseFloat(s.borderBottomWidth) > 0 && s.borderBottomColor !== 'rgba(0, 0, 0, 0)',
              filled: chip.content !== 'none' && chip.backgroundColor !== 'rgba(0, 0, 0, 0)', round: parseFloat(chip.borderTopLeftRadius) >= 12, h: r.height };
          }));
          const chosen = lanes.find((x) => x.on);
          check(lanes.length >= 2 && lanes.every((x) => !x.line && x.round && x.h >= 43.5) && !!chosen?.filled && lanes.filter((x) => x.filled).length === 1,
            `${tag} ${hash}: the column tabs are chips (no underline, round, the chosen one filled, each a finger) under the project's tabs`);
        }
        if (shots) await page.screenshot({ path: join(shots, `phone-project-${view}-${w}-tr-${scheme}.png`) });
        await page.close();
      }
      // S7c (t-11055): a machine has the window's tabs too (Overview, Updates, Permissions, Settings last), each a finger, the named one
      // current and in sight, its state over them, and nothing scrolls sideways.
      for (const [part, hash] of [['overview', '#/machines/laptop'], ['updates', '#/machines/laptop/updates'], ['settings', '#/machines/laptop/settings']]) {
        const page = await open(ctx, hash);
        await page.locator(`[data-machine-part="${part}"][aria-current="page"]`).waitFor({ timeout: 10000 }).catch(() => {});
        const m = await page.evaluate(() => {
          const row = document.querySelector('nav.kit-tabs');
          const box = row?.getBoundingClientRect();
          const tabs = [...(row?.querySelectorAll('[data-machine-part]') ?? [])].map((a) => { const r = a.getBoundingClientRect(); return { id: a.getAttribute('data-machine-part'), w: r.width, h: r.height, l: r.left, r: r.right, on: a.getAttribute('aria-current') === 'page' }; });
          return { tabs, left: box?.left ?? 0, right: box?.right ?? 0, head: !!document.querySelector('[data-machine-head]'), scrolls: row ? row.scrollWidth > row.clientWidth + 1 : false,
            fade: !!row?.hasAttribute('data-fade-end') || !!row?.hasAttribute('data-fade-start'), wide: document.documentElement.scrollWidth > innerWidth + 0.5 };
        });
        const on = m.tabs.find((x) => x.on);
        const small = m.tabs.filter((x) => x.w < 43.5 || x.h < 43.5).map((x) => `${x.id} ${Math.round(x.w)}×${Math.round(x.h)}`);
        check(on?.id === part && on.l >= m.left - 0.5 && on.r <= m.right + 0.5, `${tag} ${hash}: ${part} is the current tab and in sight`);
        check(m.tabs.map((x) => x.id).join() === 'overview,updates,permissions,settings' && small.length === 0, `${tag} ${hash}: the four tabs, each a finger${small.length ? ` (small: ${small.join(', ')})` : ''}`);
        check(m.head && (!m.scrolls || m.fade) && !m.wide, `${tag} ${hash}: its state is over the tabs, a row that scrolls fades, nothing scrolls sideways`);
        if (shots) await page.screenshot({ path: join(shots, `phone-machine-${part}-${w}-tr-${scheme}.png`) });
        await page.close();
      }
      await ctx.close();
      }, tally);
    }
  }
  // t-12865: the window's font may arrive after the row was scrolled to its current tab (`swap`); the tabs then grow, and the current one
  // stayed cut at the edge. The font is held back until the tab is drawn, so no engine's timing decides. A row the person scrolled
  // meanwhile stays where they left it.
  // A system fallback can be wider than Inter (WebKit on Linux CI). Use the same two Turkish subsets at
  // a smaller size as the fallback. The real fonts still load through the window's own swap and network requests.
  const fallback = ['latin', 'latin-ext'].map((subset) => {
    const data = readFileSync(join(web, 'src/design/fonts', `inter-${subset}.woff2`)).toString('base64');
    return `@font-face { font-family: narrow-${subset}; font-weight: 100 900; size-adjust: 90%; src: url(data:font/woff2;base64,${data}); }`;
  }).join('') + `nav.kit-tabs, nav.kit-tabs * { font-family: 'Inter Variable', narrow-latin, narrow-latin-ext; }`;
  for (const [w, hash] of [[390, '#/projects/demo-login/changes'], [320, '#/projects/demo-login/changes'], [320, '#/machines/laptop/settings']]) {
    const tag = `${w} tr ${hash}, the font late`;
    await net.part(tag, async () => {
      for (const scrolled of [false, true]) {
        const ctx = await browser.newContext({ viewport: { width: w, height: 740 }, colorScheme: 'dark', isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
        ctx.on('weberror', (event) => check(false, `${tag}: uncaught page error: ${event.error()}`));
        await ctx.addInitScript((origin) => { if (location.origin !== origin) return; localStorage.setItem('ui.language', 'tr'); localStorage.setItem('agora.attention.mode', 'off'); }, new URL(base).origin);
        const page = await ctx.newPage();
        await page.route(base, async (route) => {
          const response = await route.fetch();
          await route.fulfill({ response, body: (await response.text()).replace('</head>', `<style>${fallback}</style></head>`) });
        });
        let release;
        const held = new Promise((done) => { release = done; });
        await page.route(/\.woff2/, async (route) => { await held; await route.continue().catch(() => {}); });
        await page.goto(`${base}${hash}`, { waitUntil: 'commit' });
        await page.waitForSelector('nav.kit-tabs [aria-current="page"]', { timeout: 60000 });
        const read = () => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(() => {
          const row = document.querySelector('nav.kit-tabs');
          const box = row.getBoundingClientRect(), tab = row.querySelector('[aria-current="page"]').getBoundingClientRect();
          done({ seen: tab.left >= box.left - 0.5 && tab.right <= box.right + 0.5, at: Math.round(row.scrollLeft), wide: row.scrollWidth });
        }))));
        if (scrolled) await page.evaluate(() => { document.querySelector('nav.kit-tabs').scrollLeft = 0; });
        const before = await read();
        release();
        await page.waitForFunction((was) => document.fonts.status === 'loaded' && document.querySelector('nav.kit-tabs').scrollWidth !== was, before.wide, { timeout: 10000 }).catch(() => {});
        const after = await read();
        const said = `${JSON.stringify(before)} → ${JSON.stringify(after)}`;
        check(after.wide > before.wide, `${tag}: the tabs grow with it, so the next check says something (${said})`);
        if (scrolled) check(before.at === 0 && after.at === 0, `${tag}: a row the person scrolled stays where they left it (${said})`);
        else check(before.seen && after.seen, `${tag}: the current tab stays in sight (${said})`);
        await ctx.close();
      }
    }, tally);
  }
  await net.part('390×844', async () => {
    const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, colorScheme: 'dark', isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
    ctx.on('weberror', (event) => check(false, `390×844: uncaught page error: ${event.error()}`));
    await ctx.addInitScript((origin) => { if (location.origin !== origin) return; localStorage.setItem('ui.language', 'en'); localStorage.setItem('agora.attention.mode', 'off'); }, new URL(base).origin);
    // A board card's task number copies it: on a touch screen it takes a finger both ways, not only in height.
    const board = await open(ctx, '#/board');
    const numbers = await board.$$eval('[data-task-number]', (els) => els.map((e) => { const r = e.getBoundingClientRect(); return [Math.round(r.width), Math.round(r.height)]; }));
    check(numbers.length > 0 && numbers.every(([nw, nh]) => nw >= 44 && nh >= 44), `390×844: a card's task number takes a finger (${numbers.map(([nw, nh]) => `${nw}×${nh}`).join(' ')})`);
    await board.close();
    // With Update machines… offered, the same intro stays readable in the compact list's native summary (`?demo-update`).
    const machines = await ctx.newPage();
    await machines.goto(`${base}?demo-update#/machines`);
    await machines.waitForSelector('.machines__head', { timeout: 60000 });
    await machines.waitForTimeout(600);
    check(await machines.getByRole('button', { name: 'Update machines…', exact: true }).isVisible(), '390×844: Update machines… is offered with the compact list');
    const summary = machines.locator('.machine-phone-summary');
    await summary.locator('summary').tap();
    const explanation = summary.locator(':scope > div > p');
    await explanation.waitFor();
    await machines.evaluate(() => document.fonts.ready);
    const intro = await explanation.evaluate(p => ({ w: p.getBoundingClientRect().width, lines: Math.round(p.getBoundingClientRect().height / parseFloat(getComputedStyle(p).lineHeight)), text: p.textContent }));
    check(intro.text.includes('Agents keep running') && intro.w >= 250 && intro.lines <= 4, `390×844: the Machines intro keeps its width when Update machines… is offered (${Math.round(intro.w)} px, ${intro.lines} lines)`);
    if (shots) await machines.screenshot({ path: join(shots, 'phone-machines-update-dark.png') });
    await ctx.close();
  }, tally);
} finally {
  await browser.close();
  await server.close();
}
console.log(failed ? `${failed} failed` : 'all ok');
process.exit(failed ? 1 : 0);

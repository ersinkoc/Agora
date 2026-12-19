// Real-browser check of the phone as the frame draws it (t-4269, UI round 3, R3-8), on the demo window on a touch screen (the web app's own
// Vite dev server, which keeps the demo data at every address, so Needs you and Agents open as they do with a hub):
//   1. The bottom bar is Home, Needs you (with its count), Agents, Board and More; its five places fit the width (none wider than its
//      cell, nothing past the screen) and each takes a finger (44 px), at 360 × 740, 390 × 844 and 844 × 390, in English and Turkish, and
//      in the Large text theme.
//   2. Home starts with the first request once, as its card with its first answer (Allow, or Review on a card with something to read,
//      which starts short: t-4419), on the first screen and above the bars at the bottom; there is no bar repeating it and there are no
//      stat tiles. A low disk is one line under the agents, its machine link 44 px.
//   3. Needs you lists every request as a card; Agents lists the agents and no request; More (t-4421) is a page of the frame's places in
//      the icon bar's order (Team chat, Changes, Usage, Machines, Office, Settings), each row a finger tall and none cut, with no
//      Search; Team chat opens from it and its Back returns to More.
//   4. Board's top bar is the other tabs' bar (t-4501): its title, Search and the theme button, no Back, as tall as Agents'.
//      Agents' has one button more, the + that starts an agent.
//   5. Agents' grouping tabs and Board's column tabs each take a finger, 44 px both ways (t-5395).
//   6. Team chat's All messages lists a flow's message to the person and an accepted task's notice among the messages, newest first,
//      none wider than the screen (t-6613, the demo's `?demo-flow-message`), at every size and in both languages.
//   7. The t-11020 walk's small faults (t-11071): at 320 × 640 and 360 × 740, in English and Turkish, every key of the terminal's key
//      bar is on the screen and a finger wide (two rows when one does not fit), and the file browser shows no key hints; at 390 × 844 a card's
//      task number is a finger wide, and with Update machines… offered the Machines intro keeps its width.
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-phone-frame.mjs
//   AGORA_SCREENSHOTS=docs/ux/screens PW_DIR=… node scripts/e2e-phone-frame.mjs   # also writes phone-frame-{home,needs,agents,more,board}-{dark,light}.png
import { createRequire } from 'node:module';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { launch } from './e2e-engine.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const { createServer } = await import(pathToFileURL(createRequire(join(web, 'package.json')).resolve('vite')).href);
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';
if (shots) mkdirSync(shots, { recursive: true });
const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { port: 0, host: '127.0.0.1', watch: null } });
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/`;

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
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
  for (const [w, h] of [[360, 740], [390, 844], [844, 390]]) {
    for (const [lang, choice] of [['en', ''], ['tr', ''], ['en', 'large-text']]) {
      for (const scheme of choice ? ['dark'] : ['dark', 'light']) {
        const tag = `${w}×${h} ${lang}${choice ? ` ${choice}` : ''} ${scheme}`;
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
        check(bar.cells.map((c) => c.tab).join(',') === 'home,needs,agents,board,more', `${tag}: the bar is Home, Needs you, Agents, Board, More`);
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
            more: !!document.querySelector('a.phone-more[href="#/needs"]'), disk: link ? { w: link.width, h: link.height } : undefined };
        });
        check(home.allows === 1 && !home.dock && home.tiles === 0, `${tag}: Home shows the request once, as its card (its answer ${home.allows}, bar ${home.dock}, tiles ${home.tiles})`);
        check(home.above, `${tag}: the request's answer is on the first screen, above the bars at the bottom`);
        if (home.disk) check(home.disk.w >= 43.5 && home.disk.h >= 43.5, `${tag}: the disk line's machine link takes a finger (${Math.round(home.disk.w)}×${Math.round(home.disk.h)})`);
        if (w === 390 && lang === 'en' && !choice) {
          if (shots) await page.screenshot({ path: join(shots, `phone-frame-home-${scheme}.png`) });
          // The other places are reached through the bar, as a person does.
          const go = async (tab) => { await page.locator(`.phone__bottom [data-phone-tab="${tab}"]`).click(); await page.waitForTimeout(500); return page; };
          const more = await go('more');
          const m = await more.evaluate(() => {
            const rows = [...document.querySelectorAll('[data-phone-more] [data-more-row]')];
            return { names: rows.map((r) => r.querySelector('b')?.textContent), facts: rows.map((r) => r.querySelector('[data-more-fact]')?.textContent ?? ''),
              short: rows.filter((r) => r.getBoundingClientRect().height < 43.5).length, cut: rows.flatMap((r) => [...r.querySelectorAll('b, [data-more-fact]')]).filter((x) => x.scrollWidth > x.clientWidth + 1).map((x) => x.textContent),
              search: (document.querySelector('[data-phone-more]')?.textContent ?? '').includes('Search'), current: document.querySelector('.phone__bottom [aria-current="page"]')?.getAttribute('data-phone-tab') };
          });
          check(m.names.slice(0, 7).join(',') === 'Team chat,Changes,Clipboard,Usage,Machines,Office,Settings' && !m.search && m.current === 'more', `${tag}: More is a page of the frame's places, marked in the bar (${m.names.join(' | ')})`);
          check(!!m.facts[0] && !!m.facts[1] && !!m.facts[3], `${tag}: Team chat, Changes and Machines say their live facts (${m.facts.join(' | ')})`);
          check(m.short === 0 && m.cut.length === 0, `${tag}: every row takes a finger and none is cut${m.cut.length ? ` (${m.cut.join(', ')})` : ''}`);
          if (shots) await more.screenshot({ path: join(shots, `phone-frame-more-${scheme}.png`) });
          await more.locator('[data-phone-more] [data-more-row]').first().click();
          await more.waitForTimeout(400);
          const chat = await more.evaluate(() => location.hash);
          await more.locator('.phone__top button.phone-iconbtn').first().click();
          await more.waitForTimeout(400);
          check(chat === '#/messages' && await more.evaluate(() => location.hash) === '#/more', `${tag}: Team chat opens from More and its Back returns to More (${chat})`);
          const needs = await go('needs');
          const n = await needs.evaluate(() => ({ cards: document.querySelectorAll('[id^="phone-ask-"]').length, current: document.querySelector('.phone__bottom [aria-current="page"]')?.getAttribute('data-phone-tab'), dock: !!document.querySelector('.phone-dock') }));
          check(n.cards >= 1 && n.current === 'needs' && !n.dock, `${tag}: Needs you lists its requests as cards (${n.cards}), marked in the bar`);
          if (shots) await needs.screenshot({ path: join(shots, `phone-frame-needs-${scheme}.png`) });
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
          const board = await go('board');
          check(await board.locator('[data-phone-board] [data-project-view="team"]').count() === 0, `${tag}: the demo without a team source offers no Team view`);
          const b = await topOf(board);
          check(agentsTop.buttons[0] === 'Start an agent' && b.buttons.join(',') === agentsTop.buttons.slice(1).join(',') && b.buttons.includes('Search') && b.h === agentsTop.h,
            `${tag}: Board's top bar is the other tabs' bar (${b.buttons.join(' | ')}, ${b.h} px; Agents ${agentsTop.buttons.join(' | ')}, ${agentsTop.h} px)`);
          const laneTabs = await tapsOf(board, '.board-lane-tabs [role="tab"]');
          check(laneTabs.length > 0 && laneTabs.every(([w, h]) => w >= 44 && h >= 44), `${tag}: Board's column tabs take a finger (${laneTabs.map(([w, h]) => `${w}×${h}`).join(' ')})`);
          if (shots) await board.screenshot({ path: join(shots, `phone-frame-board-${scheme}.png`) });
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
      }
    }
  }
  // t-11071 (the t-11020 phone walk's small faults), on an emulated touch screen.
  for (const [w, h] of [[320, 640], [360, 740]]) {
    for (const lang of ['en', 'tr']) {
      const tag = `${w}×${h} ${lang}`;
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
    }
  }
  {
    const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, colorScheme: 'dark', isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
    ctx.on('weberror', (event) => check(false, `390×844: uncaught page error: ${event.error()}`));
    await ctx.addInitScript((origin) => { if (location.origin !== origin) return; localStorage.setItem('ui.language', 'en'); localStorage.setItem('agora.attention.mode', 'off'); }, new URL(base).origin);
    // A board card's task number copies it: on a touch screen it takes a finger both ways, not only in height.
    const board = await open(ctx, '#/board');
    const numbers = await board.$$eval('[data-task-number]', (els) => els.map((e) => { const r = e.getBoundingClientRect(); return [Math.round(r.width), Math.round(r.height)]; }));
    check(numbers.length > 0 && numbers.every(([nw, nh]) => nw >= 44 && nh >= 44), `390×844: a card's task number takes a finger (${numbers.map(([nw, nh]) => `${nw}×${nh}`).join(' ')})`);
    await board.close();
    // With Update machines… offered, the Machines intro keeps a readable width; the buttons wrap under it (`?demo-update`).
    const machines = await ctx.newPage();
    await machines.goto(`${base}?demo-update#/machines`);
    await machines.waitForSelector('.machines__head', { timeout: 60000 });
    await machines.waitForTimeout(600);
    const intro = await machines.$eval('.machines__head > p', (p) => ({ w: p.getBoundingClientRect().width, lines: Math.round(p.getBoundingClientRect().height / parseFloat(getComputedStyle(p).lineHeight)) }));
    check(intro.w >= 250 && intro.lines <= 4, `390×844: the Machines intro keeps its width beside Update machines… (${Math.round(intro.w)} px, ${intro.lines} lines)`);
    if (shots) await machines.screenshot({ path: join(shots, 'phone-machines-update-dark.png') });
    await ctx.close();
  }
} finally {
  await browser.close();
  await server.close();
}
console.log(failed ? `${failed} failed` : 'all ok');
process.exit(failed ? 1 : 0);

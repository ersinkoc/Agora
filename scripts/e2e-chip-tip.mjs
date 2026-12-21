// t-12188: a chip whose words are cut short (Runs inside, Account, Model, Shared, Unread, Confined, Asks less, Can't receive mail) carries its
// whole meaning in `data-tip`, and the kit's tooltip (apps/web/src/components/Tip.tsx, the bubble the acts-without-asking sign drew
// first) must show it to a sighted person in a real browser: on hover, on keyboard focus (Tab) and on a tap on a touch screen, wholly
// inside the window (a chip at the window's right edge too), closed by Esc. In Dark, Light, Classic and High contrast, and (Chromium) under
// forced colours, where the bubble must keep a visible edge. Before t-12188 nothing drew a chip's `data-tip`.
//
//   cd apps/web && npm ci && npm run gen
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-chip-tip.mjs
//   E2E_ENGINE=webkit PW_DIR=… node scripts/e2e-chip-tip.mjs
//   AGORA_SCREENSHOTS=<dir> PW_DIR=… node scripts/e2e-chip-tip.mjs   # also writes chip-tip-{dark,light,classic,high-contrast}.png, chip-tip-unread-{hover,focus}-<look>.png
//                                                                   # and chip-tip-phone-{dark,light}.png
// On the phone (the demo window at 390 × 844, #/agent/a9), the top bar's Runs-inside chip is its icon alone (f75df8a47): a tap on it
// shows its words, inside the screen on both sides and clear of Next.
//
// Runs the web app's own Vite dev server on a free port with a page of its own made in memory (no files are added to apps/web).
import { createRequire } from 'node:module';
import { mkdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { engine, launch } from './e2e-engine.mjs';

const root = fileURLToPath(new URL('..', import.meta.url));
const web = join(root, 'apps/web');
const requireWeb = createRequire(join(web, 'package.json'));
const { createServer } = await import(pathToFileURL(requireWeb.resolve('vite')).href);
const react = (await import(pathToFileURL(requireWeb.resolve('@vitejs/plugin-react')).href)).default;
const tailwind = (await import(pathToFileURL(requireWeb.resolve('@tailwindcss/vite')).href)).default;
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const shots = process.env.AGORA_SCREENSHOTS ? resolve(root, process.env.AGORA_SCREENSHOTS) : '';

const virtual = `
import { createElement as h } from 'react';
import { createRoot } from 'react-dom/client';
import { AccountChip } from '/src/components/AccountChip.tsx';
import { AsksLessChip } from '/src/components/AllowAlways.tsx';
import { ConfinedChip } from '/src/components/Confined.tsx';
import { ModelChip, SharedChip } from '/src/components/ModelChip.tsx';
import { NoMailChip } from '/src/components/NoMailChip.tsx';
import { RunsInsideChip } from '/src/components/RunsInside.tsx';
import { UnreadChip } from '/src/components/UnreadChip.tsx';
import { setLanguage } from '/src/i18n.ts';
import '/src/design/app.css';
import { initTheme } from '/src/themes/store.ts';
initTheme();
setLanguage('en');
const chips = [
  h(RunsInsideChip, { key: 'r', agent: { runsInside: { name: 'Claude Code' } } }),
  h(AccountChip, { key: 'a', agent: { account: 'acct-1', machineId: 'm', kind: 'claude-code' } }),
  h(ModelChip, { key: 'm', agent: { model: 'opus', effort: 'high', provider: 'anthropic' } }),
  h(SharedChip, { key: 's', agent: { sharedItems: ['github', 'linear'] } }),
  h(UnreadChip, { key: 'u', agent: { unreadMessages: 2 } }),
  h(ConfinedChip, { key: 'c', agent: { confinement: 'worktree' } }),
  h(AsksLessChip, { key: 'l', agent: { alwaysAllowed: ['Run npm test'] } }),
  h(NoMailChip, { key: 'n', agent: { meshReach: { reach: 'none' } } }),
];
createRoot(document.getElementById('root')).render(h('div', { className: 'bg-surface-0', style: { minHeight: '100vh', padding: '12px' } },
  h('div', { id: 'row', className: 'flex flex-wrap items-center gap-2', style: { maxWidth: '560px' } }, chips),
  // The unread chip that opens Team chat (a button): its tooltip on a mouse's hover and on keyboard focus, never on the tap that opens it.
  h('div', { id: 'button', style: { marginTop: '16px' } }, h(UnreadChip, { agent: { unreadMessages: 3 }, onOpen: () => { window.__opened = (window.__opened ?? 0) + 1; } })),
  // The window's right edge: its tooltip must still lie wholly inside.
  h('div', { id: 'edge', style: { position: 'absolute', right: '4px', top: '120px' } }, h(RunsInsideChip, { agent: { runsInside: { name: 'Codex' } } }))));
window.__chips = chips.length;
window.__ready = true;
`;
const server = await createServer({
  root: web, configFile: false, logLevel: 'error', server: { port: 0, host: '127.0.0.1' },
  plugins: [react(), tailwind(), {
    name: 'chip-tip-page',
    resolveId: (id) => (id === 'virtual:chip-tip' ? '\0virtual:chip-tip' : undefined),
    load: (id) => (id === '\0virtual:chip-tip' ? virtual : undefined),
    configureServer(s) {
      s.middlewares.use('/__chip-tip.html', async (req, res) => {
        const html = await s.transformIndexHtml('/__chip-tip.html', '<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"></head><body><div id="root"></div><script type="module">import "virtual:chip-tip";</script></body></html>');
        res.setHeader('content-type', 'text/html'); res.end(html);
      });
    },
  }],
});
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/__chip-tip.html`;
// The demo window (the app's own config), for the phone's agent screen.
const app = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { port: 0, host: '127.0.0.1', watch: null } });
await app.listen();
const appBase = `http://127.0.0.1:${app.httpServer.address().port}/`;
const browser = await launch(pw, { executablePath: exe, args: ['--no-sandbox'] });
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };

// The bubble now shown: its words, whether it is drawn and lies wholly inside the window, its edge and its motion.
const bubble = (page) => page.evaluate(() => {
  const b = document.querySelector('[data-tip-bubble]');
  if (!b) return null;
  const r = b.getBoundingClientRect();
  const s = getComputedStyle(b);
  return { text: b.textContent, drawn: s.visibility !== 'hidden' && r.width > 0 && r.height > 0, inside: r.left >= 0 && r.top >= 0 && r.right <= document.documentElement.clientWidth && r.bottom <= window.innerHeight,
    edge: s.borderTopStyle !== 'none' && parseFloat(s.borderTopWidth) > 0, motion: s.transitionDuration };
});
const settle = (page) => page.waitForTimeout(60);

async function open(themeId, options = {}) {
  const ctx = await browser.newContext({ viewport: options.viewport ?? { width: 900, height: 600 }, hasTouch: !!options.touch, colorScheme: themeId === 'light' ? 'light' : 'dark', ...(options.forced ? { forcedColors: 'active' } : {}) });
  const page = await ctx.newPage();
  await page.addInitScript((id) => { const scheme = id === 'light' ? 'light' : 'dark'; localStorage.setItem('agora.theme', scheme); localStorage.setItem('agora.theme.choice.v1', JSON.stringify(scheme === 'light' ? { dark: 'dark', light: id } : { dark: id, light: 'light' })); }, themeId);
  await page.goto(base);
  await page.waitForFunction(() => window.__ready === true && document.querySelectorAll('#row > *').length === window.__chips);
  return { ctx, page };
}

try {
  // Classic is a starter theme (its id `starter-classic`); its shot is chip-tip-classic.png.
  for (const themeId of ['dark', 'light', 'starter-classic', 'high-contrast']) {
    const look = themeId.replace('starter-', '');
    const { ctx, page } = await open(themeId);
    const tips = await page.$$eval('#row [data-tip]', (els) => els.map((e) => e.getAttribute('data-tip')));
    const count = await page.evaluate(() => window.__chips);
    check(tips.length === count, `${themeId}: all ${count} chips carry their meaning in data-tip (${tips.length})`);
    // Hover each chip: its own words, drawn inside the window.
    for (let i = 0; i < tips.length; i++) {
      await page.mouse.move(0, 590);
      await page.waitForFunction(() => !document.querySelector('[data-tip-bubble]'), null, { timeout: 2000 }).catch(() => {});
      await page.locator('#row [data-tip]').nth(i).hover();
      await settle(page);
      const b = await bubble(page);
      check(!!b && b.text === tips[i] && b.drawn && b.inside && b.edge, `${themeId}: hover on chip ${i + 1} of ${tips.length} shows its whole meaning inside the window (${JSON.stringify(b)})`);
      if (i === 0 && shots) { mkdirSync(shots, { recursive: true }); await page.screenshot({ path: join(shots, `chip-tip-${look}.png`), clip: { x: 0, y: 0, width: 600, height: 240 }, animations: 'disabled' }); }
    }
    // The keyboard: Tab onto the first chip opens it, Esc closes it, Tab onto the next opens that one's.
    await page.mouse.move(0, 590);
    await page.locator('body').click({ position: { x: 2, y: 590 } });
    await page.keyboard.press('Tab');
    await settle(page);
    let b = await bubble(page);
    check(!!b && b.text === tips[0] && b.drawn, `${themeId}: Tab onto the first chip shows its tooltip`);
    await page.keyboard.press('Escape');
    await settle(page);
    check(!(await bubble(page)), `${themeId}: Esc closes it`);
    await page.keyboard.press('Tab');
    await settle(page);
    b = await bubble(page);
    check(!!b && b.text === tips[1], `${themeId}: Tab onto the next chip shows that one's`);
    // The unread chip that is a button: hover, then keyboard focus (Tab from the last chip of the row).
    const unread = page.locator('#button [data-tip]');
    const unreadTip = await unread.getAttribute('data-tip');
    await page.keyboard.press('Escape');
    // No chip keeps focus from the steps above: a shot must never show one chip focused and another chip's tooltip.
    await page.evaluate(() => (document.activeElement instanceof HTMLElement ? document.activeElement.blur() : undefined));
    await page.mouse.move(0, 590);
    await page.waitForFunction(() => !document.querySelector('[data-tip-bubble]'), null, { timeout: 2000 }).catch(() => {});
    await unread.hover();
    await settle(page);
    b = await bubble(page);
    check(!!b && b.text === unreadTip && b.drawn && b.inside, `${themeId}: hover on the unread chip that opens Team chat shows its tooltip`);
    if (shots) await page.screenshot({ path: join(shots, `chip-tip-unread-hover-${look}.png`), clip: { x: 0, y: 0, width: 600, height: 240 }, animations: 'disabled' });
    await page.mouse.move(0, 590);
    await page.waitForFunction(() => !document.querySelector('[data-tip-bubble]'), null, { timeout: 2000 }).catch(() => {});
    await page.locator('#row [data-tip]').last().focus();
    await page.keyboard.press('Tab');
    await settle(page);
    b = await bubble(page);
    const onUnread = await page.evaluate(() => document.activeElement?.closest('#button') !== null);
    check(onUnread && !!b && b.text === unreadTip, `${themeId}: Tab onto the unread chip that opens Team chat shows its tooltip`);
    if (shots) await page.screenshot({ path: join(shots, `chip-tip-unread-focus-${look}.png`), clip: { x: 0, y: 0, width: 600, height: 240 }, animations: 'disabled' });
    await page.keyboard.press('Escape');
    // The window's right edge.
    await page.mouse.move(0, 590);
    await page.locator('#edge [data-tip]').hover();
    await settle(page);
    b = await bubble(page);
    check(!!b && b.inside && b.drawn, `${themeId}: a chip at the window's right edge keeps its tooltip inside the window (${JSON.stringify(b)})`);
    await ctx.close();
  }
  // A touch screen at a phone's size: a tap on a chip shows its tooltip, a tap elsewhere closes it.
  {
    const { ctx, page } = await open('dark', { touch: true, viewport: { width: 390, height: 844 } });
    const first = page.locator('#row [data-tip]').first();
    const text = await first.getAttribute('data-tip');
    await first.tap();
    await settle(page);
    let b = await bubble(page);
    check(!!b && b.text === text && b.drawn && b.inside, `touch, 390 px: a tap on a chip shows its tooltip inside the window (${JSON.stringify(b)})`);
    await page.touchscreen.tap(200, 800);
    await settle(page);
    b = await bubble(page);
    check(!b, 'touch, 390 px: a tap elsewhere closes it');
    // A tap on the unread chip that is a button opens Team chat and no tooltip.
    await page.locator('#button [data-tip]').tap();
    await settle(page);
    b = await bubble(page);
    check(!b && (await page.evaluate(() => window.__opened)) === 1, `touch, 390 px: a tap on the unread chip that opens Team chat opens it and no tooltip (${JSON.stringify(b)})`);
    await ctx.close();
  }
  // The phone's agent screen: the top bar's Runs-inside chip is its icon alone, so a tap is how its words are read there.
  for (const scheme of ['dark', 'light']) {
    const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, colorScheme: scheme, isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
    const page = await ctx.newPage();
    await page.goto(`${appBase}#/agent/a9`);
    await page.waitForSelector('.phone__top [data-runs-inside]', { timeout: 60000 });
    await page.evaluate(() => document.fonts.ready);
    const chip = page.locator('.phone__top [data-runs-inside]');
    const text = await chip.getAttribute('data-tip');
    await chip.tap();
    await settle(page);
    const b = await bubble(page);
    const clear = await page.evaluate(() => {
      const t = document.querySelector('[data-tip-bubble]')?.getBoundingClientRect();
      const n = document.querySelector('.phone__top .phone-next')?.getBoundingClientRect();
      if (!t) return false;
      if (!n) return 'no Next';
      return t.right <= n.left || t.left >= n.right || t.bottom <= n.top || t.top >= n.bottom;
    });
    check(!!b && b.text === text && b.drawn && b.inside && clear === true, `phone ${scheme}, 390 px, #/agent/a9: a tap on the top bar's Runs-inside chip shows "${text}" inside the screen, clear of Next (${JSON.stringify({ ...b, clear })})`);
    if (shots) { mkdirSync(shots, { recursive: true }); await page.screenshot({ path: join(shots, `chip-tip-phone-${scheme}.png`), clip: { x: 0, y: 0, width: 390, height: 200 } }); }
    await page.touchscreen.tap(195, 600);
    await settle(page);
    check(!(await bubble(page)), `phone ${scheme}: a tap elsewhere closes it`);
    await ctx.close();
  }
  // Forced colours (Chromium can emulate them): the bubble keeps a visible edge.
  if (engine !== 'webkit') {
    const { ctx, page } = await open('dark', { forced: true });
    await page.locator('#row [data-tip]').first().hover();
    await settle(page);
    const b = await bubble(page);
    check(!!b && b.drawn && b.edge, `forced colours: the tooltip is drawn with a visible edge (${JSON.stringify(b)})`);
    await ctx.close();
  }
} catch (err) {
  console.log(`FAIL the run stopped: ${err?.stack ?? err}`);
  failed++;
} finally {
  await browser.close();
  await server.close();
  await app.close();
}
console.log(`${failed ? 'FAIL' : 'ok  '} chip tooltips (${engine})`);
process.exit(failed ? 1 : 0);

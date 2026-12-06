// Screenshots of an agent pane's header when its chips have no room (t-2935), in both themes, from the demo window: "codex · teal"
// (a model, shared items, the "does not ask" mark and an account) at 1280 and 1024 wide and at 700, the narrowest window before the
// phone's own (a phone shows only the "does not ask" mark in its header), then its "+N" menu open at 1024. The chips that do not fit leave the row, least needed first, into the "+N" menu, and never run over the agent's state.
// Needs the dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-pane-header-chips.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
let bad = 0;
for (const scheme of ['dark', 'light']) {
  for (const [name, viewport] of [['1280', { width: 1280, height: 860 }], ['1024', { width: 1024, height: 800 }], ['700', { width: 700, height: 800 }]]) {
    const ctx = await browser.newContext({ viewport, colorScheme: scheme, deviceScaleFactor: 2 });
    const page = await ctx.newPage();
    await page.goto(`${base}#/demo`);
    await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
    await page.waitForTimeout(900);
    await page.keyboard.press('Escape');
    const tile = page.locator('button.tile', { hasText: 'codex · teal' }).first();
    await tile.waitFor({ timeout: 15000 });
    await tile.scrollIntoViewIfNeeded();
    await tile.click();
    const head = page.locator('.agent-body > div', { has: page.locator('[data-chip-strip]') }).first();
    await head.waitFor({ timeout: 15000 });
    await page.waitForTimeout(500);
    // The state and every chip left in the row are drawn whole, side by side: none runs over another.
    const boxes = await head.evaluate((h) => {
      const r = (el) => { const b = el.getBoundingClientRect(); return { l: b.left, r: b.right, t: b.top, b: b.bottom }; };
      const strip = h.querySelector('[data-chip-strip]');
      const chips = [...h.querySelectorAll('[data-chip-slot]:not([data-chip-cut]) > *'), ...h.querySelectorAll('[data-chip-more] > *')].map(r);
      const state = h.querySelector('[data-state-badge], .state-badge') ?? [...h.querySelectorAll('span')].find((s) => /Working/.test(s.textContent ?? '') && s.children.length < 3);
      return { strip: r(strip), chips, state: state ? r(state) : null, cut: h.querySelectorAll('[data-chip-cut]').length };
    });
    const inside = boxes.chips.every((c) => c.l >= boxes.strip.l - 0.5 && c.r <= boxes.strip.r + 0.5);
    const clear = !boxes.state || boxes.chips.every((c) => c.r <= boxes.state.l + 0.5 || c.l >= boxes.state.r - 0.5 || c.b <= boxes.state.t || c.t >= boxes.state.b);
    console.log(`${inside && clear ? 'ok  ' : 'FAIL'} ${scheme} ${name}: ${boxes.chips.length} chips drawn, ${boxes.cut} in "+N", inside the row ${inside}, clear of the state ${clear}`);
    if (!(inside && clear)) bad++;
    await head.screenshot({ path: join(out, `pane-header-chips-${name}-${scheme}.png`) });
    if (name === '1024') {
      await head.locator('[data-chip-more] button').click();
      await page.waitForTimeout(300);
      const menu = page.locator('[role=menu]').last();
      const hb = await head.boundingBox();
      const mb = await menu.boundingBox();
      const clip = { x: hb.x, y: hb.y, width: Math.max(hb.width, mb.x + mb.width - hb.x) + 8, height: Math.max(hb.height, mb.y + mb.height - hb.y) + 8 };
      await page.screenshot({ path: join(out, `pane-header-chips-menu-${scheme}.png`), clip });
    }
    await ctx.close();
  }
}
await browser.close();
process.exit(bad ? 1 : 0);

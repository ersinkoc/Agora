// Screenshots of the ring of working and idle agents (t-17929), in both themes, wide and on a phone, in Turkish, from the demo window with
// `?demo-fleet=14` and `?demo-fleet=idle`. Needs the dev server (a built app has no demo) and playwright-core with a Chromium:
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-agent-ring.mjs http://127.0.0.1:5211/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://127.0.0.1:5211/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
let bad = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) bad++; };
const open = async (scheme, width, height, fleet, ready, bar = 'icons') => {
  const ctx = await browser.newContext({ viewport: { width, height }, colorScheme: scheme, deviceScaleFactor: 2 });
  await ctx.addInitScript((bar) => { localStorage.setItem('ui.language', 'tr'); localStorage.setItem('agora.shell.bar', bar); }, bar);
  const page = await ctx.newPage();
  page.setDefaultTimeout(45000);
  const errors = [];
  page.on('pageerror', (e) => errors.push(String(e)));
  await page.goto(`${base}?demo-fleet=${fleet}#/demo`, { timeout: 90000 });
  await page.locator(ready).first().waitFor();
  await page.locator('.attention-card').waitFor({ timeout: 1500 }).catch(() => {});
  await page.keyboard.press('Escape');
  await page.waitForTimeout(300);
  return { ctx, page, errors };
};
try {
  for (const scheme of ['light', 'dark']) await Promise.all(['14', 'idle'].map(async (fleet) => {
    const name = `${fleet} ${scheme}`;
    const wide = await open(scheme, 1440, 900, fleet, '.fleet-ring');
    const { page } = wide;
    const ring = page.locator('.fleet-ring');
    const tops = () => page.evaluate(() => [...document.querySelectorAll('.shell-bar > button')].map((b) => [b.getAttribute('aria-label'), Math.round(b.getBoundingClientRect().top)]));
    check(await ring.evaluate((r) => r.nextElementSibling?.classList.contains('machine-health')), `${name}: above Health`);
    check(true, `${name}: ${await ring.getAttribute('title')}`);
    const before = JSON.stringify(await tops());
    await ring.click();
    await page.locator('[data-fleet-side]').waitFor();
    check(JSON.stringify(await tops()) === before, `${name}: a press moves nothing in the bar`);
    await page.screenshot({ path: join(out, `agent-ring-wide-${fleet}-${scheme}.png`) });
    // Both numbers whole inside the button, with icons and with labels, and every button on the screen in a low window.
    for (const bar of ['icons', 'labels']) {
      const w = await open(scheme, 1440, 900, fleet, '.fleet-ring', bar);
      for (const height of [900, 720]) {
        await w.page.setViewportSize({ width: 1440, height });
        const seen = await w.page.evaluate(() => {
          const ring = document.querySelector('.fleet-ring'), r = ring.getBoundingClientRect(), shell = document.querySelector('.shell-bar');
          const parts = [ring.querySelector('svg'), ...ring.querySelectorAll('.fleet-ring__counts > span')].map((e) => e.getBoundingClientRect());
          return { bar: ring.closest('.shell').dataset.bar, size: parts[0].width, text: ring.innerText.replace(/\s+/g, ' '), inside: parts.every((p) => p.width > 0 && p.left >= r.left && p.right <= r.right && p.top >= r.top && p.bottom <= r.bottom),
            view: [...shell.querySelectorAll('button')].every((b) => { const y = b.getBoundingClientRect(); return y.top >= 0 && y.bottom <= innerHeight; }), scrolls: shell.scrollHeight > shell.clientHeight };
        });
        check(seen.bar === bar && seen.size === 30 && seen.inside && seen.view && !seen.scrolls, `${name} ${bar} ${height} px: ${JSON.stringify(seen)}`);
      }
      await w.page.setViewportSize({ width: 1440, height: 720 });
      await w.page.locator('.shell-bar').screenshot({ path: join(out, `agent-ring-${bar}-${fleet}-${scheme}.png`) });
      await w.ctx.close();
    }
    // Without the ring the places stand where they stood: it only takes room from the gap, also in a low window.
    for (const height of [900, 720]) {
      await page.setViewportSize({ width: 1440, height });
      const moved = await page.evaluate(() => {
        const places = () => [...document.querySelectorAll('.shell-bar > button:not(.fleet-ring)')].map((b) => Math.round(b.getBoundingClientRect().top));
        const bar = document.querySelector('.shell-bar'), ring = document.querySelector('.fleet-ring');
        const on = places(); ring.style.display = 'none'; const off = places(); ring.style.display = '';
        return { by: on.map((y, i) => y - off[i]), scrolls: bar.scrollHeight > bar.clientHeight };
      });
      check(moved.by.every((d) => d === 0) && !moved.scrolls, `${name} ${height} px: places moved by ${JSON.stringify(moved.by)}, bar scrolls: ${moved.scrolls}`);
    }
    check(wide.errors.length === 0, `${name}: no page errors ${wide.errors.join(' ').slice(0, 200)}`);
    await wide.ctx.close();
    const phone = await open(scheme, 390, 844, fleet, '[data-phone-fleet]');
    check(await phone.page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), `${name} phone: ${await phone.page.locator('[data-phone-fleet]').innerText()}`);
    await phone.page.screenshot({ path: join(out, `agent-ring-phone-${fleet}-${scheme}.png`) });
    await phone.ctx.close();
  }));
} finally { await browser.close(); }
process.exit(bad ? 1 : 0);

// Shoots these sheets: serve the repository root (python3 -m http.server 5272 --bind 127.0.0.1), then
//   PW_DIR=<dir with playwright-core> OUT=<dir> BASE=http://127.0.0.1:5272 node docs/ux/mockups/2026-12-places/shoot.mjs
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
const pw = createRequire(join(process.env.PW_DIR, 'x.js'))('playwright-core');
const out = process.env.OUT; mkdirSync(out, { recursive: true });
const browser = await pw.chromium.launch({ executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox'] });
const runs = [];
for (const theme of ['dark', 'light']) {
  for (const [w, h] of [[1440, 900], [1024, 768]]) for (const s of ['home', 'project', 'tasks', 'machines', 'machine', 'settings', 'agents']) runs.push({ s, theme, w, h, lang: 'en' });
  for (const s of ['home', 'project', 'machines']) runs.push({ s, theme, w: 390, h: 844, lang: 'en' });
}
for (const s of ['home', 'project', 'machine']) runs.push({ s, theme: 'dark', w: 1440, h: 900, lang: 'tr' });
runs.push({ s: 'home', theme: 'light', w: 390, h: 844, lang: 'tr' });
const errors = [];
for (const r of runs) {
  const page = await browser.newPage({ viewport: { width: r.w, height: r.h }, deviceScaleFactor: 1 });
  page.on('pageerror', (e) => errors.push(`${r.s}: ${e.message}`));
  await page.goto(`${process.env.BASE}/docs/ux/mockups/2026-12-places/index.html?screen=${r.s}&theme=${r.theme}&lang=${r.lang}`);
  await page.evaluate(() => document.fonts.ready);
  const overflow = await page.evaluate(() => [...document.querySelectorAll('.t, .tab, .btn, h1')].filter((e) => e.scrollWidth > e.clientWidth + 1).length);
  await page.screenshot({ path: join(out, `${r.s}-${r.w}-${r.theme}${r.lang === 'tr' ? '-tr' : ''}.png`) });
  if (overflow) console.log(`${r.s} ${r.w} ${r.theme} ${r.lang}: ${overflow} clipped`);
  await page.close();
}
await browser.close();
console.log(`${runs.length} shots, ${errors.length} errors`, errors.slice(0, 5));

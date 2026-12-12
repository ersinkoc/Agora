// Screenshots of "Can't receive mail" (ADR-0175 decision 6, t-6332 slice C; docs/ux/main-window.md) in both themes: the demo window with
// `?demo-no-mail`, where "wrongstack · rose" has no mesh tool, so its machine says nothing can reach it: its card on Home names it
// (short cards show no chips) and its pane header shows the chip, which says why; then a project's Team tab in the gallery with the
// same flag, where each live member says how mail reaches it. It also checks that the chip says why and that the text uses no
// internal words. Needs the dev server or a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-no-mail.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const failures = [];
const check = (ok, what) => { if (!ok) failures.push(what); };
const internal = /mesh|reach|no_mesh_tool|inbox_wait|hook/i;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme, deviceScaleFactor: 2 });
  // The Needs you dialog would cover the gallery's Team box.
  await ctx.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the default then */ } });
  const page = await ctx.newPage();
  await page.goto(`${base}?demo-no-mail#/demo`);
  await page.locator('.attention-card').waitFor({ timeout: 15000 }).catch(() => {});
  await page.waitForTimeout(900);
  await page.keyboard.press('Escape');
  const tile = page.locator('button.tile[aria-label*="Can\'t receive mail"]');
  await tile.first().waitFor({ timeout: 15000 });
  check(await tile.count() === 1, `${scheme}: one card names it`);
  // Its pane: the header row with the chip; it says why on hover and focus.
  await tile.first().click();
  const head = page.locator('.agent-body > div', { has: page.locator('[data-no-mail]') }).first();
  await head.waitFor({ timeout: 15000 });
  const chip = head.locator('[data-no-mail]');
  const why = (await chip.getAttribute('data-tip')) ?? '';
  check(why.length > 20 && !internal.test(why), `${scheme}: the chip says why in UI words (${why})`);
  await chip.hover();
  await page.waitForTimeout(500);
  await head.screenshot({ path: join(out, `no-mail-pane-${scheme}.png`) });
  await page.mouse.move(0, 0);
  // Team: each live member's reach.
  await page.goto(`${base}?demo-no-mail#/gallery`);
  // The gallery's sticky bars would cover the top of a panel scrolled under them.
  await page.addStyleTag({ content: '.sticky { position: static !important; }' });
  const box = page.locator(`.theme-panel[data-theme="${scheme}"] [data-polish-team]`);
  await box.waitFor({ timeout: 15000 });
  await box.scrollIntoViewIfNeeded();
  await page.waitForTimeout(400);
  const reaches = await box.locator('[data-team-reach]')
    .evaluateAll((tags) => tags.map((g) => `${g.getAttribute('data-team-reach')}:${g.textContent}`));
  // The sample's one live member (the leader, working) reads mail when it looks; members that are not running say nothing of it.
  check(reaches.join() === 'unread:Reads mail when it looks', `${scheme}: Team says how mail reaches its live member only (${reaches})`);
  check(reaches.every((r) => !internal.test(r.split(':').slice(1).join(':'))), `${scheme}: Team's words are UI words (${reaches})`);
  await box.screenshot({ path: join(out, `no-mail-team-${scheme}.png`) });
  await ctx.close();
}
await browser.close();
if (failures.length) { console.error(failures.join('\n')); process.exit(1); }
console.log('no-mail screenshots ok');

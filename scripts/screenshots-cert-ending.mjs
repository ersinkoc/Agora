// Screenshots of a machine whose certificate is about to end and has not renewed (ADR-0085 point 6, t-6766) in both themes: the demo
// window with `?demo-cert-ending`, where "Windows PC" ends in 12 days. Its card on Machines shows a calm notice (not the "needs you"
// tone) with the date and the two commands that join it again. It also checks the notice uses no internal words. Needs the dev server or
// a built app, and playwright-core with a Chromium:
//   cd apps/web && npx vite --port 5199 &
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/screenshots-cert-ending.mjs http://localhost:5199/ [outdir]
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const base = process.argv[2] ?? 'http://localhost:5199/';
const out = process.argv[3] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const { chromium } = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
const failures = [];
const check = (ok, what) => { if (!ok) failures.push(what); };
const internal = /cert_ends|cert_ends_at_ms|enroll\.renew|snapshot|NodeSnapshot|renewal/i;
const browser = await chromium.launch({ executablePath: exe, args: ['--no-sandbox'] });
for (const scheme of ['dark', 'light']) {
  const ctx = await browser.newContext({ viewport: { width: 1280, height: 860 }, colorScheme: scheme, deviceScaleFactor: 2 });
  await ctx.addInitScript(() => { try { localStorage.setItem('agora.attention.mode', 'off'); } catch { /* the default then */ } });
  const page = await ctx.newPage();
  await page.goto(`${base}?demo-cert-ending#/machines/winpc`);
  const card = page.locator('.callout, [class*="kit-callout"]', { hasText: 'certificate ends on' }).first();
  await card.waitFor({ timeout: 15000 });
  const text = (await card.textContent()) ?? '';
  check(!internal.test(text), `${scheme}: the notice uses UI words (${text.slice(0, 80)})`);
  check(!(await card.getAttribute('class') ?? '').includes('kit-tone-needs'), `${scheme}: the notice is calm, not the needs-you tone`);
  check(text.includes('agora hub code'), `${scheme}: the notice gives the commands`);
  check(await page.locator('text=Needs to join again').count() === 0, `${scheme}: no ended-certificate card for it`);
  await card.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  await card.screenshot({ path: join(out, `cert-ending-${scheme}.png`) });
  await ctx.close();
}
await browser.close();
if (failures.length > 0) { console.error(failures.join('\n')); process.exit(1); }
console.log('ok');

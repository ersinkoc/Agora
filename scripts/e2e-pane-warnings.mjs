// t-16226: an agent pane's info row with every chip on, at 476 and 390 px, in English and Turkish. "Runs without asking" and "Asks less" are
// always in sight, "+N" keeps its room and lists what is not, and nothing in the row lies over them. The demo window is served with one
// agent changed in memory only. With apps/web's dependencies installed:
//   PW_DIR=<dir containing node_modules/playwright-core> [E2E_ENGINE=webkit] node scripts/e2e-pane-warnings.mjs
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { createServer } from './vite-server.mjs';

const web = fileURLToPath(new URL('../apps/web', import.meta.url));
const engine = process.env.E2E_ENGINE ?? 'chromium';
const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const everything = `
{ const a = demoAgents[0]!, now = Date.now(), less = location.search.includes('less');
  Object.assign(a, { terminal: true, state: 'working', startedMs: now - 2040000, tokens: 78300, branch: 'coupon-once', shared: true, filesChanged: 2,
    skipsPermissions: !less, alwaysAllowed: less ? ['run_command'] : undefined, confinement: 'worktree', unreadMessages: 3,
    meshReach: { reach: 'none', reason: 'other' }, heldTooLong: { files: 4, commits: 0, filesSinceMs: now - 7200000 }, sharedItems: ['docs'], parentName: 'codex · sky',
    resources: { cpuPermille: 120, memoryBytes: 1.2e9, memoryPeakBytes: 2e9, processes: 14, outliving: 0, children: [], atMs: now } });
  demoApprovals.splice(0, demoApprovals.length); }
`;
const server = await createServer({ root: web, configFile: join(web, 'vite.config.ts'), logLevel: 'error', server: { host: '127.0.0.1', port: 0, watch: null, hmr: false },
  plugins: [{ name: 't16226', enforce: 'pre', transform: (code, id) => (id.split('?')[0].endsWith('/src/fixtures.ts') ? code + everything : undefined) }] });
await server.listen();
const base = `http://127.0.0.1:${server.httpServer.address().port}/`;
const browser = await pw[engine].launch(engine === 'chromium'
  ? { executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox'] } : {});
const failures = [];
try {
  for (const lang of ['en', 'tr']) for (const theme of ['dark', 'light']) for (const kind of ['free', 'less']) {
    const ctx = await browser.newContext({ viewport: { width: 1700, height: 900 }, locale: lang, colorScheme: theme, reducedMotion: 'reduce' });
    await ctx.addInitScript(() => { try { localStorage.setItem('agora.shell.place', 'agents'); } catch { /* a page without storage */ } });
    const page = await ctx.newPage();
    await page.goto(`${base}?${kind}#/`);
    await page.locator("[data-agent-row='a1']").first().click();
    const row = page.locator('[data-pane] [data-agent-info]').first();
    await row.waitFor();
    for (const width of [476, 390]) {
      const label = `${lang} ${theme} ${kind} ${width}`;
      await page.addStyleTag({ content: `[data-pane] { width: ${width}px !important; }` });
      await page.evaluate(() => document.fonts.ready);
      await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
      const warning = kind === 'free' ? '[data-no-ask]' : '[data-asks-less]';
      const seen = await row.evaluate((el, sign) => {
        const over = (e) => {
          if (!e || getComputedStyle(e).visibility === 'hidden') return 'hidden';
          const b = e.getBoundingClientRect(), edge = el.getBoundingClientRect();
          if (b.width < 8 || b.left < edge.left - 0.5 || b.right > edge.right + 0.5) return 'no room';
          // Its two ends and its middle are what a pointer there meets.
          const free = [b.left + 3, b.left + b.width / 2, b.right - 3].every((x) => { const top = document.elementFromPoint(x, b.top + b.height / 2); return !!top && (e.contains(top) || top.contains(e)) && el.contains(top); });
          return free ? 'seen' : 'covered';
        };
        return { sign: over(el.querySelector(`[data-chip-strip] ${sign}`)), confined: over(el.querySelector('[data-confined]')), more: over(el.querySelector('[data-chip-more] button')) };
      }, warning);
      if (seen.sign !== 'seen') failures.push(`${label}: the warning is ${seen.sign}`);
      if (seen.more !== 'seen') { failures.push(`${label}: "+N" is ${seen.more}`); continue; }
      if (kind === 'free' && seen.confined !== 'seen') failures.push(`${label}: "confined" is ${seen.confined}`);
      if (shots) await page.locator('[data-pane]').first().screenshot({ path: join(shots, `pane-warnings-${engine}-${lang}-${theme}-${kind}-${width}.png`) });
      const cut = await row.locator('[data-chip-cut] > *').count();
      await row.locator('[data-chip-more] button').click();
      const listed = await page.locator('[role=menu] [role^=menuitem]').count();
      if (listed !== cut || cut === 0) failures.push(`${label}: "+N" lists ${listed} of ${cut}`);
      await page.keyboard.press('Escape');
    }
    await ctx.close();
  }
  assert.deepEqual(failures, []);
  console.log('ok   the warnings of a narrow pane are in sight, and "+N" holds the rest');
} finally {
  await browser.close();
  await server.close();
}

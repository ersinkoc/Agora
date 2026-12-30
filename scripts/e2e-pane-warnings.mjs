// Every warning stays in sight at narrow pane widths, even when the labels must wrap.
// The demo window is served with one agent changed in memory only.
//   PW_DIR=<dir containing node_modules/playwright-core> [E2E_ENGINE=webkit] node scripts/e2e-pane-warnings.mjs
import { launchWebKit } from './webkit-home.mjs';
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join } from 'node:path';
import { serveBuild } from './vite-server.mjs';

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
const server = await serveBuild({ demoRoutes: true, extendDemo: everything });
const base = `http://127.0.0.1:${server.port}/`;
const browser = engine === 'webkit' ? await launchWebKit(pw) : await pw.chromium.launch({
  executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox'],
});
const failures = [];
// The icon still announces the port, and its centre must receive the click without scrolling the header.
async function checkPreview(head, label) {
  const button = head.locator('[data-preview-notice="5173"]');
  assert.match(await button.ariaSnapshot(), /5173/, label);
  assert.ok(await button.locator('.ide-iconbtn__dot').isVisible(), label);
  assert.ok(await button.locator('.agent-head-preview__port').isHidden(), label);
  assert.ok(await button.evaluate(el => {
    const box = el.getBoundingClientRect();
    const bar = el.closest('[data-pane-head], .focus-agent-head');
    const bounds = bar.getBoundingClientRect();
    return bar.scrollWidth <= bar.clientWidth + 1 && box.width >= 24 && box.height >= 24
      && box.left >= bounds.left - 1 && box.right <= bounds.right + 1
      && el.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2));
  }), label);
}

try {
  for (const lang of ['en', 'tr']) for (const theme of ['dark', 'light']) for (const kind of ['free', 'less']) {
    const ctx = await browser.newContext({ viewport: { width: 1700, height: 900 }, locale: lang, colorScheme: theme, reducedMotion: 'reduce' });
    await ctx.addInitScript(() => { try { localStorage.setItem('agora.shell.place', 'agents'); } catch { /* a page without storage */ } });
    const page = await ctx.newPage();
    await page.goto(`${base}?${kind}#/`);
    await page.locator("[data-agent-row='a1']").first().click();
    const row = page.locator('[data-pane] [data-agent-info]').first();
    await row.waitFor();
    for (const width of [700, 476, 390, 320]) {
      const label = `${lang} ${theme} ${kind} ${width}`;
      await page.addStyleTag({ content: `[data-pane] { width: ${width}px !important; }` });
      await page.evaluate(() => document.fonts.ready);
      await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
      await checkPreview(page.locator('[data-pane-head]').first(), label);
      for (const view of ['changes', 'agent-tasks']) {
        const button = page.locator(`[data-pane-head] [data-pane-view="${view}"]`).first();
        const count = await button.locator('[data-pane-view-count]').textContent();
        const name = await button.locator('.pane-head__word').textContent();
        const tip = await button.getAttribute('title');
        const spoken = await button.ariaSnapshot();
        for (const text of [name, count]) {
          if (!text || !tip.includes(text) || !spoken.includes(text)) failures.push(`${label}: missing ${text} in ${tip} / ${spoken}`);
        }
      }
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
        return [sign, '[data-confined]', '[data-unread]', '[data-no-mail]', '[data-held-too-long]'].map(selector => {
          const e = el.querySelector(selector);
          return [selector, over(e), e && e.scrollWidth <= e.clientWidth + 1 && e.textContent.trim().length > 0];
        });
      }, warning);
      for (const [selector, visibility, fits] of seen) {
        if (visibility !== 'seen' || !fits) failures.push(`${label}: ${selector} is ${visibility}, fits ${fits}`);
      }
      if (shots) await page.locator('[data-pane]').first().screenshot({ path: join(shots, `pane-warnings-${engine}-${lang}-${theme}-${kind}-${width}.png`) });
    }
    // At 700 px the single-agent page still has its own header. Smaller screens use the phone tools.
    await page.setViewportSize({ width: 700, height: 900 });
    await page.goto(base + '?' + kind + '#/agent/a1');
    const focus = page.locator('.focus-agent-head');
    await focus.locator('[data-preview-notice]').waitFor();
    await checkPreview(focus, `${lang} ${theme} ${kind} focus`);
    await ctx.close();
  }
  assert.deepEqual(failures, []);
  console.log('ok   all warnings of a narrow pane are in sight');
} finally {
  await browser.close();
  await server.close();
}

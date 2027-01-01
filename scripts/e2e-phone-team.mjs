// The demo in e2e-phone-frame has no team provider. Exercise the positive path on a disposable
// local stack (browser-harness.mjs prerequisites), with one shell and no changes to its roles.
import './own-git.mjs';
import { meshRelay } from './mesh-relay.mjs';
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

assert(!process.env.AGORA_REMOTE_ORIGIN, 'Use a disposable local stack');
const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });
// Use a known project id so the node writes its board, as in e2e-team.
const root = mkdtempSync(join(tmpdir(), 'phone-team-'));
let stack;
try {
  const proj = join(root, 'release');
  const id = randomUUID();
  mkdirSync(proj);
  writeFileSync(join(proj, '.agent-project.json'), JSON.stringify({ project_id: id }) + '\n');
  const env = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
  for (const args of [['init', '-q', '-b', 'main'], ['add', '.'], ['commit', '-q', '-m', 'init']]) {
    execFileSync('git', ['-C', proj, ...args], { env });
  }
  stack = await startStack({ hostname: 'desk', meshRelay: true, viewport: { width: 390, height: 844 },
    projects: [proj], nodePolicy: `board.local_review = id:${id}\n` });
  const { page, run, bin, home } = stack;
  const sizes = [[320, 640], [360, 740], [390, 844]];
  // At landscape width the phone layout also requires a coarse pointer.
  if (page.context().browser().browserType().name() === 'chromium') {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
    sizes.push([844, 390]);
  }
  page.setDefaultTimeout(15000);
  const shell = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert(shell);
  const client = await meshRelay(bin, home, shell, 'phone-team');
  try {
    assert((await client.tool('task_create', { title: 'Review the release notes' }))?.task_id);
  } finally {
    client.close();
  }
  await page.locator('[data-phone-tab="projects"]').waitFor();
  for (const language of ['en', 'tr']) {
    await page.evaluate(lang => localStorage.setItem('ui.language', lang), language);
    await page.reload();
    await page.waitForFunction(lang => document.documentElement.lang === lang, language);
    await page.locator('[data-phone-tab="projects"]').click();
    const pick = page.locator('[data-phone-board-project]');
    await pick.selectOption(`id:${id}`);
    assert.equal(await page.locator('[data-phone-board] [data-project-view="team"]').count(), 0);
    await pick.selectOption({ label: 'release · desk' });
    // t-10507: Team is one of the tabs under the project's name (S7b: the window's tab row, links); Tasks, beside it, brings the columns back.
    const team = page.locator('[data-phone-board] [data-project-view="team"]');
    const back = page.locator('[data-phone-board] [data-project-view="columns"]');
    for (const [width, height] of sizes) {
      await page.setViewportSize({ width, height });
      for (const colorScheme of ['light', 'dark']) {
        await page.emulateMedia({ colorScheme });
        await page.waitForFunction(theme => document.documentElement.dataset.theme === theme, colorScheme);
        const tag = `phone-team-${language}-${width}-${colorScheme}`;
        await team.waitFor();
        await page.getByText('Review the release notes', { exact: true }).first().waitFor();
        assert.deepEqual((await team.innerText()).trim().split(/\s+/), [language === 'en' ? 'Team' : 'Ekip', '1'], tag); // its name and how many agents
        const fits = el => {
          const r = el.getBoundingClientRect();
          return r.width >= 44 && r.height >= 44 && r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight;
        };
        if (width === 320) await team.evaluate((el) => el.scrollIntoView({ inline: 'nearest', block: 'nearest' })); // the narrowest: a swipe away at most
        assert(await team.evaluate(fits), tag);
        if (shots) await page.screenshot({ path: join(shots, tag + '-board.png'), animations: 'disabled' });
        await team.focus();
        await page.keyboard.press('Enter');
        await page.locator('[data-phone-team] [data-project-team]').waitFor();
        await page.locator('[data-phone-team]').getByRole('button', {
          name: language === 'en' ? 'New specialist' : 'Yeni uzmanlık', exact: true,
        }).click({ trial: true });
        if (width === 320) await back.evaluate((el) => el.scrollIntoView({ inline: 'nearest', block: 'nearest' }));
        assert(await back.evaluate(fits), tag);
        assert.equal(await team.getAttribute('aria-current'), 'page', tag);
        assert(await team.evaluate(el => el === document.activeElement), tag);
        assert(await page.locator('[data-phone-team]').evaluate(el => el.scrollWidth <= el.clientWidth + 1), tag);
        if (shots) await page.screenshot({ path: join(shots, tag + '.png'), animations: 'disabled' });
        await back.focus();
        await page.keyboard.press('Enter');
        await page.getByText('Review the release notes', { exact: true }).first().waitFor();
        assert.equal(await back.getAttribute('aria-current'), 'page', tag);
        assert(await back.evaluate(el => el === document.activeElement), tag);
        console.log('ok', tag);
      }
    }
  }
  assert.deepEqual(stack.errors, []);
} finally {
  await stack?.close();
  rmSync(root, { recursive: true, force: true });
}

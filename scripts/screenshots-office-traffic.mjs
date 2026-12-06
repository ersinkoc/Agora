// t-3115 (Office audit round 3, gaps 13 and 14): on laptop's floor, the Places rows say what each agent does under its name and the
// chip counts agents "On a break"; Traffic heads each message with where it went ("In laptop", "laptop → Studio") instead of the scene's
// prop, its Visit buttons are kit buttons, and the tab's badge counts only what arrived since the pane was last open (it shows 1 for a
// message sent after the Office opened, then nothing once Traffic is open). Both themes. Machines and agents are throw-away; the
// messages are real mesh messages from a fake structured agent.
//   PW_DIR=<dir with node_modules/playwright-core> AGORA_PERF_BIN=<agora> [AGORA_PERF_WEB=<web dist>] node scripts/screenshots-office-traffic.mjs [outdir] [prefix]
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { startStack } from './browser-harness.mjs';

const out = process.argv[2] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const prefix = process.argv[3] ?? 'office-traffic';
mkdirSync(out, { recursive: true });
const stack = await startStack({ viewport: { width: 1440, height: 900 }, ...(process.env.AGORA_PERF_WEB ? { web: process.env.AGORA_PERF_WEB } : {}) });
const { addNode, bin, errors, home, page, run, proj, origin, work } = stack;
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
try {
  const agent = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  const kinds = ['codex', 'claude-code'];
  for (const kind of kinds) writeFileSync(join(home, 'manifests', kind + '.toml'), [
    'kind = ' + JSON.stringify(kind), 'display_name = ' + JSON.stringify(kind), 'version = "1"', 'min_engine = 1',
    '[adapter]', 'command = ' + JSON.stringify([agent, '--adapter']), '',
  ].join('\n'));
  // A structured fake agent that puts tasks on the project's board, so the floor's board wall and its counts have something to show.
  writeFileSync(join(home, 'manifests', 'board-keeper.toml'), [
    'kind = "board-keeper"', 'display_name = "board-keeper"', 'version = "1"', 'min_engine = 1',
    '[structured]', 'acp = { argv = ' + JSON.stringify([agent, '--acp']) + ' }', '',
  ].join('\n'));
  // Studio holds a second project, so its building has two floors and its rail a row for each (audit Round 2 Gap 10).
  const site = join(work, 'site');
  mkdirSync(site);
  writeFileSync(join(site, 'README'), 'site\n');
  const genv = { ...process.env, GIT_AUTHOR_NAME: 'a', GIT_AUTHOR_EMAIL: 'a@example.invalid', GIT_COMMITTER_NAME: 'a', GIT_COMMITTER_EMAIL: 'a@example.invalid' };
  for (const args of [['init', '-q', '-b', 'main'], ['add', '.'], ['commit', '-q', '-m', 'site']]) execFileSync('git', ['-C', site, ...args], { env: genv });
  const studio = await addNode({ id: 'studio', project: proj, projects: [site], hostname: 'Studio' });
  const start = (nodeRun, kind) => (nodeRun(['agent', 'start', kind, '--cwd', proj]).match(/agent-\d+/) ?? [])[0];
  const say = (nodeRun, id, text) => { try { nodeRun(['agent', 'prompt', id, text, '--wait', '--timeout', '20']); } catch { /* reported by the screenshots */ } };
  const ids = kinds.map((kind) => start(run, kind));
  const keeper = start(run, 'board-keeper');
  const s = start(studio.run, 'codex');
  await sleep(2500);
  say(run, keeper, `mcp task_create ${JSON.stringify({ title: 'Fix the login redirect' })}`);
  say(run, keeper, `mcp task_claim ${JSON.stringify({ task_id: 't-1' })}`);
  say(run, ids[0], 'hold:Running the test suite');
  say(run, ids[1], 'ask');
  const send = (to, body) => say(run, keeper, `mcp send_message ${JSON.stringify({ to, body })}`);
  send(ids[0], 'The login fix is ready for a test run.');
  send(`studio/${s}`, 'Can you review the redirect change on Studio?');
  await sleep(3000);
  for (const scheme of (process.env.SCHEMES ?? 'dark,light').split(',')) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.goto(`${origin}/#/`);
    await page.reload();
    for (let i = 0; i < 10; i++) {
      await page.waitForTimeout(800);
      const later = page.getByRole('button', { name: 'Later', exact: true });
      if (!(await later.count())) { if (i > 2) break; continue; }
      await later.first().click();
    }
    await page.locator('[aria-label="Map and 3D Office"]').first().click();
    await page.locator('.office-viewport canvas').last().waitFor();
    await page.waitForTimeout(3000);
    const addressLater = page.getByRole('button', { name: 'Not now', exact: true });
    if (await addressLater.isVisible()) await addressLater.click();
    await page.locator('[data-point="[\\"laptop\\"]"]').first().click({ force: true });
    await page.waitForTimeout(2500);
    const rail = page.locator('.office-inspector');
    await page.getByRole('button', { name: 'Places', exact: true }).click();
    await page.waitForTimeout(800);
    // What was listed when the Office opened counts as seen: no number on the tab yet. One message now: the tab says 1.
    const tab = page.locator('.office-mode button').last();
    const before = (await tab.innerText()).trim();
    send(ids[1], `A new note for the ${scheme} screens.`);
    await page.waitForFunction(() => /\d/.test(document.querySelector('.office-mode button:last-child')?.textContent ?? ''), null, { timeout: 20000 }).catch(() => {});
    const after = (await tab.innerText()).trim();
    console.log(`${scheme}: Traffic tab before "${before}", after a message "${after}"`);
    await rail.screenshot({ path: join(out, `${prefix}-places-${scheme}.png`) });
    await tab.click();
    await page.waitForTimeout(1000);
    console.log(`${scheme}: Traffic tab while open "${(await tab.innerText()).trim()}"`);
    console.log(`${scheme}: headings ${JSON.stringify(await page.locator('.office-message-meta span').allInnerTexts())}`);
    await rail.screenshot({ path: join(out, `${prefix}-traffic-${scheme}.png`) });
  }
  if (errors.length) throw new Error(errors.join('\n'));
} finally {
  await stack.close();
}

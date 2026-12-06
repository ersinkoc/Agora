// The 3D Office with agents in every state (the legibility pass of 2026-12-02): a campus of four machines (one offline) whose labels
// and floor light strips say what their agents do, the legend, one building of two floors (Studio, whose second project's agent needs
// you) and its rail, a floor whose agents need you, work and rest (laptop's one floor, opened straight from the campus), and one
// agent up close, in both themes. Machines and agents are throw-away; every tool kind runs the fake adapter.
//   PW_DIR=<dir with node_modules/playwright-core> AGORA_PERF_BIN=<agora> [AGORA_PERF_WEB=<web dist>] node scripts/screenshots-office-states.mjs [outdir] [prefix]
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { startStack } from './browser-harness.mjs';

const out = process.argv[2] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const prefix = process.argv[3] ?? 'office-states';
mkdirSync(out, { recursive: true });
const stack = await startStack({ viewport: { width: 1440, height: 900 }, ...(process.env.AGORA_PERF_WEB ? { web: process.env.AGORA_PERF_WEB } : {}) });
const { addNode, bin, errors, home, page, run, proj, origin, work } = stack;
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
try {
  const agent = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  const kinds = ['codex', 'claude-code', 'wrongstack', 'opencode-acp', 'shell'];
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
  const render = await addNode({ id: 'render', project: proj, hostname: 'Render' });
  const workshop = await addNode({ id: 'workshop', project: proj, hostname: 'Workshop' });
  const start = (nodeRun, kind) => (nodeRun(['agent', 'start', kind, '--cwd', proj]).match(/agent-\d+/) ?? [])[0];
  const say = (nodeRun, id, text) => { try { nodeRun(['agent', 'prompt', id, text]); } catch { /* reported by the screenshots */ } };
  const ids = kinds.map((kind) => start(run, kind));
  const keeper = start(run, 'board-keeper');
  await sleep(2500);
  const titles = ['Fix the login redirect', 'Add the usage chart', 'Update the install guide', 'Profile the diff view', 'Tidy the settings page', 'Write the release notes'];
  const made = [];
  for (const title of titles) {
    try { made.push(run(['agent', 'prompt', keeper, `mcp task_create ${JSON.stringify({ title })}`, '--wait', '--timeout', '20'])); } catch { /* the wall shows what was made */ }
  }
  await sleep(1500);
  // `agent prompt --wait` prints only "Sent the prompt to agent agent-N", never the tool's answer (t-2949: reading `t-\d+` from it
  // found the `t-N` inside `agent-N`, so no task was ever claimed). The fixture's board is new, and it numbers its tasks t-1, t-2, …
  // in the order they were made.
  const taskIds = made.map((_, index) => `t-${index + 1}`);
  const ask = (text) => { try { run(['agent', 'prompt', keeper, text, '--wait', '--timeout', '20']); } catch { /* the wall shows what was done */ } };
  for (const id of taskIds.slice(0, 3)) ask(`mcp task_claim ${JSON.stringify({ task_id: id })}`);
  if (taskIds[0]) ask(`mcp task_complete ${JSON.stringify({ task_id: taskIds[0], summary: 'done' })}`);
  say(run, ids[0], 'ask');
  say(run, ids[1], 'hold:Running the test suite');
  say(run, ids[2], 'hold:Editing src/session.rs');
  say(run, ids[3], 'ask');
  const s = start(studio.run, 'codex');
  const siteAgent = (studio.run(['agent', 'start', 'claude-code', '--cwd', site]).match(/agent-\d+/) ?? [])[0];
  const r = start(render.run, 'wrongstack');
  start(workshop.run, 'claude-code');
  await sleep(2500);
  say(studio.run, s, 'hold:Reviewing the diff');
  say(studio.run, siteAgent, 'ask');
  say(render.run, r, 'ask');
  await sleep(1500);
  workshop.stop();
  await sleep(4000);
  for (const scheme of (process.env.SCHEMES ?? 'dark,light').split(',')) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.goto(`${origin}/#/`);
    await page.reload();
    // The agents that ask open the "Needs you" window; Later closes it (it may open again for the next one).
    for (let i = 0; i < 10; i++) {
      await page.waitForTimeout(800);
      const later = page.getByRole('button', { name: 'Later', exact: true });
      if (!(await later.count())) { if (i > 2) break; continue; }
      await later.first().click();
    }
    await page.locator('[aria-label="Map and 3D Office"]').first().click();
    await page.locator('.office-viewport canvas').last().waitFor();
    await page.waitForTimeout(3500);
    // Clear the hub address confirmation on builds that show it.
    const addressLater = page.getByRole('button', { name: 'Not now', exact: true });
    if (await addressLater.isVisible()) await addressLater.click();
    await page.screenshot({ path: join(out, `${prefix}-campus-${scheme}.png`) });
    await page.locator('.office-legend summary').click();
    await page.waitForTimeout(300);
    await page.screenshot({ path: join(out, `${prefix}-legend-${scheme}.png`), clip: { x: 0, y: 36, width: 560, height: 470 } });
    await page.locator('.office-legend summary').click();
    await page.locator('[data-point="[\\"studio\\"]"]').first().click({ force: true });
    await page.waitForTimeout(2500);
    await page.screenshot({ path: join(out, `${prefix}-building-${scheme}.png`) });
    // A machine of one floor opens on that floor (audit Round 2 Gap 10), its building in the breadcrumb.
    await page.locator('.office-breadcrumb button').first().click();
    await page.waitForTimeout(1500);
    await page.locator('[data-point="[\\"laptop\\"]"]').first().click({ force: true });
    await page.waitForTimeout(2500);
    await page.screenshot({ path: join(out, `${prefix}-floor-${scheme}.png`) });
    await page.locator('.office-agent-tag').first().click({ force: true });
    await page.waitForTimeout(2500);
    await page.screenshot({ path: join(out, `${prefix}-agent-${scheme}.png`) });
  }
  if (errors.length) throw new Error(errors.join('\n'));
} finally {
  await stack.close();
}

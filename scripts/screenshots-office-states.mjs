// The 3D Office with agents in every state (the legibility pass of 2026-12-02): a campus of four machines (one offline) whose labels
// and floor light strips say what their agents do, the legend, one building of two floors (Studio, whose second project's agent needs
// you) and its rail, a floor whose agents need you, work and rest (laptop's one floor, opened straight from the campus), and one
// agent up close, in both themes. Machines and agents are throw-away; every tool kind runs the fake adapter. Also, at 1280, the campus
// beside the right sidebar open on Needs you: the campus column's Needs you is then one line naming who waits (t-4478, t-5495/t-5498
// polish), written as `office-needs-sidebar-1280-<scheme>.png` (docs/ux/main-window.md).
//   PW_DIR=<dir with node_modules/playwright-core> AGORA_PERF_BIN=<agora> [AGORA_PERF_WEB=<web dist>] node scripts/screenshots-office-states.mjs [outdir] [prefix]
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { connect } from 'node:net';
import { createInterface } from 'node:readline';
import { startStack } from './browser-harness.mjs';
import { openOffice } from './e2e-frame.mjs';

// ADR-0158: only an agent's own processes speak on its mesh socket; the fake adapter's `--relay-session` carries this script's calls
// from inside its tree, on `<home>/r/<agent>.sock` (as scripts/e2e-team.mjs does). The tool's answer, parsed, or `{ error }`.
async function meshTools(home, agent) {
  const relay = join(home, 'r', `${agent}.sock`);
  for (let i = 0; i < 150 && !existsSync(relay); i++) await new Promise((ok) => setTimeout(ok, 100));
  const sock = connect(relay);
  await new Promise((resolve, reject) => { sock.once('connect', resolve); sock.once('error', reject); });
  const pending = new Map();
  let next = 0;
  createInterface({ input: sock }).on('line', (line) => {
    const reply = JSON.parse(line);
    const done = pending.get(reply.id);
    if (done) { pending.delete(reply.id); done(reply); }
  });
  sock.on('error', () => {});
  const call = (method, params) => new Promise((resolve) => {
    const id = ++next;
    pending.set(id, resolve);
    sock.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
    setTimeout(() => { if (pending.delete(id)) resolve({ error: { message: 'timeout' } }); }, 15000);
  });
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'screenshots-office-states', version: '1' } });
  sock.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n');
  return {
    tool: async (name, args) => {
      const reply = await call('tools/call', { name, arguments: args });
      if (reply.error) return { error: reply.error };
      const text = reply.result.content.find((item) => item.type === 'text')?.text;
      try { return JSON.parse(text); } catch { return { error: text }; }
    },
    close: () => sock.destroy(),
  };
}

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
  // A fake agent that puts tasks on the project's board, so the floor's board wall and its counts have something to show; this script
  // makes its board calls through the agent's relay.
  writeFileSync(join(home, 'manifests', 'board-keeper.toml'), [
    'kind = "board-keeper"', 'display_name = "board-keeper"', 'version = "1"', 'min_engine = 1',
    '[adapter]', 'command = ' + JSON.stringify([agent, '--adapter', '--relay-session']), '',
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
  // The board's own task ids (t-2949 read them from `agent prompt --wait`, which prints none; a board now numbers its tasks by time,
  // `t-1796567578764000`, so they are read from each tool's answer).
  const board = await meshTools(home, keeper);
  const taskIds = [];
  for (const title of titles) {
    const made = await board.tool('task_create', { title });
    if (made.task_id) taskIds.push(made.task_id); else console.log('task_create', title, JSON.stringify(made));
  }
  for (const id of taskIds.slice(0, 3)) {
    const claimed = await board.tool('task_claim', { task_id: id });
    if (claimed.error) console.log('task_claim', id, JSON.stringify(claimed));
  }
  if (taskIds[0]) {
    const completed = await board.tool('task_complete', { task_id: taskIds[0], summary: 'done' });
    if (completed.error) console.log('task_complete', JSON.stringify(completed));
  }
  board.close();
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
    await openOffice(page);
    await page.locator('.office-viewport canvas').last().waitFor();
    await page.waitForTimeout(3500);
    // Clear the hub address confirmation on builds that show it.
    const addressLater = page.getByRole('button', { name: 'Not now', exact: true });
    if (await addressLater.isVisible()) await addressLater.click();
    await page.screenshot({ path: join(out, `${prefix}-campus-${scheme}.png`) });
    // The campus beside the right sidebar on Needs you, at 1280: the column's Needs you is one line naming who waits, which opens it.
    await page.setViewportSize({ width: 1280, height: 900 });
    const sidebar = page.locator('[data-sidebar-switch]');
    if ((await sidebar.getAttribute('aria-pressed')) !== 'true') await sidebar.click();
    const needsTab = page.locator('#rail-needs');
    if ((await needsTab.getAttribute('aria-selected')) !== 'true') await needsTab.click();
    // Beside the sidebar the stage is narrow, and the Office folds its panel there: show it (the person's own choice, kept until hidden).
    const panelShow = page.locator('.office-panel-show');
    await page.waitForTimeout(800);
    if (await panelShow.isVisible()) await panelShow.click();
    const needsLine = page.locator('[data-office-needs-sidebar] button');
    await needsLine.waitFor();
    console.log('needs line:', await needsLine.textContent());
    await page.mouse.move(0, 0);
    await page.waitForTimeout(1500);
    await page.screenshot({ path: join(out, `office-needs-sidebar-1280-${scheme}.png`) });
    await sidebar.click();
    await page.setViewportSize({ width: 1440, height: 900 });
    // The panel back to following the width (the Office keeps the choice), for the shots after this one and the next pass's reload.
    await page.evaluate(() => localStorage.removeItem('agora.office.panel'));
    await page.waitForTimeout(1500);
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

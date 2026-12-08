// The Agents list (the window's left sidebar) with agents in every state, on two machines, one in a worktree, a helper, and a closed
// one, in both themes, grouped by machine and by project: the two-line agent cards (2026-12-03; line two one fact since t-4238). Under
// the window shell an agent that needs you is listed once, first in its group (the old frame keeps a "Needs you" section on top).
// Machines and agents are throw-away; every tool kind runs the fake adapter.
//   PW_DIR=<dir with node_modules/playwright-core> AGORA_PERF_BIN=<agora> [AGORA_PERF_WEB=<web dist>] node scripts/screenshots-agents-list.mjs [outdir] [prefix]
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { mkdirSync, writeFileSync } from 'node:fs';
import { startStack } from './browser-harness.mjs';

const out = process.argv[2] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
const prefix = process.argv[3] ?? 'agents-list';
mkdirSync(out, { recursive: true });
const stack = await startStack({ viewport: { width: 1440, height: 900 }, ...(process.env.AGORA_PERF_WEB ? { web: process.env.AGORA_PERF_WEB } : {}) });
const { addNode, bin, errors, home, page, run, proj, origin } = stack;
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
try {
  const agent = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  const kinds = ['codex', 'claude-code', 'wrongstack', 'opencode-acp'];
  for (const kind of kinds) writeFileSync(join(home, 'manifests', kind + '.toml'), [
    'kind = ' + JSON.stringify(kind), 'display_name = ' + JSON.stringify(kind), 'version = "1"', 'min_engine = 1',
    '[adapter]', 'command = ' + JSON.stringify([agent, '--adapter']), '',
  ].join('\n'));
  const studio = await addNode({ id: 'studio', project: proj, hostname: 'Studio' });
  const start = (nodeRun, kind, ...more) => (nodeRun(['agent', 'start', kind, '--cwd', proj, ...more]).match(/agent-\d+/) ?? [])[0];
  const say = (nodeRun, id, text) => { try { nodeRun(['agent', 'prompt', id, text]); } catch { /* reported by the screenshots */ } };
  const ids = [start(run, 'codex'), start(run, 'claude-code', '--worktree'), start(run, 'wrongstack'), start(run, 'opencode-acp')];
  const s = start(studio.run, 'codex');
  await sleep(2500);
  say(run, ids[0], 'ask');
  say(run, ids[1], 'hold:Running the test suite');
  say(run, ids[2], 'hold:Editing src/session.rs');
  say(studio.run, s, 'ask');
  await sleep(3000);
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
    const sidebar = page.locator('[data-region="sidebar"]');
    await sidebar.waitFor();
    await page.waitForTimeout(1500);
    const box = await sidebar.boundingBox();
    const clip = box ? { x: box.x, y: box.y, width: box.width, height: Math.min(box.height, 760) } : undefined;
    await page.screenshot({ path: join(out, `${prefix}-machine-${scheme}.png`), clip });
    // The grouping: the shell's tabs (t-4238), else the old frame's segmented control.
    const by = (name) => page.getByRole('tab', { name, exact: true }).or(page.getByRole('radio', { name, exact: true })).first();
    const project = by('Project');
    if (await project.count()) {
      await project.first().click();
      await page.waitForTimeout(800);
      await page.screenshot({ path: join(out, `${prefix}-project-${scheme}.png`), clip });
      await by('Machine').click();
    }
  }
  if (errors.length) throw new Error(errors.join('\n'));
} finally {
  await stack.close();
}

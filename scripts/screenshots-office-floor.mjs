// Capture the whole-window campus, a six-agent floor, and the walk view in both themes.
// The four machines are temporary nodes. Each pictured tool kind runs the same fake adapter.
//   PW_DIR=<dir with node_modules/playwright-core> AGORA_PERF_BIN=<agora> node scripts/screenshots-office-floor.mjs [outdir]
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { mkdirSync, writeFileSync } from 'node:fs';
import { startStack } from './browser-harness.mjs';

const out = process.argv[2] ?? fileURLToPath(new URL('../docs/ux/screens', import.meta.url));
mkdirSync(out, { recursive: true });
const stack = await startStack({
  viewport: { width: 1440, height: 900 },
  ...(process.env.AGORA_PERF_WEB ? { web: process.env.AGORA_PERF_WEB } : {}),
});
const { addNode, bin, errors, home, page, run, proj, origin } = stack;
try {
  const agent = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  const kinds = ['codex', 'claude-code', 'wrongstack', 'antigravity-acp', 'opencode-acp', 'shell'];
  for (const kind of kinds) writeFileSync(join(home, 'manifests', kind + '.toml'), [
    'kind = ' + JSON.stringify(kind), 'display_name = ' + JSON.stringify(kind), 'version = "1"', 'min_engine = 1',
    '[adapter]', 'command = ' + JSON.stringify([agent, '--adapter']), '',
  ].join('\n'));
  const studio = await addNode({ id: 'studio', project: proj, hostname: 'Studio' });
  const render = await addNode({ id: 'render', project: proj, hostname: 'Render' });
  const workshop = await addNode({ id: 'workshop', project: proj, hostname: 'Workshop' });
  const start = (nodeRun, kind) => nodeRun(['agent', 'start', kind, '--cwd', proj]);
  for (const kind of kinds) start(run, kind);
  start(studio.run, 'codex');
  start(render.run, 'wrongstack');
  start(workshop.run, 'claude-code');
  for (const scheme of ['dark', 'light']) {
    await page.emulateMedia({ colorScheme: scheme });
    await page.goto(`${origin}/#/`);
    await page.reload();
    await page.getByRole('button', { name: 'Map and 3D Office' }).click();
    await page.locator('.office-viewport canvas').last().waitFor();
    await page.waitForTimeout(3300);
    await page.screenshot({ path: join(out, `office-window-campus-${scheme}.png`) });
    await page.locator('[data-point="[\\"laptop\\"]"]').first().click({ force: true });
    await page.waitForTimeout(900);
    await page.locator('[data-point^="[\\"laptop\\",\\""]').first().click({ force: true });
    await page.getByRole('button', { name: 'Walk inside' }).last().waitFor();
    await page.waitForTimeout(2200);
    await page.screenshot({ path: join(out, `office-window-floor-${scheme}.png`) });
    await page.getByRole('button', { name: 'Walk inside' }).last().click();
    await page.waitForTimeout(1100);
    await page.screenshot({ path: join(out, `office-window-walk-${scheme}.png`) });
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Walk inside' }).last().waitFor();
    await page.keyboard.press('Escape');
  }
  if (errors.length) throw new Error(errors.join('\n'));
} finally {
  await stack.close();
}

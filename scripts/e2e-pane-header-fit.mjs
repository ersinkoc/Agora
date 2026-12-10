// t-5501: measure the real agent pane in a signed-in window with a fake chat agent.
// Build apps/web and agora plus agora-fake-agent, then set PW_DIR and optionally AGORA_SCREENSHOTS.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { goPlace } from './e2e-frame.mjs';
import { startStack } from './browser-harness.mjs';

const shots = process.env.AGORA_SCREENSHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const browser = process.env.E2E_ENGINE ?? 'chromium';
const stack = await startStack({ hostname: 'laptop', fresh: true });
try {
  const { page, run, proj, origin } = stack;
  page.setDefaultTimeout(12000);
  const agentId = run(['agent', 'start', 'fake-adapter', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(agentId);
  await page.goto(origin);
  await goPlace(page, 'Agents');
  const agent = page.locator(`button[data-agent-row="laptop/${agentId}"]`);
  await agent.waitFor({ timeout: 15000 });
  if (await agent.getAttribute('aria-pressed') !== 'true') await agent.click();
  const head = page.locator('[data-pane-head]').first();
  await head.waitFor().catch(async error => { console.log((await page.locator('body').innerText()).slice(0, 1000)); throw error; });
  const failures = [];
  for (const width of [1440, 1024, 800]) {
    await page.setViewportSize({ width, height: 900 });
    for (const colorScheme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme });
      await page.evaluate(() => document.fonts.ready);
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const layout = await head.evaluate(el => {
        const name = el.querySelector('[data-pane-who-name]');
        const machine = el.querySelector('[data-pane-who-machine]');
        const labels = [...el.querySelectorAll('.pane-head__word')].filter(word => word.getBoundingClientRect().width > 0).map(word => word.textContent);
        const area = el.closest('[data-pane]');
        const states = area?.querySelectorAll('[data-pane-who-state], [data-state-pill]').length ?? 0;
        return { name: name.textContent, nameWidth: name.clientWidth, nameNeeded: name.scrollWidth, machineWidth: machine?.clientWidth, machineNeeded: machine?.scrollWidth,
          headWidth: Math.round(el.getBoundingClientRect().width), labels, states };
      });
      console.log(width, colorScheme, JSON.stringify(layout));
      if (shots) await page.screenshot({ path: join(shots, `pane-header-${browser}-${width}-${colorScheme}.png`), animations: 'disabled' });
      if (layout.nameNeeded > layout.nameWidth + 1) failures.push(`${width} ${colorScheme}: agent name is clipped`);
      if (width === 1024 && layout.machineNeeded > layout.machineWidth + 1) failures.push(`${colorScheme}: machine is clipped at 1024`);
      if (width <= 1024 && layout.labels.length) failures.push(`${width} ${colorScheme}: narrow controls still show words`);
      if (layout.states !== 1) failures.push(`${width} ${colorScheme}: expected one state, saw ${layout.states}`);
    }
  }
  assert.deepEqual(failures, []);
} finally {
  await stack.close();
}

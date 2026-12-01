// RM-13 / RM-65: a chat agent whose program keeps crashing, until the node stops starting it again, says "Ended with an error (exit code
// 3)" in the header of its own full-size view, as Home does; never "Finished". `agora-fake-agent --adapter` exits with status 3 on the
// prompt `crash`; the node restarts it up to five times, then gives up. No real agent or account. Needs the browser-harness
// prerequisites. AGORA_SCREENSHOTS=<dir> also saves the header in both themes.
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

let stack;
try {
  stack = await startStack();
  const { page, run, proj, errors } = stack;
  const local = run(['agent', 'start', 'fake-adapter', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(local, 'the fake chat agent started');
  const id = `laptop/${local}`;
  const row = () => run(['agent', 'list']).split('\n').find((l) => l.startsWith(`${local}\t`)) ?? '';
  // Crash it until the node gives up: each prompt crashes the program once; a prompt sent while it restarts is refused, and tried again.
  const end = Date.now() + 240000;
  let crashes = 0;
  // Stopped for good: not running for 25 s, longer than the node's longest wait before a restart (1, 2, 4, 8, 16 s).
  let stopped = 0;
  while (stopped < 13) {
    assert.ok(Date.now() < end, `the node did not give up on the agent after ${crashes} crashes: ${row()}`);
    if (/\trunning\b/.test(row())) {
      stopped = 0;
      try { run(['agent', 'prompt', local, 'crash']); crashes += 1; } catch { /* restarting: try again */ }
    } else stopped += 1;
    await new Promise((r) => setTimeout(r, 2000));
  }
  console.log(`after ${crashes} crash prompts: ${row()}`);

  await page.evaluate((agent) => { window.location.hash = `#/agent/${encodeURIComponent(agent)}`; }, id);
  const header = page.locator('header.ide-bar').first();
  await page.waitForFunction(() => /Ended with an error|Finished/.test(document.querySelector('header.ide-bar')?.textContent ?? ''), null, { timeout: 30000 })
    .catch(async (e) => { throw new Error(`no end state in the header: ${await header.innerText().catch(() => '(none)')}; ${e.message.split('\n')[0]}`); });
  const text = await header.innerText();
  assert.match(text, /Ended with an error \(exit code 3\)/, `the header: ${text}`);
  assert.doesNotMatch(text, /Finished/, `the header: ${text}`);

  const screenshots = process.env.AGORA_SCREENSHOTS;
  if (screenshots) {
    mkdirSync(screenshots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(screenshots, `failed-header-${theme}.png`), animations: 'disabled' });
    }
  }
  assert.deepEqual(errors, []);
  console.log('PASS: a chat agent the node stopped restarting says "Ended with an error (exit code 3)" in its own header.');
} finally {
  await stack?.close();
}

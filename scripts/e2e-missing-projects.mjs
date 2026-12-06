// ADR-0157 Amendment A: a node given a project folder it cannot open (not a git repository, or gone) runs on, and the owner's
// Projects screen lists that folder under its machine with why and what to do. Needs `target/debug/agora` and `apps/web/dist`.
// AGORA_SCREENSHOTS=<dir> also saves screenshots in both themes.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

const outside = mkdtempSync(join(tmpdir(), 'agt-missing-'));
const plain = join(outside, 'plain-folder');
mkdirSync(plain);
const gone = join(outside, 'moved-away');

let stack;
try {
  stack = await startStack({ binary: process.env.AGORA_TEST_BINARY, projects: [plain, gone] });
  const { page, errors } = stack;
  page.setDefaultTimeout(12000);
  await page.getByRole('tab', { name: /^(Projects|Projeler)$/ }).click();
  const list = page.locator('[data-missing-projects]');
  await list.waitFor();
  const folders = await list.locator('li [dir="ltr"]').allTextContents();
  assert.deepEqual(folders, [plain, gone], 'one row per folder, in the order the node was given them');
  assert.equal(await list.locator('section').count(), 1, 'under its one machine');
  assert.equal(await list.locator('button, a').count(), 0, 'a fact of the machine: nothing to start');
  assert.match(await list.textContent(), /node_projects/);
  // The node's own project still works beside them.
  await page.locator('button[data-project-id]:visible').first().waitFor();

  const screenshots = process.env.AGORA_SCREENSHOTS;
  if (screenshots) {
    mkdirSync(screenshots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(screenshots, `missing-projects-${theme}.png`), animations: 'disabled' });
    }
  }
  assert.deepEqual(errors, [], 'no page errors');
  console.log('PASS e2e-missing-projects');
} finally {
  await stack?.close();
}

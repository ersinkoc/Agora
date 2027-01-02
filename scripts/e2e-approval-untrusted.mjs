// t-6194 (#1276): answering an approval from an untrusted browser shows the trust message, command and fingerprint on that approval,
// and keeps the request answerable once the machine trusts the browser.
import assert from 'node:assert/strict';
import { pressAnswer } from './e2e-frame.mjs';
import { writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';

let stack;
try {
  stack = await startStack({ fresh: true, binary: process.env.AGORA_TEST_BINARY });
  const { page, run, home, proj, origin, bin, errors } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  writeFileSync(join(home, 'manifests/untrusted-approvals.toml'),
    `kind = "untrusted-approvals"\ndisplay_name = "Untrusted fixture"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = ${JSON.stringify([fake, '--adapter', '--scopes'])}\n`);
  const agent = run(['agent', 'start', 'untrusted-approvals', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(agent);

  // Read this browser's device id & public key for `agora node trust` later, without trusting it yet.
  await page.goto(`${origin}/#/device/device`);
  await page.waitForSelector('.codebox');
  const trustArgs = (await page.locator('.codebox').innerText()).trim().split(/\s+/);

  const dismissFloating = async () => {
    const later = page.locator('[role="dialog"], [role="alertdialog"]').getByRole('button', { name: 'Later' });
    if (await later.isVisible().catch(() => false)) await later.click();
  };

  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
  await dismissFloating();

  const input = page.locator('form textarea');
  await input.waitFor();
  await input.fill('ask:run_command echo hello');
  await page.getByRole('button', { name: 'Send', exact: true }).click();
  const card = page.locator('[data-pinned-approvals]');
  await card.waitFor();
  await dismissFloating();
  const allow = card.getByRole('button', { name: /^Allow$/ }).first();
  await allow.waitFor();
  await page.waitForFunction(() => {
    const b = [...document.querySelectorAll('[data-pinned-approvals] button')].find((x) => x.textContent?.trim() === 'Allow');
    return !!b && b.getAttribute('aria-disabled') !== 'true';
  });
  await pressAnswer(allow);

  const trustBox = card.locator('[data-approval-trust]');
  await trustBox.waitFor();
  const text = await trustBox.innerText();
  assert.match(text, /doesn't trust this browser yet/);
  // Off the PATH the command names the file in its own folder (components/startChoice.ts), as Windows has it.
  assert.match(text, /(?:agora|\.\/agora|\.\\agora\.exe) node trust --from-hub/);
  const fp = (await trustBox.locator('[data-trust-fingerprint]').innerText()).trim();
  assert.ok(fp.length > 0, 'fingerprint is shown on the approval');

  // Trust the browser on the node; the request stays answerable and Allow succeeds.
  run(['node', 'trust', trustArgs[3], trustArgs[4]]);
  await trustBox.waitFor({ state: 'hidden' });
  await dismissFloating();
  await page.waitForFunction(() => {
    const b = [...document.querySelectorAll('[data-pinned-approvals] button')].find((x) => x.textContent?.trim() === 'Allow');
    return !!b && b.getAttribute('aria-disabled') !== 'true';
  });
  await pressAnswer(allow);
  await allow.waitFor({ state: 'hidden' });
  assert.deepEqual(errors, []);
  console.log('E2E APPROVAL UNTRUSTED OK');
} finally {
  if (stack) await stack.close();
}

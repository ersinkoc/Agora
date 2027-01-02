// Approve once, always, and deny through the real web client and node, using only the fake chat agent.
// AGORA_SCREENSHOTS=<dir> saves the owner's Activity page in both themes.
import assert from 'node:assert/strict';
import { mkdirSync, writeFileSync } from 'node:fs';
import { hostname } from 'node:os';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';

let stack;
try {
  stack = await startStack({ binary: process.env.AGORA_TEST_BINARY });
  const { page, run, home, hubDir, proj, origin, bin, errors } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  writeFileSync(join(home, 'manifests/audit-approvals.toml'),
    `kind = "audit-approvals"\ndisplay_name = "Audit fixture"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = ${JSON.stringify([fake, '--adapter', '--scopes'])}\n`);
  const agent = run(['agent', 'start', 'audit-approvals', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(agent);
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
  const input = page.locator('form textarea');
  await input.waitFor();
  const requests = [
    { action: 'run_command', kind: 'run', button: /^Allow$/, outcome: 'allowed_once', label: 'Allowed once' },
    { action: 'read_file', kind: 'read', button: /^Allow always/, outcome: 'allowed_always', label: 'Allowed always' },
    { action: 'write_file', kind: 'edit', button: /^Deny$/, outcome: 'denied', label: 'Denied' },
  ];
  for (const [i, request] of requests.entries()) {
    await input.fill(`ask:${request.action} FIXTURE_RAW_ACTION|FIXTURE_PRIVATE_DETAIL_${i}`);
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    const card = page.locator('[data-pinned-approvals]');
    const button = card.getByRole('button', { name: request.button }).first();
    await button.click();
    await button.waitFor({ state: 'hidden' });
  }

  await page.goto(`${origin}/#/audit`);
  await page.getByRole('heading', { name: 'Activity log' }).waitFor();
  for (const { label } of requests) {
    const row = page.locator('#settings-audit li').filter({ has: page.getByText(label, { exact: true }) });
    await row.waitFor();
    // The window names the machine as everywhere else, by its name, not by its id ('laptop', which the export below keeps).
    const said = await row.innerText();
    assert.match(said, new RegExp(`Owner[\\s\\S]*${agent}`));
    assert.ok(said.slice(said.indexOf(agent)).includes(hostname()), said);
    const request = await row.getByText(`from ${agent}`, { exact: false }).boundingBox();
    const outcome = await row.getByText(label, { exact: true }).boundingBox();
    assert.ok(request && outcome && Math.abs(request.y - outcome.y) <= 2, `${label} is inline with the request`);
  }
  assert.doesNotMatch(await page.locator('main').innerText(), /FIXTURE_(RAW_ACTION|PRIVATE_DETAIL)/);
  assert.deepEqual(errors, []);

  const exported = run(['hub', 'audit', 'export', '--hub-dir', hubDir]);
  assert.doesNotMatch(exported, /FIXTURE_(RAW_ACTION|PRIVATE_DETAIL)/);
  const rows = exported.trim().split('\n').map(line => JSON.parse(line));
  const decisions = rows.filter(row => row.action.startsWith('approval.decision.'));
  assert.deepEqual(decisions.map(row => [row.action, row.outcome]),
    requests.map(row => [`approval.decision.${row.kind}`, row.outcome]));
  assert.equal(rows.filter(row => row.action === 'ApprovalResolve' && row.outcome === 'ok').length, requests.length);
  for (const row of decisions) {
    assert.equal(row.agent_id, agent);
    assert.equal(row.node, 'laptop');
    assert.equal(row.who, 'owner');
    assert.ok(row.signer_device_id);
  }

  const screenshots = process.env.AGORA_SCREENSHOTS;
  if (screenshots) {
    mkdirSync(screenshots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction(mode => document.documentElement.dataset.theme === mode, theme);
      // Wait out the theme transition before capture.
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(screenshots, `audit-approval-decisions-${theme}.png`), animations: 'disabled' });
    }
  }
  console.log('PASS: Activity and export show attributed approval decisions without request text.');
} finally {
  await stack?.close();
}

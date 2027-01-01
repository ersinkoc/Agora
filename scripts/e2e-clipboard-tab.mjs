// t-6188 step 5: the Clipboard tab across two devices of one person (two independent browser profiles, the production hub). A copy made
// in one window (the agent draft's right-click Copy) goes on its own, sealed, to the other device, where one click pastes it into the
// terminal used last, through that terminal's own paste; a copy that looks like a secret stays until its own Send; Remove on the other
// device takes an item off every device (ADR-0164 Amendment B).
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chrome> node scripts/e2e-clipboard-tab.mjs
import assert from 'node:assert/strict';
import { pressAnswer } from './e2e-frame.mjs';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

const dialog = (page) => page.getByRole('dialog', { name: 'Clipboard', exact: true });
const dialogButton = (page, name) => dialog(page).getByRole('button', { name, exact: true });
async function openDialog(page) {
  await page.keyboard.press('Control+Shift+k');
  const menu = page.getByRole('dialog').getByRole('combobox');
  await menu.fill('Clipboard');
  await menu.press('Enter');
  await dialog(page).waitFor();
}
const until = async (check, what, ms = 20_000) => {
  for (const end = Date.now() + ms; Date.now() < end;) {
    if (await check()) return;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`timed out: ${what}`);
};

const fixture = mkdtempSync(join(tmpdir(), 'agora-clipboard-tab-'));
const trace = join(fixture, 'terminal');
const logger = join(fixture, 'terminal.mjs');
writeFileSync(trace, '');
writeFileSync(logger, `
  import { appendFileSync } from 'node:fs';
  process.stdin.setRawMode(true);
  process.stdin.on('data', (data) => appendFileSync(process.argv[2], data));
  process.stdout.write('Clipboard tab fixture ready');
`);

let stack;
try {
  // The machine is named `laptop`, as the copy's origin is checked below: without HOSTNAME a node names itself from the system's host
  // name (#1274, d1e8a78fc), which differs on every machine this runs on.
  stack = await startStack({ hostname: 'laptop', shellLaunch: [process.execPath, logger, trace] });
  const { page: sender, run, origin, hubDir, proj, errors } = stack;
  const second = await sender.context().browser().newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } });
  const receiver = await second.newPage();
  globalThis.receiverPage = receiver;
  receiver.on('pageerror', (error) => errors.push(error.message));
  await receiver.goto(origin);
  const code = run(['hub', 'login', '--hub-dir', hubDir]).match(/app: (\S+) \(/)[1];
  await receiver.locator('input').fill(code);
  await receiver.locator('button[type=submit]').click();
  await receiver.getByText('Start an agent', { exact: true }).first().waitFor();

  // Both devices join the shared clipboard and check each other's code (ADR-0164's own window).
  await openDialog(sender);
  await dialogButton(sender, 'Enable on this device').click();
  await dialog(sender).getByText('Your shared clipboard is empty.').waitFor();
  await openDialog(receiver);
  await dialogButton(receiver, 'Enable on this device').click();
  await dialog(receiver).getByText('Match this code on an approved device to finish setup.').waitFor();
  const receiverCode = await dialog(receiver).locator('code').innerText();
  await dialogButton(sender, 'Refresh').click();
  await dialog(sender).getByText(receiverCode, { exact: true }).waitFor();
  await dialogButton(sender, 'The codes match').click();
  await dialogButton(receiver, 'Refresh').click();
  await dialog(receiver).getByText('Your shared clipboard is empty.').waitFor();
  await dialogButton(receiver, 'The codes match').click();
  await dialogButton(sender, 'Close').click();
  await dialogButton(receiver, 'Close').click();

  const fake = run(['agent', 'start', 'fake-adapter', '--cwd', proj]).match(/agent-\d+/)?.[0];
  const shell = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(fake && shell);

  // The sender copies from its agent draft with the right-click Copy.
  // Home: each agent is a tab of the panes, beside the side panel and its Clipboard tab.
  const openPane = async (page, name) => {
    await page.goto(`${origin}/#/`);
    const tab = page.locator('[role=tab][id^="tab-"]').filter({ hasText: name });
    // A window with no pane open yet opens the agent from its row in the agents list.
    await page.getByText(new RegExp(`^${name} · `)).first().waitFor();
    if (!(await tab.count())) await page.getByText(new RegExp(`^${name} · `)).first().click();
    await tab.first().waitFor();
    await tab.first().click();
  };
  // Home opens its sidebar as the quiet column (ADR-0024 Amendment D, move 2): the panel icon's next click shows the subjects.
  const clipboardTab = async (page) => {
    if (await page.locator('[data-home-quiet]').count()) await page.locator('[data-sidebar-switch]').click();
    await page.locator('#rail-clipboard').click();
  };
  await openPane(sender, 'fake-adapter');
  const draft = sender.getByRole('textbox', { name: 'What should it do?', exact: true })
    .or(sender.getByRole('combobox', { name: 'What should it do?', exact: true }));
  await draft.waitFor();
  const copyFromDraft = async (text) => {
    await draft.fill(text);
    await draft.focus();
    await draft.selectText();
    await draft.click({ button: 'right' });
    await sender.getByRole('menu').getByRole('menuitem', { name: 'Copy', exact: true }).click();
  };
  const plain = 'kubectl get pods -n staging';
  await copyFromDraft(plain);
  await clipboardTab(sender);
  const senderTab = sender.locator('#inspector-panel');
  const senderRow = (text) => senderTab.locator('[data-clipboard-item^="c:"]').filter({ hasText: text });
  await senderRow(plain).waitFor();
  assert.equal(await senderTab.locator('[data-clipboard-send] [role=switch]').getAttribute('aria-checked'), 'true', 'sending is on once enrolled');
  await senderRow(plain).locator('[data-clipboard-sent]').waitFor();

  // The receiver: its terminal used last, then the tab; the copy is there, and one click pastes it through the terminal's own paste.
  await openPane(receiver, 'shell');
  await receiver.locator('.xterm-rows').getByText('Clipboard tab fixture ready', { exact: false }).waitFor();
  await receiver.locator('.xterm-helper-textarea').locator('visible=true').first().focus();
  await clipboardTab(receiver);
  const receiverTab = receiver.locator('#inspector-panel');
  const shared = receiverTab.locator('[data-clipboard-shared] [data-clipboard-item]');
  const item = shared.filter({ hasText: plain });
  await item.waitFor({ timeout: 20_000 });
  assert.match(await item.innerText(), /laptop · /, 'the copy says where it was made');
  const paste = item.locator('[data-clipboard-paste]');
  assert.match(await paste.innerText(), /^Paste into /);
  await paste.click();
  const typing = receiver.locator('[data-typing-bar]');
  if (await typing.count()) await pressAnswer(typing.getByRole('button', { name: 'Allow', exact: true }));
  await until(() => readFileSync(trace, 'utf8').includes(plain), 'the terminal gets the pasted text');
  assert.equal(readFileSync(trace, 'utf8').replace(/\x1b\[20[01]~/g, ''), plain, 'only the pasted text reaches the terminal');
  await item.getByText(/^Pasted into /).waitFor();
  writeFileSync(trace, '');

  // A secret-looking copy is masked and not sent on its own; its own Send sends it.
  const secret = `export GITHUB_TOKEN=ghp_${'aB3dE6gH9jK2mN5pQ8sT1vW4yZ7cF0hJ3lM6'}`;
  await copyFromDraft(secret);
  const secretRow = senderTab.locator('[data-clipboard-item^="c:"]').first();
  await secretRow.locator('[data-masked]').waitFor();
  assert.equal(await secretRow.locator('[data-clipboard-sent]').count(), 0, 'a secret-looking copy is not sent on its own');
  await receiver.waitForTimeout(11_000);
  assert.equal(await shared.count(), 1, 'the other device has only the ordinary copy');
  await secretRow.getByRole('button', { name: 'More for this copy', exact: true }).click();
  await sender.getByRole('menu').getByRole('menuitem', { name: 'Send to my other devices', exact: true }).click();
  await secretRow.getByText('Sent to your other devices.').waitFor();
  await until(async () => await shared.count() === 2, 'the sent secret reaches the other device', 15_000);
  assert.equal(await shared.first().locator('[data-masked]').count(), 1, 'it stays masked there too');

  // Remove on the receiver takes the item off every device (ADR-0164 Amendment B, `clipboard.remove.v1`): gone from this tab at once,
  // and from the hub, so the shared clipboard's own window, which lists what the hub holds, no longer shows it either.
  await item.getByRole('button', { name: 'More for this copy', exact: true }).click();
  await receiver.getByRole('menu').getByRole('menuitem', { name: 'Remove', exact: true }).click();
  await until(async () => await shared.filter({ hasText: plain }).count() === 0, 'Remove takes it off this device');
  await openDialog(receiver);
  // Only the sent secret is left there (one row once the list has loaded; none before), and not the removed copy.
  // (A list read before the remove reached the hub still has both: asked again.)
  await until(async () => {
    const rows = await dialog(receiver).locator('li').count();
    if (rows === 2) await dialogButton(receiver, 'Refresh').click();
    return rows === 1;
  }, 'the hub lists the one item left', 15_000);
  assert.equal(await dialog(receiver).getByText(plain, { exact: false }).count(), 0, 'Remove takes it off the hub too');
  await dialogButton(receiver, 'Close').click();

  // Sending turned off: an ordinary copy stays in the window.
  await senderTab.locator('[data-clipboard-send] [role=switch]').click();
  const kept = 'git log --oneline -3';
  await copyFromDraft(kept);
  await senderRow(kept).waitFor();
  await receiver.waitForTimeout(11_000);
  assert.equal(await receiverTab.locator('[data-clipboard-shared] [data-clipboard-item]').filter({ hasText: kept }).count(), 0, 'nothing is sent with sending off');
  assert.equal(await senderRow(kept).locator('[data-clipboard-sent]').count(), 0);

  assert.deepEqual(errors, []);
  console.log('PASS: a copy goes to the other device on its own and pastes into its terminal; a secret only by its Send; Remove takes it off every device; sending off keeps copies here.');
} catch (error) {
  if (process.env.E2E_FAIL_SHOT) {
    await stack?.page.screenshot({ path: `${process.env.E2E_FAIL_SHOT}-sender.png` }).catch(() => {});
    await globalThis.receiverPage?.screenshot({ path: `${process.env.E2E_FAIL_SHOT}-receiver.png` }).catch(() => {});
  }
  throw error;
} finally {
  await stack?.close();
  rmSync(fixture, { recursive: true, force: true });
}

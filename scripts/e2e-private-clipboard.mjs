// ADR-0164: two independent browser profiles, the production hub, and one fake chat agent.
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

const clipboard = (page) => page.getByRole('dialog', { name: 'Clipboard', exact: true });
const clipboardButton = (page, name) => clipboard(page).getByRole('button', { name, exact: true });
async function openClipboard(page) {
  await page.keyboard.press('Control+Shift+k');
  const menu = page.getByRole('dialog').getByRole('combobox');
  await menu.fill('Clipboard');
  await menu.press('Enter');
  await clipboard(page).waitFor();
}
const close = (page) => clipboardButton(page, 'Close').click();
const click = (page, name) => clipboardButton(page, name).click();
const refresh = (page) => click(page, 'Refresh');

const fixture = mkdtempSync(join(tmpdir(), 'agora-clipboard-'));
const trace = join(fixture, 'terminal');
const logger = join(fixture, 'terminal.mjs');
writeFileSync(trace, '');
writeFileSync(logger, `
  import { appendFileSync } from 'node:fs';
  process.stdin.setRawMode(true);
  process.stdin.on('data', (data) => appendFileSync(process.argv[2], data));
  process.stdout.write('Clipboard fixture ready');
`);

process.env.AGORA_TEST_CLIPBOARD = '1';
let stack;
try {
  stack = await startStack({ shellLaunch: [process.execPath, logger, trace] });
  const { page: sender, run, origin, hubDir, proj, errors } = stack;
  const second = await sender.context().browser().newContext({ ignoreHTTPSErrors: true });
  const receiver = await second.newPage();
  receiver.on('pageerror', (error) => errors.push(error.message));
  await receiver.goto(origin);
  const code = run(['hub', 'login', '--hub-dir', hubDir]).match(/app: (\S+) \(/)[1];
  await receiver.locator('input').fill(code);
  await receiver.locator('button[type=submit]').click();
  await receiver.getByText('Start an agent', { exact: true }).first().waitFor();

  await openClipboard(sender);
  await click(sender, 'Enable on this device');
  await clipboard(sender).getByText('Your shared clipboard is empty.').waitFor();
  await openClipboard(receiver);
  await click(receiver, 'Enable on this device');
  await clipboard(receiver).getByText('Match this code on an approved device to finish setup.').waitFor();
  const receiverCode = await clipboard(receiver).locator('code').innerText();
  await refresh(sender);
  await clipboard(sender).getByText(receiverCode, { exact: true }).waitFor();
  await click(sender, 'The codes match');
  await refresh(receiver);
  await clipboard(receiver).getByText('Your shared clipboard is empty.').waitFor();

  const text = 'From the other profile…\nİkinci satır 🌍';
  await clipboard(sender).getByRole('textbox', { name: 'Paste text to share' }).fill(text);
  await click(sender, 'Add to clipboard');
  await clipboard(sender).getByText('From the other profile…', { exact: false }).waitFor();
  await refresh(receiver);
  await click(receiver, 'Open item');
  const opened = clipboard(receiver).getByRole('textbox', { name: 'Open item' });
  assert.equal(await opened.inputValue(), text);

  const fake = run(['agent', 'start', 'fake-adapter', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(fake);
  await close(receiver);
  await receiver.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${fake}`)}`);
  const draft = receiver.getByRole('textbox', { name: 'What should it do?', exact: true })
    .or(receiver.getByRole('combobox', { name: 'What should it do?', exact: true }));
  await draft.waitFor();
  await draft.focus();
  await openClipboard(receiver);
  await click(receiver, 'Open item');
  await click(receiver, 'Paste here');
  assert.equal(await draft.inputValue(), text, 'paste changes only the draft');

  const remote = await stack.addNode({ id: 'clipboard-node', project: proj, policy: 'signed_commands = terminal.input\n' });
  const shell = remote.run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(shell);
  await receiver.goto(`${origin}/#/device/device`);
  await receiver.locator('.codebox').waitFor();
  const trust = (await receiver.locator('.codebox').innerText()).trim().split(/\s+/);
  remote.run(['node', 'trust', trust[3], trust[4]]);
  const remoteRoute = `${origin}/#/agent/${encodeURIComponent(`clipboard-node/${shell}`)}`;
  const terminal = receiver.locator('.xterm-helper-textarea');
  const confirm = receiver.getByRole('alertdialog');
  const startTerminalPaste = async () => {
    await receiver.goto(remoteRoute);
    await receiver.locator('.xterm-rows').getByText('Clipboard fixture ready', { exact: false }).waitFor();
    await receiver.bringToFront();
    await terminal.focus();
    await openClipboard(receiver);
    await click(receiver, 'Open item');
    await click(receiver, 'Paste here');
    await confirm.waitFor();
    assert.equal(readFileSync(trace, 'utf8'), '', 'terminal stays empty before confirmation');
  };
  await startTerminalPaste();
  await receiver.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${fake}`)}`);
  await draft.waitFor();
  await confirm.waitFor({ state: 'hidden' });
  assert.equal(readFileSync(trace, 'utf8'), '', 'switching panes sends no terminal bytes');

  await startTerminalPaste();
  await confirm.getByRole('button', { name: 'Paste', exact: true }).click();
  await clipboard(receiver).getByText('That field or terminal is no longer available.', { exact: false }).waitFor();
  assert.equal(readFileSync(trace, 'utf8'), '', 'the refused paste sends no terminal bytes');
  const typing = receiver.locator('[data-typing-bar]');
  assert.equal(await typing.count(), 0, 'the refused paste does not request a typing grant');
  await close(receiver);
  await terminal.focus();
  await receiver.keyboard.type('x');
  await typing.getByRole('button', { name: 'Allow', exact: true }).click();
  for (let attempt = 0; attempt < 50 && !readFileSync(trace).length; attempt++) await new Promise((resolve) => setTimeout(resolve, 100));
  assert.equal(readFileSync(trace, 'utf8'), 'x', 'the allowed typing queue contains only the explicitly typed marker');
  writeFileSync(trace, '');

  await startTerminalPaste();
  await confirm.getByRole('button', { name: 'Paste', exact: true }).click();
  for (let attempt = 0; attempt < 50 && !readFileSync(trace).length; attempt++) await new Promise((resolve) => setTimeout(resolve, 100));
  assert.equal(readFileSync(trace, 'utf8'), text.replaceAll('\n', '\r'), 'only the selected remote PTY receives the text');

  const screenshots = process.env.AGORA_SCREENSHOTS;
  if (screenshots) {
    mkdirSync(screenshots, { recursive: true });
    await openClipboard(receiver);
    for (const width of [1440, 1024, 390]) {
      await receiver.setViewportSize({ width, height: width === 390 ? 844 : 900 });
      for (const theme of ['light', 'dark']) {
        await receiver.emulateMedia({ colorScheme: theme });
        await receiver.waitForFunction((wanted) => document.documentElement.dataset.theme === wanted, theme);
        await receiver.screenshot({ path: join(screenshots, `clipboard-${width}-${theme}.png`), animations: 'disabled' });
      }
    }
    await close(receiver);
  }

  await click(sender, 'Clear clipboard');
  await clipboard(sender).getByText('Your shared clipboard is empty.').waitFor();
  await openClipboard(receiver);
  await clipboard(receiver).getByText('Your shared clipboard is empty.').waitFor();
  assert.deepEqual(errors, []);
  console.log('PASS: independent profiles, matched enrollment, encrypted transfer, draft and remote terminal paste, and clear.');
} finally {
  await stack?.close();
  rmSync(fixture, { recursive: true, force: true });
}

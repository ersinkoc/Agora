// ADR-0164: two independent browser profiles, the production hub, and one fake chat agent.
import assert from 'node:assert/strict';
import { pressAnswer } from './e2e-frame.mjs';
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

const screenshots = process.env.AGORA_SCREENSHOTS;
async function captureClipboard(page, stem, widths = [1440, 1024, 390]) {
  if (!screenshots) return;
  mkdirSync(screenshots, { recursive: true });
  for (const width of widths) {
    const height = width === 390 ? 844 : 900;
    await page.setViewportSize({ width, height });
    for (const theme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((wanted) => document.documentElement.dataset.theme === wanted, theme);
      await page.screenshot({ path: join(screenshots, `${stem}-${width}-${theme}.png`), animations: 'disabled' });
    }
  }
  await page.setViewportSize({ width: 1440, height: 900 });
}

const fixture = mkdtempSync(join(tmpdir(), 'agora-clipboard-'));
const trace = join(fixture, 'terminal');
const logger = join(fixture, 'terminal.mjs');
const offerText = 'Reviewed terminal clipboard fixture';
writeFileSync(trace, '');
writeFileSync(logger, `
  import { appendFileSync } from 'node:fs';
  process.stdin.setRawMode(true);
  process.stdin.on('data', (data) => {
    if (data.length === 1 && data[0] === 126) {
      process.stdout.write(String.fromCharCode(27) + ']52;c;' + '${Buffer.from(offerText).toString('base64')}' + String.fromCharCode(7));
      return;
    }
    appendFileSync(process.argv[2], data);
  });
  process.stdout.write('Clipboard fixture ready');
`);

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
  // Pin the first device on the second one before sharing in the reverse direction.
  await click(receiver, 'The codes match');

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
    if (receiver.url() !== remoteRoute) await receiver.goto(remoteRoute);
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
  await pressAnswer(typing.getByRole('button', { name: 'Allow', exact: true }));
  for (let attempt = 0; attempt < 50 && !readFileSync(trace).length; attempt++) await new Promise((resolve) => setTimeout(resolve, 100));
  assert.equal(readFileSync(trace, 'utf8'), 'x', 'the allowed typing queue contains only the explicitly typed marker');
  writeFileSync(trace, '');

  await startTerminalPaste();
  await confirm.getByRole('button', { name: 'Paste', exact: true }).click();
  for (let attempt = 0; attempt < 50 && !readFileSync(trace).length; attempt++) await new Promise((resolve) => setTimeout(resolve, 100));
  assert.equal(readFileSync(trace, 'utf8'), text.replaceAll('\n', '\r'), 'only the selected remote PTY receives the text');

  await terminal.focus();
  await receiver.keyboard.type('~');
  const share = receiver.getByRole('button', { name: 'Copy to your devices', exact: true });
  await share.waitFor();
  await captureClipboard(receiver, 'terminal-copy-offer', [1440, 1024]);
  await share.click();
  const stagedText = clipboard(receiver).getByRole('textbox', { name: 'Text to share' });
  assert.equal(await stagedText.inputValue(), offerText);
  assert.equal(await stagedText.getAttribute('readonly'), '');
  const sourceLabel = (await clipboard(receiver).locator('p').filter({ hasText: /^From / }).innerText()).slice(5);
  assert.ok(sourceLabel);
  await close(receiver);
  await refresh(sender);
  assert.equal(await clipboard(sender).getByText(offerText, { exact: true }).count(), 0, 'dismissing the preview did not send an item');

  await share.click();
  await stagedText.waitFor();
  await captureClipboard(receiver, 'clipboard-offer');
  await click(receiver, 'Add to clipboard');
  await clipboard(receiver).getByRole('listitem').filter({ hasText: offerText }).waitFor();
  const senderOffer = clipboard(sender).getByRole('listitem').filter({ hasText: offerText });
  await refresh(sender);
  await senderOffer.getByText(sourceLabel, { exact: true }).waitFor();
  await senderOffer.getByRole('button', { name: 'Open item', exact: true }).click();
  assert.equal(await clipboard(sender).getByRole('textbox', { name: 'Open item' }).inputValue(), offerText);

  if (screenshots) await captureClipboard(sender, 'clipboard');

  await click(sender, 'Clear clipboard');
  await clipboard(sender).getByText('Your shared clipboard is empty.').waitFor();
  await openClipboard(receiver);
  await clipboard(receiver).getByText('Your shared clipboard is empty.').waitFor();
  assert.deepEqual(errors, []);
  console.log('PASS: independent profiles, matched enrollment, encrypted transfer, draft and remote terminal paste, confirmed terminal offer with source, and clear.');
} finally {
  await stack?.close();
  rmSync(fixture, { recursive: true, force: true });
}

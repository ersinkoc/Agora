// A throw-away hub/node and a real terminal under signed_commands = terminal.input.
// Run after building the web app, with PW_DIR as for scripts/e2e-browser.mjs.
import assert from 'node:assert/strict';
import { once, EventEmitter } from 'node:events';
import { agora } from '../apps/web/src/gen/agora.js';
import { decodeFrame, STREAM_COMMANDS } from '../apps/web/src/net/frame.ts';
import { startStack } from './browser-harness.mjs';

// The program below is python3 with termios, which Windows does not have (t-3324).
if (process.platform === 'win32') {
  console.log('skipped: the program needs python3 with termios (Linux or macOS)');
  process.exit(0);
}

// A program that enables focus reports and asks for DA and CPR. The first real keystroke asks for CPR again, now under the grant.
// The tty is raw so the first keystroke and each terminal response reach the program without a newline.
const program = String.raw`
import os, select, termios, tty
previous = termios.tcgetattr(0)
try:
    tty.setraw(0)
    os.write(1, b'\x1b[?1004hready\r\n')
    seen = b''
    after_key = False
    # Asked again every half second until a key comes: a window that subscribes later gets a repaint, not the first question, so a
    # question asked only at start may never reach it.
    while True:
        if not after_key:
            os.write(1, b'\x1b[c\x1b[6n')
        ready, _, _ = select.select([0], [], [], 0.5)
        if not ready:
            continue
        got = os.read(0, 256)
        if not got:
            break
        seen += got
        if not after_key and b'a' in seen:
            after_key = True
            seen = b''
            os.write(1, b'key received\r\n\x1b[6n')
        if after_key and seen.endswith(b'R'):
            os.write(1, b'reply received\r\n')
finally:
    termios.tcsetattr(0, termios.TCSANOW, previous)
`;

let stack;
try {
  stack = await startStack({ shellLaunch: ['python3', '-c', program], nodePolicy: 'signed_commands = terminal.input\n' });
  const { page, start, errors } = stack;
  const responses = [];
  const signals = new EventEmitter();
  page.on('websocket', (socket) => {
    const requests = new Map();
    socket.on('framesent', ({ payload }) => {
      if (typeof payload === 'string') return;
      const frame = decodeFrame(payload);
      if (frame?.streamId !== STREAM_COMMANDS || frame.kind !== 0) return;
      const request = agora.v1.CommandRequest.decode(frame.payload);
      if (request.terminalInput) requests.set(request.requestId, Buffer.from(request.terminalInput.data ?? []).toString());
    });
    socket.on('framereceived', ({ payload }) => {
      if (typeof payload === 'string') return;
      const frame = decodeFrame(payload);
      if (frame?.streamId !== STREAM_COMMANDS || frame.kind !== 1) return;
      const reply = agora.v1.CommandResponse.decode(frame.payload);
      const input = requests.get(reply.requestId);
      if (input === undefined) return;
      requests.delete(reply.requestId);
      responses.push({ input, code: reply.err?.code });
      signals.emit('response');
    });
  });
  const until = async (predicate) => {
    const signal = AbortSignal.timeout(10_000);
    try {
      while (!predicate()) await once(signals, 'response', { signal });
    } catch (e) {
      console.error('responses so far:', JSON.stringify(responses));
      console.error('screen:', JSON.stringify(await page.locator('.xterm-rows').first().innerText().catch(() => '?')));
      throw e;
    }
  };
  const denied = 'approval.grant_required';
  const refused = (pattern) => responses.some(({ input, code }) => code === denied && pattern.test(input));
  // Capture the websocket opened by the reload, including the input command responses from the node.
  await page.reload();
  await start('Shell');
  const dialog = page.getByRole('dialog').filter({ hasText: /Allow typing/ });
  await page.locator('.xterm-helper-textarea').waitFor({ state: 'attached' });
  await until(() => refused(/\x1b\[\??[\d;]+c/) && refused(/\x1b\[\d+;\d+R/) && refused(/\x1b\[[IO]/));
  // At least one more round of the program's questions (every 0.5 s), so a dialog the page would open a little late is seen.
  const seen = responses.length;
  await until(() => responses.length >= seen + 2);
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.equal(await dialog.count(), 0, 'a focus, DA or CPR refusal opened the typing grant dialog');
  console.log('Automatic focus, DA and CPR replies were refused without a dialog.');

  await page.focus('.xterm-helper-textarea');
  await page.keyboard.press('a');
  await dialog.waitFor();
  assert.ok(refused(/^a$/), 'the actual keystroke triggered the typing grant');
  await dialog.getByRole('button', { name: 'Allow for 1 hour' }).click();
  await page.getByText('reply received', { exact: true }).waitFor();
  assert.ok(responses.some(({ input, code }) => input === 'a' && !code), 'the keystroke was retried with the grant');
  assert.ok(responses.some(({ input, code }) => /\x1b\[\d+;\d+R/.test(input) && !code), 'the subsequent CPR reached the program');
  assert.deepEqual(errors, []);
  console.log('Typing asked for a grant. After Allow, both the retried keystroke and the next automatic reply reached the program.');
} finally {
  await stack?.close();
}

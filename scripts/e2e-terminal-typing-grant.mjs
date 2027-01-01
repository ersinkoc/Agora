// A throw-away hub/node and a real terminal under signed_commands = terminal.input.
// Run after building the web app, with PW_DIR as for scripts/e2e-browser.mjs.
import assert from 'node:assert/strict';
import { pressAnswer } from './e2e-frame.mjs';
import { once, EventEmitter } from 'node:events';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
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
import os, re, select, termios, tty
previous = termios.tcgetattr(0)
try:
    tty.setraw(0)
    os.write(1, b'\x1b[?1004hready\r\n')
    seen = b''
    letters = b''
    told = False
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
        # The letters typed, in the order the program read them, once three have come (t-3728: what Allow released, in order).
        # (The terminal's own replies are left out: a DA reply ends in 'c'.)
        letters += bytes(c for c in re.sub(rb'\x1b\[[0-9;?]*[A-Za-z]', b'', got) if 97 <= c <= 122)
        if len(letters) >= 3 and not told:
            told = True
            os.write(1, b'typed ' + letters[:3] + b'\r\n')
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
  const grantLists = [];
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
      // t-5452: the machine's grant lists, to compare with what the window wrote down as signed.
      const listed = reply.ok?.grantList?.grants;
      if (listed) {
        grantLists.push(listed.filter((g) => Number(g.expiresAtMs) > 0).map((g) => ({ id: g.grantId, scope: g.scope, commands: [...g.commands],
          end: Number(g.expiresAtMs), signer: g.signerDeviceId })));
        signals.emit('response');
      }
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
  // t-5452: the grant the bar's Allow signed is written down in this browser exactly as the machine then lists it: the same signer,
  // reach and end, and its typing commands as the machine spells them out (ADR-0041 Amendment A), so Extend and the restore card offer
  // it again; one this window ended is no longer written down.
  // The typing class as a machine lists it: the node's TERMINAL_INPUT (grants.rs), mirrored by the window's TYPING_CLASS (typingGrant.ts);
  // agent.attach joined it with ADR-0199 (an image sent to an agent is a file written for it).
  const TYPING = ['terminal.input', 'agent.prompt', 'task.dispatch', 'agent.attach'];
  const records = () => page.evaluate(() => JSON.parse(localStorage.getItem('agora.typing.signed.v1') ?? '[]'));
  const listedAsSigned = async (reach) => {
    await until(() => grantLists.at(-1)?.some((g) => reach.test(g.scope)));
    const listed = grantLists.at(-1).find((g) => reach.test(g.scope));
    const record = (await records()).find((r) => r.i === listed.id);
    assert.ok(record, `no record of the grant just signed: ${JSON.stringify({ listed, records: await records() })}`);
    assert.deepEqual({ signer: record.d, scope: record.s, end: record.e }, { signer: listed.signer, scope: listed.scope, end: listed.end },
      'the record is not the grant the machine lists');
    assert.ok(record.c.length > 0 && record.c.every((c) => TYPING.includes(c)), `the bar signed more than typing: ${record.c}`);
    assert.deepEqual([...listed.commands].sort(), [...new Set([...record.c, ...TYPING])].sort(), 'the machine lists other commands than signed');
    return listed;
  };
  const refused = (pattern) => responses.some(({ input, code }) => code === denied && pattern.test(input));
  // Capture the websocket opened by the reload, including the input command responses from the node.
  await page.reload();
  await start('Shell');
  // t-3728: typing is asked in the terminal's own bar, never in a dialog over the window.
  const dialog = page.getByRole('dialog');
  const bar = page.locator('[data-typing-bar]');
  await page.locator('.xterm-helper-textarea').waitFor({ state: 'attached' });
  await until(() => refused(/\x1b\[\??[\d;]+c/) && refused(/\x1b\[\d+;\d+R/) && refused(/\x1b\[[IO]/));
  // At least one more round of the program's questions (every 0.5 s), so a dialog the page would open a little late is seen.
  const seen = responses.length;
  await until(() => responses.length >= seen + 2);
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.equal(await dialog.count(), 0, 'a focus, DA or CPR refusal opened a dialog');
  assert.equal(await bar.count(), 0, 'a focus, DA or CPR refusal asked to allow typing');
  console.log('Automatic focus, DA and CPR replies were refused without asking.');

  // Three keys typed at once: the first is refused, the others wait with it, and all three reach the program in order after Allow.
  await page.focus('.xterm-helper-textarea');
  await page.keyboard.type('abc');
  await bar.waitFor();
  assert.ok(refused(/^a$/), 'the actual keystroke triggered the typing question');
  await page.getByText(/3 keys are waiting/).waitFor();
  assert.equal(await dialog.count(), 0, 'typing opened a dialog over the window');
  await pressAnswer(bar.getByRole('button', { name: 'Allow', exact: true }));
  await page.getByText('reply received', { exact: true }).waitFor();
  // What the program read, not only the order of the machine's answers: the three keys reached it as typed.
  await page.getByText(/^typed [a-z]{3}$/).waitFor();
  assert.equal(await page.getByText('typed abc', { exact: true }).count(), 1, 'the program read the keys out of the order typed');
  await until(() => responses.filter(({ input, code }) => /^[abc]$/.test(input) && !code).length === 3);
  // The machine's answers may come back in another order than the keys went (a, c, b was seen); the order that counts is the
  // program's, checked above.
  assert.deepEqual(responses.filter(({ input, code }) => /^[abc]$/.test(input) && !code).map(({ input }) => input).sort(), ['a', 'b', 'c'],
    'every key typed before Allow reached the program');
  assert.equal(await bar.count(), 0, 'the bar stayed after Allow');
  // t-4403: the grant just given (this agent, the bar's default) is a slim line at the bottom of the agent's view (here its full-size
  // view; a pane in the window draws it the same way, layout/paneTyping.test.tsx), under the terminal, and nothing about typing is in
  // a pane's strip or head.
  const grantLine = page.locator('[data-pane-typing] [data-typing-grant]');
  await grantLine.waitFor();
  assert.match(await grantLine.innerText(), /You can type/);
  const agentGrant = await listedAsSigned(/^agent:/);
  const term = await page.locator('.xterm').first().boundingBox();
  const line = await grantLine.boundingBox();
  assert.ok(term && line && line.y >= term.y + term.height - 1, `the typing grant is not under the terminal: ${JSON.stringify({ term, line })}`);
  assert.equal(await page.locator('.pane-bar [data-typing-grant], [data-pane-head] [data-typing-grant]').count(), 0, 'the typing grant is in the pane\'s head');
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name, clip) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((mode) => document.documentElement.dataset.theme === mode, theme);
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(shots, `${name}-${theme}.png`), clip: await clip(), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: null });
  };
  // In the window, the agent's pane draws it the same way: the pane's last line, under its terminal.
  const focusHash = await page.evaluate(() => location.hash);
  await page.evaluate(() => { location.hash = '#/'; });
  const pane = page.locator('[data-pane]').filter({ has: page.locator('[data-pane-typing] [data-typing-grant]') });
  // The shell's Agents place keeps the agent open in a pane; the old frame opens on Home, where a click on its row opens its pane.
  await page.locator('[data-pane]').first().waitFor();
  await page.waitForTimeout(500);
  if (!(await page.locator('[data-pane][data-agent]').count())) await page.locator('[data-agent-row]').first().click();
  await pane.waitFor({ timeout: 10_000 }).catch(async (e) => {
    const where = await page.evaluate(() => ({ panes: [...document.querySelectorAll('[data-pane]')].map((p) => p.getAttribute('data-agent')),
      chips: [...document.querySelectorAll('[data-typing-grant]')].map((c) => c.parentElement?.className) }));
    throw new Error(`no agent pane with the grant's line in the window: ${e.message.split('\n')[0]}; ${JSON.stringify(where)}`);
  });
  const paneBox = await pane.boundingBox();
  const paneLine = await pane.locator('[data-pane-typing]').boundingBox();
  const paneTerm = await pane.locator('.xterm').first().boundingBox();
  assert.ok(Math.abs(paneLine.y + paneLine.height - (paneBox.y + paneBox.height)) <= 1, `the grant's line is not the pane's bottom: ${JSON.stringify({ paneBox, paneLine })}`);
  assert.ok(paneTerm.y + paneTerm.height <= paneLine.y + 1, `the grant's line is not under the pane's terminal: ${JSON.stringify({ paneTerm, paneLine })}`);
  assert.equal(await page.locator('.pane-bar [data-typing-grant], [data-pane-head] [data-typing-grant], [data-region="status-line"] [data-typing-grant]').count(), 0,
    'the agent\'s grant is in a pane\'s strip or head, or in the status bar');
  // The pane's bottom: the terminal's last rows and the grant's line under them.
  await shoot('typing-grant-pane', async () => {
    const box = await pane.boundingBox();
    return { x: box.x, y: box.y + box.height - 160, width: box.width, height: 160 };
  });
  await page.evaluate((h) => { location.hash = h; }, focusHash);
  await grantLine.waitFor();

  // End ends it; a grant for the whole machine then shows once: at the bottom of this full-size view, which has no status bar, and
  // back in the window, in its status bar and in no pane.
  await grantLine.locator('.typing-grant__end').last().click();
  await grantLine.waitFor({ state: 'detached' });
  assert.ok(!(await records()).some((r) => r.i === agentGrant.id), 'the grant this window ended is still written down as signed here');
  await page.evaluate(() => localStorage.setItem('agora.typingOk.v1', JSON.stringify({ minutes: 60, scope: 'machine', messages: false })));
  await page.focus('.xterm-helper-textarea');
  await page.keyboard.type('d');
  await bar.waitFor();
  // t-4565: this time from the keyboard. Ctrl+Shift+X (⇧⌘X on a Mac) moves the keyboard to the bar itself, and a key typed there goes
  // neither to the program nor into the waiting keys; Esc gives the keyboard back to the terminal with the key still waiting; then the
  // chord again, Shift+Tab goes round to Allow (the bar's last control), and Enter presses it.
  const chord = process.platform === 'darwin' ? 'Meta+Shift+X' : 'Control+Shift+X';
  const focusIs = (sel) => page.evaluate((s) => !!document.activeElement?.matches(s), sel);
  await page.keyboard.press(chord);
  assert.ok(await focusIs('[data-typing-bar]'), 'Ctrl+Shift+X did not move the keyboard to the typing bar');
  await page.keyboard.press('e');
  await page.getByText(/1 key is waiting/).waitFor();
  await shoot('typing-bar-keyboard', async () => {
    const box = await bar.boundingBox();
    return { x: Math.max(0, box.x - 12), y: Math.max(0, box.y - 12), width: box.width + 24, height: box.height + 24 };
  });
  assert.ok(await focusIs('[data-typing-bar]'), 'the typing bar lost the keyboard while it was shot');
  await page.keyboard.press('Escape');
  assert.ok(await focusIs('.xterm-helper-textarea'), 'Esc on the typing bar did not give the keyboard back to the terminal');
  assert.equal(await bar.count(), 1, 'Esc on the typing bar answered it');
  await page.keyboard.press(chord);
  await page.keyboard.press('Shift+Tab');
  assert.equal(await page.evaluate(() => document.activeElement?.textContent), 'Allow', 'Shift+Tab from the bar did not reach Allow');
  await page.keyboard.press('Enter');
  await grantLine.waitFor();
  assert.ok(!responses.some(({ input }) => input === 'e'), 'a key typed on the typing bar reached the program');
  assert.match(await grantLine.innerText(), /You can type .* all on /);
  await listedAsSigned(/^node$/);
  assert.equal(await page.locator('[data-typing-grant]').count(), 1, 'the machine\'s grant is shown more than once in the full-size view');
  await page.evaluate(() => { location.hash = '#/'; });
  const statusGrant = page.locator('[data-region="status-line"] [data-typing-grant]');
  await statusGrant.waitFor({ timeout: 10_000 }).catch(async (e) => {
    const where = await page.evaluate(() => [...document.querySelectorAll('[data-typing-grant]')].map((c) => `${c.closest('[data-region]')?.getAttribute('data-region') ?? c.parentElement?.className}: ${c.textContent}`));
    throw new Error(`no machine grant in the status bar: ${e.message.split('\n')[0]}; chips: ${JSON.stringify(where)}`);
  });
  assert.match(await statusGrant.innerText(), /You can type .* all on /);
  assert.equal(await page.locator('[data-typing-grant]').count(), 1, 'the machine\'s grant is shown more than once in the window');
  await shoot('typing-grant-status', async () => {
    const v = page.viewportSize();
    return { x: 0, y: v.height - 140, width: v.width, height: 140 };
  });
  assert.ok(responses.some(({ input, code }) => /\x1b\[\d+;\d+R/.test(input) && !code), 'the subsequent CPR reached the program');
  assert.deepEqual(errors, []);
  console.log('Typing asked in the terminal\'s bar. After Allow, every key typed before it and the next automatic reply reached the program, the grant shows under the terminal, and a grant for the machine once in the status bar. Each grant signed is written down as the machine lists it, and one ended is forgotten (t-5452).');
} finally {
  await stack?.close();
}

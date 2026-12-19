// A two-node browser check through a disposable hub restart. See browser-harness.mjs for prerequisites.
// --require-automatic-history exercises ADR-0100 decision 2: one gap line on reconnect, full retained history on a fresh attach.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { startStack } from './browser-harness.mjs';

if (process.env.AGORA_REMOTE_ORIGIN) throw new Error('Requires a disposable local hub');
const overflow = process.argv.includes('--require-automatic-history');
const alternate = process.argv.includes('--alternate-screen');
if (alternate && overflow) throw new Error('An alternate screen has no scrollback');
const timeout = 30_000;

let socketClosed = false;
const stack = await startStack({
  web: process.env.AGORA_PERF_WEB,
  atSignIn: page => page.on('websocket', socket => socket.on('close', () => { socketClosed = true; })),
});
const { page, proj, origin, home, work, bin, addNode, stopHub, startHub, errors } = stack;

async function until(description, condition) {
  const end = Date.now() + timeout;
  while (!condition()) {
    if (Date.now() >= end) throw new Error(`Timed out waiting for ${description}`);
    await sleep(50);
  }
}

try {
  const duringGate = join(work, 'during');
  const afterGate = join(work, 'after');
  const proofDir = join(proj, 'fixture-proof');
  const witness = join(proofDir, 'credentials');
  const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  const script = join(proj, 'reconnect.toml');
  const during = ['REMOTE-DURING'];
  if (overflow) {
    during.push(...Array.from({ length: 160 }, (_, i) => `outage line ${i + 1}`), 'REMOTE-SCREEN');
  }
  writeFileSync(script, `
[[frame]]
text = ${JSON.stringify((alternate ? '\x1b[?1049h' : '') + 'REMOTE-BEFORE\n')}
[[frame]]
wait_file = ${JSON.stringify(duringGate)}
text = ${JSON.stringify(during.join('\n') + '\n')}
clear = false
signin = "synthetic-witness"
[[frame]]
wait_file = ${JSON.stringify(afterGate)}
text = "REMOTE-AFTER\\n"
clear = false
input = true
`);
  writeFileSync(join(home, 'manifests/reconnect.toml'), `
kind = "reconnect"
display_name = "Reconnect fixture"
version = "1"
min_engine = 1
[process]
launch = ${JSON.stringify([fake, '--script', script])}
[process.env]
AGORA_FAKE_AGENT_HOME = ${JSON.stringify(proofDir)}
`);
  const remote = await addNode({ id: 'remote-fixture', project: proj, hostname: 'Remote fixture' });
  const started = remote.run(['agent', 'start', 'reconnect', '--cwd', proj]);
  const agent = started.match(/agent-\d+/)?.[0];
  assert.ok(agent, 'the remote node started the fake agent');
  const url = `${origin}/#/agent/${encodeURIComponent(`remote-fixture/${agent}`)}`;
  await page.goto(url);
  const rows = page.locator('.xterm-rows:visible').first();
  const marker = text => rows.getByText(text, { exact: true });
  const gap = 'Reconnected · Output while offline may be missing';
  await marker('REMOTE-BEFORE').waitFor({ timeout });

  socketClosed = false;
  await stopHub();
  await until('the original browser connection to close', () => socketClosed);
  writeFileSync(duringGate, '');
  // The fake agent writes this dummy value after writing the outage marker to its PTY.
  await until('the remote node to run the outage frame', () => existsSync(witness) && readFileSync(witness, 'utf8') === 'synthetic-witness');
  assert.equal(await marker('REMOTE-DURING').count(), 0, 'the browser did not receive any live output during the outage');

  startHub();
  if (overflow) {
    // ADR-0100 Amendment B, option (c): the pane's history fits in the node's replay, so the pane is rebuilt from it
    // automatically and no gap line is drawn: the missed output is there, in the pane's history.
    await marker('REMOTE-SCREEN').waitFor({ timeout });
    assert.equal(await marker(gap).count(), 0, 'a rebuild that loses nothing draws no gap line');
  } else {
    await marker('REMOTE-DURING').waitFor({ timeout });
    assert.equal(await marker(gap).count(), 0);
  }
  assert.equal(page.url(), url, 'the original window kept the same remote agent');
  if (alternate) {
    const note = page.locator('.terminal-float').getByText(gap, { exact: true });
    await note.waitFor({ timeout });
    if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, 'terminal-reconnect-alt.png') });
    await note.waitFor({ state: 'hidden', timeout });
  } else if (!overflow) {
    const screen = page.locator('.xterm-screen:visible').first();
    await screen.hover();
    await page.mouse.wheel(0, -300);
    await marker(gap).first().waitFor({ timeout });
    assert.equal(await marker(gap).count(), 1, 'one divider per reconnect');
    if (process.env.SHOTS) await page.screenshot({ path: join(process.env.SHOTS, 'terminal-reconnect.png') });
    await page.mouse.wheel(0, 300);
    await marker(gap).first().waitFor({ state: 'hidden', timeout });
  }
  if (!overflow) {
    assert.equal(await marker('REMOTE-BEFORE').count(), 1, 'pre-outage output appears once');
  }
  writeFileSync(afterGate, '');
  await marker('REMOTE-AFTER').waitFor({ timeout });
  assert.deepEqual(errors, []);

  if (overflow) {
    // The missed output came back with the rebuild: it is found in the pane's history, and the gap line is not there.
    const historyHasMarker = async (text) => {
      await page.locator('.xterm-helper-textarea:visible').first().focus();
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+f' : 'Control+Shift+f');
      const find = page.getByRole('searchbox', { name: 'Find in terminal' });
      await find.fill(text);
      const found = (await find.getAttribute('aria-invalid')) !== 'true';
      await find.press('Escape');
      return found;
    };
    assert.ok(await historyHasMarker('REMOTE-DURING'), 'the rebuild from the node\'s history has the outage marker');
    assert.equal(await historyHasMarker(gap), false, 'the divider is not written on a rebuild');
  } else {
    assert.equal(await marker('REMOTE-DURING').count(), 1, 'outage output appears once');
  }
  console.log('PASS: the original browser recovered the same remote terminal and resumed its live output.');
} finally {
  await stack.close();
}

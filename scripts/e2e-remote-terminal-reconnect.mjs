// A two-node browser check through a disposable hub restart. See browser-harness.mjs for prerequisites.
// Add --require-automatic-history to reproduce the ADR-0100 decision 2 gap for output that scrolls offscreen during the outage.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { startStack } from './browser-harness.mjs';

if (process.env.AGORA_REMOTE_ORIGIN) throw new Error('Requires a disposable local hub');
const overflow = process.argv.includes('--require-automatic-history');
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
text = "REMOTE-BEFORE\\n"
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
  await marker('REMOTE-BEFORE').waitFor({ timeout });

  socketClosed = false;
  await stopHub();
  await until('the original browser connection to close', () => socketClosed);
  writeFileSync(duringGate, '');
  // The fake agent writes this dummy value after writing the outage marker to its PTY.
  await until('the remote node to run the outage frame', () => existsSync(witness) && readFileSync(witness, 'utf8') === 'synthetic-witness');
  assert.equal(await marker('REMOTE-DURING').count(), 0, 'the browser did not receive any live output during the outage');

  startHub();
  await marker(overflow ? 'REMOTE-SCREEN' : 'REMOTE-DURING').waitFor({ timeout });
  assert.equal(page.url(), url, 'the original window kept the same remote agent');
  if (!overflow) {
    assert.equal(await marker('REMOTE-BEFORE').count(), 1, 'pre-outage output appears once');
  }
  writeFileSync(afterGate, '');
  await marker('REMOTE-AFTER').waitFor({ timeout });
  assert.deepEqual(errors, []);

  if (overflow) {
    const historyHasMarker = async () => {
      await page.locator('.xterm-helper-textarea:visible').first().focus();
      await page.keyboard.press(process.platform === 'darwin' ? 'Meta+f' : 'Control+Shift+f');
      const find = page.getByRole('searchbox', { name: 'Find in terminal' });
      await find.fill('REMOTE-DURING');
      const found = (await find.getAttribute('aria-invalid')) !== 'true';
      await find.press('Escape');
      return found;
    };
    const automatic = await historyHasMarker();
    await page.reload();
    await marker('REMOTE-AFTER').waitFor({ timeout });
    assert.ok(await historyHasMarker(), 'the node retained the marker and a fresh attach recovered it');
    assert.ok(automatic, 'automatic reconnect omitted the retained outage scrollback');
  } else {
    assert.equal(await marker('REMOTE-DURING').count(), 1, 'outage output appears once');
  }
  console.log('PASS: the original browser recovered the same remote terminal and resumed its live output.');
} finally {
  await stack.close();
}

// Real browser, disposable hub/two node identities, and a synthetic raw PTY. Needs Python 3 on Linux or macOS.
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

if (process.platform === 'win32') {
  console.log('UNSUPPORTED e2e-terminal-links: the raw-PTY Python fixture needs Unix tty/termios (exit 77).');
  process.exit(77);
}

if (process.env.AGORA_REMOTE_ORIGIN) throw new Error('Requires disposable local stack');
const work = mkdtempSync(join(tmpdir(), 'agt-links-'));
const received = join(work, 'pty.bin');
const script = join(work, 'probe.py');
const update = join(work, 'update');
writeFileSync(script, String.raw`import os, select, sys, tty
tty.setraw(0)
with open(sys.argv[1], 'wb', buffering=0) as out:
    os.write(1, b'\x1b[2J\x1b[HWAITING')
    while True:
        if os.path.exists(sys.argv[2]):
            with open(sys.argv[2]) as command:
                update = command.read()
            os.unlink(sys.argv[2])
            if update == 'repaint':
                os.write(1, b'\x1b[2;1H\x1b[2Krepainted row')
            if update == 'status':
                os.write(1, b'\x1b[6;1Hstatus updated')
            if update == 'untrack':
                os.write(1, b'\x1b[?1000l\x1b[5;1H\x1b[2KUNTRACKED')
        if not select.select([0], [], [], 0.02)[0]:
            continue
        data = os.read(0, 256)
        if not data:
            break
        out.write(data)
        if b'!' in data:
            os.write(1, b'\x1b[2J\x1b[Hhttps://example.test/plain\r\n\x1b]8;;https://example.test/osc\x1b\\Label OSC\x1b]8;;\x1b\\\r\nordinary text\r\nREADY')
        if b'^' in data:
            # t-5244 F2570/F2571: links whose spelling is not the address they open, and a host too long for one line.
            os.write(1, ('\x1b[2J\x1b[H\x1b]8;;https://evil.test\\@bank.example/login\x1b\\Bank login\x1b]8;;\x1b\\\r\n\x1b]8;;https://bаnk.example/login\x1b\\Bank two\x1b]8;;\x1b\\\r\n\x1b]8;;https://login.bank.example.secure-session-verification-step-0001.account-review-and-confirmation.evil.test/\x1b\\Bank three\x1b]8;;\x1b\\\r\n\x1b]8;;https://bank.example.' + 'a' * 1500 + '@evil.test/\x1b\\Bank four\x1b]8;;\x1b\\\r\nSPOOFS').encode('utf-8'))
        if b'~' in data:
            os.write(1, b'\x1b[?1000h\x1b[?1006h\x1b[5;1HTRACKED')
`);
const bytes = () => readFileSync(received);
async function until(get, label) {
  const end = Date.now() + 10000;
  for (;;) {
    const value = await get();
    if (value) return value;
    if (Date.now() >= end) throw new Error(`Timed out: ${label}`);
    await new Promise(resolve => setTimeout(resolve, 20));
  }
}
let stack;
try {
  stack = await startStack({ hostname: 'viewer-fixture', shellLaunch: ['python3', script, received, update] });
  const { page, proj, origin } = stack;
  const remote = await stack.addNode({ id: 'terminal-fixture', hostname: 'terminal-host-fixture', project: proj });
  const id = remote.run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  assert.ok(id);
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`terminal-fixture/${id}`)}`);
  await page.evaluate(() => {
    window.fixtureOpens = [];
    window.open = (...args) => { window.fixtureOpens.push(args); return null; };
  });
  const rows = page.locator('.xterm-rows');
  await until(async () => (await rows.first().innerText()).includes('WAITING'), 'probe ready');
  const mark = async (key, from = bytes().length) => {
    await page.focus('.xterm-helper-textarea');
    await page.keyboard.type(key);
    return until(() => {
      const trace = bytes().subarray(from);
      const pos = trace.indexOf(key);
      return pos >= 0 ? trace.subarray(0, pos) : undefined;
    }, `remote PTY marker ${key}`);
  };
  await mark('!');
  await until(async () => (await rows.first().innerText()).includes('READY'), 'links drawn live');
  // Tells the probe to change its screen and waits until it has: first until it took the command, then until the answer is drawn. Each
  // pass of probe.py's `while True` loop checks the command file before it reads what was typed, and in that `if` it removes the file
  // (`os.unlink`) and then writes its answer (`os.write`): so once the file is gone, the answer goes out before anything typed after it.
  // Keep that order. Text already on the screen could not say any of this (t-12202: a second "untrack" passed on the first one's
  // UNTRACKED, and the probe's late answer overwrote the next screen's row 5, where SPOOFS stood).
  const tell = async (command, text, label) => {
    writeFileSync(update, command);
    await until(() => !existsSync(update), `${label} (taken)`);
    await until(async () => (await rows.first().innerText()).includes(text), label);
  };
  const point = async (row, column) => {
    const grid = await page.locator('.xterm-screen').evaluate(screen => {
      const bounds = screen.getBoundingClientRect();
      const host = screen.closest('[data-cols][data-rows]');
      return { x: bounds.x, y: bounds.y, cw: bounds.width / Number(host.dataset.cols), ch: bounds.height / Number(host.dataset.rows) };
    });
    return [grid.x + (column + 0.5) * grid.cw, grid.y + (row + 0.5) * grid.ch];
  };
  const hover = async (row, column) => {
    // Re-enter through a different cell so xterm refreshes its cached hit after pointer leave.
    if (row < 2) await page.mouse.move(...await point(2, column));
    const [x, y] = await point(row, column);
    await page.mouse.move(x, y);
    if (row < 2) await until(() => page.locator('.xterm-cursor-pointer').count(), 'link hover');
  };
  const click = async (row, column, mod) => {
    await hover(row, column);
    if (mod) await page.keyboard.down(mod);
    await page.mouse.down();
    await page.mouse.up();
    if (mod) await page.keyboard.up(mod);
  };
  const measureGesture = async (gesture) => {
    const prior = await page.evaluate(() => window.fixtureOpens.length);
    const from = bytes().length;
    await gesture();
    const data = await mark('Z', from);
    const opens = await page.evaluate(from => window.fixtureOpens.slice(from), prior);
    return { opens, hex: data.toString('hex') };
  };
  const linkModifier = process.platform === 'darwin' ? 'Meta' : 'Control';
  const measure = (row, mod) => measureGesture(() => click(row, 3, mod));
  const one = url => ({ opens: [[url, '_blank', 'noopener,noreferrer']], hex: '' });
  assert.deepEqual(await measure(0, linkModifier), one('https://example.test/plain'));
  assert.deepEqual(await measure(1, 'Meta'), one('https://example.test/osc'));
  assert.deepEqual(await measure(0), { opens: [], hex: '' });
  await mark('~');
  await until(async () => (await rows.first().innerText()).includes('TRACKED'), 'mouse mode acknowledged');
  const ordinary = await measure(2, linkModifier);
  assert.equal(ordinary.opens.length, 0);
  assert.ok(ordinary.hex.startsWith('1b5b3c'), `tracked non-link sent ${ordinary.hex}`);
  const plainClick = await measure(0);
  assert.equal(plainClick.opens.length, 0);
  assert.ok(plainClick.hex.startsWith('1b5b3c'), 'tracked plain click remains remote');
  assert.deepEqual(await measure(0, linkModifier), one('https://example.test/plain'), 'tracked plain address');
  assert.deepEqual(await measure(1, 'Meta'), one('https://example.test/osc'), 'tracked OSC 8 link');
  const quiet = { opens: [], hex: '' };
  const localPress = async (row, action) => {
    await hover(row, 3);
    await page.keyboard.down(linkModifier);
    await page.mouse.down();
    await action();
    await page.mouse.up();
    await page.keyboard.up(linkModifier);
  };
  assert.deepEqual(await measureGesture(() => localPress(0, async () => {
    await tell('status', 'status updated', 'unrelated row updated');
  })), one('https://example.test/plain'), 'updates on other rows leave the gesture intact');
  assert.deepEqual(await measureGesture(() => localPress(0, async () => {
    await page.mouse.move(...await point(0, 12));
  })), quiet, 'drag within the same link');
  assert.deepEqual(await measureGesture(() => localPress(0, async () => {
    await page.mouse.move(2, 2);
  })), quiet, 'release outside the terminal');
  assert.deepEqual(await measureGesture(() => localPress(0, async () => {
    await page.keyboard.up(linkModifier);
    await page.keyboard.down(linkModifier);
  })), quiet, 'modifier released before mouseup');
  assert.deepEqual(await measureGesture(() => localPress(0, async () => {
    await page.locator('.xterm-screen').dispatchEvent('pointercancel', { bubbles: true });
  })), quiet, 'pointer cancellation');
  assert.deepEqual(await measure(0, linkModifier), one('https://example.test/plain'), 'fresh press after cancellation');
  const addedModifier = await measureGesture(async () => {
    await hover(0, 3);
    await page.mouse.down();
    await page.keyboard.down(linkModifier);
    await page.mouse.up();
    await page.keyboard.up(linkModifier);
  });
  assert.deepEqual(addedModifier.opens, [], 'modifier added after a remote press');
  assert.match(addedModifier.hex, /^1b5b3c/);
  assert.deepEqual(await measureGesture(() => localPress(1, async () => {
    await tell('repaint', 'repainted row', 'link overwritten during press');
  })), quiet, 'link overwritten during press');
  const disabledTracking = await measureGesture(async () => {
    await hover(0, 3);
    await page.mouse.down();
    await tell('untrack', 'UNTRACKED', 'mouse mode disabled');
    await page.keyboard.down(linkModifier);
    await page.mouse.up();
    await page.keyboard.up(linkModifier);
  });
  assert.deepEqual(disabledTracking.opens, [], 'a remote press stays remote after tracking is disabled');
  assert.match(disabledTracking.hex, /^1b5b3c/);
  assert.deepEqual(await measure(0, linkModifier), one('https://example.test/plain'), 'fresh press after disabling tracking');
  // t-5244 F2570/F2571: the address shown while the pointer is over a link is the one a Ctrl+click opens, whole, never the program's
  // own spelling of it.
  await page.locator('.xterm-helper-textarea').focus();
  await tell('untrack', 'UNTRACKED', 'mouse mode off for the spoofs');
  // A window of a narrow laptop's width, where a long address no longer fits on one line.
  await page.setViewportSize({ width: 760, height: 900 });
  await mark('^');
  await until(async () => (await rows.first().innerText()).includes('SPOOFS'), 'spoofing links drawn');
  const box = page.locator('.terminal-link');
  const shownAt = async (row) => {
    await page.mouse.move(...await point(row === 0 ? 1 : 0, 30));
    await until(async () => (await box.count()) === 0, `no address before row ${row}`);
    await page.mouse.move(...await point(row, 3));
    await until(() => page.locator('.xterm-cursor-pointer').count(), `link hover ${row}`);
    return box.count().then(n => n ? box.evaluate(e => ({ text: e.textContent, cut: e.scrollWidth > e.clientWidth })) : undefined);
  };
  for (const [row, href] of [
    [0, 'https://evil.test/@bank.example/login'],
    [1, 'https://xn--bnk-6cd.example/login'],
    [2, 'https://login.bank.example.secure-session-verification-step-0001.account-review-and-confirmation.evil.test/'],
  ]) {
    assert.deepEqual(await until(() => shownAt(row), `address ${row}`), { text: href, cut: false }, `the address shown for row ${row}`);
    assert.deepEqual(await measure(row, linkModifier), one(href), `the address opened for row ${row}`);
  }
  // An address with a user name in front of its host (long enough to push the host out of sight) is no link to open: no address is
  // shown for it and a click opens nothing.
  await page.mouse.move(...await point(0, 30));
  await until(async () => (await box.count()) === 0, 'no address before the user name link');
  await page.mouse.move(...await point(3, 3));
  await until(() => page.locator('.xterm-cursor-pointer').count(), 'user name link hover');
  assert.equal(await box.count(), 0, 'no address shown for a link with a user name');
  assert.deepEqual(await measure(3, linkModifier), { opens: [], hex: '' }, 'a link with a user name opens nothing');
  console.log('terminal link gesture checks passed');
} finally {
  await stack?.close();
  rmSync(work, { recursive: true, force: true });
}

// ADR-0070 acceptance, in a real browser: links that go silent without ending, and a hub that is killed and started again.
//  1. A frozen machine: its node process is stopped (SIGSTOP), so its connection stays open and says nothing, as a laptop that
//     slept looks to the hub. The window shows it offline with "offline · 25 sec" (the Agents list) or "last seen" within the hub's silence deadline (25 s). When it runs
//     again (SIGCONT) it is online again by itself, and its agent is still running (nothing was reset).
//  2. A frozen hub (SIGSTOP past the deadline): the window says "Cannot reach your Agora"; after SIGCONT the window and the machine are back.
//  In both, a key typed into the agent's terminal is not lost without a word (t-19177): the terminal says so in a few seconds, and a
//  key typed at a frozen hub also makes the window look at its link, so it need not wait for its next ping.
//  3. A killed hub (SIGKILL), started again at once on the same data and port: the window and the machine are back.
// The times are printed; the checks have generous limits (the deadline plus a backoff). Uses POSIX signals, so it runs on Linux
// and macOS, with pgrep for process discovery. Windows runs the restart check only and reports the missing freeze checks with exit 77.
// See browser-harness.mjs for
// prerequisites (BINARY overrides target/debug/agora).
import { execFileSync, spawn } from 'node:child_process';
import { join } from 'node:path';
import { root, startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
const posix = process.platform !== 'win32';
if (!posix) {
  console.log('UNSUPPORTED e2e-link-silent freezes: Windows has no SIGSTOP/SIGCONT; running the hub restart check only (exit 77 if it passes).');
}
// The hub's silence deadline (`NODE_SILENCE`) and the window's ping deadline (15 s + 10 s), with room for a backoff.
const NOTICE_MS = 45_000;

// The pid of the one process whose command line contains `pattern` (a unique temporary path is part of it).
function pidOf(pattern) {
  const out = execFileSync('pgrep', ['-f', '--', pattern]).toString().trim().split('\n').filter(Boolean);
  if (out.length !== 1) throw new Error(`expected one process for ${pattern}, found ${out.length}`);
  return Number(out[0]);
}

let stack;
let hub2;
try {
  const binary = process.env.BINARY;
  stack = await startStack({ hostname: 'laptop-host', ...(binary ? { binary } : {}) });
  const { page, run, proj, hubDir, origin, errors } = stack;
  // The binary the harness started (BINARY, else AGORA_TEST_BINARY or AGORA_PERF_BIN, else the debug build), so the restarted hub is the same.
  const bin = stack.bin;
  const port = new URL(origin).port;
  page.setDefaultTimeout(15000);
  const machine = 'section[data-machine-id="laptop"]';
  const online = state => page.waitForSelector(`${machine}[data-online="${state}"]`, { timeout: 120_000 }).then(() => true, () => false);
  // How long until `work` resolves true, or 0 when it did not.
  const timed = async work => { const t = Date.now(); return (await work) ? Date.now() - t : 0; };

  const agent = run(['agent', 'start', 'shell', '--cwd', proj]).match(/agent-\d+/)?.[0];
  check(!!agent, `an agent started on the laptop (${agent})`);
  const running = () => run(['agent', 'list']).split('\n').some(line => line.startsWith(`${agent}\t`) && line.includes('running'));
  // Types one key into the agent's terminal and says after how long the terminal tells that it may be lost.
  const typeLost = async () => {
    // Within the page, as a person goes: WebKit loads the page anew for an address given to it, and what is frozen then draws no terminal.
    await page.evaluate((h) => { if (location.hash !== h) location.hash = h; }, `#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
    await page.locator('.xterm-helper-textarea:visible').first().focus();
    await page.keyboard.type('x');
    return timed(page.locator('[data-typing-lost]').first().waitFor({ timeout: NOTICE_MS }).then(() => true, () => false));
  };
  await page.goto(`${origin}/#/`);
  check(await online('true'), 'the window shows the laptop online');

  if (posix) {
    // 1. A frozen machine.
    const node = pidOf(`node run --project ${proj}`);
    await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
    await page.locator('.xterm-rows:visible').first().getByText('$').first().waitFor();
    process.kill(node, 'SIGSTOP');
    const toldMs = await typeLost();
    check(toldMs > 0 && toldMs < 8000, `a key typed at the frozen laptop is told of as maybe lost (after ${toldMs} ms)`);
    await page.reload();
    const waitMs = await timed(page.locator('[data-terminal-away]').getByText('That machine did not answer in time.').first().waitFor({ timeout: 12_000 }).then(() => true, () => false));
    check(waitMs > 0, `a reloaded terminal on the frozen laptop says it did not answer in time (after ${waitMs} ms)`);
    process.kill(node, 'SIGCONT');
    const drew = await page.locator('.xterm-rows:visible').first().getByText('$').first().waitFor({ timeout: 12_000 }).then(() => true, () => false);
    const cleared = drew && await page.locator('[data-terminal-away]').first().waitFor({ state: 'detached', timeout: 12_000 }).then(() => true, () => false);
    check(cleared, 'and the sentence clears once the terminal draws after the laptop runs again');
    process.kill(node, 'SIGSTOP');
    await page.goto(`${origin}/#/`);
    const offMs = await timed(page.waitForSelector(`${machine}[data-online="false"]`, { timeout: NOTICE_MS }).then(() => true, () => false));
    check(offMs > 0, `the window shows the frozen laptop offline (after ${offMs} ms)`);
    const seen = await page.locator(`${machine} [data-last-seen]`).first().innerText().catch(() => '');
    check(/offline · |last seen/.test(seen), `with how long it has been away or when it was last seen ("${seen}")`);
    await wait(5000);
    process.kill(node, 'SIGCONT');
    const backMs = await timed(online('true'));
    check(backMs > 0, `the laptop is online again by itself after it runs again (after ${backMs} ms)`);
    check(running(), 'its agent is still running');
    check(await page.locator(`${machine} button[aria-pressed]`).count() >= 1, 'and the window still lists it');

    // 2. A frozen hub.
    const hub = pidOf(`hub run --listen 127.0.0.1:${port} --hub-dir ${hubDir}`);
    await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
    // The terminal first: a hub frozen before it is drawn has none to type into.
    await page.locator('.xterm-rows:visible').first().getByText('$').first().waitFor();
    await page.locator('[data-typing-lost]').first().waitFor({ state: 'detached' });
    process.kill(hub, 'SIGSTOP');
    const keyMs = await typeLost();
    check(keyMs > 0 && keyMs < 8000, `a key typed at the frozen hub is told of as maybe lost (after ${keyMs} ms)`);
    const awayMs = await timed(page.locator('[data-typing-lost="away"]').first().waitFor({ timeout: NOTICE_MS }).then(() => true, () => false));
    check(awayMs > 0 && awayMs < 14_000, `and the window then notices the dead link (after ${awayMs} ms more)`);
    await page.goto(`${origin}/#/`);
    const lostMs = await timed(page.getByText('Cannot reach your Agora').first().waitFor({ timeout: NOTICE_MS }).then(() => true, () => false));
    check(lostMs > 0, `the window notices the frozen hub (after ${lostMs} ms)`);
    await wait(Math.max(0, 40_000 - lostMs));
    process.kill(hub, 'SIGCONT');
    const t = Date.now();
    const windowMs = await timed(page.getByText('Cannot reach your Agora').first().waitFor({ state: 'detached', timeout: 60_000 }).then(() => true, () => false));
    const nodeMs = (await online('true')) ? Date.now() - t : 0;
    check(windowMs > 0 && nodeMs > 0, `after the hub runs again the window is back in ${windowMs} ms and the laptop online in ${nodeMs} ms`);
    check(running(), 'the laptop\'s agent is still running');
  }

  // 3. A killed hub, started again at once on the same data and port.
  if (posix) {
    const hub = pidOf(`hub run --listen 127.0.0.1:${port} --hub-dir ${hubDir}`);
    process.kill(hub, 'SIGKILL');
  } else {
    await stack.stopHub();
  }
  await page.getByText('Cannot reach your Agora').first().waitFor({ timeout: NOTICE_MS }).catch(() => {});
  hub2 = spawn(bin, ['hub', 'run', '--listen', `127.0.0.1:${port}`, '--hub-dir', hubDir, '--web', join(root, 'apps/web/dist')], { env: stack.env, stdio: 'ignore' });
  const up = Date.now();
  const windowMs = await timed(page.getByText('Cannot reach your Agora').first().waitFor({ state: 'detached', timeout: 60_000 }).then(() => true, () => false));
  const nodeMs = (await online('true')) ? Date.now() - up : 0;
  check(windowMs > 0 && nodeMs > 0, `after a hub restart the window is back in ${windowMs} ms and the laptop online in ${nodeMs} ms`);
  check(running(), 'the laptop\'s agent is still running');
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message.split('\n')[0]);
} finally {
  hub2?.kill();
  await stack?.close();
}
process.exit(failed ? 1 : posix ? 0 : 77);

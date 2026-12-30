// A trackpad swipe in a terminal program, measured in the bytes the program gets (t-395). The same swipes as a Mac trackpad sends them
// (small pixel steps about 16 ms apart: slow 24 px, fast 273 px) go to a probe program on the node's real PTY:
//   W1  with mouse reporting on (1000 + SGR 1006, as tmux with its mouse on, vim with mouse=a, htop): one wheel report for each row
//       height the swipe covers, at the pointer's cell, up or down as the swipe went. A slow swipe once sent none, and a fast one 4
//       where it covers 17 rows (xterm.js sends at most one report per event and the terminal passed it one event per line);
//   W2  a wheel notch with mouse reporting on is still one report;
//   W3  on the alternate screen without mouse reporting (less, man) the same swipes are one arrow key per row height, as before;
//   W4  a window that opens after the program set its mouse modes (a reload) still hands the wheel to it, on the main screen and on
//       the alternate one (t-12031: a TUI asks for mouse reporting once, at its start);
//   W5  the same on a program on another machine (a second node joined to the hub, as a VPS is; t-12031): with the window open, after a
//       reload, after that node's clean restart (its terminal holder keeps the program and hands the screen and modes over, ADR-0183),
//       a second clean restart, 1.2 MiB of output and a clean restart (beyond the handover's 1 MiB replay), the node killed and its
//       supervisor starting it again (the holder keeps the program and hands over nothing), and a clean restart after that; and
//       after each of those, what the program prints next shows in the window (t-12083: a clean restart told the window the program
//       had ended, and it kept its last screen with nothing new);
//   W6  a program on that machine that asked only for focus reports (1004) still gets one when the window loses and regains the
//       keyboard, with the window open and after 1.2 MiB of output and that node killed (t-12310: only its kept modes say so);
//   and no event ever sends more reports or arrows than the terminal has rows.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-terminal-wheel.mjs   (E2E_ENGINE=webkit runs it in WebKit)
//
// Needs sh and python3 on the node's machine (Linux or macOS). Uses a throw-away folder; changes nothing else.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { appendFileSync, cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startStack } from './browser-harness.mjs';

if (process.platform === 'win32') {
  console.log('UNSUPPORTED e2e-terminal-wheel: the raw-PTY Python fixture needs Unix tty/termios (exit 77).');
  process.exit(77);
}

const probePy = join(resolve(fileURLToPath(new URL('./terminal-repaint', import.meta.url))), 'probe.py');
const engine = process.env.E2E_ENGINE ?? 'chromium';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(what, ok, ms = 30000) {
  for (const end = Date.now() + ms; ;) {
    const v = await ok();
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await sleep(50);
  }
}
const hex = (s) => Buffer.from(s, 'latin1').toString('hex');
// The trusted wheel events from here on, put in again when the page lost it (t-12372): a `page.goto` to the address the page is
// already at loads the page anew in WebKit (Chromium keeps the document), so after `open()` the hook was gone and W6 failed there.
const resetWheel = (page) => page.evaluate(() => {
  if (!Array.isArray(window.__wheel)) addEventListener('wheel', (e) => { if (e.isTrusted) window.__wheel.push(e.deltaY); }, { capture: true, passive: true });
  window.__wheel = [];
});
const visible = (page) => page.evaluate(() => [...document.querySelectorAll('.terminal')].find((e) => e.getBoundingClientRect().width > 0)?.querySelector('.xterm-rows')?.innerText ?? '');
// Pixel steps of one swipe, as a Mac trackpad gives them (measured in the desktop app, t-395 review rows 24 to 26).
const SWIPES = { slow: [1, 2, 3, 4, 4, 4, 3, 2, 1], fast: [8, 25, 50, 70, 60, 40, 20] };

let stack;
let farDown = () => {};
try {
  stack = await startStack({ viewport: { width: 1280, height: 800 } });
  const { page, start, work } = stack;
  await start('Shell');
  await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 15000 });
  await page.waitForFunction(() => /\$\s*$/.test((document.querySelector('.xterm-rows')?.innerText ?? '').trim()), null, { timeout: 30000 });
  await page.focus('.xterm-helper-textarea');
  const g = await until('the terminal to be laid out', () => page.evaluate(() => {
    const t = [...document.querySelectorAll('[data-cols]')].find((e) => e.getBoundingClientRect().width > 0);
    const s = t?.querySelector('.xterm-screen')?.getBoundingClientRect();
    const cols = Number(t?.dataset.cols), rows = Number(t?.dataset.rows);
    return s && s.height > 0 && rows > 0 ? { x: s.x, y: s.y, cw: s.width / cols, ch: s.height / rows, rows } : null;
  }));
  // The pointer over cell (col 10, row 6), counted from 0; SGR names it from 1.
  const pointer = { x: g.x + 10.5 * g.cw, y: g.y + 6.5 * g.ch };
  await page.evaluate(() => { window.__wheel = []; addEventListener('wheel', (e) => { if (e.isTrusted) window.__wheel.push(e.deltaY); }, { capture: true, passive: true }); });

  let n = 0;
  const probe = async (args) => {
    n += 1;
    const log = join(work, `w${n}.log`), ctl = join(work, `w${n}.ctl`);
    await page.focus('.xterm-helper-textarea');
    await page.keyboard.type(`python3 ${probePy} ${log} --ctl ${ctl} ${args}\n`, { delay: 2 });
    // A line the probe is still writing (a flood's long ones) is read on the next look.
    const lines = () => (existsSync(log) ? readFileSync(log, 'utf8').split('\n').filter(Boolean).flatMap((l) => { try { return [JSON.parse(l)]; } catch { return []; } }) : []);
    await until('the probe to start', () => lines().some((l) => l.event === 'ready'));
    await until('the terminal to show the probe', async () => (await visible(page)).includes('PROBE READY')).catch(async (e) => {
      const t = await page.evaluate(() => [...document.querySelectorAll('.terminal')].map((x) => ({ w: x.getBoundingClientRect().width, rows: (x.querySelector('.xterm-rows')?.innerText ?? '').replace(/\s+/g, ' ').slice(-300) })));
      throw new Error(`${e.message}; at ${page.url()}; terminals: ${JSON.stringify(t)}`);
    });
    const input = (from) => lines().slice(from).filter((l) => l.hex).map((l) => l.hex).join('');
    // A key typed after an action arrives after everything the action sent (input keeps its order): the bytes between two marks are
    // the action's, with no guess at how long to wait.
    const mark = async (key, from) => {
      await page.keyboard.type(key);
      const k = hex(key);
      return until(`the probe to receive ${key}`, () => {
        const h = input(from);
        for (let i = 0; i < h.length; i += 2) if (h.startsWith(k, i)) return { before: h.slice(0, i), at: lines().length };
        return null;
      });
    };
    return {
      measure: async (action) => {
        await page.focus('.xterm-helper-textarea');
        const { at } = await mark('Y', lines().length);
        await resetWheel(page);
        await action();
        const bytes = Buffer.from((await mark('Z', at)).before, 'hex').toString('latin1');
        return { bytes, px: (await page.evaluate(() => window.__wheel)).reduce((s, d) => s + Math.abs(d), 0) };
      },
      // A line the program writes to its terminal (`\\e` is an escape), as a driver changes its screen.
      say: (line) => appendFileSync(ctl, `${line}\n`),
      quit: async () => { appendFileSync(ctl, 'quit\n'); await until('the probe to exit', () => lines().some((l) => l.event === 'exit')); },
      // The program prints `kib` KiB of plain rows (a TUI's long run of output after it set its modes once).
      flood: async (kib) => {
        const done = lines().filter((l) => l.event === 'ctl').length + kib;
        appendFileSync(ctl, `${'x'.repeat(1022)}\\r\\n\n`.repeat(kib));
        await until(`the probe to print ${kib} KiB`, () => lines().filter((l) => l.event === 'ctl').length >= done, 120000);
      },
    };
  };
  const swipe = (steps, dir) => async () => {
    await page.mouse.move(pointer.x, pointer.y);
    // A pause first, so the swipe is a gesture of its own.
    await sleep(300);
    if (engine === 'chromium') {
      // Chromium answers each synthetic wheel only after its scroll, about 200 ms later, and stamps the event with that time; the
      // terminal then rightly reads a big step after such a gap as a mouse-wheel notch. A trackpad's events carry the system's times,
      // 16 ms apart however busy the page is, so the swipe goes in with those times.
      const cdp = await page.context().newCDPSession(page);
      // CDP gives even a 1px step a legacy wheelDeltaY of 120 (one physical notch).
      // Model the trackpad field from wheel.test.ts only during W1/W3. W2 uses the browser's real notch.
      const swipeEvents = await page.evaluateHandle(() => {
        const controller = new AbortController();
        window.addEventListener('wheel', (event) => {
          if (event.isTrusted && event.deltaMode === WheelEvent.DOM_DELTA_PIXEL) {
            Object.defineProperty(event, 'wheelDeltaY', { value: -3 * event.deltaY });
          }
        }, { capture: true, signal: controller.signal });
        return controller;
      });
      try {
        const t0 = Date.now() / 1000;
        for (const [i, d] of steps.entries()) {
          await cdp.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: pointer.x, y: pointer.y, deltaX: 0, deltaY: dir * d, timestamp: t0 + i * 0.016 });
        }
      } finally {
        await swipeEvents.evaluate((controller) => controller.abort());
        await swipeEvents.dispose();
        await cdp.detach();
      }
    } else {
      for (const d of steps) { await page.mouse.wheel(0, dir * d); await sleep(16); }
    }
  };
  const count = (s, re) => (s.match(re) ?? []).length;
  // The lines a swipe covers, as the terminal counts them: its pixels over the row height, the remainder carried; within one of that.
  const covers = (got, px, what) => {
    const want = px / g.ch;
    assert.ok(got >= Math.max(1, Math.floor(want) - 1) && got <= Math.ceil(want) + 1 && got <= g.rows, `${what}: ${got} for a swipe of ${px} px over ${g.ch.toFixed(1)} px rows (${want.toFixed(1)} rows)`);
    console.log(`ok   ${what}: ${got} (${want.toFixed(1)} rows covered)`);
  };

  // W1, W2: mouse reporting on.
  const mouse = await probe('--alt --modes 1000,1006');
  const cell = `${10 + 1};${6 + 1}M`;
  for (const [name, steps] of Object.entries(SWIPES)) {
    for (const [dir, button, other] of [[-1, 64, 65], [1, 65, 64]]) {
      const { bytes, px } = await mouse.measure(swipe(steps, dir));
      const reports = count(bytes, new RegExp(`\\x1b\\[<${button};${cell}`, 'g'));
      assert.equal(count(bytes, new RegExp(`\\x1b\\[<${other};`, 'g')), 0, `W1 ${name} ${dir < 0 ? 'up' : 'down'}: no report the other way`);
      assert.equal(count(bytes, /\x1b\[</g), reports, `W1 ${name}: every report is the wheel's at the pointer's cell (${JSON.stringify(bytes)})`);
      covers(reports, px, `W1 mouse reporting, ${name} swipe ${dir < 0 ? 'up' : 'down'}: wheel reports`);
    }
  }
  const notch = await mouse.measure(async () => { await page.mouse.move(pointer.x, pointer.y); await sleep(300); await page.mouse.wheel(0, -100); });
  assert.equal(notch.bytes, `\x1b[<64;${cell}`, 'W2 a wheel notch is one report');
  console.log('ok   W2 a wheel notch is one report');
  // The desktop engines do not all construct TouchEvents. Deliver the same touch list to the mounted terminal.
  const drag = await mouse.measure(() => page.evaluate(({ x, y, ch }) => {
    const target = document.elementFromPoint(x, y);
    const send = (type, dx, dy) => {
      const event = new Event(type, { bubbles: true, cancelable: true });
      const point = { target, clientX: x + dx, clientY: y + dy, screenX: x + dx, screenY: y + dy };
      Object.defineProperty(event, 'touches', { value: type === 'touchend' ? [] : [point] });
      target.dispatchEvent(event);
    };
    send('touchstart', 0, 0);
    send('touchmove', 4 * ch, 2 * ch);
    send('touchend', 0, 0);
    send('touchstart', 0, 0);
    send('touchmove', 0, 2.1 * ch);
    send('touchend', 0, 0);
  }, { ...pointer, ch: g.ch }));
  assert.equal(drag.bytes, '\x1b[<64;11;9M'.repeat(2), 'W2 only the downward drag reports two steps towards older text');
  await mouse.quit();

  // W3: the alternate screen without mouse reporting.
  const alt = await probe('--alt');
  for (const [name, steps] of Object.entries(SWIPES)) {
    for (const [dir, arrow] of [[-1, /\x1b(\[|O)A/g], [1, /\x1b(\[|O)B/g]]) {
      const { bytes, px } = await alt.measure(swipe(steps, dir));
      const arrows = count(bytes, arrow);
      assert.equal(bytes.length, arrows * 3, `W3 ${name}: only arrow keys (${JSON.stringify(bytes)})`);
      covers(arrows, px, `W3 alternate screen, ${name} swipe ${dir < 0 ? 'up' : 'down'}: arrow keys`);
    }
  }
  const shifted = await alt.measure(async () => {
    await page.keyboard.down('Shift');
    try {
      await page.mouse.wheel(0, -100);
      await page.waitForFunction(() => window.__wheel.length > 0);
    } finally { await page.keyboard.up('Shift'); }
  });
  assert.equal(shifted.bytes, '', 'W3 Shift+wheel sends no arrows to the alternate screen');
  await alt.quit();
  // W4: a window that opens after the program set its modes (a reload, a second window, a reconnect) must still hand the wheel to it:
  // a TUI such as WrongStack's asks for mouse reporting once, at its start, and never again (t-12031).
  for (const [label, args] of [['alternate screen', '--alt --modes 1000,1002,1006'], ['main screen', '--modes 1000,1002,1006']]) {
    const late = await probe(args);
    await page.reload();
    await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 30000 });
    await until('the terminal to show the probe again', async () => (await visible(page)).includes('PROBE READY'));
    await page.focus('.xterm-helper-textarea');
    await page.evaluate(() => { window.__wheel = []; addEventListener('wheel', (e) => { if (e.isTrusted) window.__wheel.push(e.deltaY); }, { capture: true, passive: true }); });
    const g2 = await until('the terminal to be laid out again', () => page.evaluate(() => {
      const t = [...document.querySelectorAll('[data-cols]')].find((e) => e.getBoundingClientRect().width > 0);
      const s = t?.querySelector('.xterm-screen')?.getBoundingClientRect();
      return s && s.height > 0 ? { x: s.x, y: s.y, cw: s.width / Number(t.dataset.cols), ch: s.height / Number(t.dataset.rows) } : null;
    }));
    const at = { x: g2.x + 10.5 * g2.cw, y: g2.y + 6.5 * g2.ch };
    const got = await late.measure(async () => { await page.mouse.move(at.x, at.y); await sleep(300); await page.mouse.wheel(0, -100); });
    assert.match(got.bytes, /^\x1b\[<64;11;7M$/, `W4 ${label}, window opened after the modes were set: one wheel report, got ${JSON.stringify(got.bytes)}`);
    console.log(`ok   W4 ${label}: a window opened after the modes were set still gets the wheel as a report`);
    await late.quit();
  }
  // W5: the program on another machine. A node of its own home, enrolled with the hub and run as on a real machine (`agora supervise
  // node` from its machine.toml), so its terminals run under the terminal holder and outlive the node.
  {
    const { run, bin, env, home, work, proj, port, hubDir, origin } = stack;
    const copy = join(work, 'far-project');
    cpSync(proj, copy, { recursive: true });
    const farHome = join(work, 'node-far');
    mkdirSync(farHome);
    cpSync(join(home, 'manifests'), join(farHome, 'manifests'), { recursive: true });
    writeFileSync(join(farHome, 'machine.toml'), `roles = ["node"]\nui = "none"\nnode_projects = [${JSON.stringify(copy)}]\n`);
    const farEnv = { ...env, AGORA_HOME: farHome };
    const far = (args) => execFileSync(bin, args, { env: farEnv }).toString();
    const code = run(['hub', 'code', '--hub-dir', hubDir]).match(/[A-Z0-9]{4}-[A-Z0-9]{4}/)[0];
    far(['node', 'enroll', '--hub', `wss://localhost:${port}`, '--ca', join(hubDir, 'ca.pem'), '--code', code, '--id', 'far']);
    const version = join(farHome, 'run', 'node.version');
    const up = async () => {
      rmSync(version, { force: true });
      spawn(bin, ['supervise', 'node'], { env: farEnv, stdio: 'ignore', detached: true }).unref();
      await until('the far node to start', () => existsSync(version), 60000);
      await sleep(2000);
    };
    farDown = () => { try { execFileSync(bin, ['down', '--agents'], { env: farEnv, stdio: 'ignore', timeout: 60000 }); } catch { /* the stack's folder goes anyway */ } };
    await up();
    // This browser's device, trusted by the far node too (as `addNode` does).
    await page.goto(`${origin}/#/device/device`);
    await page.waitForSelector('.codebox');
    const words = (await page.locator('.codebox').innerText()).trim().split(/\s+/);
    far(['node', 'trust', words[3], words[4]]);
    const id = await until('a shell on the far node', () => { try { return far(['agent', 'start', 'shell', '--cwd', copy]).match(/agent-\d+/)?.[0]; } catch { return null; } });
    const open = async () => {
      await page.goto(`${origin}/#/agent/${encodeURIComponent(`far/${id}`)}`);
      await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 30000 });
    };
    await open();
    await page.waitForFunction(() => /\$\s*$/.test(([...document.querySelectorAll('.xterm-rows')].find((e) => e.getBoundingClientRect().width > 0)?.innerText ?? '').trim()), null, { timeout: 30000 });
    // One notch over cell (10, 6) of the visible terminal, measured as the far program got it, after `how` brought the window back.
    const notch = async (p, how) => {
      // Its screen: the ready line, or the rows it printed after (`flood`). A take-up past the replay's budget hands over the modes on a
      // blank screen (ADR-0183's fallback, `mouse_redraw`), which stays blank until the program draws again: then the terminal only.
      const shown = await until(`the terminal to show the probe ${how}`, async () => /PROBE READY|x{40}/.test(await visible(page)), 15000).catch(() => false);
      if (!shown) console.log(`note W5 ${how}: the terminal shows none of the probe's rows (blank after the take-up)`);
      await page.focus('.xterm-helper-textarea');
      await page.evaluate(() => { window.__wheel = []; addEventListener('wheel', (e) => { if (e.isTrusted) window.__wheel.push(e.deltaY); }, { capture: true, passive: true }); });
      const at = await until('the terminal to be laid out', () => page.evaluate(() => {
        const t = [...document.querySelectorAll('[data-cols]')].find((e) => e.getBoundingClientRect().width > 0);
        const s = t?.querySelector('.xterm-screen')?.getBoundingClientRect();
        return s && s.height > 0 ? { x: s.x + 10.5 * (s.width / Number(t.dataset.cols)), y: s.y + 6.5 * (s.height / Number(t.dataset.rows)) } : null;
      }));
      return (await p.measure(async () => { await page.mouse.move(at.x, at.y); await sleep(300); await page.mouse.wheel(0, -100); })).bytes;
    };
    const w5 = [];
    const live = [];
    const clean = async () => {
      execFileSync(bin, ['down'], { env: farEnv, stdio: 'ignore', timeout: 60000 });
      await up();
      await open();
    };
    const kill = async () => {
      const pid = Number(readFileSync(version, 'utf8').trim().split(/\s+/)[1]);
      process.kill(pid, 'SIGKILL');
      // The node ended uncleanly, so it handed nothing over; its supervisor would wait 30 s to start it again, so it is ended and a
      // fresh one started at once (the holder keeps the program either way).
      await sleep(1000);
      execFileSync(bin, ['down'], { env: farEnv, stdio: 'ignore', timeout: 60000 });
      await up();
      await open();
    };
    for (const [label, args] of [['alternate screen', '--alt --modes 1000,1002,1006'], ['main screen', '--modes 1000,1002,1006']]) {
      const p = await probe(args);
      // In agent-249's order: each restart takes up the terminal the one before handed over. The holder's replay of the screen is
      // bounded (1 MiB, ADR-0183), so a program that printed more since it set its modes (WrongStack ran for hours before blackview's
      // node restarted for 0.3.89) leans on the live modes; a node that was killed hands over nothing.
      const ways = [
        ['with the window open', async () => {}],
        ['after a reload', async () => { await page.reload(); await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 30000 }); }],
        ['(1) after a clean restart of the far node', clean],
        ['(3) after a second clean restart, of the terminal taken up', clean],
        ['(2) after 1.2 MiB of output and a clean restart', async () => { await p.flood(1200); await clean(); }],
        ['(4) after 1.2 MiB more and the far node killed, its supervisor starting it again', async () => { await p.flood(1200); await kill(); }],
        ['(5) after a clean restart of the terminal taken up after the kill', clean],
      ];
      for (const [how, step] of ways) {
        await step();
        const got = await notch(p, how);
        const ok = /^\x1b\[<64;11;7M$/.test(got);
        w5.push(ok);
        console.log(`${ok ? 'ok  ' : 'FAIL'} W5 far machine, ${label}, ${how}: ${ok ? 'the wheel reaches the program as a report' : `got ${JSON.stringify(got)}, not one wheel report`}`);
        // t-12083: the window still follows the program: a word it prints now shows (a window told the program ended stays as it was).
        const word = `LIVE${live.length + 1}Q`;
        p.say(`\\e[2;60H${word}`);
        const shown = await until(`the window to show ${word}`, async () => (await visible(page)).includes(word), 10000).then(() => true, () => false);
        live.push(shown);
        console.log(`${shown ? 'ok  ' : 'FAIL'} W5 far machine, ${label}, ${how}: ${shown ? 'the window shows what the program prints next' : 'the window shows nothing the program printed after it'}`);
      }
      await p.quit();
    }
    // W6 (t-12310): focus reports alone. 1.2 MiB of output first, past the holder's replay, so after the kill only the node's kept modes
    // can say the program asked for them.
    const w6 = [];
    {
      const p = await probe('--modes 1004');
      const away = async () => (await p.measure(async () => {
        await page.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
        await sleep(300);
        await page.focus('.xterm-helper-textarea');
        await sleep(300);
      })).bytes;
      for (const [how, step] of [['with the window open', async () => {}], ['after 1.2 MiB of output and the far node killed', async () => {
        // W6 tests restoration of a saved mode. Killing before the first one-second save is a separate case (t-13213).
        const file = join(farHome, 'data', 'terminal-modes', id);
        await until('W6 the far node to save focus reporting (1004)', () => {
          try {
            // terminal_modes.rs: version, run, alternate screen, mouse, encoding, alternate scroll, focus, paste, cursor keys.
            const fields = readFileSync(file, 'utf8').trim().split(/\s+/);
            return fields[0] === 'v1' && fields[6] === '1';
          } catch (e) {
            if (e.code !== 'ENOENT') throw e;
            return false;
          }
        }, 5000);
        await p.flood(1200);
        await kill();
      }]]) {
        await step();
        // Only a note when the screen stays blank (as in W5): the focus reports are the check, and `away` fails on its own without them.
        const shown = await until(`the terminal to show the probe ${how}`, async () => /PROBE READY|x{40}/.test(await visible(page)), 15000).catch(() => false);
        if (!shown) console.log(`note W6 ${how}: the terminal shows none of the probe's rows`);
        const got = await away();
        const ok = got === '\x1b[O\x1b[I';
        w6.push(ok);
        console.log(`${ok ? 'ok  ' : 'FAIL'} W6 far machine, focus reports only, ${how}: ${ok ? 'the program is told the keyboard left and came back' : `got ${JSON.stringify(got)}, not ESC[O ESC[I`}`);
      }
      await p.quit();
    }
    assert.ok(w5.every(Boolean), `W5: ${w5.filter((x) => !x).length} of ${w5.length} far-machine steps lost the wheel (FAIL lines above)`);
    assert.ok(w6.every(Boolean), `W6: ${w6.filter((x) => !x).length} of ${w6.length} far-machine steps lost focus reports (FAIL lines above)`);
    assert.ok(live.every(Boolean), `W5: after ${live.filter((x) => !x).length} of ${live.length} far-machine steps the window stopped following the program (FAIL lines above)`);
  }
  console.log(`PASS: in ${engine}, a trackpad swipe reaches a program with the mouse on as one report per row it covers, and the alternate screen still gets arrows.`);
} finally {
  farDown();
  await stack?.close();
}

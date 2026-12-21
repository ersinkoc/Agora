// t-12332: a pane whose program ends never stays in mouse tracking or on the alternate screen. The pane's own program prints a line,
// switches to the alternate screen and turns on mouse reporting (1000, 1002, SGR 1006) and bracketed paste, and then ends without
// switching any of it off, as a crashed or killed full-screen agent does (or one that restores its modes only on a clean exit):
//   A  it ends by itself (status 0, so nothing starts it again): the pane keeps the ended terminal (a reload opens the agent's history,
//      so only the window that watched it is checked);
//   B  it is killed with SIGKILL and the node starts it again (a crash restart), and the new run sets no modes;
// and after each, in the window that watched it and in one opened after (a reload):
//   E1  the terminal no longer hands the mouse to a program: xterm.js drops its `enable-mouse-events` mark, so the wheel scrolls and a
//       drag selects again;
//   E2  the main screen is up again (xterm.js's buffer, read through renderer.ts's `__agoraTerminals` hook); the program's last frame
//       is still readable on it where the program ended (A), and the window opened after shows the main screen with its first line.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-terminal-exit-modes.mjs   (E2E_ENGINE=webkit runs it in WebKit)
//
// Needs sh on the node's machine (Linux or macOS). Uses a throw-away folder; changes nothing else.
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

if (process.platform === 'win32') {
  console.log('skip  e2e-terminal-exit-modes: needs sh and a Unix PTY (the node resets the modes alike on Windows; its unit test runs there)');
  process.exit(0);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function until(what, ok, ms = 30000) {
  for (const end = Date.now() + ms; ;) {
    const v = await ok();
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await sleep(50);
  }
}
// The visible terminal: whether xterm.js hands the mouse to the program, whether its alternate screen is up, and the text of its rows.
const pane = (page) => page.evaluate(() => {
  const t = [...document.querySelectorAll('.terminal')].find((e) => e.getBoundingClientRect().width > 0);
  const term = t && window.__agoraTerminals?.get(t);
  return t && term ? { mouse: t.classList.contains('enable-mouse-events'), alt: term.buffer.active.type === 'alternate', rows: t.querySelector('.xterm-rows')?.innerText ?? '' } : null;
});

const scratch = mkdtempSync(join(tmpdir(), 'agora-exit-modes-'));
// The program: each run counts itself and says so; it sets the modes only when the test left a `modes` file (taken at once, so a
// restart sets none), writes its pid, and ends at the first line typed into it.
const program = join(scratch, 'tui.sh');
writeFileSync(program, `#!/bin/sh
d='${scratch}'
n=$(cat "$d/runs" 2>/dev/null || echo 0); n=$((n + 1)); echo "$n" > "$d/runs"
printf 'run %s first line\\r\\n' "$n"
if [ -e "$d/modes" ]; then
  rm -f "$d/modes"
  printf '\\033[?1049h\\033[H\\033[2JALT SCREEN\\033[?1000h\\033[?1002h\\033[?1006h\\033[?2004h'
fi
echo $$ > "$d/pid.$n"
IFS= read -r line
exit 0
`);
const runs = () => Number(existsSync(join(scratch, 'runs')) ? readFileSync(join(scratch, 'runs'), 'utf8').trim() : 0);
let stack;
let failed = 0;
try {
  stack = await startStack({ viewport: { width: 1280, height: 800 }, shellLaunch: ['sh', program] });
  const { page, start } = stack;
  // renderer.ts keeps each terminal in this Map when the page defines it before loading (as perf-panes.mjs does).
  await page.addInitScript(() => { window.__agoraTerminals = new Map(); });
  await page.evaluate(() => { window.__agoraTerminals ??= new Map(); });
  const check = async (label, first, reload, frame) => {
    for (const [how, step, fresh] of [['in the window that watched it', async () => {}, false], ...!reload ? [] : [['in a window opened after (a reload)', async () => {
      await page.reload();
      await page.waitForSelector('.xterm-rows', { state: 'attached', timeout: 30000 });
    }, true]]]) {
      await step();
      // The watching window was given the alternate screen as a repaint, so the main screen under it is whatever it saw live (maybe
      // nothing) and then the program's last frame; a window opened after gets the node's main screen, with the first line.
      const main = (p) => !p.alt && (!frame || p.rows.includes('ALT SCREEN')) && (!fresh || p.rows.includes(first));
      const after = await until(`the pane ${how} to show its main screen`, async () => {
        const p = await pane(page);
        return p && !p.mouse && main(p) ? p : null;
      }, 15000).catch(async () => pane(page));
      const e1 = after && !after.mouse;
      const e2 = after && main(after);
      console.log(`${e1 ? 'ok  ' : 'FAIL'} E1 ${label}, ${how}: ${e1 ? 'the mouse is the window\'s again (the wheel scrolls)' : 'the mouse still goes to the ended program'}`);
      console.log(`${e2 ? 'ok  ' : 'FAIL'} E2 ${label}, ${how}: ${e2 ? `the main screen is up${frame ? ', with the program\'s last frame on it' : ''}${fresh ? ', with the program\'s first line' : ''}` : `${after?.alt ? 'the alternate screen is up' : 'the main screen is up'}, showing ${JSON.stringify(after?.rows.replace(/\s+/g, ' ').slice(0, 120))}`}`);
      if (!e1) failed++;
      if (!e2) failed++;
    }
  };
  const begin = async (label) => {
    const before = runs();
    writeFileSync(join(scratch, 'modes'), '');
    await start('Shell');
    await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 15000 });
    await until(`${label}: the window to show the program with the mouse handed to it`, async () => {
      const p = await pane(page);
      return p?.mouse && p.alt && p.rows.includes('ALT SCREEN') ? p : null;
    });
    assert.equal(runs(), before + 1, `${label}: one run`);
    console.log(`ok   ${label}: the program set its modes (the mouse goes to it, the alternate screen shows)`);
    return runs();
  };
  const gone = (n) => () => { try { process.kill(Number(readFileSync(join(scratch, `pid.${n}`), 'utf8')), 0); return false; } catch { return true; } };

  // A: it ends by itself.
  const a = await begin('A');
  await page.focus('.xterm-helper-textarea');
  await page.keyboard.press('Enter');
  await until('A: the program to end', gone(a));
  // An ended agent opens on its history after a reload (its terminal went with it), so only the window that watched it shows the end.
  await check('A, ended by itself', `run ${a} first line`, false, true);
  assert.equal(runs(), a, 'A: an agent that ended well is not started again');

  // B: killed, and started again.
  const b = await begin('B');
  process.kill(Number(readFileSync(join(scratch, `pid.${b}`), 'utf8')), 'SIGKILL');
  await until('B: the node to start it again', () => runs() > b);
  await check('B, killed and started again', `run ${b + 1} first line`, true, false);

  assert.deepEqual(stack.errors, [], 'no page error');
  assert.equal(failed, 0, `${failed} check(s) failed (FAIL lines above)`);
  console.log('ok   e2e-terminal-exit-modes');
} finally {
  await stack?.close();
  rmSync(scratch, { recursive: true, force: true });
}

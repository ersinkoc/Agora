// A file dropped on the desktop app's window (docs/design/file-drop.md, option (a)), from the page's side: the shell's call
// `window.__agoraDrop` is made here as the shell makes it (apps/desktop/src-tauri/src/drop.rs), and a probe program on the node's real PTY
// reads the bytes the terminal sends.
//   D1  on a terminal of this machine's agent, the paths arrive quoted for the shell, each followed by a space, and with no Enter;
//   D2  on a pane of another machine nothing is sent and the pane says why;
//   D3  a name with a line break is not pasted, and the pane says why;
//   D4  in a plain browser (no shell) the page installs nothing.
// The page is told it runs in the desktop app as the shell tells it (`isTauri` and Tauri's `invoke`); the shell's own part (the native
// drop, this machine's node id, the point) is tested in its crate, and a real drop from Finder needs a person (the review's row 27).
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-desktop-drop.mjs   (E2E_ENGINE=webkit runs it in WebKit;
//   AGORA_SCREENSHOTS=<dir> saves the note in both themes)
//
// Needs sh and python3 on the node's machine (Linux or macOS). Uses a throw-away folder; changes nothing else.
import assert from 'node:assert/strict';
import { appendFileSync, existsSync, mkdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startStack } from './browser-harness.mjs';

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
const visible = (page) => page.evaluate(() => [...document.querySelectorAll('.terminal')].find((e) => e.getBoundingClientRect().width > 0)?.querySelector('.xterm-rows')?.innerText ?? '');
// The words of a note, as the page shows them in English.
const en = readFileSync(resolve(fileURLToPath(new URL('../locales/en/web.ftl', import.meta.url))), 'utf8');
const words = (id) => en.match(new RegExp(`^${id} = (.*)$`, 'm'))?.[1];

let stack;
try {
  stack = await startStack({ viewport: { width: 1280, height: 800 } });
  const { page, start, work } = stack;
  // D4 first, in this plain page: no shell, so nothing to call.
  assert.equal(await page.evaluate(() => typeof window.__agoraDrop), 'undefined', 'D4 a browser installs no drop function');
  console.log('ok   D4 a plain browser installs nothing');
  // From here on the page runs as in the desktop app: the shell puts `isTauri` and Tauri's `invoke` in the page before its scripts.
  await page.addInitScript(() => {
    window.isTauri = true;
    window.__TAURI_INTERNALS__ = { invoke: () => Promise.reject(new Error('no shell in this test')) };
  });
  await page.reload();
  await until('the page to take drops', () => page.evaluate(() => typeof window.__agoraDrop === 'function'));
  await start('Shell');
  await page.waitForSelector('.xterm-helper-textarea', { state: 'attached', timeout: 15000 });
  await page.waitForFunction(() => /\$\s*$/.test((document.querySelector('.xterm-rows')?.innerText ?? '').trim()), null, { timeout: 30000 });
  await page.focus('.xterm-helper-textarea');

  const log = join(work, 'drop.log'), ctl = join(work, 'drop.ctl');
  await page.keyboard.type(`python3 ${probePy} ${log} --ctl ${ctl}\n`, { delay: 2 });
  const lines = () => (existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n').filter(Boolean).map((l) => JSON.parse(l)) : []);
  await until('the probe to start', () => lines().some((l) => l.event === 'ready'));
  await until('the terminal to show the probe', async () => (await visible(page)).includes('PROBE READY'));
  const input = (from) => lines().slice(from).filter((l) => l.hex).map((l) => l.hex).join('');
  // A key typed after an action arrives after everything the action sent: the bytes between two marks are the action's.
  const mark = async (key, from) => {
    await page.focus('.xterm-helper-textarea');
    await page.keyboard.type(key);
    const k = hex(key);
    return until(`the probe to receive ${key}`, () => {
      const h = input(from);
      for (let i = 0; i < h.length; i += 2) if (h.startsWith(k, i)) return { before: h.slice(0, i), at: lines().length };
      return null;
    });
  };
  // The shell's call, at the middle of the terminal: the point in the webview's logical pixels, which are the page's CSS pixels here.
  const drop = (paths, local) => page.evaluate(({ paths, local }) => {
    const r = [...document.querySelectorAll('.terminal-host')].find((e) => e.getBoundingClientRect().width > 0).getBoundingClientRect();
    window.__agoraDrop({ paths, left_out: 0, x: r.x + r.width / 2, y: r.y + r.height / 2, width: window.innerWidth, local, windows: false });
  }, { paths, local });
  const measure = async (action) => {
    const { at } = await mark('Y', lines().length);
    await action();
    await sleep(300);
    return Buffer.from((await mark('Z', at)).before, 'hex').toString('latin1');
  };
  const note = () => page.evaluate(() => document.querySelector('[data-drop-note]')?.textContent ?? '');

  // D1: this machine's node is `laptop` (the harness enrolls it so).
  const pasted = await measure(() => drop(["/tmp/My File's.txt", '/tmp/plain.txt'], 'laptop'));
  assert.equal(pasted, `'/tmp/My File'\\''s.txt' /tmp/plain.txt `, `D1 the quoted paths and nothing else (${JSON.stringify(pasted)})`);
  assert.equal(await note(), '', 'D1 no note');
  console.log('ok   D1 a drop on this machine\'s terminal pastes the quoted paths, with no Enter');

  // D2: the same pane, as if it were another machine's.
  const elsewhere = await measure(() => drop(['/tmp/plain.txt'], 'desk'));
  assert.equal(elsewhere, '', `D2 nothing sent (${JSON.stringify(elsewhere)})`);
  await until('the note', async () => (await note()) === words('drop-elsewhere'));
  console.log('ok   D2 a pane on another machine gets a note and nothing else');
  const screenshots = process.env.AGORA_SCREENSHOTS;
  if (screenshots) {
    mkdirSync(screenshots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((mode) => document.documentElement.dataset.theme === mode, theme);
      await page.waitForTimeout(300);
      // The bottom of the terminal, where the note is: the probe's command line above it names this machine's folders.
      const box = await page.locator('.terminal-frame').filter({ has: page.locator('[data-drop-note]') }).first().boundingBox();
      const clip = { x: box.x, y: box.y + box.height - 140, width: box.width, height: 140 };
      await page.screenshot({ path: join(screenshots, `desktop-drop-note-${theme}.png`), clip, animations: 'disabled' });
    }
  }

  // D3: a name with a line break would submit what follows it.
  const unsafe = await measure(() => drop(['/tmp/a\nrm -rf ~'], 'laptop'));
  assert.equal(unsafe, '', `D3 nothing sent (${JSON.stringify(unsafe)})`);
  await until('the note', async () => (await note()) === words('drop-unsafe'));
  console.log('ok   D3 a name that cannot be pasted safely gets a note and nothing else');

  appendFileSync(ctl, 'quit\n');
  await until('the probe to exit', () => lines().some((l) => l.event === 'exit'));
  assert.deepEqual(stack.errors, [], 'no page errors');
  console.log(`PASS: in ${engine}, a file dropped in the desktop app pastes its quoted path only into this machine's terminal.`);
} finally {
  await stack?.close();
}

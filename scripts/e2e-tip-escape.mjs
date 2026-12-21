// Esc typed in an agent's terminal reaches the program there while the mouse only rests on a chip with a tooltip (t-12311): the tooltip
// closes and the program on the node's real PTY gets the byte 0x1b, once. With the keyboard on the chip itself Esc closes the tooltip
// alone and the program gets nothing.
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-tip-escape.mjs   (E2E_ENGINE=webkit runs it in WebKit)
//
// Needs sh and python3 (Linux or macOS). Uses a throw-away folder; changes nothing else.
import assert from 'node:assert/strict';
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startStack } from './browser-harness.mjs';

const probePy = fileURLToPath(new URL('./terminal-repaint/probe.py', import.meta.url));
async function until(what, ok, ms = 15000) {
  for (const end = Date.now() + ms; ;) {
    const v = await ok();
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 50));
  }
}

// The agent: it says which model it runs on (one usage line in the node's HOME, so its pane shows the model chip), then becomes the probe.
const own = mkdtempSync(join(tmpdir(), 'agt-te-'));
const log = join(own, 'esc.log'), ctl = join(own, 'esc.ctl');
mkdirSync(join(own, 'logs/p'), { recursive: true });
const agent = `printf '{"type":"assistant","id":"m1","cwd":"%s","model":"model-one","in":10,"out":1}\\n' "$PWD" > "${own}/logs/p/$2.jsonl"; exec python3 "${probePy}" "${log}" --ctl "${ctl}"`;
const manifest = `kind = "escprobe"
display_name = "Esc probe"
version = "1"
min_engine = 50
[process]
launch = ${JSON.stringify(['sh', '-c', agent, 'escprobe'])}
[session]
id_args = ["--session-id", "{session_id}"]
[usage]
source = "file"
[usage.file]
glob = "{home}/logs/*/*.jsonl"
format = "jsonl"
select = { path = "type", equals = "assistant" }
cwd = "cwd"
model = "model"
input = "in"
output = "out"
dedupe = "id"
mode = "delta"
`;

let stack;
try {
  stack = await startStack({ viewport: { width: 1280, height: 800 }, nodeEnv: { HOME: own }, manifests: { 'escprobe.toml': manifest } });
  const { page, run, proj, origin } = stack;
  const id = run(['agent', 'start', 'escprobe', '--cwd', proj]).match(/agent-\d+/)?.[0];
  await page.goto(`${origin}/#/agent/laptop%2F${id}`);
  const keys = page.locator('.xterm-helper-textarea').first();
  await keys.waitFor({ state: 'attached', timeout: 20000 });
  const lines = () => (existsSync(log) ? readFileSync(log, 'utf8').split('\n').filter(Boolean).flatMap((l) => { try { return [JSON.parse(l)]; } catch { return []; } }) : []);
  const input = () => lines().filter((l) => l.hex).map((l) => l.hex).join('');
  await until('the probe to start', () => lines().some((l) => l.event === 'ready'));

  const chip = page.locator('[data-model-chip][data-tip]:visible').first();
  await chip.waitFor({ timeout: 30000 });
  const bubble = page.locator('[data-tip-bubble]');
  const focusedTerminal = () => page.evaluate(() => document.activeElement?.classList.contains('xterm-helper-textarea') ?? false);

  await keys.focus();
  await chip.hover();
  await bubble.waitFor();
  assert.ok(await focusedTerminal(), 'the keyboard stays in the terminal while the mouse rests on the chip');
  await page.keyboard.press('Escape');
  await page.keyboard.type('Y'); // input keeps its order: all that Esc sent is before this
  await until('the program to get Y', () => input().endsWith('59'));
  assert.equal(input(), '1b59', 'the program got Esc once, then Y');
  assert.equal(await bubble.count(), 0, 'the tooltip closed');
  console.log('ok  Esc in the terminal reaches the program while the mouse rests on a chip, and the tooltip closes');

  await page.mouse.move(640, 500);
  await chip.focus();
  await bubble.waitFor();
  await page.keyboard.press('Escape');
  assert.equal(await bubble.count(), 0, 'the tooltip closed');
  await keys.focus();
  await page.keyboard.type('Z');
  await until('the program to get Z', () => input().endsWith('5a'));
  assert.equal(input(), '1b595a', 'Esc on the chip itself sent the program nothing');
  console.log('ok  with the keyboard on the chip, Esc closes the tooltip alone');
  appendFileSync(ctl, 'quit\n');
  assert.deepEqual(stack.errors, [], 'no page errors');
} finally {
  await stack?.close();
  rmSync(own, { recursive: true, force: true });
}

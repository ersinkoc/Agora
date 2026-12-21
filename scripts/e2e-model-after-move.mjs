// t-12333 in a real browser: an agent's card shows the model it switched to after its tool moved the running conversation into a new
// file, while another agent of the same kind works in the same folder.
//   Claude Code 2.1.352 did this at a login change: the new file is named after a new id, its first lines are copies of the old
//   file's, and every line keeps the process's own id (`session_id`). The node knew only the launch id, and with a peer in the folder
//   it counted only a file named after it, so the agent's usage and model stopped. The window kept the old model.
//   The fixture kind (scripts/fixtures/moved-session-agent.cjs) is launched with `--session-id <id>` the node chose, writes a line of
//   `model-before`, and on a signal file moves into a new file: a copy of that line, then a line of `model-after`.
//   1. Two agents of the kind run in one folder; the first one's row in the Agents list shows model-before.
//   2. It moves: its row and the model chip in its pane show model-after.
//   3. The other agent's row and pane still show model-before (the moved file is not its own).
//   4. The first agent's page counts its two lines once each (10 + 1, then 7 + 1): the copied line is not counted again.
// E2E_RED=1 leaves out the kind's `session` and `copy` keys, which is how the node read such files before t-12333, so step 2 fails.
// Only synthetic agents are used; see browser-harness.mjs for prerequisites. E2E_SHOTS=<dir> also writes model-after-move-e2e.png,
// and model-after-move-e2e-failed.png on a failure.
import { mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.E2E_SHOTS;

// The node's HOME: its usage reader looks for `{home}/logs/*/*.jsonl`.
const nodeHome = mkdtempSync(join(tmpdir(), 'agt-mm-'));
const logs = join(nodeHome, 'logs/p');
mkdirSync(logs, { recursive: true });
const fixture = fileURLToPath(new URL('./fixtures/moved-session-agent.cjs', import.meta.url));
const rowKeys = process.env.E2E_RED ? '' : 'session = "sid"\ncopy = "fork"\n';
const manifest = `kind = "ccmove"
display_name = "ccmove"
version = "1"
min_engine = 50
[process]
launch = ${JSON.stringify([process.execPath, fixture, logs])}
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
${rowKeys}`;

let stack;
try {
  stack = await startStack({ nodeEnv: { HOME: nodeHome } });
  const { page, run, home, proj, origin, errors } = stack;
  page.setDefaultTimeout(20000);
  writeFileSync(join(home, 'manifests/ccmove.toml'), manifest);
  const start = () => run(['agent', 'start', 'ccmove', '--cwd', proj]).match(/agent-\d+/)?.[0];
  const files = () => readdirSync(logs).filter((n) => n.endsWith('.jsonl')).map((n) => n.slice(0, -6));
  const until = async (ok, what) => {
    for (let end = Date.now() + 20000; Date.now() < end; await new Promise((r) => setTimeout(r, 200))) if (ok()) return true;
    throw new Error(`timed out: ${what}`);
  };
  // One at a time, so the file there after the first start is the first agent's (named after the id the node launched it with).
  const one = start();
  await until(() => files().length === 1, 'the first agent writes its file');
  const [firstId] = files();
  const two = start();
  await until(() => files().length === 2, 'the second agent writes its file');
  check(!!one && !!two && one !== two, `two agents of the kind run in one folder (${one}, ${two})`);
  // What the Agents list says of `agent` (its row names the model it reports), waited for until it says `text`.
  const row = async (agent, text) => {
    const it = page.locator(`[data-agent-row$="/${agent}"]`).first();
    await it.waitFor({ timeout: 30000 });
    const ok = await page.locator(`[data-agent-row$="/${agent}"]`, { hasText: text }).first()
      .waitFor({ timeout: 30000 }).then(() => true, () => false);
    return { ok, seen: (await it.textContent())?.replace(/\s+/g, ' ').trim() ?? '' };
  };
  // The agent's pane in the window, open alone (a press on a row opens or closes its pane): its head's model chip.
  const pane = async (agent, text) => {
    await page.goto(`${origin}/#/`);
    for (const other of [one, two]) {
      const it = page.locator(`[data-agent-row$="/${other}"]`).first();
      await it.waitFor({ timeout: 30000 });
      if ((await it.getAttribute('aria-pressed') === 'true') !== (other === agent)) await it.click();
    }
    const info = page.locator('[data-agent-info]');
    await info.first().waitFor({ timeout: 30000 });
    const ok = await info.locator('[data-model-chip]', { hasText: text }).first().waitFor({ timeout: 30000 }).then(() => true, () => false);
    return { ok, seen: (await info.allTextContents()).join(' | ').replace(/\s+/g, ' ').trim() };
  };
  // A fresh load reads the kinds again, now with the one above.
  await page.goto(`${origin}/#/`);
  await page.reload();

  // 1. Before the move.
  await page.goto(`${origin}/#/`);
  let got = await row(one, 'model-before');
  check(got.ok, `the first agent's row shows model-before (${got.seen})`);

  // 2. The move: the fixture writes the new file once its signal exists.
  writeFileSync(join(logs, `move-${firstId}`), '');
  got = await row(one, 'model-after');
  check(got.ok, `after the move, the first agent's row shows model-after (${got.seen})`);
  got = await pane(one, 'model-after');
  check(got.ok, `and so does the model chip in its pane (${got.seen})`);
  if (shots) {
    mkdirSync(shots, { recursive: true });
    await page.screenshot({ path: join(shots, 'model-after-move-e2e.png') });
  }
  // 4. Its tokens are its two lines once each: (10 + 1) + (7 + 1); the copied line is not counted again.
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${one}`)}`);
  const tokens = await page.getByText(/^\s*\d+ tokens? used\s*$/).first().textContent({ timeout: 20000 }).catch(() => '');
  check(/^\s*19 tokens used/.test(tokens ?? ''), `its page counts its two lines once each, 19 tokens (${tokens})`);

  // 3. The other agent is untouched.
  await page.goto(`${origin}/#/`);
  got = await row(two, 'model-before');
  check(got.ok && !got.seen.includes('model-after'), `the other agent's row still shows model-before (${got.seen})`);
  got = await pane(two, 'model-before');
  check(got.ok && !got.seen.includes('model-after'), `and so does its pane (${got.seen})`);

  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join('; ')}` : ''}`);
} catch (e) {
  console.log(`FAIL ${e.message.split('\n')[0]}`);
  if (shots) await stack?.page.screenshot({ path: join(shots, 'model-after-move-e2e-failed.png') }).catch(() => {});
  failed = true;
} finally {
  await stack?.close();
  rmSync(nodeHome, { recursive: true, force: true });
}
console.log(failed ? 'FAILED' : 'all ok');
process.exit(failed ? 1 : 0);

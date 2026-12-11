// ADR-0168 (t-5520 S3) in a real browser: a terminal agent's conversation, read by its node from the session file its tool writes,
// reaches the window, and the window's composer types into its terminal.
//   The agent is a shell of a kind with a `[transcript]` (Claude Code's shape), as crates/agora-node/tests/terminal_chat.rs starts it.
//   It writes a session file under a HOME of this script's own (the node's readers look there, never in the real one). In it are the
//   person's request and its first words. Then it waits for a line typed into its terminal and appends that line as the person's
//   message, a Bash call with its result, and an answer.
//   1. The full-size view has Terminal | Conversation, on Terminal. Conversation shows the request and the first words, with a
//      composer.
//   2. A line sent from that composer reaches the terminal. The agent writes it to its file, and the Conversation shows it, then
//      the Bash call, an Edit with its change under its row (from the agent's own record of it) and the answer, in the file's
//      order, once each. With the whole file on screen, Load earlier messages is not offered.
//   3. In the window, the agent's pane offers Conversation beside Terminal and shows the same conversation.
//   4. A kind without a `[transcript]` has neither the switch nor the view.
// Only shells and the fake agents are used; see browser-harness.mjs for prerequisites. E2E_SHOTS=<dir> also writes
// terminal-chat-e2e-{focus,pane}.png, and terminal-chat-e2e-failed.png on a failure.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.E2E_SHOTS;

// The node's HOME: its usage reader looks for `{home}/logs/*/*.jsonl`.
const nodeHome = mkdtempSync(join(tmpdir(), 'agt-th-'));
mkdirSync(join(nodeHome, 'logs/p'), { recursive: true });
const file = join(nodeHome, 'logs/p/session.jsonl');
// One record appended by `printf` (no single quote in any record).
const put = (rec) => `printf '%s\\n' '${JSON.stringify(rec)}' >> "$f"; `;
const human = (content) => ({ type: 'user', userType: 'external', timestamp: '2026-12-10T10:00:00.000Z', origin: { kind: 'human' }, message: { role: 'user', content } });
const says = (content, timestamp = '2026-12-10T10:00:01.000Z') => ({ type: 'assistant', userType: 'external', timestamp, message: { role: 'assistant', content } });
const REQUEST = 'fix the parser';
const FIRST = 'Looking at the parser first.';
const TYPED = 'and keep the old tests';
const ANSWER = 'Fixed, and the old tests still pass.';
const script = [
  `d="$(pwd -P)"; f='${file}'; `,
  `printf '{"type":"usage","cwd":"%s","model":"m","in":1,"out":1}\\n' "$d" > "$f"; `,
  put(human(REQUEST)),
  put(says([{ type: 'text', text: FIRST }])),
  `echo ready; IFS= read -r line; `,
  // The person's line as typed (the composer's text; no quote or backslash in it).
  `printf '{"type":"user","userType":"external","timestamp":"2026-12-10T10:01:00.000Z","origin":{"kind":"human"},"message":{"role":"user","content":"%s"}}\\n' "$line" >> "$f"; `,
  put(says([{ type: 'tool_use', id: 'toolu_1', name: 'Bash', input: { command: 'cargo test -p parser' } }], '2026-12-10T10:01:01.000Z')),
  put({ type: 'user', userType: 'external', timestamp: '2026-12-10T10:01:04.000Z', message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: 'toolu_1', content: 'test result: ok. 12 passed' }] } }),
  // An Edit, and Claude Code's own record of its change beside the result (t-5520): the change shows under the Edit's row.
  put(says([{ type: 'tool_use', id: 'toolu_2', name: 'Edit', input: { file_path: 'src/parser.rs', old_string: 'old_rule()', new_string: 'new_rule()' } }], '2026-12-10T10:01:04.500Z')),
  put({ type: 'user', userType: 'external', timestamp: '2026-12-10T10:01:04.800Z', message: { role: 'user', content: [{ type: 'tool_result', tool_use_id: 'toolu_2', content: 'The file src/parser.rs has been updated successfully.' }] },
    toolUseResult: { filePath: 'src/parser.rs', structuredPatch: [{ oldStart: 7, oldLines: 3, newStart: 7, newLines: 3, lines: [' fn parse() {', '-    old_rule()', '+    new_rule()', ' }'] }] } }),
  put(says([{ type: 'text', text: ANSWER }], '2026-12-10T10:01:05.000Z')),
  'exec sleep 600',
].join('');
const manifest = (kind, transcript) => `kind = "${kind}"
display_name = "${kind}"
version = "1"
min_engine = 27
[process]
launch = ${JSON.stringify(['sh', '-c', script])}
[usage]
source = "file"
[usage.file]
glob = "{home}/logs/*/*.jsonl"
format = "jsonl"
select = { path = "type", equals = "usage" }
cwd = "cwd"
model = "model"
input = "in"
output = "out"
mode = "delta"
[reply]
select = { path = "userType", equals = "external" }
role = "message.role"
person = "user"
agent = "assistant"
parts = "message.content"
time = "timestamp"
${transcript ? '[transcript]\nformat = "claude-code.jsonl.v1"\n' : ''}`;

let stack;
try {
  stack = await startStack({ nodeEnv: { HOME: nodeHome } });
  const { page, run, home, proj, origin, errors } = stack;
  page.setDefaultTimeout(20000);
  writeFileSync(join(home, 'manifests/ccsh.toml'), manifest('ccsh', true));
  writeFileSync(join(home, 'manifests/plainsh.toml'), manifest('plainsh', false));
  const agent = run(['agent', 'start', 'ccsh', '--cwd', proj]).match(/agent-\d+/)?.[0];
  check(!!agent, `the transcript kind started (${agent})`);
  // A fresh load reads the kinds again, now with the two above.
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
  await page.reload();

  // 1. The full-size view: Terminal | Conversation, on Terminal.
  const switcher = page.locator('[data-terminal-chat-switch]');
  await switcher.waitFor({ timeout: 30000 });
  check(await switcher.locator('[aria-pressed="true"]').getAttribute('data-view') === 'terminal', 'the full-size view starts on Terminal');
  await switcher.locator('[data-view="chat"]').click();
  const log = page.locator('[role="log"]').first();
  await log.getByText(REQUEST).waitFor({ timeout: 30000 });
  check(true, 'Conversation shows the request read from the session file');
  check(await log.getByText(FIRST).count() > 0, 'and the agent\'s first words');
  const box = page.locator('form textarea').first();
  check(await box.isVisible(), 'Conversation has a composer');

  // 2. The composer types into the terminal; the agent's file says it back, then the call and the answer.
  await box.fill(TYPED);
  await box.press('Enter');
  await log.getByText(TYPED).waitFor({ timeout: 30000 });
  check(true, 'a line sent from the composer reached the terminal and came back through the file');
  await log.getByText(ANSWER).waitFor({ timeout: 30000 });
  check(true, 'the answer after it arrives live');
  check(await log.getByText('cargo test -p parser').count() > 0, 'the Bash call is a step of the turn');
  // The Edit's change, from the agent's own record, is under the Edit's row: its removed and added lines.
  const change = log.locator('[data-diff-path="src/parser.rs"]');
  await change.first().waitFor({ state: 'attached', timeout: 10000 });
  const changed = await change.first().evaluate((el) => ({ row: el.querySelector('summary')?.textContent ?? '', body: el.textContent ?? '' }));
  check(/Edited/.test(changed.row) && changed.body.includes('old_rule()') && changed.body.includes('new_rule()'), `the Edit's change shows under its row (${changed.row.trim()})`);
  const order = await log.evaluate((el, [a, b]) => { const t = el.textContent ?? ''; return t.indexOf(a) >= 0 && t.indexOf(a) < t.indexOf(b); }, [TYPED, ANSWER]);
  check(order, 'the typed line comes before the answer it led to');
  // The whole file is on screen, its usage record first (which gives no entry): the first entry is the file's start (ADR-0168,
  // 2026-12-11), so nothing older is offered.
  check(await page.getByRole('button', { name: 'Load earlier messages' }).count() === 0, 'the whole file on screen offers no Load earlier messages');
  // Counted in the log's text until it settles (an older page is merged in as it arrives).
  const times = () => log.evaluate((el, r) => (el.textContent ?? '').split(r).length - 1, REQUEST);
  let shown = await times();
  for (let end = Date.now() + 5000; shown !== 1 && Date.now() < end; shown = await times()) await page.waitForTimeout(250);
  check(shown === 1, `the request is shown once (${shown})`);
  if (shots) {
    mkdirSync(shots, { recursive: true });
    // The turn's steps opened, so the shot shows the Edit's change under its row.
    const group = log.locator('details[data-steps]').filter({ has: change });
    if (await group.count() && !(await group.first().evaluate((d) => d.open))) await group.first().locator('summary').first().click();
    await change.first().scrollIntoViewIfNeeded();
    await page.screenshot({ path: join(shots, 'terminal-chat-e2e-focus.png') });
  }
  await switcher.locator('[data-view="terminal"]').click();
  check(await page.locator('form textarea').count() === 0, 'back on Terminal, the composer is gone');

  // 3. The window: the agent's pane offers Conversation beside Terminal.
  // Home again: the agent opened full size is open in the window too (its row pressed); a click on its row would close it.
  await page.goto(`${origin}/#/`);
  const row = page.locator(`[data-agent-row$="/${agent}"]`).first();
  await row.waitFor();
  await page.waitForTimeout(1000);
  if (await row.getAttribute('aria-pressed') !== 'true') await row.click();
  const view = page.locator('[data-pane-head]').filter({ hasText: 'ccsh' }).locator('[data-pane-view="conversation"]').first();
  await view.waitFor({ timeout: 20000 });
  check(true, 'the pane offers Conversation');
  await view.click();
  await page.locator('[data-agent-screen] [role="log"]').getByText(ANSWER).first().waitFor({ timeout: 20000 });
  check(true, 'the pane\'s Conversation shows the same conversation');
  if (shots) await page.screenshot({ path: join(shots, 'terminal-chat-e2e-pane.png') });

  // 4. A kind without a transcript: no switch, no view.
  const plain = run(['agent', 'start', 'plainsh', '--cwd', proj]).match(/agent-\d+/)?.[0];
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${plain}`)}`);
  await page.locator('header').getByText('plainsh').first().waitFor({ timeout: 20000 }).catch(() => {});
  await page.waitForTimeout(1500);
  check(await page.locator('[data-terminal-chat-switch]').count() === 0, 'a kind without a transcript has no switch');
  await page.goto(`${origin}/#/`);
  const plainRow = page.locator(`[data-agent-row$="/${plain}"]`).first();
  await plainRow.waitFor();
  await page.waitForTimeout(1000);
  if (await plainRow.getAttribute('aria-pressed') !== 'true') await plainRow.click();
  const plainHead = page.locator('[data-pane-head]').filter({ hasText: 'plainsh' }).first();
  await plainHead.locator('[data-pane-view="agent"]').waitFor({ timeout: 20000 });
  await page.waitForTimeout(1000);
  check(await plainHead.locator('[data-pane-view="conversation"]').count() === 0, 'nor a Conversation view in its pane (whose Terminal view is there)');

  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join('; ')}` : ''}`);
} catch (e) {
  console.log(`FAIL ${e.message.split('\n')[0]}`);
  if (shots) await stack?.page.screenshot({ path: join(shots, 'terminal-chat-e2e-failed.png') }).catch(() => {});
  failed = true;
} finally {
  await stack?.close();
  rmSync(nodeHome, { recursive: true, force: true });
}
console.log(failed ? 'FAILED' : 'all ok');
process.exit(failed ? 1 : 0);

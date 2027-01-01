// t-16340 with a real hub, node and terminal agent on a phone (390x844): the status row over a coding agent's terminal.
//   1. The terminal keeps its size from before a turn, through it and after it: neither the row nor the size the agent is told moves.
//   2. While it works, a tap on the cut words shows them whole; a second tap closes them, and so does Escape. The terminal stays.
//   3. A request closes them. Allow and Deny are free to press, nothing lies over them, no words can be opened over them, and Allow answers.
// Only a synthetic agent (scripts/fixtures/terminal-turn-agent.cjs). E2E_ENGINE=webkit runs it in WebKit. E2E_SHOTS=<dir> saves pictures.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { pressAnswer } from './e2e-frame.mjs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { startStack } from './browser-harness.mjs';

if (process.platform === 'win32') {
  console.log("skip  e2e-phone-activity: on Windows the agent's program does not hear the sizes its terminal is given, and a turn's hooks need Git Bash");
  process.exit(0);
}
let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.E2E_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const home = mkdtempSync(join(tmpdir(), 'agt-pa-'));
mkdirSync(join(home, 'logs/p'), { recursive: true });
const fixture = fileURLToPath(new URL('./fixtures/terminal-turn-agent.cjs', import.meta.url));
const TOOL = 'mcp__settings_window__change_the_schedule_of_the_quiet_hours';
const event = (name, state, ask, call) => `[[hooks.event]]\nname = "${name}"\nstate = "${state}"\n${ask ? `ask = "${ask}"\n` : ''}${call ? `call = "${call}"\n` : ''}`;
const manifest = `kind = "turnsh"
display_name = "turnsh"
version = "1"
min_engine = 55
[process]
launch = ${JSON.stringify([process.execPath, fixture, home, join(home, 'logs/p/phone-activity.jsonl'), TOOL])}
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
[transcript]
format = "claude-code.jsonl.v1"
[hooks]
format = "claude_settings_json"
flag = ["--settings", "{hooks_file}"]
session = "session_id"
tool = "tool_name"
call = "tool_use_id"
ask_max_s = 180
${event('UserPromptSubmit', 'working')}${event('PreToolUse', 'working', '', 'start')}${event('PermissionRequest', 'blocked', 'permission')}${event('PostToolUse', 'working', 'end', 'end')}${event('Stop', 'idle', 'end')}[[rules]]
id = "never"
state = "working"
priority = 1
region = "bottom_lines(2)"
contains = "NEVER-ON-SCREEN"
`;
const act = name => writeFileSync(join(home, `do-${name}`), '');
const lines = name => (existsSync(join(home, name)) ? readFileSync(join(home, name), 'utf8').trim().split('\n') : []);

let stack;
try {
  stack = await startStack({ viewport: { width: 390, height: 844 }, nodeEnv: { HOME: home }, manifests: { 'turnsh.toml': manifest } });
  const { page, run, proj, errors } = stack;
  page.setDefaultTimeout(20000);
  const id = run(['agent', 'start', 'turnsh', '--cwd', proj]).match(/agent-\d+/)?.[0];
  check(!!id, `the agent started (${id})`);
  await page.evaluate(a => { location.hash = `#/agent/${encodeURIComponent(`laptop/${a}`)}`; }, id);
  const row = page.locator('.agent-phone-status');
  const term = page.locator('.xterm').first();
  await term.waitFor();
  const settled = () => page.waitForTimeout(1200);
  await settled();
  const look = async () => {
    const box = async l => { const b = await l.boundingBox(); return b && [b.x, b.y, b.width, b.height].map(n => Math.round(n)).join(','); };
    return { row: await box(row), terminal: await box(term), told: lines('sizes').length, size: lines('sizes').at(-1) };
  };
  const same = (a, b, what) => check(JSON.stringify(a) === JSON.stringify(b), `${what}: ${JSON.stringify(b)}`);
  const shot = async name => { if (shots) await page.screenshot({ path: join(shots, `phone-activity-${name}.png`), animations: 'disabled' }); };
  const words = page.locator('[data-phone-activity-whole]');
  const line = page.locator('[data-phone-activity-open]');
  const said = page.locator('[data-phone-doing]');

  const idle = await look();
  console.log(`idle ${JSON.stringify(idle)}`);
  // Count what the terminal program actually received after its first settled size, including transient resizes.
  check(idle.told > 0, 'the program logged its initial size');
  for (let n = 1; n <= 3; n++) {
    act('work' + n);
    await said.waitFor();
    await settled();
    same(idle, await look(), 'the terminal stays put during turn ' + n);
    act('idle' + n);
    await line.waitFor({ state: 'detached' });
    await settled();
    same(idle, await look(), 'the terminal stays put after turn ' + n);
  }
  same([idle.size], lines('sizes').slice(idle.told - 1), 'one terminal size over three turns');
  act('begin');
  await said.waitFor();
  await settled();
  same(idle, await look(), 'a turn that begins moves nothing');
  act('gap');
  await said.waitFor({ state: 'detached' });
  await settled();
  same(idle, await look(), 'a gap between two steps moves nothing');
  act('edit');
  await said.waitFor();
  await settled();

  const cut = await said.evaluate(el => ({ text: el.textContent, cut: el.scrollWidth > el.clientWidth || !el.textContent.includes('quiet_hours') }));
  check(await line.count() === 1, `the words are a button (${JSON.stringify(cut)})`);
  await line.click();
  await words.waitFor();
  check((await words.textContent()).includes(TOOL), 'a tap shows them whole');
  await shot('open');
  same(idle, await look(), 'open, the terminal keeps its place and size');
  await line.click();
  await words.waitFor({ state: 'detached' });
  check(true, 'a second tap closes them');
  await line.click();
  await words.waitFor();
  await page.keyboard.press('Escape');
  await words.waitFor({ state: 'detached' });
  check(true, 'Escape closes them');

  await line.click();
  await words.waitFor();
  act('ask');
  const allow = page.locator('button:not([aria-disabled])', { hasText: /^Allow$/ }).locator('visible=true').first();
  const deny = page.locator('button:not([aria-disabled])', { hasText: /^Deny$/ }).locator('visible=true').first();
  // A request with something to read starts short: its bar says Review and decide, which opens the card with its answers.
  const review = page.getByRole('button', { name: 'Review and decide' }).locator('visible=true').first();
  await review.waitFor({ timeout: 30000 });
  check(await words.count() === 0, 'a request closes them');
  check(await line.count() === 0, 'and none can be opened over it');
  await shot('asked');
  await review.click();
  await allow.waitFor();
  for (const [name, button] of [['Allow', allow], ['Deny', deny]]) check(await button.evaluate(el => {
    const r = el.getBoundingClientRect();
    return [[r.left + 4, r.top + 4], [r.right - 4, r.top + 4], [r.left + r.width / 2, r.top + r.height / 2], [r.left + 4, r.bottom - 4], [r.right - 4, r.bottom - 4]]
      .every(([x, y]) => el.contains(document.elementFromPoint(x, y)));
  }), `${name} is free over its whole area`);
  await shot('request');
  await pressAnswer(allow);
  const until = Date.now() + 15000;
  while (!lines('hooks').some(l => l.startsWith('PermissionRequest:')) && Date.now() < until) await page.waitForTimeout(100);
  check(lines('hooks').some(l => l.startsWith('PermissionRequest:') && l.includes('"allow"')), 'Allow answers it');
  act('goon');
  await line.waitFor();
  check(await words.count() === 0, 'after it the words do not open by themselves');
  act('end');
  await line.waitFor({ state: 'detached' });
  await settled();
  const after = await look();
  // A request may take room while it stands; once the turn is over everything is as before it.
  // The size is the very one of before it, also in columns (t-17793).
  same({ ...idle, told: after.told }, after, 'after the turn everything is as before it');
  await shot('idle');
  console.log(`sizes ${lines('sizes').join(' ')}`);
  const own = errors.filter(e => !/favicon/.test(e));
  check(own.length === 0, `no page errors ${own.join(' | ')}`);
} catch (e) {
  check(false, String(e?.stack ?? e));
  console.log(`hooks ${JSON.stringify(lines('hooks'))}\nsession ${JSON.stringify(lines('logs/p/phone-activity.jsonl'))}`);
  if (stack) console.log(stack.run(['agent', 'list']));
  if (shots && stack) await stack.page.screenshot({ path: join(shots, 'phone-activity-failed.png') }).catch(() => {});
} finally {
  await stack?.close();
  rmSync(home, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);

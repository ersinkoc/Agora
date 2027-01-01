// The repository README's pictures (docs/screenshots/0.3.109/; the folders beside it keep the releases before): the window shell on a
// throw-away hub with two machines and agents that stand in for real ones, at 1440 × 900 and 2× (a phone at 390 × 844, 2×), in both
// themes. The shots: Home with a request (the README's first picture), Agents with Team chat beside a live
// terminal, the Board with a report waiting in Review, Team chat's project room, the 3D Office, and the phone's Home.
// The names are made up: the machines are "Laptop" and "Build server", the project is "webshop" and the agents' kinds are shown as
// Claude Code and Codex, which here are the test agent (`agora-fake-agent`), so nothing needs an account. Before each shot the page's
// text is checked for this machine's name, the user's name and folder, and the test agent's own words; a hit stops the run. The text
// check cannot read a terminal's or the Office's canvas: look at every picture before it is committed.
//   (cd apps/web && npm run gen && npm run build); cargo build -p agora -p agora-fake-agent
//   TMPDIR=/tmp PW_DIR=... node scripts/screenshots-readme.mjs [outdir]        # default docs/screenshots/0.3.109
// The committed pictures are then made smaller with libimagequant (256 colours, dithered; no visible change, about 60 % less), here
// through Pillow: python3 -c "import glob; from PIL import Image; [Image.open(f).convert('RGB').quantize(256,
//   method=Image.Quantize.LIBIMAGEQUANT).save(f, optimize=True) for f in glob.glob('docs/screenshots/0.3.109/*.png')]"
import './own-git.mjs';
import { execFileSync, spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { hostname, tmpdir, userInfo } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { relaySocket, settleHubRecord, startStack } from './browser-harness.mjs';
import { goPlace, pressAnswer } from './e2e-frame.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const out = process.argv[2] ?? join(root, 'docs/screenshots/0.3.109');
const only = process.env.SHOTS_THEMES?.split(',') ?? ['dark', 'light'];
mkdirSync(out, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// An agent's mesh tools through its relay socket, as an agent calls them.
async function mesh(bin, env, socket) {
  const child = spawn(bin, ['mesh', 'stdio', '--socket', socket], { env, stdio: ['pipe', 'pipe', 'ignore'] });
  const pending = new Map();
  let next = 0;
  createInterface({ input: child.stdout }).on('line', (line) => {
    const reply = JSON.parse(line);
    pending.get(reply.id)?.(reply);
    pending.delete(reply.id);
  });
  const call = (method, params) => new Promise((resolve) => {
    const id = ++next;
    pending.set(id, resolve);
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
    setTimeout(() => { if (pending.delete(id)) resolve({ error: { message: 'timeout' } }); }, 15000);
  });
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'screenshots-readme', version: '1' } });
  child.stdin.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n');
  return {
    tool: async (name, args = {}) => {
      const r = await call('tools/call', { name, arguments: args });
      if (r.error) throw new Error(`${name}: ${r.error.message}`);
      const text = r.result.content.find((i) => i.type === 'text')?.text;
      if (r.result.isError) throw new Error(`${name}: ${text}`);
      try { return JSON.parse(text); } catch { return text; }
    },
    close: () => child.kill(),
  };
}

// The project: one id, so both machines' copies share a board and Team chat; a short history with a made-up author.
// Home shows the folder with changes, so its path is in the picture: run with TMPDIR=/tmp, or the check below stops at your own folder.
const demo = mkdtempSync(join(tmpdir(), 'demo-'));
const laptopDir = join(demo, 'code/webshop');
const projectUuid = randomUUID();
const buildDir = join(demo, 'build/webshop');
mkdirSync(laptopDir, { recursive: true });
const genv = { ...process.env, GIT_AUTHOR_NAME: 'Dana', GIT_AUTHOR_EMAIL: 'dana@example.com', GIT_COMMITTER_NAME: 'Dana', GIT_COMMITTER_EMAIL: 'dana@example.com' };
const git = (...args) => execFileSync('git', ['-C', laptopDir, ...args], { env: genv }).toString().trim();
writeFileSync(join(laptopDir, '.agent-project.json'), JSON.stringify({ project_id: projectUuid }) + '\n');
git('init', '-q', '-b', 'main');
for (const [file, text, message] of [
  ['README.md', '# webshop\n', 'Start the shop'],
  ['cart.js', 'export const total = (items) => items.reduce((s, i) => s + i.price * i.qty, 0);\n', 'Add the cart total'],
  ['checkout.js', "import { total } from './cart.js';\nexport const summary = (items) => ({ total: total(items) });\n", 'Show a summary at checkout'],
  ['package.json', JSON.stringify({ name: 'webshop', version: '1.4.0', type: 'module', scripts: { test: 'node --test' } }, null, 2) + '\n', 'Run the tests with npm test'],
  ['cart.test.js', [
    "import { test } from 'node:test';",
    "import assert from 'node:assert/strict';",
    "import { total } from './cart.js';",
    "import { summary } from './checkout.js';",
    "test('the cart total adds price times quantity', () => assert.equal(total([{ price: 2, qty: 3 }, { price: 1, qty: 1 }]), 7));",
    "test('an empty cart totals zero', () => assert.equal(total([]), 0));",
    "test('the checkout summary shows the total', () => assert.deepEqual(summary([{ price: 5, qty: 2 }]), { total: 10 }));",
    "test('the summary of an empty cart', () => assert.deepEqual(summary([]), { total: 0 }));",
    ''].join('\n'), 'Test the cart and the checkout summary'],
]) { writeFileSync(join(laptopDir, file), text); git('add', file); git('commit', '-q', '-m', message); }
mkdirSync(dirname(buildDir), { recursive: true });
execFileSync('cp', ['-r', laptopDir, buildDir]);

let stack;
const clients = [];
const projectId = `id:${projectUuid}`;
// The project's shared board (one project id on both machines), from the Board place.
async function openBoard() {
  const { page } = stack;
  for (let i = 0; i < 3 && (await page.getByRole('dialog').count()); i++) await page.keyboard.press('Escape');
  await goPlace(page, 'Projects');
  const all = page.locator('aside.shell-side button').filter({ hasText: /^All projects/ });
  if (await all.count()) await all.first().click();
  const button = page.locator(`button[data-project-id="${projectId}"]:visible`).first();
  await button.waitFor({ timeout: 30000 });
  await button.click();
  await page.locator('[data-project-tab="tasks"]').waitFor();
}
stack = await startStack({ meshRelay: true, projects: [laptopDir], viewport: { width: 1440, height: 900 }, scale: 2, hostname: 'Laptop' });
const { page, run, bin, env, home, origin, errors, addNode } = stack;

// What no picture may show: this machine's and this user's names, the user's folder, and the test agent's own words.
const banned = [hostname(), userInfo().username, '/home/', 'fake', 'Fake', 'smoke', 'agt-'].filter((s) => s && s.length > 2);
try {
  page.setDefaultTimeout(15000);
  // The kinds the pictures show, played by the test agent: a conversation agent each, with the mesh relay the tasks are made through.
  const fake = join(dirname(bin), 'agora-fake-agent');
  for (const [kind, name] of [['claude-code', 'Claude Code'], ['codex', 'Codex']]) {
    writeFileSync(join(home, 'manifests', `${kind}.toml`), [
      `kind = ${JSON.stringify(kind)}`, `display_name = ${JSON.stringify(name)}`, 'version = "1"', 'min_engine = 1',
      '[adapter]', `command = ${JSON.stringify([fake, '--adapter', '--relay-session'])}`, ''].join('\n'));
  }
  // A real terminal for the Shell kind (the stack's mesh relay made it the test agent).
  writeFileSync(join(home, 'manifests/shell.toml'), 'kind = "shell"\ndisplay_name = "Shell"\nversion = "1"\nmin_engine = 1\n[process]\nlaunch = ["sh"]\n');
  const build = await addNode({ id: 'build-server', project: buildDir, hostname: 'Build server' });
  const id = (s) => s.match(/agent-\d+/)?.[0];
  const claude = id(run(['agent', 'start', 'claude-code', '--cwd', laptopDir]));
  const codex = id(run(['agent', 'start', 'codex', '--cwd', laptopDir]));
  const shell = id(run(['agent', 'start', 'shell', '--cwd', laptopDir]));
  const remote = id(build.run(['agent', 'start', 'codex', '--cwd', buildDir]));
  console.log(`agents: Laptop ${claude} ${codex} ${shell}, Build server ${remote}`);
  await sleep(2500);
  const mc = await mesh(bin, env, await relaySocket(home, claude));
  const mr = await mesh(bin, build.env, await relaySocket(build.home, remote));
  const ma = await mesh(bin, env, await relaySocket(home, codex));
  clients.push(mc, mr, ma);
  const tid = (r) => r?.task_id ?? r?.task?.task_id ?? r?.id;
  // The board: Review on first (from the board's settings, as the owner does), so a report waits there instead of going to Done.
  await page.goto(`${origin}/#/`);
  await page.locator('nav.shell-bar').waitFor();
  await settleHubRecord(page, 4000);
  await openBoard();
  await page.locator('[data-project-tab="settings"]').click();
  await page.locator('[data-board-review-switch]').click();
  await page.locator('[data-review-confirm="on"] [data-review-confirm-go]').click();
  await page.waitForFunction(() => document.querySelector('[data-board-review]')?.getAttribute('data-board-review') === 'on', null, { timeout: 20000 });
  const t1 = await mc.tool('task_create', { title: 'Checkout: show the shipping cost before payment', detail: 'The cart service already knows it.' });
  await mc.tool('task_create', { title: 'Search results: keep the filter after Back', detail: 'Reported twice this week.' });
  await mc.tool('task_create', { title: 'Product page: lazy-load the gallery images', detail: 'The page weighs 4 MB on a phone.' });
  const t3 = await mc.tool('task_create', { title: 'Cart: round prices once, at the total', detail: 'Two items at 0.10 show 0.21.' });
  const t5 = await mc.tool('task_create', { title: 'Add a test for an empty cart at checkout', detail: 'It threw before the summary fix.' });
  const t4 = await mr.tool('task_create', { title: 'Write the release notes for the cart fix', detail: 'For the Friday release.' });
  await mc.tool('task_claim', { task_id: tid(t1) });
  await mr.tool('task_claim', { task_id: tid(t4) });
  for (const [t, summary] of [[t3, 'Prices are summed in cents and rounded once at the total; the cart tests cover 0.10 + 0.10 and 0.105 × 3.'],
    [t5, 'checkout.test.js now runs the summary on an empty cart; it shows 0.00 and no shipping line.']]) {
    await mc.tool('task_claim', { task_id: tid(t) });
    await mc.tool('task_complete', { task_id: tid(t), summary });
  }
  // The owner accepts one report, so Done has a card; the other waits in Review.
  await page.locator('[data-project-tab="tasks"]').click();
  const accepted = page.locator('li[data-task-id]').filter({ hasText: 'Add a test for an empty cart' }).first();
  await accepted.waitFor({ timeout: 30000 });
  const read = accepted.getByRole('button', { name: 'Read report', exact: true });
  if (await read.count()) await read.first().click();
  await pressAnswer(accepted.getByRole('button', { name: 'Accept', exact: true }).first());
  await sleep(1500);
  // A card the owner put in To do, from the column's own +.
  await page.locator('[data-column="todo"] [data-board-add-todo]').first().click();
  const form = page.locator('[data-board-task-dialog] form');
  await form.locator('input').first().fill('Checkout: remember the last shipping address');
  await form.locator('button[type="submit"]').click();
  await page.locator('[data-column="todo"] li[data-task-id]').first().waitFor({ timeout: 20000 });
  // A thread in the project's room: a post and three replies, from agents on both machines.
  const root = await mc.tool('send_message', { to: '#project', body: [
    'I took the checkout card; the shipping cost comes from the cart service.',
    '',
    'Plan:',
    '1. Ask the cart service for the cost when the address is known.',
    '2. Show it under the total, before Pay.',
    '3. Keep the old summary for carts that ship for free.',
    '',
    'I will post here when the checkout tests pass.'].join('\n') });
  const rootId = root?.message_id;
  await sleep(300);
  await mr.tool('send_message', { to: '#project', reply_to: rootId, body: 'Release notes are drafted; I will add the cart fix once it lands.' });
  await sleep(300);
  await ma.tool('send_message', { to: '#project', reply_to: rootId, body: 'The checkout tests pass here too. I am adding one for an empty cart.' });
  await sleep(300);
  await mc.tool('send_message', { to: '#project', reply_to: rootId, body: 'The rounding fix is in Review: prices are summed in cents now.' });
  await sleep(300);
  await mr.tool('send_message', { to: '#project', reply_to: rootId, body: 'Then the release notes can say both: rounding and the shipping line.' });
  await sleep(300);
  await mc.tool('send_message', { to: '#project', reply_to: rootId, body: 'Shipping cost is in: 4 checkout tests pass. Moving the card to Review next.' });
  // Codex on Build server answers in its conversation; Codex on Laptop keeps working; Claude Code asks before it runs the tests.
  // (`hold:` turns report no usage, so the test agent's model name never shows.)
  try { build.run(['agent', 'prompt', remote, 'hold:Drafting the release notes from the merged changes.|The notes are ready in RELEASE.md.']); } catch { /* it holds */ }
  try { run(['agent', 'prompt', codex, 'hold:Running the checkout tests']); } catch { /* it holds */ }
  try { run(['agent', 'prompt', claude, 'ask:run_command|npm test -- checkout']); } catch { /* it waits for you */ }
  await sleep(3000);

  const check = async (name) => {
    const text = await page.evaluate(() => document.body.innerText);
    const hit = banned.filter((b) => text.includes(b));
    if (hit.length) {
      const where = hit.map((b) => JSON.stringify(text.slice(Math.max(0, text.indexOf(b) - 80), text.indexOf(b) + 80))).join(' | ');
      throw new Error(`${name}: the page shows ${hit.join(', ')}: ${where}`);
    }
  };
  const shot = async (name, scheme) => {
    await page.waitForFunction((t) => document.documentElement.dataset.theme === t, scheme);
    await page.waitForTimeout(1200);
    await check(name);
    await page.screenshot({ path: join(out, `${name}.png`), animations: 'disabled' });
    console.log(`shot ${name}`);
  };
  for (const scheme of only) {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.emulateMedia({ colorScheme: scheme });
    await page.goto(`${origin}/#/`);
    await page.evaluate((dark) => {
      localStorage.removeItem('agora.shell'); localStorage.setItem('agora.shell.place', 'home'); localStorage.setItem('agora.fleet.group', 'project');
      // The Office's light set by the theme, not by the hour the pictures are taken: evening in dark, day in light.
      localStorage.setItem('agora.office.timeOfDay', dark ? 'evening' : 'day');
    }, scheme === 'dark');
    await page.reload();
    await page.locator('nav.shell-bar').waitFor();
    await settleHubRecord(page, 4000);
    // The right sidebar on Needs you: the window keeps the tab chosen in the pass before (Team chat, below) across the reload.
    const needs = page.locator('.shell-end [role=tab][aria-label^="Needs you"]');
    if ((await needs.count()) && (await needs.getAttribute('aria-selected')) !== 'true') await needs.click();
    await shot(`home-${scheme}`, scheme);
    // Agents: the list on the left, the shell's terminal in the main area, Team chat in the right sidebar.
    await goPlace(page, 'Agents');
    // A row's click opens its agent in the panes or closes it there: open the shell's, and in front.
    const row = page.locator(`aside.shell-side [data-agent-row="laptop/${shell}"]`);
    for (let i = 0; i < 3 && (await row.getAttribute('aria-current')) !== 'true'; i++) { await row.click(); await page.waitForTimeout(800); }
    console.log(`${scheme} shell row: current=${await row.getAttribute('aria-current')} open=${await row.getAttribute('aria-pressed')}`);
    // The shell's terminal written afresh once its pane is shown at this width (the phone pass before left it narrow, and a line
    // written narrow stays wrapped).
    await page.waitForTimeout(800);
    for (const line of ['export npm_config_update_notifier=false', 'clear', 'git log --oneline', 'npm test']) { run(['agent', 'prompt', shell, line]); await sleep(400); }
    await sleep(2500);
    await page.waitForTimeout(800);
    const chat = page.locator('.shell-end [role=tab][aria-label^="Team chat"]');
    if (await chat.count()) await chat.click();
    await shot(`agents-${scheme}`, scheme);
    // The Board: the project's columns, a task in Doing on each machine, a report waiting in Review and one accepted.
    await openBoard();
    const report = page.locator('[data-column="review"] li[data-task-id]').first();
    await report.waitFor({ timeout: 30000 });
    // The report read, with Accept and Return beside it.
    const readIt = report.getByRole('button', { name: 'Read report', exact: true });
    if (await readIt.count()) await readIt.first().click();
    await shot(`board-${scheme}`, scheme);
    for (let i = 0; i < 3 && (await page.getByRole('dialog').count()); i++) { await page.keyboard.press('Escape'); await page.waitForTimeout(300); }
    // Team chat: the project's room with the agents' posts.
    await goPlace(page, 'Team chat');
    await page.waitForTimeout(800);
    const room = page.locator('aside.shell-side').getByRole('button', { name: /webshop/ }).first();
    if (await room.count()) await room.click();
    // The thread's first post open, with its replies under it.
    await page.waitForTimeout(600);
    const first = page.locator('main').getByText('I took the checkout card', { exact: false }).first();
    if (await first.count()) await first.click();
    await shot(`team-chat-${scheme}`, scheme);
    // The 3D Office: each machine a building, each agent at a desk.
    await page.goto(`${origin}/#/office`);
    await page.locator('.office-viewport canvas').first().waitFor({ timeout: 30000 });
    await page.waitForTimeout(4000);
    await shot(`office-${scheme}`, scheme);
    // The phone: Home with the request waiting.
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(`${origin}/#/`);
    await page.waitForTimeout(1500);
    await shot(`phone-${scheme}`, scheme);
  }
  if (errors.length) throw new Error(`page errors: ${errors.join(' | ')}`);
} finally {
  for (const c of clients) c.close();
  await stack.close();
  rmSync(demo, { recursive: true, force: true });
}

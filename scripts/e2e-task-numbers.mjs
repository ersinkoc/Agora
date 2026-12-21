// t-10920 (0.3.87's task numbers, t-10886) in a real browser, against a real hub and node; an agent makes two tasks on its machine's
// own board, whose numbers run to 16 digits (421d837cb: the palette and links read at most 9 before), and writes a Team chat message
// naming one of them:
//   1. Board: each card shows its task's number; a click on it copies the number ("Copied t-N") and opens nothing; the Board filter
//      finds a task by its number's digits alone.
//   2. The command palette, from another place: the task's number lists "Open t-N: <title>", and choosing it opens Board with that
//      task's details.
//   3. Team chat's reading pane: the number standing as a word is a link that opens Board with the task's details, while the same
//      number in `t-N.md` and `src/t-N` stays text.
// Chromium also reads back the clipboard. Only shells and the fake agent's mesh relay are used; see
// browser-harness.mjs for prerequisites. E2E_SHOTS=<dir> writes task-numbers-e2e-{board,details}.png, and -failed.png on a failure.
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { checkA11y, relaySocket, startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.E2E_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });

// An MCP client on an agent's mesh socket, as the agent itself would use it: through the fake agent's relay (ADR-0158, `meshRelay`).
function mesh(bin, env, socket) {
  const child = spawn(bin, ['mesh', 'stdio', '--socket', socket], { env, stdio: ['pipe', 'pipe', 'ignore'] });
  const pending = new Map();
  let next = 0;
  createInterface({ input: child.stdout }).on('line', (line) => {
    const reply = JSON.parse(line);
    const p = pending.get(reply.id);
    if (p) { pending.delete(reply.id); clearTimeout(p.timer); reply.error ? p.reject(new Error(JSON.stringify(reply.error))) : p.resolve(reply.result); }
  });
  const call = (method, params, ms = 30000) => new Promise((resolve, reject) => {
    const id = ++next;
    const timer = setTimeout(() => { pending.delete(id); reject(new Error(`${method} timed out`)); }, ms);
    pending.set(id, { resolve, reject, timer });
    child.stdin.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
  });
  return {
    init: () => call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'e2e-task-numbers', version: '1' } }),
    tool: async (name, args) => {
      const r = await call('tools/call', { name, arguments: args });
      if (r.isError) throw new Error(`${name}: ${r.content.find((c) => c.type === 'text')?.text}`);
      return JSON.parse(r.content.find((c) => c.type === 'text')?.text ?? '{}');
    },
    close: () => child.kill(),
  };
}

let stack;
let client;
try {
  stack = await startStack({ meshRelay: true });
  const { page, run, bin, env, home, proj, origin, errors } = stack;
  page.setDefaultTimeout(15000);
  // Playwright WebKit does not offer these clipboard permissions. Keep the click and its feedback in both engines.
  const chromium = page.context().browser().browserType().name() === 'chromium';
  if (chromium) await page.context().grantPermissions(['clipboard-read', 'clipboard-write'], { origin });
  const id = out => out.match(/agent-\d+/)?.[0];
  const a = id(run(['agent', 'start', 'shell', '--cwd', proj]));
  const b = id(run(['agent', 'start', 'shell', '--cwd', proj]));
  check(!!(a && b), `two agents started: ${a}, ${b}`);
  client = mesh(bin, env, await relaySocket(home, a));
  await client.init();
  const notes = { title: 'Write the release notes', id: (await client.tool('task_create', { title: 'Write the release notes' })).task_id };
  const parser = { title: 'Port the parser', id: (await client.tool('task_create', { title: 'Port the parser' })).task_id };
  check(/^t-\d+$/.test(notes.id) && /^t-\d+$/.test(parser.id), `${a} made two tasks: ${notes.id}, ${parser.id}`);
  const message = `Please start with ${notes.id}; the draft is in ${notes.id}.md and src/${notes.id} has the old one.`;
  await client.tool('send_message', { to: b, body: message });

  const details = page.locator('[data-board-task-dialog]');
  const number = t => page.locator(`[data-task-number="${t.id}"]`).first();

  // 1. Board.
  await page.goto(`${origin}/#/`);
  await goPlace(page, 'Projects');
  await number(notes).waitFor({ timeout: 30_000 });
  check((await number(notes).innerText()).trim() === notes.id && (await number(parser).innerText()).trim() === parser.id,
    `each card shows its task's number (${notes.id}, ${parser.id})`);
  await number(notes).click();
  const copied = await page.locator(`[data-task-number="${notes.id}"][aria-label="Copied ${notes.id}"]`).waitFor({ timeout: 5000 }).then(() => true, () => false);
  check(copied, `a click on the number says "Copied ${notes.id}"`);
  if (chromium) check((await page.evaluate(() => navigator.clipboard.readText())) === notes.id, 'and copies it');
  check(await details.count() === 0, 'and opens nothing');
  if (shots) await page.screenshot({ path: join(shots, 'task-numbers-e2e-board.png') });
  await checkA11y(page, { include: '[data-board-frame]', label: "a project's tasks with task numbers", themes: ['dark', 'light'] });
  const filter = page.getByPlaceholder('Filter by number, title, agent or machine');
  await filter.fill(notes.id.slice(2));
  const narrowed = await number(parser).waitFor({ state: 'hidden', timeout: 5000 }).then(() => true, () => false);
  check(narrowed && await number(notes).isVisible(), `the Board filter finds ${notes.id} by "${notes.id.slice(2)}" alone`);
  await filter.fill('');
  await number(parser).waitFor();

  // 2. The command palette, from another place.
  await goPlace(page, 'Home');
  await page.keyboard.press(process.platform === 'darwin' ? 'Meta+k' : 'Control+k');
  await page.keyboard.type(notes.id);
  const option = page.getByRole('option', { name: `Open ${notes.id}: ${notes.title}` });
  check(await option.waitFor().then(() => true, () => false), `the palette lists "Open ${notes.id}: ${notes.title}"`);
  await page.keyboard.press('Enter');
  check(await details.waitFor().then(() => true, () => false) && (await details.innerText()).includes(notes.title),
    'choosing it opens Board with that task\'s details');
  // The default icon bar hides the name. Wait for the current button's label, which can include a count.
  const onProjects = () => page.locator('nav.shell-bar button[aria-current="page"][aria-label^="Projects"]')
    .waitFor({ timeout: 5000 }).then(() => true, () => false);
  check(await onProjects(), 'on the Board place');
  if (shots) await page.screenshot({ path: join(shots, 'task-numbers-e2e-details.png') });
  await checkA11y(page, { include: '[data-board-task-dialog]', label: "a task's details", themes: ['dark', 'light'] });
  await page.keyboard.press('Escape');
  await details.waitFor({ state: 'detached' });

  // 3. Team chat: the message opens in the mailbox's reading pane (a row is itself a button, so its preview stays text).
  await goPlace(page, 'Team chat');
  await page.locator('.chat-mailbox__row, .team-msg', { hasText: 'Please start with' }).first().click();
  const ref = page.locator(`[data-task-ref="${notes.id}"]`);
  await ref.first().waitFor().catch(() => {});
  // Each link with the text around it: the subject line and the body may both link the number, but never inside `t-N.md` or `src/t-N`.
  const refs = await page.evaluate(() => [...document.querySelectorAll('[data-task-ref]')].map(e => ({
    text: e.textContent ?? '', before: (e.previousSibling?.textContent ?? '').slice(-8), after: (e.nextSibling?.textContent ?? '').slice(0, 8),
  })));
  check(refs.length > 0 && refs.every(r => r.text === notes.id), `the message links ${notes.id} where it stands as a word (${refs.length})`);
  const inside = refs.filter(r => r.after.startsWith('.md') || r.before.endsWith('src/'));
  await checkA11y(page, { include: 'main', label: 'Team chat reading a message with a task number', themes: ['dark', 'light'] });
  check(inside.length === 0, `while ${notes.id}.md and src/${notes.id} stay text (${inside.map(r => `${r.before}|${r.text}|${r.after}`).join('; ')})`);
  await ref.first().click().catch(() => {});
  check(await details.waitFor().then(() => true, () => false) && (await details.innerText()).includes(notes.title),
    'the link opens the task\'s details');
  check(await onProjects(), 'on the Board place');
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message.split('\n')[0]);
  if (shots) await stack?.page.screenshot({ path: join(shots, 'task-numbers-e2e-failed.png') }).catch(() => {});
} finally {
  client?.close();
  await stack?.close();
}
process.exit(failed ? 1 : 0);

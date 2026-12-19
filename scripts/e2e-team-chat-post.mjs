// t-3741: a person writes in Team chat from the window, against a real hub and node. The owner's window shows the composer (the hub
// offers `team_chat.post.v1`), posts to everyone in the project, and sees the row as theirs; each agent finds it in its inbox as a
// person's message (provenance kind `person`, Team chat's `[#team]` prefix), never as another agent's; a reload shows it once, from the
// hub's snapshot. (A viewer's window is not offered the composer: the hub's `Welcome` test in crates/agora-hub/tests/server.rs.)
//
//   cargo build -p agora -p agora-fake-agent && (cd apps/web && npm ci && npm run gen && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-team-chat-post.mjs
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { relaySocket, startStack } from './browser-harness.mjs';
import { goPlace, shellShown } from './e2e-frame.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };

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
    init: () => call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'e2e-team-chat-post', version: '1' } }),
    tool: async (name, args) => {
      const r = await call('tools/call', { name, arguments: args });
      return { error: !!r.isError, value: r.content.find((c) => c.type === 'text')?.text };
    },
    close: () => child.kill(),
  };
}

const body = 'written by a person from the window';
let stack;
const clients = [];
try {
  stack = await startStack({ meshRelay: true });
  const { page, run, bin, env, home, proj, origin } = stack;
  page.setDefaultTimeout(15000);
  const id = (out) => out.match(/agent-\d+/)?.[0];
  const live = () => page.waitForFunction(() => document.querySelectorAll('aside button[aria-pressed]').length >= 2
    || !!document.querySelector('nav.shell-bar button[aria-label^="Agents, 2"]'), null, { timeout: 30000 });
  const a = id(run(['agent', 'start', 'shell', '--cwd', proj]));
  const b = id(run(['agent', 'start', 'shell', '--cwd', proj]));
  check(!!(a && b), `two agents started: ${a}, ${b}`);
  await page.goto(`${origin}/#/`);
  await live();
  const teamChat = async () => {
    if (await shellShown(page)) { if (!(await page.locator('main[data-place="chat"]').count())) await goPlace(page, 'Team chat'); }
    else await page.locator('[data-tip^="Team chat"]').locator('visible=true').first().click();
  };
  await teamChat();
  // t-11057: All messages writes to the room of the message being read, so with none read yet it has no target ("Choose"); the project's
  // room, listed under Rooms while its agents run, writes to everyone in the project. The old frame's side panel writes there first.
  if (await shellShown(page)) await page.locator('[data-chat-list] [data-chat-room]').locator('visible=true').first().click();
  const composer = page.locator('form.team-composer');
  check(await composer.waitFor({ timeout: 15000 }).then(() => true, () => false), 'the owner\'s window shows the composer');
  const to = await composer.locator('[data-team-to]').textContent();
  check(/^Everyone in /.test(to ?? ''), `it writes to everyone in the project first (${to})`);
  // t-4240: the recipient is the window's own menu, not the browser's select, and the keyboard opens and closes it.
  check(await composer.locator('select').count() === 0, 'the composer has no browser select');
  const pick = composer.getByRole('button', { name: /^To: / });
  await pick.focus();
  await page.keyboard.press('ArrowDown');
  const menu = page.getByRole('menu');
  const options = await menu.getByRole('menuitemradio').allTextContents().catch(() => []);
  check(options.length >= 3 && /^Everyone in /.test(options[0] ?? '') && (await menu.getByRole('menuitemradio', { checked: true }).textContent()) === to,
    `ArrowDown opens the menu: everyone, then the project's agents, the chosen one checked (${options.join(', ')})`);
  await page.keyboard.press('Escape');
  check(await menu.count() === 0 && await pick.evaluate((el) => el === document.activeElement), 'Escape closes it and gives the focus back');
  await composer.locator('textarea').fill(body);
  await composer.locator('button[type="submit"]').click();
  const said = composer.locator('[role="status"]', { hasText: 'Sent to 2 agents.' });
  check(await said.waitFor({ timeout: 15000 }).then(() => true, () => false), `the composer says both agents got it (${await composer.locator('[role="status"]').textContent()})`);
  // The shell shows Team chat as the mailbox; the old frame keeps its side-panel list (t-5993).
  const rows = '.chat-mailbox__row, .team-msg';
  const row = page.locator(rows, { hasText: body });
  check(await row.first().waitFor({ timeout: 15000 }).then(() => true, () => false), 'Team chat shows the post');
  check((await row.first().locator('.chat-mailbox__from, .team-msg__from').textContent()) === 'You', 'the row says it is this window\'s own');
  check((await row.first().getByText('Person', { exact: true }).count()) === 1, 'the row carries the Person tag');
  for (const agent of [a, b]) {
    const c = mesh(bin, env, await relaySocket(home, agent));
    clients.push(c);
    await c.init();
    const got = await c.tool('inbox', {});
    const items = got.error ? [] : JSON.parse(got.value ?? '[]');
    const m = items.find((x) => typeof x.body === 'string' && x.body.endsWith(body));
    check(!!m, `${agent}'s inbox has the post (${(got.value ?? '').slice(0, 160)})`);
    check(m?.body === `[#team] ${body}`, `it carries Team chat's prefix (${m?.body})`);
    check(m?.provenance?.kind === 'person' && String(m?.from ?? '').startsWith('person:'), `it is a person's, not an agent's (${JSON.stringify(m?.provenance)})`);
  }
  for (const round of [1, 2]) {
    await page.reload();
    await live();
    if ((await page.getByText(body).count()) === 0) await teamChat();
    check(await page.locator(rows, { hasText: body }).first().waitFor({ timeout: 15000 }).then(() => true, () => false), `Team chat shows the post after reload ${round}`);
    check((await page.locator(rows, { hasText: body }).count()) === 1, `the post is shown once after reload ${round}`);
    // t-6367 (ADR-0106 Amendment A): the hub's Welcome names this window's person, so the post stays its own after a reload.
    check((await page.locator(rows, { hasText: body }).first().locator('.chat-mailbox__from, .team-msg__from').textContent()) === 'You',
      `the row still says it is this window's own after reload ${round}`);
  }
  // And it is under "From me", the mailbox's chip above the messages (t-11057; it was a folder, t-5993). The old frame keeps its side-panel
  // list and has no chips, so there the rows checked above are all there is to look at.
  if (await shellShown(page)) {
    const fromMe = page.locator('.chat-mailbox__filters [role="radio"]', { hasText: /^From me$/ }).locator('visible=true').first();
    check(await fromMe.waitFor({ timeout: 15000 }).then(() => true, () => false), 'the mailbox shows its From me chip');
    await fromMe.click();
    check(await page.locator(rows, { hasText: body }).first().waitFor({ timeout: 15000 }).then(() => true, () => false), 'the post is in From me after the reloads');
  }
  check(stack.errors.length === 0, `no page errors: ${stack.errors.join(' | ')}`);
} catch (e) {
  check(false, e.message.split('\n')[0]);
} finally {
  for (const c of clients) c.close();
  await stack?.close();
}
process.exit(failed ? 1 : 0);

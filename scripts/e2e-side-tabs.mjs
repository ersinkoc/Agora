// t-10920 (0.3.87's right sidebar, t-10620) in a real browser, against a real hub and node with two projects. The right sidebar's Team
// chat and Projects tabs became the Team chat and Projects places (ADR-0024 Amendment C S4, S5b), so the same promises are checked there:
//   1. Team chat: an agent sends twelve messages over its mesh socket. The Team chat place's message list shows all twelve (not the
//      last five), each once and newest first, beside its composer.
//   2. Projects: both projects are listed, and each row's ⋯ (Pin to the top, Remove from list) has the Agents list's own items for that
//      project. A project no agent runs in leaves at once with an Undo line, whose Undo brings it back; one agents run in asks first,
//      and Keep it keeps it. Removed again, the project stays out of the list after a reload.
// Only shells and the fake agent's mesh relay are used; see browser-harness.mjs for prerequisites. E2E_SHOTS=<dir> writes
// side-tabs-e2e-{chat,projects}.png, and -failed.png on a failure.
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { relaySocket, startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const shots = process.env.E2E_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });
const COUNT = 12;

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
    init: () => call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'e2e-side-tabs', version: '1' } }),
    tool: async (name, args) => {
      const r = await call('tools/call', { name, arguments: args });
      return { error: !!r.isError, value: r.content.find((c) => c.type === 'text')?.text };
    },
    close: () => child.kill(),
  };
}

// Two projects, each a git folder with an id of its own (a project without an id cannot be removed from the list).
const fixture = mkdtempSync(join(tmpdir(), 'side-'));
const projects = [['shop', '33333333-3333-4333-8333-333333333333'], ['docs', '44444444-4444-4444-8444-444444444444']]
  .map(([name, id]) => ({ name, id, path: join(fixture, name) }));
const gitEnv = { ...process.env, GIT_AUTHOR_NAME: 'fixture', GIT_AUTHOR_EMAIL: 'fixture@example.com', GIT_COMMITTER_NAME: 'fixture', GIT_COMMITTER_EMAIL: 'fixture@example.com' };
let stack;
let client;
try {
  for (const p of projects) {
    mkdirSync(p.path, { recursive: true });
    execFileSync('git', ['init', '-q', '-b', 'main', p.path], { env: gitEnv });
    execFileSync('git', ['-C', p.path, 'commit', '-q', '--allow-empty', '-m', 'fixture'], { env: gitEnv });
    writeFileSync(join(p.path, '.agent-project.json'), JSON.stringify({ project_id: p.id }));
  }
  // Grouped by project, the left list's project rows have their ⋯ (grouped by machine a project is a plain heading).
  stack = await startStack({ meshRelay: true, projects: projects.map(p => p.path), groupBy: 'project' });
  const { page, run, bin, env, home, origin, errors } = stack;
  page.setDefaultTimeout(15000);
  const id = out => out.match(/agent-\d+/)?.[0];
  const a = id(run(['agent', 'start', 'shell', '--cwd', projects[0].path]));
  const b = id(run(['agent', 'start', 'shell', '--cwd', projects[0].path]));
  check(!!(a && b), `two agents started in ${projects[0].name}: ${a}, ${b}`);
  client = mesh(bin, env, await relaySocket(home, a));
  await client.init();
  const bodies = Array.from({ length: COUNT }, (_, i) => `side message ${String(i + 1).padStart(2, '0')}`);
  let sent = 0;
  for (const body of bodies) sent += (await client.tool('send_message', { to: b, body })).error ? 0 : 1;
  check(sent === COUNT, `${a} sent ${b} ${COUNT} messages (${sent})`);

  // 1. Team chat: the place's message list (the reading pane beside it repeats the chosen message, so it is left out).
  await page.goto(`${origin}/#/chat`);
  // With nothing chosen, the place opens on the first room or conversation with unread messages, here the two agents' conversation,
  // which has no composer (a person writes to a room). All messages is chosen, as a person would, so the list and its composer are
  // read where they stay (CI 50530537344).
  await page.locator('[data-chat-list] [data-overview]').click();
  await page.locator('[data-chat-list] [data-overview][aria-current="true"]').waitFor({ timeout: 5_000 }).catch(() => {});
  const main = page.locator('main');
  const shown = main.locator('.chat-mailbox__list').getByText(/^side message \d\d$/);
  await shown.nth(COUNT - 1).waitFor({ timeout: 30_000 }).catch(() => {});
  const texts = await shown.allInnerTexts();
  check(texts.length === COUNT, `the Team chat place lists all ${COUNT} messages, not the last 5 (${texts.length})`);
  check(texts.join() === [...bodies].reverse().join(), `each once, newest first (${texts[0]} … ${texts.at(-1)})`);
  // The composer comes once the window may post (the link live and the hub offering team_chat.post.v1), which can be a moment after the
  // messages it was sent: waited for, not counted at once (CI 50512543813).
  const composer = await main.locator('.chat-mailbox__compose textarea').first().waitFor({ timeout: 15_000 }).then(() => true, () => false);
  check(composer, 'with its composer');
  if (shots) await page.screenshot({ path: join(shots, 'side-tabs-e2e-chat.png') });

  // 2. Projects: the place's list. A project no agent runs in is quiet: its group starts folded, so it is opened first.
  const projectsPlace = async () => {
    await page.goto(`${origin}/#/projects`);
    await page.locator('[data-board-projects]').waitFor();
    const quiet = page.locator('[data-board-quiet-toggle]');
    if (await quiet.count() && await quiet.getAttribute('aria-expanded') !== 'true') await quiet.click();
  };
  await projectsPlace();
  // A row is matched by its project's name (its `data-shell-project` is the hub's id for the project, not the folder's file).
  const row = p => page.locator('[data-shell-project]').filter({ has: page.getByText(p.name, { exact: true }) });
  await row(projects[1]).waitFor({ timeout: 30_000 }).catch(async () => { await projectsPlace(); });
  check(await row(projects[0]).count() === 1 && await row(projects[1]).count() === 1, 'the Projects place lists both projects');
  const [shop, docs] = projects.map(row);
  const menu = async (r, name) => { await r.hover(); await r.getByRole('button', { name: `Actions for ${name}` }).click(); };
  await menu(docs, projects[1].name);
  const items = (await page.getByRole('menuitem').allInnerTexts()).map(i => i.trim());
  check(['Pin to the top', 'Remove from list'].every(x => items.includes(x)), `each row has its ⋯ (${items.join(', ')})`);
  // A project no agent runs in leaves at once, with an Undo line (shown for 8 s).
  await page.getByRole('menuitem', { name: 'Remove from list' }).click();
  check(await docs.waitFor({ state: 'detached' }).then(() => true, () => false), `${projects[1].name}, where no agent runs, leaves the Projects list at once`);
  const removed = page.locator('[data-project-removed]');
  check((await removed.innerText().catch(() => '')).includes(`Removed ${projects[1].name}`), 'with a "Removed …" line');
  await removed.getByRole('button', { name: 'Undo' }).click();
  check(await docs.waitFor().then(() => true, () => false), 'whose Undo brings it back');
  // The Agents list, grouped by project, now has it too, by its name (an entry with no name used to fall back to the project's id).
  await page.goto(`${origin}/#/agents`);
  await page.locator('[data-group-name]').first().waitFor();
  const leftNames = (await page.locator('[data-group-name]').allInnerTexts()).map(n => n.trim());
  check(leftNames.some(n => n === projects[1].name) && !leftNames.some(n => n.startsWith('id:')),
    `the Agents list names it ${projects[1].name}, not its id (${leftNames.join(', ')})`);
  await projectsPlace();
  // A project agents run in asks first; Keep it keeps it.
  await menu(shop, projects[0].name);
  await page.getByRole('menuitem', { name: 'Remove from list' }).click();
  const ask = page.getByRole('dialog').or(page.getByRole('alertdialog'));
  const question = await ask.getByText(`Remove ${projects[0].name} from your list?`).waitFor().then(() => true, () => false);
  check(question, `${projects[0].name}, where two agents run, asks first`);
  await ask.getByRole('button', { name: 'Keep it' }).click();
  check(await ask.count() === 0 && await shop.count() === 1, 'and Keep it keeps it');
  if (shots) await page.screenshot({ path: join(shots, 'side-tabs-e2e-projects.png') });
  // Removed for good: it stays out after a reload.
  await menu(docs, projects[1].name);
  await page.getByRole('menuitem', { name: 'Remove from list' }).click();
  await docs.waitFor({ state: 'detached' });
  await page.reload();
  await projectsPlace();
  await shop.waitFor({ timeout: 30_000 }).catch(() => {});
  check(await shop.count() === 1 && await docs.count() === 0, `after a reload ${projects[1].name} stays out of the list, ${projects[0].name} stays in`);
  // The same ⋯ as the project's row in the Agents list.
  const itemsOf = async open => { await open(); const got = (await page.getByRole('menuitem').allInnerTexts()).map(i => i.trim()); await page.keyboard.press('Escape'); return got; };
  const side = await itemsOf(() => menu(shop, projects[0].name));
  await page.goto(`${origin}/#/agents`);
  const leftButton = page.locator(`button[aria-label="Actions for ${projects[0].name}"]`).first();
  await page.locator('[data-group-name]').first().waitFor();
  const left = await itemsOf(() => leftButton.click({ force: true }));
  // The Agents list's ⋯ puts its start entries first (ProjectMenu's `start`); the project's own items follow, and those are the row's.
  check(side.length > 0 && left.slice(-side.length).join() === side.join(),
    `a row's ⋯ has the Agents list's own items for the same project (${side.join(', ')} | ${left.join(', ')})`);
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
} catch (e) {
  check(false, e.message.split('\n')[0]);
  if (shots) await stack?.page.screenshot({ path: join(shots, 'side-tabs-e2e-failed.png') }).catch(() => {});
} finally {
  client?.close();
  await stack?.close();
  rmSync(fixture, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);

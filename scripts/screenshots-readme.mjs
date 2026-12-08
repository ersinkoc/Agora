// The repository README's pictures (docs/screenshots/0.3.62/; 0.3.61/ keeps the release before): the window shell on a throw-away hub with two machines and agents that
// stand in for real ones, at 1440 × 900 and 2× (a phone at 390 × 844, 2×). The names are made up: the machines are "Laptop" and
// "Build server", the project is "webshop" and the agents' kinds are shown as Claude Code and Codex, which here are the test agent
// (`agora-fake-agent`), so nothing needs an account. Before each shot the page's text is checked for this machine's name, the user's
// name and folder, and the test agent's own words; a hit stops the run.
//   (cd apps/web && npm run gen && npm run build); cargo build -p agora -p agora-fake-agent
//   PW_DIR=... node scripts/screenshots-readme.mjs [outdir]        # default docs/screenshots/0.3.62
import { execFileSync, spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createInterface } from 'node:readline';
import { hostname, tmpdir, userInfo } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { relaySocket, settleHubRecord, startStack } from './browser-harness.mjs';
import { goPlace } from './e2e-frame.mjs';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const out = process.argv[2] ?? join(root, 'docs/screenshots/0.3.62');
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
const demo = mkdtempSync(join(tmpdir(), 'agora-demo-'));
const laptopDir = join(demo, 'code/webshop');
const buildDir = join(demo, 'build/webshop');
mkdirSync(laptopDir, { recursive: true });
const genv = { ...process.env, GIT_AUTHOR_NAME: 'Dana', GIT_AUTHOR_EMAIL: 'dana@example.com', GIT_COMMITTER_NAME: 'Dana', GIT_COMMITTER_EMAIL: 'dana@example.com' };
const git = (...args) => execFileSync('git', ['-C', laptopDir, ...args], { env: genv }).toString().trim();
writeFileSync(join(laptopDir, '.agent-project.json'), JSON.stringify({ project_id: randomUUID() }) + '\n');
git('init', '-q', '-b', 'main');
for (const [file, text, message] of [
  ['README.md', '# webshop\n', 'Start the shop'],
  ['cart.js', 'export const total = (items) => items.reduce((s, i) => s + i.price * i.qty, 0);\n', 'Add the cart total'],
  ['checkout.js', "import { total } from './cart.js';\nexport const summary = (items) => ({ total: total(items) });\n", 'Show a summary at checkout'],
]) { writeFileSync(join(laptopDir, file), text); git('add', file); git('commit', '-q', '-m', message); }
mkdirSync(dirname(buildDir), { recursive: true });
execFileSync('cp', ['-r', laptopDir, buildDir]);

const stack = await startStack({ meshRelay: true, projects: [laptopDir], viewport: { width: 1440, height: 900 }, scale: 2, hostname: 'Laptop' });
const { page, run, bin, env, home, origin, errors, addNode } = stack;
const clients = [];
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
  clients.push(mc, mr);
  const tid = (r) => r?.task_id ?? r?.task?.task_id ?? r?.id;
  const t1 = await mc.tool('task_create', { title: 'Checkout: show the shipping cost before payment', detail: 'The cart service already knows it.' });
  await mc.tool('task_create', { title: 'Search results: keep the filter after Back', detail: 'Reported twice this week.' });
  await mc.tool('task_create', { title: 'Cart: round prices once, at the total', detail: 'Two items at 0.10 show 0.21.' });
  const t4 = await mr.tool('task_create', { title: 'Write the release notes for the cart fix', detail: 'For the Friday release.' });
  await mc.tool('task_claim', { task_id: tid(t1) });
  await mr.tool('task_claim', { task_id: tid(t4) });
  await mc.tool('send_message', { to: '#project', body: 'I took the checkout card; the shipping cost comes from the cart service.' });
  await mr.tool('send_message', { to: '#project', body: 'Release notes are drafted; I will add the cart fix once it lands.' });
  // A shell with a little history in its terminal.
  for (const line of ['git log --oneline', 'ls']) { run(['agent', 'prompt', shell, line]); await sleep(400); }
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
  const shot = async (name) => {
    await page.waitForTimeout(900);
    await check(name);
    await page.screenshot({ path: join(out, `${name}.png`) });
    console.log(`shot ${name}`);
  };
  for (const scheme of ['dark', 'light']) {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.emulateMedia({ colorScheme: scheme });
    await page.goto(`${origin}/#/`);
    await page.evaluate(() => { localStorage.removeItem('agora.shell'); localStorage.setItem('agora.shell.place', 'home'); localStorage.setItem('agora.fleet.group', 'project'); });
    await page.reload();
    await page.locator('nav.shell-bar').waitFor();
    await settleHubRecord(page, 4000);
    // The right sidebar on Needs you: the window keeps the tab chosen in the pass before (Team chat, below) across the reload.
    const needs = page.locator('.shell-end [role=tab][aria-label^="Needs you"]');
    if ((await needs.count()) && (await needs.getAttribute('aria-selected')) !== 'true') await needs.click();
    await shot(`home-${scheme}`);
    // Agents: the list on the left, the shell's terminal in the main area, Team chat in the right sidebar.
    await goPlace(page, 'Agents');
    // A row's click opens its agent in the panes or closes it there: open the shell's, and in front.
    const row = page.locator(`aside.shell-side [data-agent-row="laptop/${shell}"]`);
    for (let i = 0; i < 3 && (await row.getAttribute('aria-current')) !== 'true'; i++) { await row.click(); await page.waitForTimeout(800); }
    console.log(`${scheme} shell row: current=${await row.getAttribute('aria-current')} open=${await row.getAttribute('aria-pressed')}`);
    await page.waitForTimeout(800);
    const chat = page.locator('.shell-end [role=tab][aria-label^="Team chat"]');
    if (await chat.count()) await chat.click();
    await shot(`agents-${scheme}`);
    // The phone: the list of agents with the request waiting.
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(`${origin}/#/`);
    await page.waitForTimeout(1500);
    await shot(`phone-${scheme}`);
  }
  if (errors.length) throw new Error(`page errors: ${errors.join(' | ')}`);
} finally {
  for (const c of clients) c.close();
  await stack.close();
  rmSync(demo, { recursive: true, force: true });
}

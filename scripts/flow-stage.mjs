// The stage of the browser scripts that follow a whole flow through stops (t-18367): machines run as real ones do (`agora supervise node`), so
// their agents live on while a machine is stopped (`away`) and started again (`back`); each agent writes down every prompt it gets; the
// flow's check stands until the test names its outcome. Used by e2e-flow-own and e2e-flow-away. Not on Windows (the check is a shell script).
import './own-git.mjs';
import { execFileSync, spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { startStack } from './browser-harness.mjs';
import { goPlace, moveToDo, pressAnswer, shellShown } from './e2e-frame.mjs';
import { meshRelay } from './mesh-relay.mjs';

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export const flat = (s) => (s ?? '').replace(/\s+/g, ' ').trim();
export async function until(ok, ms = 20000) {
  for (const end = Date.now() + ms; ;) {
    const v = await ok();
    if (v || Date.now() > end) return v || false;
    await sleep(300);
  }
}

const GATE = 'while [ ! -e gate ]; do sleep 0.2; done\nsaid=$(cat gate); rm gate\n[ "$said" = pass ]\n';
/** The template, its check changed to the gate, for `atOnce` tasks. */
export const flowText = (atOnce) => readFileSync(join(import.meta.dirname, '../manifests/flows/lead-dev-review.toml'), 'utf8')
  .replace('slots = ["developer", "reviewer"]', `slots = ["developer", "reviewer"]${atOnce > 1 ? `\nat_once = ${atOnce}` : ''}`)
  .replace('argv = ["cargo", "test"]', 'argv = ["sh", "gate.sh"]');

/** `machines`: ids; `policy(pid)`: each one's node policy; `through(id, port)`: the port that machine finds the hub at instead. */
export async function flowStage({ name, machines, policy, through }) {
  if (process.platform === 'win32') { console.log(`UNSUPPORTED ${name}: its check is a shell script (exit 77).`); process.exit(77); }
  let failed = 0;
  const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; return ok; };
  const own = mkdtempSync(join(tmpdir(), 'agt-fs-'));
  const uuid = randomUUID(), pid = `id:${uuid}`;
  const genv = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
  const git = (dir, ...a) => execFileSync('git', ['-C', dir, ...a], { env: genv, stdio: ['ignore', 'pipe', 'pipe'] });
  const first = join(own, 'origin');
  mkdirSync(first);
  writeFileSync(join(first, '.agent-project.json'), `${JSON.stringify({ project_id: uuid })}\n`);
  writeFileSync(join(first, 'gate.sh'), GATE);
  for (const a of [['init', '-q', '-b', 'main'], ['add', '.'], ['commit', '-q', '-m', 'init']]) git(first, ...a);

  // A flow lasts whole hours, and a node refuses a statement that was not signed just now, so an end within a run's reach is signed by a window
  // whose hour is shorter: the built window's signer multiplies the hours by one constant, which `sign({ left })` replaces for one signature.
  let hourFound = 0;
  const beforeLoad = (page) => page.route(/\/assets\/windowMain[^/]*\.js/, async (route) => {
    const answer = await route.fetch();
    const body = (await answer.text()).replace(/(teamVersion:[\w$]+\+1n,issuedAtMs:([\w$]+),expiresAtMs:\2\+[\w$]+\.hours\*)([\w$]+)/, (_, head, _at, hour) => { hourFound++; return `${head}(globalThis.agoraHourMs||${hour})`; });
    await route.fulfill({ response: answer, body });
  });
  const stack = await startStack({ groupBy: 'project', beforeLoad, logDir: own, ...(process.env.AGORA_TEST_WEB ? { web: process.env.AGORA_TEST_WEB } : {}) });
  const { page, bin, env, hubDir, port, origin, run, work, trust } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), 'agora-fake-agent');

  const nodes = new Map();
  for (const id of machines) {
    const home = join(work, `n-${id}`), dir = join(own, `${id}-clone`), typed = join(own, `${id}-typed`);
    execFileSync('git', ['clone', '-q', first, dir], { env: genv, stdio: 'ignore' });
    mkdirSync(join(home, 'data'), { recursive: true });
    mkdirSync(join(home, 'manifests'));
    mkdirSync(typed);
    writeFileSync(join(home, 'data/policy'), policy(pid));
    writeFileSync(join(home, 'manifests/probe.toml'), `kind = "probe"\ndisplay_name = "probe"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(fake)}, "--adapter", "--relay-session", "--record-input", ${JSON.stringify(typed)}]\n`);
    writeFileSync(join(home, 'machine.toml'), `roles = ["node"]\nui = "none"\nnode_projects = [${JSON.stringify(dir)}]\n`);
    const nodeEnv = { ...env, AGORA_HOME: home, HOSTNAME: id };
    const cli = (args) => execFileSync(bin, args, { env: nodeEnv, stdio: ['ignore', 'pipe', 'pipe'] }).toString();
    const code = run(['hub', 'code', '--hub-dir', hubDir]).match(/[A-Z0-9]{4}-[A-Z0-9]{4}/)[0];
    cli(['node', 'enroll', '--hub', `wss://localhost:${(await through?.(id, port)) ?? port}`, '--ca', join(hubDir, 'ca.pem'), '--code', code, '--id', id]);
    const back = async () => {
      const mark = join(home, 'run', 'node.version');
      rmSync(mark, { force: true });
      spawn(bin, ['supervise', 'node'], { env: nodeEnv, stdio: 'ignore', detached: true }).unref();
      if (!(await until(() => existsSync(mark), 30000))) throw new Error(`${id} did not start`);
      await sleep(2000);
    };
    const away = (agents = false) => execFileSync(bin, ['down', ...(agents ? ['--agents'] : [])], { env: nodeEnv, stdio: 'ignore', timeout: 60000 });
    nodes.set(id, { id, home, dir, typed, cli, back, away });
    await back();
    cli(['node', 'trust', trust[3], trust[4]]);
  }

  // ---- The agents and their mesh, taken up again after their machine was away.
  const links = new Map();
  const start = (machine) => `${machine}/${nodes.get(machine).cli(['agent', 'start', 'probe', '--cwd', nodes.get(machine).dir]).match(/agent-\d+/)?.[0]}`;
  const link = async (who, again) => {
    if (again) { links.get(who)?.close(); links.delete(who); }
    if (!links.has(who)) { const [m, a] = who.split('/'); links.set(who, await meshRelay(bin, nodes.get(m).home, a, name)); }
    return links.get(who);
  };
  const tool = async (who, what, args) => (await link(who)).tool(what, args);
  const rejoin = async (machine) => { for (const who of [...links.keys()]) if (who.startsWith(`${machine}/`)) await link(who, true); };
  const team = (...args) => execFileSync(bin, ['team', ...args, '--hub-dir', hubDir], { env, stdio: ['ignore', 'pipe', 'pipe'] }).toString();
  const version = () => { try { return Number(team('show', pid).match(/^version\t(\d+)/m)?.[1] ?? -1); } catch { return -1; } };
  const roles = async (list) => {
    for (const [i, args] of list.entries()) { team(args[0], pid, ...args.slice(1)); await until(() => version() > i, 15000); }
  };
  /** Every prompt `who` was given, as its own record holds them, that names `words`. */
  const prompts = (who, words) => {
    const [m, a] = who.split('/');
    let all = '';
    for (const f of [`${a}.typed`]) { try { all += readFileSync(join(nodes.get(m).typed, f), 'utf8'); } catch { /* none yet */ } }
    return all.split("Agora is giving you a task from this project's board.").filter((x) => x.includes(words)).length;
  };
  const gate = (machine, word) => { const d = nodes.get(machine).dir; writeFileSync(join(d, 'gate.new'), word); renameSync(join(d, 'gate.new'), join(d, 'gate')); };

  // ---- The window.
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (what) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await sleep(300);
      await page.screenshot({ path: join(shots, `${name}-${what}-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: null });
  };
  const clear = async () => { for (let i = 0; i < 3 && (await page.getByRole('dialog').count()); i++) { await page.keyboard.press('Escape'); await sleep(200); } };
  // A machine's own board is its own card in All projects, beside the hub's copy, which says on how many machines it is.
  const shared = machines.length > 1;
  const boardButton = shared ? page.locator(`button[data-project-id="${pid}"]:visible`) : page.locator(`button[data-project-id="${pid}"]:visible`).filter({ hasNotText: /machine/ });
  // Only where the address differs: WebKit loads the page anew when it is sent to the address it is at.
  const go = async (hash) => { if (page.url() !== `${origin}/${hash}`) await page.goto(`${origin}/${hash}`); };
  const openBoard = async () => {
    await go('#/');
    await clear();
    await sleep(700);
    if (!(await shellShown(page))) throw new Error(`${name} needs the window shell`);
    await goPlace(page, 'Projects');
    await page.locator('aside.shell-side button').filter({ hasText: /^All projects/ }).first().click();
    await boardButton.first().waitFor({ timeout: 30000 });
    await boardButton.first().click();
    await page.locator('[data-project-tab="tasks"]').waitFor();
  };
  const openFlow = async () => {
    await openBoard();
    await page.locator('[data-project-tab="flow"]').click({ timeout: 30000 });
    await page.locator('[data-flow-page]').first().waitFor();
  };
  const home = async () => { await clear(); await go('#/'); await goPlace(page, 'Home'); await sleep(500); };
  const notices = page.locator('[data-flow-end]:visible');
  const told = () => notices.evaluateAll((l) => l.map((x) => `${x.dataset.flowEnd}: ${x.textContent}`.replace(/\s+/g, ' ')));
  const cardOf = (id) => page.locator(shared ? `li[data-task-id$="/${id}"]` : `li[data-task-id*='"${id}"']`).first();
  /** What the board, the Flow page and Home say of the task `id` now. */
  const read = async (id, title) => {
    await openBoard();
    const card = cardOf(id);
    const there = await card.waitFor({ timeout: 2500 }).then(() => true, () => false);
    const run1 = card.locator('[data-flow-run]');
    const board = there ? `${await card.evaluate((x) => x.closest('[data-column]')?.dataset.column ?? '')}${(await run1.count()) ? ` · ${flat(await run1.first().innerText())}` : ''}` : 'not shown';
    const cardText = there ? flat(await card.innerText()) : '';
    const tab = page.locator('[data-project-tab="flow"]');
    if (!(await tab.count())) { await home(); return { board, cardText, state: 'no Flow tab', hand: 'no Flow tab', top: '', home: await told() }; }
    await tab.click();
    const flow = page.locator('[data-flow-page]').first();
    await flow.waitFor();
    const state = await flow.getAttribute('data-flow-page');
    const rows = await page.locator('.flow-task').evaluateAll((l) => l.map((x) => x.textContent?.replace(/\s+/g, ' ') ?? ''));
    const top = flat(await page.locator('[data-flow-chosen]').first().innerText().catch(() => ''));
    await home();
    return { board, cardText, state, hand: rows.find((r) => r.includes(title)) ?? 'not in hand', top, home: await told() };
  };
  const show = (r) => console.log(`       board: ${r.board}\n       flow page (${r.state}): ${r.hand.slice(0, 200)}\n       Home: ${r.home.join(' || ') || 'nothing'}`);
  /** Reads until board, Flow page and Home say what is meant (each a pattern), and says what they said. */
  const say = async (moment, id, title, want, ms = 40000) => {
    let r;
    const fits = () => want.board.test(r.board) && want.hand.test(r.hand) && (!want.state || want.state.test(r.state)) && (want.home ? r.home.length === 1 && want.home.test(r.home[0]) : r.home.length === 0);
    const ok = await until(async () => { r = await read(id, title); return fits(); }, ms);
    check(!!ok, `${moment}: the board, the Flow page and Home say so`);
    show(r);
    return r;
  };
  const setup = page.locator('[data-flow-setup]');
  /** Signs the flow that Set up shows. `hours`; `left`: minutes until its end instead. */
  const sign = async ({ text, hours, left } = {}) => {
    await setup.waitFor();
    const on = setup.locator('[data-flow-review-on]');
    if (await on.count()) { await on.click(); await page.locator('[data-review-confirm="on"] [data-review-confirm-go]').click(); await until(async () => !(await on.count()), 15000); }
    if (text) {
      await setup.locator('[data-flow-edit-text]').first().click();
      await setup.locator('[data-flow-text]').fill(text);
      await setup.locator('[data-flow-edit-text]').first().click();
    }
    if (hours) await setup.locator('[data-flow-limit="hours"]').selectOption(String(hours));
    if (left) {
      if (!hourFound) { check(false, 'the built signer’s hour was found'); return false; }
      await setup.locator('[data-flow-limit="hours"]').selectOption('1');
      await page.evaluate((ms) => { globalThis.agoraHourMs = ms; }, left * 60_000);
    }
    const go = setup.locator('[data-flow-start]');
    const ready = await until(async () => !(await go.isDisabled()), 20000);
    if (!ready) { check(false, `Start flow is offered (${flat(await setup.innerText()).slice(-300)})`); return false; }
    await go.click();
    await page.locator('[data-flow-sign-confirm] [data-flow-sign-go]').click();
    await setup.waitFor({ state: 'detached', timeout: 30000 }).catch(() => {});
    const alert = flat(await setup.locator('[role=alert]').innerText({ timeout: 500 }).catch(() => ''));
    if (left) await page.evaluate(() => { delete globalThis.agoraHourMs; });
    return check(!alert, `the signed flow is taken (${alert || 'no refusal'})`);
  };
  const reviewOf = (who, reviewer, id, title, ms = 60000) => until(async () => {
    const all = await tool(who, 'task_list');
    return Array.isArray(all) && all.find((x) => x.task_id !== id && x.title === title && x.status === 'claimed' && [reviewer, reviewer.split('/')[1]].includes(x.owner));
  }, ms);
  const holds = (who, id, by, ms = 60000) => until(async () => { const x = (await tool(who, 'task_list', { task_id: id }))?.[0]; return x?.status === 'claimed' && [by, by.split('/')[1]].includes(x.owner) && x; }, ms);
  const status = async (who, id) => (await tool(who, 'task_list', { task_id: id }))?.[0];
  const report = async (who, id, summary) => { const r = await tool(who, 'task_complete', { task_id: id, summary }); return check(!r?.error && !r?.rpcError, `${summary}: reported${r?.error || r?.rpcError ? ` (${JSON.stringify(r).slice(0, 200)})` : ''}`); };
  /** The person's word on a reported task, on the card where it is shown; `true` when `note` went with it: a machine's own board has no box for
   *  the reason until the hub publishes `board.review_note.v1` of its machine (follow-ups). */
  const decide = async (card, word, note) => {
    let wrote = false;
    const readIt = card.getByRole('button', { name: 'Read report', exact: true });
    const button = card.getByRole('button', { name: word, exact: true });
    await until(async () => (await readIt.count()) + (await button.count()) > 0, 30000);
    if (await readIt.count()) await readIt.first().click();
    await button.first().waitFor();
    if (note) {
      const box = card.locator('[data-review-note] textarea');
      if (await box.count()) { await box.fill(note); wrote = true; }
    }
    await until(async () => (await button.first().getAttribute('aria-disabled')) !== 'true' && !(await button.first().isDisabled()), 15000);
    await pressAnswer(button.first());
    return wrote;
  };
  const finish = async (error) => {
    if (error) { console.log(`FAIL ${error.stack ?? error}`); failed++; }
    else check(stack.errors.length === 0, `no page errors (${stack.errors.slice(0, 3).join(' | ')})`);
    if (failed) {
      for (const f of ['hub.log', ...machines.map((m) => join(work, `n-${m}`, 'logs', 'node.log'))]) {
        const path = f === 'hub.log' ? join(own, f) : f;
        try { for (const line of readFileSync(path, 'utf8').split('\n').filter((x) => /flow/.test(x))) console.log(`     ${f.split('/').at(-1)}: ${line}`); } catch { console.log(`     no ${path}`); }
      }
    }
    for (const l of links.values()) l.close();
    for (const n of nodes.values()) { try { n.away(true); } catch (e) { console.log(`     ${n.id}: down: ${e.message.split('\n')[0]}`); } }
    await stack.close();
    rmSync(own, { recursive: true, force: true });
    console.log(failed ? `${failed} check(s) failed` : `${name}: all checks passed`);
    process.exit(failed ? 1 : 0);
  };
  return { page, origin, go, pid, nodes, check, start, tool, rejoin, roles, prompts, gate, shoot, openBoard, openFlow, home, notices, told, cardOf, read, say, setup, sign, reviewOf, holds, status, report, decide, finish, moveToDo: (title) => moveToDo(page, title), clear };
}

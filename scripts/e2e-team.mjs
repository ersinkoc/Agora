// ADR-0155 slice 1 end to end (t-2127): a project's team across the window, the CLI and the agents' own tools, against a real hub and
// two real nodes with fake agents (agora-fake-agent). No real coding agent or account is used.
// - The project lives on machine `desk`, on its own board (node policy `board.local_review`), so the window shows that board with its
//   writer. Machine `laptop` (the harness's own node) has another project.
// - Steps: start an agent for a role from the Team tab; choose a leader in the window; give a role from the CLI; change the leader; the
//   role notice; two changes sent at once; a role for an agent of another project; review independence (a review task is refused to
//   each agent that held the task it reviews, the one it was handed through too); the leader's grant (`agora team grant` with a scratch
//   terminal key only desk trusts, `task_give` offered to the leader alone and a give made, `end`); the leader's run ends and comes back; its machine goes
//   offline and starts again; the Agora guide is shared and reaches a kind that takes shared skills; on a project of two machines,
//   the window allows the hub's team leader, its machine keeps that permission, and the leader gives a task through the hub (t-2128).
//   Then that machine keeps a newer team than the hub states (ADR-0174): the window says so on the Team tab and the machine's row,
//   and after `agora team reset-kept` there the line goes.
// - Each check prints `ok` or `FAIL`; a FAIL names the card that tracks it when one does. Exits 1 if any check failed.
// Needs the normal browser-harness prerequisites. AGORA_TEST_WEB names a built web folder (else apps/web/dist). Runs under either frame
// (AGORA_E2E_FRAME=shell or old, scripts/e2e-frame.mjs; unset is the app's default, the shell).
// AGORA_SCREENSHOTS=<dir> also saves screenshots of the Team tab in both themes.
import { execFile, execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { connect } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { startStack } from './browser-harness.mjs';
import { goPlace, shellShown } from './e2e-frame.mjs';

let failed = 0;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const flat = (s) => (s ?? '').replace(/\s+/g, ' ').trim();

// ADR-0158: only an agent's own processes speak on its mesh socket. The fake adapter's `--relay-session` carries the test's connections
// from inside its tree, on `<home>/r/<agent>.sock` (the agent's own is `<home>/m/<agent>.sock`). Raw MCP lines.
async function mesh(home, agent) {
  const relay = join(home, 'r', `${agent}.sock`);
  for (let i = 0; i < 150 && !existsSync(relay); i++) await sleep(100);
  const sock = connect(relay);
  await new Promise((resolve, reject) => { sock.once('connect', resolve); sock.once('error', reject); });
  const pending = new Map();
  let next = 0;
  createInterface({ input: sock }).on('line', (line) => {
    const reply = JSON.parse(line);
    const done = pending.get(reply.id);
    if (done) { pending.delete(reply.id); done(reply); }
  });
  sock.on('error', () => {});
  const call = (method, params) => new Promise((resolve) => {
    const id = ++next;
    pending.set(id, resolve);
    sock.write(JSON.stringify({ jsonrpc: '2.0', id, method, params }) + '\n');
    setTimeout(() => { if (pending.delete(id)) resolve({ error: { message: 'timeout' } }); }, 15000);
  });
  await call('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'e2e-team', version: '1' } });
  sock.write(JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }) + '\n');
  return {
    tools: async () => (await call('tools/list', {})).result?.tools ?? [],
    tool: async (name, args = {}) => {
      const r = await call('tools/call', { name, arguments: args });
      if (r.error) return { rpcError: r.error };
      const text = r.result.content.find((i) => i.type === 'text')?.text;
      let v; try { v = JSON.parse(text); } catch { v = text; }
      return r.result.isError ? { error: v } : v;
    },
    close: () => sock.destroy(),
  };
}

// The project, made before the stack so its id (and the policy that puts it on its machine's board) is known when the node starts.
const own = mkdtempSync(join(tmpdir(), 'agt-team-'));
const rev = join(own, 'rev');
const uuid = randomUUID();
const pid = `id:${uuid}`;
mkdirSync(rev);
const genv = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
writeFileSync(join(rev, '.agent-project.json'), JSON.stringify({ project_id: uuid }) + '\n');
for (const a of [['init', '-q', '-b', 'main'], ['add', '.'], ['commit', '-q', '-m', 'init']]) execFileSync('git', ['-C', rev, ...a], { env: genv });

// A third project, on laptop now and cloned to a third machine later: a project of two machines.
const dual = join(own, 'dual');
mkdirSync(dual);
writeFileSync(join(dual, 'README'), 'dual\n');
for (const a of [['init', '-q', '-b', 'main'], ['add', '.'], ['commit', '-q', '-m', 'dual']]) execFileSync('git', ['-C', dual, ...a], { env: genv });

let stack;
const clients = [];
try {
  stack = await startStack({ groupBy: 'project', projects: [dual], ...(process.env.AGORA_TEST_WEB ? { web: process.env.AGORA_TEST_WEB } : {}) });
  const { page, run, bin, env, home, proj, hubDir, addNode, origin } = stack;
  page.setDefaultTimeout(15000);
  const fake = join(dirname(bin), 'agora-fake-agent');
  const manifest = (kind, extra = '', engine = 1) => `kind = "${kind}"\ndisplay_name = "${kind}"\nversion = "1"\nmin_engine = ${engine}\n[adapter]\ncommand = [${JSON.stringify(fake)}, "--adapter", "--relay-session"]\n${extra}`;
  writeFileSync(join(home, 'manifests/probe.toml'), manifest('probe'));
  // A kind that takes shared skills (ADR-0122 decision 5), as opencode-acp does: the node writes them to a folder it names in a variable.
  writeFileSync(join(home, 'manifests/skilled.toml'), manifest('skilled', '[skills]\nlayout = "skills_folder"\nenv = "OPENCODE_CONFIG_DIR"\n', 17));
  const desk = await addNode({ id: 'desk', project: rev, policy: `board.local_review = ${pid}\n` });
  const id = (out) => out.match(/agent-\d+/)?.[0];
  const startOn = (node, cwd, kind = 'probe') => id(node.run(['agent', 'start', kind, '--cwd', cwd]));
  const team = (...args) => {
    try { return { ok: true, out: execFileSync(bin, ['team', ...args, '--hub-dir', hubDir], { env, stdio: ['ignore', 'pipe', 'pipe'] }).toString() }; } catch (e) {
      return { ok: false, out: `${e.stdout}${e.stderr}` };
    }
  };
  const teamAsync = (...args) => new Promise((resolve) => execFile(bin, ['team', ...args, '--hub-dir', hubDir], { env }, (e, out, err) => resolve({ ok: !e, out: `${out}${err}` })));
  // `agora team show`: version and rows, as {role, agent, binding}.
  const show = () => {
    const lines = team('show', pid).out.trim().split('\n').filter((l) => l.includes('\t'));
    const version = Number(lines.find((l) => l.startsWith('version\t'))?.split('\t')[1] ?? -1);
    return { version, rows: lines.filter((l) => !l.startsWith('version\t')).map((l) => { const [role, agent, binding] = l.split('\t'); return { role, agent, binding }; }) };
  };
  const until = async (what, ok, ms = 15000) => {
    const end = Date.now() + ms;
    for (;;) {
      const v = await ok();
      if (v) return v;
      if (Date.now() > end) return false;
      await sleep(300);
    }
  };
  const showUntil = (ok) => until('show', () => { const s = show(); return ok(s) ? s : false; });

  const a = startOn(desk, rev);
  const c = startOn(desk, rev);
  const d = startOn(desk, rev);
  const elsewhere = startOn({ run }, proj); // laptop, another project
  console.log(`agents: A=desk/${a} C=desk/${c} D=desk/${d}, laptop/${elsewhere} in another project`);

  // The window. The projects' cards: the old frame's Projects tab, or (t-3703) the window shell's Board place with no project chosen.
  const projects = page.getByRole('tab', { name: /^(Projects|Projeler)$/ });
  const showProjects = async () => {
    if (!(await shellShown(page))) return projects.click();
    await goPlace(page, 'Board');
    const all = page.locator('aside.shell-side button').filter({ hasText: /^(All projects|Tüm projeler)/ });
    if (await all.count()) await all.first().click();
  };
  // The project's own board on desk: the window lists the project once per board, and this one names its writer.
  const boardButton = page.locator(`button[data-project-id="${pid}"]:visible`).filter({ hasNotText: /One machine|machines/ });
  const openTeam = async () => {
    await page.goto(`${origin}/#/`);
    for (let i = 0; i < 3 && (await page.getByRole('dialog').count()); i++) await page.keyboard.press('Escape');
    await sleep(1000);
    if (!(await boardButton.first().isVisible())) await showProjects();
    await boardButton.first().waitFor();
    await boardButton.first().click();
    await page.locator('[data-project-tab="team"]').click();
    await page.locator('[data-project-team]').waitFor();
    await sleep(500);
    return page.locator('[data-project-team]');
  };
  const rows = async (box) => box.locator('[data-team-member]').evaluateAll((r) => r.map((x) => `${x.dataset.teamMember}:${x.dataset.teamState}`));
  const shots = process.env.AGORA_SCREENSHOTS;
  const shoot = async (name, target) => {
    if (!shots) return;
    mkdirSync(shots, { recursive: true });
    for (const theme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.waitForTimeout(300);
      await (target ?? page).screenshot({ path: join(shots, `team-e2e-${name}-${theme}.png`), animations: 'disabled' });
    }
    await page.emulateMedia({ colorScheme: null });
  };

  // ---- Agents started after the window opened.
  let box = await openTeam();
  await box.getByRole('button', { name: 'Choose leader' }).click();
  let dialog = page.locator('[data-team-dialog="leader"]');
  await dialog.waitFor();
  const before = await dialog.locator('[data-team-candidate]').count();
  check(before === 3, `the window offers the three agents started after it opened (${before})`);
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await dialog.waitFor({ state: 'detached' });

  // ---- 1. Start from preset: Team, Start an agent with a role, Developer, then the ordinary start on desk.
  await box.locator('[data-team-start-open]').click();
  const chooser = page.locator('[data-team-dialog="start"]');
  await chooser.waitFor();
  await chooser.locator('[data-team-role="developer"]').click();
  await chooser.locator('[data-team-start-continue]').click();
  // The ordinary start window, with the project's folders on desk: choose the folder, then the agent.
  const startDialog = page.getByRole('dialog').filter({ has: page.getByRole('button', { name: 'Use this folder', exact: true }) });
  await startDialog.waitFor({ timeout: 30000 });
  await page.waitForFunction(() => !!document.querySelector('[role=dialog] input:not([type])')?.value, null, { timeout: 60000 });
  await startDialog.getByRole('button', { name: 'Use this folder', exact: true }).click();
  await page.waitForFunction(() => !!document.querySelector('[role=dialog] [role=alert]') || [...document.querySelectorAll('[role=dialog] button')].some((b) => b.textContent === 'Start'), null, { timeout: 60000 });
  const kinds = page.getByRole('dialog').filter({ has: page.getByRole('button', { name: 'Start', exact: true }) });
  console.log(`     the start window offers: ${(await kinds.getByRole('radio').allInnerTexts()).map(flat).join(', ')}`);
  await kinds.getByRole('radio', { name: 'probe', exact: true }).click();
  await kinds.getByRole('button', { name: 'Start', exact: true }).click();
  await page.waitForFunction(() => ![...document.querySelectorAll('[role=dialog]')].some((d) => [...d.querySelectorAll('button')].some((b) => b.textContent === 'Start')), null, { timeout: 90000 });
  box = page.locator('[data-project-team]');
  if (!(await box.isVisible().catch(() => false))) box = await openTeam();
  const startRow = box.locator('[data-team-start]');
  const startStates = new Set();
  const ready = await until('ready', async () => {
    const s = await startRow.first().getAttribute('data-team-start-state').catch(() => null);
    if (s) startStates.add(s);
    return s === 'ready';
  }, 20000);
  const bKey = await startRow.first().getAttribute('data-team-start').catch(() => null);
  const b = bKey?.split('/')[1];
  check(!!b, `the started agent waits under Roles (${[...startStates]})`);
  check(ready, `the agent started for a role can be given it ("Give it the role")`);
  await shoot('start-waiting', box);
  if (ready) {
    await box.locator('[data-team-action="give-started"]').click();
  } else if (b) {
    // If the window missed B's start: reload, and give the role from Give a role, so the steps after this one still run.
    await page.reload();
    box = await openTeam();
    await box.getByRole('button', { name: 'Give a role' }).click();
    dialog = page.locator('[data-team-dialog="role"]');
    await dialog.waitFor();
    await dialog.locator('[data-team-role="developer"]').click();
    await dialog.locator(`[data-team-candidate="desk/${b}"]`).click();
    await dialog.getByRole('button', { name: 'Give the role' }).click();
    await dialog.waitFor({ state: 'detached' });
  }
  let s = await showUntil((x) => x.rows.some((r) => r.agent === `desk/${b}` && r.role === 'developer'));
  check(!!s && s.version === 1, `the CLI shows B as developer at version 1 (${JSON.stringify(s)})`);
  const mb = await mesh(desk.home, b);
  clients.push(mb);
  const notices = async (m) => ((await m.tool('inbox')) ?? []).filter?.((x) => x.kind === 'team') ?? [];
  const bNotes = await until('notice', async () => (await notices(mb)).length > 0 && (await notices(mb)));
  check(!!bNotes && bNotes[0].body === 'Your role in this project changed. Call team_role.', 'B gets the fixed role notice, never the role text');
  const listed = (await mb.tools()).map((x) => x.name);
  check(listed.includes('team_status') && listed.includes('team_role'), `an agent with a role is offered team_status and team_role [t-2979]`);
  const roleOfB = await mb.tool('team_role');
  check(roleOfB?.role === 'developer' && roleOfB?.instructions_author === 'agora', `team_role tells B its role and the built-in instructions (${JSON.stringify(roleOfB).slice(0, 120)}) [t-2979]`);

  // ---- 2. Elect: A from the window; C reviewer from the CLI; both surfaces agree.
  await box.getByRole('button', { name: 'Choose leader' }).click();
  dialog = page.locator('[data-team-dialog="leader"]');
  await dialog.waitFor();
  await dialog.locator(`[data-team-candidate="desk/${a}"]`).click();
  check(flat(await dialog.locator('[data-team-confirm]').innerText()).includes('becomes this project\'s leader'), 'the confirmation names the new leader');
  await dialog.getByRole('button', { name: 'Make leader' }).click();
  await dialog.waitFor({ state: 'detached' });
  s = await showUntil((x) => x.rows.some((r) => r.agent === `desk/${a}` && r.role === 'leader'));
  check(!!s && s.version === 2 && s.rows[0].agent === `desk/${a}` && s.rows[0].binding === 'bound', `the CLI shows A as the bound leader at version 2 (${JSON.stringify(s)})`);
  const rc = team('role', pid, `desk/${c}`, 'reviewer');
  check(rc.ok && rc.out.includes('team version 3'), `agora team role gives C reviewer (${flat(rc.out)})`);
  const shown = await until('window', async () => { const r = await rows(box); return r.length === 3 && r; });
  check(!!shown && shown[0] === `desk/${a}:live`, `the window shows the leader first and the CLI's change at once (${shown})`);
  const ma = await mesh(desk.home, a);
  const mc = await mesh(desk.home, c);
  clients.push(ma, mc);
  check((await until('notice', async () => (await notices(ma)).length === 1)) && (await until('notice', async () => (await notices(mc)).length === 1)), 'A and C each get one role notice');
  await shoot('team', box);
  // A role for an agent of another project is refused, and so is the same change again.
  const other = team('role', pid, `laptop/${elsewhere}`, 'developer');
  check(!other.ok && show().version === 3, `a role for an agent of another project changes nothing (${flat(other.out)})`);
  check(/cannot prove which agent/.test(other.out) && !/not valid/.test(other.out), 'the CLI says why, in the window\'s words: not an agent of this project');
  const again = team('role', pid, `desk/${c}`, 'reviewer');
  check(!again.ok && show().version === 3, `the same role again changes nothing (${flat(again.out)})`);
  check(/would change nothing/.test(again.out) && !/not valid/.test(again.out), 'the CLI says why, in the window\'s words: the team already is so');

  // ---- Replace the leader (CLI): A keeps no role, D leads; the window follows.
  const ld = team('lead', pid, `desk/${d}`);
  check(ld.ok, `agora team lead hands the lead to D (${flat(ld.out)})`);
  s = await showUntil((x) => x.version === 4);
  check(!!s && s.rows[0].agent === `desk/${d}` && !s.rows.some((r) => r.agent === `desk/${a}`), `D leads and A keeps no role (${JSON.stringify(s)})`);
  check(await until('notice', async () => (await notices(ma)).length === 2), 'the old leader is told its role changed');
  const winLeader = await until('window', async () => { const r = await rows(box); return r[0] === `desk/${d}:live` && !r.some((x) => x.startsWith(`desk/${a}:`)) && r; });
  check(!!winLeader, `the window shows the new leader (${await rows(box)})`);

  // ---- Two changes sent at once, each read at the same version: the writer takes one and refuses the other at its version.
  const both = await Promise.all([teamAsync('role', pid, `desk/${a}`, 'communications'), teamAsync('role', pid, `desk/${c}`, 'board_keeper')]);
  const okCount = both.filter((x) => x.ok).length;
  const after = await showUntil((x) => x.version === 4 + okCount);
  const refusals = both.filter((x) => !x.ok).map((x) => flat(x.out));
  check(okCount >= 1 && !!after && refusals.every((r) => r.includes('changed the team') && !r.includes('not valid')), `two changes at once: ${okCount} applied (version ${show().version}), the other refused for its version, in the window's words (${refusals.join(' | ') || 'none raced'})`);

  // ---- Review independence needs `task_create` with `reviews`, offered only with the team tools.
  const create = (await mb.tools()).find((x) => x.name === 'task_create');
  check(!!create?.inputSchema?.properties?.reviews, `task_create offers reviews on a team board [t-2979]`);

  // ---- 4. Review independence (ADR-0155 acceptance step 4, t-2979): B claims task T and hands it to D, who completes it; A creates R,
  //      the review of T. R is refused to B and to D, the agent T was handed through (each held T), and C, who never held it, takes it.
  const md = await mesh(desk.home, d);
  clients.push(md);
  const said = (x) => JSON.stringify(x).slice(0, 160);
  // A refused tool call answers `{ error: { code, params } }` inside the tool result, which `tool()` returns as `{ error: ... }`.
  const refusal = (x) => x?.error?.error?.code ?? x?.error?.code ?? x?.rpcError?.data?.code ?? (typeof x?.error === 'string' ? x.error : undefined);
  const T = (await mb.tool('task_create', { title: 'e2e: work to review' }))?.task_id;
  const heldT = await mb.tool('task_claim', { task_id: T });
  const handedT = await mb.tool('handoff', { to: d, task_id: T, summary: 'over to D' });
  const doneT = await md.tool('task_complete', { task_id: T, summary: 'done' });
  check(!!T && !refusal(heldT) && !refusal(handedT) && !refusal(doneT), `B holds T, hands it to D, and D completes it (${said({ heldT, handedT, doneT })})`);
  const made = await ma.tool('task_create', { title: 'e2e: review T', reviews: T });
  const R = made?.task_id;
  check(!!R, `A creates R, the review of T (${said(made)}) [t-2979]`);
  const byB = await mb.tool('task_claim', { task_id: R });
  check(refusal(byB) === 'task.reviewer_is_author', `R is refused to B, who held T (${said(byB)}) [t-2979]`);
  const byD = await md.tool('task_claim', { task_id: R });
  check(refusal(byD) === 'task.reviewer_is_author', `R is refused to D, the agent T was handed through (${said(byD)}) [t-2979]`);
  const byC = await mc.tool('task_claim', { task_id: R });
  check(!!R && !refusal(byC), `C, who never held T, takes R (${said(byC)}) [t-2979]`);

  // ---- The leader's grant (ADR-0155 slice 2, t-2128): the owner lets the leader give tasks with `agora team grant`, signed by this
  //      run's own scratch terminal key (in the stack's scratch home), which only desk, the leader's machine, trusts as an owner device.
  //      The leader is offered task_give and gives a task; no other agent is; `end` takes it back.
  const { generateKeyPairSync } = await import('node:crypto');
  const pair = generateKeyPairSync('ec', { namedCurve: 'prime256v1' });
  writeFileSync(join(home, 'tui-device.p8'), pair.privateKey.export({ type: 'pkcs8', format: 'der' }));
  const jwk = pair.publicKey.export({ format: 'jwk' });
  const point = Buffer.concat([Buffer.from([4]), Buffer.from(jwk.x, 'base64url'), Buffer.from(jwk.y, 'base64url')]);
  desk.run(['node', 'trust', `tui-${point.subarray(1, 4).toString('hex')}`, point.toString('hex')]);
  const leaderRow = show().rows.find((r) => r.role === 'leader');
  const byAgent = { [a]: ma, [c]: mc, [d]: md, [b]: mb };
  const leaderId = leaderRow?.agent?.split('/')[1];
  const ml = byAgent[leaderId];
  const giveTo = [a, c, d].find((x) => x !== leaderId);
  const mo = byAgent[giveTo];
  check(!!ml && leaderRow.binding === 'bound', `the project has a leader bound to its run (${JSON.stringify(leaderRow)})`);
  const granted = team('grant', pid, '--hours', '1');
  check(granted.ok && flat(granted.out).includes('may give tasks'), `agora team grant lets the leader give tasks (${flat(granted.out)}) [t-2128]`);
  const offered = await until('task_give', async () => (await ml.tools()).some((x) => x.name === 'task_give'));
  check(!!offered, 'the leader is offered task_give [t-2128]');
  check(!(await mo.tools()).some((x) => x.name === 'task_give'), 'no other agent is offered task_give [t-2128]');
  const G = (await ml.tool('task_create', { title: 'e2e: given by the leader' }))?.task_id;
  const given = await ml.tool('task_give', { task_id: G, agent: giveTo });
  check(!!G && !refusal(given) && given?.agent === giveTo, `the leader gives task G to another agent of the project (${said(given)}) [t-2128]`);
  const heldBy = (await mo.tool('task_list'))?.find?.((t) => t.task_id === G);
  check(heldBy?.status === 'claimed' && heldBy?.owner === giveTo, `G is claimed by the agent it was given to (${said(heldBy)}) [t-2128]`);
  const byOther = await mo.tool('task_give', { task_id: G, agent: leaderId });
  check(refusal(byOther) === 'team.not_leader', `another agent's task_give is refused (${said(byOther)}) [t-2128]`);
  // The hub learns the grant's version from desk's next statement (as every team change): read it there before ending it.
  const grantVersion = Number(flat(granted.out).match(/team version (\d+)/)?.[1] ?? 0);
  await showUntil((x) => x.version >= grantVersion);
  const ended = team('grant', pid, 'end');
  check(ended.ok && flat(ended.out).includes('may no longer give tasks'), `agora team grant … end takes it back (${flat(ended.out)}) [t-2128]`);
  const gone = await until('no task_give', async () => !(await ml.tools()).some((x) => x.name === 'task_give'));
  check(!!gone, 'after end the leader is no longer offered task_give [t-2128]');

  // ---- The leader's run ends: "Leader not running" with its role kept; the owner chooses another leader.
  desk.run(['agent', 'stop', d]);
  const notRunning = await until('window', async () => (await rows(box))[0] === `desk/${d}:not-running`);
  check(notRunning && flat(await box.innerText()).includes('Leader not running'), `the window says "Leader not running" (${await rows(box)})`);
  s = show();
  check(s.rows[0]?.agent === `desk/${d}` && s.rows[0]?.role === 'leader' && s.rows[0]?.binding !== 'bound', `the CLI keeps D as leader with no live run (${JSON.stringify(s.rows[0])})`);
  await shoot('leader-not-running', box);
  const v0 = show().version;
  await box.getByRole('button', { name: 'Change leader' }).click();
  dialog = page.locator('[data-team-dialog="leader"]');
  await dialog.waitFor();
  await dialog.locator(`[data-team-candidate="desk/${a}"]`).click();
  check(flat(await dialog.locator('[data-team-confirm]').innerText()).includes('keeps no role'), 'the confirmation says the old leader keeps no role');
  // The window says "Leader not running" from the agent's own end, which can come before the board writer's sweep that unbinds the
  // ended run (one version more): a change sent from the older version is refused as "changed first" (seen in shell runs). So wait for
  // the sweep (the CLI shows D "not_bound"), then for the window to hold that version (the Team view's `data-team-version`).
  const swept = await showUntil((x) => x.rows[0]?.agent === `desk/${d}` && x.rows[0]?.binding === 'not_bound');
  check(!!swept, `the board writer unbinds the ended run of D (${JSON.stringify(show().rows[0])})`);
  const caughtUp = await until('window version', async () => (await box.getAttribute('data-team-version')) === String(swept?.version));
  check(!!caughtUp, `the window holds the writer's team version before the leader changes (${await box.getAttribute('data-team-version')} vs ${swept?.version})`);
  await dialog.getByRole('button', { name: 'Make leader' }).click();
  await dialog.waitFor({ state: 'detached' });
  s = await showUntil((x) => x.version > v0 && x.rows[0]?.agent === `desk/${a}`);
  check(!!s && s.rows[0].binding === 'bound' && !s.rows.some((r) => r.agent === `desk/${d}`), `A leads again, bound; D keeps no role (${JSON.stringify(show())})`);

  // ---- The project's machine goes offline: "Leader offline", nobody to choose; it starts again: roles kept, runs unbound.
  desk.stop();
  const offline = await until('offline', async () => (await rows(box))[0] === `desk/${a}:offline`, 45000);
  check(offline && flat(await box.innerText()).includes('Leader offline'), `the window says "Leader offline" (${await rows(box)})`);
  await shoot('leader-offline', box);
  await box.getByRole('button', { name: 'Change leader' }).click();
  dialog = page.locator('[data-team-dialog="leader"]');
  await dialog.waitFor();
  check((await dialog.locator('[data-team-candidate]').count()) === 0, 'while the machine is offline the window offers no agent to lead');
  await dialog.getByRole('button', { name: 'Cancel' }).click();
  await dialog.waitFor({ state: 'detached' });
  const vOff = show().version;
  await desk.restart();
  s = await showUntil((x) => x.version > vOff && x.rows.length > 0 && x.rows.every((r) => r.binding !== 'bound'));
  check(!!s && s.rows[0].agent === `desk/${a}` && s.rows[0].role === 'leader', `after the restart every role stays and none is bound to a run that ended (${JSON.stringify(show())})`);
  const back = await until('online', async () => { const r = await rows(box); return r.length > 0 && !r.some((x) => x.endsWith(':offline')) && r; }, 45000);
  check(!!back && back[0] === `desk/${a}:not-running`, `the window shows the team again once desk is back (${back})`);

  // ---- The interrupted leader is resumed: a new run of the same agent keeps its role, and the owner gives the role to that run.
  let resumed = '';
  try { resumed = desk.run(['agent', 'resume', a]); } catch (e) { resumed = `${e.stdout}${e.stderr}`; }
  const current = await until('resumed', async () => {
    if ((await rows(box))[0] !== `desk/${a}:not-running`) return false;
    const btn = box.locator('[data-team-action="current-run"]');
    if (!(await btn.count())) await box.locator('[data-team-member]').first().locator('[data-team-actions]').click().catch(() => {});
    return (await btn.count()) > 0 && btn;
  }, 30000);
  check(!!current, `A's new run can be given the role from the window, without a reload (${flat(resumed)}; rows ${await rows(box)}; menu: ${flat(await box.locator('[data-team-member]').first().innerText())})`);
  let fresh = current;
  if (!current) {
    // If the window missed the resumed run: a reload gives it the run's identity again, so the steps after this one still run.
    await page.reload();
    box = await openTeam();
    fresh = await until('resumed', async () => {
      const btn = box.locator('[data-team-action="current-run"]');
      if (!(await btn.count())) await box.locator('[data-team-member]').first().locator('[data-team-actions]').click().catch(() => {});
      return (await btn.count()) > 0 && btn;
    }, 15000);
    check(!!fresh, `after a reload, A's new run can be given the role (${await rows(box)})`);
  }
  if (fresh) {
    const current = fresh;
    await shoot('give-current-run', box);
    const notes = (await notices(ma)).length;
    await current.click();
    s = await showUntil((x) => x.rows[0]?.agent === `desk/${a}` && x.rows[0]?.binding === 'bound');
    check(!!s, `the CLI shows A bound to its new run (${JSON.stringify(show().rows[0])})`);
    const ma2 = await mesh(desk.home, a);
    clients.push(ma2);
    check(await until('notice', async () => (await notices(ma2)).length > notes), 'the resumed leader is told its role changed');
  }

  // ---- The Agora guide: shared from Team, given to a kind that takes shared skills at its next start.
  box = await openTeam();
  const guide = box.locator('[data-team-guide]');
  await guide.waitFor();
  check((await guide.getAttribute('data-team-guide')) === 'none', 'Team says the agents do not get the guide yet');
  await guide.locator('[data-team-guide-share]').click();
  check(await until('guide', async () => (await box.locator('[data-team-guide]').getAttribute('data-team-guide')) === 'current'), 'sharing the guide from Team: Team says the agents get it at their next start');
  // The machine reads the hub's list of shared items on its own schedule (`shared_items::POLL`, 60 s); an agent started before then
  // starts without the item (t-2983).
  await sleep(Number(process.env.E2E_TEAM_SHARE_WAIT_MS ?? 65000));
  const skilled = startOn(desk, rev, 'skilled');
  const plain = startOn(desk, rev, 'probe');
  const guideFile = await until('skill', async () => {
    const found = [];
    const walk = (dir, depth) => {
      if (depth > 8) return;
      for (const e of readdirSync(dir, { withFileTypes: true })) {
        const p = join(dir, e.name);
        if (e.isDirectory()) walk(p, depth + 1);
        else if (e.name === 'SKILL.md' && p.includes('agora-mesh')) found.push(p);
      }
    };
    try { walk(desk.home, 0); } catch { /* still writing */ }
    return found.length > 0 && found;
  }, 20000);
  check(!!guideFile, `the kind that takes shared skills gets the guide's SKILL.md (${guideFile?.[0]?.replace(desk.home, '<desk>')}, agent ${skilled})`);
  if (!guideFile) console.log('     skill paths under desk:', execFileSync('find', [desk.home, '-ipath', '*skill*'], { encoding: 'utf8' }).replaceAll(desk.home, '<desk>').split('\n').slice(0, 20).join(' '));
  // What the window tells the person about each agent's shared items (ADR-0122 Amendment B decision 7: "N not given" in its pane).
  for (const [what, agent] of [['takes shared skills', skilled], ['takes none', plain]]) {
    await page.goto(`${origin}/#/agent/${encodeURIComponent(`desk/${agent}`)}`);
    await sleep(2500);
    const chip = page.getByText(/not given/).first();
    const said = (await chip.count()) ? flat(await chip.innerText()) : 'no "not given" chip';
    let detail = '';
    if (await chip.count()) { await chip.click().catch(() => {}); await sleep(500); detail = flat(await page.getByText(/was not given/).allInnerTexts().then((t) => t.join(' | '))); }
    console.log(`     the pane of the kind that ${what} (desk/${agent}): ${said} ${detail}`);
    await shoot(`pane-${what.replaceAll(' ', '-')}`);
  }

  // ---- A one-machine project whose board has Review off: its team is put on its machine's board at the first change (ADR-0155).
  await page.goto(`${origin}/#/`);
  await page.reload();
  await sleep(1500);
  const plainButton = page.locator('button[data-project-id]:visible').filter({ hasText: /^proj/ }).first();
  if (!(await plainButton.isVisible())) await showProjects();
  await plainButton.waitFor();
  const plainPid = await plainButton.getAttribute('data-project-id');
  const lp = team('lead', plainPid, `laptop/${elsewhere}`);
  check(lp.ok, `agora team lead on laptop's own project (${flat(lp.out)})`);
  await showUntil(() => true);
  const plainSeen = await until('plain', async () => {
    await page.goto(`${origin}/#/`);
    await page.reload();
    await sleep(1500);
    if (!(await plainButton.isVisible())) await showProjects();
    // The team is on laptop's board: that board has the Team tab, and the hub's copy of the project has none (t-2981).
    const writerBoard = page.locator(`button[data-project-id="${plainPid}"]`).filter({ hasText: 'laptop' });
    if (!(await writerBoard.count())) return false;
    await writerBoard.first().click();
    await page.locator('[data-project-tab="team"]').click();
    const r = await rows(page.locator('[data-project-team]'));
    if (!r.length) return false;
    await page.keyboard.press('Escape');
    await plainButton.click();
    await page.locator('[data-project-tab="tasks"]').waitFor();
    const hubCopyTabs = await page.locator('[data-project-tab="team"]').count();
    await page.keyboard.press('Escape');
    return { r, hubCopyTabs };
  }, 10000);
  check(!!plainSeen, `the window shows the leader of a project whose board has Review off (${plainSeen?.r || 'No leader yet'}) [t-2981]`);
  check(plainSeen?.hubCopyTabs === 0, `the hub's copy of that project offers no Team tab beside its machine's board [t-2981]`);
  // A change made there goes to laptop at the version the window shows: Remove as leader.
  const plainShow = () => {
    const lines = team('show', plainPid).out.trim().split('\n').filter((l) => l.includes('\t'));
    return { version: Number(lines.find((l) => l.startsWith('version\t'))?.split('\t')[1] ?? -1), rows: lines.filter((l) => !l.startsWith('version\t')).map((l) => l.split('\t').slice(0, 2).join(' ')) };
  };
  let plainSaid = 'no Team tab';
  if (plainSeen) {
    await page.locator(`button[data-project-id="${plainPid}"]`).filter({ hasText: 'laptop' }).first().click();
    await page.locator('[data-project-tab="team"]').click();
    const plainBox = page.locator('[data-project-team]');
    await plainBox.waitFor();
    await shoot('review-off-project', page.getByRole('dialog'));
    await plainBox.locator(`[data-team-member="laptop/${elsewhere}"] [data-team-actions]`).click();
    await plainBox.locator(`[data-team-member="laptop/${elsewhere}"]`).locator('[data-team-action="clear"]').click();
    await sleep(2000);
    const refused = plainBox.locator('[role="alert"]');
    plainSaid = (await refused.count()) ? flat(await refused.allInnerTexts().then((t) => t.join(' | '))) : 'no refusal';
    await page.keyboard.press('Escape');
  }
  const plainAfter = await until('plain change', async () => { const v = plainShow(); return v.version === 2 && v; }) || plainShow();
  check(plainSaid === 'no refusal' && plainAfter.version === 2 && !plainAfter.rows.some((r) => r.includes(`laptop/${elsewhere}`)),
    `a change from that Team tab reaches laptop at the version shown (${plainSaid}; ${JSON.stringify(plainAfter)}) [t-2981]`);

  // ---- A project on two machines is the hub's to write (ADR-0155 point 8, slice 3, t-2931): its team changes from the CLI and the
  // window like a one-machine project's.
  const copy = join(own, 'copy');
  execFileSync('git', ['clone', '--quiet', dual, copy], { env: genv });
  const far = await addNode({ id: 'far', project: copy });
  const farAgent = startOn(far, copy);
  startOn({ run }, dual);
  await sleep(2000);
  await page.goto(`${origin}/#/`);
  await page.reload();
  await sleep(1500);
  const sharedButton = page.locator('button[data-project-id]:visible').filter({ hasText: /2 machines/ }).first();
  if (!(await sharedButton.isVisible())) await showProjects();
  await sharedButton.waitFor();
  const sharedPid = await sharedButton.getAttribute('data-project-id');
  const sharedCli = team('role', sharedPid, `far/${farAgent}`, 'developer');
  check(sharedCli.ok, `agora team role on a project of two machines gives the role (${flat(sharedCli.out)})`);
  // t-3069: the hub writes this team, so its agents get the team tools from the hub's board, their role matched on who their machine
  // said they are; a review task there keeps the agent that held the reviewed task off it.
  const mf = await mesh(far.home, farAgent);
  clients.push(mf);
  const farTools = await mf.tools();
  const farNames = farTools.map((t) => t.name);
  const farReviews = farTools.find((t) => t.name === 'task_create')?.inputSchema?.properties?.reviews;
  check(farNames.includes('team_status') && farNames.includes('team_role') && !!farReviews, `an agent of a project of two machines is offered team_status, team_role and reviews (${farNames.filter((n) => n.startsWith('team')).join(',')}) [t-3069]`);
  const farRole = await mf.tool('team_role');
  check(farRole?.role === 'developer' && farRole?.identity_known === true, `its team_role is the role the hub's team gives it (${JSON.stringify(farRole).slice(0, 120)}) [t-3069]`);
  const farStatus = await mf.tool('team_status');
  check(farStatus?.you?.role === 'developer' && (farStatus?.members ?? []).some((m) => m.node === 'far' && m.agent === farAgent), `its team_status shows the hub's team (${JSON.stringify(farStatus).slice(0, 160)}) [t-3069]`);
  const sharedWork = await mf.tool('task_create', { title: 'shared work' });
  const sharedClaim = sharedWork?.task_id && await mf.tool('task_claim', { task_id: sharedWork.task_id });
  const sharedReview = sharedWork?.task_id && await mf.tool('task_create', { title: 'review shared work', reviews: sharedWork.task_id });
  check(!!sharedReview?.task_id && !sharedClaim?.error, `the hub's board takes a review link (${JSON.stringify(sharedReview).slice(0, 120)}) [t-3069]`);
  const selfReview = sharedReview?.task_id && await mf.tool('task_claim', { task_id: sharedReview.task_id });
  check(refusal(selfReview) === 'task.reviewer_is_author', `the agent that held the task may not claim its review there (${JSON.stringify(selfReview).slice(0, 120)}) [t-3069]`);
  await sharedButton.click();
  const tabs = await page.locator('[data-project-tab]').evaluateAll((t) => t.map((x) => x.dataset.projectTab));
  if (tabs.includes('team')) {
    await page.locator('[data-project-tab="team"]').click();
    const sharedBox = page.locator('[data-project-team]');
    await sharedBox.waitFor();
    await sharedBox.getByRole('button', { name: 'Choose leader' }).click();
    dialog = page.locator('[data-team-dialog="leader"]');
    await dialog.waitFor();
    const first = dialog.locator(`[data-team-candidate="far/${farAgent}"]`);
    let said = 'no agent offered';
    if (await first.count()) {
      await first.click();
      await dialog.getByRole('button', { name: 'Make leader' }).click();
      await sleep(2500);
      said = (await dialog.count()) ? flat(await dialog.innerText()) : 'dialog closed';
    }
    check(said === 'dialog closed', `choosing a leader there goes through (${said.slice(-140)})`);
    const sharedShow = (await until('leader', async () => { const out = team('show', sharedPid).out; return /leader/.test(out) && out.includes(`far/${farAgent}`) && out; })) || team('show', sharedPid).out;
    check(/leader/.test(sharedShow) && sharedShow.includes(`far/${farAgent}`), `the CLI shows the leader the window chose on the project of two machines (${flat(sharedShow)})`);
    await shoot('shared-project', sharedBox);
    // ---- t-2128: the window lets the shared project's leader give tasks. The hub keeps the permission (ADR-0155 slice 2): the window
    //      signs it with its own device key, which the harness trusts on every machine; far keeps it from the hub's statement; the
    //      leader gives a task through the hub to another agent of far (one machine, so far's default policy takes it).
    const farOther = startOn(far, copy);
    const allowOpen = sharedBox.locator('[data-team-permission-open]');
    await allowOpen.waitFor({ timeout: 30000 }).catch(() => {});
    let allowSaid = 'no "Allow the leader" on the project of two machines';
    if (await allowOpen.count()) {
      await allowOpen.click();
      const permission = page.locator('[data-team-dialog="permission"]');
      await permission.waitFor();
      check((await permission.locator('[data-team-permission-action="move_on_quota"]').count()) > 0, 'the shared project offers "Move a task when a plan runs out": the hub carries the leader\'s hand-on [t-3205 S11c]');
      await permission.locator('[data-team-permission-confirm]').click();
      await until('permission dialog', async () => !(await permission.count()), 15000);
      allowSaid = (await permission.count()) ? flat(await permission.innerText()) : 'dialog closed';
    }
    check(allowSaid === 'dialog closed', `the window allows the leader of the project of two machines (${allowSaid.slice(-160)}) [t-2128]`);
    const inForce = await until('in force', async () => (await sharedBox.locator('[data-team-permission="in-force"]').count()) > 0, 15000);
    check(!!inForce, 'the window shows what the leader may do, in force [t-2128]');
    const sharedOffered = await until('shared task_give', async () => (await mf.tools()).some((x) => x.name === 'task_give'), 20000);
    check(!!sharedOffered, 'far keeps the permission and its leader is offered task_give [t-2128]');
    const SG = (await mf.tool('task_create', { title: 'e2e: given on the shared board' }))?.task_id;
    const sharedGiven = await mf.tool('task_give', { task_id: SG, agent: farOther });
    check(!!SG && !refusal(sharedGiven) && sharedGiven?.agent === `far/${farOther}`, `the leader gives a task of the shared board through the hub (${JSON.stringify(sharedGiven).slice(0, 160)}) [t-2128]`);
    const mo2 = await mesh(far.home, farOther);
    clients.push(mo2);
    const sharedHeld = await until('claimed', async () => (await mo2.tool('task_list'))?.find?.((x) => x.task_id === SG && x.status === 'claimed'), 15000);
    check(!!sharedHeld && String(sharedHeld.owner).endsWith(farOther), `the task is claimed by the agent it was given to (${JSON.stringify(sharedHeld).slice(0, 160)}) [t-2128]`);
    await shoot('shared-permission', sharedBox);

    // ---- ADR-0174: far keeps a newer team of the shared project than the hub states (as after the hub lost versions). It refuses the
    //      hub's statement when it starts again, and the owner's window says so on the Team tab and on far's machine row, with the
    //      command to run there. After `agora team reset-kept` on far, it takes the hub's team again and the line goes.
    const keptFile = join(far.home, 'data', 'hub-teams.json');
    let keptKey = '';
    await far.restart(() => {
      const saved = JSON.parse(readFileSync(keptFile, 'utf8'));
      keptKey = Object.keys(saved.projects ?? {})[0] ?? '';
      if (keptKey) saved.projects[keptKey].team_version = 999;
      writeFileSync(keptFile, JSON.stringify(saved));
    });
    const keptTab = sharedBox.locator('[data-team-kept]');
    const keptSaid = await until('kept on the Team tab', async () => (await keptTab.count()) && flat(await keptTab.innerText()), 30000);
    check(!!keptKey && /keeps a newer team \(version 999\) than your Agora \(\d+\)/.test(keptSaid || '') && (keptSaid || '').includes(`agora team reset-kept ${keptKey}`),
      `the Team tab says far keeps a newer team, with the command to run there (${(keptSaid || 'nothing').slice(0, 200)}) [ADR-0174]`);
    await shoot('kept-team-tab', sharedBox);
    // The project's dialog covers the window: close it, then open Machines.
    await page.keyboard.press('Escape');
    await sharedBox.waitFor({ state: 'detached', timeout: 5000 }).catch(() => {});
    if (await shellShown(page)) await goPlace(page, 'Machines'); else await page.goto(`${origin}/#/machines`);
    const keptRow = page.locator('[data-kept-teams]:visible').first();
    const rowSaid = await until('kept on the machine', async () => (await keptRow.count()) && flat(await keptRow.innerText()), 15000);
    // By the project's name, as the agents named it (theirs ended with far's restart), not its id.
    check(/Keeps a newer team of \u2068?(dual|copy)\u2069? \(version 999\) than your Agora \(\d+\)/.test(rowSaid || ''), `far's machine row says it too, by the project's name (${(rowSaid || 'nothing').slice(0, 160)}) [ADR-0174]`);
    await shoot('kept-team-machine', keptRow);
    let resetSaid = '';
    await far.restart(() => { resetSaid = flat(far.run(['team', 'reset-kept', keptKey])); });
    check(resetSaid.includes('no longer keeps'), `agora team reset-kept on far while it is stopped (${resetSaid.slice(0, 160)}) [ADR-0174]`);
    const gone = await until('kept line gone', async () => (await page.locator('[data-kept-teams]:visible').count()) === 0, 30000);
    check(!!gone, 'far takes the hub\'s team again and the line goes [ADR-0174]');
  } else {
    console.log(`     a project of two machines has no Team tab (${tabs})`);
  }
  console.log(`     (agent far/${farAgent})`);
} catch (e) {
  failed++;
  console.log('FAIL', e.stack ?? e);
  if (stack?.page) await stack.page.screenshot({ path: join(process.env.AGORA_SCREENSHOTS ?? tmpdir(), 'team-e2e-error.png') }).catch(() => {});
} finally {
  for (const m of clients) m.close();
  await stack?.close();
  rmSync(own, { recursive: true, force: true });
}
console.log(failed ? `${failed} check(s) failed` : 'PASS');
process.exit(failed ? 1 : 0);

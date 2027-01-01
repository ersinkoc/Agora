// Rehearsal of restarting a machine's Agora from the window without an update (ADR-0019 Amendment D, t-6297), on disposable state only:
// a hub of its own, one node under `agora supervise node` running from its own copy of the program, and a fake agent that must survive
// the restart. Driven through the real paths: the window (a person's signed decision), the hub's relay, the node's checks, the restart
// marker and the supervisor.
//   (a) within 2 minutes of the node's start: the machine refuses, and the window says how long to wait; nothing restarts;
//   (b) after that: "Restarted", a new node process, the same agent answering, back well inside the supervisor's crash wait;
//   (c) the machine's policy turned off (`node.restart = off`): the window no longer offers the action.
// Never touches this machine's own hub, node or home: everything lives in a temporary folder (`os.tmpdir()`).
//
//   cargo build -p agora --bin agora -p agora-fake-agent && (cd apps/web && npm ci && npm run gen && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> [CHROME=<chromium>] node scripts/e2e-node-restart.mjs
// AGORA_TEST_BINARY overrides target/debug/agora.
import './own-git.mjs';
import { spawn, execFileSync } from 'node:child_process';
import { connect, createServer } from 'node:net';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { checkA11y, settleHubRecord } from './browser-harness.mjs';
import { launch } from './e2e-engine.mjs';
import { childHome, scratchHomeEnv } from './scratch-home.mjs';
import { chooseFrame, goPlace, shellShown } from './e2e-frame.mjs';

const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
const win = process.platform === 'win32';
const ext = win ? '.exe' : '';
const BASE = process.env.AGORA_TEST_BINARY ?? join(root, `target/debug/agora${ext}`);
const FAKE = join(dirname(BASE), `agora-fake-agent${ext}`);
const WEB = join(root, 'apps/web/dist');
// The node's rule (`updates::RESTART_AFTER_START_MS`) and the supervisor's wait after a crash (`supervise.rs`).
const AFTER_START_MS = 2 * 60 * 1000;
const CRASH_WAIT_MS = 30 * 1000;
const results = [];
const check = (ok, message) => { if (!ok) throw new Error(`FAIL: ${message}`); results.push(message); console.log(`PASS: ${message}`); };
const step = (what) => console.log(`\n== ${what}`);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (what, test, ms = 60000, every = 500) => {
  const end = Date.now() + ms;
  for (;;) {
    const got = await test();
    if (got) return got;
    if (Date.now() > end) throw new Error(`timed out: ${what}`);
    await sleep(every);
  }
};
const freePort = () => new Promise((ok, no) => { const s = createServer(); s.once('error', no); s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => ok(port)); }); });
const listening = (port) => new Promise((ok) => { const s = connect(port, '127.0.0.1'); s.once('connect', () => { s.destroy(); ok(true); }); s.once('error', () => { s.destroy(); ok(false); }); });
for (const f of [BASE, FAKE, join(WEB, 'index.html')]) if (!existsSync(f)) throw new Error(`missing ${f}: build first`);

const work = mkdtempSync(join(tmpdir(), 'agr-')); // short: Unix socket paths are limited to about 100 bytes
// t-12169: every process this drill starts copies this one's environment, so it gets a scratch home here, never the person's own
// (scratch-home.mjs, t-10891): a node there would read the person's agent session files. The browser path below still reads theirs.
const personHome = homedir();
// Playwright finds its browsers from the home folder when it loads, after this: keep it on the person's (Windows reads LOCALAPPDATA,
// which a scratch home does not change).
if (!process.env.PLAYWRIGHT_BROWSERS_PATH && process.platform !== 'win32') {
  const cache = process.platform === 'darwin' ? join(personHome, 'Library', 'Caches') : process.env.XDG_CACHE_HOME || join(personHome, '.cache');
  process.env.PLAYWRIGHT_BROWSERS_PATH = join(cache, 'ms-playwright');
}
Object.assign(process.env, scratchHomeEnv(join(work, 'home')));
if (childHome(process.env) === personHome) throw new Error(`a drill's processes would run in the person's own home (${personHome})`);
const children = [];
const homes = [];
let browser;
const cleanUp = async () => {
  await browser?.close().catch(() => {});
  for (const h of homes) { try { execFileSync(join(h, 'bin', `agora${ext}`), ['down', '--agents'], { env: { ...process.env, AGORA_HOME: h }, stdio: 'ignore', timeout: 60000 }); } catch { /* reported below */ } }
  for (const c of children.reverse()) if (c.exitCode === null && c.signalCode === null) c.kill();
  await sleep(1000);
  try { rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 }); } catch (e) { console.log(`left ${work}: ${e.code}`); }
};
process.once('SIGINT', () => { void cleanUp().then(() => process.exit(130)); });

try {
  step(`setup in ${work}`);
  const port = await freePort();
  const hubHome = join(work, 'h');
  const hubDir = join(work, 'hub');
  mkdirSync(hubHome);
  mkdirSync(hubDir, { recursive: true });
  const hubEnv = { ...process.env, AGORA_HOME: hubHome, AGORA_LANG: 'en' };
  const hub = (args) => execFileSync(BASE, args, { env: hubEnv }).toString();
  children.push(spawn(BASE, ['hub', 'run', '--listen', `127.0.0.1:${port}`, '--hub-dir', hubDir, '--web', WEB], { env: hubEnv, stdio: 'ignore' }));
  await until('the hub listens', () => listening(port), 60000);
  await sleep(1000);

  // The node: its own home, program copy, project and manifests; enrolled; run by `agora supervise node`.
  const id = 'alpha';
  const home = join(work, `n-${id}`);
  homes.push(home);
  for (const d of ['bin', 'manifests', 'data']) mkdirSync(join(home, d), { recursive: true });
  const program = join(home, 'bin', `agora${ext}`);
  copyFileSync(BASE, program);
  chmodSync(program, 0o755);
  writeFileSync(join(home, 'manifests/fake.toml'), `kind = "fake-adapter"\ndisplay_name = "Fake chat agent"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(FAKE)}, "--adapter"]\n`);
  const proj = join(work, `p-${id}`);
  mkdirSync(proj);
  const env = { ...process.env, AGORA_HOME: home, AGORA_LANG: 'en', HOSTNAME: `rehearsal-${id}`, COMPUTERNAME: `rehearsal-${id}`,
    GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
  for (const a of [['init', '-q', '-b', 'main'], ['commit', '-q', '--allow-empty', '-m', 'init']]) execFileSync('git', ['-C', proj, ...a], { env });
  writeFileSync(join(home, 'machine.toml'), `roles = ["node"]\nui = "none"\nnode_projects = [${JSON.stringify(proj)}]\n`);
  const run = (args) => execFileSync(program, args, { env }).toString();
  const code = hub(['hub', 'code', '--hub-dir', hubDir]).match(/[A-Z0-9]{4}-[A-Z0-9]{4}/)[0];
  run(['node', 'enroll', '--hub', `wss://localhost:${port}`, '--ca', join(hubDir, 'ca.pem'), '--code', code, '--id', id]);
  children.push(spawn(program, ['supervise', 'node'], { env, stdio: 'ignore' }));
  const versionFile = join(home, 'run', 'node.version');
  await until('the node is up', () => existsSync(versionFile), 60000);
  // `version pid` of the node that runs now (`updates::write_started`).
  const nodePid = () => Number(readFileSync(versionFile, 'utf8').trim().split(/\s+/)[1]);
  const firstPid = nodePid();
  const startedAt = statSync(versionFile).mtimeMs;

  // The window: the owner signed in, this browser's device trusted by the node.
  const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
  browser = await launch(pw, { executablePath: process.env.CHROME ?? `${personHome}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox'] });
  const context = await browser.newContext({ locale: 'en', ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } });
  await chooseFrame(context);
  const page = await context.newPage();
  page.setDefaultTimeout(20000);
  const origin = `https://localhost:${port}`;
  await page.goto(`${origin}/`);
  await page.fill('input', hub(['hub', 'login', '--hub-dir', hubDir]).match(/app: (\S+) \(/)[1]);
  await page.click('button[type=submit]');
  await page.waitForSelector('text=Start an agent', { timeout: 20000 });
  await page.goto(`${origin}/#/device/device`);
  await page.waitForSelector('.codebox');
  const trust = (await page.locator('.codebox').innerText()).trim().split(/\s+/);
  run(['node', 'trust', trust[3], trust[4]]);
  await page.goto(`${origin}/#/`);
  if (await shellShown(page)) await goPlace(page, 'Agents');
  await settleHubRecord(page);

  // A fake agent, and proof it answers (it runs in the agent keeper, which outlives the node).
  await page.goto(`${origin}/#/`);
  await page.getByRole('button', { name: 'Start an agent', exact: true }).locator('visible=true').first().click();
  const start = page.getByRole('dialog', { name: 'Start an agent' });
  await start.waitFor();
  await start.getByRole('radio', { name: new RegExp(`rehearsal-${id}`) }).click({ timeout: 2000 }).catch(() => {});
  await start.getByLabel('Working folder', { exact: true }).fill(proj);
  await start.getByRole('button', { name: 'Use this folder', exact: true }).click();
  await start.getByRole('radio', { name: 'Fake chat agent', exact: true }).click({ timeout: 60000 });
  await start.getByRole('button', { name: 'Start', exact: true }).click();
  await page.waitForURL(/#\/agent\//, { timeout: 90000 });
  const agent = decodeURIComponent(new URL(page.url()).hash.slice('#/agent/'.length));
  let said = 0;
  const answers = async () => {
    said += 1;
    const word = `ping-${said}`;
    await page.goto(`${origin}/#/agent/${encodeURIComponent(agent)}`);
    const box = page.locator('form textarea');
    await box.waitFor({ timeout: 60000 });
    await box.fill(word);
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    await page.waitForFunction((w) => (document.querySelector('[aria-label="Conversation"]')?.textContent ?? '').split(w).length > 2, word, { timeout: 60000 });
    return true;
  };
  check(await answers(), `a fake agent runs on ${id}`);

  const machineRestartButton = async () => {
    // Its Updates tab in the Machines place (S3), where Maintenance is.
    await page.goto(`${origin}/#/machines/${id}/updates`);
    await page.keyboard.press('Escape');
    const card = page.locator(`#machine-${id}`);
    await card.getByRole('region', { name: 'Maintenance' }).waitFor();
    return card.getByRole('region', { name: 'Maintenance' }).getByRole('button', { name: 'Restart Agora on this machine' });
  };
  // From the machine's menu, "Restart Agora on this machine", Restart, then the dialog's words once `done` matches.
  const restartFromWindow = async (done) => {
    const item = await machineRestartButton();
    await until(`"Restart Agora on this machine" offered for ${id}`, async () => {
      return (await item.count()) > 0;
    }, 60000, 1000);
    await item.click();
    const dialog = page.getByRole('alertdialog');
    await dialog.waitFor();
    await checkA11y(page, { include: '[data-restart-machine]', label: 'the restart dialog asking', themes: ['dark', 'light'] });
    check(await dialog.locator('[data-keep]').evaluate((e) => e === document.activeElement), 'the dialog opens with its focus on Cancel');
    const asked = Date.now();
    await dialog.getByRole('button', { name: 'Restart', exact: true }).click();
    await page.locator('[data-restart-stage], [data-restart-machine] [role=alert]').first().waitFor({ timeout: 60000 });
    check(await dialog.evaluate((d) => d.contains(document.activeElement) && d !== document.activeElement), 'once sent, the focus stays on a control of the dialog');
    await dialog.getByText(done).waitFor({ timeout: 120000 });
    await checkA11y(page, { include: '[data-restart-machine]', label: `the restart dialog: ${done}`, themes: ['dark', 'light'] });
    check(await dialog.evaluate((d) => d.contains(document.activeElement) && d !== document.activeElement), 'and when it is done');
    const text = (await dialog.innerText()).replace(/\s+/g, ' ');
    const took = Date.now() - asked;
    await dialog.getByRole('button', { name: /^(Close|Cancel)$/ }).click();
    return { text, took };
  };

  step('(a) within 2 minutes of its start: refused, nothing restarts');
  const early = await restartFromWindow('less than 2 minutes ago');
  check(/Try again in \d+ seconds\./.test(early.text), `the window says how long to wait: "${early.text.match(/Agora started[^.]*\.[^.]*\./)?.[0]}"`);
  check(nodePid() === firstPid, 'the node did not restart');

  step('(b) after 2 minutes: restarted, the agent kept');
  await sleep(Math.max(0, startedAt + AFTER_START_MS + 2000 - Date.now()));
  const back = await restartFromWindow('Restarted. The machine is back.');
  check(back.text.includes('Restarted. The machine is back.'), 'the window says the machine is back');
  const secondPid = nodePid();
  check(secondPid !== firstPid, `a new node process runs (${firstPid} → ${secondPid})`);
  check(back.took < CRASH_WAIT_MS, `back in ${Math.round(back.took / 1000)} s, inside the supervisor's ${CRASH_WAIT_MS / 1000} s crash wait (the marker read)`);
  check(!existsSync(join(home, 'run', 'node.restart')), 'the supervisor took the restart marker');
  check(await answers(), `${id}'s agent survived the restart`);

  step('(c) the machine\'s policy says off: the restart action is no longer offered');
  writeFileSync(join(home, 'data', 'policy'), 'node.restart = off\n');
  const item = await machineRestartButton();
  await item.waitFor({ state: 'hidden', timeout: 60000 });
  check(await item.count() === 0, 'the window no longer offers a restart');
  check(nodePid() === secondPid, 'the node did not restart');
  check(await answers(), `${id}'s agent still answers`);
  console.log(`\nALL PASSED (${results.length} checks)`);
} catch (e) {
  console.error(e.message);
  process.exitCode = 1;
} finally {
  await cleanUp();
}

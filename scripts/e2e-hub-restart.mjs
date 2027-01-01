// Rehearsal of restarting the hub's own Agora from the window without an update (ADR-0019 Amendment D, t-6340), on disposable state:
// a hub under `agora supervise hub` running from its own copy of the program, plus its local node and a fake agent. Driven through the
// window:
//   (a) within 2 minutes of the hub's start: refused (`node.restart_too_soon`, with seconds to wait); hub PID unchanged;
//   (b) after 2 minutes: `HubRestartPlain` restarts the hub process, the window follows the hub link away and back ("Restarted. The
//       machine is back."), and the agent on the hub's machine still answers.
//
//   cargo build -p agora --bin agora -p agora-fake-agent && (cd apps/web && npm ci && npm run gen && npm run build)
//   PW_DIR=<dir with node_modules/playwright-core> node scripts/e2e-hub-restart.mjs [screenshots_dir]
import './own-git.mjs';
import { spawn, execFileSync } from 'node:child_process';
import { connect, createServer } from 'node:net';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, join, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { settleHubRecord } from './browser-harness.mjs';
import { launch } from './e2e-engine.mjs';
import { chooseFrame, goPlace, shellShown } from './e2e-frame.mjs';

const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
const win = process.platform === 'win32';
const ext = win ? '.exe' : '';
const BASE = process.env.AGORA_TEST_BINARY ?? join(root, `target/debug/agora${ext}`);
const FAKE = join(dirname(BASE), `agora-fake-agent${ext}`);
const WEB = join(root, 'apps/web/dist');
const SHOTS = process.argv[2] ?? '';
if (SHOTS) mkdirSync(SHOTS, { recursive: true });
const AFTER_START_MS = 2 * 60 * 1000;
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

const work = mkdtempSync(join(tmpdir(), 'aghr-'));
const children = [];
const homes = [];
let browser;
let context;
const cleanUp = async () => {
  await context?.unrouteAll({ behavior: 'ignoreErrors' }).catch(() => {});
  await browser?.close().catch(() => {});
  for (const h of homes) { try { execFileSync(join(h, 'bin', `agora${ext}`), ['down', '--agents'], { env: { ...process.env, AGORA_HOME: h }, stdio: 'ignore', timeout: 60000 }); } catch { /* ok */ } }
  for (const c of children.reverse()) if (c.exitCode === null && c.signalCode === null) c.kill();
  await sleep(1000);
  try { rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 }); } catch (e) { console.log(`left ${work}: ${e.code}`); }
};
process.once('SIGINT', () => { void cleanUp().then(() => process.exit(130)); });

try {
  step(`setup supervised hub + local node in ${work}`);
  const port = await freePort();
  const home = join(work, 'h');
  homes.push(home);
  const hubDir = join(home, 'hub');
  for (const d of ['bin', 'manifests', 'data', 'hub']) mkdirSync(join(home, d), { recursive: true });
  const program = join(home, 'bin', `agora${ext}`);
  copyFileSync(BASE, program);
  chmodSync(program, 0o755);
  writeFileSync(join(home, 'manifests/fake.toml'), `kind = "fake-adapter"\ndisplay_name = "Fake chat agent"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(FAKE)}, "--adapter"]\n`);
  const proj = join(work, 'proj');
  mkdirSync(proj);
  const env = { ...process.env, AGORA_HOME: home, AGORA_LANG: 'en', HOSTNAME: 'rehearsal-hub', COMPUTERNAME: 'rehearsal-hub',
    GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
  for (const a of [['init', '-q', '-b', 'main'], ['commit', '-q', '--allow-empty', '-m', 'init']]) execFileSync('git', ['-C', proj, ...a], { env });
  writeFileSync(join(home, 'machine.toml'), `roles = ["hub", "node"]\nui = "none"\nhub_listen = "127.0.0.1:${port}"\nhub_dir = ${JSON.stringify(hubDir)}\nnode_projects = [${JSON.stringify(proj)}]\n`);
  const run = (args) => execFileSync(program, args, { env }).toString();

  children.push(spawn(program, ['supervise', 'hub'], { env, stdio: 'ignore' }));
  await until('the hub listens', () => listening(port), 60000);
  const hubVersionFile = join(home, 'run', 'hub.version');
  await until('hub.version written', () => existsSync(hubVersionFile), 60000);
  const hubPid = () => Number(readFileSync(hubVersionFile, 'utf8').trim().split(/\s+/)[1]);
  const firstHubPid = hubPid();
  const hubStartedAt = statSync(hubVersionFile).mtimeMs;

  const code = run(['hub', 'code', '--hub-dir', hubDir]).match(/[A-Z0-9]{4}-[A-Z0-9]{4}/)[0];
  run(['node', 'enroll', '--hub', `wss://localhost:${port}`, '--ca', join(hubDir, 'ca.pem'), '--code', code, '--id', 'hubnode']);
  children.push(spawn(program, ['supervise', 'node'], { env, stdio: 'ignore' }));
  await until('node.version written', () => existsSync(join(home, 'run', 'node.version')), 60000);

  const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
  browser = await launch(pw, { executablePath: process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox', '--disable-features=LocalNetworkAccessChecks'] });
  context = await browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } });
  const origin = `https://localhost:${port}`;
  const mime = { '.html': 'text/html; charset=utf-8', '.js': 'application/javascript; charset=utf-8', '.css': 'text/css; charset=utf-8', '.svg': 'image/svg+xml', '.json': 'application/json', '.png': 'image/png', '.webmanifest': 'application/manifest+json' };
  await context.route(`${origin}/**`, async (route) => {
    const p = new URL(route.request().url()).pathname;
    if (p.startsWith('/api/') || p === '/ws') return route.continue();
    const file = resolve(WEB, p === '/' ? 'index.html' : p.replace(/^\/+/, ''));
    if ((file === WEB || file.startsWith(WEB + sep)) && existsSync(file) && statSync(file).isFile()) {
      const ext = file.slice(file.lastIndexOf('.'));
      const response = await route.fetch();
      const { 'content-length': _, 'content-encoding': __, ...hdrs } = response.headers();
      return route.fulfill({ response, status: 200, headers: { ...hdrs, 'content-type': mime[ext] ?? 'application/octet-stream' }, body: readFileSync(file) });
    }
    return route.continue();
  });
  await chooseFrame(context);
  const page = await context.newPage();
  page.setDefaultTimeout(20000);
  await page.goto(`${origin}/`);
  await page.fill('input', run(['hub', 'login', '--hub-dir', hubDir]).match(/app: (\S+) \(/)[1]);
  await page.click('button[type=submit]');
  await page.waitForSelector('text=Start an agent', { timeout: 20000 });
  await page.goto(`${origin}/#/device/device`);
  await page.waitForSelector('.codebox');
  const trust = (await page.locator('.codebox').innerText()).trim().split(/\s+/);
  run(['node', 'trust', trust[3], trust[4]]);
  // The machine itself (S3: All machines in the Machines place lists no cards).
  await page.goto(`${origin}/#/machines/hubnode`);
  await page.locator('#machine-hubnode').waitFor({ timeout: 60000 });
  await page.reload();
  await page.goto(`${origin}/#/`);
  if (await shellShown(page)) await goPlace(page, 'Agents');
  await settleHubRecord(page);

  await page.goto(`${origin}/#/`);
  await page.getByRole('button', { name: 'Start an agent', exact: true }).locator('visible=true').first().click();
  const start = page.getByRole('dialog', { name: 'Start an agent' });
  await start.waitFor();
  await start.getByRole('radio', { name: /rehearsal-hub/ }).click({ timeout: 2000 }).catch(() => {});
  await start.getByLabel('Working folder', { exact: true }).fill(proj);
  await start.getByRole('button', { name: 'Use this folder', exact: true }).click();
  await start.getByRole('radio', { name: 'Fake chat agent', exact: true }).click({ timeout: 60000 });
  await start.getByRole('button', { name: 'Start', exact: true }).click();
  await page.waitForURL(/#\/agent\//, { timeout: 90000 });
  const agent = decodeURIComponent(new URL(page.url()).hash.slice('#/agent/'.length));
  let said = 0;
  let tries = 0;
  const answers = async () => {
    said += 1;
    const word = `ping-${said}`;
    await page.goto(`${origin}/#/agent/${encodeURIComponent(agent)}`);
    const box = page.locator('form textarea');
    await box.waitFor({ timeout: 60000 });
    // Right after "The machine is back" the window has the new hub, but the machine's node may still be dialling it (about 2 s on
    // WHITE): a prompt sent then is refused ("It did not go through") and the person sends it again. Do the same, within the same
    // 60 s; the agent must still answer, so its survival is checked as before.
    const end = Date.now() + 60000;
    for (let attempt = 1; Date.now() < end; attempt++) {
      const sent = `${word}-${attempt}`;
      tries = attempt;
      await box.fill(sent);
      await page.getByRole('button', { name: 'Send', exact: true }).click();
      const answered = await page
        .waitForFunction((w) => (document.querySelector('[aria-label="Conversation"]')?.textContent ?? '').split(w).length > 2, sent, { timeout: 3000 })
        .then(() => true, () => false);
      if (answered) return true;
    }
    return false;
  };
  check(await answers(), 'fake agent runs on hub machine');

  const openDialog = async () => {
    await page.goto(`${origin}/#/machines/hubnode/updates`);
    await page.keyboard.press('Escape');
    const card = page.locator('#machine-hubnode');
    await card.waitFor();
    const item = card.getByRole('region', { name: 'Maintenance' }).getByRole('button', { name: 'Restart Agora on this machine' });
    await until('"Restart Agora on this machine" offered for hubnode', async () => {
      return (await item.count()) > 0;
    }, 60000, 1000);
    await item.click();
    const dlg = page.getByRole('alertdialog');
    await dlg.getByText('Both your Agora').waitFor({ timeout: 10000 });
    return dlg;
  };

  let stages = [];
  if (SHOTS) {
    for (const scheme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: scheme });
      const dlg = await openDialog();
      await page.screenshot({ path: join(SHOTS, `hub-restart-dialog-${scheme}.png`) });
      await dlg.getByRole('button', { name: 'Cancel', exact: true }).click();
    }
    await page.emulateMedia({ colorScheme: 'dark' });
  }

  const restartHubFromWindow = async (done) => {
    const dialog = await openDialog();
    // Every stage the dialog shows, in order (t-10673: "back" only once the machine's node is connected to the new hub).
    await page.evaluate(() => {
      const seen = (window.__restartStages = []);
      new MutationObserver(() => {
        const s = document.querySelector('[data-restart-stage]')?.getAttribute('data-restart-stage');
        if (s && seen[seen.length - 1] !== s) seen.push(s);
      }).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['data-restart-stage'] });
    });
    await dialog.getByRole('button', { name: 'Restart', exact: true }).click();
    await dialog.getByText(done).waitFor({ timeout: 120000 });
    const text = (await dialog.innerText()).replace(/\s+/g, ' ');
    stages = await page.evaluate(() => window.__restartStages);
    await dialog.getByRole('button', { name: /^(Close|Cancel)$/ }).click();
    return text;
  };

  step('(a) within 2 minutes of hub start: refused, nothing restarts');
  const early = await restartHubFromWindow('less than 2 minutes ago');
  check(/Try again in \d+ seconds\./.test(early), `window says wait time: "${early.match(/Agora started[^.]*\.[^.]*\./)?.[0]}"`);
  check(hubPid() === firstHubPid, 'hub did not restart');

  step('(b) after 2 minutes: HubRestartPlain restarts hub and window reconnects');
  await sleep(Math.max(0, hubStartedAt + AFTER_START_MS + 2000 - Date.now()));
  const back = await restartHubFromWindow('Restarted. The machine is back.');
  check(back.includes('Restarted. The machine is back.'), 'window says hub is back');
  console.log(`  stages: ${stages.join(' -> ')}`);
  check(!stages.includes('back') || stages.indexOf('connecting') < 0 || stages.indexOf('connecting') < stages.indexOf('back'), 'window waits for the machine before it says it is back');
  const secondHubPid = hubPid();
  check(secondHubPid !== firstHubPid, `new hub process runs (${firstHubPid} -> ${secondHubPid})`);
  check(await answers(), 'agent on hub machine survived hub restart');
  console.log(`  answered at try ${tries} after "back"`);

  console.log(`\nALL PASSED (${results.length} checks)`);
} catch (e) {
  console.error(e.message);
  process.exitCode = 1;
} finally {
  await cleanUp();
}

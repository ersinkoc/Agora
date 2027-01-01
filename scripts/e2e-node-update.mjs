// Rehearsal of updating machines from their hub (ADR-0019 Amendment A, t-645 step 5), on disposable state only: a test release key,
// two releases signed with it (a bad one whose program ends at once, and a good one: this code stamped newer), a hub of its own that
// keeps them (`agora hub releases add`), two nodes under `agora supervise node`, each running from its own copy of the program, each
// with a fake agent that must survive every update. Driven through the real paths: the window (a person's signed decision), the hub,
// the node's supervisor, its policy file and `agora status`.
//   (b) the bad release, from the window: the supervisor puts the program back, the window says so, update-failed holds the pair;
//   (a) the good release, from the window: done, the machine runs it;
//   (c) a second machine with `update.auto = stable` takes the good release by itself (its soak passed: the manifest says it was
//       published two hours ago; the random wait shortened with AGORA_UPDATE_AUTO_JITTER_MAX_SECS): done by policy, then the words
//       of `agora status` and the machine's card.
// Never touches this machine's own hub, node or home: everything lives in a temporary folder (`os.tmpdir()`: TMPDIR on Unix, TEMP
// or TMP on Windows; set it to keep the run off the default one).
//
//   cargo build -p agora --bin agora -p agora-fake-agent && (cd apps/web && npm ci && npm run gen && npm run build)
//   (or scripts/e2e-node-update-build.sh, which builds the newer program too)
//   AGORA_NEW_BINARY=<this code built with the workspace version raised, e.g. 0.3.52> \
//   PW_DIR=<dir with node_modules/playwright-core> [CHROME=<chromium>] node scripts/e2e-node-update.mjs
// Needs ssh-keygen and curl. AGORA_TEST_BINARY overrides target/debug/agora (the version the nodes start on).
import './own-git.mjs';
import { spawn, execFile, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createServer as createHttpServer } from 'node:http';
import { connect, createServer } from 'node:net';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { homedir, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { settleHubRecord } from './browser-harness.mjs';
import { launch } from './e2e-engine.mjs';
import { childHome, scratchHomeEnv } from './scratch-home.mjs';
import { chooseFrame, goPlace, shellShown } from './e2e-frame.mjs';

const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
const win = process.platform === 'win32';
const ext = win ? '.exe' : '';
const BASE = process.env.AGORA_TEST_BINARY ?? join(root, `target/debug/agora${ext}`);
const FAKE = join(dirname(BASE), `agora-fake-agent${ext}`);
const NEW = process.env.AGORA_NEW_BINARY;
const WEB = join(root, 'apps/web/dist');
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
const version = (bin) => execFileSync(bin, ['--version']).toString().match(/(\d+)\.(\d+)\.(\d+)/);
const target = { 'linux-x64': 'x86_64-unknown-linux-gnu', 'linux-arm64': 'aarch64-unknown-linux-gnu', 'darwin-x64': 'x86_64-apple-darwin',
  'darwin-arm64': 'aarch64-apple-darwin', 'win32-x64': 'x86_64-pc-windows-msvc' }[`${process.platform}-${process.arch}`];
const freePort = () => new Promise((ok, no) => { const s = createServer(); s.once('error', no); s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => ok(port)); }); });
const listening = (port) => new Promise((ok) => { const s = connect(port, '127.0.0.1'); s.once('connect', () => { s.destroy(); ok(true); }); s.once('error', () => { s.destroy(); ok(false); }); });
const sha256 = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');

if (!NEW || !existsSync(NEW)) throw new Error('AGORA_NEW_BINARY: this code built with the workspace version raised (two patch versions above the nodes)');
if (!target) throw new Error(`no release target for ${process.platform}-${process.arch}`);
for (const f of [BASE, FAKE, join(WEB, 'index.html')]) if (!existsSync(f)) throw new Error(`missing ${f}: build first`);
const [, ma, mi, pa] = version(BASE).map(Number);
const newV = version(NEW)[0];
const badV = `${ma}.${mi}.${pa + 1}`;
const baseV = `${ma}.${mi}.${pa}`;
// A release's program is at most 200 MiB (release::MAX_PROGRAM_BYTES): a debug build passes it unless its symbols are stripped, as
// scripts/e2e-node-update-build.sh does.
if (statSync(NEW).size > 200 * 1024 * 1024) throw new Error(`AGORA_NEW_BINARY is over a release's 200 MiB: strip it (strip -S ${NEW})`);
if (newV !== `${ma}.${mi}.${pa + 2}`) throw new Error(`AGORA_NEW_BINARY is ${newV}; it must be ${ma}.${mi}.${pa + 2} (the nodes run ${baseV})`);

const work = mkdtempSync(join(tmpdir(), 'agu-')); // short: Unix socket paths are limited to about 100 bytes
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
let releaseHost;
const cleanUp = async () => {
  await browser?.close().catch(() => {});
  releaseHost?.close();
  // Each node's supervisor, node and agent keeper, and the agents: as `agora down --agents` stops them on a real machine.
  for (const h of homes) { try { execFileSync(join(h, 'bin', `agora${ext}`), ['down', '--agents'], { env: { ...process.env, AGORA_HOME: h }, stdio: 'ignore', timeout: 60000 }); } catch { /* reported below */ } }
  for (const c of children.reverse()) if (c.exitCode === null && c.signalCode === null) c.kill();
  await sleep(1000);
  try { rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 }); } catch (e) { console.log(`left ${work}: ${e.code}`); }
};
process.once('SIGINT', () => { void cleanUp().then(() => process.exit(130)); });

try {
  step(`setup: nodes on ${baseV}, a bad ${badV}, a good ${newV}, target ${target}, in ${work}`);
  // A test release key, pinned by the hub and by each node in place of the program's own.
  const keyDir = join(work, 'key');
  mkdirSync(keyDir);
  execFileSync('ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-C', 'agora-rehearsal', '-f', join(keyDir, 'release')]);
  const pub = join(keyDir, 'release.pub');
  // A release as the release workflow publishes it: the program, its manifest (keys in this order) and the manifest's signature.
  const rel = join(work, 'rel');
  const publish = (v, program) => {
    const dir = join(rel, `v${v}`);
    mkdirSync(dir, { recursive: true });
    const file = `agora-${target}${ext}`;
    copyFileSync(program, join(dir, file));
    const manifest = `${JSON.stringify({ format: 1, version: v, channel: 'stable', published_ms: Date.now() - 2 * 3600 * 1000,
      targets: [{ target, file, size: statSync(join(dir, file)).size, sha256: sha256(join(dir, file)) }] })}\n`;
    writeFileSync(join(dir, 'agora-manifest.json'), manifest);
    execFileSync('ssh-keygen', ['-Y', 'sign', '-q', '-f', join(keyDir, 'release'), '-n', 'agora-release-manifest', join(dir, 'agora-manifest.json')]);
    return sha256(join(dir, file));
  };
  // The bad release: a program that ends at once, so its node never says it started.
  const quick = win ? join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'whoami.exe') : ['/usr/bin/true', '/bin/true'].find((p) => existsSync(p));
  const badSha = publish(badV, quick);
  publish(newV, NEW);

  // The hub, on the newer version (it never offers a release newer than itself), with the test key and only the bad release so far.
  const port = await freePort();
  const hubHome = join(work, 'h');
  const hubDir = join(work, 'hub');
  mkdirSync(hubHome);
  mkdirSync(hubDir, { recursive: true });
  copyFileSync(pub, join(hubDir, 'release-key'));
  const hubEnv = { ...process.env, AGORA_HOME: hubHome, AGORA_LANG: 'en' };
  const hub = (args) => execFileSync(NEW, args, { env: hubEnv }).toString();
  const hubProc = spawn(NEW, ['hub', 'run', '--listen', `127.0.0.1:${port}`, '--hub-dir', hubDir, '--web', WEB], { env: hubEnv, stdio: 'ignore' });
  children.push(hubProc);
  await until('the hub listens', () => listening(port), 60000);
  await sleep(1000);
  // The releases from a local host as the real one answers (a missing file is a clean 404): `hub releases add` also fetches a
  // release's agent list and detection-rule list (ADR-0142 Amendment B, ADR-0117 Amendment A), and only a 404 says "this release has
  // none" (a `file://` URL's missing file is a failed fetch, so the add was refused).
  releaseHost = createHttpServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, 'http://h').pathname);
    const file = resolve(rel, `.${path}`);
    if (!file.startsWith(rel) || !existsSync(file) || !statSync(file).isFile()) { res.writeHead(404).end(); return; }
    res.writeHead(200, { 'content-length': statSync(file).size }).end(readFileSync(file));
  });
  await new Promise((ok) => releaseHost.listen(0, '127.0.0.1', ok));
  const releasesUrl = `http://127.0.0.1:${releaseHost.address().port}`;
  // Not `hub()`: a synchronous child would block this process's release host.
  const addRelease = (v) => promisify(execFile)(NEW, ['hub', 'releases', 'add', v, '--release-url', releasesUrl, '--hub-dir', hubDir], { env: hubEnv });
  await addRelease(badV);
  check(hub(['hub', 'releases', 'list', '--hub-dir', hubDir]).includes(badV), `the hub keeps ${badV}, checked under the test key`);

  // A node: its own home, program copy, project, manifests, pinned key and policy; enrolled; run by `agora supervise node`.
  const addNode = async (id, policy = '') => {
    const home = join(work, `n-${id}`);
    homes.push(home);
    mkdirSync(join(home, 'bin'), { recursive: true });
    mkdirSync(join(home, 'manifests'));
    mkdirSync(join(home, 'data'));
    const program = join(home, 'bin', `agora${ext}`);
    copyFileSync(BASE, program);
    chmodSync(program, 0o755);
    copyFileSync(pub, join(home, 'release-key'));
    if (policy) writeFileSync(join(home, 'data', 'policy'), policy);
    writeFileSync(join(home, 'manifests/fake.toml'), `kind = "fake-adapter"\ndisplay_name = "Fake chat agent"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(FAKE)}, "--adapter"]\n`);
    const proj = join(work, `p-${id}`);
    mkdirSync(proj);
    const env = { ...process.env, AGORA_HOME: home, AGORA_LANG: 'en', HOSTNAME: `rehearsal-${id}`, COMPUTERNAME: `rehearsal-${id}`,
      AGORA_UPDATE_AUTO_JITTER_MAX_SECS: '5', GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
    for (const a of [['init', '-q', '-b', 'main'], ['commit', '-q', '--allow-empty', '-m', 'init']]) execFileSync('git', ['-C', proj, ...a], { env });
    writeFileSync(join(home, 'machine.toml'), `roles = ["node"]\nui = "none"\nnode_projects = [${JSON.stringify(proj)}]\n`);
    const run = (args) => execFileSync(program, args, { env }).toString();
    const code = hub(['hub', 'code', '--hub-dir', hubDir]).match(/[A-Z0-9]{4}-[A-Z0-9]{4}/)[0];
    run(['node', 'enroll', '--hub', `wss://localhost:${port}`, '--ca', join(hubDir, 'ca.pem'), '--code', code, '--id', id]);
    children.push(spawn(program, ['supervise', 'node'], { env, stdio: 'ignore' }));
    await until(`node ${id} is up`, () => existsSync(join(home, 'run', 'node.version')), 60000);
    return { id, home, env, run, proj };
  };
  const a = await addNode('alpha');

  // The window: the owner signed in, this browser's device trusted by the node.
  const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
  browser = await launch(pw, { executablePath: process.env.CHROME ?? `${personHome}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`, args: ['--no-sandbox'] });
  const context = await browser.newContext({ locale: 'en', ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } });
  // Open the shell on Agents (scripts/e2e-frame.mjs).
  await chooseFrame(context);
  const page = await context.newPage();
  page.setDefaultTimeout(20000);
  const origin = `https://localhost:${port}`;
  await page.goto(`${origin}/`);
  await page.fill('input', hub(['hub', 'login', '--hub-dir', hubDir]).match(/app: (\S+) \(/)[1]);
  await page.click('button[type=submit]');
  await page.waitForSelector('text=Start an agent', { timeout: 20000 });
  // This device's trust code is in its "Devices and trust" section: the old frame's page, or the shell's Settings place, which an old
  // address opens on that section.
  await page.goto(`${origin}/#/device/device`);
  await page.waitForSelector('.codebox');
  const trust = (await page.locator('.codebox').innerText()).trim().split(/\s+/);
  const trustOn = (n) => n.run(['node', 'trust', trust[3], trust[4]]);
  trustOn(a);
  // ADR-0086 step 2: the owner's window asks to confirm the hub's address in a card with the dialog role; confirm it as the harness does.
  await page.goto(`${origin}/#/`);
  if (await shellShown(page)) await goPlace(page, 'Agents');
  await settleHubRecord(page);

  // A fake agent on a machine, and proof it answers (it runs in the agent keeper, which outlives the node).
  // `pick`: more than one machine is enrolled, so the dialog must offer this one; a miss fails the run instead of starting the agent
  // on whichever machine the dialog chose.
  const startAgent = async (n, pick = false) => {
    await page.goto(`${origin}/#/`);
    // The shell reopens the place the window was last on (the machine's Updates tab in step (c)): go to Agents, where the button is.
    if (await shellShown(page)) await goPlace(page, 'Agents');
    await page.getByRole('button', { name: 'Start an agent', exact: true }).locator('visible=true').first().click();
    const dialog = page.getByRole('dialog', { name: 'Start an agent' });
    await dialog.waitFor();
    const machine = dialog.getByRole('radio', { name: new RegExp(`rehearsal-${n.id}`) });
    if (pick) await machine.click();
    else await machine.click({ timeout: 2000 }).catch(() => {}); // one machine: the dialog may offer no choice
    await dialog.getByLabel('Working folder', { exact: true }).fill(n.proj);
    await dialog.getByRole('button', { name: 'Use this folder', exact: true }).click();
    await dialog.getByRole('radio', { name: 'Fake chat agent', exact: true }).click({ timeout: 60000 });
    await dialog.getByRole('button', { name: 'Start', exact: true }).click();
    await page.waitForURL(/#\/agent\//, { timeout: 90000 });
    return decodeURIComponent(new URL(page.url()).hash.slice('#/agent/'.length));
  };
  let said = 0;
  const answers = async (agent, n) => {
    said += 1;
    const word = `ping-${said}`;
    await page.goto(`${origin}/#/agent/${encodeURIComponent(agent)}`);
    const box = page.locator('form textarea');
    await box.waitFor({ timeout: 60000 });
    await box.fill(word);
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    // The fake agent says the prompt back: the word twice in the conversation (the person's bubble and the agent's answer).
    await page.waitForFunction((w) => (document.querySelector('[aria-label="Conversation"]')?.textContent ?? '').split(w).length > 2, word, { timeout: 60000 });
    return `${n.id}'s agent ${agent} answers`;
  };
  const agentA = await startAgent(a);
  check(!!(await answers(agentA, a)), `a fake agent runs on ${a.id}`);

  // From a machine's menu, "Update to X", then its dialog until `done` (its words) or the timeout.
  // A machine's Updates tab (S3: All machines in the Machines place lists no cards).
  const machinesPage = async (id) => {
    await page.goto(`${origin}/#/machines/${encodeURIComponent(id)}/updates`);
    await page.keyboard.press('Escape');
  };
  const updateFromWindow = async (n, v, until_text) => {
    await page.goto(`${origin}/#/machines/${n.id}/updates`);
    await page.keyboard.press('Escape');
    const card = page.locator(`#machine-${n.id}`);
    await card.waitFor();
    const item = card.getByRole('region', { name: 'Maintenance' }).getByRole('button', { name: `Update to ${v}` });
    await until(`"Update to ${v}" offered for ${n.id}`, async () => {
      return (await item.count()) > 0;
    }, 60000, 1000);
    await item.click();
    const dialog = page.getByRole('alertdialog');
    await dialog.getByRole('button', { name: `Update to ${v}` }).click();
    await dialog.getByText(until_text).waitFor({ timeout: 180000 });
    const text = (await dialog.innerText()).replace(/\s+/g, ' ');
    await dialog.getByRole('button', { name: 'Close' }).click();
    return text;
  };

  step(`(b) ${a.id}: the bad release ${badV}, from the window`);
  const putBack = await updateFromWindow(a, badV, 'went back to the version it ran');
  check(putBack.includes(`${badV} did not start on the machine`), `the window says ${badV} was put back on ${a.id}`);
  const failed = readFileSync(join(a.home, 'data', 'update-failed'), 'utf8');
  check(failed.split('\n').some((l) => l.trim() === `${badV} ${badSha}`), `update-failed on ${a.id} holds ${badV} with its SHA-256`);
  check(version(join(a.home, 'bin', `agora${ext}`))[0] === baseV, `${a.id}'s program is ${baseV} again`);
  check(!!(await answers(agentA, a)), `${a.id}'s agent survived the put-back`);

  step(`(a) ${a.id}: the good release ${newV}, from the window`);
  await addRelease(newV);
  const done = await updateFromWindow(a, newV, `The machine runs ${newV} now.`);
  check(done.includes(`The machine runs ${newV} now.`), `the window says ${a.id} runs ${newV}`);
  check(version(join(a.home, 'bin', `agora${ext}`))[0] === newV, `${a.id}'s program is ${newV}`);
  check(!!(await answers(agentA, a)), `${a.id}'s agent survived the update`);

  step(`(c) a second machine with update.auto = stable takes ${newV} by itself`);
  const b = await addNode('beta', 'update.auto = stable\n');
  trustOn(b);
  const agentB = await startAgent(b, true);
  check(!!(await answers(agentB, b)), `a fake agent runs on ${b.id}`);
  // Its first look is a minute after its start, then a random wait of at most 5 s, the download, the swap and its restart.
  await until(`${b.id} runs ${newV} by itself`, () => version(join(b.home, 'bin', `agora${ext}`))[0] === newV
    && existsSync(join(b.home, 'data', 'update-auto-last')), 240000, 2000);
  const status = execFileSync(join(b.home, 'bin', `agora${ext}`), ['status'], { env: b.env }).toString();
  check(status.includes('updates itself from your Agora (update.auto = stable)'), `agora status on ${b.id}: it updates itself`);
  check(status.includes(`last update by itself: ${newV}`), `agora status on ${b.id}: its last update by itself is ${newV}`);
  await machinesPage(b.id);
  await until(`${b.id}'s card says it updated itself`, async () => ((await page.locator(`#machine-${b.id} [data-self-update]`).textContent().catch(() => '')) ?? '').includes(`Updated itself to ${newV}.`), 60000, 1000);
  check(true, `${b.id}'s card says "Updated itself to ${newV}."`);
  check(!!(await answers(agentB, b)), `${b.id}'s agent survived its update by itself`);
  console.log(`\nALL PASSED (${results.length} checks)`);
} catch (e) {
  console.error(e.message);
  process.exitCode = 1;
} finally {
  await cleanUp();
}

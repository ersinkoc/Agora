// The drill of "Update everything" (ADR-0019 Amendment C, C3d, t-5509), on disposable state only: a test release key, releases signed
// with it, a hub machine brought up by the front door (`agora --ui none`: the hub and its node, each under `agora supervise`, both
// running the one program in that home, which the window marks as the hub's machine), and one more node under `agora supervise node`,
// each machine with a fake agent that must survive every step. Driven through the real paths: the window's Machines line and its
// dialog (a person's signed decisions), the hub's `HubRestart`, both supervisors, `run/hub.version` and the programs on disk.
//   (a) a release whose node never starts: the hub's machine puts it back, and the run stops there (your Agora is not restarted);
//   (b) a release whose hub never starts: the hub's machine takes it, your Agora restarts into it, its supervisor puts the old program
//       back, the hub's machine goes back with it, and the window says so;
//   (c) the good release: the hub's machine, then your Agora restarts into it and the window reconnects, then the other machine.
// Never touches this machine's own hub, node or home: everything lives in a temporary folder (`os.tmpdir()`: set TMPDIR, on Windows
// TEMP, to keep the run off the default one).
//
//   scripts/e2e-node-update-build.sh   (this code, and the same code stamped two patch versions higher, both with the web build; on
//                                       Windows also `agora-<newer>-hubless.exe`, see below)
//   AGORA_NEW_BINARY=<that newer program> PW_DIR=<dir with node_modules/playwright-core> [CHROME=<chromium>] \
//     node scripts/e2e-update-everything.mjs [screenshots directory]
// Needs ssh-keygen and curl (Windows ships both) and, on Windows, `rustc` (case (a)'s program that ends at once is built from one line).
// Build with Git Bash's `scripts/e2e-node-update-build.sh` first. AGORA_TEST_BINARY overrides target/debug/agora (the version every machine starts on).
//
// Case (b)'s program, whose hub never starts: on Unix a shell script that ends `hub run` and runs the newer program for the rest. Windows
// has no `exec`, and a wrapper that starts the real program is not the program on disk (the supervisors then run a process other
// than the file they replaced; measured on WHITE, 2026-12-15: the hub's machine did not come back), so there it is the newer
// program built with a drill-only patch (`agora-<newer>-hubless.exe`, made by the build script, found beside AGORA_NEW_BINARY or
// named by AGORA_HUBLESS_BINARY) that ends `hub run` while `<home>\hubless.flag` exists. This script makes that file just for (b).
import './own-git.mjs';
import { spawn, execFile, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { createServer as createHttpServer } from 'node:http';
import { connect, createServer } from 'node:net';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { homedir, tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';
import { settleHubRecord } from './browser-harness.mjs';
import { launch } from './e2e-engine.mjs';
import { childHome, scratchHomeEnv } from './scratch-home.mjs';
import { chooseFrame, goPlace, shellShown } from './e2e-frame.mjs';

const root = resolve(fileURLToPath(new URL('..', import.meta.url)));
const EXE = process.platform === 'win32' ? '.exe' : '';
const BASE = process.env.AGORA_TEST_BINARY ?? join(root, `target/debug/agora${EXE}`);
const FAKE = join(dirname(BASE), `agora-fake-agent${EXE}`);
const NEW = process.env.AGORA_NEW_BINARY;
const shots = process.argv[2] ? resolve(process.argv[2]) : undefined;
if (shots) mkdirSync(shots, { recursive: true });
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

if (!target) throw new Error(`no release target for ${process.platform}-${process.arch} (the drill runs on Linux, macOS and Windows x64)`);
if (!NEW || !existsSync(NEW)) throw new Error('AGORA_NEW_BINARY: this code built with the workspace version raised (two patch versions above)');
for (const f of [BASE, FAKE]) if (!existsSync(f)) throw new Error(`missing ${f}: build first`);
const [, ma, mi, pa] = version(BASE).map(Number);
const baseV = `${ma}.${mi}.${pa}`;
const badV = `${ma}.${mi}.${pa + 1}`;
const newV = version(NEW)[0];
// A published version and the one right after it leave no number for (a)'s release: (a) is left out then, and the run says so.
const nextOnly = newV === badV;
if (!nextOnly && newV !== `${ma}.${mi}.${pa + 2}`) throw new Error(`AGORA_NEW_BINARY is ${newV}; it must be ${ma}.${mi}.${pa + 2}, or ${badV} to leave (a) out (the machines run ${baseV})`);
if (statSync(NEW).size > 200 * 1024 * 1024) throw new Error(`AGORA_NEW_BINARY is over a release's 200 MiB: strip it (strip -S ${NEW})`);
// Windows: the program for (b) (see the top). Unix builds its own shell script.
const HUBLESS = process.env.AGORA_HUBLESS_BINARY ?? join(dirname(NEW), `${basename(NEW, EXE)}-hubless${EXE}`);
if (process.platform === 'win32' && !existsSync(HUBLESS)) throw new Error(`missing ${HUBLESS}: scripts/e2e-node-update-build.sh makes it on Windows (or name it in AGORA_HUBLESS_BINARY)`);

const work = mkdtempSync(join(tmpdir(), 'age-')); // short: Unix socket paths are limited to about 100 bytes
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
  // Each machine's supervisors, hub, node and agent keeper, and the agents: as `agora down --agents` stops them on a real machine.
  for (const h of homes) { try { execFileSync(join(h, 'bin', `agora${EXE}`), ['down', '--agents'], { env: { ...process.env, AGORA_HOME: h }, stdio: 'ignore', timeout: 60000 }); } catch { /* reported below */ } }
  for (const c of children.reverse()) if (c.exitCode === null && c.signalCode === null) c.kill();
  await sleep(1000);
  try { rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 }); } catch (e) { console.log(`left ${work}: ${e.code}`); }
};
process.once('SIGINT', () => { void cleanUp().then(() => process.exit(130)); });

try {
  step(`setup: every machine on ${baseV}; a release whose node never starts (${badV}), one whose hub never starts and the good one (both ${newV}); in ${work}`);
  const keyDir = join(work, 'key');
  mkdirSync(keyDir);
  execFileSync('ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-C', 'agora-drill', '-f', join(keyDir, 'release')]);
  const pub = join(keyDir, 'release.pub');
  const rel = join(work, 'rel');
  const publish = (v, program) => {
    const dir = join(rel, `v${v}`);
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });
    const file = `agora-${target}${EXE}`;
    copyFileSync(program, join(dir, file));
    chmodSync(join(dir, file), 0o755);
    const manifest = `${JSON.stringify({ format: 1, version: v, channel: 'stable', published_ms: Date.now() - 2 * 3600 * 1000,
      targets: [{ target, file, size: statSync(join(dir, file)).size, sha256: sha256(join(dir, file)) }] })}\n`;
    writeFileSync(join(dir, 'agora-manifest.json'), manifest);
    execFileSync('ssh-keygen', ['-Y', 'sign', '-q', '-f', join(keyDir, 'release'), '-n', 'agora-release-manifest', join(dir, 'agora-manifest.json')]);
    return sha256(join(dir, file));
  };
  // (a) a program that ends at once, so the node of that release never says it started (Windows has no `true`: one is built).
  let trueProgram = ['/usr/bin/true', '/bin/true'].find((p) => existsSync(p));
  if (process.platform === 'win32') {
    const rs = join(work, 'true.rs');
    trueProgram = join(work, 'true.exe');
    writeFileSync(rs, 'fn main() {}\n');
    execFileSync('rustc', ['--edition', '2021', '-O', '-o', trueProgram, rs]);
  }
  if (!nextOnly) publish(badV, trueProgram);
  // (b) the newer program for everything but the hub, which never starts (it ends before it writes `run/hub.version`).
  let hubless = HUBLESS;
  if (process.platform !== 'win32') {
    hubless = join(work, 'hubless.sh');
    writeFileSync(hubless, `#!/bin/sh\nif [ "$1" = hub ] && [ "$2" = run ]; then exit 1; fi\nexec ${JSON.stringify(NEW)} "$@"\n`);
    chmodSync(hubless, 0o755);
  }
  const hublessSha = publish(newV, hubless);

  // The release host, as the real one answers (a missing file is a clean 404).
  releaseHost = createHttpServer((req, res) => {
    const path = decodeURIComponent(new URL(req.url, 'http://h').pathname);
    const file = resolve(rel, `.${path}`);
    if (!file.startsWith(rel) || !existsSync(file) || !statSync(file).isFile()) { res.writeHead(404).end(); return; }
    res.writeHead(200, { 'content-length': statSync(file).size }).end(readFileSync(file));
  });
  await new Promise((ok) => releaseHost.listen(0, '127.0.0.1', ok));
  const releasesUrl = `http://127.0.0.1:${releaseHost.address().port}`;

  // The hub's machine: its own home and program copy, brought up by the front door (the hub and its node, each supervised).
  const port = await freePort();
  const home = join(work, 'h');
  homes.push(home);
  const hubDir = join(home, 'hub');
  mkdirSync(join(home, 'bin'), { recursive: true });
  mkdirSync(join(home, 'manifests'));
  mkdirSync(hubDir, { recursive: true });
  const program = join(home, 'bin', `agora${EXE}`);
  copyFileSync(BASE, program);
  chmodSync(program, 0o755);
  copyFileSync(pub, join(home, 'release-key'));
  copyFileSync(pub, join(hubDir, 'release-key'));
  const fakeManifest = `kind = "fake-adapter"\ndisplay_name = "Fake chat agent"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(FAKE)}, "--adapter"]\n`;
  writeFileSync(join(home, 'manifests/fake.toml'), fakeManifest);
  const gitEnv = { GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
  const project = (id, env) => {
    const proj = join(work, `p-${id}`);
    mkdirSync(proj);
    for (const a of [['init', '-q', '-b', 'main'], ['commit', '-q', '--allow-empty', '-m', 'init']]) execFileSync('git', ['-C', proj, ...a], { env });
    return proj;
  };
  const homeEnv = { ...process.env, ...gitEnv, AGORA_HOME: home, AGORA_LANG: 'en', HOSTNAME: 'drill-home', COMPUTERNAME: 'drill-home' };
  const homeProj = project('home', homeEnv);
  writeFileSync(join(home, 'machine.toml'), `roles = ["hub", "node"]\nui = "none"\nhub_listen = "127.0.0.1:${port}"\nhub_names = ["localhost"]\nhub_dir = ${JSON.stringify(hubDir)}\nnode_projects = [${JSON.stringify(homeProj)}]\n`);
  const runHome = (args) => execFileSync(program, args, { env: homeEnv }).toString();
  const hub = (args) => execFileSync(program, [...args, '--hub-dir', hubDir], { env: homeEnv }).toString();
  // The front door waits 20 s for the node; a loaded machine can take longer, and the supervisor goes on starting it after that.
  try { runHome(['--ui', 'none']); } catch (e) { console.log(`the front door: ${e.message.split('\n')[0]} (waiting on)`); }
  await until('the hub listens', () => listening(port), 90000);
  await until('the hub\'s machine is up', () => existsSync(join(home, 'run', 'node.version')), 180000);
  const hubVersionFile = () => (existsSync(join(home, 'run', 'hub.version')) ? readFileSync(join(home, 'run', 'hub.version'), 'utf8') : '');
  await until('the hub says its version', () => hubVersionFile().includes(baseV), 60000);
  // Not `hub()`: a synchronous child would block this process's release host.
  const addRelease = (v) => promisify(execFile)(program, ['hub', 'releases', 'add', v, '--release-url', releasesUrl, '--hub-dir', hubDir], { env: homeEnv });

  // One more machine, enrolled and run by `agora supervise node`.
  const other = join(work, 'n-beta');
  homes.push(other);
  mkdirSync(join(other, 'bin'), { recursive: true });
  mkdirSync(join(other, 'manifests'));
  const otherProgram = join(other, 'bin', `agora${EXE}`);
  copyFileSync(BASE, otherProgram);
  chmodSync(otherProgram, 0o755);
  copyFileSync(pub, join(other, 'release-key'));
  writeFileSync(join(other, 'manifests/fake.toml'), fakeManifest);
  const otherEnv = { ...process.env, ...gitEnv, AGORA_HOME: other, AGORA_LANG: 'en', HOSTNAME: 'drill-beta', COMPUTERNAME: 'drill-beta' };
  const otherProj = project('beta', otherEnv);
  writeFileSync(join(other, 'machine.toml'), `roles = ["node"]\nui = "none"\nnode_projects = [${JSON.stringify(otherProj)}]\n`);
  const runOther = (args) => execFileSync(otherProgram, args, { env: otherEnv }).toString();
  const code = hub(['hub', 'code']).match(/[A-Z0-9]{4}-[A-Z0-9]{4}/)[0];
  runOther(['node', 'enroll', '--hub', `wss://localhost:${port}`, '--ca', join(hubDir, 'ca.pem'), '--code', code, '--id', 'beta']);
  children.push(spawn(otherProgram, ['supervise', 'node'], { env: otherEnv, stdio: 'ignore' }));
  await until('the other machine is up', () => existsSync(join(other, 'run', 'node.version')), 60000);

  // The window: the owner signed in, this browser's device trusted by both machines.
  const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
  browser = await launch(pw, { executablePath: process.env.CHROME ?? (process.platform === 'win32' ? 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe' : `${personHome}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`), args: ['--no-sandbox'] });
  const context = await browser.newContext({ locale: 'en', ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } });
  await chooseFrame(context);
  const page = await context.newPage();
  page.setDefaultTimeout(20000);
  const origin = `https://localhost:${port}`;
  await page.goto(`${origin}/`);
  await page.fill('input', hub(['hub', 'login']).match(/app: (\S+) \(/)[1]);
  await page.click('button[type=submit]');
  await page.waitForSelector('text=Start an agent', { timeout: 30000 });
  await page.goto(`${origin}/#/device/device`);
  await page.waitForSelector('.codebox');
  const trust = (await page.locator('.codebox').innerText()).trim().split(/\s+/);
  runHome(['node', 'trust', trust[3], trust[4]]);
  runOther(['node', 'trust', trust[3], trust[4]]);
  await page.goto(`${origin}/#/`);
  if (await shellShown(page)) await goPlace(page, 'Agents');
  await settleHubRecord(page);

  const startAgent = async (name, proj) => {
    await page.goto(`${origin}/#/`);
    await page.getByRole('button', { name: 'Start an agent', exact: true }).locator('visible=true').first().click();
    const dialog = page.getByRole('dialog', { name: 'Start an agent' });
    await dialog.waitFor();
    await dialog.getByRole('radio', { name: new RegExp(name) }).click();
    await dialog.getByLabel('Working folder', { exact: true }).fill(proj);
    await dialog.getByRole('button', { name: 'Use this folder', exact: true }).click();
    await dialog.getByRole('radio', { name: 'Fake chat agent', exact: true }).click({ timeout: 60000 });
    await dialog.getByRole('button', { name: 'Start', exact: true }).click();
    await page.waitForURL(/#\/agent\//, { timeout: 90000 });
    return decodeURIComponent(new URL(page.url()).hash.slice('#/agent/'.length));
  };
  let said = 0;
  const answers = async (agent) => {
    said += 1;
    const word = `ping-${said}`;
    await page.goto(`${origin}/#/agent/${encodeURIComponent(agent)}`);
    const box = page.locator('form textarea');
    await box.waitFor({ timeout: 90000 });
    await box.fill(word);
    await page.getByRole('button', { name: 'Send', exact: true }).click();
    await page.waitForFunction((w) => (document.querySelector('[aria-label="Conversation"]')?.textContent ?? '').split(w).length > 2, word, { timeout: 90000 });
    return true;
  };
  const agentHome = await startAgent('drill-home', homeProj);
  const agentOther = await startAgent('drill-beta', otherProj);
  check(await answers(agentHome) && await answers(agentOther), 'a fake agent runs on each machine');
  const bothAnswer = async (when) => check(await answers(agentHome) && await answers(agentOther), `both agents answer ${when}`);

  // Machines' release line, its "Update everything", and the dialog until it ends (its words), or the hand-off to the other machines.
  const everything = async (v, end, name) => {
    await page.goto(`${origin}/#/machines`);
    await page.keyboard.press('Escape');
    const open = page.locator('[data-release-everything]');
    await until(`"Update everything" offered for ${v}`, async () => {
      if (await open.count() && ((await page.locator('.machines-release').textContent().catch(() => '')) ?? '').includes(v)) return true;
      await page.reload();
      await sleep(1000);
      await page.keyboard.press('Escape');
      return false;
    }, 90000, 1000);
    await open.click();
    const dialog = page.locator('[data-everything-dialog]');
    await dialog.waitFor();
    check((await dialog.innerText()).includes(`Update everything to Agora ${v}`), `the dialog offers ${v}`);
    if (shots) await page.screenshot({ path: join(shots, `${name}-before.png`) });
    await dialog.getByRole('button', { name: 'Update everything', exact: true }).click();
    const ended = await until(`the dialog ends (${end})`, async () => {
      if (await dialog.count() && (await dialog.innerText()).includes(end)) return 'everything';
      if (await page.locator('[data-everything-dialog]').count() === 0 && await page.getByRole('alertdialog').count()) {
        if ((await page.getByRole('alertdialog').innerText()).includes(end)) return 'machines';
      }
      return false;
    }, 600000, 1000);
    const box = ended === 'everything' ? dialog : page.getByRole('alertdialog');
    const text = (await box.innerText()).replace(/\s+/g, ' ');
    if (shots) await page.screenshot({ path: join(shots, `${name}-end.png`) });
    await box.getByRole('button', { name: 'Close', exact: true }).click();
    return text;
  };
  const programIs = (file, v) => version(file)[0] === v;

  if (nextOnly) {
    console.log(`NOTE: (a) is left out: no version lies between ${baseV} and ${newV}`);
  } else {
    step(`(a) ${badV}: the hub's machine puts it back, and the run stops there`);
    await addRelease(badV);
    const a = await everything(badV, 'Stopped here. Nothing after this step was changed.', 'a');
    check(a.includes(`${badV} did not start on the machine`), `the window says ${badV} was put back on the hub's machine`);
    check(programIs(program, baseV), `the hub's machine runs ${baseV} again`);
    check(hubVersionFile().includes(baseV), `your Agora was not restarted (${baseV})`);
    check(programIs(otherProgram, baseV), `the other machine was not asked (${baseV})`);
    await bothAnswer(`after (a)`);
  }

  step(`(b) ${newV} whose hub never starts: your Agora and its machine go back to ${baseV}`);
  if (process.platform === 'win32') writeFileSync(join(home, 'hubless.flag'), 'x'); // read by the hubless program, beside its `bin`
  await addRelease(newV);
  const b = await everything(newV, 'Stopped here. Nothing after this step was changed.', 'b');
  check(b.includes(`${newV} did not start, so your Agora went back to ${baseV}, and so did its machine.`), 'the window says your Agora and its machine went back');
  check(programIs(program, baseV), `the program of the hub's machine is ${baseV} again`);
  await until(`your Agora runs ${baseV} again`, () => hubVersionFile().includes(baseV), 120000);
  const failed = readFileSync(join(home, 'data', 'update-failed'), 'utf8');
  check(failed.split('\n').some((l) => l.trim() === `${newV} ${hublessSha}`), `the hub's machine records ${newV} (that program) as failed`);
  await until(`the hub's machine runs ${baseV} again`, () => readFileSync(join(home, 'run', 'node.version'), 'utf8').includes(baseV), 120000);
  check(programIs(otherProgram, baseV), `the other machine was not asked (${baseV})`);
  await bothAnswer(`after (b)`);

  step(`(c) the good ${newV}: the hub's machine, your Agora, then the other machine`);
  hub(['hub', 'releases', 'remove', newV]);
  publish(newV, NEW);
  await addRelease(newV);
  const c = await everything(newV, 'The machine runs its new version.', 'c');
  check(c.includes('The machine runs its new version.'), 'the other machine took it after your Agora');
  check(programIs(program, newV), `the hub's machine runs ${newV}`);
  check(hubVersionFile().includes(newV), `your Agora runs ${newV}`);
  check(programIs(otherProgram, newV), `the other machine runs ${newV}`);
  await bothAnswer(`after (c)`);
  console.log(`\nALL PASSED (${results.length} checks)`);
} catch (e) {
  console.error(e.message);
  process.exitCode = 1;
  // What each supervisor decided, and the end of each role's log: enough to see why a role did not come back.
  for (const h of homes) {
    for (const f of ['run/node.restarts', 'run/hub.restarts', 'run/node.version', 'run/hub.version', 'data/update-failed']) {
      if (existsSync(join(h, f))) console.error(`--- ${join(h, f)}\n${readFileSync(join(h, f), 'utf8')}`);
    }
    for (const f of ['logs/node.log', 'logs/hub.log']) {
      if (existsSync(join(h, f))) console.error(`--- ${join(h, f)} (end)\n${readFileSync(join(h, f), 'utf8').split('\n').slice(-40).join('\n')}`);
    }
  }
} finally {
  await cleanUp();
}

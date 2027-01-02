// Shared by the real-browser scripts: a throw-away hub and node on this machine, and a signed-in Chromium page.
// Needs `cargo build -p agora -p agora-fake-agent`, a built `apps/web/dist`, playwright-core (PW_DIR) and a Chromium (CHROME).
// `checkA11y` runs axe-core from PW_DIR too (`npm install --prefix "$PW_DIR" playwright-core@1.64.0 axe-core@4.14.1`, in one command:
// installing one alone removes the other); without it the checks say SKIP, unless AGORA_E2E_AXE=1 (ci.yml) makes that a failure.
// AGORA_TEST_BINARY, else AGORA_PERF_BIN, names another `agora` (a release build; the fake agent is taken from beside it). A script that
// passes no binary of its own reads them too (t-4305: e2e-team ran a stale target/debug/agora while AGORA_TEST_BINARY named a newer one).
// PERF_HEADED=1 opens Chromium as a window on the screen (GPU drawing at the display's own frame rate, not headless software frames),
// with no throttling of a window that is covered or in the background; the screen must be on and unlocked.
// E2E_ENGINE=webkit runs the page in Playwright's WebKit instead (the engine of the desktop app on macOS; WEBKIT names its executable,
// else Playwright's own from PLAYWRIGHT_BROWSERS_PATH). Scripts that use Chromium-only calls (CDP, clipboard permissions) may not.
//
// A hub on another machine instead (measurements over a real network, performance.md): set AGORA_REMOTE_ORIGIN
// (`https://host:port`, the window's address), AGORA_REMOTE_CA (that hub's `ca.pem`), AGORA_REMOTE_ENROLL (a node enrollment code
// from `agora hub code` there) and AGORA_REMOTE_LOGIN (a browser login code from `agora hub login` there). Only the node and the
// browser run here; nothing of that hub is stopped, started or removed (`stopHub` and `startHub` do nothing), and `addNode` is not
// offered (it needs a second enrollment code).
import './own-git.mjs';
import { chooseFrame, goPlace, shellShown } from './e2e-frame.mjs';
import { spawn, execFile, execFileSync } from 'node:child_process';
import { connect, createServer } from 'node:net';
import { closeSync, cpSync, existsSync, mkdtempSync, mkdirSync, openSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { devNull, tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { assertScratchHome, scratchHomeEnv } from './scratch-home.mjs';
import { launchWebKit } from './webkit-home.mjs';
import { guardInstalledAgentManifests } from './test-manifest-guard.mjs';
import { nameNetworkDeath } from './e2e-network.mjs';
import { tellTimeouts } from './e2e-timeout.mjs';

// macOS WebKit includes buttons in sequential keyboard navigation with Option+Tab.
export function tabKey() {
  return process.env.E2E_ENGINE === 'webkit' && process.platform === 'darwin' ? 'Alt+Tab' : 'Tab';
}

// Some scripts make their Git fixtures before startStack creates its scratch home. Module imports run before those script bodies:
// isolate Git here, once, so their first init/commit reads no personal config, signing choice, identity or template. A config-only
// template writes the fixture's identity and signing setting into each new repository (also clones), without hooks or sample files.
// A script may still deliberately choose settings afterward, e.g. e2e-start-clone selects OpenSSL for its local HTTPS stand-in.
const gitTemplateRoot = resolve(tmpdir());
const gitTemplate = mkdtempSync(join(gitTemplateRoot, 'agt-git-'));
// Git for Windows accepts the DOS null device, but rejects Node's extended \\.\nul device path as a config filename.
const gitNull = process.platform === 'win32' ? 'NUL' : devNull;
writeFileSync(join(gitTemplate, 'config'), '[user]\nname = t\nemail = t@x\n[commit]\ngpgSign = false\n');
for (const key of Object.keys(process.env)) {
  if (/^GIT_(?:CONFIG(?:_|$)|(?:AUTHOR|COMMITTER)_)/.test(key.toUpperCase())) delete process.env[key];
}
Object.assign(process.env, {
  GIT_CONFIG_GLOBAL: gitNull, GIT_CONFIG_SYSTEM: gitNull, GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_COUNT: '0',
  GIT_TEMPLATE_DIR: gitTemplate,
});
// A test's hub asks no real release host: ten minutes and more after its start it would hear of a newer version, and the notice about it
// can lie over a button a script presses. Nothing answers at this address. A value set outside stays; so does a script's own
// `--release-url`, which goes before the variable (e2e-node-update, e2e-update-everything).
process.env.AGORA_RELEASE_URL ??= 'http://127.0.0.1:9';
process.once('exit', () => {
  // Only the fresh directory made above, directly under the selected temp folder, is eligible for recursive cleanup.
  if (dirname(resolve(gitTemplate)) !== gitTemplateRoot) return;
  try { rmSync(gitTemplate, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }); } catch { /* best effort at exit */ }
});

// `fileURLToPath`, not `.pathname`: on Windows the latter is `/D:/...`, which `resolve` turns into `D:\D:\...`.
export const root = resolve(fileURLToPath(new URL('..', import.meta.url)));

// ADR-0158: only an agent's own processes speak on its mesh socket (`<home>/m/<agent>.sock`). With `startStack({ meshRelay: true })`
// the fake agent carries a test's connections from inside the agent's tree, on `<home>/r/<agent>.sock`: a test runs
// `agora mesh stdio --socket <that path>` as before (the bridge is the binary, which speaks the node's local sockets on every system).
// Resolves to the path once the fake agent listens there (the bridge gives up at once when nothing does), or throws after 15 s.
/**
 * A copy of the web build as the next version of it would be (e2e-hub-update-notice, e2e-update-notice-keys): every file under
 * `assets/` renamed (`index-AbC.js` to `index-AbC-next.js`), and every reference to one rewritten in index.html and the other text
 * files. A real build names each changed chunk by its content, and the window's chunks import the entry by name (t-6575), so renaming
 * the entry alone left the window's chunk asking for an entry the copy no longer has. Returns the entry's path before and after.
 */
export function nextBuild(web, dir) {
  cpSync(web, dir, { recursive: true });
  const html = readFileSync(join(web, 'index.html'), 'utf8');
  const entry = /\/assets\/index-[\w-]+\.js/.exec(html)?.[0];
  if (!entry) throw new Error('build the production web app first: dist/index.html names no entry');
  const assets = join(dir, 'assets');
  const names = readdirSync(assets).sort((a, b) => b.length - a.length);
  const next = (name) => name.replace(/(\.[^.]+)$/, '-next$1');
  for (const name of names) renameSync(join(assets, name), join(assets, next(name)));
  const text = (path) => /\.(html|js|css|json|webmanifest)$/.test(path);
  const walk = (d) => readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(join(d, e.name)) : [join(d, e.name)]));
  // One pass, longest names first, so no name is rewritten inside one already rewritten.
  const any = new RegExp(names.map((n) => n.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|'), 'g');
  for (const path of walk(dir).filter(text)) {
    const before = readFileSync(path, 'utf8');
    const after = before.replace(any, (name) => next(name));
    if (after !== before) writeFileSync(path, after);
  }
  return { entry, newer: entry.replace(/[^/]+$/, (name) => next(name)) };
}

export async function relaySocket(home, agent) {
  const path = join(home, 'r', `${agent}.sock`);
  for (let i = 0; i < 150; i++) {
    if (existsSync(path)) return path;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error(`no relay socket for ${agent} at ${path}: was the stack started with meshRelay?`);
}

// The explorer, the tab bar and the empty view each have a "Start an agent" button (#332), some only an icon with a label
// and not all of them shown at once; any visible one opens the same window.
// ADR-0086 step 2: confirms the owner's hub record card when it shows (within a few seconds of the window connecting), else puts it off.
export async function settleHubRecord(page, wait = 10000) {
  const card = page.getByRole('dialog', { name: "Confirm your Agora's address" });
  try { await card.waitFor({ timeout: wait }); } catch { return; }
  await card.getByRole('button', { name: 'Confirm', exact: true }).click();
  try { await card.waitFor({ state: 'detached', timeout: 15000 }); } catch {
    await card.getByRole('button', { name: 'Not now', exact: true }).click().catch(() => {});
    await card.waitFor({ state: 'detached', timeout: 5000 }).catch(() => {});
  }
}

export const openStart = async (page, name = 'Start an agent') => {
  const button = page.getByRole('button', { name, exact: true }).locator('visible=true').first();
  // Under the window shell, Start is in the Agents place (and on Home only before the first agent).
  await button.or(page.locator('nav.shell-bar')).first().waitFor();
  if (name === 'Start an agent' && !(await button.count()) && await shellShown(page)) await goPlace(page, 'Agents');
  await button.click();
};

// A port nobody listens on now. Each run takes its own (AGORA_TEST_PORT names one instead), so a run started right after another never
// finds that run's hub still on the port: it would answer the new run's node with another CA ("invalid peer certificate: BadSignature").
const freePort = () => new Promise((resolve, reject) => {
  const s = createServer();
  s.once('error', reject);
  s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => resolve(port)); });
});
const portFree = (port) => new Promise((resolve) => {
  const s = createServer();
  s.once('error', () => resolve(false));
  s.listen(port, '127.0.0.1', () => s.close(() => resolve(true)));
});
// Ends a child and waits until it has exited (SIGKILL after graceMs), so whatever it held (the hub's port, its files) is free after `close`.
// On POSIX, each managed child is spawned detached as its own process-group leader so we signal `-c.pid` and sweep any remaining members
// strictly while closing this still-running child (or right at the exit event we waited for), never for a child that ended earlier.
const detached = process.platform !== 'win32';
// t-16200: a CLI call through `run` slower than this is named, and its stack's work folder kept. One bound for every command: an
// `agent start` on WHITE took 6.8 s with nothing wrong (its node needs 6.1 s to its control socket there), and the stall that
// asked for this took about 85 s. 15 s keeps such stalls and leaves an ordinary slow start alone.
const SLOW_CALL_MS = 15000;
const ended = (c) => c.exitCode !== null || c.signalCode !== null || c.pid === undefined; // no pid: it never started
const killChild = (c, signal = 'SIGTERM') => {
  if (c.pid === undefined) return;
  if (detached) {
    try { process.kill(-c.pid, signal); return; } catch (e) { if (e.code === 'ESRCH') return; }
  }
  try { c.kill(signal); } catch { /* already gone */ }
};
const stopChild = (c, graceMs = 10000) => new Promise((resolve) => {
  if (ended(c)) { resolve(); return; }
  const hard = setTimeout(() => { killChild(c, 'SIGKILL'); resolve(); }, graceMs);
  c.once('exit', () => { clearTimeout(hard); killChild(c, 'SIGKILL'); resolve(); });
  killChild(c, 'SIGTERM');
});

// What a page said and did not get, for a script that reports a page with a part missing (a walk on AERO, 2027-01-02: one file that did not
// come, 31 rows red, and nothing said which). At most 20 lines are kept for a page; an address is told without its query, which can hold a token.
const troubles = new WeakMap();
const noteTrouble = (page) => {
  if (troubles.has(page)) return;
  const lines = [];
  troubles.set(page, lines);
  const bare = (text) => text.replace(/((?:https?|wss?):\/\/[^\s?#]+)[?#]\S*/g, '$1');
  const tell = (line) => { lines.push(`${new Date().toISOString().slice(11, 23)} ${bare(line).slice(0, 300)}`); if (lines.length > 20) lines.shift(); };
  page.on('requestfailed', (r) => tell(`request failed: ${r.method()} ${r.url()} ${r.failure()?.errorText ?? ''}`));
  page.on('response', (r) => { if (r.status() >= 400) tell(`answer ${r.status()}: ${r.request().method()} ${r.url()}`); });
  page.on('console', (m) => { if (m.type() === 'error') tell(`console: ${m.text()}`); });
};
/** The page's lines since the last call. */
export const takeTroubles = (page) => troubles.get(page)?.splice(0) ?? [];

/** Presses the button in the place of a part that did not come until the part is there. An engine that keeps the failed load (WebKit) needs
 *  the second press: the button then reloads the window (apps/web/src/components/UpdatedNotice.tsx, t-19463). */
export async function bringPart(note, part) {
  for (let press = 1; ; press += 1) {
    await note.getByRole('button').click();
    try { await part.waitFor({ timeout: press < 3 ? 8000 : 30000 }); return press; } catch (e) { if (press === 3) throw e; }
  }
}

// The page's errors into `errors`. WebKit reports a fetch that a navigation cancelled (the sign-in's reload, a goto) as a page error, "Fetch API
// cannot load <url> due to access control checks", although the window caught the rejection, and Playwright gives no `requestfailed`
// for it. Such an error within two seconds of the page's own navigation is not an error of the page (t-10821); any other page error,
// and this message with no navigation near it, still is.
export function collectPageErrors(page, errors, webkit = process.env.E2E_ENGINE === 'webkit') {
  let navigatedAt = 0;
  noteTrouble(page);
  page.on('request', (r) => { if (r.isNavigationRequest()) navigatedAt = Date.now(); });
  page.on('framenavigated', (f) => { if (f === page.mainFrame()) navigatedAt = Date.now(); });
  page.on('pageerror', (e) => {
    const cancelledByNavigation = webkit && /^Fetch API cannot load \S+ due to access control checks\.?$/.test((e.stack ?? '').split('\n')[0])
      && Date.now() - navigatedAt < 2000;
    if (!cancelledByNavigation) errors.push(e.message);
  });
}

// E2E_TUNNEL=1: the window's page comes through the desktop app's own tunnel (`crates/agora-desktop-tunnel`), so that what the tunnel
// refuses is seen without the app (t-13191: from 0.3.88 on it refused a plugin frame's script, and no check in a browser could notice).
// Build it first: cargo build -p agora-desktop-tunnel --example mirror_harness
async function openTunnel(bin, port, hubDir, children) {
  const exe = join(dirname(bin), 'examples', `mirror_harness${process.platform === 'win32' ? '.exe' : ''}`);
  const tunnel = spawn(exe, [`localhost:${port}`, join(hubDir, 'ca.pem')], { detached, stdio: ['pipe', 'pipe', 'inherit'] });
  children.push(tunnel);
  const line = await new Promise((resolve, reject) => {
    let said = '';
    const late = setTimeout(() => reject(new Error(`${exe} did not say its port in 20 s`)), 20000);
    tunnel.once('error', (e) => { clearTimeout(late); reject(new Error(`${exe}: ${e.code ?? e.message} (cargo build -p agora-desktop-tunnel --example mirror_harness)`)); });
    tunnel.once('exit', (code) => { clearTimeout(late); reject(new Error(`${exe} exited (${code}) before it said its port`)); });
    tunnel.stdout.on('data', (d) => { said += d; if (said.includes('\n')) { clearTimeout(late); resolve(said.split('\n')[0].trim()); } });
  });
  if (!/^TUNNEL \d+$/.test(line)) throw new Error(`${exe} said: ${line}`);
  console.log(`through the desktop tunnel, port ${line.slice(7)}`);
  return `http://127.0.0.1:${line.slice(7)}`;
}

// The three seconds a node had before a script went on, in which it also reaches the hub, and then until it answers a command: a debug
// build on a busy machine opens its control socket after more than three, and the script's first command was refused (t-19118).
const NODE_ANSWERS_MS = 60000;
async function nodeAnswers(bin, env, child) {
  const end = Date.now() + NODE_ANSWERS_MS;
  await new Promise((resolve) => setTimeout(resolve, 3000));
  for (;;) {
    if (child.exitCode !== null || child.signalCode !== null) throw new Error(`a node ended (${child.exitCode ?? child.signalCode}) before it answered`);
    // One that takes the connection and says nothing is asked again after ten seconds.
    const said = await new Promise((resolve) => execFile(bin, ['agent', 'list'], { env, timeout: 10000 }, (e, _out, err) => resolve(e ? String(err || e) : '')));
    if (!said) return;
    if (Date.now() > end) throw new Error(`a node did not answer within ${NODE_ANSWERS_MS / 1000} s: ${said}`);
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
}

export async function startStack({ viewport = { width: 1440, height: 900 }, scale = 1, hostname, binary, web = join(root, 'apps/web/dist'), projects = [], shellLaunch = ['sh'], shellManifest = '', manifests = {}, nodePolicy, groupBy = 'machine', meshRelay = false, fresh = false, nodeEnv = {}, logDir, beforeLoad, atSignIn, localAlias = false, nodeRelay, browserRelay } = {}) {
  const bin = binary ?? process.env.AGORA_TEST_BINARY ?? process.env.AGORA_PERF_BIN ?? join(root, 'target/debug/agora');
  // The manifest names a file the node checks for, so it needs the `.exe` that Windows process creation would add.
  const fake = join(dirname(bin), `agora-fake-agent${process.platform === 'win32' ? '.exe' : ''}`);
  const remote = process.env.AGORA_REMOTE_ORIGIN
    ? { origin: process.env.AGORA_REMOTE_ORIGIN.replace(/\/$/, ''), ca: process.env.AGORA_REMOTE_CA, enroll: process.env.AGORA_REMOTE_ENROLL, login: process.env.AGORA_REMOTE_LOGIN }
    : null;
  if (remote && !(remote.ca && remote.enroll && remote.login)) throw new Error('AGORA_REMOTE_ORIGIN needs AGORA_REMOTE_CA, AGORA_REMOTE_ENROLL and AGORA_REMOTE_LOGIN');
  const pw = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('playwright-core');
  const webkit = process.env.E2E_ENGINE === 'webkit';
  const headed = process.env.PERF_HEADED === '1';
  const exe = process.env.CHROME ?? `${process.env.HOME}/.cache/ms-playwright/chromium-1248/chrome-linux64/chrome`;
  const port = remote ? 0 : process.env.AGORA_TEST_PORT ? Number(process.env.AGORA_TEST_PORT) : await freePort();
  // A port named by hand may still be held by an earlier run's hub that is shutting down: wait for it, or say so.
  if (!remote && process.env.AGORA_TEST_PORT) {
    const end = Date.now() + 30000;
    while (!(await portFree(port))) {
      if (Date.now() > end) throw new Error(`port ${port} (AGORA_TEST_PORT) is in use: an earlier run's hub still running?`);
      await new Promise((r) => setTimeout(r, 250));
    }
  }
  // The device QR is hidden on localhost. Use a reserved test name only inside Chromium, keeping the hub on loopback.
  if (localAlias && (remote || webkit)) throw new Error('localAlias requires a local Chromium stack');
  const aliasArgs = localAlias ? ['--host-resolver-rules=MAP rc.test 127.0.0.1', '--no-proxy-server'] : [];
  if (browserRelay && remote) throw new Error('local relay only');
  const previewPort = browserRelay ? await freePort() : undefined;
  if (browserRelay) {
    const [main, preview] = await browserRelay(port, previewPort);
    aliasArgs.push(`--host-resolver-rules=MAP localhost:${port} 127.0.0.1:${main}, MAP localhost:${previewPort} 127.0.0.1:${preview}`, '--no-proxy-server');
  }
  let origin = remote ? remote.origin : `https://${localAlias ? 'rc.test' : 'localhost'}:${port}`;
  const work = mkdtempSync(join(tmpdir(), 'agt-')); // short: Unix socket paths are limited to about 100 bytes
  const home = join(work, 'h');
  const hubDir = join(work, 'hub');
  const proj = join(work, 'proj');
  // t-10891: the node and its agents get a user home of their own, never the person's (whose ~/.claude a Windows run once showed).
  const userHome = join(work, 'u');
  const env = { ...process.env, ...scratchHomeEnv(userHome), ...(hostname ? { HOSTNAME: hostname } : {}), AGORA_HOME: home, AGORA_LANG: 'en', GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
  assertScratchHome(env, userHome);
  // t-16200: one `agora agent prompt` on WHITE once took about 85 s and the home that could say why was gone. A CLI call slower
  // than SLOW_CALL_MS prints one line (its command words only, never the text, a code or a token; how long; when), and `close`
  // then keeps the work folder, with every process's output in <work>/logs when there is no `logDir`. No call fails for it.
  const slowCalls = [];
  const logFds = []; // closed once the children are stopped: on Windows an open file keeps the work folder from being removed
  const timedRun = (args, runEnv) => {
    const began = Date.now();
    try {
      return execFileSync(bin, args, { env: runEnv }).toString();
    } finally {
      const ms = Date.now() - began;
      if (ms > SLOW_CALL_MS) {
        const words = [];
        for (const a of args) { if (words.length === 2 || !/^[a-z][a-z-]*$/.test(a)) break; words.push(a); }
        slowCalls.push(ms);
        console.log(`slow CLI call: agora ${words.join(' ')} took ${ms} ms, started ${new Date(began).toISOString()}`);
      }
    }
  };
  const run = (args) => timedRun(args, env);
  // `logDir`: the hub's and the first node's output go to <logDir>/{hub,node}.log (appended), and each `addNode` node's to
  // <logDir>/node-<id>.log, for a script that reads them afterwards.
  const output = (name) => {
    const dir = logDir ?? join(work, 'logs');
    mkdirSync(dir, { recursive: true });
    const fd = openSync(join(dir, `${name}.log`), 'a');
    logFds.push(fd);
    return ['ignore', fd, fd];
  };
  const children = [];
  // A script stopped with Ctrl-C, SIGTERM, process.exit or an uncaught error must not leave its hub, node, agents or temp folder behind.
  let browser;
  let closing;
  const onExit = () => {
    // Only children still running now (never one that ended earlier, whose pid/group number may be reused).
    for (const c of [...children].reverse()) {
      if (!ended(c)) killChild(c, 'SIGTERM');
    }
  };
  const close = (graceMs = 10000) => {
    if (closing) return closing;
    closing = (async () => {
      process.off('SIGINT', onSignal);
      process.off('SIGTERM', onSignal);
      await browser?.close().catch(() => {});
      for (const c of [...children].reverse()) await stopChild(c, graceMs);
      process.off('exit', onExit);
      for (const fd of logFds.splice(0)) { try { closeSync(fd); } catch { /* closed already */ } }
      if (slowCalls.length) {
        console.log(`kept ${work} for ${slowCalls.length} slow CLI call(s); output in ${logDir ?? join(work, 'logs')}`);
        return;
      }
      // On Windows a process that was just killed still holds its files for a moment.
      try { rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 }); } catch (e) { console.log(`left ${work}: ${e.code}`); }
    })();
    return closing;
  };
  const onSignal = (signal) => {
    const code = signal === 'SIGTERM' ? 143 : 130;
    void close(4000).finally(() => process.exit(code));
  };
  process.once('SIGINT', onSignal);
  process.once('SIGTERM', onSignal);
  process.once('exit', onExit);
  try {
    mkdirSync(join(home, 'manifests'), { recursive: true });
    // `meshRelay`: the Shell kind is the fake agent, which says `up` and waits, and relays each connection to its relay socket
    // (`relaySocket`) to its mesh socket, which the node names in the MCP file it passes by `--mcp-config` (kept in the node's own folder,
    // never in the project).
    const upScript = join(work, 'up.toml');
    if (meshRelay) writeFileSync(upScript, '[[frame]]\ntext = "up\\n"\ndelay_ms = 600000\n');
    const shellArgv = meshRelay ? [fake, '--script', upScript, '--relay'] : shellLaunch;
    const shellMcp = meshRelay ? '[mcp]\nmethod = "cli_flag"\npath = ".agora-mcp.json"\nformat = "json"\nflag = ["--mcp-config", "{config_file}"]\n' : '';
    // `shellManifest`: more of the Shell kind's manifest, such as a `[hooks]` table, which gives its runs a report token (e2e-open-url).
    writeFileSync(join(home, 'manifests/shell.toml'), `kind = "shell"\ndisplay_name = "Shell"\nversion = "1"\nmin_engine = 1\n[process]\nlaunch = ${JSON.stringify(shellArgv)}\n${shellMcp}${shellManifest}`);
    // `manifests`: more kinds for the node, by file name and text (e2e-image-paste: a terminal kind that takes a pasted image's path).
    for (const [name, text] of Object.entries(manifests)) writeFileSync(join(home, 'manifests', name), text);
    guardInstalledAgentManifests(work, join(home, 'manifests'));
    if (nodePolicy) {
      mkdirSync(join(home, 'data'), { recursive: true });
      writeFileSync(join(home, 'data/policy'), nodePolicy);
    }
    writeFileSync(join(home, 'manifests/fake.toml'), `kind = "fake-adapter"\ndisplay_name = "Fake chat agent"\nversion = "1"\nmin_engine = 1\n[adapter]\ncommand = [${JSON.stringify(fake)}, "--adapter"${meshRelay ? ', "--relay-session"' : ''}]\n`);
    mkdirSync(proj);
    for (const a of [['init', '-q', '-b', 'main'], ['commit', '-q', '--allow-empty', '-m', 'init']]) execFileSync('git', ['-C', proj, ...a], { env });
    // The hub can be stopped and started again on the same data and port (outage scripts); `close` stops whichever runs.
    // `web` is given to the hub as `--web DIR`, and the hub serves such a folder raw (no stored gzip, crates/agora-hub/src/web.rs): about
    // 3.5 MB where the embedded window sends 1.08 MB. Bytes or load times measured here are not the product's; for those pass `web: ''`
    // with a binary whose window is embedded (2026-12-23: 35 s against 9.3 s for a first load at 1 Mbit).
    let hub;
    const startHub = remote ? () => {} : (assets = web) => { hub = spawn(bin, ['hub', 'run', '--listen', `127.0.0.1:${port}`, '--hub-dir', hubDir, ...(browserRelay ? ['--preview-ports', `${previewPort}-${previewPort}`] : []), ...(assets ? ['--web', assets] : [])], { env, detached, stdio: output('hub') }); children.push(hub); };
    const stopHub = remote ? async () => {} : () => new Promise(resolve => { if (hub.exitCode !== null || hub.signalCode !== null) { resolve(); return; } hub.once('exit', () => resolve()); hub.kill('SIGKILL'); });
    startHub();
    // Wait until the hub accepts connections (a slow runner needs more than a fixed pause), then give it a moment to write its files.
    if (!remote) await new Promise((resolve, reject) => {
      const end = Date.now() + 60000;
      const ask = () => {
        const s = connect(port, '127.0.0.1');
        s.once('connect', () => { s.destroy(); if (ended(hub)) reject(new Error(`the hub on port ${port} exited (${hub.exitCode ?? hub.signalCode}); something else listens there`)); else resolve(); });
        s.once('error', () => {
          s.destroy();
          // This run's hub ended (its port taken after all?): never go on with whatever else answers there.
          if (ended(hub)) reject(new Error(`the hub on port ${port} exited (${hub.exitCode ?? hub.signalCode}) before it listened`));
          else if (Date.now() > end) reject(new Error('the hub did not start listening'));
          else setTimeout(ask, 200);
        });
      };
      ask();
    });
    if (!remote) await new Promise((r) => setTimeout(r, 1000));
    // A hub that lost the port to another process exits within that moment: what answered was not this run's hub.
    if (!remote && ended(hub)) throw new Error(`the hub on port ${port} exited (${hub.exitCode ?? hub.signalCode}); something else listens there`);
    if (process.env.E2E_TUNNEL === '1') origin = await openTunnel(bin, port, hubDir, children);
    if (remote) {
      run(['node', 'enroll', '--hub', remote.origin.replace(/^https:/, 'wss:'), '--ca', remote.ca, '--code', remote.enroll, '--id', process.env.AGORA_REMOTE_NODE_ID ?? 'laptop']);
    } else {
      const code = run(['hub', 'code', '--hub-dir', hubDir]).match(/[A-Z0-9]{4}-[A-Z0-9]{4}/)[0];
      // Performance fixtures can put a loopback link on the node side alone. The browser still uses the hub's port.
      const nodePort = nodeRelay ? await nodeRelay(port) : port;
      run(['node', 'enroll', '--hub', `wss://localhost:${nodePort}`, '--ca', join(hubDir, 'ca.pem'), '--code', code, '--id', 'laptop']);
    }
    // `nodeEnv`: variables for the node alone, such as a HOME of the script's own whose files the node's readers find (e2e-terminal-chat).
    // A HOME of the script's own takes its Windows twins (USERPROFILE, HOMEDRIVE, HOMEPATH) with it, unless the script names them.
    const nodeVars = nodeEnv.HOME && !nodeEnv.USERPROFILE ? { ...scratchHomeEnv(nodeEnv.HOME), ...nodeEnv } : nodeEnv;
    const node = spawn(bin, ['node', 'run', '--project', proj, ...projects.flatMap(path => ['--project', path])], { env: { ...env, ...nodeVars }, detached, stdio: output('node') });
    children.push(node);
    await nodeAnswers(bin, { ...env, ...nodeVars }, node);
    browser = webkit
      ? await launchWebKit(pw)
      : await pw.chromium.launch({ executablePath: exe, args: ['--no-sandbox', ...aliasArgs, ...(headed ? ['--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', '--disable-background-timer-throttling'] : [])], headless: !headed,
        // AGORA_SCROLLBARS=1: classic scrollbars that take room, as a desktop browser draws them (headless hides them by default).
        ...(process.env.AGORA_SCROLLBARS ? { ignoreDefaultArgs: ['--hide-scrollbars'] } : {}) });
    await nameNetworkDeath(browser);
    const context = await browser.newContext({ ignoreHTTPSErrors: true, viewport, deviceScaleFactor: scale });
    // The left list opens grouped by project (t-2306). These scripts look for machines, so their window starts grouped by machine
    // unless a script asks for another grouping (`groupBy: 'project'`); a choice the page saves later is kept.
    // `fresh` (e2e-first-load): a new person's window, with nothing stored but the sign-in: no grouping, no frame, no place.
    if (!fresh) {
      await context.addInitScript((by) => {
        try { if (localStorage.getItem('agora.fleet.group') === null) localStorage.setItem('agora.fleet.group', by); } catch { /* the default then */ }
      }, groupBy);
      // Open the shell on Agents (scripts/e2e-frame.mjs).
      await chooseFrame(context);
    }
    const page = await context.newPage();
    tellTimeouts(page);
    const errors = [];
    collectPageErrors(page, errors, webkit);
    page.on('console', m => { if (m.type() === 'error') console.log(m.text()); });
    // Requests that failed while signing in: a login that never shows the window says which (t-3523, a WebKit run in CI stalled here once).
    const failed = [];
    const onFailed = (r) => failed.push(`${r.method()} ${r.url().replace(origin, '')}: ${r.failure()?.errorText}`);
    page.on('requestfailed', onFailed);
    // The sign-in request itself (POST /api/session) and its answer: a stall after it (CI's WebKit, follow-ups) then says whether the
    // request left, what the hub answered and with which error, not only that the window never came.
    const session = { sent: 0, status: 'no answer', answer: '' };
    const isSession = (r) => r.method() === 'POST' && r.url().endsWith('/api/session');
    const onRequest = (r) => { if (isSession(r)) session.sent += 1; };
    const onResponse = (r) => {
      if (!isSession(r.request())) return;
      session.status = String(r.status());
      if (!r.ok()) r.text().then((t) => { session.answer = t.slice(0, 200); }, () => {});
    };
    page.on('request', onRequest);
    page.on('response', onResponse);
    // `beforeLoad(page)`: a route on one of the window's files. The hub gives those as never changing, and WebKit does not ask again on a reload.
    if (beforeLoad) await beforeLoad(page);
    await page.goto(`${origin}/`);
    // `atSignIn(page)` (e2e-first-load): checks of the sign-in screen as the page first draws it, before the code is typed.
    if (atSignIn) await atSignIn(page);
    const loginCode = remote ? remote.login : run(['hub', 'login', '--hub-dir', hubDir]).match(/app: (\S+) \(/)[1];
    // What the code field holds as it is submitted, and whether the form's submit event fired. CI's WebKit twice read the field back
    // empty right after the fill and then submitted nothing (POST /api/session sent 0x, t-4513): a render after the fill took the value.
    // So the code is filled again until the field holds it a moment after the fill, and a refill is said, so a cause can still be read.
    let typed = '';
    let fills = 0;
    while (fills < 20 && typed !== loginCode) {
      if (fills > 0) await page.waitForTimeout(250);
      await page.fill('input', loginCode);
      fills += 1;
      await page.waitForTimeout(100);
      typed = await page.inputValue('input').catch((x) => `(unreadable: ${x.message.split('\n')[0]})`);
    }
    if (fills > 1) console.log(`signing in: the code field lost the code ${fills - 1}x after it was filled (${typed === loginCode ? 'it holds it now' : 'still empty'})`);
    await page.evaluate(() => { window.__agoraSubmits = 0; document.addEventListener('submit', () => { window.__agoraSubmits += 1; }, true); });
    await page.click('button[type=submit]');
    const signedIn = Date.now();
    try {
      await page.waitForSelector('text=Start an agent', { timeout: 10000 });
    } catch (e) {
      // Say what the page showed and whether the hub and node still run, not only the timeout.
      // A stalled WebKit page cannot answer evaluate either. Bound the diagnostic on the runner's clock.
      const state = await Promise.race([
        page.evaluate(() => ({ shown: document.body?.innerText ?? '', submits: window.__agoraSubmits }))
          .catch(() => ({ shown: '(page changed)', submits: 'unknown' })),
        new Promise(resolve => setTimeout(() => resolve(null), 1000).unref()),
      ]);
      const hint = webkit && process.platform === 'darwin' && session.status === 200
        ? ' (WebKit on macOS may be waiting for Keychain access)' : '';
      const { shown, submits } = state ?? { shown: 'page unresponsive' + hint, submits: 'unknown' };
      const alive = (c) => (!c ? 'remote' : ended(c) ? `exited ${c.exitCode ?? c.signalCode}` : 'running');
      throw new Error(`signing in: no "Start an agent" ${Date.now() - signedIn} ms after submitting: ${e.message.split('\n')[0]}; at ${page.url().replace(origin, '')}; hub ${alive(hub)}, node ${alive(node)}; code field matched: ${typed === loginCode}; submit events: ${submits}; POST /api/session sent ${session.sent}x, answered ${session.status}${session.answer ? ` ${JSON.stringify(session.answer)}` : ''}; failed requests: ${failed.join('; ') || 'none'}; page: ${shown.replace(/\s+/g, ' ').slice(0, 600)}`);
    }
    page.off('requestfailed', onFailed);
    page.off('request', onRequest);
    page.off('response', onResponse);
    // This device's trust code is in its "Devices and trust" section: the old frame's page, or the shell's Settings place, which an
    // old address opens on that section (and then the window goes back to Agents, where the shell starts a test).
    // A `fresh` window skips it (it answers nothing, and the visit would leave a place stored): it stays where the sign-in left it.
    // `trust` is kept for `addNode` (a second machine trusts this browser too).
    let trust = [];
    if (!fresh) {
      await page.goto(`${origin}/#/device/device`);
      await page.waitForSelector('.codebox');
      trust = (await page.locator('.codebox').innerText()).trim().split(/\s+/);
      run(['node', 'trust', trust[3], trust[4]]);
      await page.goto(`${origin}/#/`);
      if (await shellShown(page)) await goPlace(page, 'Agents');
    }
    // ADR-0086 step 2: the owner's window asks to confirm the hub's address (a card with the dialog role, floating over the window)
    // once the hub has a draft. Confirm it as an owner would, so the card never comes back (a reload included); if it cannot be
    // confirmed here, put it off for the session.
    await settleHubRecord(page);
    // The start window is a modal dialog (#332): the folder is filled in from the project, the agent is a radio chip.
    const start = async (label) => {
      // A failure names the step and what the window showed, not only the timeout.
      const step = async (what, work) => {
        try { return await work(); } catch (e) {
          const shown = await page.getByRole('dialog').first().innerText({ timeout: 1000 }).catch(() => '(no window)');
          throw new Error(`start ${label}: ${what}: ${e.message.split('\n')[0]}; window: ${shown.replace(/\s+/g, ' ')}`);
        }
      };
      const dialog = page.getByRole('dialog');
      // From Home: an agent's full-size view has no start button.
      await step('open the window', async () => { await page.goto(`${origin}/#/`); await openStart(page); await dialog.waitFor(); });
      // The folder field is filled in only if the node's project was in the view when the window opened; on a slow machine
      // it arrives later and shows under "Known folders" instead, where one click chooses it.
      await step('find the folder', async () => {
        await page.waitForFunction(() => !!document.querySelector('[role=dialog] input:not([type])')?.value || !!document.querySelector('[role=dialog] li button'), null, { timeout: 60000 });
        if (await dialog.locator('input:not([type])').inputValue()) await dialog.getByRole('button', { name: 'Use this folder', exact: true }).click();
        else await dialog.locator('li button').first().click();
      });
      // Inspecting the folder and starting run git and processes on the node: tens of seconds on a loaded Windows machine.
      await step('choose the folder', () => page.waitForFunction(() => !!document.querySelector('[role=dialog] [role=alert]') || [...document.querySelectorAll('[role=dialog] button')].some(b => b.textContent === 'Start'), null, { timeout: 60000 }));
      if (await dialog.locator('[role=alert]').count()) throw new Error(`start ${label}: ${await dialog.locator('[role=alert]').innerText()}`);
      await step('pick the agent', () => dialog.getByRole('radio', { name: label, exact: true }).click());
      await dialog.getByRole('button', { name: 'Start', exact: true }).click();
      // Closes on success; a refusal stays open with an alert, which is reported instead of a bare timeout.
      await step('start', () => page.waitForFunction(() => !document.querySelector('[role=dialog]') || !!document.querySelector('[role=dialog] [role=alert]'), null, { timeout: 90000 }));
      if (await dialog.locator('[role=alert]').count()) throw new Error(`start ${label}: ${await dialog.locator('[role=alert]').innerText()}`);
      // The window opens the new agent in a tab of its own (#332); the caller continues there.
      await step('open the agent', () => page.waitForURL(/#\/agent\//, { timeout: 15000 }));
    };
    // A separately enrolled node, with its own home, policy, processes and cloned project folder. `policy` is its node policy's text,
    // written before it starts; `restart` stops its process and starts it again on the same home (`stop` only ends it), running
    // `between` (if given) while it is stopped. `nodeEnv`: variables for this node alone, as startStack's are for the first one.
    const addNode = async ({ id, project, hostname: host, projects: extraProjects = [], policy, nodeEnv: ownVars = {} }) => {
      if (remote) throw new Error('addNode needs the hub on this machine');
      const nodeHome = join(work, `node-${id}`);
      mkdirSync(nodeHome);
      cpSync(join(home, 'manifests'), join(nodeHome, 'manifests'), { recursive: true });
      if (policy) {
        mkdirSync(join(nodeHome, 'data'), { recursive: true });
        writeFileSync(join(nodeHome, 'data/policy'), policy);
      }
      const nodeEnv = { ...env, AGORA_HOME: nodeHome, ...(host ? { HOSTNAME: host } : {}), ...ownVars };
      const nodeRun = args => timedRun(args, nodeEnv);
      const enrollment = run(['hub', 'code', '--hub-dir', hubDir]).match(/[A-Z0-9]{4}-[A-Z0-9]{4}/)[0];
      nodeRun(['node', 'enroll', '--hub', `wss://localhost:${port}`, '--ca', join(hubDir, 'ca.pem'), '--code', enrollment, '--id', id]);
      let child;
      const launch = () => {
        child = spawn(bin, ['node', 'run', '--project', project, ...extraProjects.flatMap(path => ['--project', path])], { env: nodeEnv, detached, stdio: output(`node-${id}`) });
        children.push(child);
      };
      launch();
      await nodeAnswers(bin, nodeEnv, child);
      nodeRun(['node', 'trust', trust[3], trust[4]]);
      const restart = async (between) => {
        await stopChild(child);
        await between?.();
        launch();
        await nodeAnswers(bin, nodeEnv, child);
      };
      const startStandby = () => {
        children.push(spawn(bin, ['hub', 'standby', 'run'], { env: nodeEnv, detached, stdio: output(`standby-${id}`) }));
      };
      return { run: nodeRun, startStandby, env: nodeEnv, home: nodeHome, signal: (signal) => child.kill(signal), stop: () => child.kill(), restart };
    };
    return { hubPid: hub?.pid, nodePid: node.pid, page, run, start, addNode, errors, close, env, bin, origin, port, work, proj, home, hubDir, userHome, stopHub, startHub, trust };
  } catch (e) {
    await close();
    throw e;
  }
}

// Accessibility (t-10983): axe-core checks one part of the page against WCAG 2.2 A and AA, in the theme it shows or in each of `themes`.
// axe-core is installed beside playwright-core in PW_DIR (pinned in ci.yml), never in apps/web: it is not part of the window. Where it is
// missing, the check says SKIP, unless AGORA_E2E_AXE=1 (CI) asks for it. Injected through the debugging protocol, which the hub's content
// security policy does not cover. `include` and `exclude` are CSS selectors; a terminal's canvas and rows are never checked (xterm's).
const AXE_TAGS = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];
let axeSource;
export async function checkA11y(page, { include, exclude = [], label = include, themes } = {}) {
  if (axeSource === undefined) {
    try { axeSource = createRequire(join(process.env.PW_DIR ?? '.', 'x.js'))('axe-core').source; } catch { axeSource = null; }
  }
  if (!axeSource) {
    if (process.env.AGORA_E2E_AXE === '1') throw new Error('axe-core is not installed in PW_DIR (AGORA_E2E_AXE=1)');
    console.log(`SKIP axe: ${label} (axe-core is not in PW_DIR)`);
    return;
  }
  const one = async (theme) => {
    if (theme) {
      await page.emulateMedia({ colorScheme: theme });
      await page.waitForFunction((t) => document.documentElement.dataset.theme === t, theme);
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
    }
    if (!(await page.evaluate(() => typeof window.axe === 'object'))) await page.evaluate(axeSource);
    const result = await page.evaluate(async ({ include, exclude, tags }) => {
      const r = await window.axe.run({ include: [include], exclude: [...exclude, '.xterm-screen', '.xterm-helpers'].map((s) => [s]) },
        { runOnly: { type: 'tag', values: tags }, resultTypes: ['violations', 'incomplete'] });
      const brief = (list) => list.map((v) => ({ id: v.id, impact: v.impact, help: v.help,
        nodes: v.nodes.slice(0, 6).map((n) => `${n.target.join(' ')} :: ${(n.failureSummary ?? n.any?.[0]?.message ?? '').replace(/\s+/g, ' ').slice(0, 220)}`) }));
      return { violations: brief(r.violations), incomplete: brief(r.incomplete) };
    }, { include, exclude, tags: AXE_TAGS });
    const where = `${label}${theme ? ` (${theme})` : ''}`;
    if (result.incomplete.length) console.log(`note axe: ${where}: ${result.incomplete.length} to check by hand:\n${result.incomplete.map((v) => `- ${v.id}: ${v.help}\n    ${v.nodes.join('\n    ')}`).join('\n')}`);
    if (result.violations.length) {
      throw new Error(`axe: ${where}: ${result.violations.length} violation(s):\n${result.violations.map((v) => `- ${v.id} (${v.impact}): ${v.help}\n    ${v.nodes.join('\n    ')}`).join('\n')}`);
    }
    console.log(`ok   axe: ${where}: no WCAG 2.2 A/AA violations`);
  };
  // The scheme the page had before, given back after the themes are walked.
  const before = themes ? await page.evaluate(() => (matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light')) : undefined;
  for (const theme of themes ?? [undefined]) await one(theme);
  if (before) await page.emulateMedia({ colorScheme: before });
}

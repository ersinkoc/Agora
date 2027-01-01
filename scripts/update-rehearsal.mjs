// The rehearsal of an update, run before a release is published: from versions people run to the candidate, with agents at work.
// Linux: everything runs in a sandbox (bubblewrap) with its own processes, network and home: no installed service, no person's home, no
// real agent, account or hub is seen. Nothing is started outside it, and it takes all it started with it when it ends.
// macOS has no such sandbox. There every Agora program runs under a Seatbelt profile (`fence`): no launchctl, no `security`, no `open`,
// no clipboard, nothing written to ~/Library, /Applications or this repository, ~/.agora not even read, no network but this machine.
// Its home is a scratch folder, and at the end the processes whose command names that folder are ended, by their numbers.
// Windows has neither. There each machine gets a home, a user folder and a port of its own by its environment, the update is done as a
// person does it (`agora update`, `agora down`, `agora`), and the person's own Agora processes must be the same after the run as before.
//
//   cargo build -p agora-fake-agent
//   PW_DIR=<dir with node_modules/playwright-core> CHROME=<chromium> \
//     node scripts/update-rehearsal.mjs --from 0.3.96 --from 0.3.97 --to 0.3.98 [--events 1000000] [--copied-program] [--keep]
//   --from, --to   a published version (downloaded with `gh`, its checksum and the release key's signature verified) or the path of a
//                  program built here. Each --from is a run of its own; the runs go side by side.
//   --events N     a hub with much data: N events of one machine that is away are put into the stopped hub's database first
//   --copied-program  the second machine's service runs a copy of the program (docs/guides/install.md), replaced beside
//                  `agora update`; see "What it does not show"
//   --mixed HUB,NODE  machines that stay on different versions (each a version or a program, as above): desk's hub and node are HUB,
//                  lin's node is NODE, and nothing is updated; --to is what `agora update --check` finds. It may stand without --from
//   --flow         signed flows stand across the update instead of the usual checks (`flowAcross` below): on the shared board and on
//                  one machine's own board, a card in an agent's hand, one at its reviewer, one waiting for the person and one given back
//                  to the flow. While lin is older: one card's Stop, a flow with several cards, one with a check, a Return with
//                  words. Both new: a reviewer's no, a Return with words. And the way back with several cards in hand
//   --keep         keeps the scratch folders (they are kept after a failure too)
// AGORA_FAKE_AGENT names another fake agent (default target/debug/agora-fake-agent). Exit 1 when one check is false.
//
// What differs between the systems is `OS` below; the checks are the same.
//
// Two machines, `desk` (hub and node) and `lin` (node), under `agora supervise` as their systemd units run them: SIGTERM, then a new
// start. Fourteen fake agents: on desk two chats (one in the middle of a turn), six mesh peers, a seventh in a project of its own that only
// desk has, and a terminal that prints ten lines a second; on lin a chat, two peers and that terminal. A window stays open without a reload. Order: desk's hub, then desk's node; lin stays
// on the old version beside the new hub; then lin. After each step: the same agent processes, conversations, terminals (their first
// line too), messages both ways, a mesh wait held over the restart, a message unread behind a role notice, `agora status`,
// `agora doctor`, `agora agent list`. Before it all a first try fails: the new hub takes the store and then hangs, and the old one must
// come back by itself and lose nothing.
//
// What it does not show: systemd and launchd themselves; the root step of a machine whose services run a root-owned copy (the
// protected updater, its path unit and the AppArmor profile need root and change the machine: --copied-program only replaces the copy
// the way the printed `install` line does); real agents and accounts.
import './own-git.mjs';
import { execFileSync, spawn } from 'node:child_process';
import { pressAnswer } from './e2e-frame.mjs';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import net from 'node:net';
import { homedir, tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

// Prints ten numbered lines a second and keeps the last number in the file it is given.
const TICK = `import sys, time, os
n = 0
while True:
    n += 1; print('tick', n)
    open(sys.argv[1] + '.t', 'w').write(str(n)); os.replace(sys.argv[1] + '.t', sys.argv[1]); time.sleep(.1)
`;
const self = fileURLToPath(import.meta.url);
const MAC = process.platform === 'darwin', WIN = process.platform === 'win32', LINUX = process.platform === 'linux';
const EXE = WIN ? '.exe' : '';
// Windows takes both slashes; one kind lets a path be found in a command.
const slashes = (p) => (WIN ? p.replaceAll('\\', '/') : p);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const TARGET = { 'linux-x64': 'x86_64-unknown-linux-gnu', 'linux-arm64': 'aarch64-unknown-linux-gnu', 'darwin-x64': 'x86_64-apple-darwin', 'darwin-arm64': 'aarch64-apple-darwin', 'win32-x64': 'x86_64-pc-windows-msvc' }[`${process.platform}-${process.arch}`];
const FILE = `agora-${TARGET}${EXE}`;
const KEYGEN = [`${process.env.ProgramFiles}/Git/usr/bin/ssh-keygen.exe`].find((f) => WIN && fs.existsSync(f)) ?? 'ssh-keygen';
const sha256 = (f) => createHash('sha256').update(fs.readFileSync(f)).digest('hex');
const readable = (f) => { try { return fs.readFileSync(f, 'utf8'); } catch { return ''; } };
// What each system does in its own way. `processes`: every process as its number, its start and its command. `inTerminal`: a line run
// with a terminal of its own (Windows: without one). `fence`: the command that keeps a program away from the person's own things (Linux: the sandbox does).
const OS = {
  linux: {
    processes: () => fs.readdirSync('/proc').filter((p) => /^\d+$/.test(p)).map((pid) => ({ pid: +pid, start: readable(`/proc/${pid}/stat`).split(' ')[21], command: readable(`/proc/${pid}/cmdline`).replaceAll('\0', ' ') })),
    inTerminal: (line) => ['/usr/bin/script', ['-qec', line, '/dev/null']],
    fence: (_, cmd, args) => [cmd, args],
  },
  darwin: {
    processes: () => execFileSync('/bin/ps', ['-axww', '-o', 'pid=,lstart=,command='], { env: { LC_ALL: 'C' }, maxBuffer: 1 << 26 }).toString().split('\n').flatMap((l) => {
      const m = /^\s*(\d+)\s+(\S+\s+\S+\s+\d+\s+[\d:]+\s+\d+)\s+(.*)$/.exec(l); return m ? [{ pid: +m[1], start: m[2].replace(/\s+/g, '_'), command: m[3] }] : [];
    }),
    inTerminal: (line) => ['/usr/bin/script', ['-q', '/dev/null', '/bin/sh', '-c', line]],
    fence: (P, cmd, args) => ['/usr/bin/sandbox-exec', ['-f', `${P}/fence.sb`, cmd, ...args]],
  },
  win32: {
    // The program's own path stands before its command: a command may leave it out. Without quotes and with one kind of slash.
    processes: () => JSON.parse(execFileSync('powershell.exe', ['-NoProfile', '-Command', "[Console]::OutputEncoding = [Text.Encoding]::UTF8; ConvertTo-Json -Compress @(Get-CimInstance Win32_Process | ForEach-Object {,@($_.ProcessId,[string]$_.CreationDate.Ticks,[string]$_.ExecutablePath,[string]$_.CommandLine)})"], { windowsHide: true, maxBuffer: 1 << 26 }).toString())
      .map(([pid, start, program, command]) => ({ pid, start, command: slashes(`${program} ${command}`).replaceAll('"', '') })),
    fence: (_, cmd, args) => [cmd, args],
  },
}[process.platform];
// The program in a terminal: Python for Linux and macOS, Node.js on Windows, where Python may be the Store's stand-in.
const TICKER = WIN ? { file: 'tick.mjs', by: [slashes(process.execPath)], text: "import fs from 'node:fs'; let n = 0; const f = process.argv[2];\nsetInterval(() => { console.log('tick', ++n); fs.writeFileSync(`${f}.t`, String(n)); fs.renameSync(`${f}.t`, f); }, 100);\n" }
  : { file: 'tick.py', by: ['/usr/bin/python3', '-u'], text: TICK };
// The person's own Agora: its services and keepers, by number and start. Its short commands come and go.
const personal = (work) => OS.processes().filter((p) => /\/(agora|wing)(\.exe)? .*\b(hub|node|hold|supervise)\b/.test(p.command) && !p.command.includes(`${work}/`)).map((p) => `${p.pid}:${p.start}`).sort().join(' ');
const fenceProfile = (home, root) => `(version 1)
(allow default)
(deny file-write* (subpath "/Applications") ${[`${home}/Library`, `${home}/.local`, root].map((d) => `(subpath ${JSON.stringify(d)})`).join(' ')})
(deny file-read* file-write* (subpath ${JSON.stringify(`${home}/Library/Keychains`)}) (regex ${JSON.stringify(`^${home.replace(/[.\\[\]{}()*+?^$|]/g, '[$&]')}/[.]agora`)}))
(deny process-exec (literal "/bin/launchctl") (literal "/usr/bin/security") (literal "/usr/bin/open"))
(deny mach-lookup (global-name "com.apple.pasteboard.1"))
(deny network-outbound (remote ip "*:*"))
(allow network-outbound (remote ip "localhost:*"))
`;
const versionOf = (program) => /(\d+\.\d+\.\d+)/.exec(execFileSync(program, ['--version'], { windowsHide: true }).toString())[1];

if (process.argv[2] === '--inside') await inside(JSON.parse(process.argv[3]));
else await outside(process.argv.slice(2));

// ---- outside the sandbox: the programs, then one sandbox for each old version ----

async function outside(argv) {
  const usage = (why) => { console.error(`${why}\nusage: node scripts/update-rehearsal.mjs [--from VERSION|PROGRAM …] [--mixed HUB,NODE …] --to VERSION|PROGRAM [--events N] [--copied-program] [--flow] [--keep]`); process.exit(2); };
  const from = [], mixed = []; let to, events = 0, copied = false, keep = false, flow = false;
  for (let i = 0; i < argv.length; i++) {
    const value = () => argv[++i] ?? usage(`${argv[i - 1]} needs a value`);
    if (argv[i] === '--from') from.push(value());
    else if (argv[i] === '--mixed') { const pair = value().split(','); if (pair.length !== 2 || !pair.every(Boolean)) usage('--mixed takes HUB,NODE'); mixed.push(pair); }
    else if (argv[i] === '--to') to = value();
    else if (argv[i] === '--events') { events = Number(value()); if (!Number.isInteger(events) || events < 1) usage('--events takes a whole number'); }
    else if (argv[i] === '--copied-program') copied = true;
    else if (argv[i] === '--flow') flow = true;
    else if (argv[i] === '--keep') keep = true;
    else usage(`unknown: ${argv[i]}`);
  }
  if (!OS || !TARGET) usage('this rehearsal runs on Linux and macOS (x86_64 or arm64) and Windows (x86_64) only');
  if (!LINUX && (events || copied)) usage('--events and --copied-program are for Linux');
  if (!(from.length || mixed.length) || !to) usage('--to, and --from or --mixed, are needed');
  const root = path.resolve(path.dirname(self), '..');
  const fake = path.resolve(process.env.AGORA_FAKE_AGENT ?? path.join(root, `target/debug/agora-fake-agent${EXE}`));
  const pw = path.resolve(process.env.PW_DIR ?? path.join(root, 'apps/web'));
  const chrome = path.resolve(process.env.CHROME ?? (WIN ? `${process.env.ProgramFiles}/Google/Chrome/Application/chrome.exe` : MAC ? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome' : path.join(homedir(), '.cache/ms-playwright/chromium-1248/chrome-linux64/chrome')));
  for (const [f, what] of [[fake, 'the fake agent: cargo build -p agora-fake-agent, or AGORA_FAKE_AGENT'], [path.join(pw, 'node_modules/playwright-core'), 'PW_DIR'], [chrome, 'CHROME']]) if (!fs.existsSync(f)) usage(`missing ${f} (${what})`);
  if (LINUX) try { execFileSync('bwrap', ['--version'], { stdio: 'ignore' }); } catch { usage('bwrap (bubblewrap) is not installed'); }

  // macOS's own temporary folder is too long a path for the sockets of a home inside it.
  const work = fs.mkdtempSync(MAC ? path.join(homedir(), '.agr-') : path.join(tmpdir(), WIN ? 'agr-' : 'agora-rehearsal-'));
  const programs = path.join(work, 'p'); fs.mkdirSync(path.join(programs, 'rel'), { recursive: true });
  fs.copyFileSync(fake, path.join(programs, `agora-fake-agent${EXE}`)); fs.chmodSync(path.join(programs, `agora-fake-agent${EXE}`), 0o755);
  fs.writeFileSync(path.join(programs, TICKER.file), TICKER.text);
  const signers = path.join(root, 'docs/security/release-key.pub');
  const verify = (dir, file, namespace) => execFileSync(KEYGEN, ['-Y', 'verify', '-f', signers, '-I', 'agora-release', '-n', namespace, '-s', path.join(dir, `${file}.sig`)], { input: fs.readFileSync(path.join(dir, file)), stdio: ['pipe', 'ignore', 'inherit'] });
  const fetched = new Map();
  const get = (what) => {
    if (fetched.has(what)) return fetched.get(what);
    let got;
    if (/^\d+\.\d+\.\d+$/.test(what)) {
      const dir = path.join(work, `dl-${what}`);
      execFileSync('gh', ['release', 'download', `v${what}`, '-D', dir, '-p', `${FILE}*`, '-p', 'agora-manifest.json*'], { cwd: root, stdio: ['ignore', 'inherit', 'inherit'] });
      if (fs.readFileSync(path.join(dir, `${FILE}.sha256`), 'utf8').split(/\s/)[0] !== sha256(path.join(dir, FILE))) throw new Error(`${what}: wrong checksum`);
      verify(dir, FILE, 'file'); verify(dir, 'agora-manifest.json', 'agora-release-manifest');
      got = { dir, program: path.join(dir, FILE), published: true };
    } else {
      got = { program: path.resolve(what), published: false };
      try { fs.accessSync(got.program, fs.constants.X_OK); } catch { throw new Error(`${what} is neither a version nor a program that can be run`); }
    }
    if (got.published) fs.chmodSync(got.program, 0o755);
    fetched.set(what, got); return got;
  };
  let failed = false, signed;
  // macOS and Windows: no sandbox, one run after another.
  const apart = async (r) => {
    const P = path.join(r.w, 'p'), home = path.join(r.w, 'home'), tmp = path.join(r.w, 't'); fs.mkdirSync(r.w); fs.cpSync(programs, P, { recursive: true }); for (const d of [home, tmp]) fs.mkdirSync(d);
    if (MAC) fs.writeFileSync(path.join(P, 'fence.sb'), fenceProfile(homedir(), root));
    const theirs = WIN && personal(slashes(r.w));
    const port = await new Promise((ok) => { const s = net.createServer().listen(0, '127.0.0.1', () => { const { port: p } = s.address(); s.close(() => ok(p)); }); });
    const out = fs.openSync(r.log, 'w'), env = WIN ? { ...Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(AGORA_|CLAUDE)/i.test(k))), TMP: tmp, TEMP: tmp } : { HOME: home, PATH: '/usr/bin:/bin:/usr/sbin:/sbin', LANG: 'C.UTF-8', TMPDIR: tmp };
    const code = await new Promise((done) => {
      const c = spawn(process.execPath, ['--no-warnings', self, '--inside', JSON.stringify({ ...r, W: slashes(r.w), P: slashes(P), pw, port, chrome })], { env, cwd: r.w, windowsHide: true, stdio: ['ignore', out, out] });
      const t = setTimeout(() => { c.kill('SIGKILL'); done(124); }, WIN ? 1_200_000 : 700_000); c.on('error', () => done(1)); c.on('close', (n) => { clearTimeout(t); done(n ?? 1); });
    });
    // What the run started and is still there, by the run's own folder in its command, never by a program's name.
    const left = () => OS.processes().filter((p) => p.command.includes(`${slashes(r.w)}/`) && p.pid !== process.pid);
    for (let n = 0; n < 5 && left().length; n++) { for (const p of left()) { try { process.kill(p.pid, n < 2 ? 'SIGTERM' : 'SIGKILL'); } catch { /* it ended meanwhile */ } } await sleep(1000); }
    if (left().length) { console.error('still running:', left()); return 1; }
    if (WIN && personal(slashes(r.w)) !== theirs) { console.error(`the person's own Agora processes changed: ${theirs} / ${personal(slashes(r.w))}`); return 1; }
    return code;
  };
  try {
    const next = get(to); const nextVersion = versionOf(next.program); const rel = path.join(programs, 'rel');
    fs.copyFileSync(next.program, path.join(programs, `new${EXE}`)); fs.chmodSync(path.join(programs, `new${EXE}`), 0o755);
    if (next.published) for (const f of fs.readdirSync(next.dir)) fs.copyFileSync(path.join(next.dir, f), path.join(rel, f));
    else {
      // A program built here has no published signature: a test key signs it, pinned in each scratch home in place of the program's own.
      const key = path.join(work, 'key'); execFileSync(KEYGEN, ['-q', '-t', 'ed25519', '-N', '', '-C', 'rehearsal', '-f', key]);
      signed = (dir, program, version, age) => {
        const p = path.join(dir, FILE), m = path.join(dir, 'agora-manifest.json'); fs.copyFileSync(program, p);
        const sign = (f, namespace) => execFileSync(KEYGEN, ['-Y', 'sign', '-q', '-f', key, '-n', namespace, f], { stdio: 'ignore' });
        fs.writeFileSync(`${p}.sha256`, `${sha256(p)}  ${FILE}\n`); sign(p, 'file');
        fs.writeFileSync(m, `${JSON.stringify({ format: 1, version, channel: 'stable', published_ms: Date.now() - age, targets: [{ target: TARGET, file: FILE, size: fs.statSync(p).size, sha256: sha256(p) }] })}\n`); sign(m, 'agora-release-manifest');
      };
      signed(rel, next.program, nextVersion, 7_200_000);
      fs.copyFileSync(`${key}.pub`, path.join(programs, 'release-key'));
    }
    const runs = [...from.map((what) => [what]), ...mixed].map((pair, i) => {
      const [desk, lin = desk] = pair.map((what, j) => {
        const { program } = get(what), name = `old-${i}-${j}`; fs.copyFileSync(program, path.join(programs, name + EXE)); fs.chmodSync(path.join(programs, name + EXE), 0o755);
        // The old release by its name, for the way back: as published, or signed with the run's key when the homes pin that one.
        const old = path.join(programs, `rel-${name}`); fs.mkdirSync(old); const { dir } = get(what);
        if (signed) signed(old, program, versionOf(program), 86_400_000); else if (dir) for (const f of fs.readdirSync(dir)) fs.copyFileSync(path.join(dir, f), path.join(old, f));
        return { program: `${LINUX ? '/p' : slashes(path.join(work, `w${i}`, 'p'))}/${name}${EXE}`, version: versionOf(program) };
      });
      return { old: desk.version, next: nextVersion, program: desk.program, other: pair[1] && lin, events, copied, flow, back: !!fs.readdirSync(path.join(programs, `rel-old-${i}-0`)).length, W: '/w', P: '/p', pw: '/pw', port: 7443, w: path.join(work, `w${i}`), log: path.join(work, `run-${i}.log`) };
    });
    const codes = []; if (!LINUX) for (const r of runs) codes.push(await apart(r)); // one after another: the machine is shared
    else codes.push(...await Promise.all(runs.map((r) => new Promise((done) => {
      fs.mkdirSync(r.w); const out = fs.openSync(r.log, 'w');
      // The limit grows with the data: a million events take about half a minute to write and to read back.
      const limit = (flow ? 1200 : 700) + Math.ceil(events / 20_000);
      const c = spawn('bwrap', ['--ro-bind', '/usr', '/usr', '--ro-bind', '/etc', '/etc', '--symlink', 'usr/bin', '/bin', '--symlink', 'usr/sbin', '/sbin', '--symlink', 'usr/lib', '/lib', '--symlink', 'usr/lib64', '/lib64',
        '--proc', '/proc', '--dev', '/dev', '--tmpfs', '/tmp', '--tmpfs', '/run', '--ro-bind', programs, '/p', '--bind', r.w, '/w', '--ro-bind', path.dirname(self), '/scripts', '--ro-bind', process.execPath, '/node',
        '--ro-bind', pw, '/pw', '--ro-bind', path.dirname(chrome), '/chrome', '--chdir', '/w', '--unshare-pid', '--unshare-net', '--unshare-ipc', '--die-with-parent', '--new-session', '--clearenv',
        '--setenv', 'HOME', '/w/home', '--setenv', 'PATH', '/usr/bin:/bin', '--setenv', 'LANG', 'C.UTF-8',
        '/usr/bin/timeout', String(limit), '/node', '--no-warnings', `/scripts/${path.basename(self)}`, '--inside', JSON.stringify({ ...r, chrome: `/chrome/${path.basename(chrome)}` })], { stdio: ['ignore', out, out] });
      c.on('error', () => done(1)); c.on('close', (code) => done(code ?? 1));
    }))));
    runs.forEach((r, i) => {
      const text = fs.readFileSync(r.log, 'utf8'), lines = text.split('\n'), ok = lines.filter((l) => l.startsWith('TRUE ')).length;
      console.log(`\n${r.other ? `hub ${r.old}, node ${r.other.version}` : `${r.old} -> ${r.next}`}: ${ok} true, ${lines.filter((l) => l.startsWith('FALSE ')).length} false, exit ${codes[i]}`);
      for (const l of lines) if (/^(FALSE |TIME |NOTE |ROWS )/.test(l)) console.log(`  ${l}`);
      // A run that ended early must not pass for its few true lines.
      if (codes[i] !== 0 || !lines.includes('COMPLETE')) { failed = true; console.log(codes[i] === 124 ? '  it ran out of time' : `  the last lines:\n${lines.slice(-12).map((l) => `    ${l}`).join('\n')}`); }
    });
  } catch (e) { failed = true; console.error(e.stack ?? e); }
  if (failed || keep) console.log(`\nkept: ${work} (run-*.log, w*/*.png)`);
  else fs.rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  process.exit(failed ? 1 : 0);
}

// ---- inside the sandbox: /p the programs, /w the scratch folder ----

async function inside({ old: OLD, next: NEW, program: OLD_PROGRAM, other, events, copied, flow, back, chrome, pw, W, P, port }) {
  const { scratchHomeEnv } = WIN ? await import('./scratch-home.mjs') : {};
  const PORT = port, PROJECT = '6f0d8c1e-2a59-4a7e-9d3a-0c1d2e3f4a5b', SOLO = '6f0d8c1e-2a59-4a7e-9d3a-0c1d2e3f4a5c';
  let bad = 0;
  const check = (what, ok, more = '') => { if (!ok) bad++; console.log(`${ok ? 'TRUE ' : 'FALSE'} ${what}${ok ? '' : `  << ${String(more).slice(0, 900).replace(/\n/g, ' | ')}`}`); return ok; };
  const until = async (f, s = 40, every = 200) => { for (const end = Date.now() + s * 1000; ;) { let v; try { v = await f(); } catch { v = null; } if (v) return v; if (Date.now() > end) return null; await sleep(every); } };
  const read = readable;

  // The release address: the candidate's files, as the release host serves them.
  const releases = http.createServer((q, r) => {
    const u = decodeURIComponent(new URL(q.url, 'http://h').pathname);
    if (u === '/latest') return r.writeHead(302, { location: `/tag/v${NEW}` }).end();
    if (u.startsWith('/tag/')) return r.writeHead(200).end('ok');
    const f = `${P}/${u.includes(`v${OLD}/`) ? `rel-${path.basename(OLD_PROGRAM, EXE)}` : 'rel'}/${path.basename(u)}`;
    if (!fs.existsSync(f)) return r.writeHead(404).end();
    return r.writeHead(200, { 'content-length': fs.statSync(f).size }).end(fs.readFileSync(f));
  });
  await new Promise((ok) => releases.listen(0, '127.0.0.1', ok));

  const run = (cmd, args, env, ms = 60000) => new Promise((done) => {
    const c = spawn(...OS.fence(P, cmd, args), { env, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] }); let out = '';
    c.stdout.on('data', (d) => { out += d; }); c.stderr.on('data', (d) => { out += d; });
    const t = setTimeout(() => { out += '\n[TIMED OUT]'; c.kill('SIGKILL'); }, ms);
    // On Windows a service that a command starts may keep its output open after it ended.
    c.on(WIN ? 'exit' : 'close', async (code) => { clearTimeout(t); if (WIN) await sleep(150); done({ code, out: out.trim() }); });
  });
  const machine = (id, roles, copy = false, program = OLD_PROGRAM) => {
    const home = `${W}/${id}`, prog = `${home}/prog/agora${EXE}`, service = copy ? `${W}/step-${id}/agora` : prog, proj = `${W}/p-${id}`, user = `${W}/u-${id}`;
    for (const d of [`${home}/manifests`, `${home}/data`, `${home}/hub`, path.dirname(prog), path.dirname(service), proj, user]) fs.mkdirSync(d, { recursive: true });
    for (const p of new Set([prog, service])) { fs.copyFileSync(program, p); fs.chmodSync(p, 0o755); }
    if (fs.existsSync(`${P}/release-key`)) for (const d of [home, `${home}/hub`]) fs.copyFileSync(`${P}/release-key`, `${d}/release-key`);
    const env = { ...(WIN ? { ...process.env, ...scratchHomeEnv(user), LOCALAPPDATA: path.join(user, 'l'), APPDATA: path.join(user, 'r') } : { PATH: `${path.dirname(prog)}:/usr/bin:/bin`, HOME: user, TMPDIR: MAC ? `${W}/t` : '/tmp' }), USER: 'rehearsal', AGORA_HOME: home, AGORA_LANG: 'en', LANG: 'C.UTF-8', HOSTNAME: id, AGORA_NO_BROWSER: '1',
      AGORA_RELEASE_URL: `http://127.0.0.1:${releases.address().port}`, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
    // `p-solo`: a project with a checkout on one machine only, whose board its node keeps.
    for (const [dir, project] of [[proj, PROJECT], ...(id === 'desk' ? [[`${W}/p-solo`, SOLO]] : [])]) {
      fs.mkdirSync(dir, { recursive: true }); fs.writeFileSync(`${dir}/.agent-project.json`, `${JSON.stringify({ project_id: project })}\n`);
      for (const a of [['init', '-q', '-b', 'main'], ['add', '-A'], ['commit', '-q', '-m', 'init']]) execFileSync('git', ['-C', dir, ...a], { env, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'] });
    }
    if (flow) fs.writeFileSync(`${home}/data/policy`, `flow = give_and_check\n${id === 'desk' ? `board.local_review = id:${SOLO}\n` : ''}`);
    const kind = (k, s) => fs.writeFileSync(`${home}/manifests/${k}.toml`, `kind = "${k}"\ndisplay_name = "Rehearsal ${k}"\nversion = "1"\nmin_engine = 1\n${s}\n`);
    fs.writeFileSync(`${W}/up.toml`, '[[frame]]\ntext = "up\\n"\ndelay_ms = 6000000\n');
    kind('peer', `[process]\nlaunch = ["${P}/agora-fake-agent${EXE}", "--script", "${W}/up.toml", "--relay"]\n[mcp]\nmethod = "cli_flag"\npath = ".agora-mcp.json"\nformat = "json"\nflag = ["--mcp-config", "{config_file}"]`);
    kind('chat', `[adapter]\ncommand = ["${P}/agora-fake-agent${EXE}", "--adapter"]`);
    kind('turns', `[adapter]\ncommand = ["${P}/agora-fake-agent${EXE}", "--adapter", "--turns"]`); // a prompt behind its turn waits at the node
    kind('part', `[adapter]\ncommand = ["${P}/agora-fake-agent${EXE}", "--adapter", "--relay-session"]`); // a flow's agents: prompted, and with tools of their own
    kind('tick', `[process]\nlaunch = ${JSON.stringify([...TICKER.by, `${P}/${TICKER.file}`, `${W}/tick-${id}`])}`);
    // One that takes pictures with a prompt.
    { const by = `${P}/agora-fake-agent${EXE}`, argv = WIN ? [`${process.env.SystemRoot}\\System32\\cmd.exe`, '/d', '/c', `set AGORA_FAKE_ACP_IMAGE=1&& ${by.replaceAll('/', '\\')} --acp`] : ['/bin/sh', '-c', `AGORA_FAKE_ACP_IMAGE=1 exec ${by} --acp`];
      fs.writeFileSync(`${home}/manifests/pictures.toml`, `kind = "pictures"\ndisplay_name = "Rehearsal pictures"\nversion = "1"\nmin_engine = 47\n[structured]\nacp = { argv = ${JSON.stringify(argv)} }\n[paste]\nimage = "acp"\n`); }
    const conf = (r) => fs.writeFileSync(`${home}/machine.toml`, `roles = ${r}\nui = "none"\nhub_listen = "127.0.0.1:${PORT}"\nhub_dir = "${home}/hub"\nnode_projects = ["${proj}"${id === 'desk' ? `, "${W}/p-solo"` : ''}]\nresume = "auto"\n`); conf(roles);
    const m = { id, home, proj, env, service, program, services: {} };
    m.agora = (...a) => run(prog, a, env);
    m.typed = async (...a) => { const r = await m.agora(...a); console.log(`\n[${id}] $ agora ${a.join(' ')}\n${r.out.replace(/^/gm, '    ')}\n    (exit ${r.code})`); return r; };
    // As a person types it: with a terminal, which `agora update` asks for before it makes `wing`.
    m.inTerminal = async (line) => { const r = WIN ? await m.agora(...line.split(' ').slice(1)) : await run(...OS.inTerminal(line), env); console.log(`\n[${id}, ${WIN ? 'without' : 'in'} a terminal] $ ${line}\n${r.out.replace(/^/gm, '    ')}\n    (exit ${r.code})`); return r; };
    m.up = (role) => {
      const log = fs.openSync(`${W}/${id}-${role}.log`, 'a');
      const c = spawn(...OS.fence(P, service, ['supervise', role]), { env, detached: true, stdio: ['ignore', log, log] });
      m.services[role] = { c, gone: new Promise((ok) => c.on('exit', ok)) };
    };
    // systemd's restart with KillMode=process: SIGTERM to the supervisor, its end, a new start.
    m.stop = async (role) => { m.services[role].c.kill('SIGTERM'); await m.services[role].gone; };
    m.restart = async (role) => { await m.stop(role); await m.up(role); };
    // Windows: `agora` starts the roles its machine.toml names, `agora down` ends them all, so a restart of one restarts both.
    if (WIN) {
      const on = new Set();
      m.up = (role) => { on.add(role); conf(JSON.stringify([...on])); return m.typed('--ui', 'none'); };
      m.stop = () => m.typed('down');
    }
    m.runs = (role, v, since = 0) => until(() => read(`${home}/run/${role}.version`).includes(v) && fs.statSync(`${home}/run/${role}.version`).mtimeMs >= since, 120, 50);
    m.start = async (k, cwd = proj) => { const r = await m.agora('agent', 'start', k, '--cwd', cwd); const a = /agent-\d+/.exec(r.out)?.[0]; if (!a) console.log('did not start', id, k, r.out); return a; };
    return m;
  };
  // Each fake agent as "pid:start time", so a new process with an old pid counts as new.
  const agents = () => OS.processes().filter((x) => x.command.startsWith(`${P}/agora-fake-agent`) || (x.command.includes(` ${P}/${TICKER.file} `) && !x.command.includes(`/agora${EXE} `))).map((x) => `${x.pid}:${x.start}`).sort().join(',');
  // One MCP client on an agent's socket, by the program that agent was started with, as a running agent keeps it over an update.
  const client = (m, a, program = m.program) => {
    const c = spawn(...OS.fence(P, program, ['mesh', 'stdio', '--socket', `${m.home}/r/${a}.sock`]), { env: { ...m.env, AGORA_HOME: `${W}/none` }, windowsHide: true, stdio: ['pipe', 'pipe', 'ignore'] });
    let out = '', n = 1; c.stdout.on('data', (d) => { out += d; });
    const send = (x) => c.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...x })}\n`);
    send({ id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'rehearsal', version: '1' } } }); send({ method: 'notifications/initialized' });
    const call = async (name, args, s = 30) => {
      const id = ++n; send({ id, method: 'tools/call', params: { name, arguments: args } });
      const line = await until(() => out.split('\n').find((l) => l.includes(`"id":${id},`) || l.includes(`"id":${id}}`)), s, 50);
      return line ? (JSON.parse(line).result?.content?.map((x) => x.text).join(' ') ?? line) : '(no answer)';
    };
    return { end: () => c.kill(), call };
  };
  // A service's log by its machine and role; on Windows Agora keeps it itself.
  const logOf = (f) => { const [id, role] = f.split('-'), file = WIN ? `${W}/${id}/logs/${role}.log` : `${W}/${f}.log`; if (!read(file)) throw new Error(`no log ${file}`); return read(file); };
  const listening = () => new Promise((ok) => { const s = net.connect(PORT, '127.0.0.1'); s.once('connect', () => { s.destroy(); ok(true); }); s.once('error', () => ok(false)); });
  const gaps = []; let watching = true;
  (async () => { let since = 0; while (watching) { const up = await listening(); if (!up && !since) since = Date.now(); if (up && since) { gaps.push(Date.now() - since); since = 0; } await sleep(20); } })();

  let browser;
  try {
    const desk = machine('desk', '["hub", "node"]'), lin = machine('lin', '["node"]', copied, other?.program);
    desk.up('hub'); await until(listening, 30);
    const enroll = async (m) => {
      const code = /[A-Z0-9]{4}-[A-Z0-9]{4}/.exec((await desk.agora('hub', 'code', '--hub-dir', `${W}/desk/hub`)).out)?.[0];
      const r = await m.agora('node', 'enroll', '--hub', `wss://localhost:${PORT}`, '--ca', `${W}/desk/hub/ca.pem`, '--code', code, '--id', m.id); check(`${m.id} joins`, r.code === 0, r.out);
    };
    if (events) await manyEvents(machine('away', '["node"]'), enroll, desk, { events, until, listening, check, W });
    await enroll(desk); await enroll(lin); desk.up('node'); lin.up('node'); await desk.runs('node', OLD); await lin.runs('node', other?.version ?? OLD);
    await until(async () => (await desk.agora('status')).out.includes('connected to'), 30);
    const a = {};
    for (const [k, m, w, at] of [['p0', desk, 'peer'], ['p1', desk, 'peer'], ['chat', desk, 'chat'], ['busy', desk, 'chat'], ['tick', desk, 'tick'], ['lp', lin, 'peer'], ['lc', lin, other ? 'turns' : 'chat'], ['lt', lin, 'tick'], ...(other ? [] : [['q', desk, 'peer'], ['lq', lin, 'peer'], ['solo', desk, 'peer', `${W}/p-solo`], ['s1', desk, 'peer'], ['s2', desk, 'peer'], ['s3', desk, 'peer']])]) a[k] = await m.start(w, at);
    if (!check('all agents start', Object.values(a).every(Boolean), JSON.stringify(a))) throw new Error('setup');
    await sleep(1500);
    await desk.agora('agent', 'prompt', a.chat, 'hello-before'); await desk.agora('agent', 'prompt', a.busy, 'hold:STARTED|FINISHED'); await lin.agora('agent', 'prompt', a.lc, 'hello-lin'); await sleep(1500);

    browser = await createRequire(`${pw}/x.js`)('playwright-core').chromium.launch({ executablePath: chrome, args: ['--no-sandbox'] });
    const page = await (await browser.newContext({ locale: 'en', ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } })).newPage(); page.setDefaultTimeout(15000);
    let shut = 0; const off = [];
    // What the hub tells the window its machines offer (ADR-0132): the lists of words in what it sends. The hub's own Welcome is such a
    // list too; only a machine's has `workspaces.v1`.
    const offers = []; const ofMachines = (raw) => { for (const [l] of Buffer.from(raw).toString('latin1').matchAll(/(?:[^]{1,2}?[\x05-\x3f][a-z][a-z0-9_]*(?:\.[a-z0-9_]+)+){5,}/g)) if (l.includes('workspaces.v1')) offers.push(l); };
    // Connected again means the hub said something on the new connection, not that the window tried one.
    page.on('websocket', (w) => { w.on('framereceived', ({ payload }) => { ofMachines(payload); if (shut) { off.push(Date.now() - shut); shut = 0; } }); w.on('close', () => { shut ||= Date.now(); }); });
    const signIn = async (w) => {
      const code = /app: (\S+) \(/.exec((await desk.agora('hub', 'login', '--hub-dir', `${W}/desk/hub`)).out)?.[1] ?? 'none';
      await w.goto(`https://localhost:${PORT}/`); await w.fill('input', code); await w.click('button[type=submit]'); await sleep(3000);
    };
    await signIn(page);
    const rows = async () => (await page.locator('.xterm-rows:visible').allTextContents()).join(' ');
    // By the address's hash only: the window is never reloaded.
    const see = async (m, k) => { await page.evaluate((h) => { location.hash = h; }, `#/agent/${encodeURIComponent(`${m.id}/${a[k]}`)}`); await sleep(1500); return `${await rows()} ${await page.locator('body').innerText()}`; };
    const ticks = (s) => [...s.matchAll(/tick (\d+)/g)].map((x) => +x[1]);
    // A picture sent in a conversation, seen after a reload (t-16000): the machine that keeps it gives it when it can, else its place stays.
    const pictured = async (m, name, knows) => {
      a.pictures = await m.start('pictures'); await sleep(2000); await see(m, 'pictures'); await page.reload(); /* the window of the version its hub runs now */ await sleep(3000);
      const address = page.getByRole('dialog', { name: "Confirm your Agora's address" }); if (await address.count()) await address.getByRole('button', { name: 'Confirm', exact: true }).click(); await page.waitForSelector('form textarea:visible', { timeout: 30000 });
      const png = Buffer.from(await page.evaluate(() => { const c = document.createElement('canvas'); c.width = 320; c.height = 200; const g = c.getContext('2d'); g.fillStyle = '#2a7'; g.fillRect(0, 0, 320, 200); return c.toDataURL('image/png').split(',')[1]; }), 'base64');
      await page.locator('form [data-composer-more] button').click(); const add = page.locator("[role=menu] [aria-label^='Add images']"); const [chosen] = await Promise.all([page.waitForEvent('filechooser', { timeout: 15000 }), add.click({ timeout: 15000 })]).catch(async (e) => { await page.screenshot({ path: `${W}/broken.png` }); console.log(`NOTE  the menu: ${(await page.locator('[role=menu]').allInnerTexts()).join(' | ')}`); throw e; }); await chosen.setFiles([{ name: 'shot.png', mimeType: 'image/png', buffer: png }]);
      await page.locator('[data-composer-image]').first().waitFor({ timeout: 15000 }).catch(async (e) => { await page.screenshot({ path: `${W}/broken.png` }); console.log(`NOTE  the message box: ${(await page.locator('form:visible').last().innerText()).replace(/\s+/g, ' ')}`); throw e; }); const box = page.locator('form textarea:visible').last(); await box.fill('see-this-picture'); await box.press('Enter');
      const shown = () => page.locator('[role=log]:visible [data-chat-image]').evaluateAll((l) => l.map((x) => `${x.dataset.chatImage}/${x.dataset.chatImageState ?? '-'}`)); await until(async () => (await shown()).length, 20);
      await page.reload(); await page.waitForSelector('[role=log]', { timeout: 30000 }); const want = knows ? 'picture' : 'tile'; await until(async () => (await shown())[0]?.startsWith(want), 20); await sleep(1500); const l = await shown();
      check(`${name}: after a reload a picture sent to an agent on ${m.id} ${knows ? 'is there again' : 'keeps its place without the picture'}`, l.length === 1 && l[0].startsWith(want), l.join(' ')); check(`${name}: its conversation shows no error`, !await page.locator('[role=log]:visible [role=alert]').count());
      await page.screenshot({ path: `${W}/${name.replace(/\W+/g, '-')}-picture.png` }); await m.agora('agent', 'stop', a.pictures); await sleep(2000); delete a.pictures;
    };
    const look = async (name) => {
      for (const [k, m, w] of [['chat', desk, 'hello-before'], ['busy', desk, 'STARTED'], ['lc', lin, 'hello-lin']]) {
        const s = await until(async () => { const t = await see(m, k); return t.includes(w) && t; }, 12); check(`${name}: the conversation of ${m.id}'s ${k} is there`, !!s, s ?? await see(m, k));
      }
      for (const [k, m] of [['tick', desk], ['lt', lin]]) {
        const s = await until(async () => { const t = await see(m, k); return ticks(t).length && t; }, 12) ?? '';
        const n = Math.max(0, ...ticks(s)); await sleep(1200); const later = Math.max(0, ...ticks(await rows())); check(`${name}: ${m.id}'s terminal goes on (tick ${n} to ${later})`, n > 0 && later > n, s.slice(0, 500));
      }
      await page.screenshot({ path: `${W}/${name.replace(/\W+/g, '-')}.png` });
    };
    const top = async (name) => {
      for (const [m, k] of [[desk, 'tick'], [lin, 'lt']]) {
        await see(m, k); await page.locator('.xterm-helper-textarea:visible').last().focus();
        const first = Math.max(3, ...ticks(await rows()).map((n) => n - 2000)); // a node keeps the last 2000 lines above the screen
        let low = Infinity; for (let i = 0; i < 150 && low > first; i++) { await page.keyboard.press('Shift+PageUp'); await sleep(120); low = Math.min(low, ...ticks(await rows())); }
        check(`${name}: ${m.id}'s terminal, scrolled up in the window, begins at tick ${low}`, low <= first, `at the latest ${first}`);
      }
    };
    let mail = 0;
    const messages = async (name) => {
      for (const [f, fm, t, tm, to] of [['p1', desk, 'p0', desk, a.p0], ['p1', desk, 'lp', lin, `lin/${a.lp}`], ['lp', lin, 'p1', desk, `desk/${a.p1}`]]) {
        const w = `mail-${++mail}.`, from = client(fm, a[f]), at = client(tm, a[t]);
        const said = await from.call('send_message', { to, body: w }); const got = await until(async () => (await at.call('inbox', {})).includes(w), 15, 400);
        check(`${name}: a message from ${fm.id} reaches ${tm.id}`, !!got, said); from.end(); at.end();
      }
    };
    // A wait held over a restart. The program an agent was started with answers it: up to 0.3.98 with `mesh.unavailable` (ask again).
    const hold = async (m, k, program) => {
      const c = client(m, a[k], program); const last = JSON.parse(await c.call('inbox', {})).at(-1)?.message_id;
      const got = c.call('inbox_wait', { since: last, timeout_s: 150 }, 170); await sleep(400); return { c, got, last };
    };
    const wake = async (h, to, name, must = false) => {
      const w = `mail-${++mail}.`, from = client(desk, a.p1); const said = await from.call('send_message', { to, body: w });
      const g = await Promise.race([h.got, sleep(20000).then(() => '(still waiting after 20 s)')]);
      if (must) check(`${name}: a wait held by an agent of the new version goes on and gives the message`, g.includes(w), `${g} / ${said}`);
      else check(`${name}: a wait held over the restart is answered (${g.includes(w) ? 'with the message' : 'mesh.unavailable, ask again'})`, g.includes(w) || g.includes('mesh.unavailable'), `${g} / ${said}`);
      if (!must && !g.includes(w)) { const again = await h.c.call('inbox_wait', { since: h.last, timeout_s: 10 }); check(`${name}: the same client asks again and gets the message`, again.includes(w), again); }
      from.end(); h.c.end();
    };
    const same = (name) => { const now = agents(); check(`${name}: the same agent processes`, now === was, `${was} / ${now}`); };
    const clean = async (m, name) => {
      check(`${name}: ${m.id}'s status exits 0`, (await m.typed('status')).code === 0); check(`${name}: ${m.id}'s doctor exits 0`, (await m.typed('doctor')).code === 0);
      const list = (await m.agora('agent', 'list')).out; const mine = (m === desk ? 5 : 3) + (other ? 0 : m === desk ? 5 : 1); check(`${name}: ${m.id}'s ${mine} agents run`, (list.match(/\trunning$/gm) ?? []).length === mine, list);
    };
    const update = async (m) => {
      // `agora update` takes a newer version only: a candidate that still carries the old number is put in place by hand.
      if (OLD !== NEW) { const u = await m.typed('update'); check(`${m.id}: agora update takes ${NEW}`, u.code === 0 && sha256(`${m.home}/prog/agora${EXE}`) === sha256(`${P}/new${EXE}`), u.out); }
      else { console.log(`NOTE  ${m.id}: both versions say ${NEW}, so the program was put in place without \`agora update\``); put(`${m.home}/prog/agora${EXE}`); }
      if (m.service !== `${m.home}/prog/agora${EXE}`) { console.log(`NOTE  ${m.id}: its service runs a copy of the program, replaced here without root and without the protected updater`); put(m.service); }
    };
    const put = (to) => { fs.copyFileSync(`${P}/new${EXE}`, `${to}.next`); fs.chmodSync(`${to}.next`, 0o755); if (WIN) fs.renameSync(to, `${to}.was`); /* a running program can be moved, not replaced */ fs.renameSync(`${to}.next`, to); };
    let was = '';
    const runningIds = async (m) => {
      const listed = await m.agora('agent', 'list');
      if (listed.code !== 0) throw new Error(`${m.id}: agent list failed: ${listed.out}`);
      return listed.out.split('\n').filter((line) => /\trunning$/.test(line)).map((line) => line.split('\t')[0]);
    };
    const waitForAgents = async (m, expected, name) => {
      let seen = [];
      const ready = await until(async () => { seen = await runningIds(m); return expected.every((id) => seen.includes(id)); }, 60, 50);
      check(`${name}: ${m.id}'s previously running agents are back`, !!ready, `${expected} / ${seen}`);
    };
    const node = async (m, name, version = NEW, ending = []) => {
      const expected = (await runningIds(m)).filter((id) => !ending.includes(id));
      const at = Date.now(); await m.restart('node'); await waitForAgents(m, expected, name);
      console.log(`TIME  ${m.id}'s node away for ${Date.now() - at} ms`); check(`${name}: ${m.id}'s node runs ${version}`, await m.runs('node', version, at)); await sleep(4000);
    };
    // --mixed: what a person and the agents do while the two machines stay on their versions.
    const newer = (v, than) => { const [x, y] = [v, than].map((t) => t.split('.').map(Number)); const i = x.findIndex((n, k) => n !== y[k]); return i >= 0 && x[i] > y[i]; };
    const sideBySide = async () => {
      const name = `hub ${OLD}, node ${other.version}`;
      await look(name); await messages(name); await clean(desk, name); await clean(lin, name);
      // To everyone in the project: the answer names who did not get it when there is one.
      { const w = `mail-${++mail}.`, from = client(desk, a.p1), at = client(lin, a.lp); const said = await from.call('send_message', { to: '#project', body: w });
        check(`${name}: a post to the channel reaches lin`, !!await until(async () => (await at.call('inbox', {})).includes(w), 15, 400), said); console.log(`NOTE  the channel's answer: ${said}`); from.end(); at.end(); }
      const log = async () => (await page.locator('[role=log]:visible').allInnerTexts()).join(' ').replace(/\s+/g, ' ');
      const type = async (text) => { await see(lin, 'lc'); const box = page.locator('form textarea:visible').last(); await box.fill(text); await box.press('Enter'); await sleep(1500); };
      await type('typed-in-window'); check(`${name}: a prompt typed in the window is answered`, !!await until(async () => ((await log()).match(/typed-in-window/g) ?? []).length > 1, 15), await log()); await sleep(1500);
      await type('hold:BUSY'); await until(async () => /Agent: BUSY/.test(await log()), 10); await type('left-waiting'); console.log(`NOTE  a prompt behind a turn: ${await log()}`); await page.screenshot({ path: `${W}/queued.png` });
      await type('/exit'); const ask = page.locator('[role=dialog]:visible, [role=alertdialog]:visible').last(); await ask.getByRole('button', { name: 'Close agent' }).click().catch((e) => console.log('no question to close', e.message));
      // A chat in the middle of a turn that does not answer is given 6 s to end; the question stays open until then.
      const ended = await until(async () => await page.locator('[data-close-confirm]').count() === 0 && (await page.locator('body').innerText()).includes('This agent has ended'), 20);
      check(`${name}: the window stops the chat on lin`, !!ended, await page.locator('body').innerText());
      const after = await see(lin, 'lc'); await page.screenshot({ path: `${W}/stopped.png` }); console.log(`NOTE  the stopped chat: ${await log()}`);
      check(`${name}: the window says that the waiting prompt was not sent`, /not sent/i.test(after), after);
      console.log(`NOTE  Send again is ${await page.getByRole('button', { name: 'Send again' }).count() ? '' : 'not '}offered`); was = agents(); check(`${name}: seven agent processes`, was.split(',').length === 7, was); await node(lin, name, other.version); same(name);
      // In a window opened now: the open one still holds what it was told before.
      const late = await (await browser.newContext({ locale: 'en', ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 } })).newPage(); late.setDefaultTimeout(15000); await signIn(late);
      await late.evaluate((h) => { location.hash = h; }, `#/agent/${encodeURIComponent(`lin/${a.lc}`)}`); await sleep(12000); // longer than the 10 s a page waits for it
      const past = (await late.locator('[role=log]:visible').allInnerTexts()).join(' ').replace(/\s+/g, ' '); await late.screenshot({ path: `${W}/ended.png` }); await late.context().close(); console.log(`NOTE  its conversation after the node's restart, in a new window: ${past}`);
      // What docs/reviews/2026-12-24-mixed-versions.md says: the node reads it from 0.3.99 on; before that the page says why it is not there.
      if (newer(other.version, '0.3.98')) check(`${name}: the ended chat's conversation is there`, past.includes('typed-in-window'), past);
      else if (newer(OLD, '0.3.98')) check(`${name}: the page says that it could not be read`, /could not be read/.test(past), past);
      else check(`${name}: the page says that nothing was said, as before 0.3.99`, /Nothing said yet/.test(past), past);
      await messages(`${name}, after the restart`);
      for (const m of [desk, lin]) { const u = await m.typed('update', '--check'); const v = m === desk ? OLD : other.version; check(`${name}: ${m.id}'s update check knows ${v} and ${NEW}`, u.code === 0 && u.out.includes(NEW) && (v === NEW || u.out.includes(v)), u.out); }
      await page.evaluate(() => { location.hash = '#/machines'; }); await sleep(2500); await page.screenshot({ path: `${W}/machines.png` });
      const machines = await page.locator('main').innerText(); console.log(`NOTE  Machines: ${machines.replace(/\s+/g, ' ').slice(0, 700)}`);
      for (const f of ['desk-hub', 'desk-node', 'lin-node']) { const l = logOf(f).split('\n').filter((x) => /panicked|corrupt/i.test(x)); check(`${f}: no panic in its log`, !l.length, l.join('\n')); }
    };

    // A first try that fails: the new hub takes the store and serves, then answers nothing more. The old hub's supervisor waits its
    // minute, puts the old program back and starts it, on the store the new one had. The program's file is here a stand-in of two turns:
    // the first ends as a hub that hands over to an update, the second is the new hub, without the word to its supervisor that it is up.
    // It is a shell script; on Windows, which starts only programs, the same made by the C# compiler that comes with Windows.
    const hangs = async () => {
      console.log(`\n######## desk: ${NEW} hangs as the hub and is put back by itself`);
      const prog = desk.service, kept = await rowsOf(), run = `${desk.home}/run`, said = `${W}/hang.log`, mine = sha256(prog);
      fs.copyFileSync(prog, `${prog}.previous`);
      if (!WIN) fs.writeFileSync(`${prog}.next`, `#!/bin/sh
if [ ! -e '${W}/hang.1' ]; then
  : > '${W}/hang.1'; umask 077
  printf 'version=%s\\nsha256=%s\\nprevious=%s\\n' '${NEW}' '${sha256(`${P}/new${EXE}`)}' '${prog}.previous' > '${run}/hub.update'
  exit 75
fi
env -u AGORA_SUPERVISOR -u AGORA_SUPERVISOR_PID -u AGORA_PROGRAM '${P}/new' "$@" & hub=$!
echo "new $hub" >> '${said}'
while [ ! -e '${W}/hang.2' ]; do sleep 0.1; done
kill -9 $hub; wait $hub 2>/dev/null; echo hangs >> '${said}'
exec sleep 600
`, { mode: 0o755 });
      else {
        fs.writeFileSync(`${W}/hang.cs`, `using System; using System.Diagnostics; using System.IO; using System.Threading;
class Hub {
  static int Main(string[] args) {
    if (!File.Exists("${W}/hang.1")) {
      File.WriteAllText("${W}/hang.1", "");
      File.WriteAllText("${run}/hub.update", "version=${NEW}\\nsha256=${sha256(`${P}/new${EXE}`)}\\nprevious=" + Environment.GetEnvironmentVariable("AGORA_PROGRAM") + ".previous\\n");
      return 75;
    }
    var hub = new ProcessStartInfo("${P}/new${EXE}", "\\"" + string.Join("\\" \\"", args) + "\\"") { UseShellExecute = false, CreateNoWindow = true };
    foreach (var name in new[] { "AGORA_SUPERVISOR", "AGORA_SUPERVISOR_PID", "AGORA_PROGRAM" }) hub.EnvironmentVariables.Remove(name);
    using (var p = Process.Start(hub)) {
      File.AppendAllText("${said}", "new " + p.Id + "\\n");
      while (!File.Exists("${W}/hang.2")) Thread.Sleep(100);
      p.Kill(); p.WaitForExit();
    }
    File.AppendAllText("${said}", "hangs\\n");
    Thread.Sleep(600000);
    return 0;
  }
}
`);
        execFileSync(`${process.env.SystemRoot}/Microsoft.NET/Framework64/v4.0.30319/csc.exe`, ['/nologo', `/out:${prog}.next`, `${W}/hang.cs`], { windowsHide: true });
        fs.renameSync(prog, `${prog}.was`); // a running program can be moved, not replaced
      }
      fs.renameSync(`${prog}.next`, prog);
      const at = Date.now(), old = +read(`${run}/hub.version`).split(' ')[1]; process.kill(old, 'SIGKILL');
      const served = await until(async () => read(said).includes('new ') && await listening(), 60, 50); await sleep(1500); // the killed hub is a crash, which its supervisor waits 30 s after
      fs.writeFileSync(`${W}/hang.2`, ''); check(`put back: ${NEW} had the store and served before it hung`, !!served && !!await until(() => read(said).includes('hangs'), 10), logOf('desk-hub').slice(-900));
      check(`put back: the hub's program is ${OLD} again`, !!await until(() => sha256(prog) === mine, 100), logOf('desk-hub').slice(-900));
      const up = await desk.runs('hub', OLD, at) && await until(listening, 30); check(`put back: ${OLD} serves again on the store ${NEW} had`, !!up, logOf('desk-hub').slice(-900));
      if (!up) throw new Error('the hub that was put back does not serve');
      console.log(`TIME  the hub was away for ${Date.now() - at} ms, 30 s of it the wait after a crash and a minute the wait for the new one`);
      await until(() => !shut, 60); await sleep(4000); check('put back: the open window is connected again by itself', !shut);
      const now = await rowsOf(kept), keys = Object.keys(kept).filter((k) => /:(events|user_settings|settings|users|devices|audit)$/.test(k));
      check(`put back: nothing written before is lost (${keys.map((k) => `${k} ${kept[k].size}`).join(', ')})`, keys.length > 2 && keys.every((k) => !lost(kept[k], now[k]).length), JSON.stringify(keys.map((k) => lost(kept[k], now[k])[0])));
      check('put back: the same agent processes', agents() === was, `${was} / ${agents()}`); await messages('put back'); await look('put back');
    };

    // The card of a project with a checkout on one machine only: up to 0.3.101 its node forgets it when it ends.
    const heldRow = async (k) => { const c = client(desk, a[k], `${desk.home}/prog/agora${EXE}`); const l = await c.call('task_list', {}); c.end(); const row = JSON.parse(l).find?.((x) => x.title === `held-${k}.`); return row ? `${row.status} ${row.owner}` : `no such card in ${l}`; };
    const soloCard = async (title) => { const c = client(desk, a.solo); console.log(`NOTE  a card on one machine's board: ${await c.call('task_create', { title })}`); c.end(); };
    const soloKept = async (name, title, left) => {
      const c = client(desk, a.solo, `${desk.home}/prog/agora${EXE}`), l = await c.call('task_list', {}), there = l.includes(title); c.end();
      if (newer(left, '0.3.101')) check(`${name}: the card of a project on one machine is on its board`, there, l);
      else console.log(`KNOWN ${name}: ${left} forgets the card of a project on one machine when it ends: ${there ? 'there' : 'lost, as known'}`);
    };
    // An agent whose `since` went past an item it was never handed, and which then read `above` more (t-15601). Up to 0.3.104 nothing hands
    // it that item; its node keeps a mark right before it and forgets, when it ends, what was read above.
    const crossed = {};
    const cross = async (k, above) => {
      const c = client(desk, a[k]), from = ['p1', 'p0', 'q'].map((f) => client(desk, a[f])), say = (i, body) => from[i % 3].call('send_message', { to: a[k], body: `${k}-${body}.` });
      await say(0, 'read'); const first = await c.call('inbox', {}); await say(0, 'skipped');
      const own = /m-\d+/.exec(await c.call('send_message', { to: a.p1, body: `${k}-own.` }))[0]; for (let i = 0; i < above; i++) await say(i, `above-${i}`);
      const page = await c.call('inbox', { since: own, limit: 100 }), late = newer(OLD, '0.3.104'); crossed[k] = above; c.end(); for (const f of from) f.end();
      check(`before the update ${k} reads the ${above} above a message its since passed over${late ? ', and that one' : ''}`, first.includes(`${k}-read.`) && aboveIn(page) === above && page.includes(`${k}-skipped.`) === late, page);
    };
    const aboveIn = (page) => (page.match(/above-\d+\./g) ?? []).length;
    // The second part of an `inbox` answer (docs/specs/mesh-tools.md), {} without one.
    const second = (page) => { const i = page.lastIndexOf('] {'); return i < 0 ? {} : JSON.parse(page.slice(i + 2)); };
    // Its first look after the update: more than a page above is told of once and shown on request, a page or less comes once more.
    const lookBack = async (name, k) => {
      const above = crossed[k], c = client(desk, a[k]), from = client(desk, a.p1), told = !newer(OLD, '0.3.104') && above > 20, more = !newer(OLD, '0.3.104') && !told;
      await from.call('send_message', { to: a[k], body: `${k}-new.` }); from.end(); await sleep(300);
      const page = await c.call('inbox', {}), part = second(page);
      check(`${name}: ${k} gets its new message${more ? `, the one passed over and the ${above} above it` : ' and nothing it had read'}`, page.includes(`${k}-new.`) && !page.includes(`${k}-read.`) && page.includes(`${k}-skipped.`) === more && aboveIn(page) === (more ? above : 0), page);
      check(`${name}: ${k} is told of ${told ? above + 1 : 'none'} passed over`, (part.passed_over ?? 0) === (told ? above + 1 : 0), JSON.stringify(part));
      if (told) { const old = await c.call('inbox', { since: part.passed_over_after, limit: 100 }); check(`${name}: ${k} finds it where it was told to look`, old.includes(`${k}-skipped.`) && !old.includes(`${k}-read.`), old); }
      const again = second(await c.call('inbox', {})); check(`${name}: ${k} is told once and has none left`, !again.passed_over && !again.unread_left, JSON.stringify(again)); c.end();
    };
    const updated = async () => {
      await look('before'); await top('before'); await messages('before'); was = agents(); check('all fourteen agent processes', was.split(',').length === 14, was);

      await hangs();

      console.log(`\n######## desk: the hub, then its node; lin stays on ${OLD}`);
      // The message for `q` and `lq` waits unread behind the notice of a role, which up to 0.3.99 hid it, and itself, from the next start.
      for (const [k, m] of [['q', desk], ['lq', lin]]) { const r = await desk.agora('team', 'role', `id:${PROJECT}`, `${m.id}/${a[k]}`, 'developer', '--hub-dir', `${W}/desk/hub`); check(`${m.id}'s ${k} gets a role`, r.code === 0, r.out); }
      await sleep(4000);
      const unread = { busy: a.busy }; // the one whose held turn ends meanwhile
      for (const [k, m, f, to] of [['q', desk, 'p1', a.q], ['lq', lin, 'p1', `lin/${a.lq}`]]) { const c = client(desk, a[f]); console.log(`NOTE  left unread for ${m.id}'s ${k}: ${await c.call('send_message', { to, body: `unread-${k}.` })}`); c.end(); }
      // Two cards in an agent's hand: one on the board the machines share, one on the board only desk has.
      for (const k of ['p1', 'solo']) { const c = client(desk, a[k]); const made = await c.call('task_create', { title: `held-${k}.` }); await c.call('task_claim', { task_id: /"task_id":"([^"]+)"/.exec(made)?.[1] ?? '' }); c.end(); }
      const held = { p1: await heldRow('p1'), solo: await heldRow('solo') };
      check('before: two agents hold a card, one on the shared board and one on a board of one machine', Object.values(held).every((x) => /^claimed .*agent-/.test(x)), JSON.stringify(held));
      { const c = client(desk, a.p1); console.log(`NOTE  a card: ${await c.call('task_create', { title: 'rehearsal-card' })}`); console.log(`NOTE  a lease: ${await c.call('lease_acquire', { paths: ['src/held.txt'], ttl_s: 3600 })}`); c.end(); }
      await soloCard('solo-before'); await cross('s1', 24); await cross('s2', 24); await cross('s3', 5);
      await sleep(3000); const kept = await rowsOf(), book = files();
      for (const [k, m] of [['q', desk], ['lq', lin]]) { const f = Object.values(book[m.id].inboxes).find((x) => x.includes(`unread-${k}.`)) ?? '', i = f.indexOf('"kind":"team"'); check(`before the update ${m.id} keeps ${k}'s message behind the role notice`, i > 0 && i < f.indexOf(`unread-${k}.`), f.slice(0, 600)); }
      const first = await hold(desk, 'p0'); await update(desk); gaps.length = 0; off.length = 0; shut = 0;
      const at = Date.now(); await desk.restart('hub'); check(`mixed: desk's hub runs ${NEW}`, await desk.runs('hub', NEW, at)); await until(listening, 120);
      await until(() => !shut && off.length, 40); await sleep(3000);
      console.log(`TIME  the hub's port closed for ${gaps.join(', ')} ms`); console.log(`TIME  the window without a connection for ${off.join(', ')} ms`); check('mixed: the open window is connected again by itself', !shut && off.length > 0);
      const before = +read(`${W}/tick-desk`); await node(desk, 'mixed');
      same('mixed'); await wake(first, a.p0, 'mixed'); await messages('mixed'); await look('mixed'); check('mixed: the program in the terminal went on', +read(`${W}/tick-desk`) > before); await clean(desk, 'mixed'); await clean(lin, 'mixed');
      if (!newer('0.3.112', NEW)) await pictured(lin, 'mixed', !newer('0.3.112', OLD));
      // The 48 that two of them had read and their node forgot: the window's number does not count them.
      await page.evaluate(() => { location.hash = '#/agents'; }); const unreadIn = async () => +/(\d+) unread/.exec((await page.locator('body').innerText()).split('\n').reverse().join('\n'))?.[1];
      const number = await until(async () => { const n = await unreadIn(); return n < 24 && `${n}`; }, 10); check(`mixed: the window's number of unread messages counts none of them (${number ?? await unreadIn()})`, !!number);
      await lookBack('mixed', 's1'); await lookBack('mixed', 's3');

      console.log('\n######## lin follows');
      const second = await hold(lin, 'lp'); await update(lin); await node(lin, 'both new');
      same('both new'); await wake(second, `lin/${a.lp}`, 'both new'); await messages('both new'); await clean(lin, 'both new'); await look('both new');
      if (!newer('0.3.112', NEW)) await pictured(lin, 'both new', true);
      fs.writeFileSync(`${desk.proj}/go.txt`, 'yes'); // the turn held since before the update may end
      const ended = await until(async () => { const t = await see(desk, 'busy'); return t.includes('FINISHED') && t; }, 20); check('the turn that ran over the update ends', !!ended);
      await desk.agora('agent', 'prompt', a.chat, 'hello-after'); check('a chat answers after the update', !!await until(async () => ((await see(desk, 'chat')).match(/hello-after/g) ?? []).length > 1, 15));
      await top('both new');
      // An agent started with the new version waits over the next restart of its node without an error (docs/specs/mesh-tools.md).
      a.fresh = await desk.start('peer'); await sleep(1500);
      const from = client(desk, a.p1); await from.call('send_message', { to: a.fresh, body: 'first' }); from.end(); // a wait goes on only from a message it names
      const third = await hold(desk, 'fresh', `${P}/new${EXE}`);
      await node(desk, 'the next restart'); await wake(third, a.fresh, 'the next restart', true);
      // The update after this one is done by the new version's own `agora update`: here it takes its own version again, asked for by name.
      if (OLD !== NEW) {
        const prog = `${lin.home}/prog/agora${EXE}`, wing = `${lin.home}/prog/wing`; const u = await lin.inTerminal(`agora update --version ${NEW}`);
        check(`the new version's own agora update takes ${NEW}`, u.code === 0 && sha256(prog) === sha256(`${P}/new${EXE}`), u.out);
        if (WIN) console.log('NOTE  the second name, `wing`, is made in a terminal only: not looked at here'); else if (newer(NEW, '0.3.98')) { const w = await lin.inTerminal('wing --version'); check('it makes the second name, `wing`, and that runs', w.code === 0 && w.out.includes(NEW) && fs.realpathSync(wing) === fs.realpathSync(prog), w.out); }
        const again = await lin.inTerminal('agora update'); check('agora update on the newest version says so', again.code === 0 && again.out.includes(NEW), again.out);
        // An agent that is stopped while it does not answer takes some seconds to end, and the node goes meanwhile (t-14149): it stays stopped.
        const slow = await lin.start('chat'); await sleep(1500); await lin.agora('agent', 'prompt', slow, 'hold:BUSY'); await sleep(1500);
        const stop = lin.agora('agent', 'stop', slow); await sleep(700); await node(lin, 'after its own update', NEW, [slow]); const said = await stop;
        const left = (await lin.agora('agent', 'list')).out.split('\n').filter((l) => l.startsWith(`${slow}\t`)).join(); check(`an agent whose stop the restart cut short stays stopped (the stop said: ${said.out.split('\n')[0]})`, !!slow && !/\t(running|interrupted)\b/.test(left), left);
        await look('after its own update');
      }
      await lookBack('after more restarts', 's2'); await more(unread, kept, book, held);
      for (const f of ['desk-hub', 'desk-node', 'lin-node']) { const l = logOf(f).split('\n').filter((x) => /panicked|corrupt/i.test(x)); check(`${f}: no panic in its log`, !l.length, l.join('\n')); }
    };
    // Every row of every table of the hub's and both nodes' databases, as text. A table of over 100,000 rows is not held: it is its number
    // of rows, its last row's number and one hash over its rows in their order, up to the last row that `kept` names.
    const rowsOf = async (kept = {}) => {
      const { DatabaseSync } = await import('node:sqlite'); const all = {};
      // A shared board's row ends with the event it was written through, which only goes on; all else in it must stay.
      const row = (r) => JSON.stringify(String(r.key).startsWith('board.id:') && r.value instanceof Uint8Array ? { ...r, value: Buffer.from(Buffer.from(r.value).toString('latin1').replace(/,"through":\d+\}$/, '}'), 'latin1') } : r, (k, v) => (v?.type === 'Buffer' ? Buffer.from(v.data).toString('hex') : v instanceof Uint8Array ? Buffer.from(v).toString('hex') : typeof v === 'bigint' ? String(v) : v));
      const find = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => e.isDirectory() ? find(`${d}/${e.name}`) : e.name.endsWith('.db') ? [`${d}/${e.name}`] : []);
      for (const f of [...find(`${W}/desk`), ...find(`${W}/lin`)]) {
        const db = new DatabaseSync(f, { readOnly: true });
        try {
          for (const { name } of db.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'").all()) {
            const key = `${f.slice(W.length + 1)}:${name}`, { n } = db.prepare(`SELECT count(*) AS n FROM "${name}"`).get();
            if (n <= 100_000 && !kept[key]?.sha) { all[key] = new Set(db.prepare(`SELECT * FROM "${name}"`).all().map(row)); continue; }
            const upto = kept[key]?.upto ?? db.prepare(`SELECT max(rowid) AS m FROM "${name}"`).get().m, hash = createHash('sha256'); let size = 0;
            for (const x of db.prepare(`SELECT * FROM "${name}" WHERE rowid <= ? ORDER BY rowid`).iterate(upto)) { hash.update(row(x)); hash.update('\n'); size++; }
            all[key] = { upto, size, sha: hash.digest('hex') };
          }
        } finally { db.close(); }
      }
      return all;
    };
    // What a person has read (`read_marks`) goes on while their window is open: a later version of it is as good when it still has every
    // mark, none of them earlier.
    const marksWentOn = (x, now) => {
      const row = JSON.parse(x); if (row.key !== 'read_marks' || !row.user_id) return false;
      const later = [...now ?? []].map((y) => JSON.parse(y)).find((y) => y.key === row.key && y.user_id === row.user_id);
      if (!later || later.version <= row.version) return false;
      const marks = (r) => JSON.parse(Buffer.from(r.value, 'hex').toString()), had = marks(row), has = marks(later);
      return ['seen', 'cleared'].every((k) => Object.entries(had[k] ?? {}).every(([id, at]) => has[k]?.[id] >= at));
    };
    // A hub after 0.3.105 writes into a shared board's head the number of its own last event (`hub_seq`, t-15684), which only goes on;
    // nothing else of it may differ.
    const headNumbered = (x, now) => {
      const row = JSON.parse(x); if (!/^board\.id:/.test(row.key ?? '') || !newer(NEW, '0.3.105')) return false;
      const later = [...now ?? []].map((y) => JSON.parse(y)).find((y) => y.key === row.key);
      const head = (r) => /^(\0agora-board-by-card-v1\0)(\{.*\})$/s.exec(Buffer.from(r?.value ?? '', 'hex').toString()), had = head(row), has = head(later);
      if (!had || !has) return false;
      const { hub_seq: number, ...rest } = JSON.parse(has[2]), { hub_seq: before = 0, ...was } = JSON.parse(had[2]);
      return Number.isInteger(number) && number > 0 && number >= before && JSON.stringify(rest) === JSON.stringify(was);
    };
    // What is in `then` and not, as it was, in `now`: how many rows, and one of them.
    const lost = (then, now) => {
      if (then.sha) return now?.sha === then.sha && now.size === then.size ? [] : [`${then.size} rows up to ${then.upto}, now ${now?.size}, ${now?.sha === then.sha ? 'the same' : 'another'} hash`];
      return [...then].filter((x) => !now?.has?.(x) && !marksWentOn(x, now) && !headNumbered(x, now));
    };
    // The nodes' own files: the ledger of agents by its agents, and the conversations, which only grow.
    const files = () => Object.fromEntries([desk, lin].map((m) => { const d = `${m.home}/data`; return [m.id, { ledger: read(`${d}/sessions/ledger.json`), talks: Object.fromEntries(fs.readdirSync(`${d}/transcripts`).map((f) => [f, read(`${d}/transcripts/${f}`)])), inboxes: Object.fromEntries(fs.readdirSync(`${d}/inboxes`).filter((f) => !f.includes('.')).map((f) => [f, read(`${d}/inboxes/${f}`)])) }]; }));
    const more = async (unread, kept, book, held) => { const busyId = unread.busy;
      // Known (fixed after 0.3.99): that version's start reads an inbox up to a role or task notice only, and writes it anew without the rest.
      const hides = (version) => !newer(version, '0.3.99');
      const grown = (name, version) => { const now = files(); for (const m of ['desk', 'lin']) { const n = now[m], b = { ...book[m] };
        if (hides(version)) b.inboxes = Object.fromEntries(Object.entries(b.inboxes).filter(([, x]) => !/unread-l?q\./.test(x)));
        for (const k of ['talks', 'inboxes']) check(`${name}: ${m}'s ${Object.keys(b[k]).length} ${k} begin as before`, Object.entries(b[k]).every(([f, x]) => (n[k][f] ?? '').startsWith(x)), JSON.stringify(Object.entries(b[k]).filter(([f, x]) => !(n[k][f] ?? '').startsWith(x)).map(([f, x]) => [f, x.slice(0, 200), (n[k][f] ?? '').slice(0, 200)])));
        const rows = (s) => { const d = JSON.parse(s); const l = Array.isArray(d) ? d : Object.values(d).find((v) => Array.isArray(v)) ?? d; return Array.isArray(l) ? l : Object.values(l); };
        const then = rows(b.ledger), late = rows(n.ledger), changed = {}; let gone = 0;
        for (const x of then) { const y = late.find((z) => z.agent_id === x.agent_id && z.run === x.run); if (!y) gone++; else for (const k of Object.keys(x)) if (JSON.stringify(x[k]) !== JSON.stringify(y[k])) (changed[k] ??= []).push(`${x.agent_id} ${JSON.stringify(x[k])} -> ${JSON.stringify(y[k])}`.slice(0, 120)); }
        delete changed.updated_at_ms; if (m === 'desk' && changed.last_state?.length === 1 && changed.last_state[0].startsWith(`${busyId} "working" -> "idle"`)) delete changed.last_state; check(`${name}: ${m}'s ledger has its ${then.length} agents, only the time of update differs and the state of the one whose turn ended`, !gone && !Object.keys(changed).length, `${gone} gone; ${JSON.stringify(changed)}`); } };
      const compare = async (name) => {
        const now = await rowsOf(kept);
        for (const [k, v] of Object.entries(kept)) { const gone = lost(v, now[k]); if (gone.length) console.log(`ROWS  ${name}: ${k}: ${gone.length} of ${v.size} changed or gone, e.g. ${gone[0].slice(0, 260)}`); }
        const same = (what, keys, least) => check(`${name}: ${what} (${keys.map((k) => `${k} ${kept[k].size}`).join(', ')})`, keys.length > 0 && keys.reduce((n, k) => n + kept[k].size, 0) >= least && keys.every((k) => !lost(kept[k], now[k]).length), JSON.stringify(keys.map((k) => lost(kept[k], now[k])[0])));
        same('every event recorded before the update is there unchanged', Object.keys(kept).filter((k) => /:events$/.test(k)), 50 + events);
        same('the settings are as before', Object.keys(kept).filter((k) => /:(user_)?settings$/.test(k)), 1);
      };
      const post = async (name, version) => {
        for (const k of ['p1', 'solo']) { const now = await heldRow(k); check(`${name}: ${k === 'p1' ? 'the card on the shared board' : 'the card on the board of one machine'} is still in its agent's hand (${held[k]})`, now === held[k], now); }
        for (const [k, m] of [['q', desk], ['lq', lin]]) { const c = client(m, a[k], `${m.home}/prog/agora${EXE}`); const i = await c.call('inbox', {}); const role = i.indexOf('"team"'), at = i.indexOf(`unread-${k}.`);
          if (hides(version)) console.log(`KNOWN ${name}: ${version} loses an unread message behind a role notice at its start; ${m.id}'s ${k}: ${at < 0 ? 'lost, as known' : 'there'}`);
          else check(`${name}: the message left unread for ${m.id}'s ${k} is in its inbox, behind the role notice`, role >= 0 && role < at, i);
          c.end(); }
        const c = client(desk, a.p1, `${desk.home}/prog/agora${EXE}`); const l = await c.call('task_list', {}); check(`${name}: the card is on the board`, l.includes('rehearsal-card'), l); const w = await c.call('workspace_status', {}); check(`${name}: the lease is held`, w.includes('src/held.txt'), w); c.end(); };
      await post('after the update', NEW); await soloKept('after the update', 'solo-before', OLD); await soloCard('solo-after'); await compare('after the update'); grown('after the update', NEW);
      // As a person without a login service does it: `agora down`, then `agora`.
      console.log('\n######## desk: agora down, then agora'); const procs = agents();
      const byHand = async (m, name, version) => { const expected = await runningIds(m); const at = Date.now(); const d = await m.typed('down'); check(`${name}: ${m.id}'s agora down exits 0`, d.code === 0, d.out); check(`${name}: ${m.id}'s agents live while its services are down`, agents() === procs, `${procs} / ${agents()}`);
        const u = await m.typed('--ui', 'none'); check(`${name}: ${m.id}'s agora starts again`, u.code === 0, u.out); await waitForAgents(m, expected, name); console.log(`TIME  ${m.id} away for ${Date.now() - at} ms by hand`); check(`${name}: ${m.id}'s node runs ${version}`, await m.runs('node', version, at)); await sleep(5000); };
      await byHand(desk, 'by hand', NEW); check('by hand: the same agent processes', agents() === procs, `${procs} / ${agents()}`); await messages('by hand'); await look('by hand'); await soloKept('by hand', 'solo-after', NEW);
      if (!back || OLD === NEW) return console.log('NOTE  the way back is left out: the old version has no release of its own to ask for');
      console.log(`\n######## back to ${OLD}`);
      for (const m of [lin, desk]) { const u = await m.typed('update', '--version', OLD); check(`back: ${m.id}: agora update --version ${OLD} is taken`, u.code === 0 && sha256(`${m.home}/prog/agora${EXE}`) === sha256(OLD_PROGRAM), u.out); await byHand(m, `back`, OLD); }
      check('back: the same agent processes', agents() === procs, `${procs} / ${agents()}`);
      await messages('back'); await look('back'); await post('back', OLD); await compare('back'); grown('back', OLD);
      { const n = await desk.start('peer'); check('back: the old version starts a new agent', !!n); await sleep(1500); const c = client(desk, a.p1, `${desk.home}/prog/agora${EXE}`), d = client(desk, n, `${desk.home}/prog/agora${EXE}`); await c.call('send_message', { to: n, body: 'mail-old.' }); check('back: and it gets a message', !!await until(async () => (await d.call('inbox', {})).includes('mail-old.'), 15, 400)); c.end(); d.end(); }
      await desk.typed('status'); await desk.typed('doctor'); await lin.typed('status');
      console.log(`NOTE  the agents after going back:\n${(await desk.agora('agent', 'list')).out}\n${(await lin.agora('agent', 'list')).out}`);
    };
    // --flow: what a person's signed flows (ADR-0169) had under way when the update came. Four on each of two boards, the one both
    // machines share (its hub runs them) and one that desk alone keeps; each has one card, standing at another place. The shared board has
    // a fifth, `lone`, whose one agent is on lin: it goes on while lin is older than the hub, and one of its cards is stopped then.
    // Two more start on the way: `many` (several cards at once) under the new hub, `again` (a reviewer's no) on two new machines;
    // `tested` (several cards and a check) is tried on lin before its update, and stopped.
    const flowAcross = async () => {
      const flat = (x) => (typeof x === 'string' ? x : JSON.stringify(x) ?? '').replace(/\s+/g, ' ');
      const step = (id, kind, rest) => `[[steps]]\nid = "${id}"\nkind = "${kind}"\n${rest}\n`;
      const HANDS = 3, TASKS = { many: 10, lone: 10 }, /* the tasks a flow may take, where the setup's own three are too few */ reads = (name) => name === 'read' || name === 'again', slot = (name) => (name === 'lone' || name === 'tested' ? 'communications' : 'developer');
      const text = (name) => `format = 1\nname = "${name}"\n${name === 'many' || name === 'tested' ? `at_once = ${HANDS}\n` : ''}slots = ["${slot(name)}"${reads(name) ? ', "reviewer"' : ''}]\n\n${[
        step('take', 'take', `column = "todo"\nlabel = "${name}"\nnext = "give"`), step('give', 'give', `slot = "${slot(name)}"\nnext = "wait"`),
        step('wait', 'wait', `for = "reported"\nnext = "${reads(name) ? 'give-reader' : name === 'tested' ? 'check' : 'ask'}"`),
        ...(name === 'tested' ? [step('check', 'check', 'argv = ["git", "--version"]\nnext = "branch"'), step('branch', 'branch', 'if_true = "ask"\nif_false = { to = "give", note = "The check failed.", max = 1 }')] : []),
        ...(reads(name) ? [step('give-reader', 'give', 'slot = "reviewer"\nnext = "wait-reader"'), step('wait-reader', 'wait', `for = "reported"\nnext = "ask"${name === 'again' ? '\ngiven_back = { to = "give", note = "The reviewer said no.", max = 2 }' : ''}`)] : []),
        step('ask', 'ask', 'for = "review"\nnext = "tell"'), step('tell', 'message', `to = "leader"\ntext = "The ${name} card passed."\nnext = "take"`)].join('\n')}`;
      const NAMES = ['held', 'read', 'asked', 'back'];
      const boards = [{ id: PROJECT, name: 'shared', where: [[desk, desk.proj], [lin, lin.proj]] }, { id: SOLO, name: 'own', where: [[desk, `${W}/p-solo`], [desk, `${W}/p-solo`]] }];
      const team = async (...args) => { const x = await desk.agora('team', ...args, '--hub-dir', `${W}/desk/hub`); if (x.code) console.log(`team ${args.join(' ')}: ${x.out}`); return x; };
      // An agent's call on its board, by the program its machine runs now.
      const ask = async (who, name, args = {}) => { const c = client(who.m, who.a, `${who.m.home}/prog/agora${EXE}`); try { const x = await c.call(name, args); try { return JSON.parse(x); } catch { return x; } } finally { c.end(); } };
      const task = async (b, id) => (await ask(b.leader, 'task_list', { task_id: id }))?.[0] ?? {};
      const holder = (b, owner) => b.people.find((x) => owner === x.a && x.m === desk || owner === `${x.m.id}/${x.a}`);
      // All of a board's cards, by what stands on them; a time that only says when it was looked at is left out.
      const standing = async (b) => Object.fromEntries((await ask(b.leader, 'task_list', { status: 'all' }).then((x) => (Array.isArray(x) ? x : ask(b.leader, 'task_list')))).map((t) => [t.task_id, JSON.stringify(t.reviews ? { ...t, stage: undefined } : t)]).sort()); // a release after 0.3.110 marks the review card a flow gave as To do (t-17137)
      // How often an agent was given a card: its title stands in each prompt, and prompts are in the conversations the nodes keep.
      const prompts = (title) => [desk, lin].flatMap((m) => { const d = `${m.home}/data/transcripts`; return fs.existsSync(d) ? fs.readdirSync(d).map((f) => read(`${d}/${f}`).split(`title: ${title}`).length - 1) : []; }).reduce((x, y) => x + y, 0);

      const boardOf = async (b) => {
        await page.evaluate(() => { location.hash = '#/'; }); for (let i = 0; i < 3 && await page.getByRole('dialog').count(); i++) await page.keyboard.press('Escape'); await sleep(800);
        const icon = page.locator('nav.shell-bar').getByRole('button', { name: /^Projects\b/ }); if (await icon.getAttribute('aria-current') !== 'page' || await icon.getAttribute('aria-expanded') === 'false') await icon.click();
        await page.locator('aside.shell-side button').filter({ hasText: /^All projects/ }).first().click();
        const cards = page.locator(`button[data-project-id="id:${b.id}"]:visible`); await cards.first().waitFor({ timeout: 30000 });
        await (b.name === 'own' ? cards.filter({ hasNotText: /machine/ }) : cards).first().click(); await page.locator('[data-project-tab="tasks"]').first().click(); await sleep(500);
      };
      const flowPage = async (b) => { await boardOf(b); await page.locator('[data-project-tab="flow"]').waitFor({ timeout: 30000 }); await page.locator('[data-project-tab="flow"]').click(); const f = page.locator('[data-flow-page]').first(); await f.waitFor(); await sleep(1000); return f; };
      const setup = page.locator('[data-flow-setup]'), why = async () => flat(await setup.locator('[data-flow-setup-reason]').innerText().catch(() => ''));
      const enable = async (b, name, first, when = 'before') => {
        const f = await flowPage(b); if (first) await f.locator('[data-flow-setup-open]').click(); else { const add = page.getByRole('button', { name: 'Add a flow…', exact: true }).first(); await add.waitFor({ timeout: 30000 }); await add.click(); }
        await setup.waitFor();
        const on = setup.locator('[data-flow-review-on]'); await sleep(1000);
        if (await on.count()) { await on.click(); await page.locator('[data-review-confirm="on"] [data-review-confirm-go]').click(); await until(async () => !await on.count(), 15); await page.keyboard.press('Escape'); await setup.waitFor({ state: 'detached' }).catch(() => {}); return enable(b, name, first, when); }
        await setup.locator('[data-flow-edit-text]').first().click(); const area = setup.locator('[data-flow-text]'); await area.waitFor(); await area.fill(text(name)); await setup.locator('[data-flow-edit-text]').first().click();
        if (TASKS[name]) await setup.locator('[data-flow-limit="tasks"]').selectOption(String(TASKS[name])); const start = setup.locator('[data-flow-start]'); await until(async () => !await start.isDisabled(), 15); if (await start.isDisabled()) throw new Error(`${b.name}: ${name} cannot be started: ${await why()}`);
        await start.click(); await page.locator('[data-flow-sign-confirm] [data-flow-sign-go]').click(); await setup.waitFor({ state: 'detached', timeout: 30000 }).catch(() => {});
        check(`${when}: the ${b.name} board takes the signed flow ${name}`, !await setup.count(), await setup.innerText().catch(() => ''));
      };
      const card = (id) => page.locator(`[data-task-id$='/${id}']:visible, [data-task-id$='"${id}"]']:visible`).first(); // the shared board: project/card; a machine's own: JSON
      const toDo = async (b, id) => {
        await boardOf(b); await card(id).waitFor({ timeout: 30000 }); await card(id).click({ button: 'right' });
        const items = page.locator('[role=menu] [role^=menuitem]'); await items.filter({ hasText: 'Move to' }).first().click(); await items.filter({ hasText: 'To do' }).first().click(); await sleep(500);
      };
      const accept = async (b, id, name) => {
        await boardOf(b); const c = card(id); await c.waitFor({ timeout: 30000 }); const report = c.getByRole('button', { name: 'Read report', exact: true }); if (await report.count()) await report.first().click();
        const yes = c.getByRole('button', { name: 'Accept', exact: true }), there = await until(async () => await yes.count() && !await yes.first().isDisabled(), 30); if (there) await pressAnswer(yes.first());
        check(`${name}: the person's Accept takes the card to Done`, !!there && !!await until(async () => (await task(b, id)).status === 'done', 30), flat(await task(b, id)));
      };
      const inForce = async (b, name) => { const f = await flowPage(b), rows = page.locator('[data-flow-list-row]'); await until(async () => await rows.count() === b.names.length, 20); const shown = (await rows.allInnerTexts()).map(flat); check(`${name}: the ${b.name} board shows its ${b.names.length} flows in force`, await f.getAttribute('data-flow-page') === 'enabled' && b.names.every((n) => shown.some((x) => x.includes(n))), shown.join(' | ')); await page.screenshot({ path: `${W}/${name.replace(/\W+/g, '-')}-${b.name}-flows.png` }); };
      const given = async (b, id, name, not) => { const t = await until(async () => { const x = await task(b, id); return x.status === 'claimed' && x.owner && x; }, 60); const h = t && holder(b, t.owner); check(`${name}: the flow gives the card to one of its agents`, !!h && h !== not, flat(await task(b, id))); return h; };
      const report = async (b, h, id, name) => { const x = h ? await ask(h, 'task_complete', { task_id: id, summary: 'done' }) : 'nobody holds it'; check(`${name}: its agent reports it`, !/error|refused|not_/.test(flat(x)), flat(x)); return until(async () => (await task(b, id)).status === 'review', 30); };

      const newCard = async (b, title, label) => { const id = (await ask(b.leader, 'task_create', { title: `${b.name}-${title}.`, labels: [label] })).task_id; await toDo(b, id); return id; };
      const reload = async () => { await page.reload(); await page.locator('nav.shell-bar').waitFor({ timeout: 30000 }); await sleep(2000); };
      // The cards of `many` that are in an agent's hand, and who has them.
      const inHand = async (b, ids) => { const l = []; for (const id of ids) { const t = await task(b, id); if (t.status === 'claimed' && t.owner) l.push({ id, h: holder(b, t.owner), owner: t.owner }); } return l; };
      const several = async (b, name, prefix) => {
        const ids = []; for (let i = 1; i <= HANDS + 1; i++) ids.push(await newCard(b, `${prefix}-${i}`, 'many'));
        await until(async () => (await inHand(b, ids)).length >= HANDS, 60); await sleep(6000); const l = await inHand(b, ids);
        check(`${name}: the flow of ${HANDS} cards at once has ${HANDS} in hand, each at another agent, and one waits`, l.length === HANDS && new Set(l.map((x) => x.owner)).size === HANDS, flat(l.map((x) => [x.id, x.owner])));
        return { ids, l };
      };
      const flowWords = async (b, name) => { const f = await flowPage(b); const words = flat(await f.innerText()); console.log(`NOTE  ${name}: the Flow page (${await f.getAttribute('data-flow-page')}): ${words.slice(0, 2500)}`); await page.screenshot({ path: `${W}/${name.replace(/\W+/g, '-')}-flow-page.png` }); return words; };
      // The person returns a report with words (ADR-0125 Amendment E): the board keeps them, and the next agent's prompt has them when its
      // machine knows them; an older one gives the card without them.
      const heard = (words) => [desk, lin].flatMap((m) => { const d = `${m.home}/data/transcripts`; return fs.existsSync(d) ? fs.readdirSync(d).map((x) => read(`${d}/${x}`).split(words).length - 1) : []; }).reduce((x, y) => x + y, 0);
      const sendBack = async (b, id, words, name, box = true) => {
        await boardOf(b); const c = card(id); await c.waitFor({ timeout: 30000 }); const report = c.getByRole('button', { name: 'Read report', exact: true }); if (await report.count()) await report.first().click();
        if (box) { const say = c.locator('[data-review-note] textarea'), there = !!await until(async () => await say.count(), 30); check(`${name}: the person can say why it goes back`, there, await c.innerText()); if (there) await say.first().fill(words); }
        const no = c.getByRole('button', { name: 'Return to Backlog', exact: true }); await until(async () => await no.getAttribute('aria-disabled') !== 'true', 10); await pressAnswer(no);
        check(`${name}: the Return is taken`, !!await until(async () => (await task(b, id)).status === 'open', 30), flat(await task(b, id)));
      };
      const returned = async (b, label, name, knows) => {
        const words = `why-${b.name}-${label}-${knows ? 'new' : 'old'}`, id = await newCard(b, `${label}-said-${knows ? 'new' : 'old'}`, label);
        await report(b, await given(b, id, name), id, name);
        // On a machine's own board the window offers the words only when the hub says that the machine keeps them.
        let box = true; if (b.name === 'own') {
          offers.length = 0; await page.reload(); await page.locator('nav.shell-bar').waitFor({ timeout: 30000 }); await sleep(2000);
          if (!offers.length) throw new Error('the window was told of no machine what it offers'); box = offers.some((l) => l.includes('board.review_note.v1'));
          if (!box) console.log(`NOTE  ${name}: LEFT OUT, the words of a Return: the hub does not tell the window that a machine keeps them on its own board (board.review_note.v1)`);
        }
        await sendBack(b, id, words, name, box); await toDo(b, id); const h = await given(b, id, `${name}, after the Return`); await sleep(3000);
        const n = heard(words); if (!box) { /* said above */ } else if (knows) check(`${name}: the next prompt has the person's words`, n >= 1, `${n}`); else console.log(`NOTE  ${name}: the person's words are ${n ? '' : 'not '}in the prompt on lin, which runs ${OLD}`);
        await report(b, h, id, `${name}, second time`); await accept(b, id, `${name}, second time`);
      };
      // The flows lin was told are over. A machine older than `flow.stop_task.v1` reads the Stop of one card as the whole flow's.
      const overOnLin = () => { const l = []; const walk = (x) => { if (x && typeof x === 'object') for (const [k, v] of Object.entries(x)) { if (k === 'ended') l.push(v); else walk(v); } }; const text = read(`${lin.home}/data/hub-teams.json`); if (!text) throw new Error("lin keeps no team file"); walk(JSON.parse(text)); return JSON.stringify(l); };
      // While lin is older than the hub: its running flow goes on, one card of it is stopped, and a flow of several cards starts.
      const whileOlder = async (b) => {
        const at = (n) => `mixed, ${b.name} ${n}`, one = b.had.lone; check(`${at('lone')}: its agent is on lin`, one?.m === lin);
        await report(b, one, b.cards.lone, at('lone')); await accept(b, b.cards.lone, at('lone'));
        const second = await newCard(b, 'lone-2', 'lone'); check(`${at('lone')}: the flow goes on with its next card`, await given(b, second, at('lone, second card')) === one);
        const over = overOnLin(); await boardOf(b); await card(second).getByRole('button', { name: /^Details for / }).first().click();
        const stop = page.getByRole('dialog').first().locator('[data-flow-stop="task"]'); await stop.first().waitFor({ timeout: 30000 }); await stop.first().click();
        const sure = page.getByRole('dialog').getByRole('button', { name: /^Stop/ }).last(); await sure.waitFor(); await sure.click(); await sleep(4000);
        check(`${at('lone')}: one card's Stop is taken`, !await page.getByRole('dialog').first().locator('[role=alert]').count(), await page.getByRole('dialog').first().innerText().catch(() => '')); await page.keyboard.press('Escape');
        check(`${at('lone')}: lin, which knows no Stop of one card, is not sent one: no flow ended there`, overOnLin() === over, `${over} -> ${overOnLin()}`);
        const kept = await task(b, second); check(`${at('lone')}: the stopped card stays with its agent`, kept.status === 'claimed' && holder(b, kept.owner) === one, flat(kept));
        await report(b, one, second, at('lone, stopped card'));
        const third = await newCard(b, 'lone-3', 'lone'); check(`${at('lone')}: and lin still takes the flow's next card`, await given(b, third, at('lone, third card')) === one);
        await inForce(b, 'mixed'); await enable(b, 'many', false, 'mixed'); b.names.push('many');
        const m = await several(b, at('many'), 'many'), there = m.l.filter((x) => x.h?.m === lin), words = await flowWords(b, at('many')); check(`${at('many')}: the Flow page has words`, words.length > 0);
        console.log(`NOTE  ${at('many')}: ${there.length} of ${m.l.length} cards are on lin, which runs ${OLD}`);
        // All of them end here, so the hands are free for what follows.
        for (let i = 0; i < m.ids.length; i++) { const id = m.ids[i]; const h = await given(b, id, at(`many, card ${i + 1}`)); await report(b, h, id, at(`many, card ${i + 1}`)); await accept(b, id, at(`many, card ${i + 1}`)); }
        // ADR-0169 Amendment G: a machine from before 0.3.112 takes such a flow's gives and refuses its checks: the card pauses with a word, the
        // leader is told. A newer one runs the check, and the card waits for the person.
        await report(b, one, third, at('lone, third card')); await accept(b, third, at('lone, third card'));
        await returned(b, 'lone', at('a Return with words'), false);
        await enable(b, 'tested', false, 'mixed'); const t = await newCard(b, 'tested', 'tested'); check(`${at('tested')}: lin takes the give`, await given(b, t, at('tested')) === one);
        await ask(b.leader, 'inbox'); await report(b, one, t, at('tested')); await sleep(15000);
        await boardOf(b); await card(t).getByRole('button', { name: /^Details for / }).first().click(); const box = page.getByRole('dialog').first(), why = box.locator('[data-flow-pause-reason]');
        if (newer(OLD, '0.3.111')) { const passed = await until(async () => { const x = flat(await box.innerText()); return /Check passed/.test(x) && /waiting for your review/.test(x); }, 30);
          check(`${at('tested')}: the check runs on lin and the card waits for the person`, !!passed, flat(await box.innerText().catch(() => ''))); } else { const word = await until(async () => await why.count() && flat(await why.first().innerText()), 30); check(`${at('tested')}: the check is refused on lin and the card says why it paused`, !!word, flat(await box.innerText().catch(() => ''))); console.log(`NOTE  ${at('tested')}: the card says: ${word}`); }
        await page.screenshot({ path: `${W}/mixed-tested-card.png` }); await page.keyboard.press('Escape');
        if (!newer(OLD, '0.3.111')) { const told = await until(async () => { const l = flat(await ask(b.leader, 'inbox')); return new RegExp(`${t}\\b`).test(l) && l; }, 30); check(`${at('tested')}: the leader is told of it`, !!told, flat(await ask(b.leader, 'inbox'))); console.log(`NOTE  ${at('tested')}: the leader's inbox: ${String(told).slice(-1200)}`); }
        await flowPage(b); const row = page.locator('[data-flow-list-row]').filter({ hasText: 'tested' }); await row.first().locator('[data-flow-stop="flow"]').first().click();
        const yes = page.getByRole('dialog').getByRole('button', { name: /^Stop/ }).last(); await yes.waitFor(); await yes.click(); await sleep(4000); console.log(`NOTE  ${at('tested')}: after its Stop: ${flat(await page.locator('[data-flow-list-row]').allInnerTexts())}`);
        await sleep(3000); b.stood = await standing(b); b.prompted = Object.fromEntries(NAMES.map((n) => [n, prompts(`${b.name}-${n}.`)]));
      };
      // Both new: the reviewer's no brings the work back to an agent without the person (t-15780), then the work passes.
      const saidNo = async (b) => {
        const at = `both new, ${b.name} again`; await enable(b, 'again', false, 'both new'); b.names.push('again');
        const id = await newCard(b, 'again', 'again'), title = `${b.name}-again.`; await report(b, await given(b, id, at), id, at);
        const look = (not) => until(async () => { const l = await ask(b.leader, 'task_list'); return l.find?.((t) => t.task_id !== id && t.task_id !== not && t.title === title && t.status === 'claimed' && t.owner); }, 60);
        const first = await look(); check(`${at}: the work is at its reviewer`, holder(b, first?.owner)?.role === 'reviewer', flat(first)); if (!first) return;
        await ask(holder(b, first.owner), 'task_release', { task_id: first.task_id, reason: 'no-tests-there.' });
        const h = await given(b, id, `${at}, after the reviewer's no`); await report(b, h, id, `${at}, second time`);
        const second = await look(first.task_id); check(`${at}: the second report is reviewed anew`, holder(b, second?.owner)?.role === 'reviewer', flat(second)); if (!second) return;
        await ask(holder(b, second.owner), 'task_complete', { task_id: second.task_id, summary: 'looks right' }); await sleep(3000); await accept(b, id, at);
      };

      // The machines take this window's signature, as `agora node trust` asks a person to do it.
      await page.evaluate(() => { location.hash = '#/device/device'; }); await page.waitForSelector('.codebox'); const key = (await page.locator('.codebox').innerText()).trim().split(/\s+/);
      for (const m of [desk, lin]) { const x = await m.agora('node', 'trust', key[3], key[4]); check(`before: ${m.id} trusts the window's key`, x.code === 0, x.out); }
      const address = page.getByRole('dialog', { name: "Confirm your Agora's address" }); if (await address.waitFor({ timeout: 10000 }).then(() => true, () => false)) await address.getByRole('button', { name: 'Confirm', exact: true }).click();
      for (const b of boards) {
        b.names = b.name === 'shared' ? [...NAMES, 'lone'] : [...NAMES]; b.people = []; for (const [role, i] of [['lead', 0], ['developer', 0], ['developer', 1], ['developer', 0], ['developer', 1], ['reviewer', 1], ...(b.name === 'shared' ? [['communications', 1]] : [])]) { const [m, cwd] = b.where[i]; b.people.push({ role, m, a: await m.start('part', cwd) }); }
        b.leader = b.people[0]; await sleep(1500); let version = 0;
        for (const x of b.people) { const who = `${x.m.id}/${x.a}`, y = await (x.role === 'lead' ? team('lead', `id:${b.id}`, who) : team('role', `id:${b.id}`, who, x.role)); version++; await until(async () => +/^version\t(\d+)/m.exec((await team('show', `id:${b.id}`)).out)?.[1] >= version, 15); if (y.code) throw new Error(y.out); }
        for (const [i, n] of b.names.entries()) await enable(b, n, i === 0);
        await inForce(b, 'before'); b.cards = {};
        for (const n of b.names) b.cards[n] = (await ask(b.leader, 'task_create', { title: `${b.name}-${n}.`, labels: [n] })).task_id;
        for (const n of b.names) await toDo(b, b.cards[n]);
        b.had = {}; for (const n of b.names) b.had[n] = await given(b, b.cards[n], `before, ${b.name} ${n}`);
        await report(b, b.had.asked, b.cards.asked, `before, ${b.name} asked`); await report(b, b.had.read, b.cards.read, `before, ${b.name} read`);
        console.log(`NOTE  given back: ${flat(await ask(b.had.back, 'task_release', { task_id: b.cards.back, reason: 'needs-a-key.' }))}`);
        b.review = await until(async () => { const l = await ask(b.leader, 'task_list'); return l.find?.((t) => t.task_id !== b.cards.read && t.title === `${b.name}-read.` && t.owner); }, 60);
        check(`before, ${b.name} read: the work is at its reviewer`, holder(b, b.review?.owner)?.role === 'reviewer', flat(await standing(b)));
        check(`before, ${b.name} back: the flow set the card aside`, !!await until(async () => { const x = await task(b, b.cards.back); return x.release_reason === 'blocked' && x.released_by === 'flow'; }, 30), flat(await task(b, b.cards.back)));
        await ask(b.leader, 'send_message', { to: `${b.had.held.m.id}/${b.had.held.a}`, body: `${b.name}-unread.` });
      }
      await sleep(5000); was = agents();
      for (const b of boards) { b.stood = await standing(b); b.prompted = Object.fromEntries(NAMES.map((n) => [n, prompts(`${b.name}-${n}.`)])); console.log(`ROWS  ${b.name} before: ${JSON.stringify(b.stood)}\nNOTE  prompts: ${JSON.stringify(b.prompted)}`); check(`before, ${b.name}: each card's prompt is found in a conversation`, NAMES.every((n) => b.prompted[n] >= 1), JSON.stringify(b.prompted)); }
      const asBefore = async (b, name) => {
        const now = await standing(b), other = Object.keys({ ...b.stood, ...now }).filter((k) => b.stood[k] !== now[k]); check(`${name}: every card of the ${b.name} board stands as before`, !other.length, other.map((k) => `${b.stood[k]} -> ${now[k]}`).join(' ; '));
        const p = Object.fromEntries(NAMES.map((n) => [n, prompts(`${b.name}-${n}.`)])); check(`${name}: no card of the ${b.name} board is given once more`, JSON.stringify(p) === JSON.stringify(b.prompted), `${JSON.stringify(b.prompted)} / ${JSON.stringify(p)}`);
      };

      console.log(`\n######## desk: the hub, then its node; lin stays on ${OLD}`);
      await update(desk); const at = Date.now(); await desk.restart('hub'); check(`mixed: desk's hub runs ${NEW}`, await desk.runs('hub', NEW, at)); await until(listening, 120); await until(() => !shut, 40); await sleep(4000);
      await node(desk, 'mixed'); await sleep(8000); same('mixed'); for (const b of boards) await asBefore(b, 'mixed');
      await reload(); await whileOlder(boards[0]);
      console.log('\n######## lin follows'); await update(lin); await node(lin, 'both new'); await sleep(8000); same('both new'); for (const b of boards) await asBefore(b, 'both new');
      await reload();
      for (const b of boards) {
        await inForce(b, 'both new'); const at = (n) => `both new, ${b.name} ${n}`;
        { const l = flat(await ask(b.had.held, 'inbox')); check(`${at('held')}: a message left unread is there once`, l.split(`${b.name}-unread.`).length === 2, l); }
        await report(b, b.had.held, b.cards.held, at('held')); await accept(b, b.cards.held, at('held'));
        { const x = await ask(holder(b, b.review.owner), 'task_complete', { task_id: b.review.task_id, summary: 'looks right' }); check(`${at('read')}: the reviewer reports`, !/error|refused/.test(flat(x)), flat(x)); await sleep(3000); await accept(b, b.cards.read, at('read')); }
        await accept(b, b.cards.asked, at('asked'));
        await boardOf(b); await card(b.cards.back).getByRole('button', { name: 'Give back to the flow', exact: true }).click(); const again = await given(b, b.cards.back, at('back')); if (await report(b, again, b.cards.back, at('back'))) await accept(b, b.cards.back, at('back'));
        await saidNo(b); await returned(b, b.name === 'shared' ? 'lone' : 'asked', at('a Return with words'), true);
        // Every flow goes on to its next card; this one is held over the way back to the old version.
        const next = (await ask(b.leader, 'task_create', { title: `${b.name}-next.`, labels: ['held'] })).task_id; await toDo(b, next); b.next = { id: next, h: await given(b, next, at('the next card')) };
        const passed = (l, n) => l.filter((m) => m.includes(`The ${n} card passed.`)).length;
        b.told = '';
        for (let i = 0; i < 8; i++) { b.told += flat(await ask(b.leader, 'inbox')); await sleep(2000); }
        // A read answers with messages read before too: each counts once, by its id.
        const notes = [...new Map([...b.told.matchAll(/"body":"((?:[^"\\]|\\.)*)".*?"message_id":"(m-\d+)"/g)].map((m) => [m[2], m[1]])).values()];
        console.log(`NOTE  ${b.name}'s leader has ${notes.length} messages: ${notes.join(' | ').slice(0, 3000)}`);
        for (const n of NAMES) check(`${at(n)}: the leader is told once for each card that passed`, passed(notes, n) === (n === 'asked' && b.name === 'own' ? 2 : 1), notes.join(' | ')); // `asked` had a second card there, returned with words
        check(`${at('back')}: the leader is told once why the card was set aside`, notes.filter((m) => (m.includes('moved this task to Blocked') || m.includes('set this task aside')) && new RegExp(`${b.cards.back}\\b`).test(m)).length === 1, notes.join(' | '));
      }
      const shared = boards[0]; shared.many = await several(shared, 'both new, shared many', 'late');
      if (back && OLD !== NEW) {
        console.log(`\n######## back to ${OLD}, with cards the new version's flows gave`); await sleep(3000); for (const b of boards) { b.stood = await standing(b); }
        for (const m of [lin, desk]) { const u = await m.typed('update', '--version', OLD); check(`back: ${m.id}: agora update --version ${OLD} is taken`, u.code === 0, u.out); }
        { const t = Date.now(); await desk.restart('hub'); check(`back: desk's hub runs ${OLD}`, await desk.runs('hub', OLD, t)); await until(listening, 60); } await node(desk, 'back', OLD); await node(lin, 'back', OLD); await sleep(8000); same('back');
        await reload(); await flowWords(shared, 'back, shared many');
        // An older hub knows one card a flow: the others stay with their agents and are the person's.
        for (const [i, x] of shared.many.l.entries()) { const t = await task(shared, x.id), n = `back, shared many, card ${i + 1}`; check(`${n}: it is still in its agent's hand`, t.status === 'claimed' && t.owner === x.owner, flat(t)); await report(shared, x.h, x.id, n); await accept(shared, x.id, n); }
        for (const b of boards) { const now = await standing(b), o = Object.keys(b.stood).filter((k) => !(b.many?.ids ?? []).includes(k) && b.stood[k] !== now[k]); check(`back: every card of the ${b.name} board stands as before`, !o.length, o.map((k) => `${b.stood[k]} -> ${now[k]}`).join(' ; ')); await report(b, b.next.h, b.next.id, `back, ${b.name}`); await accept(b, b.next.id, `back, ${b.name}`); }
      }
      for (const f of ['desk-hub', 'desk-node', 'lin-node']) { const l = logOf(f).split('\n').filter((x) => /panicked|corrupt/i.test(x)); check(`${f}: no panic in its log`, !l.length, l.join('\n')); }
    };
    if (flow) await flowAcross().catch(async (e) => { await page.screenshot({ path: `${W}/broken.png` }); console.log(`NOTE  the cards shown: ${JSON.stringify(await page.locator('[data-task-id]').evaluateAll((l) => l.map((x) => x.dataset.taskId)))}`); throw e; }); else if (other) await sideBySide(); else await updated();
    console.log('COMPLETE');
  } catch (e) { bad++; console.log(`FALSE the rehearsal broke off  << ${e.stack.replace(/\n/g, ' | ')}`); }
  watching = false; await browser?.close().catch(() => {}); process.exit(bad ? 1 : 0);
}

/** A hub with much data: one more machine joins, runs an agent until it has reported its resources, and is cut off; then its last such
 *  report is written `events` times more into the stopped hub's database, each with its own number, as that machine would have sent
 *  them. (The mix of a real hub differs; the time to read them back is what this is for.) */
async function manyEvents(away, enroll, desk, { events, until, listening, check, W }) {
  const { DatabaseSync } = await import('node:sqlite');
  await enroll(away); away.up('node'); await until(async () => (await away.agora('status')).out.includes('connected to'), 30);
  await away.start('tick');
  const file = `${W}/desk/hub/hub.db`; const open = () => new DatabaseSync(file);
  // Field 146 (AgentResources) of an Event: tag 146 << 3 | 2 = 1170, as a varint.
  const report = () => { const db = open(); try { return db.prepare("SELECT seq, at_ms, payload FROM events WHERE producer = 'away' ORDER BY pos DESC").all().find((e) => split(e.payload)?.rest.subarray(0, 2).equals(Buffer.from([0x92, 0x09]))); } finally { db.close(); } };
  const seen = await until(report, 90, 1000); if (!check('the machine that is away reported its agent once', !!seen)) throw new Error('setup');
  // The whole machine at once: its node, its agents' keeper and its agent.
  for (const p of fs.readdirSync('/proc').filter((d) => /^\d+$/.test(d))) { try { if (fs.readFileSync(`/proc/${p}/environ`, 'latin1').split('\0').includes(`AGORA_HOME=${W}/away`)) process.kill(+p, 'SIGKILL'); } catch { /* it ended meanwhile */ } }
  await sleep(1500); await desk.stop('hub');
  const from = Date.now(), db = open(), { head, rest } = split(seen.payload);
  let { last_seq: seq } = db.prepare("SELECT last_seq FROM producers WHERE producer = 'away'").get();
  const put = db.prepare("INSERT INTO events (producer, seq, at_ms, payload) VALUES ('away', ?, ?, ?)"); db.exec('PRAGMA synchronous = OFF; BEGIN');
  for (let i = 0; i < events; i++) { seq += 1; put.run(seq, seen.at_ms, Buffer.concat([head, Buffer.from([0x10]), varint(seq), Buffer.from([0x18]), varint(seen.at_ms), rest])); }
  db.prepare("UPDATE producers SET last_seq = ? WHERE producer = 'away'").run(seq); db.exec('COMMIT'); db.close();
  console.log(`TIME  ${events} events written in ${Date.now() - from} ms; the database is ${fs.statSync(file).size} bytes`);
  const at = Date.now(); desk.up('hub'); check('the old hub starts with them', !!await until(listening, 300, 50)); console.log(`TIME  the old hub's start with them ${Date.now() - at} ms`);
}

function varint(n) { const b = []; for (let v = BigInt(n); ; v >>= 7n) { if (v < 128n) { b.push(Number(v)); return Buffer.from(b); } b.push(Number(v & 127n) | 128); } }

/** An `Event`'s bytes before its number (its producer) and after its time (its body); undefined when they are laid out otherwise. */
function split(payload) {
  const b = Buffer.from(payload); if (b[0] !== 0x0a || b[1] > 127) return undefined;
  let i = 2 + b[1]; const head = b.subarray(0, i);
  for (const tag of [0x10, 0x18]) { if (b[i++] !== tag) return undefined; while (b[i++] & 128); }
  return { head, rest: b.subarray(i) };
}

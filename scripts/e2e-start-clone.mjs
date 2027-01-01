// ADR-0171 step 4: Start an agent's "New folder…" and "Clone a repository" against a real hub and node. A repository is served over
// https by a stand-in on 127.0.0.1 (`git http-backend` behind a self-signed certificate that only the node's git trusts, through
// GIT_SSL_CAINFO in its environment); no account, token or outside host is used. It checks:
// - a new folder is made inside the browsed folder, and the browser steps into it;
// - a local address (file:///etc) is refused in words and nothing is made;
// - an address with a token in it is refused in words, and the token is written nowhere: not in the window, the hub's or the node's
//   files (event store, audit) or their output, and never sent to the stand-in;
// - a clone that stalls can be cancelled, and the folder it made is gone;
// - a clone shows git's progress, ends, and the window goes on with the new folder chosen; the clone is the served repository, and its
//   audit event (RepoCloneFinished, with the address) is in the hub's store.
// Needs the normal browser-harness prerequisites, `git` and `openssl`, and a build with `files.folder_create.v1` and `git.clone.v1`
// (AGORA_TEST_BINARY may name it).
import './own-git.mjs';
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:https';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { openStart, startStack } from './browser-harness.mjs';

const TOKEN = `e2etok${randomBytes(6).toString('hex')}`;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (what, test, ms = 20000) => {
  const end = Date.now() + ms;
  for (;;) {
    if (await test()) return;
    if (Date.now() > end) throw new Error(`timed out: ${what}`);
    await sleep(100);
  }
};

const work = mkdtempSync(join(tmpdir(), 'agt-clone-'));
const logs = join(work, 'logs');
const srv = join(work, 'srv');
const parent = join(work, 'into');
for (const d of [logs, srv, parent]) mkdirSync(d);

// The served repository: a README and 4 MiB that does not compress, so the clone runs long enough to show progress.
const gitEnv = { ...process.env, GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@x', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@x' };
const git = (args, cwd) => execFileSync('git', args, { cwd, env: gitEnv, stdio: ['ignore', 'pipe', 'pipe'] }).toString();
git(['init', '-q', '--bare', '-b', 'main', join(srv, 'repo.git')]);
const src = join(work, 'src');
mkdirSync(src);
git(['init', '-q', '-b', 'main'], src);
writeFileSync(join(src, 'README.md'), 'served by e2e-start-clone\n');
writeFileSync(join(src, 'data.bin'), randomBytes(4 << 20));
git(['add', '.'], src);
git(['commit', '-q', '-m', 'init'], src);
git(['push', '-q', join(srv, 'repo.git'), 'main'], src);

const key = join(work, 'key.pem');
const cert = join(work, 'cert.pem');
execFileSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-keyout', key, '-out', cert, '-days', '1',
  '-subj', '/CN=127.0.0.1', '-addext', 'subjectAltName=IP:127.0.0.1'], { stdio: 'ignore' });

// The stand-in: `git http-backend` as CGI. /stall.git/ is accepted and never answered, so a clone of it waits until it is cancelled.
// The pack is sent in 16 KiB pieces every 25 ms (about 640 KiB/s), so git prints progress before it ends.
const seen = [];
const stalled = [];
const server = createServer({ key: readFileSync(key), cert: readFileSync(cert) }, async (req, res) => {
  seen.push(`${req.method} ${req.url} ${JSON.stringify(req.headers)}`);
  const url = new URL(req.url, 'https://stand-in');
  if (url.pathname.startsWith('/stall.git/')) { stalled.push(res); return; }
  const header = (name) => req.headers[name] ? { [`HTTP_${name.toUpperCase().replace(/-/g, '_')}`]: req.headers[name] } : {};
  const child = spawn('git', ['http-backend'], {
    env: {
      PATH: process.env.PATH, GIT_PROJECT_ROOT: srv, GIT_HTTP_EXPORT_ALL: '1', REQUEST_METHOD: req.method, PATH_INFO: url.pathname,
      QUERY_STRING: url.search.slice(1), CONTENT_TYPE: req.headers['content-type'] ?? '', REMOTE_ADDR: '127.0.0.1',
      ...header('content-encoding'), ...(req.headers['git-protocol'] ? { GIT_PROTOCOL: req.headers['git-protocol'] } : {}),
    },
    stdio: ['pipe', 'pipe', 'ignore'],
  });
  req.pipe(child.stdin);
  const slow = req.method === 'POST' && url.pathname.endsWith('/git-upload-pack');
  let head = Buffer.alloc(0);
  let body = false;
  for await (const chunk of child.stdout) {
    let data = chunk;
    if (!body) {
      head = Buffer.concat([head, chunk]);
      const text = head.toString('latin1');
      const m = /\r?\n\r?\n/.exec(text);
      if (!m) continue;
      let status = 200;
      for (const line of text.slice(0, m.index).split(/\r?\n/)) {
        const at = line.indexOf(':');
        const [name, value] = [line.slice(0, at).trim(), line.slice(at + 1).trim()];
        if (name.toLowerCase() === 'status') status = Number(value.split(' ')[0]);
        else res.setHeader(name, value);
      }
      res.writeHead(status);
      body = true;
      data = head.subarray(m.index + m[0].length);
    }
    if (!slow) { res.write(data); continue; }
    for (let i = 0; i < data.length; i += 16384) {
      if (res.destroyed) break;
      res.write(data.subarray(i, i + 16384));
      await sleep(25);
    }
  }
  res.end();
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const origin = `https://127.0.0.1:${server.address().port}`;

// Only the node's git trusts the stand-in's certificate: the harness hands this environment to the hub and the node.
process.env.GIT_SSL_CAINFO = cert;
// Git for Windows uses the system's TLS (schannel) by default, which reads no GIT_SSL_CAINFO: use OpenSSL there, which does.
if (process.platform === 'win32') {
  process.env.GIT_CONFIG_COUNT = '1';
  process.env.GIT_CONFIG_KEY_0 = 'http.sslBackend';
  process.env.GIT_CONFIG_VALUE_0 = 'openssl';
}

let stack;
try {
  stack = await startStack({ logDir: logs, binary: process.env.AGORA_TEST_BINARY, ...(process.env.AGORA_TEST_EMBEDDED_WEB ? { web: '' } : {}) });
  const { page, errors, hubDir, home } = stack;
  page.setDefaultTimeout(20000);
  await openStart(page);
  const dialog = page.getByRole('dialog');
  await dialog.getByPlaceholder('Full path on the selected machine').fill(parent);

  // 1. A new folder from the folder browser.
  await dialog.getByRole('tab', { name: 'Browse' }).click();
  await dialog.getByRole('button', { name: 'New folder…' }).click();
  await dialog.getByLabel('Folder name').fill('e2e-made');
  await dialog.getByRole('button', { name: 'Make folder' }).click();
  await until('the new folder', () => existsSync(join(parent, 'e2e-made')) && statSync(join(parent, 'e2e-made')).isDirectory());
  await dialog.locator('[data-folder-browser] [aria-current=location]', { hasText: 'e2e-made' }).waitFor();
  console.log('new folder: made and browsed into');

  const openClone = async () => {
    await dialog.getByRole('tab', { name: 'Clone a repository' }).click();
    await dialog.getByLabel('Into the folder').fill(parent);
  };
  const closeClone = () => dialog.getByRole('tab', { name: 'Known' }).click();
  const clone = async (address) => {
    await dialog.getByLabel('Repository address').fill(address);
    await dialog.getByRole('button', { name: 'Clone', exact: true }).click();
  };
  const before = readdirSync(parent).sort().join('\n');

  // 2. A local address is refused before anything runs.
  await openClone();
  await clone('file:///etc');
  await dialog.getByText('Use an https:// or ssh:// address, git@host:owner/repo, or owner/repo for GitHub.').waitFor();
  assert.equal(readdirSync(parent).sort().join('\n'), before);
  console.log('local address: refused, nothing made');

  // 3. An address with a token in it is refused, and the token is shown nowhere.
  await clone(`https://${TOKEN}@127.0.0.1:${server.address().port}/repo.git`);
  await dialog.getByText('Remove the user name and password from the address. The machine signs in to the host with its own credentials.').waitFor();
  assert.equal(readdirSync(parent).sort().join('\n'), before);
  await dialog.getByLabel('Repository address').fill('');
  assert.ok(!(await page.evaluate(() => document.body.innerText)).includes(TOKEN), 'the token is on the page');
  console.log('token address: refused');
  await closeClone();

  // 4. A clone that waits on the host is cancelled; the folder it made is removed.
  await openClone();
  await clone(`${origin}/stall.git`);
  await dialog.getByRole('button', { name: 'Cancel the clone' }).waitFor();
  await until('git to reach the stand-in', () => stalled.length > 0);
  await dialog.getByRole('button', { name: 'Cancel the clone' }).click();
  await dialog.getByText('The clone was cancelled.').waitFor();
  await until('the cancelled clone folder to go', () => !existsSync(join(parent, 'stall')));
  console.log('stalled clone: cancelled, folder removed');
  await closeClone();

  // 5. A clone with progress; the window goes on with the new folder chosen.
  await openClone();
  await clone(`${origin}/repo.git`);
  const line = dialog.locator('[data-clone-progress] code');
  let progress = '';
  await until('a progress line from git', async () => {
    progress = (await line.textContent({ timeout: 1000 }).catch(() => '')) ?? '';
    return /\d+%/.test(progress);
  }, 30000);
  console.log(`progress: ${progress}`);
  // The dialog goes on as for a browsed folder: the machine's answer for the new folder, with its branch, and Change folder.
  const destination = join(parent, 'repo');
  await until('the cloned folder', () => existsSync(join(destination, '.git')));
  await dialog.getByText(realpathSync(destination), { exact: true }).waitFor({ timeout: 60000 });
  await dialog.getByRole('button', { name: 'Change folder' }).waitFor();
  assert.equal(await dialog.getByText('Choose a folder first.').count(), 0);
  // A Windows git with core.autocrlf checks the file out with CRLF.
  assert.equal(readFileSync(join(parent, 'repo', 'README.md'), 'utf8').replace(/\r\n/g, '\n'), 'served by e2e-start-clone\n');
  assert.ok(existsSync(join(parent, 'repo', '.git')));
  console.log('clone: done, folder chosen');

  // The audit event is stored on the hub with the address as cloned.
  const files = (dir) => readdirSync(dir, { withFileTypes: true }).flatMap((e) => e.isDirectory() ? files(join(dir, e.name)) : e.isFile() ? [join(dir, e.name)] : []);
  // Windows keeps a running node's `data.lock` locked to itself (EBUSY): a lock file holds no text, so only it is passed over.
  const readable = (f) => { try { return readFileSync(f); } catch (e) { if (e.code === 'EBUSY' && f.endsWith('.lock')) return Buffer.alloc(0); throw e; } };
  const holding = (dirs, text) => dirs.flatMap(files).filter((f) => readable(f).includes(text));
  await until('the clone in the hub store', () => holding([hubDir], `${origin}/repo.git`).length > 0);

  // The token is nowhere: the hub's and the node's files (store, audit, logs), their output, or anything the stand-in received.
  await sleep(1000);
  assert.deepEqual(holding([hubDir, home, logs], TOKEN), [], 'the token was written down');
  assert.ok(!seen.some((s) => s.includes(TOKEN)), 'the token reached the host');
  assert.ok(!seen.some((s) => /authorization/i.test(s)), 'git sent credentials');
  assert.deepEqual(errors, []);
  console.log('PASS e2e-start-clone');
} catch (e) {
  if (process.env.E2E_SHOT && stack) await stack.page.screenshot({ path: process.env.E2E_SHOT }).catch(() => {});
  throw e;
} finally {
  for (const r of stalled) r.destroy();
  server.closeAllConnections();
  server.close();
  await stack?.close();
  rmSync(work, { recursive: true, force: true });
}

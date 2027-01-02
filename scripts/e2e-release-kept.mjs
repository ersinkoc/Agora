// t-19057: what Machines says about the releases your Agora keeps, on a hub of its own with a test release key and a local release host
// (never the real one; nothing is installed or updated).
//   1. A hub that keeps nothing and knows of a newer release: after "Get it" the line that no release is kept goes, with the page left
//      open, and is not drawn again at the next opening.
//   2. With AGORA_OLD_BINARY (a release older than AGORA_TEST_BINARY, its agora-fake-agent beside it): two machines run the
//      older program and the hub keeps its own version, so Machines offers updates. A machine's row stays where it is first drawn.
//   PW_DIR=<dir with node_modules/playwright-core> [AGORA_OLD_BINARY=<older agora>] [E2E_ENGINE=webkit] node scripts/e2e-release-kept.mjs
// Needs git, sh, curl and ssh-keygen; Linux or macOS.
import './own-git.mjs';
import { execFile, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { promisify } from 'node:util';
import { root, startStack } from './browser-harness.mjs';

let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
const target = { 'linux-x64': 'x86_64-unknown-linux-gnu', 'linux-arm64': 'aarch64-unknown-linux-gnu', 'darwin-x64': 'x86_64-apple-darwin',
  'darwin-arm64': 'aarch64-apple-darwin' }[`${process.platform}-${process.arch}`];
if (!target) throw new Error(`no release target for ${process.platform}-${process.arch}`);
const bin = process.env.AGORA_TEST_BINARY ?? join(root, 'target/debug/agora');
const old = process.env.AGORA_OLD_BINARY;
const versionOf = (program) => execFileSync(program, ['--version']).toString().match(/\d+\.\d+\.\d+/)[0];
const now = versionOf(bin);
const next = now.replace(/\d+$/, (n) => Number(n) + 1);

const dir = mkdtempSync(join(tmpdir(), 'agk-'));
const key = join(dir, 'release');
execFileSync('ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-C', 'agora-test', '-f', key]);
// A release as the release workflow publishes it: a program, its manifest (keys in this order) and the manifest's signature.
const files = join(dir, 'files');
const publish = (version) => {
  const at = join(files, `v${version}`);
  mkdirSync(at, { recursive: true });
  const file = `agora-${target}`;
  writeFileSync(join(at, file), `#!/bin/sh\necho ${version}\n`);
  writeFileSync(join(at, 'agora-manifest.json'), `${JSON.stringify({ format: 1, version, channel: 'stable', published_ms: Date.now() - 2 * 3600 * 1000,
    targets: [{ target, file, size: statSync(join(at, file)).size, sha256: createHash('sha256').update(readFileSync(join(at, file))).digest('hex') }] })}\n`);
  execFileSync('ssh-keygen', ['-Y', 'sign', '-q', '-f', key, '-n', 'agora-release-manifest', join(at, 'agora-manifest.json')]);
  return at;
};
const host = createServer((req, res) => {
  const file = resolve(files, `.${decodeURIComponent(new URL(req.url, 'http://h').pathname).replace(/^\/download/, '')}`);
  if (!file.startsWith(files) || !existsSync(file) || !statSync(file).isFile()) { res.writeHead(404).end(); return; }
  res.writeHead(200, { 'content-length': statSync(file).size }).end(readFileSync(file));
});
await new Promise((ok) => host.listen(0, '127.0.0.1', ok));
const url = `http://127.0.0.1:${host.address().port}/download`;
process.env.AGORA_RELEASE_URL = url;

// Machines speaks of kept releases only while a machine takes updates, so each node here is told that a supervisor runs it, as an
// installed one is. The program an update would swap is a path in this run's folder, where nothing stands; never the real program. This
// process starts the nodes, so its own number is the supervisor's: a node on Linux and macOS believes the two words only beside it, as
// `agora supervise` gives them.
const nodeEnv = { AGORA_SUPERVISOR: 'update-v1', AGORA_SUPERVISOR_PID: String(process.pid), AGORA_PROGRAM: join(dir, 'programs', 'agora') };

const row = { phone: '[data-phone-machine-row]', desktop: '[data-machine-health-row]' };
// Where the first machine's row stands, frame by frame from its first drawing on, and what the page said meanwhile.
const look = async (page, origin, size) => {
  await page.emulateMedia({ reducedMotion: 'reduce' }); // a page comes in with a small movement of its own
  await answered(page, origin); // from Settings: the wide window reopens its last place at `#/`
  await page.locator(row[size]).first().waitFor({ state: 'detached' });
  return page.evaluate(async (selector) => {
    const tops = []; let none = false;
    location.hash = '#/machines';
    for (let from = 0, at = performance.now(); !from || at - from < 1500; at = performance.now()) {
      await new Promise((done) => requestAnimationFrame(done));
      none ||= !!document.querySelector('.machines-updates-none');
      const one = document.querySelector(selector);
      if (one) { from ||= at; const top = Math.round(one.getBoundingClientRect().top); if (tops.at(-1) !== top) tops.push(top); }
    }
    return { tops, none };
  }, row[size]);
};
// The window has the hub's first answer about releases once Settings can check for one.
const answered = async (page, origin) => {
  await page.goto(`${origin}/#/settings/about`);
  await page.locator('[data-release-check]').waitFor();
};

let stack;
try {
  stack = await startStack({ viewport: { width: 390, height: 844 }, nodeEnv });
  {
    const { page, origin, hubDir, errors, env, work, addNode, nodePid } = stack;
    copyFileSync(`${key}.pub`, join(hubDir, 'release-key'));
    const from = publish(next);
    // The hub knows of the newer release and keeps none, as after its own check.
    const nothingKept = async () => {
      rmSync(join(hubDir, 'releases'), { recursive: true, force: true });
      const known = join(hubDir, 'releases', 'known', next);
      mkdirSync(known, { recursive: true });
      for (const f of ['agora-manifest.json', 'agora-manifest.json.sig']) copyFileSync(join(from, f), join(known, f));
      writeFileSync(join(known, 'added-ms'), String(Date.now()));
      await page.goto(`${origin}/#/`);
      await page.reload();
      const seen = await look(page, origin, 'phone');
      check(seen.none && seen.tops.length === 1, `a hub that keeps no release: Machines says so, and the row stays where it is first drawn (${seen.tops.join(', then ')} px)`);
    };
    const get = page.locator(`[data-release-get="${next}"]`);
    await nothingKept();
    await answered(page, origin);
    await get.click();
    await page.locator('[data-about="release"][data-release="ready"]').waitFor({ timeout: 60000 });
    check(existsSync(join(hubDir, 'releases', next)), `"Get it" in Settings kept ${next} on the hub`);
    const after = await look(page, origin, 'phone');
    check(!after.none && after.tops.length === 1, `Machines opened after it: the line is not drawn, and the row stays (${after.tops.join(', then ')} px)`);
    // "Get it" stands on Machines itself when no machine on the hub's own home takes updates: a machine of its own stays, the hub's goes.
    const proj = join(work, 'proj-b');
    mkdirSync(proj);
    for (const a of [['init', '-q', '-b', 'main'], ['commit', '-q', '--allow-empty', '-m', 'init']]) execFileSync('git', ['-C', proj, ...a], { env });
    await addNode({ id: 'beta', project: proj, hostname: 'beta', nodeEnv });
    process.kill(nodePid);
    await nothingKept();
    await get.click();
    await page.locator('.machines-release[data-release="ready"]').waitFor({ timeout: 60000 });
    const gone = await page.locator('.machines-updates-none').waitFor({ state: 'detached', timeout: 5000 }).then(() => true, () => false);
    check(gone, '"Get it" on Machines: the line that no release is kept goes, with the page left open');
    check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
  }
  await stack.close();
  if (!old) console.log('left out: a hub that keeps releases for older machines (AGORA_OLD_BINARY)');
  else {
    // The hub's own commands run the newer program, a machine's the older one.
    const both = join(dir, 'agora');
    writeFileSync(both, `#!/bin/sh\nif [ "$1" = hub ]; then exec ${JSON.stringify(bin)} "$@"; fi\nexec ${JSON.stringify(old)} "$@"\n`);
    chmodSync(both, 0o755);
    symlinkSync(join(dirname(old), 'agora-fake-agent'), join(dir, 'agora-fake-agent'));
    stack = await startStack({ viewport: { width: 1440, height: 900 }, binary: both, nodeEnv });
    const { page, origin, hubDir, errors, env, work, addNode } = stack;
    copyFileSync(`${key}.pub`, join(hubDir, 'release-key'));
    publish(now);
    await promisify(execFile)(bin, ['hub', 'releases', 'add', now, '--release-url', url, '--hub-dir', hubDir], { env });
    const proj = join(work, 'proj-b');
    mkdirSync(proj);
    for (const a of [['init', '-q', '-b', 'main'], ['commit', '-q', '--allow-empty', '-m', 'init']]) execFileSync('git', ['-C', proj, ...a], { env });
    await addNode({ id: 'beta', project: proj, hostname: 'beta', nodeEnv });
    for (const [size, width, height] of [['desktop', 1440, 900], ['phone', 390, 844]]) {
      await page.setViewportSize({ width, height });
      await page.goto(`${origin}/#/`);
      await page.reload();
      for (const time of ['the first look', 'opened again']) {
        const seen = await look(page, origin, size);
        check(!seen.none && seen.tops.length === 1, `a hub that keeps ${now}, machines on ${versionOf(old)}, ${width} px, ${time}: the row stays (${seen.tops.join(', then ')} px)`);
      }
      check(await page.getByRole('button', { name: /^Update machines/ }).count() > 0, `${width} px: the update of all machines is offered`);
      if (process.env.AGORA_SCREENSHOTS) await page.screenshot({ path: join(process.env.AGORA_SCREENSHOTS, `release-kept-${width}.png`) });
    }
    check(errors.length === 0, `no page errors${errors.length ? `: ${errors[0]}` : ''}`);
  }
} catch (e) {
  console.log('FAIL', e.message);
  failed = true;
} finally {
  await stack?.close();
  host.close();
  rmSync(dir, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);

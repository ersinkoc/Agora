// t-11594 in a real browser: an agent's process tree runs a browser on its machine (python3 under the name `chromium`: nothing of a real
// browser starts), and the window says so in the agent's pane. The machine says it once, so:
//   (a) a window opened or reloaded later has the line at once, from the hub's snapshot;
//   (b) an open window whose machine loses its link and comes back shows it again, though nothing is said again;
//   (c) once the browser ends the line goes, and a reload does not bring it back.
// Linux only (the name of a process is its file's). See browser-harness.mjs for prerequisites.
import { chmodSync, existsSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';
import { startStack } from './browser-harness.mjs';

if (process.platform !== 'linux') { console.log('SKIP: Linux only'); process.exit(0); }
let failed = false;
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed = true; };
// A line that comes only with the machine's old five-minute renewal, or its next scan, is too late.
const SOON = 4000;

let stack;
try {
  stack = await startStack();
  const { page, run, home, work, proj, origin, errors, nodePid } = stack;
  const python = execFileSync('python3', ['-c', 'import os,sys; print(os.path.realpath(sys.executable))']).toString().trim();
  symlinkSync(python, join(work, 'chromium'));
  const until = join(work, 'browser-runs');
  writeFileSync(until, '');
  writeFileSync(join(work, 'browser.py'), `import os, time\nwhile os.path.exists(${JSON.stringify(until)}): time.sleep(0.2)\n`);
  const sh = join(work, 'agent.sh');
  writeFileSync(sh, `#!/bin/sh\n${JSON.stringify(join(work, 'chromium'))} ${JSON.stringify(join(work, 'browser.py'))} &\nexec sleep 600\n`);
  chmodSync(sh, 0o755);
  writeFileSync(join(home, 'manifests/web.toml'), `kind = "web"\ndisplay_name = "Web"\nversion = "1"\nmin_engine = 1\n[process]\nlaunch = ${JSON.stringify([sh])}\n`);
  const agent = run(['agent', 'start', 'web', '--cwd', proj]).match(/agent-\d+/)?.[0];
  const line = page.locator('[data-browser-notice]');
  const within = (state, ms) => line.first().waitFor({ state, timeout: ms }).then(() => true, () => false);
  await page.goto(`${origin}/#/agent/${encodeURIComponent(`laptop/${agent}`)}`);
  check(await within('visible', 40000), 'the machine says the browser, and the open window shows it');

  // (a) The page itself loads first; then the line has to be there.
  await page.reload();
  await page.locator('.xterm').first().waitFor({ timeout: 30000 });
  check(await within('visible', SOON), 'a reloaded window shows it at once');

  // (b) A node that is stopped, not ended: the hub calls it offline, and its browser runs on.
  process.kill(nodePid, 'SIGSTOP');
  try { check(await within('detached', 120000), 'a machine that is away shows none'); } finally { process.kill(nodePid, 'SIGCONT'); }
  check(await within('visible', 60000), 'the same open window shows it again when the machine is back');

  // (c)
  rmSync(until);
  check(!existsSync(until) && await within('detached', 40000), 'it goes when the browser ends');
  await page.reload();
  await page.locator('.xterm').first().waitFor({ timeout: 30000 });
  check(!await within('visible', SOON), 'a reload does not bring it back');
  check(errors.length === 0, `no page errors${errors.length ? `: ${errors.join('\n')}` : ''}`);
} catch (e) {
  failed = true;
  console.log(`FAIL the run stopped: ${e.stack ?? e}`);
} finally {
  await stack?.close();
}
process.exit(failed ? 1 : 0);

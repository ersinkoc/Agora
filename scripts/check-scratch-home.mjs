// t-10891: a test run's processes never see the person's own home. The browser harness (`startStack`) and rc-smoke give every node
// and agent a scratch home with `scratch-home.mjs`; this check proves that helper isolates the home on this system (a child's
// `os.homedir()` is the scratch folder, also on Windows, where it reads USERPROFILE), and that the check itself fails for an
// environment copied as it is. No browser and no Agora binary: CI runs it on Linux, macOS and Windows.
//
//   node scripts/check-scratch-home.mjs
import { mkdtempSync, rmSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { assertScratchHome, childHome, scratchHomeEnv } from './scratch-home.mjs';

const work = mkdtempSync(join(tmpdir(), 'agt-home-'));
let failed = false;
const check = (ok, what) => {
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`);
  if (!ok) failed = true;
};
try {
  const scratch = join(work, 'u');
  const env = { ...process.env, ...scratchHomeEnv(scratch) };
  let error;
  try {
    assertScratchHome(env, scratch);
  } catch (e) {
    error = e;
  }
  check(!error, `a child started with the scratch variables has the scratch folder as its home${error ? `: ${error.message}` : ''}`);
  if (process.platform === 'win32') {
    check(env.HOMEDRIVE && env.HOMEPATH && `${env.HOMEDRIVE}${env.HOMEPATH}`.toLowerCase() === env.USERPROFILE.toLowerCase(),
      'HOMEDRIVE and HOMEPATH name the same folder as USERPROFILE');
  }
  // The negative control: the environment as it is shows the person's home, and the check says so.
  check(childHome({ ...process.env }) === homedir(), "a child of an environment copied as it is sees the person's own home");
  let refused = false;
  try {
    assertScratchHome({ ...process.env }, scratch);
  } catch {
    refused = true;
  }
  check(refused, 'the check refuses an environment that leaves the home as it is');
  // HOME alone is not enough on Windows: a child there still reads USERPROFILE.
  if (process.platform === 'win32') {
    let homeOnly = false;
    try {
      assertScratchHome({ ...process.env, HOME: scratch }, scratch);
    } catch {
      homeOnly = true;
    }
    check(homeOnly, 'on Windows, HOME alone leaves the real home visible (why USERPROFILE is set too)');
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}
process.exit(failed ? 1 : 0);

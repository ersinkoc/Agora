#!/usr/bin/env node
// Compares the faults of every small flow (crates/agora-mesh/src/flow_drive/person_table/all_flows.rs) on this tree with a release:
//   node scripts/flow-compare.mjs <commit>
// A change of flow_run.rs or flow_drive.rs is ready when this says "new 0". The working tree is never touched: the release's two files are
// put in a copy of it, in the system's temporary folder. AGORA_FLOW_STEPS (3) and AGORA_FLOW_THREADS go to the test. Exits 1 on a new fault,
// and when the test itself fails on this tree.
import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const base = process.argv[2];
if (!base) {
  console.error('usage: node scripts/flow-compare.mjs <commit>');
  process.exit(2);
}
const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const git = (...args) => execFileSync('git', args, { cwd: root, maxBuffer: 1 << 28 });
const files = ['crates/agora-core/src/flow_run.rs', 'crates/agora-mesh/src/flow_drive.rs'];
const old = files.map((file) => git('show', `${base}:${file}`));

const work = mkdtempSync(join(tmpdir(), 'flow-compare-'));
const target = process.env.CARGO_TARGET_DIR ?? join(root, 'target');
const env = { ...process.env, AGORA_FLOW_STEPS: process.env.AGORA_FLOW_STEPS ?? '3' };

// The copy builds in a folder of its own: cargo names what it builds by the path inside the workspace, so in one folder the two trees would
// each take the other's program for their own.
function test(tree, name, vars, ...more) {
  const built = { CARGO_TARGET_DIR: tree === root ? target : join(target, 'flow-compare') };
  const args = ['test', '--locked', '-p', 'agora-mesh', '--lib', name, '--', '--nocapture', ...more];
  const run = spawnSync('cargo', args, { cwd: tree, env: { ...env, ...built, ...vars }, encoding: 'utf8', maxBuffer: 1 << 28 });
  if (run.error) throw run.error;
  return run;
}

// Every fault as a set of lines. The test itself may fail: that is a fault its list of known ones lacks.
function faults(tree, name) {
  const out = join(work, `${name}.txt`);
  const run = test(tree, 'every_small_flow_keeps_the_rules', { AGORA_FLOW_OUT: out });
  if (!existsSync(out)) throw new Error(`${name}: the test wrote nothing\n${run.stdout.slice(-2000)}${run.stderr.slice(-2000)}`);
  console.log(`${name}: ${run.stdout.match(/^\d+ texts.*$/m)?.[0]}, the test itself ${run.status === 0 ? 'passes' : 'FAILS'}`);
  if (name === 'now' && run.status !== 0) {
    red = true;
    console.log(run.stdout.slice(-3000) + run.stderr.slice(-3000));
  }
  return new Set(readFileSync(out, 'utf8').split('\n').filter(Boolean));
}

function byRule(lines) {
  const count = {};
  for (const line of lines) count[line.split('|')[0]] = (count[line.split('|')[0]] ?? 0) + 1;
  for (const [rule, n] of Object.entries(count).sort()) console.log(`  ${n}  ${rule}`);
}

let red = false;
let bad = true;
try {
  const now = faults(root, 'now');
  const copy = join(work, 'tree');
  const list = git('ls-files', '-z', '--cached', '--others', '--exclude-standard').toString().split('\0').filter(Boolean);
  for (const file of list) {
    if (!existsSync(join(root, file))) continue;
    mkdirSync(dirname(join(copy, file)), { recursive: true });
    copyFileSync(join(root, file), join(copy, file));
  }
  files.forEach((file, i) => writeFileSync(join(copy, file), old[i]));
  const before = faults(copy, 'before');

  // A state is reached by many orders and kept once: what only the change seems to have is played on the release too.
  const seems = [...now].filter((line) => !before.has(line));
  const play = join(work, 'play.txt');
  writeFileSync(play, seems.map((line) => `${line}\n`).join(''));
  const played = test(copy, 'faults_of_a_file_are_there', { AGORA_FLOW_PLAY: play }, '--ignored');
  if (played.status !== 0) throw new Error(`the orders could not be played\n${played.stdout.slice(-2000)}${played.stderr.slice(-2000)}`);
  const fresh = played.stdout.split('\n').flatMap((line) => line.split('NOT THERE ')[1] ?? []);
  const gone = [...before].filter((line) => !now.has(line));

  console.log(`before ${before.size}, now ${now.size}, by another order ${seems.length - fresh.length}, new ${fresh.length}`);
  console.log(`not seen any more (${gone.length}):`);
  byRule(gone);
  console.log('now:');
  byRule(now);
  if (fresh.length) {
    console.log('new:');
    byRule(fresh);
    for (const line of fresh.sort((a, b) => a.length - b.length).slice(0, 12)) console.log(`  ${line}`);
  }
  bad = red || fresh.length > 0;
} finally {
  rmSync(work, { recursive: true, force: true });
}
process.exit(bad ? 1 : 0);

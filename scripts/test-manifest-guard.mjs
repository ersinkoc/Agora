// Test nodes see the shipped manifests without asking a coding program installed by the person.
import { existsSync, readFileSync, realpathSync, readdirSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const shipped = resolve(fileURLToPath(new URL('../manifests/agents', import.meta.url)));

export function guardShippedManifest(text, name) {
  const active = text.split('\n').filter((line) => !line.trimStart().startsWith('#')).join('\n');
  const programs = new Set();
  for (const match of active.matchAll(/\bnames\s*=\s*\[([^\]]*)\]/g)) {
    for (const value of match[1].matchAll(/"([^"]+)"/g)) programs.add(value[1]);
  }
  let commands = 0;
  const guarded = text.split('\n').map((line) => line.trimStart().startsWith('#') ? line : line.replace(
    /(\b(?:launch|argv|continue_argv|fresh_argv|login|status|command|check|version) = \[)"([^"]+)"/g,
    (match, prefix, program) => {
      if (!/^[a-zA-Z0-9._-]+$/.test(program)) throw new Error(`unsafe command in shipped kind ${name}: ${match}`);
      programs.add(program);
      commands++;
      return `${prefix}"agora-test-no-real-agent-program"`;
    },
  )).join('\n');
  if (!commands) throw new Error(`no command found in shipped kind ${name}`);

  // Fail closed when a new field names a shipped program, including a first array entry on the next line.
  const executableArrays = guarded.split('\n').filter((line) => !line.trimStart().startsWith('#')).join('\n');
  for (const match of executableArrays.matchAll(/(?:^|[ {])([a-z][a-z0-9_]*)\s*=\s*\[\s*"([^"]+)"/gm)) {
    const [, field, program] = match;
    if (field !== 'names' && programs.has(program)) {
      throw new Error(`unguarded program ${program} in ${name}: ${field}`);
    }
  }
  return guarded;
}

export function guardInstalledAgentManifests(testRoot, manifests) {
  const root = realpathSync(testRoot);
  const folder = realpathSync(manifests);
  const child = relative(root, folder);
  if (dirname(root) !== realpathSync(tmpdir()) || !basename(root).startsWith('agt-')
      || !child || child === '..' || child.startsWith(`..${sep}`) || isAbsolute(child)) {
    throw new Error(`test manifests must be under a fresh agt-* scratch folder: ${folder}`);
  }
  // The start window and Settings inspect login, version and launch data. Keep those fields from the shipped file,
  // but make every executable named by a command array impossible to run on the person's machine.
  for (const name of readdirSync(shipped).filter((entry) => entry.endsWith('.toml'))) {
    const file = join(folder, name);
    if (existsSync(file)) continue; // A script's own fixture wins.
    const text = readFileSync(join(shipped, name), 'utf8');
    writeFileSync(file, guardShippedManifest(text, name));
  }
}

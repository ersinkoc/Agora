// Runs scripts/visual-regression.mjs in the pinned container (scripts/visual/Dockerfile): the same fonts, fontconfig and Chromium on
// every machine and in CI, so the baselines in apps/web/visual/ compare pixel for pixel wherever they are checked. Without it a runner's
// own fonts made every screen differ by 0.5–10.6 % of its pixels, more than a real change (a stale Settings screen differed by 0.10 %).
// The baselines are made through here too. Arguments go to the script.
//
//   (cd apps/web && npm ci && npm run gen && npm run build)
//   node scripts/visual-regression-docker.mjs              # compare, exit 1 on any pixel that differs
//   node scripts/visual-regression-docker.mjs --update     # rewrite the baselines (read every line it prints)
//
// Needs Docker. The image is built once per Dockerfile (its tag is the file's hash). The repository is mounted at its own path, the web
// app's node_modules (pngjs, pixelmatch) read-only beside it; the container runs as the caller, so the files it writes are theirs.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = realpathSync(fileURLToPath(new URL('..', import.meta.url)));
const context = join(root, 'scripts/visual');
const tag = `agora-visual:${createHash('sha256').update(readFileSync(join(context, 'Dockerfile'))).digest('hex').slice(0, 12)}`;
const run = (cmd, args) => spawnSync(cmd, args, { stdio: 'inherit' }).status ?? 1;

// The repository is mounted at its own path: a Windows path is not one inside a Linux container.
if (process.platform === 'win32') {
  console.error('visual-regression-docker: run it on Linux or macOS (the repository is mounted at its own path in a Linux container)');
  process.exit(1);
}
if (spawnSync('docker', ['version'], { stdio: 'ignore' }).status !== 0) {
  console.error('visual-regression-docker: Docker is needed (the screens are compared in its pinned container)');
  process.exit(1);
}
if (spawnSync('docker', ['image', 'inspect', tag], { stdio: 'ignore' }).status !== 0 && run('docker', ['build', '-t', tag, context]) !== 0) process.exit(1);

const modules = join(root, 'apps/web/node_modules');
const mounts = [`${root}:${root}`, `${realpathSync(modules)}:${modules}:ro`];
const user = typeof process.getuid === 'function' ? ['--user', `${process.getuid()}:${process.getgid()}`] : [];
// In the container every screen matches its baseline exactly (CI run 47638268517 and blackview: 0 pixels on all 26), so any pixel that
// differs fails: the script's own default share (0.05 %) is some 25 000 pixels of the tall gallery, room for a small real change.
// VISUAL_TOLERANCE (a share of the screen's pixels) widens it for a host known to differ; say why where it is set.
const env = ['HOME=/tmp', `VISUAL_TOLERANCE=${process.env.VISUAL_TOLERANCE ?? '0'}`];
// What the run used, printed first so a log says it: Chromium's build and the fonts the page's families resolve to.
const script = [
  'export CHROME="$(node -p "require(process.env.PW_DIR + \'/node_modules/playwright-core\').chromium.executablePath()")"',
  '"$CHROME" --version',
  'for f in system-ui sans-serif monospace emoji; do printf "%s: " "$f"; fc-match "$f"; done',
  'exec node scripts/visual-regression.mjs "$@"',
].join(' && ');
process.exit(run('docker', [
  'run', '--rm', ...user, '--shm-size=1g', ...env.flatMap((e) => ['-e', e]), ...mounts.flatMap((m) => ['-v', m]), '-w', root, tag,
  'sh', '-c', script, 'visual-regression', ...process.argv.slice(2),
]));

// ADR-0019 Amendment B (t-4541): writes a release's `agora-desktop-manifest.json` from the desktop app's installers in a folder, as the
// release workflow publishes it beside them (and signs it with the release key under its own namespace, `agora-desktop-manifest`), so
// the install scripts can check that an installer is the one this release names, not an older signed one served under its tag:
//
//   node scripts/desktop-manifest.mjs DIST TAG [PUBLISHED_MS]
//
// TAG is the release tag, `vX.Y.Z` (channel `stable`) or `vX.Y.Z-preview.N` (channel `preview`); anything else is refused. Every file
// `agora-desktop-*` in DIST (its checksum and signature files aside) must be one of the installers below, each once, and at least one
// must be there: an unknown installer stops the release, so a new one is added here on purpose. The content is exactly
// `{"format": 1, "version", "channel", "published_ms", "installers": [{"system", "file", "size", "sha256"}]}`, keys in this order,
// installers sorted by system, one line and a line end; a reader refuses any other key. No dependency but Node.
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

// The installers a release ships (release.yml's desktop job names them) and the system each is for.
const SYSTEMS = {
  'agora-desktop-linux-x86_64.AppImage': 'linux-x86_64',
  'agora-desktop-linux-amd64.deb': 'linux-x86_64-deb',
  'agora-desktop-macos-arm64.dmg': 'macos-arm64',
  'agora-desktop-windows-x64.setup.exe': 'windows-x64',
};

const [dist, tag, publishedArg] = process.argv.slice(2);
const fail = (why) => { console.error(`desktop-manifest: ${why}`); process.exit(2); };
if (!dist || !tag) fail('usage: desktop-manifest.mjs DIST TAG [PUBLISHED_MS]');
const m = /^v(\d+\.\d+\.\d+)(-preview\.\d+)?$/.exec(tag);
if (!m) fail(`a release tag is vX.Y.Z or vX.Y.Z-preview.N, not ${JSON.stringify(tag)}`);
const version = m[1] + (m[2] ?? '');
const channel = m[2] ? 'preview' : 'stable';
const published = publishedArg === undefined ? Date.now() : Number(publishedArg);
if (!Number.isSafeInteger(published) || published < 0) fail('PUBLISHED_MS is a whole number of milliseconds');

const installers = [];
for (const file of readdirSync(dist).sort()) {
  if (!file.startsWith('agora-desktop-') || file.endsWith('.sha256') || file.endsWith('.sig')) continue;
  if (file === 'agora-desktop-manifest.json') continue;
  const system = SYSTEMS[file];
  if (!system) fail(`${file} is no installer this script knows: add it to SYSTEMS on purpose`);
  const path = join(dist, file);
  if (!statSync(path).isFile()) fail(`${file} is not a file`);
  const bytes = readFileSync(path);
  installers.push({ system, file, size: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') });
}
if (installers.length === 0) fail(`no desktop installer in ${dist}`);
installers.sort((a, b) => (a.system < b.system ? -1 : a.system > b.system ? 1 : 0));

const manifest = { format: 1, version, channel, published_ms: published, installers };
writeFileSync(join(dist, 'agora-desktop-manifest.json'), `${JSON.stringify(manifest)}\n`);
console.log(`desktop-manifest: ${version} (${channel}), ${installers.length} installer(s)`);

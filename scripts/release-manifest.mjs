// ADR-0019 Amendment A, decision 1 (t-601): writes a release's `agora-manifest.json` from the binaries in a folder, as the release
// workflow publishes it beside them (and signs it with the release key under the namespace `agora-release-manifest`):
//
//   node scripts/release-manifest.mjs DIST TAG [PUBLISHED_MS]
//
// TAG is the release tag, `vX.Y.Z` (channel `stable`) or `vX.Y.Z-preview.N` (channel `preview`); anything else is refused. Every file
// `agora-<target>` or `agora-<target>.exe` in DIST is one target (its checksum and signature files are not). The content is exactly
// `{"format": 1, "version", "channel", "published_ms", "targets": [{"target", "file", "size", "sha256"}]}`, keys in this order, targets
// sorted by target, one line and a line end; a reader refuses any other key. No dependency but Node.
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const [dist, tag, publishedArg] = process.argv.slice(2);
const fail = (why) => { console.error(`release-manifest: ${why}`); process.exit(2); };
if (!dist || !tag) fail('usage: release-manifest.mjs DIST TAG [PUBLISHED_MS]');
const m = /^v(\d+\.\d+\.\d+)(-preview\.\d+)?$/.exec(tag);
if (!m) fail(`a release tag is vX.Y.Z or vX.Y.Z-preview.N, not ${JSON.stringify(tag)}`);
const version = m[1] + (m[2] ?? '');
const channel = m[2] ? 'preview' : 'stable';
const published = publishedArg === undefined ? Date.now() : Number(publishedArg);
if (!Number.isSafeInteger(published) || published < 0) fail('PUBLISHED_MS is a whole number of milliseconds');

const targets = [];
for (const file of readdirSync(dist).sort()) {
  const t = /^agora-([a-z0-9_]+(?:-[a-z0-9_]+){2,3})(\.exe)?$/.exec(file);
  if (!t) continue;
  const path = join(dist, file);
  if (!statSync(path).isFile()) continue;
  const bytes = readFileSync(path);
  targets.push({ target: t[1], file, size: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') });
}
if (targets.length === 0) fail(`no agora-<target> binary in ${dist}`);
targets.sort((a, b) => (a.target < b.target ? -1 : a.target > b.target ? 1 : 0));
if (new Set(targets.map((t) => t.target)).size !== targets.length) fail('two binaries for one target');

const manifest = { format: 1, version, channel, published_ms: published, targets };
writeFileSync(join(dist, 'agora-manifest.json'), `${JSON.stringify(manifest)}\n`);
console.log(`release-manifest: ${version} (${channel}), ${targets.length} target(s)`);

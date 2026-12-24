#!/bin/sh
# Render the web icons with the Tauri CLI version used by desktop.yml.
set -eu
cd "$(dirname "$0")/.."
out=apps/desktop/src-tauri/icons
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
render() {
  npx --yes @tauri-apps/cli@2.12.4 icon "$@"
}
# The standard set includes the multi-resolution containers and unused mobile assets.
render apps/web/public/icon.svg --output "$tmp"
render apps/web/public/icon.svg --output "$tmp" --png 22
render apps/web/public/icon-16.svg --output "$tmp/small"
render apps/web/public/icon-16.svg --output "$tmp" --png 16
# Use only the 16 px entries from the small drawing. Keep higher resolutions, including 16 pt at 2x, intact.
node - "$tmp" <<'JS'
const fs = require('node:fs');
const dir = process.argv[2];
const read = file => fs.readFileSync(dir + '/' + file);

// ICO directory entries hold the byte length and absolute offset of each image.
const ico = read('icon.ico');
const count = ico.readUInt16LE(4);
const header = ico.subarray(0, 6 + 16 * count);
const images = [];
let offset = header.length;
let replaced = 0;
for (let i = 6; i < header.length; i += 16) {
  const start = ico.readUInt32LE(i + 12);
  let image = ico.subarray(start, start + ico.readUInt32LE(i + 8));
  if (ico[i] === 16 && ico[i + 1] === 16) {
    image = read('16x16.png');
    replaced++;
  }
  header.writeUInt32LE(image.length, i + 8);
  header.writeUInt32LE(offset, i + 12);
  images.push(image);
  offset += image.length;
}
if (replaced !== 1) throw new Error('Expected one 16 px ICO entry');
fs.writeFileSync(dir + '/icon.ico', Buffer.concat([header, ...images]));

// ICNS stores the 16 px colour and alpha separately. Sort Tauri's unordered entries for reproducible output.
function entries(data) {
  const result = new Map();
  for (let i = 8; i < data.length;) {
    const size = data.readUInt32BE(i + 4);
    if (size < 8 || i + size > data.length) throw new Error('Invalid ICNS entry');
    result.set(data.toString('ascii', i, i + 4), data.subarray(i, i + size));
    i += size;
  }
  return result;
}
const icns = read('icon.icns');
const normal = entries(icns);
const small = entries(read('small/icon.icns'));
for (const type of ['is32', 's8mk']) {
  if (!normal.has(type) || !small.has(type)) throw new Error('Missing ICNS entry ' + type);
  normal.set(type, small.get(type));
}
const result = Buffer.concat([icns.subarray(0, 8), ...[...normal.values()].sort(Buffer.compare)]);
result.writeUInt32BE(result.length, 4);
fs.writeFileSync(dir + '/icon.icns', result);
JS
mkdir -p "$out"
for file in 16x16.png 22x22.png 32x32.png 64x64.png 128x128.png 128x128@2x.png icon.png icon.ico icon.icns; do
  cp "$tmp/$file" "$out/$file"
done

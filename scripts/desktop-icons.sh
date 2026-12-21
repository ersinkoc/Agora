#!/bin/sh
# Render the web icon with the Tauri CLI version used by desktop.yml.
set -eu
cd "$(dirname "$0")/.."
out=apps/desktop/src-tauri/icons
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
render() {
  npx --yes @tauri-apps/cli@2.12.4 icon apps/web/public/icon.svg --output "$tmp" "$@"
}
# The standard set includes the multi-resolution containers and unused mobile assets.
render
render --png 16 --png 22
mkdir -p "$out"
for file in 16x16.png 22x22.png 32x32.png 64x64.png 128x128.png 128x128@2x.png icon.png icon.ico icon.icns; do
  cp "$tmp/$file" "$out/$file"
done
# Tauri emits the same ICNS entries in random order. Sort whole entries by type for a reproducible file.
node - "$out/icon.icns" <<'JS'
const fs = require('node:fs');
const path = process.argv[2];
const data = fs.readFileSync(path);
const entries = [];
for (let offset = 8; offset < data.length;) {
  const size = data.readUInt32BE(offset + 4);
  if (size < 8 || offset + size > data.length) throw new Error('Invalid ICNS entry');
  entries.push(data.subarray(offset, offset + size));
  offset += size;
}
fs.writeFileSync(path, Buffer.concat([data.subarray(0, 8), ...entries.sort(Buffer.compare)]));
JS

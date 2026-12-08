#!/usr/bin/env sh
# ADR-0019 Amendment A (t-601): checks scripts/release-manifest.mjs and the manifest's signature namespace, as the release workflow uses
# them, with a throw-away key (never the release key): the manifest names exactly the binaries with their size and SHA-256; a tag that
# is not vX.Y.Z or vX.Y.Z-preview.N is refused; a manifest signed under `agora-release-manifest` verifies only under that namespace, and a
# signature made for a file (namespace `file`) never passes for the manifest. ADR-0019 Amendment B (t-4541): scripts/desktop-manifest.mjs
# names exactly the desktop installers, refuses an installer it does not know and a release without any, and its manifest's namespace
# `agora-desktop-manifest` is no other's. Needs node and ssh-keygen.
set -eu
root=$(git rev-parse --show-toplevel)
work=$(mktemp -d "${TMPDIR:-/tmp}/release-manifest.XXXXXX")
trap 'rm -rf "$work"' EXIT
dist="$work/dist"
mkdir -p "$dist"
printf 'linux binary' > "$dist/agora-x86_64-unknown-linux-gnu"
printf 'windows binary!' > "$dist/agora-x86_64-pc-windows-msvc.exe"
printf 'mac' > "$dist/agora-aarch64-apple-darwin"
printf 'x  agora-x86_64-unknown-linux-gnu\n' > "$dist/agora-x86_64-unknown-linux-gnu.sha256"
printf 'sig' > "$dist/agora-x86_64-unknown-linux-gnu.sig"
node "$root/scripts/release-manifest.mjs" "$dist" v0.3.50 1700000000000 >/dev/null
sha() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }
want="{\"format\":1,\"version\":\"0.3.50\",\"channel\":\"stable\",\"published_ms\":1700000000000,\"targets\":[{\"target\":\"aarch64-apple-darwin\",\"file\":\"agora-aarch64-apple-darwin\",\"size\":3,\"sha256\":\"$(sha "$dist/agora-aarch64-apple-darwin")\"},{\"target\":\"x86_64-pc-windows-msvc\",\"file\":\"agora-x86_64-pc-windows-msvc.exe\",\"size\":15,\"sha256\":\"$(sha "$dist/agora-x86_64-pc-windows-msvc.exe")\"},{\"target\":\"x86_64-unknown-linux-gnu\",\"file\":\"agora-x86_64-unknown-linux-gnu\",\"size\":12,\"sha256\":\"$(sha "$dist/agora-x86_64-unknown-linux-gnu")\"}]}"
got=$(cat "$dist/agora-manifest.json")
[ "$got" = "$want" ] || { echo "check-release-manifest: unexpected manifest:"; echo "$got"; echo "want:"; echo "$want"; exit 1; }
node "$root/scripts/release-manifest.mjs" "$dist" v0.3.50-preview.2 1 >/dev/null
grep -q '"version":"0.3.50-preview.2","channel":"preview"' "$dist/agora-manifest.json" || { echo "check-release-manifest: preview tag"; exit 1; }
for bad in 0.3.50 v0.3 v0.3.50-rc.1 'v0.3.50;x' v0.3.50-preview; do
  if node "$root/scripts/release-manifest.mjs" "$dist" "$bad" 1 >/dev/null 2>&1; then echo "check-release-manifest: tag $bad was taken"; exit 1; fi
done
# The signature: namespace agora-release-manifest, never interchangeable with a file's.
ssh-keygen -q -t ed25519 -N '' -C agora-release -f "$work/key"
printf 'agora-release %s\n' "$(cut -d' ' -f1,2 "$work/key.pub")" > "$work/allowed"
m="$dist/agora-manifest.json"
ssh-keygen -q -Y sign -f "$work/key" -n agora-release-manifest "$m"
verify() { ssh-keygen -Y verify -f "$work/allowed" -I agora-release -n "$1" -s "$2" < "$m" >/dev/null 2>&1; }
verify agora-release-manifest "$m.sig" || { echo "check-release-manifest: the manifest's signature does not verify"; exit 1; }
if verify file "$m.sig"; then echo "check-release-manifest: a manifest signature passed as a file's"; exit 1; fi
cp "$m.sig" "$work/manifest.sig"; rm "$m.sig"
ssh-keygen -q -Y sign -f "$work/key" -n file "$m"
if verify agora-release-manifest "$m.sig"; then echo "check-release-manifest: a file signature passed as the manifest's"; exit 1; fi

# ADR-0019 Amendment B: the desktop installers' manifest, beside the program's in the same folder (each script reads only its own files).
for f in agora-desktop-linux-x86_64.AppImage agora-desktop-linux-amd64.deb agora-desktop-macos-arm64.dmg agora-desktop-windows-x64.setup.exe; do
  printf '%s bytes' "$f" > "$dist/$f"
  printf 'x  %s\n' "$f" > "$dist/$f.sha256"
done
node "$root/scripts/desktop-manifest.mjs" "$dist" v0.3.63 1700000000000 >/dev/null
entry() { printf '{"system":"%s","file":"%s","size":%s,"sha256":"%s"}' "$1" "$2" "$(wc -c < "$dist/$2" | tr -d ' ')" "$(sha "$dist/$2")"; }
want="{\"format\":1,\"version\":\"0.3.63\",\"channel\":\"stable\",\"published_ms\":1700000000000,\"installers\":[$(entry linux-x86_64 agora-desktop-linux-x86_64.AppImage),$(entry linux-x86_64-deb agora-desktop-linux-amd64.deb),$(entry macos-arm64 agora-desktop-macos-arm64.dmg),$(entry windows-x64 agora-desktop-windows-x64.setup.exe)]}"
d="$dist/agora-desktop-manifest.json"
got=$(cat "$d")
[ "$got" = "$want" ] || { echo "check-release-manifest: unexpected desktop manifest:"; echo "$got"; echo "want:"; echo "$want"; exit 1; }
# The program's manifest, made with the installers in the folder, still names the three programs only.
node "$root/scripts/release-manifest.mjs" "$dist" v0.3.63 1 >/dev/null
if grep -q desktop "$m" || [ "$(grep -o '"target":' "$m" | wc -l | tr -d ' ')" != 3 ]; then
  echo "check-release-manifest: the program's manifest took a desktop installer"; exit 1
fi
node "$root/scripts/desktop-manifest.mjs" "$dist" v0.3.63-preview.1 1 >/dev/null
grep -q '"version":"0.3.63-preview.1","channel":"preview"' "$d" || { echo "check-release-manifest: desktop preview tag"; exit 1; }
if node "$root/scripts/desktop-manifest.mjs" "$dist" v0.3 1 >/dev/null 2>&1; then echo "check-release-manifest: desktop tag v0.3 was taken"; exit 1; fi
printf 'new' > "$dist/agora-desktop-linux-arm64.AppImage"
if node "$root/scripts/desktop-manifest.mjs" "$dist" v0.3.63 1 >/dev/null 2>&1; then
  echo "check-release-manifest: an installer the script does not know was taken"; exit 1
fi
rm "$dist"/agora-desktop-*
if node "$root/scripts/desktop-manifest.mjs" "$dist" v0.3.63 1 >/dev/null 2>&1; then
  echo "check-release-manifest: a release without desktop installers got a desktop manifest"; exit 1
fi
# Its signature: namespace agora-desktop-manifest only; neither a file's nor the program manifest's passes for it, nor it for them.
printf '%s\n' "$want" > "$d"
dverify() { ssh-keygen -Y verify -f "$work/allowed" -I agora-release -n "$1" -s "$2" < "$d" >/dev/null 2>&1; }
ssh-keygen -q -Y sign -f "$work/key" -n agora-desktop-manifest "$d"
dverify agora-desktop-manifest "$d.sig" || { echo "check-release-manifest: the desktop manifest's signature does not verify"; exit 1; }
for ns in file agora-release-manifest; do
  if dverify "$ns" "$d.sig"; then echo "check-release-manifest: a desktop manifest signature passed under $ns"; exit 1; fi
done
for ns in file agora-release-manifest; do
  rm -f "$d.sig"
  ssh-keygen -q -Y sign -f "$work/key" -n "$ns" "$d"
  if dverify agora-desktop-manifest "$d.sig"; then echo "check-release-manifest: a $ns signature passed as the desktop manifest's"; exit 1; fi
done
echo "check-release-manifest: ok"

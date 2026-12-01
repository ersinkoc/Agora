#!/usr/bin/env sh
# ADR-0019 Amendment A (t-601): checks scripts/release-manifest.mjs and the manifest's signature namespace, as the release workflow uses
# them, with a throw-away key (never the release key): the manifest names exactly the binaries with their size and SHA-256; a tag that
# is not vX.Y.Z or vX.Y.Z-preview.N is refused; a manifest signed under `agora-release-manifest` verifies only under that namespace, and a
# signature made for a file (namespace `file`) never passes for the manifest. Needs node and ssh-keygen.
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
echo "check-release-manifest: ok"

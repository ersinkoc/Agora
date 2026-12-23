#!/bin/sh
# Installs the newest published release with install.sh into scratch folders and checks that it runs, then verifies this system's
# desktop installers from the same release without installing them (t-4509). ci.yml's release-install job runs it on Linux, macOS and
# (desktop installer only, in Git Bash) Windows; scripts/check-release-install.ps1 runs install.ps1 there.
#
#   sh scripts/check-release-install.sh            # needs the network: it downloads the release
#   sh scripts/check-release-install.sh --offline  # skips (the same: AGORA_OFFLINE=1)
#   sh scripts/check-release-install.sh --desktop  # also install.sh --desktop (ci.yml's runners): on macOS it writes /Applications
#
# - install.sh runs from this checkout with a scratch HOME and AGORA_HOME, --dir, --no-modify-path and --no-service, never --unsigned:
#   it must verify the checksum and the release signature itself. Then `<dir>/agora --version` must say the newest release's version,
#   found here from where `releases/latest` redirects, apart from the installer; the scratch home must hold only the pinned release key,
#   equal to docs/security/release-key.pub.
# - Each desktop installer this system has (Linux: the AppImage and the .deb; macOS: the DMG of this architecture; Windows: the setup
#   program) must match its `.sha256` and its `.sig` must verify against docs/security/release-key.pub (`ssh-keygen -Y verify`, the
#   namespace `file`, as release.yml signs it). From 0.3.63 the release's `agora-desktop-manifest.json` must verify under its own
#   namespace `agora-desktop-manifest`, name the release's version, and name each of those installers exactly (system, file, size and
#   SHA-256), as the install scripts check it (ADR-0019 Amendment B, step 3).
#
# - With --desktop, install.sh installs the desktop app too (ADR-0048 Amendment G), and it must be there: on Linux the AppImage beside
#   the program, runnable and byte for byte the release's; on macOS Agora.app (in /Applications when it may be written, else the
#   scratch home's Applications) saying the release's version. Only ci.yml passes it, on throwaway runners: by hand on a Mac it would
#   replace the real app. A running app is left as it is by install.sh, so then the check fails and says to quit it.
#
# A download that fails is a failure, never a skip: only --offline skips. Prints one line per check and exits non-zero on a failure.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
offline="${AGORA_OFFLINE:-}"
with_app=""
for a in "$@"; do
    case "$a" in
        --offline) offline=1 ;;
        --desktop) with_app=--desktop ;;
        *) echo "check-release-install: unknown option: $a" >&2; exit 2 ;;
    esac
done
# install.sh installs the desktop app by default (t-8934); this check asks for it only with --desktop.
app_flag=--no-desktop
[ -z "$with_app" ] || app_flag=$with_app
if [ -n "$offline" ] && [ "$offline" != 0 ]; then
    echo "check-release-install: skipped (offline)"
    exit 0
fi

fail() { echo "FAIL  $*" >&2; exit 1; }
ok() { echo "ok    $*"; }

# The program's name and where it is published, as install.sh says them (the one place they are written).
bin=$(sed -n "s/^BIN=//p" "$root/install.sh")
repos=$(sed -n "s/^REPOS=//p" "$root/install.sh" | tr -d "'")
if [ -z "$bin" ] || [ -z "$repos" ]; then fail "install.sh names no BIN or REPOS"; fi
key="$root/docs/security/release-key.pub"

command -v curl > /dev/null 2>&1 || fail "curl is needed"
command -v ssh-keygen > /dev/null 2>&1 || fail "ssh-keygen is needed"
if ssh-keygen -Y verify < /dev/null 2>&1 | grep -q 'option -- Y'; then
    fail "this ssh-keygen cannot verify signatures (OpenSSH 8.1 or newer is needed)"
fi
sha256_of() {
    if command -v sha256sum > /dev/null 2>&1; then sha256sum "$1" | awk '{print tolower($1)}'
    else shasum -a 256 "$1" | awk '{print tolower($1)}'; fi
}
fetch() {
    curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --retry 3 --max-time 600 -o "$2" "$1"
}

# The newest release, apart from the installer: where `releases/latest` redirects, on the first repository that has one (the installer
# tries them in the same order).
where=""
for repo in $repos; do
    base="https://github.com/$repo/releases"
    if where=$(curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --retry 3 --max-time 60 \
        -o /dev/null -w '%{url_effective}' "$base/latest" 2> /dev/null); then
        break
    fi
    where=""
done
[ -n "$where" ] || fail "could not reach releases/latest of any of: $repos"
tag=${where%/}
tag=${tag##*/}
version=${tag#v}
case "$tag" in v[0-9]*) ;; *) fail "$base/latest leads to $where, not a release tag" ;; esac
case "$version" in *[!0-9.]*) fail "not a release version: $version" ;; esac
ok "the newest release is $version"

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
# Whether this release is 0.3.63 or newer: from it each release publishes a signed desktop manifest (ADR-0019 Amendment B).
from_0363() { awk -v v="$version" 'BEGIN { split(v, x, "."); exit !(x[1] > 0 || x[2] > 3 || (x[2] == 3 && x[3] + 0 >= 63)) }'; }
os=$(uname -s)
arch=$(uname -m)

# 1. install.sh (Linux and macOS; Windows has install.ps1, checked by check-release-install.ps1).
case "$os" in
    Linux | Darwin)
        mkdir -p "$scratch/home" "$scratch/bin"
        # Nothing of the runner's home: only what the installer writes is in the scratch home.
        if ! env HOME="$scratch/home" AGORA_HOME="$scratch/home/.$bin" SHELL=/bin/sh AGORA_VERSION= AGORA_INSTALL_DIR= \
            sh "$root/install.sh" --dir "$scratch/bin" --no-modify-path --no-service "$app_flag" > "$scratch/install.log" 2>&1; then
            cat "$scratch/install.log" >&2
            fail "install.sh failed"
        fi
        cat "$scratch/install.log"
        grep -qx "Checksum and release signature verified" "$scratch/install.log" \
            || fail "install.sh did not say it verified the release signature"
        said=$("$scratch/bin/$bin" --version 2>&1 | sed -n 1p)
        [ "$said" = "Agora $version" ] || fail "the installed program says '$said', not 'Agora $version'"
        ok "install.sh installed $version into a scratch folder and '$bin --version' says '$said'"
        # ADR-0188 (S3): the second name `wing` is a link to the program beside it, and is the program. A release before 0.3.99 does
        # not know it, and gets none.
        if awk -v v="$version" 'BEGIN { split(v, x, "."); exit !(x[1] > 0 || x[2] > 3 || (x[2] == 3 && x[3] + 0 >= 99)) }'; then
            [ -L "$scratch/bin/wing" ] && [ "$(readlink "$scratch/bin/wing")" = "$bin" ] \
                || fail "install.sh made no second name wing linked to $bin"
            said=$("$scratch/bin/wing" --version 2>&1 | sed -n 1p)
            [ "$said" = "Agora $version" ] || fail "the second name says '$said', not 'Agora $version'"
            ok "the second name 'wing' is a link to $bin and says '$said'"
        else
            if [ -e "$scratch/bin/wing" ] || [ -L "$scratch/bin/wing" ]; then fail "install.sh made the second name wing beside $version, which does not know it"; fi
            ok "no second name 'wing' beside $version, which does not know it"
        fi
        cmp -s "$scratch/home/.$bin/release-key" "$key" || fail "the pinned release key is not docs/security/release-key.pub"
        if [ -n "$with_app" ]; then
            # From 0.3.63 the release's signed desktop manifest is checked too (ADR-0019 Amendment B), and the line says so.
            app_line="Desktop app: checksum and release signature verified"
            if from_0363; then app_line="Desktop app: checksum, release signature and desktop manifest verified"; fi
            grep -qx "$app_line" "$scratch/install.log" || fail "install.sh --desktop did not say '$app_line'"
            # A running app is left as it is, so the copy in place is not this run's: nothing was checked (by hand on a Mac).
            if grep -q "the desktop app is running" "$scratch/install.log"; then
                fail "the desktop app is running, so install.sh left it as it is and nothing of it was checked: quit it, then run the check again"
            fi
            case "$os" in
                Linux)
                    [ -x "$scratch/bin/$bin-desktop-linux-x86_64.AppImage" ] || fail "install.sh --desktop put no runnable AppImage beside the program"
                    ;;
                Darwin)
                    if [ -w /Applications ]; then apps=/Applications; else apps="$scratch/home/Applications"; fi
                    app_said=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$apps/Agora.app/Contents/Info.plist" 2>&1) \
                        || fail "install.sh --desktop put no Agora.app in $apps"
                    [ "$app_said" = "$version" ] || fail "the Agora.app install.sh put in $apps says $app_said, not $version"
                    ok "install.sh --desktop installed Agora.app $app_said in $apps"
                    ;;
            esac
        fi
        left=$(cd "$scratch/home" && find . -type f ! -path './Applications/*' | sort)
        [ "$left" = "./.$bin/release-key" ] || fail "install.sh left other files in the scratch home: $left"
        ok "the scratch home holds only the pinned release key (no PATH edits, no service)"
        ;;
    MINGW* | MSYS* | CYGWIN*) ;;
    *) fail "no release for $os" ;;
esac

# 2. This system's desktop installers, verified, not installed.
case "$os/$arch" in
    Linux/x86_64 | Linux/amd64) desktop="$bin-desktop-linux-x86_64.AppImage $bin-desktop-linux-amd64.deb" ;;
    Darwin/arm64 | Darwin/aarch64) desktop="$bin-desktop-macos-arm64.dmg" ;;
    MINGW*/x86_64 | MSYS*/x86_64 | CYGWIN*/x86_64) desktop="$bin-desktop-windows-x64.setup.exe" ;;
    *) desktop="" ;;
esac
if [ -z "$desktop" ]; then
    echo "skip  no desktop installer is published for $os on $arch"
fi
# ADR-0019 Amendment B (step 3): from 0.3.63 the release's signed desktop manifest names each installer, checked here as the install
# scripts check it: its signature under its own namespace, its version, and each installer's exact entry below.
with_manifest=""
if [ -n "$desktop" ] && from_0363; then
    murl="$base/download/v$version/$bin-desktop-manifest.json"
    fetch "$murl" "$scratch/desktop-manifest.json" || fail "download failed: $murl"
    fetch "$murl.sig" "$scratch/desktop-manifest.json.sig" || fail "download failed: $murl.sig"
    ssh-keygen -Y verify -f "$key" -I agora-release -n agora-desktop-manifest -s "$scratch/desktop-manifest.json.sig" \
        < "$scratch/desktop-manifest.json" > /dev/null 2>&1 \
        || fail "the desktop manifest's signature does not verify against the release key (namespace agora-desktop-manifest)"
    grep -qF "\"version\":\"$version\"" "$scratch/desktop-manifest.json" || fail "the signed desktop manifest does not name $version"
    ok "the desktop manifest of $version: release signature verified (namespace agora-desktop-manifest)"
    with_manifest=1
fi
for f in $desktop; do
    url="$base/download/v$version/$f"
    fetch "$url" "$scratch/$f" || fail "download failed: $url"
    fetch "$url.sha256" "$scratch/$f.sha256" || fail "download failed: $url.sha256"
    fetch "$url.sig" "$scratch/$f.sig" || fail "download failed: $url.sig"
    want=$(awk '{print tolower($1); exit}' "$scratch/$f.sha256")
    got=$(sha256_of "$scratch/$f")
    if [ "${#want}" -ne 64 ] || [ "$want" != "$got" ]; then fail "$f does not match its .sha256"; fi
    ssh-keygen -Y verify -f "$key" -I agora-release -n file -s "$scratch/$f.sig" < "$scratch/$f" > /dev/null 2>&1 \
        || fail "$f's signature does not verify against the release key"
    ok "$f: checksum and release signature verified ($(wc -c < "$scratch/$f" | tr -d ' ') bytes, not installed)"
    if [ -n "$with_manifest" ]; then
        case "$f" in
            *.AppImage) system=linux-x86_64 ;;
            *.deb) system=linux-x86_64-deb ;;
            *.dmg) system=macos-arm64 ;;
            *.exe) system=windows-x64 ;;
            *) fail "$f has no system in the desktop manifest" ;;
        esac
        grep -qF "{\"system\":\"$system\",\"file\":\"$f\",\"size\":$(wc -c < "$scratch/$f" | tr -d ' '),\"sha256\":\"$got\"}" \
            "$scratch/desktop-manifest.json" || fail "$f is not the installer the signed desktop manifest of $version names"
        ok "$f: the signed desktop manifest names it ($system)"
    fi
    if [ -n "$with_app" ] && [ -f "$scratch/bin/$f" ]; then
        [ "$(sha256_of "$scratch/bin/$f")" = "$want" ] || fail "the $f install.sh --desktop put in place is not the release's"
        ok "install.sh --desktop installed $f, runnable and byte for byte the release's"
    fi
    rm -f "$scratch/$f"
done

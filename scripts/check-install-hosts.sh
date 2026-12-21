#!/bin/sh
# install.sh against stand-in release hosts (no network): which repository the files come from when one of them is missing, that
# --base-url names the only one, and that a host that serves a release the key did not sign is passed by. Run by hand, Linux or macOS:
#
#   sh scripts/check-install-hosts.sh
#
# `curl` is replaced by a shim that serves https://github.com/<owner>/<repo>/... from a scratch folder; the installer is a copy whose
# pinned release key is this run's own key (the real installer's key never signed these files).
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
fail() { echo "FAIL  $*" >&2; exit 1; }
ok() { echo "ok    $*"; }
command -v ssh-keygen > /dev/null 2>&1 || fail "ssh-keygen is needed"
if ssh-keygen -Y verify < /dev/null 2>&1 | grep -q 'option -- Y'; then fail "ssh-keygen 8.1 or newer is needed"; fi

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
fix="$scratch/fix"
mkdir -p "$fix" "$scratch/shim"

case "$(uname -s)-$(uname -m)" in
    Linux-x86_64 | Linux-amd64) target=x86_64-unknown-linux-gnu ;;
    Linux-aarch64 | Linux-arm64) target=aarch64-unknown-linux-gnu ;;
    Darwin-arm64) target=aarch64-apple-darwin ;;
    Darwin-x86_64) target=x86_64-apple-darwin ;;
    *) echo "skip  no release target for this system"; exit 0 ;;
esac
name="agora-$target"

# Two keys: the release key (this run's) and another one.
ssh-keygen -q -t ed25519 -N '' -C t -f "$scratch/good" > /dev/null
ssh-keygen -q -t ed25519 -N '' -C t -f "$scratch/other" > /dev/null
pub=$(awk '{print $1 " " $2}' "$scratch/good.pub")
sed "s|^RELEASE_KEY=.*|RELEASE_KEY='agora-release $pub'|" "$root/install.sh" > "$scratch/install.sh"
grep -q "agora-release $pub" "$scratch/install.sh" || fail "could not set the test key in the installer copy"

# A fake curl: `-o FILE URL`, or `-o /dev/null -w '%{url_effective}' URL` (the newest release's address after the redirect).
cat > "$scratch/shim/curl" << 'SHIM'
#!/bin/sh
out=""; effective=""; url=""
while [ $# -gt 0 ]; do
    case "$1" in
        -o) out="$2"; shift 2 ;;
        -w) effective="$2"; shift 2 ;;
        --retry | --max-time | --proto | --tlsv1.2) case "$1" in --tlsv1.2) shift ;; *) shift 2 ;; esac ;;
        -*) shift ;;
        *) url="$1"; shift ;;
    esac
done
case "$url" in https://github.com/*) rest=${url#https://github.com/} ;; *) echo "curl: not https: $url" >&2; exit 1 ;; esac
case "$rest" in
    */releases/latest)
        repo=${rest%/releases/latest}
        [ -f "$FIX/$repo/latest" ] || exit 22
        [ -z "$effective" ] || printf 'https://github.com/%s/releases/tag/v%s' "$repo" "$(cat "$FIX/$repo/latest")"
        exit 0 ;;
esac
[ -f "$FIX/$rest" ] || exit 22
[ "$out" = /dev/null ] || cp "$FIX/$rest" "$out"
SHIM
chmod +x "$scratch/shim/curl"

# One release of `$1` (a repo) as version `$2`, signed by key `$3`.
release() {
    repo=$1; v=$2; key=$3
    d="$fix/$repo/releases/download/v$v"
    mkdir -p "$d"
    printf '#!/bin/sh\necho "Agora %s"\n' "$v" > "$d/$name"
    chmod +x "$d/$name"
    sum=$(sha256sum "$d/$name" 2> /dev/null | awk '{print $1}' || true)
    [ -n "$sum" ] || sum=$(shasum -a 256 "$d/$name" | awk '{print $1}')
    echo "$sum  $name" > "$d/$name.sha256"
    cp "$d/$name" "$scratch/sign-me"
    rm -f "$scratch/sign-me.sig"
    ssh-keygen -q -Y sign -f "$key" -n file "$scratch/sign-me" > /dev/null
    mv "$scratch/sign-me.sig" "$d/$name.sig"
    size=$(wc -c < "$d/$name" | tr -d ' ')
    printf '{"format":1,"version":"%s","channel":"stable","published_ms":1,"targets":[{"target":"%s","file":"%s","size":%s,"sha256":"%s"}]}\n' \
        "$v" "$target" "$name" "$size" "$sum" > "$d/agora-manifest.json"
    cp "$d/agora-manifest.json" "$scratch/sign-me"
    rm -f "$scratch/sign-me.sig"
    ssh-keygen -q -Y sign -f "$key" -n agora-release-manifest "$scratch/sign-me" > /dev/null
    mv "$scratch/sign-me.sig" "$d/agora-manifest.json.sig"
    echo "$v" > "$fix/$repo/latest"
}

run() { # run ARGS...: installs into a fresh folder; prints the log; the exit status is the installer's
    rm -rf "$scratch/bin" "$scratch/home"
    mkdir -p "$scratch/bin" "$scratch/home"
    env HOME="$scratch/home" AGORA_HOME="$scratch/home/.agora" SHELL=/bin/sh AGORA_VERSION= AGORA_INSTALL_DIR= AGORA_BASE_URL= \
        PATH="$scratch/shim:$PATH" FIX="$fix" \
        sh "$scratch/install.sh" --dir "$scratch/bin" --no-modify-path --no-service --no-desktop "$@" 2>&1
}
installed() { "$scratch/bin/agora" --version 2> /dev/null | sed -n 1p; }

new=agorawing/agora
old=ersinkoc/Agora

# 1. Only the old repository has a release (the new one does not exist yet): the install comes from it.
release "$old" 9.9.9 "$scratch/good"
run > "$scratch/log" || { cat "$scratch/log" >&2; fail "1: the install failed with only the old repository"; }
[ "$(installed)" = "Agora 9.9.9" ] || fail "1: installed '$(installed)'"
ok "only the old repository has a release: installed from it"

# 2. Both have releases: the highest is used (here the new repository's).
release "$new" 9.9.10 "$scratch/good"
run > "$scratch/log" || { cat "$scratch/log" >&2; fail "2: the install failed"; }
[ "$(installed)" = "Agora 9.9.10" ] || fail "2: installed '$(installed)'"
ok "both repositories have releases: the highest is installed"

# 3. A version named on purpose that only the old repository has.
run --version 9.9.9 > "$scratch/log" || { cat "$scratch/log" >&2; fail "3: --version failed"; }
[ "$(installed)" = "Agora 9.9.9" ] || fail "3: installed '$(installed)'"
ok "--version 9.9.9 is found in the repository that has it"

# 4. --base-url names the only address: the old one, though the new one has a newer release.
run --base-url "https://github.com/$old/releases/download" > "$scratch/log" || { cat "$scratch/log" >&2; fail "4: --base-url failed"; }
[ "$(installed)" = "Agora 9.9.9" ] || fail "4: installed '$(installed)'"
ok "--base-url is the only address used"
# ... and an address that is not https is refused before anything is fetched.
if run --base-url "http://example.test/releases" > "$scratch/log"; then fail "4: an http address was accepted"; fi
grep -q "https://" "$scratch/log" || fail "4: the refusal does not say https"
ok "an address that is not https is refused"

# 5. The first host names a newer release but serves one signed by another key (a stranger's repository at that address): it is passed
# by, and the release the second host serves is installed.
release "$new" 9.9.11 "$scratch/other"
run > "$scratch/log" || { cat "$scratch/log" >&2; fail "5: the install failed because of a host that serves a forged release"; }
[ "$(installed)" = "Agora 9.9.9" ] || fail "5: installed '$(installed)'"
ok "a host that serves a release signed by another key is passed by"

# 6. Every host serves one signed by another key: refused, nothing installed.
release "$old" 9.9.12 "$scratch/other"
if run > "$scratch/log"; then cat "$scratch/log" >&2; fail "6: a release signed by another key was installed"; fi
[ ! -e "$scratch/bin/agora" ] || fail "6: a program was installed"
ok "when every host serves a release signed by another key, nothing is installed"

# 7. Both hosts serve good releases: the highest wins, whichever host it is on (a tie keeps the earlier host).
release "$new" 9.9.13 "$scratch/good"
release "$old" 9.9.14 "$scratch/good"
run > "$scratch/log" || { cat "$scratch/log" >&2; fail "7: the install failed"; }
[ "$(installed)" = "Agora 9.9.14" ] || fail "7: installed '$(installed)'"
ok "the highest release that checks out is installed, from the host that has it"
echo "all ok"

#!/bin/sh
# Tests install.sh's checks against a release host played by a fake curl, with real ssh-keygen signatures under a test key (t-832
# F2260): the program must be the version asked for (from 0.3.50 by the signed manifest, before by what the program says), and the
# newest release older than the copy it replaces is installed only when its version was named.
#
#   sh scripts/test-install.sh
#
# Needs ssh-keygen with -Y (OpenSSH 8.1 or newer) and sha256sum or shasum. Prints one line per case and exits non-zero on a failure.
set -u

root=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/fake" "$T/host" "$T/keys"

if ! command -v ssh-keygen > /dev/null 2>&1 || ssh-keygen -Y verify < /dev/null 2>&1 | grep -q 'option -- Y'; then
    echo "test-install: skipped (no ssh-keygen with -Y)"
    exit 0
fi

# The installer with the test key in place of the release key.
ssh-keygen -q -t ed25519 -N '' -f "$T/keys/release" -C test
pub=$(cut -d' ' -f1,2 "$T/keys/release.pub")
sed "s|^RELEASE_KEY=.*|RELEASE_KEY='agora-release $pub'|" "$root/install.sh" > "$T/install.sh"

case "$(uname -s)/$(uname -m)" in
    Linux/x86_64 | Linux/amd64) target=x86_64-unknown-linux-gnu ;;
    Linux/aarch64 | Linux/arm64) target=aarch64-unknown-linux-gnu ;;
    Darwin/arm64 | Darwin/aarch64) target=aarch64-apple-darwin ;;
    Darwin/x86_64)
        if [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = 1 ]; then target=aarch64-apple-darwin; else target=x86_64-apple-darwin; fi
        ;;
    *) echo "test-install: skipped (no release target here)"; exit 0 ;;
esac
name="agora-$target"

sha() { if command -v sha256sum > /dev/null 2>&1; then sha256sum "$1" | awk '{print $1}'; else shasum -a 256 "$1" | awk '{print $1}'; fi; }

# The host: `latest` redirects to $T/latest's tag; a download is the file of that name under host/<tag>/.
cat > "$T/fake/curl" << CURL
#!/bin/sh
out=""; url=""; effective=0
while [ \$# -gt 0 ]; do
    case "\$1" in
        -o) out="\$2"; shift 2 ;;
        -w) effective=1; shift 2 ;;
        --max-time | --retry | --proto) shift 2 ;;
        -*) shift ;;
        *) url="\$1"; shift ;;
    esac
done
if [ "\$effective" = 1 ]; then echo "https://github.com/ersinkoc/Agora/releases/tag/v\$(cat "$T/latest")"; exit 0; fi
tag=\$(basename "\$(dirname "\$url")")
f="$T/host/\$tag/\$(basename "\$url")"
[ -f "\$f" ] || exit 22
cp "\$f" "\$out"
CURL
chmod 755 "$T/fake/curl"

# Publishes under tag v$1 a program that says it is $2, its checksum and signature, and (from 0.3.50, or when $3 is given) a signed
# manifest naming version ${3:-$1} with that program's size and SHA-256 (or the SHA-256 in $4).
publish() {
    d="$T/host/v$1"
    rm -rf "$d"
    mkdir -p "$d"
    printf '#!/bin/sh\necho "Agora %s"\n' "$2" > "$d/$name"
    chmod 755 "$d/$name"
    sha "$d/$name" > "$d/$name.sha256"
    ssh-keygen -q -Y sign -f "$T/keys/release" -n file "$d/$name" 2> /dev/null
    if [ -n "${3:-}" ] || awk -v v="$1" 'BEGIN { split(v, x, "."); exit !(x[1] > 0 || x[2] > 3 || (x[2] == 3 && x[3] >= 50)) }'; then
        size=$(wc -c < "$d/$name" | tr -d ' ')
        printf '{"format":1,"version":"%s","channel":"stable","published_ms":5,"targets":[{"target":"%s","file":"%s","size":%s,"sha256":"%s"}]}\n' \
            "${3:-$1}" "$target" "$name" "$size" "${4:-$(sha "$d/$name")}" > "$d/agora-manifest.json"
        ssh-keygen -q -Y sign -f "$T/keys/release" -n agora-release-manifest "$d/agora-manifest.json" 2> /dev/null
    fi
}

failures=0
# Runs the installer into a fresh home with an installed copy that says $1 (none when empty) and the arguments after it; prints the
# exit code and leaves what was installed in $T/dir/agora.
install() {
    old="$1"
    shift
    rm -rf "${T:?}/home" "${T:?}/dir"
    mkdir -p "$T/home" "$T/dir"
    if [ -n "$old" ]; then
        printf '#!/bin/sh\necho "Agora %s"\n' "$old" > "$T/dir/agora"
        chmod 755 "$T/dir/agora"
    fi
    PATH="$T/fake:$PATH" HOME="$T/home" AGORA_HOME="$T/home/.agora" AGORA_INSTALL_DIR="$T/dir" \
        sh "$T/install.sh" --no-modify-path --no-service "$@" > "$T/out" 2>&1
    echo $?
}
installed() { "$T/dir/agora" --version 2> /dev/null || echo none; }
expect() { # case, wanted exit (0 or non-zero), wanted installed version line, actual exit
    case_name="$1"
    want_ok="$2"
    want="$3"
    code="$4"
    got=$(installed)
    if { [ "$want_ok" = ok ] && [ "$code" = 0 ]; } || { [ "$want_ok" = refused ] && [ "$code" != 0 ]; }; then
        if [ "$got" = "$want" ]; then
            echo "ok   $case_name"
            return
        fi
    fi
    echo "FAIL $case_name: exit $code, installed $got (wanted $want_ok, $want)"
    sed 's/^/     /' "$T/out"
    failures=$((failures + 1))
}

publish 0.3.51 0.3.51
expect "a signed release with its manifest installs" ok "Agora 0.3.51" "$(install "" --version 0.3.51)"

# The genuine manifest of 0.3.51, with an older signed program served under its tag.
genuine=$(sha "$T/host/v0.3.51/$name")
publish 0.3.51 0.3.40 0.3.51 "$genuine"
expect "from 0.3.50, a signed program that is not the manifest's is refused" refused none "$(install "" --version 0.3.51)"

publish 0.3.52 0.3.52 0.3.40
expect "a signed manifest of another version is refused" refused none "$(install "" --version 0.3.52)"

publish 0.3.53 0.3.53
printf ' ' >> "$T/host/v0.3.53/agora-manifest.json"
expect "a manifest changed after it was signed is refused" refused none "$(install "" --version 0.3.53)"

publish 0.3.54 0.3.54 "" "$(printf '%064d' 0)"
expect "a manifest whose SHA-256 is another program's is refused" refused none "$(install "" --version 0.3.54)"

publish 0.3.49 0.3.40
expect "before 0.3.50, a signed program that says another version is refused" refused none "$(install "" --version 0.3.49)"

publish 0.3.49 0.3.49
expect "before 0.3.50, a signed program that says its version installs" ok "Agora 0.3.49" "$(install "" --version 0.3.49)"

publish 0.3.9 0.3.9
echo 0.3.9 > "$T/latest"
expect "the newest, older than the copy it replaces (0.3.9 < 0.3.10), is refused" refused "Agora 0.3.10" "$(install 0.3.10)"
expect "the same version named with --version installs" ok "Agora 0.3.9" "$(install 0.3.10 --version 0.3.9)"
expect "named through AGORA_VERSION installs" ok "Agora 0.3.9" "$(export AGORA_VERSION=0.3.9; install 0.3.10)"

publish 0.3.10 0.3.10
echo 0.3.10 > "$T/latest"
expect "the newest, newer than the copy it replaces (0.3.10 > 0.3.9), installs" ok "Agora 0.3.10" "$(install 0.3.9)"

# Without an ssh-keygen that checks signatures, --unsigned: the program must still say the version asked for.
cat > "$T/fake/ssh-keygen" << 'KG'
#!/bin/sh
echo "ssh-keygen: illegal option -- Y" >&2
exit 1
KG
chmod 755 "$T/fake/ssh-keygen"
publish 0.3.51 0.3.40
expect "--unsigned, a program that says another version is refused" refused none "$(install "" --version 0.3.51 --unsigned)"
publish 0.3.51 0.3.51
expect "--unsigned, a program that says its version installs" ok "Agora 0.3.51" "$(install "" --version 0.3.51 --unsigned)"

if [ "$failures" -gt 0 ]; then
    echo "test-install: $failures failed"
    exit 1
fi
echo "test-install: all passed"

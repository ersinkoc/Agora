#!/bin/sh
# Tests install.sh's checks against a release host played by a fake curl, with real ssh-keygen signatures under a test key (t-832
# F2260): the program must be the version asked for (from 0.3.50 by the signed manifest, before by what the program says), and the
# newest release older than the copy it replaces is installed only when its version was named. The release's desktop app (ADR-0048
# Amendment G, t-8934) is installed by default where there is one and a graphical session (`--desktop` asks for it and refuses where it
# cannot be installed, `--no-desktop` leaves it out); it is checked like the program before anything changes, and installed beside it.
# macOS's path runs here too, with uname, hdiutil and ditto played by fakes (skipped on a real Mac: it would write /Applications).
#
#   sh scripts/test-install.sh
#
# Needs ssh-keygen with -Y (OpenSSH 8.1 or newer) and sha256sum or shasum. Prints one line per case and exits non-zero on a failure.
set -u

# Nothing of the caller's own settings reaches the installer: with XDG_CONFIG_HOME or ZDOTDIR set it would write outside the test's
# folder, and an AGORA_* choice would answer for a case. Each case sets what it needs.
unset XDG_CONFIG_HOME ZDOTDIR AGORA_HOME AGORA_VERSION AGORA_INSTALL_DIR AGORA_BASE_URL AGORA_DESKTOP AGORA_SESSION_DIRS

root=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d)
server=""
trap '[ -z "$server" ] || kill "$server" 2> /dev/null; rm -rf "$T"' EXIT
mkdir -p "$T/fake" "$T/host" "$T/keys" "$T/nosession" "$T/session"
: > "$T/session/gnome.desktop"

if ! command -v ssh-keygen > /dev/null 2>&1 || ssh-keygen -Y verify < /dev/null 2>&1 | grep -q 'option -- Y'; then
    echo "test-install: skipped (no ssh-keygen with -Y)"
    exit 0
fi

# The installer with the test key in place of the release key.
ssh-keygen -q -t ed25519 -N '' -f "$T/keys/release" -C test
pub=$(cut -d' ' -f1,2 "$T/keys/release.pub")
sed "s|^RELEASE_KEY=.*|RELEASE_KEY='agora-release $pub'|" "${INSTALL_SH:-$root/install.sh}" > "$T/install.sh"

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
echo "\$url" >> "$T/urls"
if [ "\$effective" = 1 ] && [ -f "$T/no-second-release" ]; then case "\$url" in */agorawing/*) echo "curl: (22) The requested URL returned error: 404" >&2; exit 22 ;; esac; fi
if [ "\$effective" = 1 ]; then echo "https://github.com/ersinkoc/Agora/releases/tag/v\$(cat "$T/latest")"; exit 0; fi
tag=\$(basename "\$(dirname "\$url")")
f="$T/host/\$tag/\$(basename "\$url")"
[ -f "\$f" ] || { echo "curl: (22) The requested URL returned error: 404" >&2; exit 22; }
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

# Publishes under tag v$1 the desktop app for this system: on Linux an AppImage that is the text "app $2", on macOS a "disk image" (a tar
# file, opened by the fake hdiutil) holding Agora.app whose Info.plist says version $2; with its checksum and signature; and (from 0.3.63,
# or when $3 is given) a desktop manifest signed under agora-desktop-manifest naming version ${3:-$1} with the installer's size and
# SHA-256 (ADR-0019 Amendment B).
publish_desktop() {
    d="$T/host/v$1"
    mkdir -p "$d"
    case "$target" in
        *-linux-gnu)
            app=agora-desktop-linux-x86_64.AppImage
            system=linux-x86_64
            printf 'app %s\n' "$2" > "$d/$app"
            ;;
        aarch64-apple-darwin)
            app=agora-desktop-macos-arm64.dmg
            system=macos-arm64
            rm -rf "$T/dmg"
            mkdir -p "$T/dmg/Agora.app/Contents/MacOS"
            printf '#!/bin/sh\nsleep 30\n' > "$T/dmg/Agora.app/Contents/MacOS/Agora"
            chmod 755 "$T/dmg/Agora.app/Contents/MacOS/Agora"
            printf '<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0">\n<dict>\n\t<key>CFBundleName</key>\n\t<string>Agora</string>\n\t<key>CFBundleShortVersionString</key>\n\t<string>%s</string>\n</dict>\n</plist>\n' "$2" \
                > "$T/dmg/Agora.app/Contents/Info.plist"
            (cd "$T/dmg" && tar -cf "$d/$app" Agora.app)
            ;;
    esac
    sha "$d/$app" > "$d/$app.sha256"
    rm -f "$d/$app.sig" "$d/agora-desktop-manifest.json" "$d/agora-desktop-manifest.json.sig"
    ssh-keygen -q -Y sign -f "$T/keys/release" -n file "$d/$app" 2> /dev/null
    if [ -z "${3:-}" ] && command -v node > /dev/null 2>&1 \
        && awk -v v="$1" 'BEGIN { split(v, x, "."); exit !(x[1] > 0 || x[2] > 3 || (x[2] == 3 && x[3] >= 63)) }'; then
        # The honest manifest is the release workflow's own writer's (scripts/desktop-manifest.mjs), so the reader is tested on its bytes.
        node "$root/scripts/desktop-manifest.mjs" "$d" "v$1" 5 > /dev/null
        ssh-keygen -q -Y sign -f "$T/keys/release" -n agora-desktop-manifest "$d/agora-desktop-manifest.json" 2> /dev/null
    elif [ -n "${3:-}" ] || awk -v v="$1" 'BEGIN { split(v, x, "."); exit !(x[1] > 0 || x[2] > 3 || (x[2] == 3 && x[3] >= 63)) }'; then
        printf '{"format":1,"version":"%s","channel":"stable","published_ms":5,"installers":[{"system":"%s","file":"%s","size":%s,"sha256":"%s"}]}\n' \
            "${3:-$1}" "$system" "$app" "$(wc -c < "$d/$app" | tr -d ' ')" "$(sha "$d/$app")" > "$d/agora-desktop-manifest.json"
        ssh-keygen -q -Y sign -f "$T/keys/release" -n agora-desktop-manifest "$d/agora-desktop-manifest.json" 2> /dev/null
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
    # ADR-0188 (S3): another program named `wing` already in the folder, when a case says so.
    if [ "${T_WING:-}" = link ]; then
        ln -s agora "$T/dir/wing"
    elif [ -n "${T_WING:-}" ]; then
        printf '%s\n' "$T_WING" > "$T/dir/wing"
    fi
    # The desktop app is left out unless a case asks for it (AGORA_DESKTOP=auto is the script's default); the graphical session is
    # none unless T_DISPLAY (a display) or T_SESSIONS (a folder of session files) says so.
    PATH="${T_TOOLS-$T/fake:$PATH}" HOME="$T/home" AGORA_HOME="$T/home/.agora" AGORA_INSTALL_DIR="$T/dir" \
        AGORA_DESKTOP="${AGORA_DESKTOP-0}" DISPLAY="${T_DISPLAY-}" WAYLAND_DISPLAY="" AGORA_SESSION_DIRS="${T_SESSIONS-$T/nosession}" \
        sh "$T/install.sh" --no-modify-path --no-service "$@" > "$T/out" 2>&1
    echo $?
}
installed() { "$T/dir/agora" --version 2> /dev/null || echo none; }
# The desktop app installed: on Linux the AppImage's text when it may run, on macOS the version in ~/Applications/Agora.app's Info.plist.
installed_app() {
    if [ -x "$T/dir/agora-desktop-linux-x86_64.AppImage" ]; then
        cat "$T/dir/agora-desktop-linux-x86_64.AppImage"
    elif [ -f "$T/home/Applications/Agora.app/Contents/Info.plist" ]; then
        tr -d '\n\t' < "$T/home/Applications/Agora.app/Contents/Info.plist" \
            | sed -n 's|.*<key>CFBundleShortVersionString</key> *<string>\([^<]*\)</string>.*|app \1|p'
    else
        echo none
    fi
}
expect_app() { # case, wanted exit, wanted program version line, wanted app ("app X" or none), actual exit
    if [ "$(installed_app)" != "$4" ]; then
        echo "FAIL $1: the desktop app installed is $(installed_app), wanted $4"
        sed 's/^/     /' "$T/out"
        failures=$((failures + 1))
        return
    fi
    expect "$1" "$2" "$3" "$5"
}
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

# A configured machine, reached from a script with no controlling terminal. /dev/tty can look writable and still refuse to open.
if setsid -w true >/dev/null 2>&1; then
    mkdir -p "$T/home/.agora"
    : > "$T/home/.agora/machine.toml"
    PATH="$T/fake:$PATH" HOME="$T/home" AGORA_HOME="$T/home/.agora" AGORA_INSTALL_DIR="$T/dir" \
        setsid -w sh "$T/install.sh" --no-modify-path --no-desktop --version 0.3.51 </dev/null > "$T/out" 2>&1
    expect "a second install without a controlling terminal finishes without asking" ok "Agora 0.3.51" "$?"
fi

cat > "$T/fake/cp" <<'EOF'
#!/bin/sh
case "$2" in
    */.agora.new.*) printf partial > "$2"; echo "simulated full disk" >&2; exit 1 ;;
esac
exec /bin/cp "$@"
EOF
chmod 755 "$T/fake/cp"
expect "a failed copy keeps the installed program" refused "Agora 0.3.40" "$(install 0.3.40 --version 0.3.51)"
rm "$T/fake/cp"
set -- "$T/dir"/.agora.new.*
if [ -e "$1" ] || ! grep -q 'simulated full disk' "$T/out"; then
    echo "FAIL a failed copy should leave no partial file"
    failures=$((failures + 1))
fi
# ADR-0188 (S3): the second name `wing` is a link to the program beside it; a second install keeps it; another program's `wing` is left
# as it is, and named.
second_name_case() { # case, wanted: link, kept or none, the version the link says (0.3.99)
    if [ "$2" = link ]; then
        if [ -L "$T/dir/wing" ] && [ "$(readlink "$T/dir/wing")" = agora ] && [ "$("$T/dir/wing" --version)" = "Agora ${3:-0.3.99}" ]; then
            echo "ok   $1"
            return
        fi
    elif [ "$2" = none ]; then
        if [ ! -e "$T/dir/wing" ] && [ ! -L "$T/dir/wing" ] && ! grep -q wing "$T/out"; then
            echo "ok   $1"
            return
        fi
    elif [ ! -L "$T/dir/wing" ] && [ "$(cat "$T/dir/wing")" = "another program" ] \
        && grep -q "note: $T/dir/wing is another program and was left as it is" "$T/out"; then
        echo "ok   $1"
        return
    fi
    echo "FAIL $1"
    find "$T/dir" -ls | sed 's/^/     /'
    sed 's/^/     /' "$T/out"
    failures=$((failures + 1))
}
# Made only beside a program that knows it: one that says it is 0.3.99 or newer, compared as numbers.
for v in 0.3.99 0.3.100 0.4.0 1.0.0; do
    publish "$v" "$v"
    expect "$v installs" ok "Agora $v" "$(install "" --version "$v")"
    second_name_case "$v: the install makes the second name wing, a link to agora" link "$v"
done
publish 0.3.98 0.3.98
expect "0.3.98 installs" ok "Agora 0.3.98" "$(install "" --version 0.3.98)"
second_name_case "0.3.98 does not know wing: none is made, and nothing is said of it" none
expect "0.3.98 installs beside a link" ok "Agora 0.3.98" "$(T_WING="link" install "0.3.99" --version 0.3.98)"
second_name_case "0.3.98 beside a link that is there: the link stays" link 0.3.98
publish 0.3.100 unreadable
expect "a program that says no version installs" ok "Agora unreadable" "$(install "" --version 0.3.100)"
second_name_case "a program that says no version: no second name is made" none
publish 0.3.51 0.3.99 0.3.51
expect "a program that says 0.3.99 installs" ok "Agora 0.3.99" "$(install "" --version 0.3.51)"
second_name_case "the program's own version decides, not the release's" link
publish 0.3.51 0.3.99-preview.1 0.3.51
expect "a preview of 0.3.99 installs" ok "Agora 0.3.99-preview.1" "$(install "" --version 0.3.51)"
second_name_case "a preview of 0.3.99 knows wing too" link 0.3.99-preview.1
publish 0.3.51 0.3.51
code=$(T_WING="link" install "0.3.40" --version 0.3.99)
[ "$code" = 0 ] || echo "FAIL the install over an earlier one exited $code"
second_name_case "an install over an earlier one keeps its link" link
code=$(T_WING="another program" install "" --version 0.3.99)
[ "$code" = 0 ] || echo "FAIL the install beside another wing exited $code"
second_name_case "another program's wing is left as it is, and named" kept
printf '#!/bin/sh\necho theirs\n' > "$T/fake/wing"
chmod 755 "$T/fake/wing"
code=$(install "" --version 0.3.99)
if [ "$code" = 0 ] && [ ! -e "$T/dir/wing" ] && [ ! -L "$T/dir/wing" ] \
    && grep -q "note: another program is named wing ($T/fake/wing)" "$T/out"; then
    echo "ok   another program's wing elsewhere on PATH: no second name is made, and it is named"
else
    echo "FAIL another program's wing elsewhere on PATH (exit $code)"
    sed 's/^/     /' "$T/out"
    failures=$((failures + 1))
fi
rm "$T/fake/wing"

# Without curl: wget's redirects are followed one by one, over https only and at most 5. A PATH with every tool of this machine but curl
# and wget, and a folder before it with the wget of the case.
mkdir "$T/tools" "$T/wget"
old_ifs=$IFS
IFS=:
for d in $PATH; do [ ! -d "$d" ] || ln -s "$d"/* "$T/tools/" 2> /dev/null; done
IFS=$old_ifs
rm -f "$T/tools/curl" "$T/tools/wget"
# The fake host sends each download on through $T/hops other https addresses, and last to $T/last (https or http).
cat > "$T/wget/wget" << WGET
#!/bin/sh
out=""; url=""; stop=0
while [ \$# -gt 0 ]; do
    case "\$1" in
        --help) echo "--max-redirect=NUMBER --server-response"; exit 0 ;;
        -O) out="\$2"; shift 2 ;;
        --max-redirect=0) stop=1; shift ;;
        -*) shift ;;
        *) url="\$1"; shift ;;
    esac
done
go() { printf '  HTTP/1.1 302 Found\\r\\n  location: %s\\r\\n' "\$1" >&2; [ -z "\$out" ] || echo "a page that says moved" > "\$out"; [ "\$stop" = 0 ] || [ -f "$T/follows" ] || exit 8; url="\$1"; }
while :; do
    echo "\$url" >> "$T/wget-urls"
    file="\$(basename "\$(dirname "\$url")")/\$(basename "\$url")"
    case "\$url" in
        */latest) go "/ersinkoc/Agora/releases/tag/v\$(cat "$T/latest")" ;;
        */tag/*) break ;;
        https://github.com/*) go "https://hop.example/1/\$file?key=secret" ;;
        https://hop.example/*)
            n=\${url#https://hop.example/}; n=\${n%%/*}; file=\${file%%\?*}
            if [ "\$n" -lt "\$(cat "$T/hops")" ]; then go "https://hop.example/\$((n + 1))/\$file?key=secret"; else go "\$(cat "$T/last")://me:key=secret@files.example/\$file?key=secret"; fi ;;
        *) break ;;
    esac
done
file=\${file%%\?*}
case "\$url" in */tag/*) ;; *) [ -f "$T/host/\$file" ] || { echo "  HTTP/1.1 404 Not Found" >&2; exit 8; } ;; esac
echo "  HTTP/1.1 200 OK" >&2
[ -z "\$out" ] || cp "$T/host/\$file" "\$out"
WGET
chmod 755 "$T/wget/wget"
said() { # case, words the installer must have said
    if grep -qF -- "$2" "$T/out"; then
        echo "ok   $1"
    else
        echo "FAIL $1: not said: $2"
        sed 's/^/     /' "$T/out"
        failures=$((failures + 1))
    fi
}
echo 0.3.51 > "$T/latest"
wget_tools="$T/wget:$T/tools"
echo 1 > "$T/hops"
echo https > "$T/last"
expect "wget: a release behind https redirects installs" ok "Agora 0.3.51" "$(T_TOOLS="$wget_tools" install "" --version 0.3.51)"
expect "wget: the newest release is found and installs" ok "Agora 0.3.51" "$(T_TOOLS="$wget_tools" install "")"
echo 4 > "$T/hops"
expect "wget: five redirects are followed" ok "Agora 0.3.51" "$(T_TOOLS="$wget_tools" install "" --version 0.3.51)"
echo 5 > "$T/hops"
expect "wget: a sixth redirect is refused" refused none "$(T_TOOLS="$wget_tools" install "" --version 0.3.51)"
said "wget: and the reason is said" "the download was redirected more than 5 times (https://hop.example/5/"
echo 1 > "$T/hops"
echo http > "$T/last"
: > "$T/wget-urls"
expect "wget: a redirect to an address that is not https is refused" refused none "$(T_TOOLS="$wget_tools" install "" --version 0.3.51)"
said "wget: and the address is named" "the download was sent to an address that is not https (http://files.example/"
if grep -q 'key=secret' "$T/out" || grep -q '^http:' "$T/wget-urls"; then
    echo "FAIL wget: the http address was asked, or what follows its ? was shown"
    failures=$((failures + 1))
else
    echo "ok   wget: the http address is never asked, and what follows its ? is not shown"
fi
: > "$T/follows"
expect "wget: one that follows redirects by itself is refused" refused none "$(T_TOOLS="$wget_tools" install "" --version 0.3.51)"
said "wget: and curl is asked for" "install curl"
rm "$T/follows"
printf '#!/bin/sh\necho "Usage: wget [-cqS] [--spider] [-O FILE] URL..." >&2\nexit 1\n' > "$T/wget/wget"
expect "wget: one that cannot stop at a redirect is refused" refused none "$(T_TOOLS="$wget_tools" install "" --version 0.3.51)"
said "wget: and curl is asked for there too" "this wget cannot check where a download comes from: install curl"

# The same with this machine's own wget against a local https server.
real_wget=$(command -v wget 2> /dev/null || true)
if [ -n "$real_wget" ] && wget --help 2>&1 | grep -q -- --max-redirect && command -v python3 > /dev/null 2>&1 && command -v openssl > /dev/null 2>&1 \
    && openssl req -x509 -newkey rsa:2048 -nodes -keyout "$T/tls.key" -out "$T/tls.pem" -days 2 -subj /CN=localhost \
        -addext 'subjectAltName=IP:127.0.0.1' > /dev/null 2>&1; then
    rm "$T/wget/wget"
    ln -s "$real_wget" "$T/wget/wget"
    echo "ca_certificate = $T/tls.pem" > "$T/wgetrc"
    cat > "$T/server.py" << 'PY'
import http.server, os, ssl, sys, threading
root = sys.argv[1]
class Plain(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_HEAD(self): self.do_GET()
    def go(self, to):
        self.send_response(302); self.send_header('Location', to); self.send_header('Content-Length', '0'); self.end_headers()
    def file(self):
        try: body = open(os.path.join(root, 'host', *self.path.split('/')[-2:]), 'rb').read()
        except OSError: return self.send_error(404)
        self.send_response(200); self.send_header('Content-Length', str(len(body))); self.end_headers()
        if self.command == 'GET': self.wfile.write(body)
    def do_GET(self): self.file()
class Tls(Plain):
    def do_GET(self):
        last = open(os.path.join(root, 'last')).read().strip()
        if self.path == '/releases/latest': self.go('/releases/tag/v' + open(os.path.join(root, 'latest')).read().strip())
        elif '/tag/' in self.path: self.send_response(200); self.send_header('Content-Length', '0'); self.end_headers()
        elif self.path.startswith('/releases/'):
            port = self.server.server_port if last == 'https' else plain.server_port
            self.go('%s://127.0.0.1:%d/files/%s' % (last, port, '/'.join(self.path.split('/')[-2:])))
        else: self.file()
plain = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Plain)
tls = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Tls)
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(os.path.join(root, 'tls.pem'), os.path.join(root, 'tls.key'))
tls.socket = context.wrap_socket(tls.socket, server_side=True)
threading.Thread(target=plain.serve_forever, daemon=True).start()
open(os.path.join(root, 'port.new'), 'w').write(str(tls.server_port))
os.rename(os.path.join(root, 'port.new'), os.path.join(root, 'port'))
tls.serve_forever()
PY
    python3 "$T/server.py" "$T" > /dev/null 2>&1 &
    server=$!
    waited=0
    while [ ! -f "$T/port" ] && [ "$waited" -lt 50 ]; do sleep 0.2; waited=$((waited + 1)); done
    from="https://127.0.0.1:$(cat "$T/port" 2> /dev/null)/releases"
    echo https > "$T/last"
    expect "this machine's wget: the newest release installs over https" ok "Agora 0.3.51" \
        "$(T_TOOLS="$wget_tools" WGETRC="$T/wgetrc" install "" --base-url "$from")"
    echo http > "$T/last"
    expect "this machine's wget: a redirect to http is refused" refused none \
        "$(T_TOOLS="$wget_tools" WGETRC="$T/wgetrc" install "" --version 0.3.51 --base-url "$from")"
    said "this machine's wget: and the address is named" "the download was sent to an address that is not https (http://127.0.0.1:"
    kill "$server" 2> /dev/null
    wait "$server" 2> /dev/null
    server=""
else
    echo "skip this machine's wget (needs wget with --max-redirect, python3 and openssl)"
fi
rm -f "$T/latest"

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

# An address that has no release yet (the second repository, until the move) is passed by; curl's 404 for it is not printed.
: > "$T/no-second-release"
expect "the newest, with the second address having no release, installs without curl's error for it" ok "Agora 0.3.10" "$(install 0.3.9)"
if grep -q "curl:" "$T/out"; then
    echo "FAIL a passed-by address leaked curl's error:"
    sed 's/^/     /' "$T/out"
    failures=$((failures + 1))
fi
rm -f "$T/no-second-release"

# F2461: a relative --dir is the folder under the directory the installer ran in; the PATH line it writes names that folder whole, so
# agora is found from any directory (a relative PATH entry would name another folder in each).
publish 0.3.51 0.3.51
rm -rf "${T:?}/home" "${T:?}/work"
mkdir -p "$T/home" "$T/work" "$T/elsewhere"
code=$(cd "$T/work" && PATH="$T/fake:$PATH" HOME="$T/home" SHELL=/bin/bash AGORA_HOME="$T/home/.agora" \
    sh "$T/install.sh" --no-service --version 0.3.51 --dir bin > "$T/out" 2>&1; echo $?)
line=$(grep -F '# added by the agora installer' "$T/home/.bashrc" 2> /dev/null | head -1)
# The line ends with a comment, so the lookup goes on a line of its own.
found=$(cd "$T/elsewhere" && env PATH=/usr/bin:/bin sh -c "$line
command -v agora" 2> /dev/null) || found=""
if [ "$code" = 0 ] && [ "$found" = "$T/work/bin/agora" ]; then
    echo "ok   a relative --dir is written into PATH as the folder it names"
else
    echo "FAIL a relative --dir is written into PATH as the folder it names: exit $code, agora from elsewhere: ${found:-not found}, line: $line"
    sed 's/^/     /' "$T/out"
    failures=$((failures + 1))
fi

case_held() { # what it says, whether it held (0 or not)
    if [ "$2" = 0 ]; then echo "ok   $1"; else
        echo "FAIL $1"
        sed 's/^/     /' "$T/out"
        failures=$((failures + 1))
    fi
}

# A download that fails says why in one sentence, with curl's own line beneath it.
said_why() { # the case, the exit code, the words wanted in the first error line, curl's own words wanted in a later line
    first=$(grep -n -m1 '^error: ' "$T/out")
    held=1
    case "$2/$first" in
        0/*) ;;
        */*"$3"*) if tail -n "+$((${first%%:*} + 1))" "$T/out" | grep -qF "$4"; then held=0; fi ;;
    esac
    case_held "$1" "$held"
}
code=$(install "" --version 9.9.9)
said_why "a version that does not exist is said to be missing" "$code" "there is no agora 9.9.9 for $target" "error: 404"
mv "$T/fake/curl" "$T/fake/curl-works"
printf '#!/bin/sh\necho "curl: (6) Could not resolve host: github.com" >&2\nexit 6\n' > "$T/fake/curl"
chmod 755 "$T/fake/curl"
code=$(install "")
said_why "no network, the newest release: the person is told to check the connection" "$code" "could not reach github.com: check" "curl: (6)"
held=1
[ "$(grep -c 'curl: (6)' "$T/out")" != 1 ] || held=0
case_held "no network: curl's line is shown once, though two addresses were asked" "$held"
code=$(install "" --version 0.3.51)
said_why "no network, a named version: the same" "$code" "could not reach github.com: check" "curl: (6)"
printf '#!/bin/sh\necho "curl: (60) SSL certificate problem" >&2\nexit 60\n' > "$T/fake/curl"
code=$(install "" --version 0.3.51)
said_why "any other failure keeps its own words" "$code" "download failed: https://" "curl: (60)"
mv -f "$T/fake/curl-works" "$T/fake/curl"

# F518978, F518979: the startup files. The installer's own functions without its last line (the call), so that each system's rules run
# on every system.
sed '$d' "$T/install.sh" > "$T/functions.sh"
# Runs add_to_path for ~/.local/bin of $T/home, on system $1 with shell $2; prints the exit code and leaves the words in $T/out.
startup() {
    # shellcheck disable=SC2016 # expanded by the shell started here
    HOME="$T/home" ZDOTDIR="" SHELL="$2" T_SYSTEM="$1" T_FUNCTIONS="$T/functions.sh" sh -c '
        . "$T_FUNCTIONS"
        uname() { echo "$T_SYSTEM"; }
        set -eu
        if add_to_path "$HOME/.local/bin"; then echo 0 >&3; else echo 1 >&3; fi' 3>&1 > "$T/out" 2>&1
}
has_line() { grep -qF '# added by the agora installer' "$T/home/$1" 2> /dev/null; }
# A login bash reads only the first of these three that is there: a new ~/.bash_profile would hide the person's own.
for own in .profile .bash_login .bash_profile; do
    rm -rf "${T:?}/home"
    mkdir -p "$T/home"
    echo 'export T_OWN=kept' > "$T/home/$own"
    code=$(startup Darwin /bin/bash)
    [ "$code" = 0 ] && has_line "$own" && { [ "$own" = .bash_profile ] || [ ! -e "$T/home/.bash_profile" ]; }
    case_held "macOS, bash: a person's own ~/$own is the one a login shell still reads" $?
done
if [ -x /bin/bash ]; then
    rm -rf "${T:?}/home"
    mkdir -p "$T/home"
    echo 'export T_OWN=kept' > "$T/home/.profile"
    startup Darwin /bin/bash > /dev/null
    # shellcheck disable=SC2016 # expanded by the login shell
    said=$(HOME="$T/home" PATH=/usr/bin:/bin /bin/bash -lc 'echo "$T_OWN $PATH"' 2> /dev/null)
    case "$said" in "kept "*"$T/home/.local/bin"*) held=0 ;; *) held=1 ;; esac
    case_held "macOS, bash: a login shell has the person's settings and the folder" "$held"
fi
rm -rf "${T:?}/home"
mkdir -p "$T/home"
code=$(startup Darwin /bin/bash)
[ "$code" = 0 ] && has_line .bash_profile && has_line .bashrc
case_held "macOS, bash: with none of the three, ~/.bash_profile is made" $?
rm -rf "${T:?}/home"
mkdir -p "$T/home"
code=$(startup Linux /bin/bash)
[ "$code" = 0 ] && has_line .bashrc && has_line .profile && [ ! -e "$T/home/.bash_profile" ]
case_held "Linux, bash: ~/.bashrc and ~/.profile, as before" $?
echo '# mine' > "$T/home/.bash_profile"
code=$(startup Linux /bin/bash)
[ "$code" = 0 ] && has_line .bash_profile
case_held "Linux, bash: a ~/.bash_profile that is there, which a login shell reads instead of ~/.profile, has the line too" $?
rm -rf "${T:?}/home"
mkdir -p "$T/home"
code=$(startup Darwin /bin/zsh)
[ "$code" = 0 ] && has_line .zshrc && has_line .profile && [ "$(find "$T/home" -type f | wc -l | tr -d ' ')" = 2 ]
case_held "zsh: ~/.zshrc and ~/.profile, as before" $?
rm -rf "${T:?}/home"
mkdir -p "$T/home"
code=$(startup Linux /usr/bin/fish)
[ "$code" = 0 ] && has_line .config/fish/conf.d/agora.fish && has_line .profile
case_held "fish: its own file and ~/.profile, as before" $?
# A folder in the file's place cannot be written by anyone, root included.
for blocked in .zshrc .profile; do
    rm -rf "${T:?}/home"
    mkdir -p "$T/home/$blocked"
    code=$(startup Darwin /bin/zsh)
    want=0; [ "$blocked" = .profile ] || want=1
    [ "$code" = "$want" ] && ! grep -q "^Added .*/$blocked\$" "$T/out" && grep -qF "$T/home/$blocked could not be written" "$T/out" \
        && grep -qF '# added by the agora installer' "$T/out" && ! grep -qi 'is a directory' "$T/out"
    case_held "a ~/$blocked that cannot be written is named with the line to add, not said to be done" $?
done
rm -rf "${T:?}/home"
mkdir -p "$T/home"
: > "$T/home/.config"
code=$(startup Linux /usr/bin/fish)
[ "$code" = 1 ] && ! grep -q "^Added .*agora.fish" "$T/out" && grep -qF 'agora.fish could not be written' "$T/out"
case_held "fish: a folder that cannot be made is not said to be done" $?

# What an earlier installer left: a ~/.bash_profile with its line alone, beside the person's own ~/.profile. A whole install, run by a
# login bash that has the folder on PATH already, mends it once and leaves any other ~/.bash_profile as it is.
publish 0.3.51 0.3.51
# shellcheck disable=SC2016 # the startup file's own words
path_line='case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH" ;; esac # added by the agora installer'
again() {
    PATH="$T/fake:$T/home/.local/bin:$PATH" HOME="$T/home" SHELL=/bin/bash AGORA_HOME="$T/home/.agora" AGORA_DESKTOP=0 \
        sh "$T/install.sh" --dir "$T/home/.local/bin" --no-service --version 0.3.51 > "$T/out" 2>&1
}
rm -rf "${T:?}/home"
mkdir -p "$T/home/.local/bin"
printf '\n%s\n' "$path_line" > "$T/home/.bash_profile"
printf 'export T_OWN=kept\n\n%s\n' "$path_line" > "$T/home/.profile"
cp "$T/home/.profile" "$T/profile-before"
again
first=$?
grep -q '^Mended ' "$T/out" && [ "$first" = 0 ]
case_held "a ~/.bash_profile an earlier installer made reads the ~/.profile it hid, and the script says so" $?
cp "$T/home/.bash_profile" "$T/mended"
again && cmp -s "$T/mended" "$T/home/.bash_profile" && cmp -s "$T/profile-before" "$T/home/.profile" && ! grep -q '^Mended ' "$T/out"
case_held "a second install mends nothing twice, and the person's file is untouched" $?
if [ -x /bin/bash ]; then
    # shellcheck disable=SC2016 # expanded by the login shell
    said=$(HOME="$T/home" PATH=/usr/bin:/bin /bin/bash -lc 'echo "$T_OWN $PATH"' 2> /dev/null)
    times=$(echo "${said#* }" | tr ':' '\n' | grep -cxF "$T/home/.local/bin")
    held=1
    [ "${said%% *}" != kept ] || [ "$times" != 1 ] || held=0
    case_held "the mended login shell has the person's settings, and the folder on PATH once" "$held"
fi
printf '%s\nexport T_MORE=1\n' "$path_line" > "$T/home/.bash_profile"
cp "$T/home/.bash_profile" "$T/mended"
again && cmp -s "$T/mended" "$T/home/.bash_profile"
case_held "a ~/.bash_profile with a line of the person's own is left as it is" $?
# A folder that cannot be used is refused before anything is asked of the release host, and nothing is made.
rm -rf "${T:?}/home"
mkdir -p "$T/home"
: > "$T/home/file"
: > "$T/urls"
PATH="$T/fake:$PATH" HOME="$T/home" AGORA_HOME="$T/home/.agora" sh "$T/install.sh" --dir "$T/home/file/bin" --no-desktop > "$T/out" 2>&1
code=$?
[ "$code" != 0 ] && [ ! -s "$T/urls" ] && grep -q 'cannot be used' "$T/out"
case_held "a folder that cannot be used is refused before the download" $?

# A folder that cannot be used is said in plain words before anything is installed, not left to a bare "mkdir: ..." of the tool.
publish 0.3.51 0.3.51
rm -rf "${T:?}/home"
mkdir -p "$T/home"
: > "$T/notadir"
code=$(PATH="$T/fake:$PATH" HOME="$T/home" AGORA_HOME="$T/home/.agora" \
    sh "$T/install.sh" --no-service --no-desktop --version 0.3.51 --dir "$T/notadir" > "$T/out" 2>&1; echo $?)
if [ "$code" != 0 ] && grep -q "^error: $T/notadir .*nothing was installed" "$T/out" && ! grep -q '^mkdir' "$T/out"; then
    echo "ok   a --dir that cannot be used is refused in plain words"
else
    echo "FAIL a --dir that cannot be used is refused in plain words: exit $code"
    sed 's/^/     /' "$T/out"
    failures=$((failures + 1))
fi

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

# ADR-0048 Amendment G: --desktop. The release names no desktop version in its signed manifest, so on Linux the AppImage keeps the
# release's own name, and nothing at all changes before the program and the app have both passed their checks.
if [ "$target" = x86_64-unknown-linux-gnu ]; then
    rm -f "$T/fake/ssh-keygen"
    publish 0.3.61 0.3.61
    publish_desktop 0.3.61 0.3.61
    rm -f "$T/urls"
    expect_app "with --no-desktop nothing of the app is installed" ok "Agora 0.3.61" none \
        "$(AGORA_DESKTOP=auto T_DISPLAY=:99 install "" --version 0.3.61 --no-desktop)"
    if grep -q agora-desktop "$T/urls"; then
        echo "FAIL with --no-desktop nothing of the app is fetched: $(grep agora-desktop "$T/urls" | head -1)"
        failures=$((failures + 1))
    else
        echo "ok   with --no-desktop nothing of the app is fetched"
    fi
    expect_app "AGORA_DESKTOP=0 leaves the app out" ok "Agora 0.3.61" none "$(AGORA_DESKTOP=0 T_DISPLAY=:99 install "" --version 0.3.61)"
    expect_app "--desktop and --no-desktop together are refused" refused none none \
        "$(T_DISPLAY=:99 install "" --version 0.3.61 --desktop --no-desktop)"
    expect_app "--desktop after AGORA_DESKTOP=0 installs it (the option wins)" ok "Agora 0.3.61" "app 0.3.61" \
        "$(AGORA_DESKTOP=0 install "" --version 0.3.61 --desktop)"
    # t-8934: by default the app is installed where it can be.
    expect_app "by default the AppImage is installed beside the program (a display is set)" ok "Agora 0.3.61" "app 0.3.61" \
        "$(AGORA_DESKTOP=auto T_DISPLAY=:99 install "" --version 0.3.61)"
    expect_app "by default the AppImage is installed when a desktop session is installed (no display, as over SSH)" ok "Agora 0.3.61" "app 0.3.61" \
        "$(AGORA_DESKTOP=auto T_SESSIONS="$T/session" install "" --version 0.3.61)"
    rm -f "$T/urls"
    expect_app "by default, on a machine with no graphical session, the program is installed alone" ok "Agora 0.3.61" none \
        "$(AGORA_DESKTOP=auto install "" --version 0.3.61)"
    if grep -q 'no graphical session found' "$T/out" && ! grep -q agora-desktop "$T/urls"; then
        echo "ok   no graphical session: one line says so and the app is not fetched"
    else
        echo "FAIL no graphical session: the line is missing or the app was fetched"; sed 's/^/     /' "$T/out"; failures=$((failures + 1))
    fi
    expect_app "--desktop installs the app on a machine with no graphical session" ok "Agora 0.3.61" "app 0.3.61" \
        "$(AGORA_DESKTOP=auto install "" --version 0.3.61 --desktop)"
    publish 0.3.71 0.3.71
    expect_app "by default a release that publishes no desktop installer installs the program alone, with a note" ok "Agora 0.3.71" none \
        "$(AGORA_DESKTOP=auto T_DISPLAY=:99 install "" --version 0.3.71)"
    grep -q 'has no desktop app to download' "$T/out" || { echo "FAIL a release without installers: the note is missing"; failures=$((failures + 1)); }
    expect_app "--desktop on a release that publishes no desktop installer is refused" refused none none \
        "$(T_DISPLAY=:99 install "" --version 0.3.71 --desktop)"
    publish 0.3.60 0.3.60
    expect_app "by default a release before 0.3.61 installs the program alone, with a note" ok "Agora 0.3.60" none \
        "$(AGORA_DESKTOP=auto T_DISPLAY=:99 install "" --version 0.3.60)"
    grep -q 'has no desktop app installers' "$T/out" || { echo "FAIL a release before 0.3.61: the note is missing"; failures=$((failures + 1)); }
    if [ "$(id -u)" = 0 ]; then
        expect_app "as root the default leaves the app out with a note" ok "Agora 0.3.61" none \
            "$(AGORA_DESKTOP=auto T_DISPLAY=:99 install "" --version 0.3.61)"
        expect_app "as root --desktop is refused" refused none none "$(T_DISPLAY=:99 install "" --version 0.3.61 --desktop)"
    fi
    expect_app "--desktop installs the AppImage, runnable, beside the program" ok "Agora 0.3.61" "app 0.3.61" "$(install "" --version 0.3.61 --desktop)"
    expect_app "AGORA_DESKTOP=1 is --desktop" ok "Agora 0.3.61" "app 0.3.61" "$(export AGORA_DESKTOP=1; install "" --version 0.3.61)"
    printf 'x' >> "$T/host/v0.3.61/agora-desktop-linux-x86_64.AppImage"
    expect_app "an AppImage that does not match its checksum: nothing is installed, the program neither" refused none none \
        "$(install "" --version 0.3.61 --desktop)"
    expect_app "the same by default, without --desktop: nothing is installed" refused none none \
        "$(AGORA_DESKTOP=auto T_DISPLAY=:99 install "" --version 0.3.61)"
    publish_desktop 0.3.61 0.3.61
    printf 'x' >> "$T/host/v0.3.61/agora-desktop-linux-x86_64.AppImage"
    sha "$T/host/v0.3.61/agora-desktop-linux-x86_64.AppImage" > "$T/host/v0.3.61/agora-desktop-linux-x86_64.AppImage.sha256"
    expect_app "an AppImage whose signature does not verify: nothing is installed, the program neither" refused none none \
        "$(install "" --version 0.3.61 --desktop)"
    publish 0.3.60 0.3.60
    expect_app "--desktop with a release before 0.3.61 (no desktop installers) is refused before anything changes" refused none none \
        "$(install "" --version 0.3.60 --desktop)"

    # ADR-0019 Amendment B: from 0.3.63 the signed desktop manifest names the installer, so an older signed one under a newer tag is
    # refused, and so is a release without the manifest, one of another version, one changed after it was signed, or one signed under
    # another namespace.
    publish 0.3.63 0.3.63
    publish_desktop 0.3.63 0.3.63
    expect_app "from 0.3.63, an AppImage its signed desktop manifest names installs" ok "Agora 0.3.63" "app 0.3.63" \
        "$(install "" --version 0.3.63 --desktop)"
    if grep -q 'Desktop app: checksum, release signature and desktop manifest verified' "$T/out"; then
        echo "ok   from 0.3.63, the script says the desktop manifest was verified"
    else
        echo "FAIL from 0.3.63, the script does not say the desktop manifest was verified"; sed 's/^/     /' "$T/out"; failures=$((failures + 1))
    fi
    publish_desktop 0.3.62 0.3.62
    cp "$T/host/v0.3.62/agora-desktop-linux-x86_64.AppImage" "$T/host/v0.3.62/agora-desktop-linux-x86_64.AppImage.sha256" \
        "$T/host/v0.3.62/agora-desktop-linux-x86_64.AppImage.sig" "$T/host/v0.3.63/"
    expect_app "from 0.3.63, an older signed AppImage served under the tag is refused: nothing is installed" refused none none \
        "$(install "" --version 0.3.63 --desktop)"
    publish_desktop 0.3.63 0.3.63
    rm "$T/host/v0.3.63/agora-desktop-manifest.json"
    expect_app "from 0.3.63, a release without its desktop manifest is refused" refused none none "$(install "" --version 0.3.63 --desktop)"
    publish_desktop 0.3.63 0.3.63 0.3.64
    expect_app "from 0.3.63, a desktop manifest of another version is refused" refused none none "$(install "" --version 0.3.63 --desktop)"
    publish_desktop 0.3.63 0.3.63
    printf ' ' >> "$T/host/v0.3.63/agora-desktop-manifest.json"
    expect_app "from 0.3.63, a desktop manifest changed after it was signed is refused" refused none none \
        "$(install "" --version 0.3.63 --desktop)"
    for ns in file agora-release-manifest; do
        publish_desktop 0.3.63 0.3.63
        rm "$T/host/v0.3.63/agora-desktop-manifest.json.sig"
        ssh-keygen -q -Y sign -f "$T/keys/release" -n "$ns" "$T/host/v0.3.63/agora-desktop-manifest.json" 2> /dev/null
        expect_app "from 0.3.63, a desktop manifest signed under $ns is refused" refused none none \
            "$(install "" --version 0.3.63 --desktop)"
    done
    publish_desktop 0.3.63 0.3.63
    expect_app "from 0.3.63, with --no-desktop the desktop manifest is not needed" ok "Agora 0.3.63" none \
        "$(rm "$T/host/v0.3.63/agora-desktop-manifest.json"; install "" --version 0.3.63 --no-desktop)"
fi

# macOS, played here: uname says arm64 macOS, hdiutil opens the "disk image" (a tar file) at its mount point, ditto copies.
if [ "$(uname -s)" != Darwin ] && [ ! -e /Applications ]; then
    rm -f "$T/fake/ssh-keygen"
    real_uname=$(command -v uname)
    cat > "$T/fake/uname" << UNAME
#!/bin/sh
case "\$1" in -s) echo Darwin ;; -m) echo arm64 ;; *) exec "$real_uname" "\$@" ;; esac
UNAME
    cat > "$T/fake/hdiutil" << 'HDI'
#!/bin/sh
verb="$1"; shift
case "$verb" in
    attach)
        mnt=""; img=""
        while [ $# -gt 0 ]; do case "$1" in -mountpoint) mnt="$2"; shift 2 ;; -*) shift ;; *) img="$1"; shift ;; esac; done
        mkdir -p "$mnt" && tar -xf "$img" -C "$mnt" ;;
    detach)
        for a in "$@"; do case "$a" in -*) ;; *) rm -rf "$a"; echo "$a" >> "$(dirname "$0")/../detached" ;; esac; done ;;
esac
HDI
    # shellcheck disable=SC2016 # the fake's own arguments
    printf '#!/bin/sh\ncp -R "$1" "$2"\n' > "$T/fake/ditto"
    chmod 755 "$T/fake/uname" "$T/fake/hdiutil" "$T/fake/ditto"
    target=aarch64-apple-darwin
    name="agora-$target"
    publish 0.3.61 0.3.61
    publish_desktop 0.3.61 0.3.61
    rm -f "$T/detached"
    expect_app "macOS: --desktop puts Agora.app in ~/Applications (no /Applications to write)" ok "Agora 0.3.61" "app 0.3.61" \
        "$(install "" --version 0.3.61 --desktop)"
    expect_app "macOS: by default Agora.app is installed too (no display needed)" ok "Agora 0.3.61" "app 0.3.61" \
        "$(AGORA_DESKTOP=auto install "" --version 0.3.61)"
    expect_app "macOS: --no-desktop leaves the app out" ok "Agora 0.3.61" none \
        "$(AGORA_DESKTOP=auto install "" --version 0.3.61 --no-desktop)"
    if [ -s "$T/detached" ]; then echo "ok   macOS: the disk image is detached"; else
        echo "FAIL macOS: the disk image was never detached"; failures=$((failures + 1)); fi
    publish_desktop 0.3.61 0.3.40
    expect_app "macOS: an app in the image that says another version: nothing is installed" refused none none \
        "$(install "" --version 0.3.61 --desktop)"
    publish 0.3.63 0.3.63
    publish_desktop 0.3.63 0.3.63
    expect_app "macOS: from 0.3.63, the image its signed desktop manifest names installs" ok "Agora 0.3.63" "app 0.3.63" \
        "$(install "" --version 0.3.63 --desktop)"
    publish_desktop 0.3.63 0.3.63 0.3.64
    expect_app "macOS: from 0.3.63, a desktop manifest of another version is refused" refused none none \
        "$(install "" --version 0.3.63 --desktop)"
    # t-13686: no room for the app: the older one stays, no part of the new one is left, and the program's own steps are all done.
    publish_desktop 0.3.61 0.3.61
    mv "$T/fake/ditto" "$T/fake/ditto-works"
    # shellcheck disable=SC2016 # the fake's own arguments
    printf '#!/bin/sh\nmkdir -p "$2/Contents"; echo partial > "$2/Contents/part"; echo "simulated full disk" >&2; exit 1\n' > "$T/fake/ditto"
    chmod 755 "$T/fake/ditto"
    for asked in "" --desktop; do
        rm -rf "${T:?}/home" "${T:?}/dir"
        mkdir -p "$T/home/Applications/Agora.app/Contents" "$T/dir"
        sed 's|<string>0.3.61</string>|<string>0.3.59</string>|' "$T/dmg/Agora.app/Contents/Info.plist" > "$T/home/Applications/Agora.app/Contents/Info.plist"
        # shellcheck disable=SC2086 # no word when the app is not asked for by name
        PATH="$T/fake:$PATH" HOME="$T/home" AGORA_HOME="$T/home/.agora" AGORA_INSTALL_DIR="$T/dir" SHELL=/bin/sh \
            sh "$T/install.sh" --no-service --version 0.3.61 $asked > "$T/out" 2>&1
        code=$?
        left=$(find "$T/home/Applications" -name '.Agora.app.*')
        want=0; [ -z "$asked" ] || want=1
        if [ "$code" = "$want" ] && [ -z "$left" ] && [ "$(installed)" = "Agora 0.3.61" ] && [ "$(installed_app)" = "app 0.3.59" ] \
            && [ -s "$T/home/.agora/release-key" ] && grep -q "added by the agora installer" "$T/home/.profile" \
            && grep -q 'simulated full disk' "$T/out" && grep -q 'the desktop app could not be installed' "$T/out"; then
            echo "ok   macOS: no room for the app${asked:+ asked for with $asked}: the program is set up, the older app stays, nothing half is left"
        else
            echo "FAIL macOS: no room for the app $asked: exit $code (wanted $want), program $(installed), app $(installed_app), left: $left"
            sed 's/^/     /' "$T/out"
            failures=$((failures + 1))
        fi
    done
    mv -f "$T/fake/ditto-works" "$T/fake/ditto"
    # The new app cannot take its place and the older one cannot be put back: the person is told where theirs is.
    cat > "$T/fake/mv" << 'MV'
#!/bin/sh
case "$2" in */Agora.app) echo "simulated refusal" >&2; exit 1 ;; esac
exec /bin/mv "$@"
MV
    chmod 755 "$T/fake/mv"
    rm -rf "${T:?}/home" "${T:?}/dir"
    mkdir -p "$T/home/Applications/Agora.app/Contents" "$T/dir"
    sed 's|<string>0.3.61</string>|<string>0.3.59</string>|' "$T/dmg/Agora.app/Contents/Info.plist" > "$T/home/Applications/Agora.app/Contents/Info.plist"
    PATH="$T/fake:$PATH" HOME="$T/home" AGORA_HOME="$T/home/.agora" AGORA_INSTALL_DIR="$T/dir" \
        sh "$T/install.sh" --no-modify-path --no-service --version 0.3.61 > "$T/out" 2>&1
    code=$?
    rm "$T/fake/mv"
    kept=$(find "$T/home/Applications" -name '.Agora.app.old.*')
    if [ "$code" = 0 ] && [ -n "$kept" ] && [ -f "$kept/Contents/Info.plist" ] && grep -qF "it is in $kept:" "$T/out" \
        && [ -z "$(find "$T/home/Applications" -name '.Agora.app.new.*')" ]; then
        echo "ok   macOS: an older app that cannot be put back is kept, and the script says where"
    else
        echo "FAIL macOS: an older app that cannot be put back: exit $code, kept: $kept"
        sed 's/^/     /' "$T/out"
        failures=$((failures + 1))
    fi
    # t-19486: a run killed between its two renames leaves the older app under a name of its own and none in its place. The next run puts it
    # back before anything else, so it is there still when there is no room for the new one; a second such folder is not removed then.
    app_of() { # where, version: an app there that says so
        mkdir -p "$1/Contents"
        sed "s|<string>0.3.61</string>|<string>$2</string>|" "$T/dmg/Agora.app/Contents/Info.plist" > "$1/Contents/Info.plist"
    }
    # Numbers of no process, short as macOS's are: a Linux one may have seven digits, which the script takes for somebody's own name.
    gone=99999
    while ps -p "$gone" > /dev/null 2>&1; do gone=$((gone - 1)); done
    gone2=$((gone - 1))
    while ps -p "$gone2" > /dev/null 2>&1; do gone2=$((gone2 - 1)); done
    mv "$T/fake/ditto" "$T/fake/ditto-works"
    printf '#!/bin/sh\nexit 1\n' > "$T/fake/ditto"
    chmod 755 "$T/fake/ditto"
    rm -rf "${T:?}/home" "${T:?}/dir"
    mkdir -p "$T/dir"
    app_of "$T/home/Applications/.Agora.app.old.$gone" 0.3.50
    touch -t 202601010000 "$T/home/Applications/.Agora.app.old.$gone"
    app_of "$T/home/Applications/.Agora.app.old.$gone2" 0.3.59
    PATH="$T/fake:$PATH" HOME="$T/home" AGORA_HOME="$T/home/.agora" AGORA_INSTALL_DIR="$T/dir" \
        sh "$T/install.sh" --no-modify-path --no-service --version 0.3.61 > "$T/out" 2>&1
    left=$(cd "$T/home/Applications" && echo .Agora.app.*)
    mv -f "$T/fake/ditto-works" "$T/fake/ditto"
    if [ "$(installed_app)" = "app 0.3.59" ] && [ "$left" = ".Agora.app.old.$gone" ] && grep -q 'Put your earlier desktop app back' "$T/out"; then
        echo "ok   macOS: an app a killed run had moved aside goes back to its place, the newest one, before anything else"
    else
        echo "FAIL macOS: an app a killed run had moved aside: app $(installed_app), left: $left"
        sed 's/^/     /' "$T/out"
        failures=$((failures + 1))
    fi
    # With an app in its place, what killed runs left goes; what a living run works on, and any other name, stays.
    app_of "$T/home/Applications/.Agora.app.new.$gone" 0.3.60
    app_of "$T/home/Applications/.Agora.app.new.$$" 0.3.60
    app_of "$T/home/Applications/.Agora.app.old.mine" 0.3.60
    PATH="$T/fake:$PATH" HOME="$T/home" AGORA_HOME="$T/home/.agora" AGORA_INSTALL_DIR="$T/dir" \
        sh "$T/install.sh" --no-modify-path --no-service --version 0.3.61 > "$T/out" 2>&1
    left=$(cd "$T/home/Applications" && echo .Agora.app.*)
    if [ "$(installed_app)" = "app 0.3.61" ] && [ "$left" = ".Agora.app.new.$$ .Agora.app.old.mine" ]; then
        echo "ok   macOS: what killed runs left beside the app is cleared, a living run's is not"
    else
        echo "FAIL macOS: what killed runs left beside the app: app $(installed_app), left: $left"
        sed 's/^/     /' "$T/out"
        failures=$((failures + 1))
    fi
    # Where ps answers nothing at all, no run is taken for dead; nor is a number no process can have.
    printf '#!/bin/sh\nexit 1\n' > "$T/fake/ps"
    chmod 755 "$T/fake/ps"
    app_of "$T/home/Applications/.Agora.app.new.$gone" 0.3.60
    app_of "$T/home/Applications/.Agora.app.old.20260101" 0.3.60
    for ps in none real; do
        PATH="$T/fake:$PATH" HOME="$T/home" AGORA_HOME="$T/home/.agora" AGORA_INSTALL_DIR="$T/dir" \
            sh "$T/install.sh" --no-modify-path --no-service --version 0.3.61 > "$T/out" 2>&1
        rm -f "$T/fake/ps"
        want=""
        [ "$ps" = real ] || want=".Agora.app.new.$gone"
        left=$(cd "$T/home/Applications" && for app in ".Agora.app.new.$gone" .Agora.app.old.20260101; do [ ! -e "$app" ] || printf '%s ' "$app"; done)
        if [ "$(installed_app)" = "app 0.3.61" ] && [ "$left" = "${want:+$want }.Agora.app.old.20260101 " ]; then
            echo "ok   macOS: with ps $ps, only what a run known to be dead left is cleared"
        else
            echo "FAIL macOS: with ps $ps: app $(installed_app), left: $left"
            sed 's/^/     /' "$T/out"
            failures=$((failures + 1))
        fi
    done
    # A running app is left as it is: the program still installs, the app is not replaced.
    publish_desktop 0.3.61 0.3.61
    rm -rf "${T:?}/home" "${T:?}/dir"
    mkdir -p "$T/home/Applications/Agora.app/Contents/MacOS" "$T/dir"
    cp "$T/dmg/Agora.app/Contents/MacOS/Agora" "$T/home/Applications/Agora.app/Contents/MacOS/Agora"
    sed 's|<string>0.3.61</string>|<string>0.3.59</string>|' "$T/dmg/Agora.app/Contents/Info.plist" > "$T/home/Applications/Agora.app/Contents/Info.plist"
    "$T/home/Applications/Agora.app/Contents/MacOS/Agora" &
    running=$!
    PATH="$T/fake:$PATH" HOME="$T/home" AGORA_HOME="$T/home/.agora" AGORA_INSTALL_DIR="$T/dir" \
        sh "$T/install.sh" --no-modify-path --no-service --version 0.3.61 > "$T/out" 2>&1
    code=$?
    kill "$running" 2> /dev/null
    if [ "$code" = 0 ] && [ "$(installed)" = "Agora 0.3.61" ] && [ "$(installed_app)" = "app 0.3.59" ] && grep -q "quit it" "$T/out" && ! grep -q -- "--desktop" "$T/out"; then
        echo "ok   macOS: a running app is not replaced; the program installs and the script says to quit the app and run again"
    else
        echo "FAIL macOS: a running app: exit $code, program $(installed), app $(installed_app)"
        sed 's/^/     /' "$T/out"
        failures=$((failures + 1))
    fi
fi

if [ "$failures" -gt 0 ]; then
    echo "test-install: $failures failed"
    exit 1
fi
echo "test-install: all passed"

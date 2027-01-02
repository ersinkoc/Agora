#!/bin/sh
# Installs the newest Agora release for this user on Linux or macOS, checked before anything changes:
#
#   curl -fsSL https://raw.githubusercontent.com/ersinkoc/Agora/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/ersinkoc/Agora/main/install.sh | sh -s -- --version 0.3.44 --service
#
# - Downloads the program for this system from the release, with its `.sha256` and `.sig`, and checks both: the checksum, and the
#   signature against the release key below (`ssh-keygen -Y verify`, the same check `agora update` makes); then that it is the version
#   asked for: from 0.3.50 by the release's signed manifest (its version, and this program's size and SHA-256), before by what the
#   program says. The newest release older than the copy it replaces is installed only when its version is named.
# - Puts it in ~/.local/bin (or over the `agora` already on PATH, when that one is yours), never as root, adds the folder to PATH in
#   your shell's startup file when it is missing, and pins the release key in <AGORA_HOME>/release-key so `agora update` can check
#   later releases.
# - On a machine already set up, offers to start Agora at login (`agora service install`); on a new one, `agora` asks that itself.
#   Nothing running is stopped or restarted.
# - Also the release's desktop app for this system, where the release builds one (t-8934), checked the same way (its `.sha256` and
#   `.sig`, and from 0.3.63 the release's signed desktop manifest, ADR-0019 Amendment B) before anything changes (ADR-0048 Amendment G):
#   on Linux x86_64 the AppImage, runnable, beside the program; on macOS (Apple silicon) Agora.app from the disk image, whose version
#   must be the release's, in /Applications when you may write there, else ~/Applications. A running app is not replaced on macOS (on
#   Linux the running one keeps its file until it is closed). Other systems get the program alone. Left out, with one line, when you
#   run this as root, when a Linux machine has no graphical session (none of DISPLAY, WAYLAND_DISPLAY, or an installed X11 or Wayland
#   session), for a release older than the installers and for one whose installers are not published yet. `--no-desktop` always leaves it out; `--desktop` asks for it and refuses,
#   instead of leaving it out, where it cannot be installed.
#
# Options: --version X.Y.Z, --dir DIR, --no-modify-path, --service, --no-service, --desktop, --no-desktop, --unsigned (only when
# ssh-keygen is missing), --base-url ADDRESS (the one https release address to use; default: the program's repositories in order),
# --help. The same through the environment: AGORA_VERSION, AGORA_INSTALL_DIR, AGORA_DESKTOP=1 (or 0), AGORA_BASE_URL.
#
# The whole script is one function called on its last line, so a download cut short runs nothing.

# The product's name and where it is published: the one place they appear in this script.
BIN=agora
# The repositories the releases are published from, in the order to try them: the program's own, then the one it was published from
# before. Both carry the same release files (GitHub forwards the old address to the new after a transfer).
# The older repository first until the move to the new one is done (then this list is flipped): an install that cannot check signatures
# (no ssh-keygen, --unsigned) takes the first address that answers, and the "run again" hint names the repository that has this file.
REPOS='ersinkoc/Agora agorawing/agora'
# ADR-0188 (S3): the program's second name, a link to it in the same folder.
SECOND=wing
# The first release that knows its second name: beside an older one the name would only answer with a usage error.
SECOND_SINCE=0.3.99
# The desktop app's name (its macOS bundle is $APP_NAME.app).
APP_NAME=Agora
# docs/security/release-key.pub (scripts/check-docs.sh keeps the two the same).
RELEASE_KEY='agora-release ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAuO/WmQDYmsECh5NeOs8iIwdY56M9/CcV94HGYmfiAK'

install_main() {
    set -eu
    # --base-url (AGORA_BASE_URL): the one release address to use, https only, `.../releases` or `.../releases/download`; else every
    # repository of $REPOS in order.
    bases=""
    base_url="${AGORA_BASE_URL:-}"
    version="${AGORA_VERSION:-}"
    dir="${AGORA_INSTALL_DIR:-}"
    modify_path=1
    service=ask
    unsigned=0
    # desktop: 1 asked for (refuse where it cannot be installed), 0 left out, auto (the default) installed where it can be.
    case "${AGORA_DESKTOP:-}" in 1 | yes | true) desktop=1 ;; 0 | no | false) desktop=0 ;; *) desktop=auto ;; esac
    # A version named on purpose (--version, AGORA_VERSION) may be older than the copy it replaces; the newest by itself may not.
    named=0
    [ -z "$version" ] || named=1
    asked_on=0
    asked_off=0
    while [ $# -gt 0 ]; do
        case "$1" in
            --version) [ $# -ge 2 ] || die "--version needs a version"; version="$2"; named=1; shift 2 ;;
            --version=*) version="${1#--version=}"; named=1; shift ;;
            --dir) [ $# -ge 2 ] || die "--dir needs a folder"; dir="$2"; shift 2 ;;
            --dir=*) dir="${1#--dir=}"; shift ;;
            --no-modify-path) modify_path=0; shift ;;
            --service) service=yes; shift ;;
            --no-service) service=no; shift ;;
            --desktop) desktop=1; asked_on=1; shift ;;
            --no-desktop) desktop=0; asked_off=1; shift ;;
            --unsigned) unsigned=1; shift ;;
            --base-url) [ $# -ge 2 ] || die "--base-url needs an address"; base_url="$2"; shift 2 ;;
            --base-url=*) base_url="${1#--base-url=}"; shift ;;
            -h|--help) usage; return 0 ;;
            *) die "unknown option: $1 (see --help)" ;;
        esac
    done
    [ "$asked_on$asked_off" != 11 ] || die "--desktop and --no-desktop together: choose one"
    version="${version#v}"
    if [ -n "$base_url" ]; then
        base_url="${base_url%/}"
        base_url="${base_url%/download}"
        case "$base_url" in
            https://*[!/]) ;;
            *) die "--base-url is an https:// address of the releases (…/releases): $base_url" ;;
        esac
        case "$base_url" in *[!A-Za-z0-9._~:/@%+=-]*) die "--base-url holds characters an address of releases does not: $base_url" ;; esac
        bases="$base_url"
    else
        for r in $REPOS; do bases="$bases https://github.com/$r/releases"; done
    fi
    base=${bases# }
    base=${base%% *}
    # A relative --dir (or AGORA_INSTALL_DIR) is the folder under the directory this runs in: written into PATH as it was given, it
    # would name another folder from every other directory (F2461).
    case "$dir" in
        ''|/*) ;;
        *) dir="$(pwd)/$dir" ;;
    esac

    if [ "$(id -u)" = 0 ] && [ -z "$dir" ]; then
        die "run this as the user who will use $BIN, not as root ($BIN runs per user; to install for root anyway, pass --dir)"
    fi
    if [ "$(id -u)" = 0 ] && [ "$desktop" = 1 ]; then
        die "the desktop app is installed for the user who runs it, never as root: run this as that user"
    fi
    if [ "$(id -u)" = 0 ] && [ "$desktop" = auto ]; then
        say "note: the desktop app is installed for the user who runs it, never as root: installing the program alone"
        desktop=0
    fi
    [ -n "${HOME:-}" ] || die "HOME is not set"

    target=$(detect_target)
    have curl || have wget || die "curl or wget is needed"
    have curl || wget_shows_redirects || die "this wget cannot check where a download comes from: install curl and run this again"

    case "$version" in
        *[!0-9.]*) die "not a release version: $version" ;;
    esac

    # Where it goes: --dir; else over the copy already on PATH when it is this user's (a login service runs that path); else ~/.local/bin.
    previous=$(command -v "$BIN" 2>/dev/null || true)
    case "$previous" in /*) ;; *) previous= ;; esac
    if [ -z "$dir" ]; then
        # A copy a package manager owns (Homebrew, Nix) stays its own: installing over it would conflict with its next upgrade.
        case "$previous" in */Cellar/*|*/homebrew/*|*/linuxbrew/*|/nix/*) previous_managed=1 ;; *) previous_managed=0 ;; esac
        if [ -n "$previous" ] && [ "$previous_managed" = 0 ] && [ -w "$(dirname "$previous")" ] && owned_by_me "$previous"; then
            dir=$(dirname "$previous")
        else
            dir="$HOME/.local/bin"
        fi
    fi
    # Said before anything is downloaded; looked at again when the folder is made.
    folder_can_be_used "$dir" || no_such_folder

    tmp=$(mktemp -d 2>/dev/null || mktemp -d -t "$BIN-install")
    mounted=""
    pending_copy=""
    pending_old=""
    pending_bundle=""
    # The app aside goes back first: it is one rename, and a second Ctrl-C in the slower steps must not leave the person without it.
    trap 'put_app_back; detach_image; rm -rf "$tmp"; if [ -n "$pending_copy" ]; then rm -rf "$pending_copy"; fi' EXIT
    trap 'exit 130' HUP INT TERM

    # Which address the files come from, and (when none was named) the newest release: see pick_base.
    pick_base
    case "$version" in
        ''|*[!0-9.]*) die "not a release version: $version" ;;
    esac
    name="$BIN-$target"
    url="$base/download/v$version/$name"
    # A version named on purpose that no address has a signed manifest for (an older release): the first address that has its checksum
    # file (small) is the one every file comes from; when none has it, the first one is used and the download below says what is missing.
    if [ "$named" = 1 ] && [ -z "$chosen" ]; then
        first=""
        for b in $bases; do
            [ -n "$first" ] || first="$b"
            if fetch "$b/download/v$version/$name.sha256" "$tmp/$name.probe" > /dev/null 2>&1; then first="$b"; break; fi
        done
        rm -f "$tmp/$name.probe"
        base="$first"
        url="$base/download/v$version/$name"
    fi
    say "Downloading $BIN $version for $target"
    fetch "$url" "$tmp/$name" 2> "$tmp/fetch.err" || download_failed "$tmp/fetch.err" "download failed: $url" "there is no $BIN $version for $target at $base"
    fetch "$url.sha256" "$tmp/$name.sha256" || die "download failed: $url.sha256"

    want=$(awk '{print tolower($1); exit}' "$tmp/$name.sha256")
    got=$(sha256_of "$tmp/$name")
    if [ "${#want}" -ne 64 ] || [ "$want" != "$got" ]; then
        die "the checksum does not match: the download is damaged or not the release (nothing was installed)"
    fi

    signed=0
    if have ssh-keygen && keygen_signs; then
        fetch "$url.sig" "$tmp/$name.sig" || die "download failed: $url.sig"
        printf '%s\n' "$RELEASE_KEY" > "$tmp/allowed_signers"
        if ! ssh-keygen -Y verify -f "$tmp/allowed_signers" -I agora-release -n file -s "$tmp/$name.sig" \
            < "$tmp/$name" > /dev/null 2>&1; then
            die "the release signature does not verify against the release key (nothing was installed)"
        fi
        signed=1
        say "Checksum and release signature verified"
    elif [ "$unsigned" = 1 ]; then
        say "warning: no ssh-keygen that checks signatures (OpenSSH 8.1 or newer): only the checksum was checked (--unsigned)"
    else
        die "ssh-keygen from OpenSSH 8.1 or newer is needed to check the release signature (it is missing or too old); install or update OpenSSH, or pass --unsigned to rely on the checksum alone"
    fi

    # A file's signature binds its bytes, not its version: a release host could serve an older signed program under the tag asked for
    # (t-832 F2260). From 0.3.50 a release's signed manifest names its version and each program's size and SHA-256; it is verified
    # first, and only those verified bytes are read. An older release, or one checked by its checksum alone, must say it is the version.
    if [ "$signed" = 1 ] && ! older_than "$version" 0.3.50; then
        manifest="$base/download/v$version/agora-manifest.json"
        fetch "$manifest" "$tmp/manifest" || die "download failed: $manifest"
        fetch "$manifest.sig" "$tmp/manifest.sig" || die "download failed: $manifest.sig"
        if ! ssh-keygen -Y verify -f "$tmp/allowed_signers" -I agora-release -n agora-release-manifest -s "$tmp/manifest.sig" \
            < "$tmp/manifest" > /dev/null 2>&1; then
            die "the release manifest's signature does not verify against the release key (nothing was installed)"
        fi
        size=$(wc -c < "$tmp/$name" | tr -d ' ')
        if ! grep -qF -- "\"version\":\"$version\"" "$tmp/manifest" \
            || ! grep -qF -- "{\"target\":\"$target\",\"file\":\"$name\",\"size\":$size,\"sha256\":\"$got\"}" "$tmp/manifest"; then
            die "the program is not the one the signed manifest of $version names (nothing was installed)"
        fi
    else
        chmod 755 "$tmp/$name"
        said=$("$tmp/$name" --version 2>/dev/null | awk 'NR == 1 && $1 == "Agora" { print $2 }' || true)
        [ "$said" = "$version" ] || die "the program says it is ${said:-no version}, not $version (nothing was installed)"
    fi

    # ADR-0048 Amendment G: with --desktop, the release's desktop app for this system, checked as the program was, before anything
    # changes. Its signature binds its bytes, not its version: from 0.3.63 the release's signed desktop manifest (ADR-0019 Amendment
    # B) names this installer's size and SHA-256 for this version; on macOS the app in the image must also say it is the version.
    # Before 0.3.63 nothing binds a Linux AppImage to its release but its name.
    app=""
    if [ "$desktop" != 0 ]; then
        if older_than "$version" 0.3.61; then
            [ "$desktop" = auto ] || die "$version has no desktop app installers (releases carry them from 0.3.61; nothing was installed)"
            say "note: $version has no desktop app installers (releases carry them from 0.3.61): installing the program alone"
        else
            case "$target" in
                x86_64-unknown-linux-gnu) app="$BIN-desktop-linux-x86_64.AppImage"; app_system=linux-x86_64 ;;
                aarch64-apple-darwin) app="$BIN-desktop-macos-arm64.dmg"; app_system=macos-arm64 ;;
                *) [ "$desktop" = auto ] || say "note: the release has no desktop app for $target; installing the program alone" ;;
            esac
            # A Linux machine with no graphical session (a server over SSH) gets the program alone, unless the app was asked for.
            if [ -n "$app" ] && [ "$desktop" = auto ] && [ "$(uname -s)" = Linux ] && ! has_graphical_session; then
                say "note: no graphical session found: installing the program alone (add --desktop to install the desktop app anyway)"
                app=""
            fi
            # A release whose installers are not published (yet): by default the program alone, with a note. A release that has the
            # installer must have its checksum and signature too, and a check that fails refuses the install (below).
            if [ -n "$app" ] && [ "$desktop" = auto ]; then
                if ! fetch "$base/download/v$version/$app.sha256" "$tmp/$app.sha256"; then
                    say "note: the release has no desktop app to download yet: installing the program alone"
                    app=""
                fi
            fi
        fi
    fi
    if [ -n "$app" ]; then
        app_url="$base/download/v$version/$app"
        say "Downloading the desktop app ($app; --no-desktop leaves it out)"
        fetch "$app_url" "$tmp/$app" || die "download failed: $app_url (nothing was installed)"
        fetch "$app_url.sha256" "$tmp/$app.sha256" || die "download failed: $app_url.sha256 (nothing was installed)"
        app_want=$(awk '{print tolower($1); exit}' "$tmp/$app.sha256")
        if [ "${#app_want}" -ne 64 ] || [ "$app_want" != "$(sha256_of "$tmp/$app")" ]; then
            die "the desktop app's checksum does not match: the download is damaged or not the release (nothing was installed)"
        fi
        if [ "$signed" = 1 ]; then
            fetch "$app_url.sig" "$tmp/$app.sig" || die "download failed: $app_url.sig (nothing was installed)"
            if ! ssh-keygen -Y verify -f "$tmp/allowed_signers" -I agora-release -n file -s "$tmp/$app.sig" \
                < "$tmp/$app" > /dev/null 2>&1; then
                die "the desktop app's release signature does not verify against the release key (nothing was installed)"
            fi
            if older_than "$version" 0.3.63; then
                say "Desktop app: checksum and release signature verified"
            else
                desktop_manifest="$base/download/v$version/$BIN-desktop-manifest.json"
                fetch "$desktop_manifest" "$tmp/desktop-manifest" || die "download failed: $desktop_manifest (nothing was installed)"
                fetch "$desktop_manifest.sig" "$tmp/desktop-manifest.sig" \
                    || die "download failed: $desktop_manifest.sig (nothing was installed)"
                if ! ssh-keygen -Y verify -f "$tmp/allowed_signers" -I agora-release -n agora-desktop-manifest \
                    -s "$tmp/desktop-manifest.sig" < "$tmp/desktop-manifest" > /dev/null 2>&1; then
                    die "the desktop manifest's signature does not verify against the release key (nothing was installed)"
                fi
                app_size=$(wc -c < "$tmp/$app" | tr -d ' ')
                if ! grep -qF -- "\"version\":\"$version\"" "$tmp/desktop-manifest" \
                    || ! grep -qF -- "{\"system\":\"$app_system\",\"file\":\"$app\",\"size\":$app_size,\"sha256\":\"$app_want\"}" \
                        "$tmp/desktop-manifest"; then
                    die "the desktop app is not the one the signed desktop manifest of $version names (nothing was installed)"
                fi
                say "Desktop app: checksum, release signature and desktop manifest verified"
            fi
        else
            say "warning: desktop app: only the checksum was checked (--unsigned)"
        fi
        case "$app" in
            *.dmg)
                mkdir "$tmp/image"
                hdiutil attach -nobrowse -readonly -noautoopen -quiet -mountpoint "$tmp/image" "$tmp/$app" > /dev/null \
                    || die "could not open the desktop app's disk image (nothing was installed)"
                mounted="$tmp/image"
                app_said=$(plist_version "$tmp/image/$APP_NAME.app/Contents/Info.plist")
                if [ "$app_said" != "$version" ]; then
                    die "the desktop app in the image says it is ${app_said:-no version}, not $version (nothing was installed)"
                fi
                ;;
        esac
    fi

    # A folder this user cannot create or write to (/usr/local/bin without root, a file in the way) stops here in plain words, with
    # nothing installed, rather than as the bare message of mkdir or cp.
    if ! mkdir -p "$dir" 2> /dev/null || [ ! -d "$dir" ] || [ ! -w "$dir" ]; then no_such_folder; fi
    old_version=""
    if [ -x "$dir/$BIN" ]; then
        old_version=$("$dir/$BIN" --version 2>/dev/null | awk '{print $NF; exit}' || true)
    fi
    # The newest release older than the copy it would replace is not installed unless that version was named (as `agora update`).
    if [ "$named" = 0 ] && [ -n "$old_version" ] && older_than "$version" "$old_version"; then
        die "$version is older than the $BIN $old_version installed in $dir: to install it anyway, pass --version $version"
    fi
    # A new file beside the old one, then a rename: a running Agora keeps its program until it restarts.
    install_executable "$name" "$BIN" || die "could not write $dir/$BIN (nothing was installed)"
    say "Installed $dir/$BIN ($("$dir/$BIN" --version 2>/dev/null || echo "$version"))"
    if knows_second_name; then second_name; fi

    if [ -n "$previous" ] && [ "$previous" != "$dir/$BIN" ]; then
        say "note: another $BIN is at $previous; whichever folder comes first in PATH wins"
    fi
    # The program is in place: an app that cannot be put there (a full disk) does not stop the steps the program still needs.
    app_failed=0
    [ -z "$app" ] || install_desktop_app || app_failed=1

    path_note=""
    case ":$PATH:" in
        *":$dir:"*) ;;
        *)
            if [ "$modify_path" = 1 ]; then
                if add_to_path "$dir"; then
                    path_note="Open a new terminal (or run: export PATH=\"$dir:\$PATH\") to use $BIN."
                else
                    path_note="$dir is not on PATH: add it, or run $dir/$BIN."
                fi
            else
                path_note="$dir is not on PATH: add it, or run $dir/$BIN."
            fi
            ;;
    esac

    # Not only when the folder is missing from PATH: a login bash that has it is the one that misses the person's own settings.
    [ "$modify_path" = 0 ] || mend_bash_profile

    pin_release_key

    home="${AGORA_HOME:-$HOME/.agora}"
    if [ -f "$home/machine.toml" ]; then
        if [ "$service" = ask ]; then
            service=no
            # A script without a controlling terminal may have a writable /dev/tty that cannot be opened.
            if [ -r /dev/tty ] && { printf 'Start %s when you log in? [Y/n] ' "$BIN" > /dev/tty; } 2>/dev/null; then
                answer=""
                read -r answer < /dev/tty || answer=n
                case "$answer" in ''|y|Y|yes|YES|Yes) service=yes ;; esac
            fi
        fi
        if [ "$service" = yes ]; then
            # Idempotent: a service set up already is left as it is (and never restarted).
            "$dir/$BIN" service install || say "warning: '$BIN service install' did not finish; run it again to see why"
        fi
        if [ -n "$old_version" ] && [ "$old_version" != "$version" ]; then
            say "$BIN keeps running $old_version until it restarts. Your agents keep running either way:"
            if [ "$(uname -s)" = Linux ]; then
                say "  systemctl --user restart $BIN-hub $BIN-node    (a login service; only the roles this machine runs)"
            fi
            say "  $BIN down, then $BIN                              (started by hand)"
        fi
    else
        if [ "$service" = no ]; then
            say "Next: run '$BIN' to set this machine up."
        else
            say "Next: run '$BIN' to set this machine up (it asks whether to start $BIN when you log in)."
        fi
    fi
    [ -z "$path_note" ] || say "$path_note"
    if [ "$app_failed" = 1 ]; then
        say "warning: the desktop app could not be installed (see the message above); $BIN itself is. With enough free space, run the installer again."
        # Asked for by name, so the installer did not do all it was told.
        [ "$desktop" != 1 ] || exit 1
    fi
}

usage() {
    cat <<EOF
Installs the newest $BIN release for this user, after checking its checksum and release signature.

  --version X.Y.Z    install this release instead of the newest (AGORA_VERSION)
  --dir DIR          install into DIR (AGORA_INSTALL_DIR; default: over your $BIN on PATH, else ~/.local/bin)
  --no-modify-path   do not add DIR to PATH in your shell's startup file
  --service          start $BIN at login on a machine already set up, without asking
  --no-service       do not ask about starting $BIN at login
  --desktop          install the release's desktop app for this system, and refuse where it cannot be installed (AGORA_DESKTOP=1)
  --no-desktop       leave the desktop app out (AGORA_DESKTOP=0). By default it is installed where the release has one, checked the
                     same way, except as root, on a Linux machine with no graphical session, and for a release older than 0.3.61
  --unsigned         without ssh-keygen, rely on the checksum alone
  --base-url URL     take the release files from this https address (…/releases) only (AGORA_BASE_URL)
EOF
}

# Whether this Linux machine has a graphical session: a display this shell was given, or a desktop environment installed (a person
# using it over SSH still has one). AGORA_SESSION_DIRS lists the folders that hold session files (the test's hook).
has_graphical_session() {
    [ -z "${DISPLAY:-}" ] || return 0
    [ -z "${WAYLAND_DISPLAY:-}" ] || return 0
    for d in ${AGORA_SESSION_DIRS:-/usr/share/xsessions /usr/share/wayland-sessions}; do
        for f in "$d"/*.desktop; do
            [ ! -e "$f" ] || return 0
        done
    done
    return 1
}

# Fails, with no copy left behind, when the file cannot be written (a full disk). `pending_copy` is for the exit trap, should this be
# interrupted. Each step is checked by hand: `set -e` does not act in a function whose result is asked for.
install_executable() {
    pending_copy=$(mktemp "$dir/.$2.new.XXXXXXXX") || return 1
    if cp "$tmp/$1" "$pending_copy" && chmod 755 "$pending_copy" && mv -f "$pending_copy" "$dir/$2"; then
        pending_copy=""
        return 0
    fi
    rm -f "$pending_copy"
    pending_copy=""
    return 1
}

# The desktop app, checked already, put in place (ADR-0048 Amendment G). A new copy goes in beside the old one, then a rename.
install_desktop_app() {
    case "$app" in
        *.AppImage)
            # A running AppImage keeps its own file until it is closed: the rename does not touch it, so the new one is used from the
            # next start.
            install_executable "$app" "$app" || return 1
            say "Installed the desktop app $dir/$app (it needs WebKitGTK 4.1, libwebkit2gtk-4.1-0)"
            case "$dir" in
                "$HOME/.local/bin" | "$HOME/Applications") say "'$BIN desktop' opens it" ;;
                *) say "note: '$BIN desktop' finds the app in ~/.local/bin or ~/Applications, not in $dir" ;;
            esac
            say "note: the .deb, which adds a menu entry, needs root and stays your own step (see the install guide)"
            ;;
        *.dmg)
            if [ -w /Applications ]; then apps=/Applications; else apps="$HOME/Applications"; mkdir -p "$apps" || return 1; fi
            bundle="$apps/$APP_NAME.app"
            sweep_dead_app_scratch "$apps" "$bundle"
            staged="$apps/.$APP_NAME.app.new.$$"
            old="$apps/.$APP_NAME.app.old.$$"
            rm -rf "$staged"
            pending_copy="$staged"
            if ! ditto "$tmp/image/$APP_NAME.app" "$staged"; then
                rm -rf "$staged"
                pending_copy=""
                return 1
            fi
            if app_running "$bundle"; then
                rm -rf "$staged"
                pending_copy=""
                say "warning: the desktop app is running from $bundle, so it was left as it is: quit it, then run"
                say "  curl -fsSL https://raw.githubusercontent.com/${REPOS%% *}/main/install.sh | sh -s -- --version $version"
                return 0
            fi
            if [ -e "$bundle" ]; then
                pending_bundle="$bundle"
                pending_old="$old"
                if ! mv "$bundle" "$old"; then
                    pending_old=""
                    pending_bundle=""
                    return 1
                fi
            fi
            if ! mv "$staged" "$bundle"; then
                if [ -e "$old" ]; then
                    # Whatever comes of it, the exit trap has nothing left to do: what the warning names must stay there.
                    pending_old=""
                    pending_bundle=""
                    if ! mv "$old" "$bundle"; then
                        say "warning: your earlier desktop app could not be put back; it is in $old: move it to $bundle"
                    fi
                fi
                return 1
            fi
            pending_copy=""
            pending_old=""
            pending_bundle=""
            rm -rf "$old"
            say "Installed the desktop app $bundle ($version); '$BIN desktop' opens it"
            ;;
    esac
}

# Clears what a killed run left in `$1`: `.$APP_NAME.app.{new,old}.<pid>` whose process is gone (t-13756, t-18579). Where the app `$2` itself
# is missing, that run was ended between its two renames and the `old` one is the only copy there is: the newest goes back into place first,
# and no other `old` one is removed in this run. Any other name, and a run that still lives, is left alone.
sweep_dead_app_scratch() {
    spare_old=""
    if [ ! -e "$2" ]; then
        spare_old=1
        newest=""
        for entry in "$1/.$APP_NAME.app.old."*; do
            dead_app_scratch "$entry" || continue
            if [ -z "$newest" ] || [ -n "$(find "$entry" -prune -newer "$newest")" ]; then newest="$entry"; fi
        done
        if [ -n "$newest" ] && mv "$newest" "$2"; then say "Put your earlier desktop app back: $2"; fi
    fi
    for entry in "$1/.$APP_NAME.app.new."* "$1/.$APP_NAME.app.old."*; do
        dead_app_scratch "$entry" || continue
        case "$entry" in "$1/.$APP_NAME.app.old."*) [ -z "$spare_old" ] || continue ;; esac
        rm -rf "$entry" || true
    done
}

# Whether `$1` is there and its name ends in the number of a process that is gone: at most five digits, as macOS gives them. `ps` also sees
# another user's, which `kill -0` may not ask; where it does not even find this shell, nothing is taken for gone.
dead_app_scratch() {
    [ -e "$1" ] || return 1
    case "${1##*.}" in '' | *[!0-9]* | ??????*) return 1 ;; esac
    ps -p "$$" > /dev/null 2>&1 || return 1
    ! ps -p "${1##*.}" > /dev/null 2>&1
}

# For the exit trap: this run ended between the app's two renames. The older one goes back, or goes when the new one stands there already.
put_app_back() {
    if [ -z "$pending_old" ] || [ ! -e "$pending_old" ]; then return 0; fi
    if [ -e "$pending_bundle" ]; then rm -rf "$pending_old"; else mv "$pending_old" "$pending_bundle" 2> /dev/null || true; fi
}

# Whether a program inside the app bundle `$1` runs. ps's list is read first: a grep given the path would find itself in it.
app_running() {
    procs=$(ps -A -o args= 2>/dev/null || true)
    case "$procs" in *"$1/Contents/MacOS/"*) return 0 ;; esac
    return 1
}

# The version (`CFBundleShortVersionString`) of the XML Info.plist `$1`, as the app is built with; nothing when it has none.
plist_version() {
    tr -d '\n\r\t' < "$1" 2>/dev/null \
        | sed -n 's|.*<key>CFBundleShortVersionString</key> *<string>\([0-9][0-9A-Za-z.+-]*\)</string>.*|\1|p'
}

# Detaches the desktop app's disk image when one is open (on every exit, before the temporary folder goes).
detach_image() {
    if [ -n "${mounted:-}" ]; then
        hdiutil detach -quiet "$mounted" > /dev/null 2>&1 || hdiutil detach -quiet -force "$mounted" > /dev/null 2>&1 || true
        mounted=""
    fi
}

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }
have() { command -v "$1" > /dev/null 2>&1; }

detect_target() {
    os=$(uname -s)
    arch=$(uname -m)
    case "$os" in
        Linux)
            if have ldd && ldd --version 2>&1 | grep -qi musl; then
                die "this Linux uses musl libc (Alpine?); the release is built for glibc: build from source instead"
            fi
            case "$arch" in
                x86_64|amd64) echo x86_64-unknown-linux-gnu ;;
                aarch64|arm64) echo aarch64-unknown-linux-gnu ;;
                *) die "no release for Linux on $arch" ;;
            esac
            ;;
        Darwin)
            # A shell under Rosetta says x86_64 on Apple silicon: take the native build.
            if [ "$arch" = x86_64 ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = 1 ]; then
                arch=arm64
            fi
            case "$arch" in
                arm64|aarch64) echo aarch64-apple-darwin ;;
                x86_64) echo x86_64-apple-darwin ;;
                *) die "no release for macOS on $arch" ;;
            esac
            ;;
        MINGW*|MSYS*|CYGWIN*) die "on Windows use install.ps1 in PowerShell" ;;
        *) die "no release for $os" ;;
    esac
}

fetch() {
    if have curl; then
        curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --retry 3 --max-time 300 -o "$2" "$1"
    else
        wget_https "$1" "$2" > /dev/null
    fi
}

# Ends a download that failed in one sentence, with the tool's own lines (the file `$1`) beneath it: that the release host could not be
# reached; `$3`, when it is given and the host says there is no such file; else `$2`.
download_failed() {
    why="$2"
    if have curl; then
        # No address, no connection, no answer in time, an answer cut off.
        if grep -qE '^curl: \((5|6|7|28|52|56)\)' "$1" 2> /dev/null; then why=""; fi
        if [ -n "$3" ] && grep -q 'returned error: 404' "$1" 2> /dev/null; then why="$3"; fi
    else
        # 4 is wget's own code for a network failure.
        if [ "$(cat "$tmp/wget.code" 2> /dev/null)" = 4 ]; then why=""; fi
        if [ -n "$3" ] && [ "${hop_status:-}" = 404 ]; then why="$3"; fi
    fi
    if [ -z "$why" ]; then
        host=${base#https://}
        host=${host%%/*}
        why="could not reach ${host##*@}: check this computer's internet connection, then run this again (nothing was installed)"
    fi
    printf 'error: %s\n' "$why" >&2
    if [ -s "$1" ]; then awk '!seen[$0]++' "$1" >&2; fi
    exit 1
}

# wget follows a redirect to an address that is not https (its --https-only counts only for recursive downloads), so here each redirect is
# read and followed by hand: https only, at most 5. Writes the file to `$2` (without one it only asks) and prints the last address.
wget_https() {
    hop_url="$1"
    hop_count=0
    while :; do
        case "$hop_url" in
            https://?*) ;;
            *) say "the download was sent to an address that is not https ($(hop_shown))" >&2; hop_stop "${2:-}"; return 1 ;;
        esac
        hop_code=0
        if [ -n "${2:-}" ]; then
            LC_ALL=C wget -q -S --max-redirect=0 --tries=3 --timeout=300 -O "$2" "$hop_url" 2> "$tmp/wget.log" || hop_code=$?
        else
            LC_ALL=C wget -q -S --max-redirect=0 --tries=3 --timeout=60 --spider "$hop_url" 2> "$tmp/wget.log" || hop_code=$?
        fi
        echo "$hop_code" > "$tmp/wget.code"
        # The last answer's status, and the address it names if it names one.
        hop_status=$(tr -d '\r' < "$tmp/wget.log" | awk '/^ *HTTP\// { code = $2 } END { print code }')
        hop_next=$(tr -d '\r' < "$tmp/wget.log" | awk 'tolower($1) == "location:" { to = $2 } END { print to }')
        case "$hop_status/$hop_code/$hop_next" in
            2??/0/) echo "$hop_url"; return 0 ;;
            30[12378]/[1-9]*/?*) ;;
            # A wget that followed the redirect by itself, or whose answer cannot be read, is not trusted with the rest.
            */0/*) say "this wget does not show where a download comes from: install curl and run this again" >&2; hop_stop "${2:-}"; return 1 ;;
            *) hop_stop "${2:-}"; return 1 ;;
        esac
        hop_count=$((hop_count + 1))
        if [ "$hop_count" -gt 5 ]; then
            say "the download was redirected more than 5 times ($(hop_shown))" >&2
            hop_stop "${2:-}"
            return 1
        fi
        case "$hop_next" in
            //*) hop_url="https:$hop_next" ;;
            /*) hop_host=${hop_url#https://}; hop_url="https://${hop_host%%[/?#]*}$hop_next" ;;
            *) hop_url="$hop_next" ;;
        esac
    done
}

# The address of this step without what may stand before `@` or follow `?`, which can hold a secret.
hop_shown() {
    echo "${hop_url%%[?#]*}" | sed 's|^\([A-Za-z][A-Za-z0-9+.-]*://\)[^/]*@|\1|'
}

# Leaves nothing of a download that was given up.
hop_stop() {
    [ -z "$1" ] || rm -f "$1"
}

# Whether this wget can be told to stop at a redirect and to show it (busybox's cannot).
wget_shows_redirects() {
    wget_help=$(LC_ALL=C wget --help 2>&1 || true)
    case "$wget_help" in *--max-redirect*) ;; *) return 1 ;; esac
    case "$wget_help" in *--server-response*) ;; *) return 1 ;; esac
}

# Which address the files come from, as `base`, and `version` when none was named (`latest` of that address). With several addresses (the
# default) the one with the highest release whose signed manifest checks out under the release key (a tie: the earlier address): an address that names a
# release but serves what does not check out, or nothing, is passed by (a stranger's repository at the new address cannot stop an
# install). `chosen` is set when one was verified; otherwise the first address that answers is used, and every file is checked below as
# always, whatever the address.
pick_base() {
    chosen=""
    chosen_v=""
    first_ok=""
    first_v=""
    can_verify=0
    if have ssh-keygen && keygen_signs; then
        can_verify=1
        printf '%s\n' "$RELEASE_KEY" > "$tmp/probe_signers"
    fi
    for b in $bases; do
        v="$version"
        if [ -z "$v" ]; then
            base="$b"
            v=$(latest_version) || continue
        fi
        if [ -z "$first_ok" ]; then first_ok="$b"; first_v="$v"; fi
        [ "$can_verify" = 1 ] || break
        case "$v" in ''|*[!0-9.]*) continue ;; esac
        # The highest release that verifies wins (a tie keeps the earlier address).
        if probe_verifies "$b" "$v" && { [ -z "$chosen" ] || older_than "$chosen_v" "$v"; }; then chosen="$b"; chosen_v="$v"; fi
    done
    if [ -n "$chosen" ]; then
        base="$chosen"
        version="$chosen_v"
        return 0
    fi
    if [ -n "$first_ok" ]; then
        base="$first_ok"
        [ -n "$version" ] || version="$first_v"
        return 0
    fi
    base=${bases# }
    base=${base%% *}
    # What curl said about each address is shown only now that none answered (an address that has no release yet is passed by quietly).
    [ -n "$version" ] || download_failed "$tmp/latest.err" "could not find the newest release at $base/latest" ""
}

# Whether the signed manifest of release `$2` at address `$1` checks out under the release key (from 0.3.50 every release has one).
probe_verifies() {
    older_than "$2" 0.3.50 && return 1
    fetch "$1/download/v$2/agora-manifest.json" "$tmp/probe.json" > /dev/null 2>&1 || return 1
    fetch "$1/download/v$2/agora-manifest.json.sig" "$tmp/probe.json.sig" > /dev/null 2>&1 || return 1
    ssh-keygen -Y verify -f "$tmp/probe_signers" -I agora-release -n agora-release-manifest -s "$tmp/probe.json.sig" \
        < "$tmp/probe.json" > /dev/null 2>&1
}

# The newest release's version, from where `releases/latest` redirects (no API call, no rate limit).
latest_version() {
    if have curl; then
        where=$(curl --fail --silent --show-error --location --proto '=https' --tlsv1.2 --max-time 60 \
            -o /dev/null -w '%{url_effective}' "$base/latest" 2>> "$tmp/latest.err")
    else
        where=$(wget_https "$base/latest" 2>> "$tmp/latest.err") || where=""
    fi
    tag=${where%/}
    tag=${tag##*/}
    v=${tag#v}
    case "$tag" in
        v*) ;;
        *) return 1 ;;
    esac
    case "$v" in
        ''|*[!0-9.]*) return 1 ;;
    esac
    echo "$v"
}

# Whether version `$1` is older than `$2`, comparing each dotted field as a number (0.3.9 is older than 0.3.10); a field that is
# missing counts as 0 and a suffix after the numbers (`-preview.2`) is ignored.
older_than() {
    awk -v a="$1" -v b="$2" 'BEGIN {
        n = split(a, x, "."); m = split(b, y, "."); k = (n > m) ? n : m
        for (i = 1; i <= k; i++) {
            p = (i <= n) ? x[i] + 0 : 0; q = (i <= m) ? y[i] + 0 : 0
            if (p < q) exit 0
            if (p > q) exit 1
        }
        exit 1
    }'
}

# Whether this ssh-keygen checks signatures (`-Y`, OpenSSH 8.1 and newer); an older one says "illegal option -- Y".
keygen_signs() {
    ! ssh-keygen -Y verify < /dev/null 2>&1 | grep -q 'option -- Y'
}

# Whether the program just installed knows its second name: by the version it says itself, `$SECOND_SINCE` or newer. One that says no
# version that can be read is taken not to. Then nothing is made, and a `$SECOND` that is there stays as it is.
knows_second_name() {
    said=$("$dir/$BIN" --version 2> /dev/null | awk '{print $NF; exit}' || true)
    printf '%s\n' "$said" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$' || return 1
    ! older_than "$said" "$SECOND_SINCE"
}

# ADR-0188 (S3): the second name, `$SECOND`, a symlink to the program beside it. Made only where no `$SECOND` is, here or
# on PATH, or where the one here is already this link (an update keeps it: it follows the rename); another program's `$SECOND` is never replaced, and is named.
second_name() {
    link="$dir/$SECOND"
    if [ -L "$link" ] && [ "$(readlink "$link")" = "$BIN" ]; then
        :
    elif [ -e "$link" ] || [ -L "$link" ]; then
        say "note: $link is another program and was left as it is; $BIN works the same"
        return 0
    elif found=$(command -v "$SECOND" 2> /dev/null) && [ -n "$found" ]; then
        say "note: another program is named $SECOND ($found), so no second name was made; $BIN works the same"
        return 0
    elif ! ln -s "$BIN" "$link" 2> /dev/null; then
        say "note: $link could not be made; $BIN works the same"
        return 0
    fi
    found=$(command -v "$SECOND" 2> /dev/null || true)
    if [ -n "$found" ] && [ "$found" != "$link" ]; then
        say "note: the $SECOND at $found comes first in PATH and is not this one; $BIN works the same"
    fi
}

# Whether `$1` belongs to this user (POSIX `test` has no `-O`).
owned_by_me() {
    [ -n "$(find "$1" -prune -user "$(id -u)" 2>/dev/null)" ]
}

sha256_of() {
    if have sha256sum; then
        sha256sum "$1" | awk '{print tolower($1)}'
    elif have shasum; then
        shasum -a 256 "$1" | awk '{print tolower($1)}'
    else
        die "sha256sum or shasum is needed to check the download"
    fi
}

# Adds `$1` to PATH in the startup file of the user's shell (and ~/.profile for login shells), once. Only a folder name with nothing
# a shell would read as code is written there; for any other, the person is told the line to add.
add_to_path() {
    case "$1" in
        *[!A-Za-z0-9\ ._/+@%,~-]*)
            say "note: $1 has characters this installer does not write into a shell startup file: add it to PATH yourself"
            return 1
            ;;
    esac
    marker="# added by the $BIN installer"
    # Under the home folder it is written as $HOME/..., so the line still holds if the home folder moves.
    case "$1" in
        "$HOME"/*) shown="\$HOME${1#"$HOME"}" ;;
        *) shown="$1" ;;
    esac
    line="case \":\$PATH:\" in *\":$shown:\"*) ;; *) export PATH=\"$shown:\$PATH\" ;; esac $marker"
    files=""
    # 1 when a file this shell reads could not be written: then a new terminal does not find the program.
    unwritten=0
    case "$(basename "${SHELL:-sh}")" in
        bash)
            files="$HOME/.bashrc"
            # A login bash (every terminal on macOS) reads not ~/.bashrc but the first of these three that is there: a new ~/.bash_profile
            # would hide the person's own ~/.bash_login or ~/.profile, so it is made (on macOS) only when there is none of them (F518978).
            login=$(bash_login_file .bash_profile .bash_login .profile)
            [ -n "$login" ] || [ "$(uname -s)" != Darwin ] || login="$HOME/.bash_profile"
            case "$login" in '' | "$HOME/.profile") ;; *) files="$files $login" ;; esac
            ;;
        zsh) files="${ZDOTDIR:-$HOME}/.zshrc" ;;
        fish)
            fish_file="${XDG_CONFIG_HOME:-$HOME/.config}/fish/conf.d/$BIN.fish"
            if [ ! -f "$fish_file" ]; then
                if { mkdir -p "$(dirname "$fish_file")" && printf 'fish_add_path "%s" %s\n' "$shown" "$marker" > "$fish_file"; } 2> /dev/null; then
                    say "Added $1 to PATH in $fish_file"
                else
                    say "note: $fish_file could not be written. To use $BIN in every new terminal, run: fish_add_path \"$shown\""
                    unwritten=1
                fi
            fi
            ;;
    esac
    own="$files"
    files="$files $HOME/.profile"
    for f in $files; do
        if [ -f "$f" ] && grep -F "$marker" "$f" 2>/dev/null | grep -qF ":$shown:"; then
            continue
        fi
        # Said to be added only when it is (F518979): the file may be read-only, or a link to a place that is.
        if { printf '\n%s\n' "$line" >> "$f"; } 2> /dev/null; then
            say "Added $1 to PATH in $f"
            continue
        fi
        say "note: $f could not be written. To use $BIN in every new terminal, add this line to it yourself:"
        say "  $line"
        # ~/.profile beside the shell's own file is an extra; alone, or as a login bash's file, it is the one that counts.
        case " $own " in
            "  " | *" $f "*) unwritten=1 ;;
            *) [ "$f" != "${login:-}" ] || unwritten=1 ;;
        esac
    done
    [ "$unwritten" = 0 ]
}

# The first of the files `$@` of the home folder that is there to read; nothing when none is.
bash_login_file() {
    for f in "$@"; do
        if [ -r "$HOME/$f" ]; then echo "$HOME/$f"; return 0; fi
    done
}

# An installer before this one made ~/.bash_profile beside a ~/.bash_login or ~/.profile, which a login bash then no longer read
# (F518978). One that holds that installer's line and nothing else gets a line that reads the hidden file. No file is removed, and the
# line that adds the folder to PATH adds it once however often it is read.
mend_bash_profile() {
    made="$HOME/.bash_profile"
    [ -f "$made" ] && [ -r "$made" ] || return 0
    [ "$(grep -c '[^[:space:]]' "$made")" = 1 ] && grep -qE '^case .* # added by the '"$BIN"' installer$' "$made" || return 0
    hidden=$(bash_login_file .bash_login .profile)
    # Nothing of the person's own is hidden when that file, too, holds only this installer's line.
    [ -n "$hidden" ] && grep '[^[:space:]]' "$hidden" | grep -qv "# added by the $BIN installer" || return 0
    hidden="\$HOME/${hidden##*/}"
    if { printf '[ ! -r "%s" ] || . "%s" # added by the %s installer\n' "$hidden" "$hidden" "$BIN" >> "$made"; } 2> /dev/null; then
        say "Mended $made, which an earlier installer made: a new terminal reads your own $hidden again"
    fi
}

no_such_folder() {
    die "$dir cannot be used: it is not a folder this user may write to (nothing was installed); run this as the user who will use $BIN and pass --dir with one of your own folders"
}

# Whether the folder `$1` is one this user may write to, or can be made: looked at only, nothing is made.
folder_can_be_used() {
    at="$1"
    while [ ! -e "$at" ] && [ ! -L "$at" ] && [ "$at" != / ]; do at=$(dirname "$at"); done
    [ -d "$at" ] && [ -w "$at" ] && [ -x "$at" ]
}

# Pins the release key for `agora update`, unless one is pinned already.
pin_release_key() {
    home="${AGORA_HOME:-$HOME/.agora}"
    key_file="$home/release-key"
    if [ -f "$key_file" ]; then
        if [ "$(cat "$key_file")" != "$RELEASE_KEY" ]; then
            say "note: $key_file holds another key than this installer's; it was left as it is"
        fi
        return 0
    fi
    if [ ! -d "$home" ]; then
        (umask 077 && mkdir -p "$home")
    fi
    printf '%s\n' "$RELEASE_KEY" > "$key_file"
    chmod 644 "$key_file"
}

install_main "$@"

#!/bin/bash
# ADR-0151 S4 end-to-end: a node started from BIN (the root-owned copy the AppArmor profile names) confines two probe agents; each
# writes what it sees to a file in its folder. Prints one line per check: "OK <what>" or "FAIL <what>: <detail>". No sudo.
# usage: scripts/e2e-confined-namespaces.sh BIN [expect-yes|expect-fallback]
# (expect-fallback: a machine without the namespaces, where agents must start as before.)
set -u
# This script makes a repository of its own: the caller's git variables must not send that work to the caller's (scripts/own-git.mjs).
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_NAMESPACE
# Nor what a real node gives its terminals, or a supervisor its node (scripts/own-node.mjs).
unset AGORA_SUPERVISOR AGORA_SUPERVISOR_PID AGORA_PROGRAM AGORA_AGENT_SOCKET AGORA_REPORT_TOKEN AGORA_OPEN_URL_SOCKET AGORA_OPEN_URL_TOKEN AGORA_HOOK_CALL AGORA_HOOK_TOOL
BIN=${1:?the agora program}
EXPECT=${2:-expect-yes}
T=$(mktemp -d /tmp/agora-ns-e2e.XXXX)
# The node's own folder outside /tmp, which confined agents may use (the doctor refuses a node folder agents could read).
N=$(mktemp -d "$HOME/.agora-ns-e2e.XXXX")
# Every `agora` here runs with this folder as its home: no `link` there, so the test node runs alone and never dials the machine's hub
# with the machine's identity (`agora node run` reads the hub link from its home, whatever --data says).
export AGORA_HOME="$N"
NODE=
cleanup() { [ -n "$NODE" ] && kill "$NODE" 2>/dev/null; wait 2>/dev/null; rm -rf "$T" "$N"; }
trap cleanup EXIT
fails=0
ok() { echo "OK $1"; }
bad() { echo "FAIL $1: $2" >&2; fails=$((fails+1)); }
mkdir -p "$N/data" "$N/m" "$N/wt" "$T/proj"
git -C "$T/proj" init -q -b main && git -C "$T/proj" -c user.name=e2e -c user.email=e2e@invalid commit -q --allow-empty -m init
# The probe: everything it sees, into a file of its own in its folder (which confinement lets it write).
cat > "$T/probe.sh" <<'P'
out="$PWD/out-$$.txt"
{
  echo "SHM=[$(ls -A /dev/shm | tr '\n' ' ')]"
  echo "PTS=[$(ls /dev/pts | tr '\n' ' ')]"
  touch "/dev/shm/e2e-$$" && echo "MADE=e2e-$$"
  grep -E '^(CapEff|CapPrm|NoNewPrivs):' /proc/self/status
  mount -t tmpfs none /dev/shm 2>/dev/null && echo DID-MOUNT || echo MOUNT-REFUSED
  tty; echo "TTY-RC=$?"
  if [ -n "${E2E_OTHER:-}" ]; then (exec 3<>"$E2E_OTHER") 2>/dev/null && echo OPENED-OTHER || echo OTHER-REFUSED; fi
  python3 -c 'import os; m, s = os.openpty(); print("NEW-TTY" if os.isatty(s) else "NEW-NOT-A-TTY")' 2>&1 | tail -1
  # A new terminal opened by its name (posix_openpt, ptsname, open), as programs without openpty do: True when it is of its /dev/pts.
  python3 -c 'import os; m = os.posix_openpt(os.O_RDWR | os.O_NOCTTY); os.grantpt(m); os.unlockpt(m); n = os.ptsname(m); s = os.open(n, os.O_RDWR | os.O_NOCTTY); print("BYNAME-TTY", n, os.fstat(s).st_dev == os.stat("/dev/pts").st_dev)' 2>&1 | tail -1
  echo DONE
} > "$out.part" 2>&1
mv "$out.part" "$out"
sleep 2
P
cat > "$N/m/nsprobe.toml" <<M
kind = "nsprobe"
display_name = "NS probe"
version = "1"
min_engine = 1
[process]
launch = ["/bin/sh", "$T/probe.sh"]
M
start_node() {
  "$BIN" node run --socket "$N/n.sock" --manifests "$N/m" --data "$N/data" --worktrees "$N/wt" --project "$T/proj" > "$N/node.log" 2>&1 &
  NODE=$!
  for _ in $(seq 100); do [ -S "$N/n.sock" ] && return 0; sleep 0.1; done
  bad "node start" "no socket; $(tail -3 "$N/node.log")"; return 1
}
stop_node() { kill "$NODE" 2>/dev/null; wait "$NODE" 2>/dev/null; NODE=; rm -f "$N/n.sock"; }
run_probe() {
  local before; before=$(ls "$T/proj"/out-*.txt 2>/dev/null | wc -l)
  "$BIN" agent start nsprobe --cwd "$T/proj" --socket "$N/n.sock" > "$T/start.log" 2>&1 || { bad "agent start" "$(cat "$T/start.log")"; return 1; }
  for _ in $(seq 150); do
    [ "$(ls "$T/proj"/out-*.txt 2>/dev/null | wc -l)" -gt "$before" ] && { ls -t "$T/proj"/out-*.txt | head -1; return 0; }
    sleep 0.1
  done
  bad "probe output" "none within 15 s; node log: $(tail -5 "$N/node.log")"; return 1
}

# Phase 1: confined, no terminal grant.
printf 'sandbox = worktree\n' > "$N/data/policy"
start_node || exit 1
grep -q "agents' own namespaces: yes" "$N/node.log" && ns=yes || ns=no
echo "INFO node says: $(grep -o "agents' own namespaces: [a-z_]*" "$N/node.log" | head -1)"
A=$(run_probe) || exit 1
B=$(run_probe) || exit 1
made_a=$(sed -n 's/^MADE=//p' "$A")
[ -n "$made_a" ] || bad "A made no /dev/shm object" "$(cat "$A")"
if [ "$EXPECT" = expect-yes ]; then
  [ "$ns" = yes ] && ok "the node gives confined agents namespaces" || bad "namespaces" "the node said no"
  grep -q "^SHM=\[\]" "$A" && ok "A's /dev/shm starts empty" || bad "A's /dev/shm" "$(grep SHM "$A")"
  grep -q "$made_a" "$B" && bad "B sees A's object" "$(grep SHM "$B")" || ok "B does not see A's /dev/shm object"
  [ -e "/dev/shm/$made_a" ] && bad "the machine sees A's object" "/dev/shm/$made_a" || ok "the machine does not see it"
  grep -q "CapEff:.0000000000000000" "$A" && grep -q "CapPrm:.0000000000000000" "$A" && ok "no capability" || bad "capabilities" "$(grep Cap "$A")"
  grep -q "NoNewPrivs:.1" "$A" && ok "no_new_privs" || bad "no_new_privs" "$(grep NoNew "$A")"
  grep -q MOUNT-REFUSED "$A" && ok "mount refused" || bad "mount" "$(grep MOUNT "$A")"
  grep -q "TTY-RC=0" "$A" && ok "tty named without a terminal grant" || bad "tty" "$(grep -A1 -B1 TTY "$A")"
else
  [ "$ns" = no ] && ok "fallback: the node says no namespaces" || bad "fallback" "the node said yes"
  [ -e "/dev/shm/$made_a" ] && ok "fallback: the machine's /dev/shm, as before" || bad "fallback shm" "A's object not on the machine"
fi
rm -f /dev/shm/e2e-* 2>/dev/null
"$BIN" doctor --data "$N/data" --socket "$N/n.sock" > "$T/doctor.txt" 2>&1
if [ "$EXPECT" = expect-yes ]; then
  grep -q "gets a /dev/shm of its own" "$T/doctor.txt" && ok "doctor: confined-namespaces" || bad "doctor" "$(grep -i -E 'namespace|shm' "$T/doctor.txt")"
fi
stop_node

# Phase 2: with a terminal grant (a terminal space of its own), a pty of the machine's held open meanwhile.
python3 -c 'import os,sys,time; m,s=os.openpty(); print(os.ttyname(s), flush=True); time.sleep(60)' > "$T/other" &
HOLD=$!
for _ in $(seq 50); do [ -s "$T/other" ] && break; sleep 0.1; done
export E2E_OTHER; E2E_OTHER=$(cat "$T/other")
printf 'sandbox = worktree\nsandbox.write = /dev/pts\n' > "$N/data/policy"
start_node || exit 1
C=$(run_probe) || exit 1
kill $HOLD 2>/dev/null
if [ "$EXPECT" = expect-yes ]; then
  grep -q "TTY-RC=0" "$C" && ok "tty named with a terminal space of its own (F2423)" || bad "tty with terminals" "$(grep -B1 TTY "$C")"
  # t-4050: its devpts is on /dev/pts and holds only its own terminal (made there) and its ptmx.
  grep -q "^SHM=\[\]" "$C" && grep -q "^PTS=\[0 ptmx \]" "$C" && ok "its devpts on /dev/pts, its own terminal in it" \
    || bad "private devpts" "$(grep -E 'SHM|PTS' "$C")"
  grep -q OTHER-REFUSED "$C" && ok "another terminal of the machine refused ($E2E_OTHER)" || bad "other pty" "$(grep OTHER "$C")"
  grep -q NEW-TTY "$C" && ok "a new terminal made" || bad "new pty" "$(tail -3 "$C")"
  # t-10805: since t-4050 the name glibc gives points into its own devpts, which it may open (F2423's residual is gone).
  grep -q "^BYNAME-TTY /dev/pts/[0-9]* True" "$C" && ok "a new terminal opened by its name, in its own devpts" \
    || bad "new pty by name" "$(grep -E 'BYNAME|Error' "$C" | tail -1)"
else
  grep -q DONE "$C" && ok "fallback: an agent with a terminal grant starts" || bad "fallback terminals" "$(cat "$C")"
fi
stop_node
echo "RESULT fails=$fails"
exit $((fails > 0))

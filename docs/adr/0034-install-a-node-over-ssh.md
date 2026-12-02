# 0034. Installing and enrolling a node on an SSH machine from the hub
Status: Accepted
Date: 2026-11-08
Accepted: 2026-11-09 (maintainer's explicit approval in chat: "her şeyi onaylıyorum", answering the list of Proposed ADRs 0040 and 0034)

## Context
ADR-0032 lets the hub reach a machine it can only `ssh` to, but the owner still has to log in there, get the `agora` binary,
copy the hub's CA, run `agora node enroll` and keep `agora node run` alive. For "one window for every machine" that first
step is the longest one. It is also the riskiest to automate: the hub would put code on a machine and enroll an identity there.

## Decision
One command, run by the owner at the hub: `agora hub ssh install NAME`. It does only what the owner could type by hand, in
these steps, and prints each one before it runs:
1. **Check.** `ssh` (same fixed options as ADR-0032, host key already known) runs `uname -sm`. For signed manifest releases, step 2
   checks any existing binary. For earlier or explicitly unsigned releases, a working binary of the same version in `~/.local/bin`
   skips step 2.
2. **Binary.** Only from a release asset: the hub tells the machine to download the matching release archive for its OS and
   architecture from the project's release URL and verify the SHA-256 and signature published with the release (ADR-0019)
   before putting it in `~/.local/bin`. The hub never uploads its own binary and never runs a script fetched from anywhere
   else. With no release (a source build) the command stops here and says to install it by hand.
3. **Enroll.** The hub makes a one-time enrollment code and the machine runs `agora node enroll --hub wss://localhost:<port>
   --ca - --code <code> --id NAME` through the ADR-0032 tunnel, with the hub's CA (public) given on stdin. The code travels over
   the SSH channel, is valid 10 minutes, single use, and is not written to any file.
   2026-12-01 (t-581 F3): the code and the CA travel on the remote command's stdin, never on its command line (the process list
   is readable by every local user).
4. **Run.** The node is started as a user service (`systemd --user` on Linux, a `launchd` agent on macOS) so it survives logouts
   and reboots; with neither, it prints the command to run under `tmux` instead of guessing.
Everything on the machine stays in the user's home; nothing needs root. A step that fails stops the command with the step's
name and the remote error; nothing is rolled back silently, and the output says what was already done.

## Security
- The hub cannot widen node policy (ADR-0020) and this does not change that: the new node starts with the default policy and
  an empty `trusted-devices`, so approvals still need the machine's owner to trust a device on that machine.
- The code, CA and binary checks are the same trust as typing the commands: the trust root is the SSH host key the owner already
  accepted plus the release signature.
- The command is explicit and interactive (it shows the remote machine, the version and the steps and asks once); it is never run
  by the hub on its own, and no web action triggers it.

## Consequences
- No protocol or schema change. New: the `hub ssh install` command, a small remote-command runner in `agora-hub::ssh`, the unit
  files, tests against a fake `ssh` that records the commands it was asked to run.
- Needs signed release assets (ADR-0019) to exist; until then step 2 stops with a message.

## Alternatives considered
- Upload the hub's own binary over `scp`: different OS or architecture is the common case, and it makes the hub a code distributor.
- A curl-pipe-shell install script: the thing release signing exists to avoid.
- Leave installation manual: still supported and documented; this only removes the typing.

## Implementation notes (2026-11-09)
- The remote machine checks signatures with `ssh-keygen -Y verify` under the `agora-release` principal.
  The release workflow publishes `agora-<target>`, `.sha256` and, when the `RELEASE_SIGNING_KEY` secret exists, `.sig`.
- Release URL: `--release-url`, or `<hub dir>/release-url`, or the project's GitHub releases. A source build has no release; point it at your own.

## Signed manifest (ADR-0019 Amendment A, t-746)

The installer uses the built-in release key shared with `agora update`. The owner's `<hub dir>/release-key` file, in
`allowed_signers` format, takes precedence. An unreadable key file stops the command.

From 0.3.50 the remote machine fetches the manifest and verifies its signature in the `agora-release-manifest` namespace. The CLI reads
that manifest with the same strict reader as `agora update` and selects the requested version, channel and OS/architecture entry.
For a signed manifest, the installer checks the size and SHA-256 of any existing executable at `~/.local/bin/agora` before running it.
A match skips the binary download. A mismatch triggers the normal verified download. The executable's version check runs after its
bytes match the manifest entry. A missing manifest stops the install, even when the binary is already present.
The remote account is the trust boundary because a process running as that user could replace the file between the path-based
check and execution.

With no pin, explicit `--unsigned` keeps the version-based reuse check. A download still requires the manifest and checks its metadata
and the binary. Earlier releases keep the version-based reuse check and verify downloaded binaries with the companion checksum and
signature.

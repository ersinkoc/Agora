# Evidence audit: install.sh and install.ps1 (2026-12-08)

agent-113, at agent-191's request: an independent audit of the release install path, a supply-chain path. Only defects with a runnable
proof against a cited contract count. Scope: download, the checksum and signature checks, the manifest check, the version check and the
replace step of `install.sh` and `install.ps1` on origin/main `9af9456ac`; then agent-202's `--desktop` / `-Desktop` additions (t-4516),
read uncommitted in the shared folder. Contracts: the scripts' headers, ADR-0019 Amendment A, ADR-0048 Amendments F and G, the threat
model. Evidence (proofs, verifier, ledger) is kept in agent-113's export `.temp_files/` on blackview; the regression test is in
`scripts/test-install.sh`.

## Result

| ID | Type | Severity | Finding | State |
| --- | --- | --- | --- | --- |
| F2461 | input handling | Medium | `install.sh --dir bin` (or `AGORA_INSTALL_DIR=bin`) writes the relative `bin` into the shell's startup file as a PATH entry | fixed, regression test |
| F2462 | input handling | Medium | `install.ps1 -Dir bin` (or `AGORA_INSTALL_DIR=bin`) puts the relative `bin` on PATH (the session's, and the registry user PATH without `-NoModifyPath`) | fixed; proved on WHITE |
| F2463 | ownership | Medium | `install.ps1` takes an agora.exe on PATH as "in your profile" by a bare `StartsWith($env:USERPROFILE)`, so it installs over another user's copy (C:\Users\bobby\… for C:\Users\bob) | fixed; proved on WHITE |

The checks that guard the supply chain hold. Nothing is written before the checksum and the release-key signature pass, and from 0.3.50
before the signed manifest names the version and the program's exact size and SHA-256. A signature is checked under its own namespace
(`file`, `agora-release-manifest`). `--unsigned` takes effect only without an ssh-keygen that checks signatures. The newest release
older than the copy it replaces is installed only when named. The test harness's cases (`scripts/test-install.sh`) cover each of these.

## F2461: a relative `--dir` becomes a relative PATH entry

- **Contract.** install.sh's header: "adds the folder to PATH in your shell's startup file when it is missing"; `--dir DIR` installs
  into DIR.
- **What happened.** The folder was used as given. With `--dir bin`, run from `~/work`, the program went to `~/work/bin`, and the startup
  file got `case ":$PATH:" in *":bin:"*) ;; *) export PATH="bin:$PATH" ;; esac`.
- **Why it matters.**
  - A relative PATH entry names another folder in every working directory: from anywhere else `agora` was not found.
  - In any directory that holds a `bin/`, that folder is searched before the system's, an uncontrolled search path.
- **Proof.** Before the fix, two runs: CONTROL OK (an absolute `--dir` resolves), then `ACTUAL: not found` from another directory and
  PROBLEM CONFIRMED.
- **Fix.** Right after the options are read, a relative `--dir` / `AGORA_INSTALL_DIR` becomes `$(pwd)/DIR`.
- **Verifier.** Three runs, FIX VERIFIED: `bin`, `./bin`, `../x`, an absolute folder kept as given, and `AGORA_INSTALL_DIR=bin`.
- **Regression test.** The new case "a relative --dir is written into PATH as the folder it names" in `scripts/test-install.sh` failed on
  the old script and passes now. It uses the harness's fake release host and throw-away key.

## F2462 and F2463: install.ps1 (proved on WHITE by white/agent-85)

blackview has no PowerShell, so agent-85 ran the proofs on WHITE. They used main's install.ps1 with the real 0.3.62 download (its
checksum and signature passed), in scratch folders with `-NoModifyPath -NoService` and a scratch HOME and AGORA_HOME. No registry PATH
was touched.

### F2462: a relative `-Dir` goes on PATH relative

- **Contract.** As F2461: the header's "adds the folder to your user PATH when it is missing" names the folder installed into.
- **Proof.**
  - Run from `s1\w` with `-Dir bin`, the script printed "Installed bin\agora.exe", and `($env:Path -split ';')[0]` was `bin`.
  - A copy of whoami.exe was planted as `s1\elsewhere\bin\agora.exe`. Then, in `elsewhere`, cmd's `where agora` found the planted
    program and `agora` printed the user's name. In Windows PowerShell 5.1, `(Get-Command agora).Source` was `bin\agora.exe`.
  - So any cmd or 5.1 child of that session runs whatever `bin\agora.exe` sits under its current folder.
  - Without `-NoModifyPath` the same relative entry goes into the registry user PATH (the script's `$parts + $Dir`), so every later
    session gets it. This was not run, because it is a real PATH change.
- **Fix.** A relative `-Dir` is resolved against PowerShell's own location (`GetUnresolvedProviderPathFromPSPath`), which can differ from
  .NET's current directory.

### F2463: "in your profile" by a bare prefix

- **Contract.** The header: "over the agora.exe already on PATH, when that one is in your profile".
- **Proof.**
  - The setup: `USERPROFILE=s2\bob`, `LOCALAPPDATA=s2\local`, and an agora.exe in `s2\bobby\bin` first on PATH, with no `-Dir`.
  - The script installed `…\s2\bobby\bin\agora.exe` and renamed the copy there aside (`agora.exe.old-…`). `local\Programs` stayed
    empty.
- **Fix.** The prefix is the profile folder plus a separator (`USERPROFILE.TrimEnd('\') + '\'`).

### Verification

The patched script was run on WHITE under pwsh 7.7.0 and Windows PowerShell 5.1, with the same results in both shells. All 8 cases
passed. Each case had its own scratch tree with the real 0.3.62 download, and a planted `elsewhere\bin\agora.exe` in every case.

- **F2462:**
  - `-Dir bin`, `-Dir .\bin` and `AGORA_INSTALL_DIR=bin`, run from `w`, install into `w\bin`. The first PATH entry is that absolute
    folder, and `where agora` from `elsewhere` finds the installed copy, never the planted one.
  - `-Dir ..\x` installs into the sibling `x`.
  - An absolute `-Dir` is kept as given.
- **F2463:**
  - With USERPROFILE `bob` and an agora.exe in `bobby\bin` first on PATH, the program goes to `%LOCALAPPDATA%\Programs\agora`.
    `bobby\bin` is untouched, and the script notes the other copy.
  - USERPROFILE ending in `\` gives the same result.
  - A copy inside the profile (`bob\bin`) is still updated in place, as before.
- **Seen, not changed:** "… is not on PATH: add it" looks only at the registry user PATH, so it is printed even when the folder is first
  on the session's PATH. Minor; it was the same before the patch.

## Not reproduced (dropped)

- **An old OpenSSH taken for one that verifies.** OpenSSH portable says "unknown option -- Y", which the probe's `option -- Y` matches.
- **The manifest's version matched as a prefix** (0.3.5 against 0.3.50): the searched string ends with its closing quote.
- **`latest` redirected to an older signed release on a new machine:** installs that release. No contract covers it: the guard is against
  replacing a newer copy, and a signed manifest cannot say that it is the newest.
- **The downloaded program run for its version** (before 0.3.50, or with `--unsigned`): documented in the header, and ADR-0019 A keeps
  the `--version` check.
- **The staging file `.agora.new.<pid>` in a folder others may write:** whoever can write there can replace `agora` anyway.
- **A differing pinned key in `<AGORA_HOME>/release-key`:** left as is with a note, as ADR-0019 A.2 lets it override.
- **The PATH line's quoting:** only `[A-Za-z0-9 ._/+@%,~-]` is written; everything else gets "add it yourself".
- **install.ps1, three cases:**
  - Start-Process's exit code: `$null -ne 0` fails closed.
  - The version pattern's `$` before a trailing newline: the URL then fails.
  - Cleaning a running copy's `.old-*`: SilentlyContinue, and the running copy stays.

## The `--desktop` / `-Desktop` additions (t-4516)

Read as agent-202's diff before its push (install.sh +127, install.ps1 +80, test-install.sh +136; on main as 95cb737b8).

- The app's `.sha256` and its release-key `.sig` are checked before anything changes, as Amendment G asks.
  - On macOS the app in the read-only image must also say it is the version (`CFBundleShortVersionString`).
  - On Windows the setup's ProductVersion must match.
- A running app is left alone, and root or administrator is refused.
- No confirmed defect.
- **One note, not a defect.** On Linux the AppImage keeps the release's own name and carries no version the script can read. So an older
  signed AppImage served under a newer tag would install. Amendment G asks only for the checksum and the signature, and the script's
  comment says this. A manifest entry for the desktop packages (a release workflow change) would close it, if it is wanted.

## Validation

- **Proof and verifier:**
  - `sh .temp_files/prove_F2461_relative_dir_path.sh`: exit 1 twice before the fix, exit 0 (PROBLEM NOT REPRODUCED) after.
  - `sh .temp_files/verify_F2461_relative_dir_path.sh`: FIX VERIFIED three times.
- **`sh scripts/test-install.sh`:** `test-install: all passed`. With the new case on the old script: `1 failed`.
- **Syntax and lint:**
  - `sh -n install.sh scripts/test-install.sh`: ok.
  - `shellcheck -s sh install.sh scripts/test-install.sh scripts/check-release-install.sh`: exit 0, which is local-ci's step.
- **install.ps1** (no PowerShell on blackview): the proofs and the patched run on WHITE, by white/agent-85, above.
- **Not run:**
  - `scripts/check-release-install.sh`: it downloads a real release.

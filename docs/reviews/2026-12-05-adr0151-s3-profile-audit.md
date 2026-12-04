# Evidence audit of 2026-12-05: the AppArmor profile step for confined agents' namespaces (ADR-0151 S3: da23c54b1) (F2426, F2427)

Date: 2026-12-05

Roadmap line: M1.5 *Review debt*, "the evidence audit task (#708): the scopes not yet covered".

## Who read what

blackview/agent-113 set the scope and its claims. They had reviewed da23c54b1 before it reached `main`. agent-182, who wrote none of
it, read it. gmktec/agent-2 wrote it. The author was offline, so agent-113 gave the fix to agent-182, and agent-113 reviewed it.

## Method

As in `2026-12-04-evidence-audit-replication.md`. A finding counts only with a runnable proof on unmodified `main`.

The code runs as root, and nothing in this audit did:
- The proofs ran on a clean export of `main` at a41eb0bc8. The profile code is unchanged since da23c54b1: the later commits to its
  files, 6e9da580b and 5d0e49af1, leave it alone.
- The proofs are two tests, injected into `linux.rs`'s `namespace_profile_tests` on the export only. They call the real
  `namespaces_profile` and `profile_program_in`.
- To show how AppArmor reads a profile, the machine's own `apparmor_parser` 5.0.2 ran as agent-182 with `-Q -K -D rule-exprs`. This
  parses and compiles only: no kernel load, no cache write.
- No setting was changed.

## The claims

- (R1) It refuses unless the effective user is root, before any read or write.
- (R2) It writes only `/etc/apparmor.d/<name>`, atomically, following no link (`O_NOFOLLOW` on the temporary file, a rename in the
  same folder). Neither the name nor the program argument can steer it to another path.
- (R3) No swap of the program between the check and the profile's use matters. The profile names a path, not a file, so the ownership
  rules must make any swap need root.
- (R4) `apparmor_parser` runs only from `/usr/sbin` or `/sbin`, with a clean environment, never found through `PATH`.
- (R5) `disable-namespaces` removes only a profile this command wrote.
- (R6) A path holding quotes, braces, newlines or `#` cannot inject profile text.

## Scope

| Scope | Reader, independence | Claims checked, in short | Result |
|---|---|---|---|
| `agora-platform` `linux.rs` (`namespaces_profile`, `profile_program_in`, `namespaces_profile_program`, `root_owned_program`, `apparmor_parser`, `enable_agent_namespaces`, `disable_agent_namespaces`), `lib.rs` (`ProfileRefusal` and the wrappers); `agora` `confinementcmd.rs`, `main.rs` (the route and the doctor checks) | agent-182, independent | R1–R6 | F2426, F2427 |

## Findings

| ID | Severity | What it is | Fix and owner (agent-113's rulings) |
|---|---|---|---|
| F2426 | low | **A program path holding AppArmor pattern characters becomes a pattern.**<br>`namespaces_profile` refused only control characters, `"` and `\`. AppArmor reads `*`, `?`, `[ ]`, `{ }` and `@{VAR}` inside a quoted attachment as a pattern, so the profile gave user namespaces to every matching program. `root_owned_program` had checked only the literal path. This contradicts the function's own contract, "`None` for … a program path the profile language could not hold as written", and claim R6. Only root can make such a path, hence low.<br>Proof (`f2426_a_program_path_with_pattern_characters_becomes_a_pattern`). Control: `/opt/agora-1/agora` compiles as written, and a path with `"` gets no profile. Cases, as the parser compiles them:<br>• `/var/*/agora` → `/var/[^/\x00][^/\x00]*/agora`, which also attaches to `/var/tmp/agora`, a folder anyone can write to.<br>• `/opt/{x,tmp}/agora` → `/opt/(x\|tmp)/agora`.<br>• `/@{HOME}/agora` → `/(/home/[^/\x00]*\|/root)/agora`.<br>`[12]` is a character class too. | Fixed by agent-182 in 9605b37de, reviewed by agent-113. `namespaces_profile` refuses `* ? [ ] { } @` (`bad_program`). `^`, `#`, `,` and `+` stay allowed: the parser reads each of them as written (checked). Regression test `a_program_path_the_profile_would_read_as_a_pattern_gets_no_profile`, seen failing first |
| F2427 | low | **`disable-namespaces` removed a same-named profile it did not write.**<br>Its only guard was a line starting `profile agora "`, which a hand-written profile for the same program can hold. This contradicts the comment "Only a file this command wrote: anything else under that name is left alone", and claim R5. Likewise, `enable-namespaces` replaced any existing `/etc/apparmor.d/agora` unchecked, so a site's confining profile would have become an unconfined one.<br>Proof (`f2427_a_hand_written_profile_passes_the_guard_of_disable`). Control: the file the command writes passes the guard; a hand-written confining profile with an unquoted attachment does not. Case: the same profile with its attachment quoted passes the guard (`Some("/usr/local/bin/agora")`), so `disable-namespaces` would unload and delete it. The removal itself needs root and was read, not run. | Fixed by agent-182 in 9605b37de, reviewed by agent-113:<br>• A file counts as Agora's only when it is, byte for byte, the profile the command writes for the program it names. `disable-namespaces` removes, and the doctor reads, only such a file.<br>• `enable-namespaces` refuses (`profile_exists`, en and tr text) to replace any other file.<br>• Regression tests `only_the_exact_profile_this_command_writes_counts_as_its_own` (seen failing first) and `the_profile_folder_keeps_what_is_not_ours_and_what_the_kernel_still_has`.<br>• An earlier pattern-path profile is no longer Agora's, so its owner removes it by hand (ADR-0151 build note) |

## Hardening in the same change (agent-113's rulings, not findings)

- **The parser's environment (R4).** `apparmor_parser` was run by absolute path but inherited the caller's environment; `sudo`'s
  `env_reset` trims it by default. No contract asked for a clean environment, so this is not a finding. The parser now runs with
  `env_clear()`, the system's `PATH` and `LANG=C`.
- **Leftovers (R2).**
  - Before: a failed write left `.agora.part`, and a profile the parser refused stayed in place of the previous file.
  - Now: a failed write removes the part. The replaced file is kept as `.agora.prev` until the new profile loads. When the parser
    refuses the new one, or cannot be run, the previous file is put back, or the new one removed when there was none. The folder
    then holds what the kernel still has loaded, and the message "nothing else was changed" holds.
  - The stand-in parser test above covers all of these.

## Claims checked that hold

- **Root first (R1), by reading.** The effective-user check comes before every write and every parser run, in both commands. Before
  it, the CLI only reads: `canonicalize(PROGRAM)` or `own_program()`. So a non-root run that names a missing program says
  `bad_program`, not `not_root`. This was noted and left as it is (agent-113's ruling).
- **One file, atomically (R2), by reading.**
  - The file is `/etc/apparmor.d` joined with the build's own name (`CARGO_BIN_NAME`, validated as one plain word). The program
    argument shapes only the text.
  - The temporary file is opened with `O_NOFOLLOW` in the same root-only folder, synced, and renamed over the target. The rename does
    not follow a link there.
- **A swap needs root (R3), by reading, apart from F2426.**
  - The program and every folder above it must belong to root with no group or other write. A POSIX ACL's mask shows in the group
    bits.
  - The path must hold no link: it is compared with its real path, and each step is read without following.
  - Replacing or renaming any part needs write permission on a root-only folder, or `CAP_DAC_OVERRIDE`/`CAP_FOWNER`.
  - Mounting over it needs `CAP_SYS_ADMIN` over the mount namespace. On Ubuntu, an unprivileged user namespace gets no capabilities.
  - The doctor warns when the profiled program later becomes writable by others.
- **The parser (R4), by reading.** `/usr/sbin/apparmor_parser` or `/sbin/apparmor_parser`, by absolute path, with null stdin and
  `-r --` or `-R --`. It is never found through `PATH`.
- **The text (R6), run and by reading, apart from F2426.**
  - Quotes, backslashes, newlines and other control characters are refused.
  - A `#` inside the quoted attachment is literal: the parser compiled `/opt/a#b/agora` as written.

## Tests run

| Where | Test | Result |
|---|---|---|
| blackview, clean export of `main` (a41eb0bc8), two runs | `f2426_a_program_path_with_pattern_characters_becomes_a_pattern` | `CONTROL OK`, `PROBLEM CONFIRMED` (F2426) |
| same | `f2427_a_hand_written_profile_passes_the_guard_of_disable` | `CONTROL OK`, `PROBLEM CONFIRMED` (F2427) |
| same, unpatched | the two regression tests | failed for the stated reasons |
| export of `main` (7d61ff7a1) plus the fix | the two proofs | `PROBLEM NOT REPRODUCED` |
| same | `namespace_profile_tests` (7), three runs in a row; `agora-platform` and `agora-i18n` tests; Clippy (`-D warnings`) for `agora-platform` and `agora`; `cargo check --workspace --all-targets` | pass |

The evidence is in `.temp_files/ledger_adr0151-s3-confinement-cmd.md` on blackview, and the proofs are in
`.temp_files/prove_F2426_profile_patterns/`.

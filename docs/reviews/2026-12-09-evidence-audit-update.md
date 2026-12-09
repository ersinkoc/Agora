# Evidence audit: `agora update` and release verification (t-5184)

Date: 2026-12-09. Baseline: `2829f8c3f`. Roadmap: M1.5, review debt. Machine: blackview, Linux. Finding IDs F2510–F2519 were reserved;
F2510 and F2511 were used.

**Result: two fixes, both Low.**
- **F2510:** the new program's download had no size limit.
- **F2511:** the temporary folder was open under the umask for a moment.

Every other path probed held. t-5147's round ([its record](2026-12-09-evidence-audit-signed-updates.md)) had already read the
signature, the manifest, the version check, the checksum and the node's own swap. Its probes are not repeated here; this round
ran `agora update` itself, the parts t-5147 read but did not drive.

## Method

- **The real program, in a throw-away folder.** A debug `agora` built from the baseline is copied into a folder of its own, with its
  own `HOME`, `AGORA_HOME`, `TMPDIR` and `bin/`. `agora update` there replaces only that copy (`own_program`). Nothing in
  `~/.local/bin` and no running node was touched.
- **A test key and a local server.** A throw-away Ed25519 key signs each manifest under `agora-release-manifest`, in the exact form
  `release.rs` checks, and the update is run with `--release-key` naming it. Each "release" is a small script that answers `--version`
  as the version it is published as.
- **Evidence from outside.** Sizes on disk are read by another process while the update runs. System calls come from strace, which
  also holds a call when a moment has to be observed. The server counts what it handed over.
- **The proofs** are kept in the ignored `.temp_files/` on blackview: `prove_F2510_*`, `prove_F2511_*`, their `verify_*`, and
  `t5184/probe_t5184_paths.mjs`.

## Findings

### F2510: a release host could fill the temporary folder (Low to Medium)

- **The contract:** `MAX_PROGRAM_BYTES` is "the largest program an update takes", and ADR-0019 refuses one over 200 MB with
  `update.too_large`. `update.rs` already bounded the manifest and its signature, because "a hostile or broken host could send an
  endless file".
- **What happened:** the program itself was fetched with a plain `curl -o` and checked only once it was all on disk. In the
  proof, a manifest signed by the test key names a program of 1000 bytes and the host streams 300 MiB with no length. All 300 MiB
  reached the staging file before `agora update` refused it. Run twice, `PROBLEM CONFIRMED` both times. Its control, an endless
  manifest, was cut at 3 MiB.
- **The fix (`update.rs` `fetch_program`):**
  - curl is told the limit, so a body announced larger is not fetched at all;
  - the body is also copied through the limit, since a body sent with no length passes curl's own check, and curl is stopped once
    it passes;
  - the limit is the signed entry's size, never more than `MAX_PROGRAM_BYTES`, and `MAX_PROGRAM_BYTES` on the path for releases
    before 0.3.50;
  - too large is refused with the checksum message, as `update.too_large` already is.
- **The test:** `crates/agora/tests/update.rs` `a_program_larger_than_its_signed_entry_is_not_read_past_its_size`. It failed on the
  baseline (the host handed over 67108864 bytes of a 29-byte entry) and passes with the fix.
- **Not changed:** on the path before 0.3.50 (only with `--version`), the `.sha256` and `.sig` beside the program are still read
  without a bound. No proof was run for them.

### F2511: the temporary folder was open to others for a moment (Low)

- **The contract:** the staging folder is private (`create_staging_dir`, through `agora_platform::ensure_private_dir`). The program is
  written into it by name, then run to ask its version.
- **What happened:** the folder was made with `create_dir`, so its mode was 0777 less the umask. `ensure_private_dir` closed it with
  `fchmod 0700` only afterwards. Under umask 000, strace shows `mkdir(…, 0777)` and then `fchmod(…, 0700)`. With the `fchmod` held,
  another process saw the folder as 777. In that moment another user on the machine could put a link into the folder, under the
  name the download is written to. The default `TMPDIR` is the shared `/tmp`. Run twice, `PROBLEM CONFIRMED` both times.
- **Who can reach it:** only a shell whose umask is 000 (or one that leaves the folder writable to a group others share), on a
  machine with other users who watch `/tmp` and win the race.
- **The fix:** `ensure_private_dir` creates the folder 0700 (owner-only on Windows), never with the umask's mode first. A name that
  is already there is refused. If someone puts a folder or a link at the name between that check and its creation, the race fails
  closed: another user's folder fails `ensure_private_dir`'s owner check, and a link fails its `O_NOFOLLOW` open.
- **The test:** `the_staging_folder_is_made_private_by_the_call_that_makes_it`. It runs `agora update` under umask 000 and reads
  the program's own `mkdir`. It failed on the baseline (`0777`) and passes with the fix (`0700`). It needs strace. Where strace is missing or
  cannot trace, it prints `skipped: strace unavailable` and returns, and the verifier stands in for it.

## The paths probed

Each line was run twice, on the baseline and again with the fixes: `probe_t5184_paths.mjs`, 13 of 13 held each time.

| # | Path | Result |
|---|---|---|
| S1 | A good signed release | Installed; nothing left beside the program or in the temporary folder |
| S2 | The program reached through a symlink in `bin/` | The file the link names is replaced; the link stays |
| S3 | The program's folder cannot be written (as a root-owned one) | Refused; the old program unchanged; no `.new` beside it |
| S4 | A program that is not the signed entry | Refused (checksum); nothing changed |
| S5 | A manifest signed by another key | Refused (signature); nothing changed |
| S6 | A manifest with no signature, without `--unsigned` | Refused (signature); nothing changed |
| S7 | A manifest naming another version than the tag it is under | Refused (`version`); nothing changed |
| S8 | A program that says another version than its entry | Refused (it says 0.3.98); nothing changed |
| S9 | `/latest` names an older release | "Newest release"; no program or manifest fetched (its agent list is asked for, and kept only when not older than the one kept, as t-5147 read) |
| S10 | `/latest` names a tag that is not a plain version (`v0.3.99;x`) | Refused: the newest release cannot be found |
| S11 | `/latest` names a newer tag whose signed manifest is another version | Refused (`version`) |
| S12 | An older signed release named with `--version` | Installed, and the command says it is older and was asked for by name (as documented) |
| S13 | The program's download redirected to an address ending in `..%2f..%2fevil` | Written only under the staging name; nothing else written |

The card's four questions:
1. **Can an unsigned file, one signed by another key, or one whose hash does not match be installed?** No: S4 to S8.
2. **Can a valid old release come in as an "update"?** No: only when named with `--version`, and then said (S9, S11, S12).
3. **Can a crafted name or a redirect write outside the target?** No (S13). The file name is fixed by the program, and the
   manifest's names are held to `agora-<target>[.exe]`.
4. **Does a failure at any step leave the old program in place and working?** Yes (S3 to S11): every refusal comes before the
   copy, and the swap is one rename.

## Read, no finding

- **The desktop app lookup (`511b0779b`)** reads a file name or dpkg's record. It runs nothing.
- **A failed copy can leave `<program>.new` beside the program.** It is never the program itself, and the next update writes over it.
- **Two updates at once share `<program>.new`.** Two `agora update`s, or one beside the node's own update, which stages the same
  name, both write to it. Unlike the node, the command does not check `.new` again before its rename. Each copy written there is a
  verified release; this was not proven, and is recorded only.
- **Not run here:** the Windows `.old` put-back (this is a Linux machine).

## Validation

- **Proofs before the fix:** F2510 and F2511 each `PROBLEM CONFIRMED` twice. After the fix each prints `PROBLEM NOT REPRODUCED`.
- **Verifiers, 3 runs each, `FIX VERIFIED` every time:**
  - F2510: no length, an announced length, the path before 0.3.50, exactly the entry's size (installed), one byte over (refused);
  - F2511: umask 000 and 022, twice each, the folder made `0700` by its `mkdir`.
- **The tests**, on the baseline's export with the fix:
  - `cargo test -p agora --test update`: 9 passed;
  - the `update::` and `releasescmd::` unit tests: 9 passed;
  - `cargo clippy -p agora --all-targets -- -D warnings`: clean;
  - `rustfmt --check` on both files: clean.

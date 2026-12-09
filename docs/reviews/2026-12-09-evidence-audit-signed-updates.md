# Evidence audit: signed node builds, the whole-fleet update, and the window's agent install and rollback (t-5147)

2026-12-09, blackview (agent-202), on main 5aad8f919. Method: the evidence-audit round of M1.5. A finding needs a red proof
against a cited contract. Negative cases use throwaway keys only, never the release key.

**Result: no finding.** Every path below holds on the code as read. The one runnable probe (crafted archives, F514701) did not
reproduce, twice. Nothing was patched.

## Contracts read

- ADR-0019 with Amendment A: the signed manifest, the person's signed update, the supervisor's put-back, and `update.auto`.
- ADR-0142 with Amendments A and B: the signed agent list, the plan hash a person signs, going back to a kept version, and the
  first-party list.
- ADR-0020: the hub cannot widen node policy.
- docs/security/release-key.md and the threat model's rows on updates and installs.

## The questions and the paths probed

**Q1. Is another key, another namespace, or an older signed version (downgrade or replay) ever applied?** No.

| Path | What holds |
|---|---|
| `agora-node/src/release.rs` `verify_manifest`, `pinned_key` | The manifest must be signed under `agora-release-manifest` by the pinned key: `<AGORA_HOME>/release-key`, else the key built into the program. A pin file that is there but is not one key refuses; nothing falls back. Only local commands read the pin file, and nothing from the network writes it. |
| `agora-node/src/grants.rs` `node_update_action` | The person's device signs `agora-node-update-v1` over: this node, version, channel, target, manifest and binary hashes, expiry (at most 15 min ahead) and nonce. Fields are length-prefixed. The nonce is spent once, across restarts. A device limited to some projects is refused. |
| `agora-node/src/updates.rs` `Updates::start` / `begin` | Refuses: a version not newer than the running one (`update.not_newer`), another channel, another target, a release that failed here before, no supervisor, and a second update while one runs. |
| `agora-node/src/updates.rs` `choose_by_policy` (`update.auto`) | Counts only manifests that verify under the node's own pin. Takes the newest one of the node's channel that is newer than the current version and not newer than the hub's; skips releases that failed here; waits for the soak. The policy is the owner's file, never the hub's word. |
| `agora/src/update.rs` (`agora update`) | Checks in order: signature, `verify_manifest`, the exact entry, `check_program` (size and SHA-256), the program's own version. Before 0.3.50, a key file or `--unsigned` is required. An older version is installed only when typed with `--version`. |
| `agora-adapters/src/agent_install.rs` `keep_first_party` / `check_first_party` | The first-party list opens under the release key and the `agora-agent-list` namespace, unexpired and not ahead of the clock. A version older than the recorded one is refused; the record is re-read under the install lock. |
| `agora-adapters/src/agent_install.rs` `open_list` | The owner's own list is checked with the root key, expiry and the newest version seen. A state file that cannot be read refuses every list. |

**Q2. Can the hub alone make a node install, update or roll back, without the person's signed approval?** No.

| Path | What holds |
|---|---|
| `agora-node/src/uplink_client.rs` (hub command gate) | With no grant store, `AgentInstall`, `NodeUpdate` and `AgentSignIn` are refused. With one, `AgentInstall` must pass `agent_install_action`. `NodeUpdate` is checked where it runs, so the local socket is held to the same signature. A grant never stands in for either. |
| `agora-node/src/grants.rs` `agent_install_action` | Checks `agent-install-v1` over: this node, the name, the version, the plan's action hash, the nonce and the expiry (at most 10 min ahead). Nonces are spent once; limited devices are refused. |
| `agora-node/src/agent_installs.rs` `start_with` | `Approval::signed` runs before the thread starts and again under the install lock (`replan`): the plan must hash to what was signed. A downgrade, which is a rollback, needs the request to name the version itself. The `agents.install` policy is re-read at each install. |

**Q3. Can a crafted `.tar.gz` write outside its target?** No.

| Path | What holds |
|---|---|
| `agora-adapters/src/archive.rs` `walk` | The whole archive is refused when any entry names an absolute path, a `..` or a prefix, or holds a link whose target leaves the archive. A duplicate of the named program is refused too. Only the one named entry is written, into an open file the caller made, never by its archive name, and only when it is a regular file. Caps: 100,000 entries, 4 × 200 MB inflated, and the program's own maximum size. |
| Probe F514701 (`cargo test -p agora-adapters --test evidence_f514701_archive -- --nocapture`, a temporary test in the audit export) | Routes the reader's own tests do not build, all refused: PAX `path=../escape`, PAX `path=/etc/escape`, PAX `linkpath=/etc/passwd` on a symlink, PAX `linkpath=../../out` on a hard link, a GNU long name `../escape`, a GNU long link `/etc/passwd`, and the program as a character device (`archive_not_a_file`). Run twice: CONTROL OK, PROBLEM NOT REPRODUCED. |
| `agora-adapters/src/agent_packages.rs` `command`, `download` | The program's path in the archive is relative, with no `..` and no drive, and is never a shell. The signature key name is a plain name, so `agent-keys/<key>.pub` cannot leave its folder. |

**Q4. Is a failed or interrupted swap always put back, and are agents kept?** Yes.

| Path | What holds |
|---|---|
| `agora-node/src/updates.rs` `Swap::apply` | Steps: the staged copy is written to `<program>.new` and synced; the program is copied to `.previous`; the hand-off is written; `.new` is checked against the signed entry again; then one rename. On failure `.new` and the hand-off are removed, and the running program is not touched. |
| `agora/src/supervise.rs` `NodeUpdater` and `run` | A node that ends with code 75 is restarted on the new program. If it does not write `node.version` within `update_wait`, it is ended, `.previous` is renamed back, and the pair is recorded in `update-failed`. A stop during that check is finished by the next supervisor (`keep_unchecked` / `unchecked`), and only while the program still hashes to that release with `.previous` beside it. Agents run under their holders and outlive the node (KillMode=process); the e2e rehearsal (`scripts/e2e-node-update.mjs`, case b) checks this. |
| `agora_platform::replace_executable` | Unix: one `rename`, atomic. Windows: the old program is moved aside to `.old` (or `.old-<pid>-<n>`) and moved back if the second rename fails. |
| `agora-adapters/src/agent_install.rs` `install_replanned` (agent switch) | The new version is verified before anything live changes. The launcher, `exe` and `current` are switched; on any failure they are put back exactly. A put-back that cannot be completed says `rollback_incomplete`. A kept folder is never removed. |

**Q5. Are checksums checked against the signed manifest or list, never a neighbouring file?** Yes.

| Path | What holds |
|---|---|
| `agora-node/src/updates.rs` `fetch_release` | The manifest bytes must hash to the `manifest_sha256` the person signed. That manifest must verify under the pin. Its entry's SHA-256 must equal the signed `binary_sha256`. The hub's size and hash must match the entry. After receiving, `check_program` checks the file. On any refusal the file is removed. |
| `agora/src/update.rs` `fetch_with_manifest` | The program is checked against the verified manifest's entry. No `.sha256` file beside it is read. |
| `agora-adapters/src/agent_install.rs` `stage_download` | Steps: the download's SHA-256 must equal the signed list's entry; then the publisher's detached signature is checked (`ssh-keygen -Y verify -n file -I agora-agent`); only then is the program extracted. The copy is hashed again (`checksum_mismatch`, `copy`). Going back to a kept version re-reads the program's hash against the folder's `ORIGIN` record, under the lock and again after `verify` runs. |
| `agora-hub/src/releases.rs`, `agora/src/releasescmd.rs` | `agora hub releases add` verifies each release under the hub's pinned key (`--release-key`, else `<hub dir>/release-key`, else the built-in one) before keeping it. Kept files are opened with no link followed at any level. The node still believes none of this (see `fetch_release`). |

## Observations (no finding)

- `NodeUpdater::handed_over` reads the hand-off with `Handoff::read`, a plain read. `put_back` then renames the hand-off's
  `previous` path over the program, without the `beside(program, ".previous")` check that `unchecked()` applies. The file is in
  `<AGORA_HOME>/run`, written owner-only by the node right before it exits with code 75. Anyone who can write it can also
  replace the program itself, so no boundary is crossed. Recorded, not changed.
- When going back to a kept version, `verify` runs the kept program before its hash is read the second time. Between the
  re-plan under the lock and `verify`, only the same user can change that folder (a folder others can write is not offered,
  `a_kept_folder_or_program_others_can_write_is_not_offered`).

## Boundaries

- blackview is Linux. Windows forms of link targets (`C:/…`, `\\server\share`) were not run. On Linux, `C:/…` is a relative name
  and is accepted; the reader never writes a link either way.
- The supervisor's put-back and the fleet rehearsal were read, not run, in this round. They are covered by `supervise.rs` tests and
  by `scripts/e2e-node-update.mjs` (cases a, b and c).

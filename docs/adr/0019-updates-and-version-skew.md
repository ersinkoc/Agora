# 0019. Updates and version skew
Status: Accepted; Amendment B Accepted 2026-12-08 (option (a), the desktop installers' own signed manifest); Amendment C Accepted 2026-12-09 (the maintainer's explicit message: "tüm bu adr teklifleri onaylıyorum tek tek onaylıyorum", t-5509); Amendment D Accepted 2026-12-11 (restart without an update, t-6172; the maintainer: "D ve A ikisi de kabul", both open questions as proposed)
Date: 2026-11-06
Accepted: 2026-11-07

## Context
Nodes on many machines will run different versions than the hub. Updating a node must not kill running agents.

## Decision
- The hub supports the current and previous protocol generation; nodes and clients advertise theirs.
- The hub distributes signed node binaries; nodes self-update when the user approves (or by policy).
- **Live handoff on update:** the old node process passes terminal handles (PTY master file descriptors on
  Unix via `SCM_RIGHTS`; duplicated ConPTY handles on Windows) and serialized runtime state to the new
  process, then exits. If handoff fails, the node falls back to restart with native agent resume.
- Release channels: stable and preview.

## Consequences
Version negotiation and handoff need dedicated tests; Windows handoff may ship later than Unix.

## Additions
- Node binaries are signed with the official release key, which nodes pin. The hub only distributes them and never signs;
  a compromised hub cannot push a malicious binary (consistent with ADR-0020).
- The first release ships restart with native agent resume; live handoff is added behind the same interface once tested.

## Amendment A: node updates from the hub, and a signed release manifest (Accepted 2026-12-01, t-601)

Accepted 2026-12-01: the maintainer's explicit OK on the exact text ("1. evet, 2 t-404 ü onaylıyorum"), relayed by agent-113. Being
built in the order below (t-601). Proposed 2026-12-01. Built so far: the schema (`release.proto`, `node-update-v1`, the `update.*`
codes); the signed manifest in the release workflow (`scripts/release-manifest.mjs` writes `agora-manifest.json` in the publish job,
which signs it under `agora-release-manifest`; `scripts/check-release-manifest.sh` checks both with a throw-away key); the verify path
(`sshsig` moved to `agora-protocol` behind its feature, with `ring`'s digests; `agora_node::release`: the built-in pin, the strict
manifest, the program against its entry), used by `agora update` for every release from 0.3.50 on (one without a manifest is refused). The maintainer accepted the plan (t-404, agent-86's plan on the mesh board) in the
decision batch of 2026-12-01 ("evet hepsine evet"); this is the exact text that plan asked to be approved on its own, because an update
replaces the program that enforces every other rule. Nothing here is built until it is accepted. Where the plan offered a choice, the
safer one is taken and marked **(safer choice)**.

### Decisions
1. **A signed release manifest (closes t-581 F2's rollback hole).** Every release publishes `agora-manifest.json` beside its binaries and
   signs it with the release key under its own namespace, `agora-release-manifest` (`ssh-keygen -Y sign -n agora-release-manifest`), so a
   manifest signature can never pass for a file signature (namespace `file`) or the other way round. Its content, exactly:
   `{"format": 1, "version": "X.Y.Z[-preview.N]", "channel": "stable" | "preview", "published_ms": N,
   "targets": [{"target": "<triple>", "file": "agora-<triple>[.exe]", "size": N, "sha256": "<64 hex>"}]}`, keys in this order, no other
   key (a reader refuses an unknown one). A node or `agora update` accepts a binary only when the manifest's signature verifies under the
   pinned key, its `version` is what it was fetched as, its `channel` is the one the node follows, and the binary's size and SHA-256 are
   the manifest's for this machine's target. The `--version` check of t-581 F2 stays as a second check. The release workflow writes and
   signs the manifest in its Sign step; a release without a signed manifest is refused by the hub path and, after one release that ships
   both, by `agora update` too.
2. **The pinned key (Q1).** The binary carries `docs/security/release-key.pub` as its built-in pin; `<AGORA_HOME>/release-key` (or
   `--release-key`) still overrides it. Key rotation: a release may publish `agora-release-key-next.pub` signed by the current key under
   namespace `agora-release-key`; a node takes it as its pin only after verifying that signature, keeps the old key beside it for one
   release, and says so in its log and `agora doctor`. Rotation is built after the update path, not before it.
3. **Where the hub gets releases (Q2).** Only by its owner's command on the hub's machine: `agora hub releases add VERSION [--channel
   preview]` downloads the manifest, its signature and every listed binary from the release URL, checks them as a node would, and stores
   them; `agora hub releases list | remove VERSION`. The hub never fetches on its own **(safer choice)** (Amendment C, C1, lets it read
   a newer release's manifest and signature on its own; programs still come only by the owner's command). Storage:
   `<hub>/releases/<version>/{agora-manifest.json, agora-manifest.json.sig, <file>, ...}`, the newest 3 per channel kept (Q5). The hub's
   check is only a fast failure; every node checks again with its own pin.
4. **An update is always the machine's decision (Q3).** A node applies a release only with one of:
   - a decision signed by a device the node trusts **and that is not limited to some projects** (a limited device cannot replace the
     program that enforces its limits), over `node-update-v1` (below), single use: its nonce is kept on disk until it expires; or
   - the owner's local policy in the node's policy file, which the hub cannot change: `update.auto = off | stable | preview`, default
     `off`; an unreadable policy file counts as `off`.
   Never through a standing grant (ADR-0119) and never unsigned from the hub path (`--unsigned` stays a person-typed local option).
5. **Applying (the plan's step 1).** One function verifies and applies for both `agora update` and the hub path: the manifest and its
   signature, the binary against the manifest, the version newer than the running one (an older or equal one is refused, also when
   asked by name through the hub: a downgrade stays the local `agora update --version`), the new build's holder-link version able to take
   the running holder up (else refused: agents would be stranded), and a supervisor new enough to restart it (else
   `update.supervisor_too_old` until the person restarts its service once). Apply keeps the previous program as `agora.previous`,
   renames the verified file into place (never re-read after the check), and exits with the update code; the supervisor starts the new
   node, which takes up the holder and its agents (ADR-0079): the same processes, nothing resumed.
6. **Put back (Q4).** If the new node does not report its version within 60 s, the supervisor puts `agora.previous` back and starts it.
   A release that failed is recorded in `<data>/update-failed` (version and hash) and never applied again by policy or by the same
   decision.
7. **Channels (Q5).** Preview builds are tagged `vX.Y.Z-preview.N`, signed with the same key, and say `"channel": "preview"` in their
   manifest. A node follows `update.channel = stable | preview` (default `stable`) and is never offered, nor applies, the other channel.
8. **The window (the plan's step 5; built last).** "Update to X" in a machine's menu when its channel has a newer release. The whole
   fleet: one dialog lists the machines that can move (version, channel, agents running) and the hub's version; **one signed decision
   per machine (Q6, safer choice: each decision names one node)**, applied one machine at a time, the next only after the previous is
   back on the new version with its agents taken up; the first failure stops the rest and says where.
9. **The hub's own update (Q7).** Stays the owner's local `agora update` on the hub's machine, first; the window never offers a node a
   version newer than the hub's own **(safer choice)**, so nodes never run ahead of the hub (version skew, above). On the hub's machine
   the node and the hub share one program: a node update there changes the hub's next start too, and the window says so.
10. **Code.** `crates/agora-hub/src/sshsig.rs` moves to `agora-protocol` behind a feature `sshsig` (ring, already in the workspace;
    its SHA-256 and SHA-512 in place of `sha2`), used by the hub, the node and `agora update`, so `ssh-keygen` is no longer needed to
    verify a release. No new crate.

### What the person signs: `node-update-v1`
The UTF-8 bytes `agora-node-update-v1`, one NUL, then F(node_id) F(version) F(channel) F(target) F(manifest_sha256) F(binary_sha256)
F(expires_at_ms) F(nonce), where F(x) is the byte length of x in decimal, `:`, then x (as `agora-approval-start-v4`). `manifest_sha256`
is of the manifest file as served; `nonce` is 16 random bytes in hex; `expires_at_ms` at most 15 minutes ahead. ECDSA P-256 over
SHA-256, 64 bytes `r || s`, by the window's device key, verified on the node against its trusted devices (ADR-0020, ADR-0061). The
window shows before signing: the machine, its current and new version, the channel, the number of agents it runs and that they keep
running, and "the machine restarts its node".

### Schema (new file `schema/agora/v1/release.proto`; command and event numbers are the next free ones on `main` when it is built)
```proto
// A release as the hub keeps it (ADR-0019 Amendment A).
message ReleaseTarget { string target = 1; string file = 2; uint64 size = 3; string sha256 = 4; }
message ReleaseEntry {
  string version = 1; string channel = 2; uint64 published_ms = 3; uint64 added_ms = 4;
  repeated ReleaseTarget targets = 5;
  bytes manifest = 6;      // agora-manifest.json as published
  string manifest_sig = 7; // its armoured signature
}
// client or node -> hub: the releases the hub keeps (a node asks only for its channel).
message ReleaseList { string channel = 1; }
message ReleaseListResult { repeated ReleaseEntry releases = 1; string hub_version = 2; }
// node -> hub: one binary of a kept release, streamed on a dynamic stream of the hub link with credits (frame kinds
// RELEASE_DATA = 23, RELEASE_CREDIT = 24, RELEASE_END = 25; docs/specs/protocol.md), never as events.
message ReleaseFetch { string version = 1; string target = 2; }
message ReleaseFetchResult { uint32 stream = 1; uint64 size = 2; string sha256 = 3; }
// client -> hub -> node: apply this release now, with the person's signed decision.
message NodeUpdate {
  string version = 1; string channel = 2; string target = 3;
  string manifest_sha256 = 4; string binary_sha256 = 5;
  uint64 expires_at_ms = 6; string nonce = 7;
  string signer_device_id = 8; bytes signature = 9;
}
// node -> hub (event): how an update goes. Stages: downloading, verifying, restarting, done, refused, put_back.
message NodeUpdateProgress { string node_id = 1; string version = 2; string stage = 3; string code = 4; uint64 at_ms = 5; }
```
Capabilities: `node.update.v1` (a node that applies updates from the hub), `hub.releases.v1` (a hub that keeps releases). A peer
without them keeps today's behaviour; the window offers nothing for a node without `node.update.v1`.

### Error codes (`docs/specs/error-codes.md`, additive)
`update.needs_approval` (no valid decision and no policy allows it), `update.not_newer` (`version`, `current`), `update.signature`
(`what`: manifest, binary, decision), `update.manifest` (`field`: a manifest that does not name this version, channel or target),
`update.busy` (one update at a time), `update.too_large` (over 200 MB), `update.supervisor_too_old`, `update.holder_incompatible`,
`update.failed_before` (`version`), `update.not_available` (`version`: the hub keeps no such release), `update.channel` (`channel`:
the release is not of the node's channel).

### Threat model (rows to add when accepted)
- A compromised hub can offer only binaries named by a manifest the release key signed, cannot make any node apply one (no device's
  decision, no local policy), cannot roll a node back (manifest version and the version check), and cannot move a node to the other
  channel. Residual: it can withhold or delay releases (a freeze) and see which machines are behind.
- A stolen trusted device not limited to projects can approve an update, but only to a signed, newer release of the node's channel.
- The release key is the root of trust; its theft is outside what this contains (rotation, decision 2, needs the old key).
- The download is checked in the node's private staging folder and renamed into place without being read again.

### Build order (each step its own review)
1. The manifest in the release workflow, `sshsig` moved, the one verify-and-apply function used by `agora update` (local file first).
2. The supervisor's update exit code, the program path resolved at its start, put-back after 60 s, `update-failed`.
3. `agora hub releases add | list | remove` and the schema above with its golden fixtures; `ReleaseList`, `ReleaseFetch` and its stream.
4. `NodeUpdate` with `node-update-v1` verified on the node; `update.auto` and `update.channel` in the node policy.
5. The window: one machine, then the whole fleet.

Built (2026-12-01, t-601): steps 1 to 4. The node checks a `NodeUpdate` where it runs (the hub's and the local socket's alike), fetches
the release under its own credit into a fresh private folder, checks it against its own pin and its own copy of the entry, copies it
beside the program, keeps the previous as `<program>.previous`, renames it over the program and ends with exit code 75. `agora supervise
node` tells its node `AGORA_SUPERVISOR=update-v1` and the program it resolved at its start (`AGORA_PROGRAM`), starts it again at once on
that code, and puts the previous program back (and records the release in `<data>/update-failed`) unless the new node writes its
version in `run/node.version` within 60 s: "started on this machine" (control socket bound, ledger read), never "reached the hub"
(on macOS an ad hoc signed build may need the Local Network permission again, which `agora status` names). The program Windows moves
aside (`.old`, `.old-<pid>-<n>`) is removed when the supervisor starts. (`update.auto` was read and not used then: built in step 4 below.)
Fixed (2026-12-07, t-3969): a stop that comes while the new node has not yet said it is up keeps the check for the next supervisor
(`run/node.update.unchecked`, written private to the node's user; one that is a link, belongs to another user or is open to others is ignored, and it is removed when it is taken). Before, nothing kept it, so the release stayed in place unchecked and could crash-loop with nothing put
back. The next supervisor finishes the check on its first start, with the same 60 s and the same put-back, but only while the program
is still that release (its SHA-256) and the hand-off names `<program>.previous` as the previous program, which is there. A program put in place since then is never put back.
Fixed (2026-12-25, t-15487): from the end of a release that does not start until a node runs again, nothing ends the supervisor (a Windows
sign-in task would not start it a second time). A record in `update-failed` that cannot be written, because another program holds the
file, is said in the log and tried again every 10 s beside the node; until then the supervisor remembers the release and puts it back at
once if it is handed over again. A program that cannot be put back or started is tried again after 5 s, and a release that cannot be
started at all is put back as one that does not say it is up.

Fixed (2026-12-02, t-645): the stages a node says. While it updates: `downloading`, `restarting`, `refused` (a swap that fails leaves
the old program running and says `refused` with its code). Before the swap the node writes its own `<data>/update-pending` (`version
sha256 person|policy`, whole and durable, never through a link); the node that starts next reads it once (a small regular file, no link
followed) and says `done` when it runs that release, `put_back` when `update-failed` holds exactly that version and SHA-256, and nothing
otherwise. So a put-back is said only by a program put back that has this (updates made from the first release after 0.3.50 on); a window counts a node back
online on the new version, with no refusal or put-back said, as done, and a put-back said later still stops a whole-fleet update.

Built (2026-12-02, t-645 step 4): `update.auto`. It acts only when it equals `update.channel` and the node runs under a supervisor
that restarts into an update (one predicate, `supervised_for_updates`: `AGORA_SUPERVISOR=update-v1` and `AGORA_PROGRAM`, for the
capability, `NodeOnline` and the policy alike); otherwise it does nothing and says why. Its schedule runs on a thread of its own, started
when the policy sets it at the node's start (switched off in the file, it does nothing from its next round): `ReleaseList` a minute
after the start and every 6 h, every 5 min while the hub cannot be reached, every 30 min while it is off or does nothing. It takes the
newest release whose manifest verifies under the node's own pin, judged only by that signed manifest (version, channel,
`published_ms`, this target's entry), of the node's channel, newer than it runs and not newer than the hub's version, within the size a
node takes, that never failed there (one that did is passed over for the next), once `published_ms` is an hour old (while the newest
is younger, it waits rather than take an older one); then it waits up to 30 min at random, reads and chooses again, and applies it with
the same checks, fetch, check and swap as a signed decision (only the authorization differs; never from a command). A release is asked
for once per process (a refusal is said once; a failure to reach the hub lets it be asked again); a put-back is in `update-failed`.
Known limit: a release whose download fails its check (size or SHA-256) is remembered only for that process, so after each node restart
it is downloaded and refused once more. `update.auto` does not follow the whole-fleet order (decision 8, the hub's machine last): the
hub's own machine may update itself before the others, which is harmless, since the hub keeps running and the cap stays at its version.

Rehearsed (2026-12-02, t-645 step 5, Linux; Windows and macOS to follow): `scripts/e2e-node-update.mjs` on disposable state, with a test
release key, a bad and a good release, a hub of its own and two supervised nodes with fake agents: a put-back from the window, an
update from the window and an update by `update.auto`, each agent surviving
([the record](../reviews/2026-12-02-node-update-rehearsal.md)). The random wait before a policy update can be lowered for such a run
with `AGORA_UPDATE_AUTO_JITTER_MAX_SECS`, a rehearsal-only setting that can only shorten the wait (never raise it); the soak is never
shortened in code.
Schema (additive): `NodeOnline.update_auto` (9, `off | stable | preview`) and `update_auto_off` (10, `channel | supervisor |
unreadable`, empty when it acts or is off), kept in `NodeSnapshot` (23, 24; other words are kept as nothing); `NodeUpdateProgress.
by_policy` (6), also on the next node's `done` or `put_back` (the pending record says `policy`). The node writes `<data>/update-auto`
(its words at its start) and `<data>/update-auto-last` (the last update by policy and how it went) for `agora status`, which says
whether the node updates itself, why not, and its last update by itself; the window's machine card says the same.

Built (2026-12-02, t-645): step 5. One machine from its menu, then the whole fleet one machine at a time (decision 8), each at its own
signed decision; `NodeOnline` names the node's `release_target` and `update_channel`, kept in `NodeSnapshot`. For decision 9 the hub
marks the node of its own home: `NodeSnapshot.hub_local` (field 22), set by the hub alone and only in the owner's unscoped snapshot,
true for node X only when `<home>/link/node-id` of the hub's own home is X **and** `<home>/link/cert.pem` there is exactly one
certificate whose serial is X's newest certificate not revoked (by serial: a code or pairing enrollment keeps no certificate text).
Both files are read, without following a link, each time an owner window subscribes, and the mark is set inside the snapshot before
it is fitted to its frame (the projection stays pure). The mark rides only snapshots: once this hub process sees it change (its
first look counts when it finds a node to mark), an owner resuming from that log position or before takes a snapshot instead of a
replay. Otherwise a window keeps the mark it got with its last snapshot (a connected one, one resuming after the hub saw the change,
or one of an earlier hub process) until its next snapshot; the mark only orders the fleet update and words the dialog, it never
decides what is updated. It never comes from a node's address: `agora hub ssh` forwards a remote node to the hub over loopback, as
any TCP forward does. And never from the id alone: a join code can enroll any node id, and the newer certificate then supersedes the
old one, so the id in this home could belong to another machine by then. Every unclear case (no files, another home, a garbled id or
certificate, a renewal in flight) reads false, and the window then says what an update does on the hub's machine for any of them.

## Amendment B: the desktop installers in a signed manifest of their own (Accepted 2026-12-08, t-4541)

Status: **Accepted** 2026-12-08, option (a) (the maintainer to agent-204: "onaylıyorum"). Proposed the same day by agent-202. Built in the
order below, each step with its own review.

**Why.** Since ADR-0048 Amendment F each release ships the desktop app's installers (`agora-desktop-linux-x86_64.AppImage`,
`agora-desktop-linux-amd64.deb`, `agora-desktop-macos-arm64.dmg`, `agora-desktop-windows-x64.setup.exe`), each with its `.sha256` and a
release-key `.sig` under the namespace `file`; since Amendment G `install.sh --desktop` and `install.ps1 -Desktop` install them. A file
signature binds bytes, not a version: a release host could serve an older signed installer under a newer tag (the rollback that decision
1 closed for the program, t-832 F2260). The install scripts close it on macOS and Windows by reading the version inside the signed bytes
(the image's `Agora.app` Info.plist, the setup's ProductVersion); the Linux AppImage has no version a script can read without opening
its squashfs, so on Linux the hole stays open.

**The constraint.** `agora-manifest.json` cannot simply list the installers. Decision 1 says a reader refuses an unknown key, and every
`agora` since 0.3.50 does (`agora_node::release`, which `agora update`, `agora hub releases add` and a node's update from the hub use: `deny_unknown_fields` on
the manifest and its targets, and the bytes must be exactly the canonical form rebuilt from them). A new key would make every installed
`agora` refuse every later release.

**Options.**
- **(a) A second manifest for the installers, signed under its own namespace (recommended).** Each release from the first one that
  ships it also publishes `agora-desktop-manifest.json`, exactly
  `{"format": 1, "version": "X.Y.Z[-preview.N]", "channel": "stable" | "preview", "published_ms": N,
  "installers": [{"system": "<linux-x86_64 | linux-x86_64-deb | macos-arm64 | windows-x64>", "file": "agora-desktop-…", "size": N,
  "sha256": "<64 hex>"}]}`, keys in this order, installers sorted by `system`, no other key, one line and a line end; signed with the
  release key under the namespace `agora-desktop-manifest` (never `file` or `agora-release-manifest`, so no signature passes for
  another's). Old readers never fetch it, so nothing changes for them. The install scripts with `--desktop` / `-Desktop` verify it
  (signature, `version` equal to the release asked for, the installer's size and SHA-256 equal to its entry) before anything changes;
  from the first release that ships it on, a release without it is refused (as 0.3.50 did for the program's manifest), before it they
  keep today's checks. The version checks inside the image and the setup stay as a second check.
- **(b) The installers as more rows of `targets`.** The rows would have the same four keys, so a strict reader might accept them, but
  each reader would have to be proven to ignore a `target` that is no build triple; and decision 3's `agora hub releases add` downloads
  every listed file, so every hub would start storing the installers (an 83 MB AppImage each) as releases for nodes. It mixes what a node
  runs with what a person installs. Not recommended.
- **(c) Format 2 of `agora-manifest.json` with an `installers` key.** Every installed `agora` refuses format 2: `agora update` stops
  working for everyone until each machine is reinstalled by hand. Rejected.

**Recommendation: (a).** It closes the Linux hole, adds a second check on macOS and Windows, and changes nothing a released program
reads.

**Build order (each step its own review, after acceptance).**
1. The release workflow: `scripts/release-manifest.mjs` (or a sibling) writes `agora-desktop-manifest.json` from the installers in the
   publish job; the Sign step signs it under `agora-desktop-manifest` and leaves it out of the `file` loop, as it does the program's
   manifest; `scripts/check-release-manifest.sh` checks it with a throw-away key, including a signature under another namespace refused.
2. `install.sh --desktop` and `install.ps1 -Desktop` check it (the first release that ships it named in each script, as 0.3.50 is);
   `scripts/test-install.sh` gets the refusals (an older installer under a newer tag, a manifest of another version, a changed manifest,
   a signature under `file`) red first.
3. CI's release-install job (t-4509) checks the published desktop manifest against the installers.

Built (2026-12-08, t-4541 step 1): `scripts/desktop-manifest.mjs` writes `agora-desktop-manifest.json` in the publish job's Manifest step
from the installers it knows (systems `linux-x86_64`, `linux-x86_64-deb`, `macos-arm64`, `windows-x64`; an unknown `agora-desktop-*`
file, or none, stops the release); the Sign step signs it under `agora-desktop-manifest` and leaves it out of the `file` loop;
`scripts/check-release-manifest.sh` checks its exact bytes, the refusals, that the program's manifest still names only the programs, and
that no signature under `file` or `agora-release-manifest` passes for it, nor its for them. The first release built from this ships it.

Built (2026-12-08, t-4541 step 2): `install.sh --desktop` and `install.ps1 -Desktop` check it for every release from 0.3.63 (the first
built after step 1) whose signature they check: its signature under `agora-desktop-manifest`, its `version` equal to the release asked
for, and this system's installer entry (`system`, `file`, size and SHA-256) exactly; a release from 0.3.63 without it is refused, before
anything changes. Releases before 0.3.63 keep the checks they had. `scripts/test-install.sh` covers an older signed AppImage served under
the tag, a missing manifest, one of another version, one changed after signing and one signed under `file` or `agora-release-manifest`
(red first); `scripts/check-release-install.{sh,ps1}` expect the line that says the manifest was verified from 0.3.63.

Built (2026-12-08, t-4541 step 3): `scripts/check-release-install.sh`, which CI's release-install job runs on Linux, macOS and Windows
(Git Bash), checks the published desktop manifest from 0.3.63: its signature under `agora-desktop-manifest` against
`docs/security/release-key.pub`, its `version`, and each installer of that system exactly (system, file, size and SHA-256). Its first
real run is the first by-hand run after 0.3.63 is published; until then it was proven against a fake release host (a good manifest, one of
another version, one signed under `file`, a signed installer it does not name, none). With `--desktop` / `-Desktop` the check also
fails, saying to quit the app, when the install script left a running app as it is, so it never passes on a copy it did not install.

Built (2026-12-16, t-8836): `agora update` reads it too, for one case. An AppImage kept under the release's own name
(`agora-desktop-linux-x86_64.AppImage`) says no version, so after an update the program fetches the release's desktop manifest and its
signature, verifies it under `agora-desktop-manifest` with the pinned key (`release::verify_desktop_manifest`: exact form, `version` and
`channel`), and when the entry for `linux-x86_64` names the file's exact size and SHA-256 the app counts as that release and the note is left
out. The file is only read. Any doubt (no manifest, a release before 0.3.63, another signature, version, size or digest) keeps the "if it
is older than" note.

**Threat model (rows to add when accepted).** A release host can no longer serve an older signed installer under a newer release, on any
system, once that release ships the desktop manifest. Residual, as for the program: it can withhold a release; the release key stays
the root of trust.

## Amendment C: the hub finds releases, says so, and updates itself (Accepted 2026-12-09, t-5509)

Status: **Accepted** 2026-12-09 (the maintainer's explicit message: "tüm bu adr teklifleri onaylıyorum tek tek onaylıyorum"). Proposed
2026-12-09 by gmktec/agent-28 for agent-204, from the maintainer's request (t-5509). Decisions C0 to C4 and their schema are accepted;
C0 was built before acceptance, C1 to C4 are not built yet. The findings and the build plan are in
[the plan](../reviews/2026-12-09-one-click-updates-plan.md).

**Why.** Today the window can update machines, but it offers nothing.
- The hub keeps a release only when its owner runs `agora hub releases add` (decision 3).
- The window offers only kept releases not newer than the hub (decision 9).
- The hub updates only by `agora update` typed on its machine.
- There is no notice that a release exists.

**Decisions proposed** (each marked where it changes an Accepted decision):
- **C0 (no change to a decision).** `agora update` on a machine whose `machine.toml` runs the hub also keeps the verified release under
  `<hub>/releases/` for its nodes. This is the same check as `releases add`, by the same owner on the same machine, and the newest 3 per
  channel are kept as now.
- **C1 (changes decision 3, "the hub never fetches on its own").** The hub checks the release host:
  - every 6 h with up to 30 min of jitter, and when the owner asks;
  - it follows `releases/latest`, reads only `agora-manifest.json` and its signature, and verifies them under the hub's pin as a node
    would (namespace `agora-release-manifest`, the channel it serves);
  - a verified manifest newer than every kept release is a **known release**, kept in `<hub>/releases/known/<version>/` (manifest and
    signature only, the newest per channel);
  - programs are downloaded only on C3, or by the hub itself when the owner sets `hub.releases.fetch = auto` in the hub's config;
  - `hub.releases.check = off | on` (default `on`) turns the check off for a hub that must not reach the internet.
  - The release host learns the hub's address and when it checks; it already learns that on every `agora update`.
- **C2 (new).** `ReleaseListResult.available` (field 3, `repeated ReleaseEntry`): the known releases newer than every kept one, owner
  only as the rest of the answer.
  - The window shows the owner "Agora X is available" in Machines, and a toast once per version on each device.
  - A device of a person limited to projects sees nothing (it cannot update machines).
- **C3 (changes decision 9's "the hub's own update stays local").** One "Update everything":
  1. `ReleaseKeep { version }` (owner only, audited, no device signature; Q2 of the plan) makes the hub download and keep a known release
     with the same checks as `releases add`.
  2. The node of the hub's own home (`hub_local`) is updated by its signed `agora-node-update-v1` decision, as now. This swaps the
     program the hub shares.
  3. `HubRestart {}` (owner only, audited) makes the hub exit with the update code 75, but only when the program on disk is a release
     its node just applied (that node's `update-pending` record names it, and its SHA-256 matches). Otherwise it refuses with
     `update.hub_not_newer`.
     - `supervise hub` gets an updater: it starts the new hub at once, and puts `<program>.previous` back unless the new hub writes
       `run/hub.version` within 60 s (`update.hub_put_back`).
     - The node of that home goes back with it (Q4).
     - Windows resume as after any hub restart.
  4. Then every other machine, one at a time, as decision 8.
  - The cap (no node ahead of the hub) stays. That is why the hub goes before the nodes (Q5).
  - A hub whose own machine is not `hub_local` gets steps 1 and 4 only. The window says to run `agora update` on the hub's machine.
- **C4 (new, no schema).** The desktop app compares its version with the newest known or kept release from `ReleaseList`, and says that
  a new app is available, with a link to the release page. A verified in-app download (against `agora-desktop-manifest.json`, Amendment
  B) is a later step under its own review.

**Schema (approved 2026-12-09; additive):**
- `ReleaseListResult.available = 3`;
- `ReleaseKeep { string version = 1; }` and `ReleaseKeepResult { ReleaseEntry release = 1; }`;
- `HubRestart {}` and `HubRestartResult { string version = 1; }`;
- capabilities `hub.releases.check.v1` and `hub.restart.v1`;
- codes `update.feed_unreachable`, `update.hub_not_newer` and `update.hub_put_back`.

A window without these keeps today's behaviour.

Built (2026-12-09, t-5509 step 0, C0 only; agent-204 OK'd it before the rest was accepted 2026-12-09, since it changes no Accepted decision):
- `agora update` on a machine with a hub data folder (`--hub-dir`, else the one `machine.toml` names for its hub, as `hub-lan`, else
  `<home>/hub`) keeps the release it installed for the hub's nodes, through the same function as `agora hub releases add`
  (`releasescmd::add`), under the key that update checked it with. That downloads every program the manifest lists, not only this
  machine's: five programs of 33 to 44 MB, 185 MB for 0.3.64. The newest three of each channel are kept, so about 560 MB per channel.
  The message says how many megabytes it kept.
- It does so also when this program is already the newest release and the hub lacks it, so a hub updated before this gets it on its next
  `agora update`.
- It never keeps anything with `--unsigned`, for an older release asked for by name, for one kept already, or for `--check`.
- A release that cannot be kept is reported with the command that keeps it, and the update stays done.
- With no release kept, Machines says so, and that `agora update` on the hub's machine keeps one.
- Since 2026-12-23 (t-13973) a machine whose `machine.toml` names neither a hub nor a standby keeps none, although an earlier hub's
  folder is still there: it stored 214 MB a release that no machine would fetch. `--hub-dir` still names a folder outright, and a hub
  started by hand counts while it answers at the address in its folder. Releases already stored there stay: the folder does not say
  which ones a person added. `agora hub releases remove VERSION` removes one.

Build notes (t-5509, agent-227; agent-224 OK'd them 2026-12-10, none changes a decision above):
- **The HubRestart guard is the program's SHA-256, not `update-pending`.** C3 step 3 named the node's `update-pending` record as the
  proof of a just-applied release, but the node that starts next reads that record once and deletes it
  (`agora_node::updates::previous_outcome`), so it is gone before a window could send `HubRestart`. The hub instead hashes the program
  on disk and restarts only when it equals the SHA-256 of its own target in a kept, verified manifest newer than the hub's version
  (`update.hub_not_newer` otherwise). That checks the bytes against what the release key signed, not a node's note.
- **"When the owner asks" (C1) is the owner's `ReleaseList`**, which starts a check when the last one is older than 10 minutes: no
  message of its own, so no schema beyond the list above.
- **The hub's restart stays under the standby's 90 s.** A standby asks for votes only after 90 s without its hub
  (`agora_core::auto_takeover::HUB_SILENCE_MS`, ADR-0086 Amendment E), so the restart, including the 60 s wait and a put-back, must end
  within it; `supervise hub` bounds the put-back accordingly. Right after the restart a hub with a takeover part in force is paused until
  a majority of standbys reconnect (seconds); the window says "Agora is restarting" until it resumes.
- Schema step built (2026-12-10): the messages, field, capabilities and codes above; the hub refuses `ReleaseKeep` and `HubRestart` with
  `protocol.capability_missing` to its unscoped owner until C1 and C3. The machines go after the hub (C3), as accepted.
- **The hub's config is `<hub>/hub-policy.toml`** (agent-224, 2026-12-10), read at each check: `hub.releases.check = on | off` (default
  `on`). A file the hub cannot read whole (not a regular file of its own, over 64 KiB) or any line it does not understand turns the check
  off, and `agora doctor` says so (`hub-policy-problems`): a hub that must not reach the internet may have meant `off`.
  `hub.releases.fetch = manual | auto` (default `manual`; t-6746): with `auto` the hub keeps the release a check just made known, through the
  same keep as the owner's `ReleaseKeep` (the programs fetched and checked under the hub's pin; one release a check; a failure is logged by code, and the
  same release is tried again at a check at least six hours after, never at every check; a newer release is not held back by it); `check = off` or a line it does not understand leaves nothing automatic. Keeping a release only puts it in
  `<hub>/releases/`; nothing restarts or updates a machine without the owner's "Update everything" (C3).
- **A known release is also newer than the hub's own version** (C1 and C2). A signature binds a manifest's bytes, not that it is the
  newest: a release host could serve an older signed manifest as the latest (a replay), which on a hub that keeps no release would
  otherwise be offered. The check also refuses a version that is not a stable release's before it reaches an address or a path, and a
  manifest naming another version than the one asked for.
- **The check never runs right after a start.** The first one is due 6 h after the last (kept in `releases/known/checked-ms`), and never
  sooner than 10 minutes and a random part of 30 from the start, so a hub restarted in a loop, or started for a short test, does not ask
  the host; the owner's "Check now" counts from the last check or from the start. The six hours count the time the machine slept, and a
  check that reached no release host is tried again up to three times, 10 to 20 minutes apart (t-14148). `off` means no request at all,
  the owner's included.
- C1 and C2 built (t-5509 slice 2a, 2026-12-10): the check, `known/` and `available`. The hub offers no new capability yet:
  `hub.releases.check.v1` comes with `ReleaseKeep` (slice 2b), so a window shows `available` from then on.
- **`ReleaseKeep` (C3 step 1, slice 2b).** Only a version in `available`, never another by name; one kept already is answered as kept
  (a window that lost the answer asks again); one at a time (`update.busy`). It runs `agora hub releases add`'s own download and checks
  (the manifest fetched and verified again, every program against it), whose errors reach the answer as codes only. The answer comes
  when it is kept, within 45 minutes; the download goes on if the window leaves, and the next keep waits for it to end. A hub whose
  `hub-policy.toml` turns the check off refuses it too (`node.policy_denied`, `rule` `release_check_off`, read at each request):
  `off` means no request at all; the person keeps a release by hand with `agora hub releases add` (agent-224, 2026-12-10). An
  `agora hub releases add` and a `ReleaseKeep` of the same version at once each download into their own staging folder and rename it
  into place; the second rename fails on the folder the first put in place, which holds its manifest, so it counts as kept and its
  staging folder is removed: both answer that the version is kept. Its audit row is `sent` when it starts and finished with the
  answer, even after the window has gone: the connection's end waits for its held answers, as for a node command's.
- **C2 in the window (slice 3).** The owner of the whole hub sees "Agora X is available" with Get it (`ReleaseKeep`) and Check now
  (`ReleaseList`) in Settings › About and updates, the same line in Machines' notice area, and a toast once per version on each device
  (Later is kept on that device; none over Machines or that section, which show the line). A release kept and newer than the hub shows as ready, with the next step until C3: `agora update` on
  the machine the hub runs on, since decision 9 offers no machine a release newer than the hub (docs/ux/settings.md).
- **C3 in four steps** (agent-224 OK'd the plan, 2026-12-11): C3a the hub's `HubRestart`, C3b `supervise hub`'s put-back, C3c the
  window's one "Update everything", C3d the drill on disposable homes before C3c is pushed; then C4.
- **The hub restarts only under a supervisor that puts it back (C3a).** `agora hub run` takes `HubRestart`, and offers
  `hub.restart.v1`, only when `agora supervise hub` started it with `AGORA_SUPERVISOR=update-v1` and the program it runs
  (`AGORA_PROGRAM`, never the hub's own `current_exe`, which a replaced file turns into `… (deleted)`), as a node's update does. A
  supervisor of an older release sets neither for its hub, so that hub offers no restart until its supervisor is restarted once with
  this release; the window then says to run `agora update` on the hub's machine, as for a hub without `hub_local`. The guard (the
  build note above) also wants `<program>.previous`, so there is a program to put back. The hub answers, writes the audit row and the
  hand-off `run/hub.update`, then stops as on a stop request and ends with 75; it writes `run/hub.version` once it listens.
- **Decision 9's cap gives way for the home's node only (C3 step 2).** The hub routes no `NodeUpdate` newer than itself, so step 2
  could not run. On a hub that restarts into a release (above), a `NodeUpdate` newer than the hub goes to the node of its own home
  (`hub_local`, by its certificate) for a release the hub keeps; every other node, and that node on any other hub, keeps the cap. The
  node checks the decision's signature, its pin, channel and target as always. Should the hub then not restart (the window closed, the
  check refused), that node runs ahead of its hub until the next "Update everything" or a restart by hand; the window says so.
- **The home's node goes back with a hub put back (C3b, Q4).** `supervise hub` puts `<program>.previous` back, records the release as
  failed in that node's data folder (so neither a decision nor `update.auto` applies it there again), and ends the node's process (the
  pid and start time its lock names), first naming it in `run/node.back` (release and pid): the node's supervisor starts the program
  now on disk at once, counted as no restart. A node supervisor of an earlier release reads no such file (supervisors run on until
  the machine's next start) and would take an end within 10 s of the start for a refusal, leaving the node stopped, so the node is
  ended only once it has run 11 s; that supervisor then starts it after its restart wait. The node's clean stop keeps its agents.
  The C3d drill found the refusal: the release's node had run about a second when its hub's put-back ended it. 0.3.68 never takes
  that path: nothing sends `HubRestart` before C3c's window.
- **The drill (C3d).** `scripts/e2e-update-everything.mjs` on disposable homes (the hub's machine by the front door, one more machine,
  fake agents): a release whose node never starts stops the run before your Agora; one whose hub never starts brings your Agora and
  its machine back; the good one reaches every machine with the agents running. Green on Linux, 19 of 19, after the fix above
  (docs/reviews/2026-12-11-update-everything-drill.md); Windows and macOS not run yet.
- **Update everything in the window (C3c).** Machines' release line offers one **Update everything** instead of Get it and the
  `agora update` step, only from a hub that offers this window `hub.restart.v1` (the unscoped owner, under `supervise hub`) and with
  the hub's machine (`hub_local`) online and taking updates; otherwise the line stays as in C2. The dialog says the steps in order
  and starts on its one confirm: `ReleaseKeep` unless kept; the hub's machine's signed `NodeUpdate`, followed by its own word until it
  runs the release (skipped when it does already); `HubRestart`; then `ReleaseList` every 3 s until `hub_version` is the release. An
  older version counts as put back only after the window saw its link drop since the answer, or 120 s after it (the old program can
  answer while it exits); a lost answer (`node.offline`) is the restart, and nothing new within 5 min says so. So here the hub's
  machine goes first, not last as in a whole-fleet update; the other machines are then offered the release (capped by the hub, now on
  it) and handed to the whole-fleet run of decision 8, which starts at once. The first step that fails stops the rest and says why.
  The dialog keeps the actions it opened with, since the window forgets the hub's offers from a reconnect until its `Welcome`; a
  person who reloads the window during the restart finds the remaining machines in Machines' "Update machines…".

**Threat model (rows to add with the build; C1 is T134, C3 T138).**
- A compromised release host can show a notice only for a manifest the release key signed.
- A compromised hub can still not make any node apply anything: each node's own pin and its signed decision still decide.
- `HubRestart` lets an owner's session restart the hub (a short outage it could already cause by `agora down` on that machine). It never
  changes which program runs: that was the node's signed and verified swap.
- The scheduled check is one outbound HTTPS request every 6 h. Residual: the host sees the hub's address.

### A release that raises the database's version (2026-12-26, t-15539)

The maintainer, 2026-12-25: what a person needs to change over to a new version is done on our side, without counting on the person
knowing it. Until now the put-back of C3 could not keep that when a release raised the hub database's version (`user_version`): the new
hub changed `hub.db` in its place, and the release put back refused the newer file.

- **The steps are taken in a copy.** Only when the version really rises, the program takes the database's lock alone, copies the
  database page by page (SQLite's online backup, so row numbers and the audit chain are the same), takes the steps in the copy, checks
  it and puts it in place as `hub restore` does. Until then `hub.db` is not changed: a hub that is killed, hangs or fails before that
  leaves the release before a database it can open. This also holds under a supervisor of an older release.
- **The way back after the swap.** The database of before stays as `hub.db.before-raise`, and `hub.db.raised` says so, with the process
  that raised it. A hub that ends with an error before it is up puts it back itself when it raised it; what a command raised is left to
  the supervisor, since that hub may fail for a reason of its own. Once a hub is up it says so in the note, and the new database stays:
  putting the old one back later would lose what was written since.
- **What going back loses** is only what was written between the swap and the hub being up, or by a hub its supervisor never read as up.
  A command such as `agora hub user add`, run by hand in between, is lost.
- **The supervisor puts the database back before the program** when a new hub hangs or is killed before it is up. The note names the
  release whose hub said it is up; while a release is still being checked, its own raise goes back too, however often it was started and
  whichever supervisor checks it. Never a raise of an earlier release, and never once a hub of the new one wrote `run/hub.version`: then
  it may have served. Where the database cannot go back (that, something else holds it, or the kept one is gone), the program does not
  either: the new release is started and checked again. When the steps were not finished in the 60 s, `agora status` names that as the
  reason. The 60 s stay: a standby asks for votes after 90 s without its hub.
- **Nothing else is put back.** Only a database that is still at the version the raise made is taken away. A backup restored since then
  by the older program stays.
- **The files beside it.** A replay checkpoint (ADR-0135) of the new hub is refused by the old one: it carries the version of the program
  that wrote it and the hashes of events the old log does not have.
- **While an older hub still runs**, a command of the newer program no longer changes the database under it. It fails after 5 s and says
  how to restart first. What a person needs before that restart works in the older database's own form: the sign-in code of the window,
  the code for a machine's first join, a backup, and the look at the screen password that `agora doctor` takes.
- **Two raises in a row, the first never served:** the next one goes on from the database the last hub ran on, and keeps that one.
- **Room.** The copy needs the database's size, a quarter more and 64 MB. With less, nothing is changed, the new hub ends and says how
  much is missing, and the release before is put back.
- **A person's data.** The kept database still holds what was removed since. It is the owner's alone, `agora status` names it, and it
  is removed 7 days after the raise.
- **What stays open under an older supervisor.** When the new hub hangs or is killed after the swap and before it is up, an older
  supervisor puts back only the program, which then refuses the newer database. Such a supervisor also ends a raise that takes longer
  than its 60 s; the database is unchanged then, but that release counts as failed on that machine. So an update that jumps
  from 0.3.102 or before straight to a release that raises the version has no way back by itself between the swap and the hub being up:
  the first release that raises it should come after one with this supervisor.

## Amendment D: restart a machine's Agora or the hub from the window, without an update (Accepted 2026-12-11, t-6172)

Status: **Accepted** 2026-12-11, with its schema, by the maintainer ("D ve A ikisi de kabul", relayed by agent-224); both open
questions as proposed: `node.restart` is on by default, and the 2-minute rule after a start holds. Proposed the same day by
blackview/agent-225 for agent-224, from the maintainer's request (2026-12-11: from one place, each node and the hub should be updatable
*and restartable*). The supervise path is shared with Amendment C's C3 (t-5509, blackview/agent-227: C3a, the hub's `HubRestart`, on `main` since
9425218ec; C3b, `agora supervise hub`'s put-back, in its exports); agent-227 agreed to the shape below (2026-12-11).

**Why.** Today the window restarts nothing on its own:
- a node restarts from the window only inside an update (`NodeUpdate`, Amendment A), which needs a newer release;
- the hub restarts only through `HubRestart` (C3), which is guarded to run a newer kept release the hub's node just put in place
  (`update.hub_not_newer` otherwise);
- otherwise a restart means a shell on that machine (`agora down` / `agora up`, or the service manager).

A restart is what a person reaches for after changing a policy file the node reads only at its start (`workspace.held_after`,
`flow`, `share.items` and others), after a stuck link, or to take up a hand-installed binary. Asking them to open a shell on each machine
is the gap.

**Decisions proposed:**

- **D1. `NodeRestart`: the owner's signed decision, checked on the node.** A new command, client → hub → node, routed as
  `NodeUpdate` is: only from the unscoped owner (`auth.forbidden` otherwise), only to a node that offers `node.restart.v1`
  (`protocol.capability_missing` otherwise).
  - It carries the person's decision: `expires_at_ms` (at most 5 minutes ahead), a 16-byte hex `nonce`, `signer_device_id` and
    `signature` (ECDSA P-256 over SHA-256, 64 bytes `r || s`, as `NodeUpdate`), over the domain `agora-node-restart-v1`:
    `F(node_id) F(expires_at_ms) F(nonce)`, with the length-prefixed fields of `agora-node-update-v1`. The node fills in its own id, so a
    decision for one machine never restarts another.
  - The node checks it where it runs, whether it came from the hub or the local control socket:
    - a device it trusts and has not limited to projects (ADR-0049: a restart touches every project's agents on the machine);
    - not expired, and the nonce spent once, in the node's durable nonce store as a `NodeUpdate`'s is
      (`Grants::node_update_action`), so it stays spent across the restart it causes;
    - a supervisor that restarts it (`AGORA_SUPERVISOR=update-v1`, else `update.supervisor_too_old`, as an update);
    - its policy's `node.restart = on | off` (default `on`; a typo and an unreadable file are `off`), else `node.policy_denied`
      (`rule` `restart_off`);
    - no update or restart under way (`update.busy`), and not within 2 minutes of its own start (`node.restart_too_soon`,
      `retry_after_s`), so a window that resends, or a replayed batch of signed decisions, cannot hold a machine in a restart loop.
  - It answers `empty` once it has accepted, then restarts as an update does, without the swap: the same clean stop, flush and end
    with the update code (D3). It records no progress event of its own: the window sees the link drop and the machine come back (its
    `NodeOnline` with a new run), as after an update's restart.
  - The node offers `node.restart.v1` only while it runs under such a supervisor and its policy has `node.restart = on`, so a window never
    offers a restart a node would refuse for those reasons.
- **D2. `HubRestartPlain`: the hub restarts into the program it runs.** A new command, separate from `HubRestart` (agent-227's advice:
  `HubRestart`'s published meaning is "restart into the newer kept release, guarded"; a flag that turned the guard off would change what
  it does). The hub's own command (never forwarded), from the unscoped owner only (`auth.forbidden` otherwise), audited under its own
  name, with no device signature, as `HubRestart`: it never changes which program runs.
  - Capability `hub.restart.plain.v1`, offered by a hub that runs under `agora supervise hub` (the same condition as `hub.restart.v1`).
  - It answers `HubRestartResult` (the current version) before it exits; one at a time with `HubRestart` (the busy flag C3 keeps,
    `update.busy`); not within 2 minutes of the hub's start (`node.restart_too_soon`, `retry_after_s`).
  - The standby's budget holds: a plain restart is a stop and a start, well inside the 90 s after which a standby asks for votes
    (`agora_core::auto_takeover::HUB_SILENCE_MS`, as C3's put-back wait is bounded).
- **D3. The supervise path: a restart marker, not a new exit code.** Today an exit with the update code 75 and no whole hand-off is
  taken for a crash (`Ending::Failed`: a 30 s wait, counted toward 5 in 10 minutes). Before it exits with 75, a process asked to restart
  writes `run/node.restart` or `run/hub.restart` holding its own pid (owner-only, written atomically, as the hand-offs). The supervisor's
  updater reads and removes it only after an exit with 75 whose pid it names: then it starts the same program again at once, not counted
  as a crash, with nothing to check or put back. A stale marker (another pid) is removed and ignored. An older supervisor that knows no
  marker takes the exit for a crash and still starts the program again after its wait, so a restart is never lost, only slower; a node
  under one offers `node.restart.v1` only from the release whose `supervise` reads the marker (the env word `AGORA_SUPERVISOR` stays
  `update-v1`; the release notes say "restart the service once", as Amendment A did).
- **D4. What happens to agents.** The same as an update's restart on that machine:
  - Unix with the terminal holder (ADR-0079 W2): agents keep running, and the node takes them up again.
  - Without a holder, and on Windows (ADR-0075 decision 9): agents end and come back as the machine's Resume policy says (ADR-0060).
  - The hub's restart touches no agent: nodes are autonomous and buffer events while the hub is away (ADR-0002).
- **D5. The window.**
  - A machine's **More** menu gains **Restart Agora on this machine** for the owner, when the machine is online and offers
    `node.restart.v1`. A confirm says what happens to its agents (D4, by the machine's OS and holder) and signs with the device, as
    **Update to X** does. The machine's row says "Restarting…" until its link is back, then "Restarted"; "Not back yet" after 2 minutes,
    with the way to look on that machine.
  - Settings › About and updates gains **Restart your Agora** for the owner of the whole hub when the hub offers
    `hub.restart.plain.v1`, with a confirm ("the window reconnects by itself; agents keep running"). It shares C3's notice "Agora is
    restarting…" (one key, `hub-restarting`, en and tr, whichever lands first).
  - A person limited to projects, a member and a viewer see neither.
- **D6. Local commands stay as they are.** `agora down` / `agora up` and the service manager keep working; nothing here changes the
  control socket's own commands. The local control socket takes `NodeRestart` with the same signed decision (D1), so a script on the
  machine needs no new path.

**Schema (append-only; needs the maintainer's explicit OK). Numbers are the next free ones on `main` when the schema step is built, posted
on #project before they are written:**
- `message NodeRestart { uint64 expires_at_ms = 1; string nonce = 2; string signer_device_id = 3; bytes signature = 4; }` in
  `release.proto`, a `CommandRequest` arm (next free; 220 on `main` today), answered `empty`;
- `message HubRestartPlain {}` in `release.proto`, a `CommandRequest` arm (next free; 221 today), answered with the existing
  `CommandOk` arm `hub_restart` (`HubRestartResult`);
- capabilities `node.restart.v1` and `hub.restart.plain.v1`;
- the signing domain `agora-node-restart-v1` (`agora_protocol::node_restart::signed_message`, vectors in
  `schema/fixtures/signing/node-restart-v1.json`);
- the error code `node.restart_too_soon` (`retry_after_s`), and the `node.policy_denied` rule word `restart_off`.

A window without these keeps today's behaviour; a hub or node without them never sees them sent.

**Threat model (rows to add with the build).**
- **Who can restart a machine:** only a decision a trusted device of the owner signed, not limited to projects, checked on that machine;
  a compromised hub can neither forge one (it holds no device key) nor widen the node's `node.restart = off` (ADR-0020). It can replay
  a captured decision only before its expiry and only once (the nonce), and the 2-minute rule bounds a burst of different ones.
- **What it changes:** nothing about which program runs; a restart is an outage the owner could cause from the machine. Agents keep
  running where the holder keeps them, and otherwise come back as the owner's Resume policy says.
- **The hub's restart:** the owner's session only, audited, no signature, as `HubRestart`; residual: a stolen owner session can restart
  the hub every 2 minutes (it could already sign it out of its machines' updates), bounded by the rule and visible in the audit.
- **The marker:** owner-only in the node's or hub's `run/` folder, which no confined agent can write; tied to the pid, so a marker left by a
  crash never turns a later crash into an uncounted restart.

**Build order (each step its own review):** 1. schema, signing vectors, fixtures, the error code (after the maintainer's OK);
2. the supervise marker (D3; with agent-227's C3b, which owns `supervise hub`); 3. the node (D1, D4) and the local socket (D6);
4. the hub (D2) and its relay of `NodeRestart`; 5. the window (D5), screenshots in both themes; 6. an end-to-end check with
`agora-fake-agent`: a restart from the window keeps a held agent running and the machine comes back.

**Built (D2, t-6297, agent-227).** The hub takes `HubRestartPlain` beside `HubRestart` in one handler (`hub_restart`): the unscoped
owner only, never a request naming a node, one at a time with `HubRestart` (one busy flag), audited as `HubRestartPlain`. Its own
restarter is set by `agora hub run` under the same supervisor condition as C3's (`hubrestart::supervised_program`), and the Welcome
offers `hub.restart.plain.v1` from it alone; it refuses within two minutes of the hub's start (`node.restart_too_soon`, the seconds
left rounded up), else writes `run/hub.restart` with the hub's pid (D3 reads it) and answers its own version; the hub then ends with
the update code as after `HubRestart`.

**Built (D3, t-6297, agent-227).** `agora supervise` reads `run/node.restart` (node) or `run/hub.restart` (hub) only after an exit with
the update code that handed nothing over (an update's hand-off goes first, and Q4's `node.back` next), and starts the same program at
once, uncounted (`supervise-asked-restart` in its log); the same end without the marker is taken as before. One reader serves every
such marker (`agora_node::updates::take_pid_marker`: the last word is the child's pid, any words before it are the marker's own, the
file goes in any case), so `node.back` and the two restart markers cannot drift apart; `mark_hub_restart` is the writer D2's hub calls.

**Answered by the maintainer (2026-12-11):**
1. `node.restart` is on by default.
2. The 2-minute rule after a start holds.

**Built (t-6340).** The web window offers **Restart Agora on this machine** on the hub's own machine card (`hubLocal`) for the unscoped
owner when the hub's Welcome carries `hub.restart.plain.v1` (kept Welcome-only in `publishedCapabilities.test.ts`), reuses
`RestartMachine` with the hub-and-node explanation (`machine-restart-explain-hub`), sends `HubRestartPlain`, follows the hub link away
and back (`RESTART_BACK_WITHIN_MS`), and shows `node.restart_too_soon` (`retry_after_s`), `update.busy`, and
`protocol.capability_missing` in words.


## Amendment E: the release host is a list; the key is the trust (2026-12-17, t-10320)

Built on the maintainer's answers of 2026-12-17 (relayed by the project leader): the repository moves to `github.com/agorawing/agora`
by a GitHub transfer, `ersinkoc/Agora` is never used again, and the release files, their names and the signing key stay as they are.
No schema, error code, key, principal or signature namespace changes; the plan is `docs/reviews/2026-12-17-agora-wing-distribution-plan.md`.

- **Which host serves a file never decides trust.** The manifest, every program and every list are checked against the pinned release
  key wherever they came from (as before), so a list of hosts needs no signature. A wrong host can only fail to answer, name an older
  release, or serve what the key does not accept (a stranger's repository at the new address): such a host is passed by, never relied on
  and never in the way (see "The newest wins").
- **One definition** (`crates/agora/src/releasehost.rs`) for `agora update`, the hub's own check, `hub releases add` and `hub ssh install`.
  The first of these that is set decides, and is then the only host: `--release-url`, the environment variable `AGORA_RELEASE_URL`, the
  file `release-url` in the data folder (a hub's own folder for the hub's commands); the last two hold one address or several, separated
  by spaces, tried in that order. Otherwise the default hosts, in this order: `github.com/agorawing/agora`, then `github.com/ersinkoc/Agora`
  (every program released before this amendment knows only the second, which GitHub forwards to the first after the transfer).
- **The newest wins, and a host that fails is passed by.** `latest` is asked of each host; the highest version names the hosts the
  files come from (a tie keeps both, the earlier first). A host that cannot be reached, lacks a file or serves what the pin refuses hands
  over to the next that names the same release; when none does (and the release was not asked for by name), the hosts that failed are
  left out and the next highest release is tried, with one line saying so, so a host that names a release it does not serve never keeps
  the others from updating. When no host serves anything that checks out, the first refusal is the answer and nothing is changed. The
  hub's own check does the same per host and keeps the best outcome; `hub ssh install` takes the first host whose signed manifest for
  the program's own release checks out under the owner's pin.
- `agora doctor` has one line saying which hosts are used and why (default, flag, variable or file).
- `install.sh` and `install.ps1` ask every repository and take the one with the highest release whose signed manifest checks out under
  the release key (a tie: the earlier one), as `agora update` does (`--base-url` / `-BaseUrl`, `AGORA_BASE_URL`: one https address only);
  every file is checked as before. An install that cannot check signatures (no `ssh-keygen`, `--unsigned`) takes the first repository that
  answers, so the list names the older repository first until the move is done and is flipped then.
- `agora update --check` asks the same question: it takes a host's claim only when that host's signed list names the release under the
  release key it holds (the pinned file, else the built-in one), and a host whose claim fails is named and passed by. A program that is up to date
  when the only hosts that claim more serve nothing that checks out says so and exits 0, as the hub's check does.
- The release files keep the names `agora-<target>[.exe]` (programs, `.sha256`, `.sig`, `agora-manifest.json` and its `.sig`, the lists, the
  desktop installers), because a program already installed builds those names itself.

## Amendment F: a window opened later learns that a Mac went away in its update (Proposed 2026-12-26, t-601)

Waits for the maintainer: it needs a schema change. Nothing of it is built.

**What happens today.** A new Agora program on a Mac may need macOS's Local Network permission again. Without it the machine cannot reach a
hub on the local network and stays Offline until a person allows it, once for nine hours. A window that was open during the restart says so
(`docs/ux/main-window.md`, "A Mac that does not come back"). A window opened later, or reloaded, shows the plain Offline card: the machine's
last word on its update is an event, the hub keeps nothing of it, and the snapshot has no field for it. What the snapshot does have (the old
version, offline, last seen) is the same for a Mac that was shut down.

**Proposed.** One field in `NodeSnapshot` (`schema/agora/v1/client.proto`), with a message that exists:

```proto
  // ADR-0019 Amendment F: the machine's latest `NodeUpdateProgress` since its latest start; the owner's full snapshot only, never set for
  // anyone else. Absent: none since then, or not known (an older hub).
  NodeUpdateProgress update_progress = 42;
```

42 is the next free number on `main` today; it is taken when the schema step starts. The other step that waits for the schema (t-15526, the
window names a changed agent description) needs a list of its own from the node and takes a later number if it also lands in `NodeSnapshot`.

- **Who gets it:** the owner's full window, as the live event does.
- **Kept and cleared:** the hub keeps the latest word of each machine in its saved view (its format goes up by one and it is built again from the
  event log, so it is right over a restart of the hub, also for a machine that is offline already). The machine's next `NodeOnline` clears
  it, with whatever version it starts; "done" and "put back" come after that start and are kept.
- **What the person sees:** the sentence of today on the machine's card, by the rule of today: a Mac, offline, whose last word was "restarting"
  into a version it has not come back with, 90 s ago or more. No new words, and no end to it: while that is the machine's last word it stays
  the likeliest reason.
- **Older window:** ignores the field. **Older hub:** leaves it empty; the window does as today.
- **Limits:** the sentence says "may". It is also shown for a Mac put to sleep or shut down between that word and its return, for one whose
  new program does not start at all, and for one that reaches the hub another way (Tailscale, a public address), where this permission does
  not count; the hub does not tell the window which way a machine comes.

**Without it:** the reason stays in the window that watched, and on the Mac itself (`agora status`, and `agora` when it opens the window).

## Status of the build (2026-12-13, t-6776)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- The decision bullet that the old node passes the PTY master descriptors to the new process through `SCM_RIGHTS` was replaced: ADR-0075 and ADR-0079 keep agents alive through the terminal holder, with no descriptor handoff (roadmap M2.7).

## Build note: previews are prereleases on GitHub (t-10732, 2026-12-18)

Decision 7 and decisions.md 2026-12-13 item 25 (b). The release workflow publishes a `vX.Y.Z-preview.N` tag with
`--prerelease --latest=false`, and a stable tag with `--latest`. Everything that follows `releases/latest` therefore never meets a
preview: `install.sh`, `install.ps1`, `agora update` without a version, and the hub's own release check (which also refuses a preview
"latest" by itself). A machine takes a preview by its version, or from its hub on the preview channel (`update.channel = preview`).

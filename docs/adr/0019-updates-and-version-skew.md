# 0019. Updates and version skew
Status: Accepted; Amendment B Accepted 2026-12-08 (option (a), the desktop installers' own signed manifest); Amendment C Accepted 2026-12-09 (the maintainer's explicit message: "tüm bu adr teklifleri onaylıyorum tek tek onaylıyorum", t-5509)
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
  `hub.releases.fetch` takes only `manual` until C3; `auto` is a line it does not understand.
- **A known release is also newer than the hub's own version** (C1 and C2). A signature binds a manifest's bytes, not that it is the
  newest: a release host could serve an older signed manifest as the latest (a replay), which on a hub that keeps no release would
  otherwise be offered. The check also refuses a version that is not a stable release's before it reaches an address or a path, and a
  manifest naming another version than the one asked for.
- **The check never runs right after a start.** The first one is due 6 h after the last (kept in `releases/known/checked-ms`), and never
  sooner than 10 minutes and a random part of 30 from the start, so a hub restarted in a loop, or started for a short test, does not ask
  the host; the owner's "Check now" counts from the last check or from the start. `off` means no request at all, the owner's included.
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
  pid and start time its lock names). The node's supervisor, of any release, starts the program now on disk after its restart wait; the
  node's clean stop keeps its agents. Its record shows one restart for that, not a put-back.

**Threat model (rows to add with the build; C1 is T134, C3 T138).**
- A compromised release host can show a notice only for a manifest the release key signed.
- A compromised hub can still not make any node apply anything: each node's own pin and its signed decision still decide.
- `HubRestart` lets an owner's session restart the hub (a short outage it could already cause by `agora down` on that machine). It never
  changes which program runs: that was the node's signed and verified swap.
- The scheduled check is one outbound HTTPS request every 6 h. Residual: the host sees the hub's address.

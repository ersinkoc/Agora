# One-click updates from the window: why there is no offer today, and a plan (t-5509 step 1)

Date: 2026-12-09. By gmktec/agent-28 for agent-204, to go to the maintainer. Read-only: nothing was changed on any machine. The
decisions it asks for were accepted 2026-12-09 ("tüm bu adr teklifleri onaylıyorum tek tek onaylıyorum") in
[ADR-0019 Amendment C](../adr/0019-updates-and-version-skew.md#amendment-c-the-hub-finds-releases-says-so-and-updates-itself-accepted-2026-12-09-t-5509)
(Accepted).

## The maintainer's request

A notice when a new Agora is out, and from Machines one click that updates everything: each node updates and comes back, then the
hub; the desktop apps are told of theirs.

## What exists (all built, ADR-0019 Amendment A and B, ADR-0075)

- **A machine updates in place, keeping its agents.** The node fetches a release from the hub, checks it with its own pinned release
  key (`agora_node::release`), swaps the program, exits 75, and `agora supervise node` starts the new one. If the new one does not start
  within 60 s, the old one is put back.
- **The window can do it.** A machine's menu has "Update to X". Machines has "Update machines…" (`FleetUpdate.tsx`), which updates one
  machine at a time with one signed decision per machine (`agora-node-update-v1`), the hub's own machine last, and stops at the first
  failure.
- **`update.auto` in a node's local policy** updates a node by itself from what the hub keeps.
- **The desktop installers** have a signed manifest of their own (Amendment B), checked by `install.sh --desktop` and
  `install.ps1 -Desktop`.

## Why the maintainer sees no offer: four findings

1. **The hub keeps a release only when its owner types `agora hub releases add X` on the hub's machine.** The hub never looks for one
   itself: Amendment A decision 3 took this as the "safer choice", built in `crates/agora/src/releasescmd.rs`, with storage under
   `<hub>/releases/<version>/`. Every update tonight used `agora update` on each machine, and that command does not keep anything for
   the hub.
   - On blackview's real hub (agent-113, read-only, 2026-12-09): it keeps **0.3.50 and 0.3.55**, added by hand on 2 and 5 December,
     in its data folder `~/.agora/hub-lan`, and it runs 0.3.64. Nothing it keeps is newer than any machine, so the window has nothing
     to offer. The data folder is not `~/.agora/hub`, so `agora hub releases add` there needs `--hub-dir`; step 0 reads the folder from
     `machine.toml`.
2. **The window offers only what the hub keeps.** `NetworkView` asks `ReleaseList`, which is answered only for the owner
   (`server/settings.rs`). `offerFor` (`net/nodeUpdate.ts`) offers a machine the newest kept release of its channel that is newer than
   the machine and **not newer than the hub**. With nothing kept there is no offer, so neither "Update to X" nor "Update machines…" shows.
3. **There is no notice anywhere.** No toast, no line on Home or in Machines. The window has no way to learn that a release exists that
   the hub does not keep: `ReleaseListResult` carries only kept releases and the hub's version.
4. **The hub cannot update itself from the window, and nothing may pass the hub.** This makes a deadlock even with releases kept.
   - Decision 9 keeps the hub's update as `agora update` typed on its machine, and `supervise hub` runs with `NoUpdates`
     (`crates/agora/src/supervise.rs`).
   - The window never offers a version newer than the hub's own, so a new release can reach the fleet through the window only after
     someone updates the hub by hand.
   - On the hub's own machine, the node and the hub share one program. A node update there swaps the hub's program too, but the
     running hub keeps the old version until its next start ("machine-update-hub-here").
   - So the hub reports the old version and the window keeps every other machine below it.

**In short:** for the window to offer anything today, a person must (a) update the hub's machine with `agora update` and restart its
hub, and (b) run `agora hub releases add X` there. Nothing in the window says so.

## The plan

The decisions are in Amendment C. In the order they would be built, each step under an hour and each with its gates:

0. **No new protocol, at once.** `agora update` on a machine that runs the hub also keeps the release it just verified for the hub's
   nodes. This is the same check as `agora hub releases add` and the same owner command on the hub's machine, so it fits decision 3 as
   written. When the hub keeps no release, Machines also says so, and how to add one (a web locale line).
1. **The hub looks for releases (C1).** On a schedule (every 6 h, with jitter) and when the owner presses "Check now", it reads
   `releases/latest`, then the manifest and its signature, and verifies them under its pinned key. It keeps the **manifest only** as a
   known release. The programs are downloaded only when the owner chooses to update, or when the owner turns on
   `hub.releases.fetch = auto`. `hub.releases.check = off` turns it off (for air-gapped hubs).
2. **The notice (C2).** The owner's window shows "Agora X is available · What's new · Update" in Machines, and as a toast once per
   version and device. "What's new" opens the release notes page. The data is a new field of `ReleaseListResult` (schema).
3. **Update everything (C3).** One dialog lists every machine and the hub, with one Update button.
   - **The hub goes first, not last.** The maintainer asked for "the nodes, then the hub", but the version cap (decision 9: no node
     runs ahead of the hub) means a node can take X only once the hub runs X. Keeping the cap is recommended, because a hub serves the
     current and previous protocol generation, not a newer one. Relaxing it instead is Q5.
   - Step 1: the hub downloads and keeps the release (`ReleaseKeep`, owner only, audited).
   - Step 2: the hub's own machine. Its node signs, checks and swaps the shared program exactly as today (one `agora-node-update-v1`
     decision). Then, on the owner's `HubRestart`, the hub restarts into it: exit 75 to `supervise hub`, which now has an updater with the
     same 60 s check and put-back. The window reconnects by itself (`Resume`, as after any hub restart).
   - Step 3: the other machines, one at a time (FleetUpdate as built, one signed decision each, stop at the first failure).
   - The person still sees one dialog and presses once. The window signs each machine's decision in turn with its device key.
4. **Desktop apps (C4).** The desktop shell compares its own version with the newest known release. It shows "A new desktop app is
   available" with the release page as the first step. A verified in-app download that checks `agora-desktop-manifest.json` is a later
   step, under its own review.
5. **The drill.** Disposable homes, with a hub and 2 nodes on an old release and a test release key. Update everything and check that
   every agent survives, one put-back stops the run, and the hub restarts and the window comes back. Run on Linux first, then macOS and
   WHITE.

## What is new protocol, and what is decided already

- **Decided (Amendment A and B):**
  - the manifest and its signature;
  - `agora-node-update-v1`, one decision per machine;
  - the fleet order and stop at the first failure;
  - the put-back;
  - `update.auto`;
  - the version cap;
  - the desktop manifest.
- **New and needing the maintainer's OK (schema):**
  - `ReleaseListResult.available`: newer releases the hub knows of but does not keep yet;
  - `ReleaseKeep` / `ReleaseKeepResult`: the owner asks the hub to download a known release;
  - `HubRestart`: the owner asks the hub to restart into the verified program on disk;
  - capabilities `hub.releases.check.v1` and `hub.restart.v1`;
  - error codes `update.feed_unreachable`, `update.hub_not_newer`, `update.hub_put_back`.
- **New and needing the maintainer's word on policy (no schema):** the hub reaching the release host on a schedule (C1) reverses decision
  3's "the hub never fetches on its own".

## Open questions for the maintainer

- **Q1.** May the hub check the release host by itself (C1)? Options: (a) check on a schedule and download on Update (recommended);
  (b) also download by itself; (c) never check, and only step 0 plus a notice that tells the person what to type.
- **Q2.** Should keeping a release (`ReleaseKeep`) be an owner command, audited, without a device signature? Recommended: yes. Every
  node checks every program with its own pin anyway, so a kept release changes nothing on a machine until that machine's own signed
  decision.
- **Q3.** Should the hub restart into a new version only on the owner's word in the window (recommended), or by itself once its machine's
  program is a newer verified release?
- **Q4.** The hub's put-back: if the new hub does not bind within 60 s, `supervise hub` puts `agora.previous` back. On the hub's machine
  that is the node's program too, and the node is then left on a newer process than the file on disk until its next restart. Is that
  acceptable, or should the hub's machine's node go back with it? Recommended: the node goes back too, so one machine runs one release.
- **Q5.** Should the order be the hub first (recommended, keeps the cap) or the nodes first, as asked? Nodes first would need the cap
  relaxed for a fleet run, so nodes would run ahead of the hub for some minutes, and a node's update would then depend on a release the
  hub does not run.

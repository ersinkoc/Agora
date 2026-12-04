# 0142. Installing an agent from the window: the protocol (ADR-0087 rung 4)
Status: Accepted
Date: 2026-11-30
Accepted: 2026-12-01 (the maintainer's "evet hepsine evet" of 2026-12-01, to agent-113's recommendation list), with its proposed answers; its schema step is approved with it.

Built: the schema (20e8a45bb, t-397) and the node, the hub's gate and `agora agent source add` (t-616): the list is
`<AGORA_HOME>/agent-list.json`, `agents.install = on | off` (default on, offered only once a list is kept), going back (item 6)
to the list's own version when it is below the installed one, named outright and signed as `GO_BACK` (t-618), and to a version the
machine keeps (Amendment A, t-624). The window: Settings → Agents, "Install on this machine" (t-616),
which signs only a plan whose hash it computed from the fields it shows.

## Context

ADR-0087 (Accepted) decides how coding agents are installed and updated from the window: a signed list on the node, a device-signed
approval of the node's own rendering of the exact action, single use, bound to the machine, the entry's content hash and an expiry, and
named failure codes. Its item 10 leaves the protocol to "its own ADR-gated step (rung 4)". Rungs 1 to 3 are built without the protocol:
the signed list (`agent_packages`), `agora agent install NAME` on the machine with the owner typing the name (`agent_install`), and the
`.tar.gz` reader (dd8ed058). Task t-397 ("Add an agent" in the window) cannot be built until the messages exist. This ADR proposes them
exactly; nothing here is built until the maintainer approves the schema change. The command numbers and the event's field number are
not fixed here: they are the next free ones on main when it is built (other approved schema steps take numbers before it).

## Decision

1. **Capability `agents.install`.** A node announces it when it can install from its signed list (it holds one and its policy allows
   installs, item 7). The window offers "Add an agent" on that machine only then. Older nodes simply do not offer it.

2. **What the list offers: `AgentPackageList` (a new command), client → hub → node, no signature.** It reads the node's signed list and
   what is installed, as `agora node doctor` already does (ADR-0087 item 6), with no network:
   ```proto
   message AgentPackageList {}
   message AgentPackageListResult {
     uint64 list_version = 1;          // the signed list's version (ADR-0044 roll-back counter)
     repeated AgentPackage packages = 2;
   }
   message AgentPackage {
     string name = 1;                  // the entry's name, which is its manifest kind
     string display = 2;
     string publisher = 3;             // the publisher id the list names
     string version = 4;               // the newest version the list allows here
     string installed_version = 5;     // empty: not installed by Agora
     AgentPackageState state = 6;
     bool installed_by_you = 7;        // a program of that name found outside Agora's folder (left alone)
     string changelog = 8;             // https link from the entry
   }
   enum AgentPackageState {
     AGENT_PACKAGE_STATE_UNSPECIFIED = 0;
     AGENT_PACKAGE_STATE_MISSING = 1;
     AGENT_PACKAGE_STATE_INSTALLED = 2;
     AGENT_PACKAGE_STATE_OUTDATED = 3;
     AGENT_PACKAGE_STATE_NEWER_THAN_ALLOWED = 4;
     AGENT_PACKAGE_STATE_BROKEN = 5;
     AGENT_PACKAGE_STATE_NOT_OFFERED_HERE = 6;   // no download for this OS and architecture, or a format this node cannot read
   }
   ```

3. **The node's rendering: `AgentInstallPlan` (a new command), client → hub → node, no signature.** The window asks what installing `name`
   would do; the node plans it from its own list (never from anything the hub sent) and answers with every field the person will sign,
   and a hash of them:
   ```proto
   message AgentInstallPlan {
     string name = 1;
     string version = 2;               // empty: the list's version; another one only to go back (item 6)
   }
   message AgentInstallPlanResult {
     AgentInstallAction action = 1;
     bytes action_hash = 2;            // SHA-256 of agent_install_action_bytes(action), item 5
   }
   message AgentInstallAction {
     string node_id = 1;
     string name = 2;
     string display = 3;
     string version = 4;
     string installed_version = 5;
     AgentInstallChange change = 6;
     string installer = 7;             // "binary-download" (the only kind built; others come with their own rung)
     string platform = 8;              // agora_platform::platform_key()
     string url = 9;
     string sha256 = 10;               // of the download as fetched
     string archive_path = 11;         // the entry's `cmd`; empty: the download is the program
     string publisher = 12;
     string publisher_key = 13;        // hex public key the list pins for the publisher
     string signature_key = 14;        // name of the detached-signature key; empty: none
     string target_dir = 15;           // <AGORA_HOME>/agents/<name>/<version>, as the node will write it
     string launcher = 16;             // the program name put in agents/bin
     uint64 list_version = 17;
     repeated string verify_args = 18;
   }
   enum AgentInstallChange {
     AGENT_INSTALL_CHANGE_UNSPECIFIED = 0;
     AGENT_INSTALL_CHANGE_FRESH = 1;
     AGENT_INSTALL_CHANGE_UPGRADE = 2;
     AGENT_INSTALL_CHANGE_SAME = 3;
     AGENT_INSTALL_CHANGE_GO_BACK = 4;
   }
   ```
   The window shows these fields in the UI vocabulary (the Add an agent card: name, publisher, version, from where, where it goes) and
   never renders an action of its own.

4. **The install: `AgentInstall` (a new command), client → hub → node, signed.**
   ```proto
   message AgentInstall {
     string name = 1;
     string version = 2;               // as planned
     bytes action_hash = 3;            // the hash the window was shown
     AgentInstallAuthorization authorization = 4;
   }
   message AgentInstallAuthorization {   // the shape of DirectoryAuthorization
     string device_id = 1;
     string nonce = 2;
     uint64 expires_at_ms = 3;           // at most 10 minutes after signing; the node refuses a later one
     bytes signature = 4;
   }
   message AgentInstallStarted {
     string install_id = 1;              // the node's id for this attempt
   }
   ```
   The node verifies the signature against its trusted devices (ADR-0020; a device limited to projects may not install, ADR-0049),
   the expiry, and that the nonce was never used before (kept until the expiry passes). It then plans again under its install lock and
   refuses with `agent.install.approval_mismatch` when the new plan's hash differs from `action_hash` by one byte (the list changed, the
   installed version changed, another install ran). A first install of a kind is never remembered as "always allow" (ADR-0087 item 4).
   It answers `AgentInstallStarted` at once; the download, checks, verify and switch run on the node's own terms (ADR-0002).

5. **What is signed: `agent-install-v1`.** The domain, one NUL byte, then length-prefixed fields as `preview-action-v1` writes them
   (`F(x)` = decimal byte length, `:`, `x`; canonical decimal numbers):
   ```
   agent-install-v1 0x00 F(node_id) F(name) F(version) F(hex(action_hash)) F(nonce) F(expires_at_ms)
   ```
   `action_hash` is SHA-256 over `agent_install_action_bytes(action)`: the domain `agent-install-action-v1`, one NUL byte, then every
   field of `AgentInstallAction` in field-number order as `F(x)` (an enum by its number, `verify_args` as `F(count)` then each `F(arg)`).
   Shared vectors in `schema/fixtures/signing/agent-install-v1.json`, as for the other signed actions.

6. **Going back and updating** use the same three messages: `AgentInstallPlan` with an older `version` plans `GO_BACK` only for a version
   the entry's `range` still allows and that the node still keeps (ADR-0087 items 8 and 9); an update is a plan with `UPGRADE`. A person
   signs each. The policy line that lets an update within the same publisher and range be remembered (item 4) is a later step.

7. **The outcome: event `AgentInstallFinished` (a new event).**
   ```proto
   message AgentInstallFinished {
     string install_id = 1;
     string name = 2;
     string version = 3;
     string previous_version = 4;      // empty: there was none
     string error_code = 5;            // empty: installed and switched; else an agent.install.* code
     string detail = 6;                // the code's stable detail word (`sha256`, `archive_unsafe_path`, ...), never text
   }
   ```
   Recorded by the node like its other events, so a hub that was away gets it on resync. Agents already running keep the old program.

8. **Error codes** (`docs/specs/error-codes.md`, each with `name` and `detail`): `agent.install.index_invalid`,
   `agent.install.not_approved`, `agent.install.approval_mismatch`, `agent.install.download_failed`, `agent.install.checksum_mismatch`,
   `agent.install.signature_invalid`, `agent.install.needs_admin`, `agent.install.disk_full`, `agent.install.verify_failed`,
   `agent.install.timeout`, `agent.install.unsupported_platform`, `agent.install.unsupported_format`, `agent.install.not_offered`,
   `agent.install.in_progress`, `agent.install.revoked`, `agent.install.downgrade`. They are rung 3's `Code` values (ADR-0087 item 10
   plus the four rung 3 added), now on the wire.

9. **Who may ask.** The hub relays the three commands only from an owner's session (a member or viewer cannot install on a machine,
   ADR-0106). The hub cannot widen anything: the node plans from its own list, verifies the device's signature itself, and its policy
   line `agents.install = off` refuses every `AgentInstall` (`node.policy_denied`, `rule = install_off`). No mesh tool installs (ADR-0087
   item 11), and an agent's message never fills a field of these commands.

## Amendment A: going back to a version the machine keeps (2026-12-02, item 6 part 2, t-624)

Recorded by agent-113 under the maintainer's standing yes to additive schema in accepted ADRs (2026-12-01), before it is built.

1. `AgentPackage` gains `repeated string kept_versions = 9;`: the versions installed earlier and still kept on this machine
   (`<AGORA_HOME>/agents/<name>/<version>`) that a plan may go back to. Only versions strictly below the installed one, not the list's own
   version, inside the entry's `range` (`min..=max` on major.minor.patch); a `pin` or `track` entry lists none, and neither does a
   revoked publisher's. Each install writes a record beside its program (`.agora-origin`: the publisher's id and key and the program's
   SHA-256). A kept version is offered only when its folders and program are the owner's own and others cannot write them (as for the
   live install: checked on Unix; on Windows the owner-only ACL set at install keeps them) and its record names the entry's current
   publisher and key, so a version installed from a publisher since replaced or revoked never
   comes back under the new one's name; a version installed before records were written is not offered. The newer release a person
   went back from (still kept) is never offered: going forward again is the list's own version, an ordinary update. The list and the
   plan use one rule (the plan also reads the bytes), and the window offers no going back while the live install is `broken` (a display rule: the node's plan does not consult it). A kept
   program without its execute bit is listed and fails `verify` after the signature, changing nothing.
2. `AgentInstallPlan` with such a version plans a re-link, no download: `AgentInstallAction` keeps its shape (no new field, the signing
   vectors stay), with `installer = "kept"`, `url`, `archive_path` and `signature_key` empty, `sha256` the program file's SHA-256 as the node
   reads it now (refused, `agent.install.not_offered`, when it is no longer the recorded one), `target_dir` the kept folder,
   `change = GO_BACK`. The window shows "kept on this machine" where it shows the source, and refuses a plan for another agent or
   version than it asked about.
3. It is approved as item 6 says (named outright, signed as `GO_BACK`). Under the install lock the node plans again from the list and
   reads the program again: bytes changed since the plan are refused. It runs the entry's `verify`, reads the hash once more, then moves
   the launcher and `current`; a failure puts the launcher back and never removes the kept folder. What a re-link proves: the bytes are
   the ones the person's signature names and the ones recorded when the entry's current publisher's release was installed, and they
   pass `verify` now; that the record itself is true rests on the folder being the owner's own, as for every installed version.

## Amendment B: who signs the first-party agent list, and how a machine gets it (2026-12-03, M2.9)

Status: Accepted: the release key (A), shipped in the release and offered by the hub (the maintainer, 2026-12-03: "K1-K23 arsındaki her şeyi tek tek onaylıyorum", decision K12)
Date: 2026-12-03
Built: the release key (A) and the release side of the node: the release workflow signs the list (`agora-agent-list`), `agora update`
keeps it, `agora hub releases add` keeps it beside the manifest, the node offers from it when the owner keeps no list, and `agora
doctor` reports its days left (`docs/specs/agent-packages.md`, "The first-party list", t-948); and the hub offering it (B): a node's
`ReleaseList` answer carries it (`ReleaseEntry` fields 8 and 9), and a node asks once a day.

Proposed by agent-86 with agent-113's recommendation, for the maintainer. Nothing is built on it until it is accepted: today a machine
installs only from a list the owner added there (`agora agent source add`), and `scripts/build-agent-list.sh` assembles the first-party
list's payload from reviewed entries (deterministic, checked as a node checks it) but signs nothing.

**Question 1: which key signs the first-party list.**
- *A. The release key* (`docs/security/release-key.pub`, ADR-0019/0034; `docs/specs/agent-packages.md` already names it for the
  first-party list). One root to guard, already pinned in every program (`release::BUILT_IN_KEY`) and already able to replace the
  program itself, so it gains no new power. It is an ssh-ed25519 key used through sshsig, so the first-party list is signed in the
  release step with `ssh-keygen -Y sign -n agora-agent-list` over the payload, and the node checks that signature with the pinned
  release key under that namespace: a release signature can never pass as a list signature, nor the other way round. The list's own
  version, expiry and every entry check stay as they are; a list the owner adds (`source add`) keeps its own envelope and root key.
- *B. A dedicated agent-list key.* A compromise of one key does not give the other. But it is a second root to keep offline, rotate and
  pin in every program, and the release key can already replace the program that enforces the list, so the separation buys little.
- **Recommendation: A.**

**Question 2: how a machine gets the first-party list.**
- *A. Shipped in the release.* The signed list is a file of each release (beside the program, as the release manifest is). A machine
  takes it when it runs that release. Simple; the list moves only with releases.
- *B. Also offered by the hub.* The hub may keep a newer signed list (`agora hub releases add` keeps releases there already) and offer
  it to its machines. The node verifies it itself against the pinned release key, its expiry and its version (never lower than the
  one it took: `list-state.json`), and never takes it on the hub's word.
- *C. Fetched by the node from a URL.* Rejected: it adds network egress from every machine and a party that can serve stale lists,
  for nothing B does not give.
- **Recommendation: A, and B on top.** A list the owner added on the machine stays the machine's source when there is one (the owner's
  own choice, ADR-0142 as built).

**Threat-model effect** (added to T96, and T52 and T54, when built):
- The release key's compromise now also lets an attacker propose agent installs, which it could already do by replacing the program;
  each install still needs the owner's signed plan on the machine (ADR-0142), so nothing installs without the owner.
- A compromised hub can withhold a newer list or offer an older one; the node refuses one below the version it took and one past its
  expiry, so the hub can delay a list but not forge, change or roll it back. It cannot install anything.
- A reviewed entry that is wrong (a bad hash, a hostile package) is caught only by review: the assembly refuses what a node would
  refuse, never a well-formed but hostile entry. The list stays a reviewed pull request, as ADR-0092 decision 6 says.

## Consequences

- `schema/agora/v1/commands.proto` gains three commands and their results; `events.proto` one event; one capability;
  sixteen error codes; one signing domain with fixtures. All additions, no change of shape (append-only).
- The node needs its signed list where it can read it without a person typing (today `agora agent install` takes the list file as an
  argument): the list the owner adds stays a node-local action (`agora agent source add`, ADR-0087), never one from the hub.
- The window's "Add an agent" (t-397) is built on these messages after approval, with screenshots in both themes.

## Alternatives

- **Sign the whole action instead of its hash.** The same strength with a longer signed text; the hash keeps the signed bytes small and
  the card can still show every field, since the node sends them.
- **One command that plans and installs.** The person would sign something they have not seen; ADR-0087 item 4 forbids it.
- **Let the hub keep the list.** ADR-0087 keeps the list a node-local source; a hub that could change what is offered could only show a
  wrong button, never sign, but it should not choose what is offered either.

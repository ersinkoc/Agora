# The hub offers the detection-rule list: schema supplement, for the maintainer's decision

blackview/agent-192, 2026-12-06, ADR-0117 step 6 S4, at agent-191's request. Queued behind ADR-0161's and ADR-0086 E's schema
steps. The change is additive only: two fields on `ReleaseEntry`. No published message changes meaning or shape, and there is no
new message, capability, error code or signing domain (the namespace `agora-detection-rules` is
[ADR-0117](../adr/0117-screen-detection-confirms-idle-keeps-blocked-and-reads-anchored-regions.md) Amendment A's, already accepted).

**Why.** Under Amendment A, a release publishes the detection-rule list (`agora-detection-rules.json` and its SSHSIG by the release
key). A machine takes the newer rule sections for a built-in kind without a new program. A list from the release the machine already
runs changes nothing, because its built-in manifests are that release's. So the list is only useful when it reaches a machine whose
program is older than the newest release, and that machine's hub is the one that has it: `agora hub releases add` keeps the release,
and the same steps S1 to S3 keep the list beside it. Without this step, the list reaches a machine only together with a new program
(`agora update`), when it is no longer needed.

## The fields

These go on `ReleaseEntry` (`schema/agora/v1/release.proto`). The message ends at 9, `agent_list_sig`, and no reservation in flight
names it.

1. `bytes detection_rules = 10`. This is `agora-detection-rules.json` exactly as published and as `agora hub releases add` kept it.
2. `string detection_rules_sig = 11`. This is its armoured SSHSIG under `agora-detection-rules`.

They follow the rules of `agent_list` (8) and `agent_list_sig` (9) exactly (`docs/specs/protocol.md`, "Node updates from the hub"):

- The hub sends them only in a node's `ReleaseListResult`, never to a window.
- They go only on the newest entry that has a list.
- They go only when the answer with them still encodes to less than the frame's payload minus 64 KiB. Otherwise both are empty.
- Room goes to the agent list first, then the rule list.
- A hub of 0.3.58 or older leaves them empty, which a node reads as "no list from the hub".

## The node's side (S2's code, no further schema)

- **When it asks.** The node already asks `ReleaseList` about two minutes after it starts, then every 24 h. It reads the two fields
  only while its policy says `manifests.updates = on` (off by default). The hub cannot turn that on.
- **What it keeps.** It keeps the list only when the list opens under its own pinned release key, the namespace and its own rule-list
  record (`verify_rules_list`): not older than the newest it accepted, unexpired, and at most a day ahead of its clock.
- **When the list is refused.** The refusal is a line in its log, once per release and reason, and the kept list stays as it was. A
  refused list never stops the built-in manifests from loading.
- **What it applies.** The node applies an entry only over a built-in kind, only when the entry is newer and its `min_engine` is
  supported, and only the rule sections. A file in the manifests folder still replaces the whole kind.

## Security

**Hub and mirrors.** A compromised hub or mirror can withhold the list, or offer an older one, which the record refuses. It cannot
forge or change a list, and it cannot make a node that did not opt in take one.

**Release key.** A stolen release key could ship rules that make a blocked agent read as idle on machines that opted in. It can
already replace the program, so the key's custody (ADR-0019) remains the control (Amendment A, point 5).

**Bounds.** The list is at most 256 KiB, under the agent list's 1 MiB, and the frame bound above applies to both.

## Tests and fixtures

- **Golden fixture.** `schema/fixtures/rules-list-hub/`, a `ReleaseListResult` carrying both fields. It is added, never edited.
- **Hub.** The answer carries the newest list only to a node and only when it fits. A window's answer never carries it.
- **Node.** It keeps a list from the hub only with the policy on. It refuses one below its record, one signed under
  `agora-agent-list`, and one from another key. An empty pair changes nothing.

## Order

S1 opens and applies the list. S2 is the node's layer, its policy, `agora doctor`, and its keeping of a list it was handed. S3 is the
release side, and `agora update` and `agora hub releases add` keeping the list. This step comes after S3, once the maintainer says
yes.

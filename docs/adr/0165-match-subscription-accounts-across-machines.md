# 0165. Match subscription accounts across machines
Status: Proposed
Date: 2026-12-10
Board: t-5514

Not accepted. Nothing here may be built until the maintainer accepts the design and explicitly approves the additive schema.

## Context

Usage shows a plan card for a tool and an owner-named group, with the freshest eligible observation for each window. Observations
without a unique group appear by tool and machine. A reading gives a shared figure for the tool on that machine. The owner can put
the same account into one group across machines today.

[ADR-0091](0091-plan-limits-of-subscription-agents-are-shown-from-the-tools-own-output.md) reports a tool, machine, window, percent,
source, and the observation and reset times. Its allow-list excludes account data. The signed default-login reply in
[ADR-0149](0149-show-the-default-subscription-account-on-its-machine.md) describes the machine's current login. A reading can come
from an older login or from a separately launched account. [ADR-0156](0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md)
keeps project routes under the owner's explicit groups and sharing choices. Automatic matching would require a separate source of
account provenance tied to each reading.

## Proposed decision

1. **Establish which account produced a reading.** Enable a provider only after verifying that its supported local tool output
   exposes a stable account identifier that the machine can tie to the reporting run or observation. If a single account can have
   distinct subscription limits, the tool must also distinguish the relevant plan scope. Treat an absent, ambiguous, or unverified
   association as unknown. Leave a machine-wide observation unassociated when it mixes accounts. The current login and local
   account labels cannot establish provenance. Keep the existing owner-named groups available.
2. **Derive the same opaque value on participating machines.** The owner opts in and provisions a distinct, random 256-bit secret
   out of band to each participating machine. The secret lives in that machine's local secret store. Each machine uses HMAC-SHA-256
   with a versioned domain label and an unambiguous encoding of the provider, stable account identifier, and any verified plan scope.
   Only the result and a non-secret key generation identifier may leave the machine. Separate secrets prevent matching across
   deployments. A plain or publicly salted hash of an email would allow guessing. The design keeps raw identifiers, email, provider
   output and credentials on their machines, with no credential-file probing or calls to unsupported provider endpoints.
3. **Keep the match within the owner's Usage view.** The node must deliberately enable reporting under its own policy. Use an
   additive capability and a separate account-attributed observation based on the bounded ADR-0091 reading, with the opaque match
   value and its generation. Publish only one current bounded reading per machine, tool, match and window through an owner-scoped
   channel. The hub validates the authenticated machine, field sizes, time bounds and rate. Project and mesh views continue to use
   ADR-0156 sharing and owner-assigned routes. An automatic match confers no access, placement preference, or task-move authority.
   Clients may match current observations only within a generation and supported provider. An explicit owner grouping takes
   precedence for display while preserving the original shared figures and their source machines.
4. **Bound retention and support withdrawal.** Keep match values in a bounded live hub table with a fixed maximum lifetime agreed
   during schema review. Exclude them from durable events, backups, logs, audit payloads and telemetry. A machine or owner can
   withdraw its live associations, with expiry covering an offline machine. Rotate by provisioning a new secret and generation
   locally. Retire the old generation, remove its live associations, and leave machines on different generations ungrouped until
   they report again. Older nodes and windows can keep using machine readings and owner groups.

## Threat-model changes to review with the schema

- **T50, untrusted tool output.** A hostile or unrelated usage file must not supply the account value used for matching. Use the
  separately verified local association for that run or observation. Test login replacement, resumed runs, separately launched
  accounts, mixed observations and crafted output containing personal data.
- **T117, scoping and policy.** Keep automatic matches out of project, mesh, plugin and viewer responses. A hub cannot opt a machine
  in or change its local policy. Test rotation, withdrawal, old generations and reconnect. Verify that raw identifiers and match
  values stay out of durable exports, including failure logs and backups.
- **New threat, correlation and false matching.** The hub can learn equality and which machines share a value within a deployment.
  A compromised participating machine with the shared secret can compute values for candidate accounts or forge a claim. A
  compromised hub can misrepresent what it displays. Machine authentication constrains which machine can submit a reading. The
  match is a display hint from participating machines and never proof of entitlement. Secret isolation, limited retention and
  owner-only visibility bound correlation. A compromised deployment secret requires rotation on every participating machine.

## Questions for the maintainer

- Which providers can establish run-bound account and plan scope through supported local output? Require evidence per provider
  before offering it. Keep owner groups as the fallback.
- How should owners provision the matching secret on several machines? Start with explicit local provisioning. A shared
  provisioning flow would need its own device-trust review.
- What is the maximum retention and per-machine cap? Start with at most seven days and the existing 64-reading ceiling per
  machine, with earlier removal on withdrawal, expiry of the reading, or generation retirement.
- Should matches ever affect route advice? Keep them out of routing in this decision. Any later change to route advice needs
  separate maintainer approval and policy review.

# 0149. Show the default subscription account on its machine
Status: Accepted
Date: 2026-12-03
Accepted: 2026-12-03 (the maintainer replied “devam et” to the explicit request for approval of ADR-0149 before pushing the implementation to main).

## Context

The owner wants to see which Claude Code login each machine uses alongside its subscription limits.
ADR-0134 decisions 3 and 4 currently expose only the status and the owner-chosen label of named
accounts. Installing Claude Code and signing in normally does not create one of those accounts.
The window cannot tell which existing Claude Code login a machine uses.

On blackview, Claude Code 2.1.334 returned `loggedIn: true`, `authMethod: "claude.ai"` and an
`email` string from `claude auth status --json`. The check verified the presence and type of the
email without recording its value. Claude Code documents the
[status command and its authentication methods](https://code.claude.com/docs/en/cli-reference).
It does not return the subscription usage windows. Those come from
[the status line](https://code.claude.com/docs/en/statusline) under ADR-0091.

## Decision

1. Show the machine's default Claude Code login and its latest reported plan limits in Usage.
   The machine's default is the CLI configuration the node launches with when no named account
   is selected. It describes the node's OS user and configuration, even when no agent is running.
   A named account remains identified by its owner-chosen label.
2. Run the CLI's read-only status command locally, from a node-owned working directory, with
   the same executable resolution and default configuration root as a normal launch. Use a
   manifest-declared probe and the existing status check's concurrency, deadline and cache
   bounds. Parse only the fields needed for coarse status and a bounded email string from a
   successful `claude.ai` login. Omit the email for other authentication methods, including
   API keys, or whenever the response is absent, invalid or ambiguous. Discard stdout and
   stderr after the check. Never read or transmit a credential, configuration path, provider
   organization identifier or raw login output.
3. Add a capability and a signed, read-only request and response for the default login.
   A hub owner using an unrestricted trusted device can request it for a visible machine.
   Bind the signature to the node, agent kind and operation, with the same expiry and nonce
   checks as the ADR-0134 account-list request. The hub relays the reply to its requester and
   must not store the email, include it in events or snapshots, or send it to a member,
   viewer, project-scoped device or mesh agent. Older nodes show the login as unavailable.
4. Keep ADR-0091 observations machine- and tool-scoped. The Usage panel labels them as the
   machine's latest reports, independently of the current login. A login change, an older
   running session or sessions using other accounts can prevent proving that the figures
   belong to the displayed login. Account-specific quota attribution requires a verified
   provenance mechanism and a separate decision. Missing quota stays unknown until reported.

## Verification

With fake commands, cover a signed-in subscription, signed-out CLI, API key, unsupported
version, malformed or oversized output, timeout, and distinct default profiles on two nodes.
Show that a member, viewer, scoped device or request with a substituted machine or replayed
signature cannot read the email. Verify that neither the provider email nor raw output lands
in logs, events, snapshots, or the mesh. Verify the default launch and probe agree on the
configuration directory on Linux, macOS and Windows before enabling the probe there.

## Built

The node checks decision 3's owner itself (t-832 F1, 2026-12-03): it answers the default login, and the list of kinds, only to a
device marked as the owner's own in `trusted-devices.owners` (ADR-0086 step 2) with the key it is trusted with now, and refuses any
other with `auth.forbidden` (`action: default_login`), so a compromised hub cannot relay another person's unlimited device's
signature. A co-owner's devices are not marked, so the node refuses them although the hub forwards an unscoped owner's request; the
open decision "Co-owners and the hub record" (`docs/backlog/follow-ups.md`) covers both.

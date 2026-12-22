# ADR-0179: Keep the chosen conversation and launch settings across starts

Status: Accepted
Date: 2026-12-14

## Context

Issues #1284, #1285 and #1290 share a failure of continuity. An interrupted agent loses settings. A terminal conversation switch leaves the ledger behind. A deliberate close loses the route back to the same agent.

## Decision

1. Amend ADR-0060 A and ADR-0062 decision 4 for model and effort. Revalidate each saved setting against the current manifest and policy on resume. Report omissions. Keep permission choices subject to fresh signed confirmation and current node policy. An automatic resume still asks.
   (Note, 2026-12-22, t-13273: the provider, a launch setting since t-10413, is given back in the same way. When it cannot be, its model is not given alone.)
2. Amend ADR-0118 decision 6 only after capturing the top-level session change event for each supported kind. Accept resume or clear only from the verified main run, in its checked folder, with exclusive ownership of the new conversation. Reserve the new identity and persist the ledger before releasing the old one. On ambiguity, retain the previous binding, expose a mismatch and offer the folder picker. Never claim a missing conversation was restored.
3. Add a negotiated, signed restart command for an ended directory agent. Bind the request to the last run, machine, project, folder, kind, settings, options and choice of last or new conversation. Recheck under the start reservation. Preserve id and name. Offer the previous role through the existing team confirmation only when still eligible. Forgotten agents cannot be restarted by id.

## Consequences and checks

Older nodes retain the existing picker. Test concurrent starts, stale requests, nested sessions, a missing file, a changed policy, interrupted ledger writes and an occupied role. A failed start must leave the ended record available.

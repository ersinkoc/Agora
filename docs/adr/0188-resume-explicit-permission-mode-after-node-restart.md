# 0188. Restore an agent's explicit permission mode after a node restart

Status: Proposed
Date: 2026-12-16

The node's session ledger already records the launch choices and whether the agent started in a mode that skips permission prompts.
On a cold resume, the supervisor reconstructs both terminal and structured agents with an empty launch choice. This implements
[ADR-0060 Amendment A decision 6](0060-agent-session-ledger-and-resume.md#amendment-a-accepted-2026-11-15-an-agent-that-was-working-carries-on-after-an-automatic-resume)
and [ADR-0062 decision 4](0062-agora-up-brings-a-machine-back.md). The owner now wants the same interrupted agent to come back in the
permission mode it used before the machine shut down, subject to the node's current policy.

## Proposed decision

1. Apply this only to the same interrupted agent when the node brings it back at startup or the owner resumes it from that
   interruption. Start again, a new agent, and a resume initiated by another agent keep their existing permission rules. A
   process the holder can reattach keeps the mode of that existing process.
2. The node uses a durable record of the mode actually in use before interruption. For a terminal launch option, resolve the
   recorded option ID in the current manifest and apply it through the normal resume argument builder. For a structured session,
   use the current manifest's launch options and the adapter's supported session controls. Keep the existing guard on structured
   sessions until the adapter has reported a mode the node permits. Keep only the mode and declared option identifiers needed for
   this decision in the ledger. Entries without an explicit mode use the ordinary asking path.
3. Re-evaluate the node's current `skip_permissions` policy and actual confinement before bringing back a mode that skips prompts.
   The node's policy and current authorization checks have the final word. If they refuse that mode, resume in asking mode and
   show the owner the reason. When an integration cannot safely enter asking mode, leave the session offered with the reason.
   Apply these decisions before sending a carry-on prompt or any other resumed work.
4. Report the effective mode in the window. Prefer the existing protocol fields and diagnostics. Any required new protocol field
   or message needs its own schema approval. The existing integrity rules for approvals, helper grants and surviving processes
   continue to apply.

## Acceptance

Use fake agents to stop and start the node, resume the same terminal and structured sessions, and assert the resulting
mode and window state. Cover a node that still allows the previously recorded mode, a node changed to forbid it, and
`confined_only` with and without effective confinement. Include an older ledger entry, a removed option, and an adapter
that cannot safely switch to asking. On acceptance this decision supersedes the restart permission-mode rule in ADR-0060
Amendment A decision 6 and ADR-0062 decision 4 for the resumes described above.

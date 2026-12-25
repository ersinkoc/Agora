# ADR-0182: Choose a signed system prompt for an agent

Status: Accepted
Date: 2026-12-14

## Context

Issue #1288 asks for reusable, versioned instructions across starts. A first message lacks that lifetime.

## Decision

Add a signed project or global item under ADR-0122 with name, description and bounded text. Bind its scope, digest and version to a signed launch and the ledger. An individual edit creates a private signed revision. Keep the original revision on resume. An explicit confirmed restart may select a new revision. A role may suggest an owner-selected revision without changing permissions.
A manifest declares append support and the verified behavior on resume. Hide unsupported choices. Show the effective revision, preview and full text. If the tool retains an earlier prompt, show that fact and require a new conversation for an immediate change.

## Consequences and checks

Requires new negotiated messages and the continuity decision. Test untrusted authors, missing revisions, scope changes, long prompts and restarts. Prompt text never grants a capability or changes node policy.

Claude Code receives the text in the process arguments through `--append-system-prompt`.
Other processes running as the same user may read it, and on Linux every user of the machine, unless `/proc` is mounted with
`hidepid`. Keep secrets out of instructions.
A private revision limits sharing through the library. It does not hide the text from the local account.

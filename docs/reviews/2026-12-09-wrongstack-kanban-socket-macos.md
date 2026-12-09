# WrongStack's confined kanban socket on macOS (t-5285)

On 2026-12-09, macOS 27.2.1 (arm64) ran WrongStack 1.8.5 (ACP API 0.1.10, Bun 1.4.5) on an isolated Agora 0.3.63 node.
Each run used `sandbox = worktree`, an isolated profile, a copied executable and an OpenAI-compatible fixture on `127.0.0.1`.
The ACP test manifest permitted the fixture's single read-only `workspace_status` tool call. No provider account was used.

## Baseline controls

| Fixture | Result |
| --- | --- |
| `HOME` outside a short `TMPDIR` | WrongStack created and used its kanban socket under the agent's private temp. Two model requests completed around the tool call. The node recorded `working` and `idle` as reported states. |
| `HOME` nested under the same short `TMPDIR` | The same turn completed, including the tool result and two model requests. |
| `HOME` outside `TMPDIR`, with only `TMPDIR` lengthened to 60 bytes | WrongStack logged `WRONGSTACK_HQ_KANBAN_SYNC_FAILED` naming a 128-byte socket path. It sent no model request. The node still recorded `working` followed by `idle`. |

`sandbox_check` confirmed confinement of the ACP bridge, the WrongStack process and the kanban daemon in the successful control.
The daemon held the expected Unix socket in its private temp directory. A separate local `AF_UNIX` bind check, outside the
sandbox, accepted an 88-byte fixture pathname and rejected a 131-byte pathname as too long. The long-path run reproduced the
symptom without changing confinement permissions. The scratch processes were stopped.

## The default temp root

The Mac's default temp root is 48 bytes before its trailing separator. The original t-5277 pathname totaled 113 bytes: 48 for
the root, 3 separators, 25 for Agora's worktree folder, 8 for WrongStack's helper folder and 29 for the socket filename. That
exceeds `sockaddr_un.sun_path`'s 104-byte field. An eight-byte Agora folder brings the same pathname to 96 bytes, leaving seven
usable bytes before the terminating NUL. The root and its confinement policy stay the same.

The fixed node on the same Mac used the default temp root and created the measured 96-byte kanban socket. WrongStack completed
two model requests around its own `workspace_status` call. The node recorded `idle`, `working` and `idle` as reported states and
logged no kanban sync warning. The scratch processes stopped after the run.

This verifies the [ADR-0083](../adr/0083-a-confined-agent-reaches-only-the-unix-sockets-it-is-given.md) allowance for the agent's
own private temp on the tested path. The path-length limit still applies to a longer custom temp root or a helper with a longer
suffix. The naming change applies to new starts. Failed starts leave any legacy temp folder in place. Removing the worktree
cleans up both names, and the automatic program-directory allowance refuses both formats.

## Regression checks

The compact-name auto-grant assertion failed when run against the baseline. The node tests check that both name formats stay out
of program-directory auto-grants, that a failed start preserves the legacy directory and that worktree removal cleans up both
names. The confined-agent integration tests check that the assigned temp path is writable and that another agent cannot list or
write it.

On macOS 27.2.1, the 0.3.64 main base with the fix passed 1,969 node tests and 208 platform tests, with 15 ignored. Workspace
Clippy with `-D warnings` and `cargo fmt --all -- --check` passed.

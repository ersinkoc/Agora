# Unix terminal holder link evidence audit (t-4657)

The audit found two private-file handling issues. The node followed a symbolic link at `run/hold.key`. The front door also read
the holder's identity through a link in its note path, which could select a different home's holder for shutdown. Both readers now
refuse those links and check the regular file on the open handle. [Holder link specification](../specs/holder-link.md)

## Scope and trust boundary

Reviewed the holder's admission and request dispatch, the node's holder client and process watch, the Unix socket identity checks,
and the files used for the proof, status and shutdown. Tests used disposable homes, synthetic keys, and the repository's fake
processes and protocol fixtures. The live node and agents were outside the audit. [ADR-0079](../adr/0079-a-terminal-holder-keeps-agents-alive-when-the-node-stops.md)
· [ADR-0137](../adr/0137-the-node-proves-it-reached-its-own-holder-by-a-key-in-the-run-folder.md) · [Threat model T47 and T79](../security/threat-model.md)

| Question | Evidence and result |
| --- | --- |
| Who is admitted to `hold.sock`? | The Unix socket is `0600` in a `0700` run folder. The holder checks kernel credentials before reading a request. Admission needs the same UID and the lock's live PID and start time, or the live lock holder's direct node child. The admission test covers an unrelated same-user process, a grandchild, a stale lock, and the branch for a different UID. The last case uses synthetic credentials. [Admission](../../crates/agora/src/hold.rs) · [Kernel credentials](../../crates/agora-platform/src/unixhold.rs) |
| What can a connected peer do? | Admission precedes `Hello`. `Attach` is required before PTY, pipe or start operations. An attached node can request launches by design. `StartPipe` checks the ID's byte length, nonempty arguments, uniqueness and room before starting. The holder pipe tests cover a valid 256-byte ID and refusal above that bound, an older link, and malformed or oversized frames. [Dispatch and launch](../../crates/agora/src/hold.rs) · [Pipe tests](../../crates/agora/tests/hold_pipes.rs) |
| Can a different endpoint be mistaken for the holder? | The client checks the UID and PID from the connected socket and opens a watch with the claimed start time before attachment. Version 3 also checks the proof. A change to the pathname after connect leaves that stream connected to the original peer. At normal startup the private-directory check refuses a link at the run folder itself. The PID notes do not select the connection. `hold.link` is version evidence for diagnostics, while `down --agents` checks `hold.pid` against the live process start time. Test fixtures cover a mismatched endpoint PID and a stale start time in the diagnostic note. F465702 covers the separate shutdown note path. [Holder client](../../crates/agora-node/src/holder_link.rs) · [Holder notes](../../crates/agora-node/src/holder_note.rs) · [Directory validation](../../crates/agora-platform/src/unix.rs) · [Shutdown command](../../crates/agora/src/frontdoor.rs) |
| Can the key or a prior proof be reused? | The holder creates random key material per start and writes it as a private file. The proof covers a fresh nonce plus the PID and start time. Tests check that changing any one of these inputs invalidates the proof. Same-user unrestricted processes have access to their own private files under this model. F465701 found that the reader accepted a link placed in that directory. [Proof and key reader](../../crates/agora-node/src/holder_link.rs) · [Proof tests](../../crates/agora-node/tests/holder_link_proof_format.rs) |
| Can a version mismatch bypass v3? | Explicit version mismatch can cause a new Unix connection to a legacy holder. A v3 proof failure ends the attempt. Every accepted legacy connection still checks the kernel peer identity and current process start time. A genuine v3 holder answers a v3 hello with a challenge proof. The compatibility tests exercise the legacy fallback, which relies on the private run folder per ADR-0137. [Negotiation](../../crates/agora-node/src/holder_link.rs) · [Compatibility tests](../../crates/agora/tests/hold_pipes.rs) |

## F465701 — The key reader follows a symbolic link

The regression used a regular 32-byte file and a link to it inside an owned temporary directory. The regular-file control worked
both before and after the patch. Before the fix, the link also supplied a key. The old reader used `metadata` followed by a
separate `File::open`, so the type check and read could also inspect different objects.

The shared small-file reader refuses a link in the key's place, checks the file type on the open handle, and bounds the read at 32
bytes plus one to detect growth. The fix is low-severity
hardening inside the existing same-user boundary. There was no observed access across users or out of a confined process. On
Windows, the holder writes an ordinary private file and atomically renames it over the old key. The shared reader's reparse-point
flag applies to the key itself. A junction elsewhere in the path does not change this read. [Private file writer and link-free reader](../../crates/agora-platform/src/lib.rs)
· [Windows file open](../../crates/agora-platform/src/windows.rs)

## F465702 — The holder PID note reader follows links

In a disposable home, the note reader accepted the test process's own identity through a linked `run` directory and through a
linked `hold.pid` file. The same test accepted the plain path and refused a note that named an incorrect process start time. It
only read the note. The front door uses that identity to decide which holder to stop. Its separate role shutdown path already
refused a linked run directory before stopping a role. [Holder identity reader](../../crates/agora/src/hold.rs)
· [Front door shutdown](../../crates/agora/src/frontdoor.rs)

The fix opens both path components relative to the selected home without following links and limits the regular-file read. This is
low-severity defense in depth for the stop path. Status and doctor also use the shared PID note reader. Their legacy agent count
must match the PID and start time from the negotiated-version note. The audit did not exercise a real PID reuse event. The
stale-record fixture checks the start-time mismatch directly. [Shared note reader](../../crates/agora-node/src/holder_note.rs)
· [Platform path reader](../../crates/agora-platform/src/lib.rs)

## Validation

- macOS baseline. The key regression failed after its regular-file control passed. The identity note regression failed after its
  plain-path and stale-start controls passed. The unchanged tests passed once the link checks were added.
- macOS crate sweeps. `cargo test -p agora-node --no-fail-fast` passed 1,937 tests (12 ignored) after the key-reader fix.
  `cargo test -p agora --no-fail-fast` passed 864 tests (8 ignored) after fixing the shutdown reader and before sharing it with
  diagnostics.
- Final macOS diff. `cargo test -p agora-node --lib holder_` passed 14. `cargo test -p agora --bin agora` passed 403 (1 ignored).
  The `hold`, `hold_pipes`, `hold_node`, `hold_node_pipes`, and `front_door` integration targets passed 98 combined. The verifier
  for each finding passed three times. Workspace Clippy with `-D warnings`, formatting, the docs check and the whitespace check
  passed. The two focused commands passed 15 tests after the serde lockfile update at `8a849f4fc`, and workspace Clippy passed there.
- Linux. On an export of `733a43b8d`, the test-only patches produced one failure per finding, with the regular-file, plain-path
  and stale-start controls passing. With the full patches, the key tests passed 2/2, the CLI identity note test passed 1/1, and
  the legacy count test passed 1/1. Both patch checksums matched the reviewed source.
- Windows. `cargo check -p agora-node -p agora --tests` passed on `x86_64-pc-windows-msvc` with both patches applied to an export
  of `733a43b8d`. `cargo test -p agora-node --lib holder_note` passed the legacy count test, including the stale-start case.

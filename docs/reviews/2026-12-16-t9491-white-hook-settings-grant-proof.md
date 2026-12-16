# WHITE proof for confined Windows hook settings

This procedure covers [t-9491 and ADR-0050 Amendment D](2026-12-16-t8590-windows-hook-settings-file-grant.md). Record the source revision, patch digest, Windows build, filesystem and test results. Use a disposable node home on local NTFS, a fake terminal agent and synthetic credentials.

## Platform checks

Run these checks using the leased patch and record both commands' output.

```powershell
cargo clippy -p agora-platform --all-targets -- -D warnings
cargo test -p agora-platform --lib hook_ -- --nocapture
```

The Windows unit tests open with the production restricted token under impersonation. Check that the deliberate lock on the settings file refuses an owner rename and that releasing it permits the rename. Check that a protected file is readable under the intended SID and that removing the grant restores the denial. Compare the sibling DACL and confirm that a second SID's entry survives the first SID's cleanup. The expected effects include the original owner, integrity label, ACL protection flags, and unrelated ACEs retaining their values.

## Restricted job and recovery

Use the production token builder and ConPTY job creation path in the proof harness. The harness must create the fake terminal process suspended, assign it to the dedicated job, install the grant, and resume the process only after installation. Keep one job handle in the harness and record its active-process count. Use a fake agent that starts a child in the same job. Give the agent and its child paths, never open file handles. Capture the probe results through the test terminal.

| Case | Expected observation |
| --- | --- |
| Before grant, during grant and after teardown | The agent and its child can read the settings during the grant. A fresh restricted probe under the same SID fails before installation and after cleanup. |
| Effective permissions | Both processes are denied directory listing, sibling and other run settings reads, synthetic credential reads, content writes, rename, delete, ACL change and access through an alternate data stream. A process using a second launch SID cannot read the first launch's file. |
| Exact grant | Record the leaf and ancestor volume and file IDs. Compare owner, DACL, integrity label and inheritance before and after each grant. Look for an explicit non-inheriting leaf read ACE and separate traverse and metadata ACEs on the required ancestors. |
| Links and replacement | Refuse a junction, a file reparse point, and a hard-linked leaf. Try to replace the file and move a protected ancestor with the owner's ordinary token while the grant holds its handles. After releasing the handles, change the name to refer to another object and check that recovery leaves that object's ACL intact. |
| Partial application | Inject an error after the first ancestor grant while the fake agent is still suspended. Confirm the applied prefix is rolled back. If rollback also fails, check that the pending record remains and that a grant using the same SID is refused. |
| Same SID still active | End the initial terminal process and leave its child in the job. A cleanup attempt and another grant with the same SID must fail. Terminate the old job, observe its active-process count reach zero, and repeat cleanup and launch. |
| Recovery after a crash | Interrupt the harness before it records job end. Recovery must retain the pending record and refuse another grant for that SID when it cannot prove the previous job ended. Repeat after it records job end and before cleanup completes. Recovery must remove only matching ACEs on the recorded objects and be safe to repeat. |
| Unrelated entries | Apply another explicit ACE between two grant operations in the protected fixture, then remove the first grant. The other ACE must survive. Keep independent writes to that fixture out of the interval when the node reads and replaces its DACL. |

Preserve the proof output with the test revision and list any cases that could not be exercised. The production hook report is a separate check for the launch wiring. Once that wiring has been approved, run a supported Claude build in the synthetic workspace and verify that the generated settings load and the expected report reaches the node.

The launch integration must end the suspended trial job after an installation error and use a fresh SID for any fallback. It also needs a startup sweep using verified job-end evidence. Without a sweep, repeated crashes can leave grants for different SIDs on the common hooks directory until its DACL fills. A pending record stays quarantined when job-end evidence is unavailable. An identity mismatch keeps that record for diagnosis because the original file may have been moved and can still carry its grant.

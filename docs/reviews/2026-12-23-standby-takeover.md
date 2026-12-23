# Manual standby rehearsal on Linux (t-13685)

On 2026-12-23 three disposable Debian 13 containers ran the published 0.3.95 binary on a Docker internal
network. A ran the original hub, B kept the standby copy and C ran agents. Each had a separate home and no
systemd. A separate headless browser allowed the test hub's certificate. The agents were test adapters.
No public addresses, real accounts or external services were involved.

## Commands and checks

Use the real machine names and addresses in place of A, B and C. These are the checks for **manual** takeover.
The [guide](../guides/add-a-machine.md#let-a-machine-keep-a-standby-copy) explains the prompts.

| Where | Command or action | What to check |
| --- | --- | --- |
| A | `agora --ui none`, choice 1, y, Enter | Listening on the network |
| A, then B | `agora pair open`, then `agora join A:7443` on B | Compare the fingerprints and numbers before approval. Repeat for C |
| B, C | `agora --ui none`, Enter | `agora hub machines` on A lists both online |
| A | `agora web`, compare with `agora hub fingerprint`, confirm the address | `agora hub record` says “Saved address” with a network address. Neither a following copy nor a terminal sign-in alone produced this |
| A | `agora tui` as owner, quit with q, then `agora hub standby allow B` | `agora hub standby list` shows B allowed |
| B | `agora hub standby enable` | The copy starts |
| A, then B | `agora hub login`, then on B `agora tui --hub A:7443 --ca ~/.agora/link/ca.pem --code CODE` | Use a fresh private code and the screen password when prompted. Press v to read B's terminal fingerprint, then q |
| A, B, C | `agora node trust --from-hub --yes --fingerprint FINGERPRINT` for each verified signer | Check the browser in Devices and trust and B's terminal with v first. Trust only the matching devices |
| B | `agora status` | Saved address matches A. Copy following with committed position and age. A refused address can appear alongside a current copy |
| B, with A kept off | `agora hub takeover --from-standby --listen B:7443` | Read the age, lag and new addresses. Type the old name only if A really is lost. Keep the signed record file |
| B | If warned about removing the standby from startup, `agora hub standby disable` | Last copy kept. Do not delete it |
| B | `agora hub run --listen B:7443` | Leave this terminal open. In another run `agora hub fingerprint` |
| B, C | `agora node follow FILE` with the signed record on each | Compare B's fingerprint before confirming. `agora status` shows the new epoch and a connection to B |
| B | `agora hub login` | Open B's address with a fresh code and the existing password |

## What survived

The original container was killed at position 98 and stayed off throughout recovery. The first terminal closed
while the takeover was preparing. The next attempt refused the occupied hub folder. We kept it intact, chose
a fresh folder with `--hub-dir /home/first/recovery` and repeated that option on B's subsequent hub commands.
Lag was unknown on retry. The takeover reported readiness, then exited 1 when it could not remove the standby
from startup without systemctl. The separate disable command succeeded.

| Item | Observation |
| --- | --- |
| B, C | Both offline in the new hub at 38 s after loss. After following the file B connected by 58 s and both were online by 71 s. Times include operator delays |
| Agents | Two per machine retained their IDs. B's pending command still offered Deny and Allow. C's agent answered another prompt |
| Browser | The old tab showed Offline and could not answer the request. B required a new sign-in |
| People and password | Owner signed in with the previous screen password and a new code. The second account was still listed as viewer. Its own session was not tested |
| Board and chat | Shared card t-1, the Review column, the room message and unread indicator were present on B |

## When A came back

We repeated with separate two-machine networks, once with 0.3.95 and once with a build of 8df55ad64. B followed
the new record while A was still off. After 72 seconds we returned A to its original address and started its original
services. In both runs A was still serving its old state after 125 seconds. We then gave A the signed file with
`agora node follow FILE` and compared B's fingerprint. Without restarting anything, A reported stepping down by
54 seconds after confirmation on 0.3.95 and 55 seconds on 8df55ad64. We sampled roughly every two seconds.
A's hub log identified A's own node as the machine that delivered the new record. In the first three-machine run,
restarting A after following the record delivered it in the same second as startup.

We ran the same two-machine sequence with the retry and status changes on dfa45df57. B followed its new
record and A stayed off for 72 seconds. After A's original services started, we checked every two seconds.
At 16.83 seconds we observed the step-down in `agora status`. The process was still running. `agora hub record`
confirmed epoch 2 and the saved state. Nobody ran `agora node follow` on A in this run.

These are observations, not deadlines. Each following node runs its notification loop at startup and roughly once a
minute, but even a failed attempt defers that address for an hour on those builds. A browser session and a claim
of a higher epoch alone do not retire a hub. The hub checks the signed record before it steps down. The process
can stay running while it refuses requests. Check `agora hub record` for the step-down and the saved state.
The [manual takeover design](../design/hub-takeover.md) describes the separate connection.
Keep the old hub off in actual recovery. Do not start it to test whether notification works.

## Interrupted at the question

In a separate two-machine run on the same patched build we stopped only the takeover process with SIGKILL
while it waited for the name of the old machine. The destination was private (0700). It held `ca.key` (0600),
`ca.pem` (0644), `hub.db.from-standby` and `hub.db.takeover-look` (both 0600, 253,952 bytes each).
We saw no `hub.db` or signed record. A retry exited 1 and left all four files in place.

Those names alone cannot prove who created the files. A process could have stopped later, after installing the
database or signing the new record. Even a marker written before starting and removed after success could still
be present then. Keep the directory intact. Check for an existing replacement before retrying in a fresh directory.

An import uses a different check. In `hubcli.rs`, `hub_import` settles an interrupted database move before
checking for existing state. Under the database lock, `import_db` replaces its scratch file `hub.db.importing`.
The store uses `hub.db.moving` during replacement to locate the old database and its write-ahead log. A stray
file alone does not trigger the standby's empty-folder refusal. This comparison is from the code.

## Rehearsal after the preparation changes

In two isolated Debian 13 pairs the owner confirmed the address in a browser. We checked the old-name
question in a real terminal on B. In the first pair B had no destination. In the second it had a link to
a 0775 folder with a lock file, and another process kept that folder as its working directory. We killed
the first attempt at the question, used Ctrl+C at the same question on the second and confirmed on the
third. Each SIGKILL left one private 0700 attempt. Ctrl+C removed only the second attempt. Both retries
published the database, keys and record. The linked folder stayed linked and ended at 0700. We disabled
the leftover startup role separately. These pairs used the build under test on B and the preceding build
with web assets on A.

For unattended takeover we used the Linux integration fixture with a real original service and standby
on loopback inside a disposable container. The fixture supplied the result of a won round. We did not run
a voter election. A separate empty tmpfs was mounted at the destination before enabling the standby.
We stopped the debug command without unwinding after it installed `ca.pem`. The two CA files, a lock and
a private attempt remained. No database was published. With another simulated win, both `agora status`
and the unattended command identified the occupied folder and advised checking for an existing replacement.
The previous build refused to enable on an empty mount. When we linked the mount after enabling instead,
its retry named lag and its status named a missing address.

A stop just after installing `hub-record-epoch2.bin` left the record but no database. Before the startup
guard, starting there created an empty database and accepted loopback connections. A zero-byte database
had the same result. After the fix, neither case started a listener. Copies cut to 128 and 4,096 bytes
already failed to start and still did. The checks used the actual replacement database on the linked
tmpfs. We also repeated the missing-database case with the mount present from the start.

We did not simulate a power loss or a filesystem without both exclusive rename and hard links. Unit tests
selected the fallback methods directly. The window shows how to check locally while the standby is online.
It does not receive a reason for a local folder refusal.

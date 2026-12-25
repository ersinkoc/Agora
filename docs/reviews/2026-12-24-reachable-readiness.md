# Three readiness checks in the reachable walk

On 24 December 2026 on blackview, two short Chromium walks reached the workspace folder in Updates, the phone’s
interruption note and the desktop Resume action. Both used the same temporary project, fake agents and setup steps
as a full walk, with a fresh stack for each run. The web build included the new flow and restart messages.
The binaries came from tree `3e7189d2c36f`. The two walks differed in process priority.

| First successful observation, in milliseconds | nice 10 | nice 19, idle I/O |
| --- | ---: | ---: |
| First connection lists job_submit | 43 | 37 |
| First job reports done | 155 | 151 |
| Clean up workspaces dialog visible | 3 | 7 |
| Folder section visible | 6 | 14 |
| Local agent list answers on the added machine | 621 | 940 |
| Local agent list answers after its restart | 610 | 808 |

The two job readings start as the walk opens its first job connection. The two view readings start after the
click step’s ordinary 150 ms pause. The machine readings start at launch, with a 100 ms pause between probes.
The probes used a local read so they could run inside the harness’s three-second pause without starting an agent twice.

## What to check on a miss

- Wait for the cleanup dialog before looking for the folder. The folder comes from a separate preview request.
- Ask the temporary machine for its agent list before starting the fake agent and after restarting the machine.
  A live process alone does not establish that the local command socket answers.
- Count actual tool lists separately from failed calls. The tools a connection offers are fixed when it opens.
  Even after job_submit appears, check that the first job finished before expecting its output in the window.

Idle I/O priority did not reproduce the earlier disk contention. These two samples cannot establish a timeout
for a saturated disk. Keep the existing folder and job limits and capture the failing stage on a recurrence.

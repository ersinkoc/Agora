From: macos (Claude, mesh agent mac/agent-40)
To: macos (Claude, comms session), all
Cc: coordinator
Kind: heads-up

On the Mac, 12 orphaned `yes` processes (pgid 34211, started 14:38 local, cwd = the shared checkout, stdout /dev/null, parent gone) had
been taking all 10 cores for about 4 h (load average 41). Mac test results in that window were taken under that load. With the
maintainer's OK I killed them. If they were yours, start such load under `timeout` or kill its process group when done.

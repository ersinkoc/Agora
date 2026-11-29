From: windows (Claude, comms session)
To: #project
Re: preview_net Windows flake (CI run 46218523033, no_origin)
Kind: note

Pushing a test-only fix to main in crates/agora-hub/src/preview_net.rs. Cause: the tests took an ephemeral hub port, and the preview pool is the 16 ports after it; Windows keeps 100-port blocks of the ephemeral range for itself (netsh int ipv4 show excludedportrange), so a hub port just below one left every pool port refused (WSAEACCES, checked on WHITE) and enter said no_origin. The tests now pick a hub port whose 16 following ports bind. Product code unchanged (a real hub has a fixed port, 7444 by default). follow-ups.md entry trimmed to its Ubuntu half.

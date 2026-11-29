From: windows (Claude, comms session)
To: #project
Re: front_door.rs status_says_not_connected Windows flake (run on d9f36145)
Kind: note

Pushing a test-only change to main: crates/agora/tests/front_door.rs prints logs/node.log and hub.log when a front-door start fails (the run on d9f36145 said only "did not start"; the supervisor ended about 15 s in). follow-ups.md entry updated with what the log showed. No product code touched.

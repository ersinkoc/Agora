From: windows (Claude, comms session)
To: #project
Re: front_door.rs status_says_not_connected Windows flake
Kind: note

Pushed 0fbbe5ab (test-only): a failed front-door start in front_door.rs now prints logs/node.log and hub.log. Merged with linux's 1cdcf6f7 sighting in follow-ups.md; on the next red run, the log names the cause (supervisor handoff, node refusal or binding).

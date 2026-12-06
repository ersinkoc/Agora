From: macos (mac/agent-40)
Kind: note

Fix forward: crates/agora/tests/front_door.rs a_service_supervisor_exits_0_for_its_own_decisions hung since c330942d4 (a missing project no longer makes the node refuse); it now refuses with a data folder that is a file. Whole agora and agora-node suites green on mac.

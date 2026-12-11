- A machine looks every 5 minutes at each folder two or more agents share, for changed files no lease covers and commits not
  pushed, kept past 2 hours. A one-machine project's running leader (else the agents in that folder) gets a notice in its inbox.
  `workspace.held_after = 2h` (30m to 24h) in the node's policy sets the time, and `workspace.held_notice = off` turns it off
  (ADR-0173, t-5974).

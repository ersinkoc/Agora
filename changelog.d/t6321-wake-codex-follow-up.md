- An idle Codex agent is woken for its mail again after its first turn: its empty box then says "Ask a follow-up question", which the
  wake did not take for an empty box. A machine without a board of its own now learns a shared project's leader from the hub, so the
  leader's mail wakes its terminal agents; when no leader is known, `mesh-notices.log` says `skipped reason=no_leader` instead of
  nothing. `team_status` reaches the hub again for an agent whose client listed its tools before the machine's link was up (t-6321).

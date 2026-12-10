- `agora agent standby AGENT_ID on|off` puts a running chat agent in standby for messages from other agents until it stops, from
  the machine itself: a message, question or handoff sent to it by name then starts one turn for it with Agora's fixed notice, at
  most 20 an hour. `agora agent standby show` and `agora doctor` list who is in standby. `mesh.standby = off` in the node's policy
  turns it off (ADR-0167).

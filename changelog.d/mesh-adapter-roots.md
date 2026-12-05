- Structured agents (adapter and ACP agents) are checked too: only the agent's own adapter process, or a program below it, can talk
  to Agora as that agent; any other program is refused (`mesh.outside_agent`). (ADR-0158 step 2, t-2797)

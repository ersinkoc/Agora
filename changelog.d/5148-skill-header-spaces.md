- A shared skill whose `SKILL.md` header has a line led by a Unicode space other than a space or a tab is no longer given to agents:
  YAML reads that line as one more key, not as the blank line or comment the machine took it for (t-5148).

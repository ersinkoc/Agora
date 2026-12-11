- A Claude Code or Codex agent started by Agora now hears about its mesh mail inside its own turn. A direct message adds one line to its
  context ("You have N unread Agora mesh messages…"), and its turn doesn't end until it has looked, at most 3 times in a row. It
  follows the machine's `mesh.wake_terminal` setting and never shows a message's text (ADR-0175, t-6330).

- A project's Team tab now works on a project whose board lives on one machine: the owner gives agents roles (a leader, developers,
  reviewers…), binds a role to an agent's running session, and every window that sees the board shows the team. The machine keeps the
  team on its board and tells the hub; a role whose session ended is unbound by itself. A machine on this release writes its board in
  a newer format: going back to an older release sets the board aside until you return (ADR-0155).

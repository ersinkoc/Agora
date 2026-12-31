- An agent that finishes a tool step with a message too long to display and then goes quiet is now reported as silent during the same
  turn, as expected. Before, the dropped message left that step marked as running until the turn ended, so the silence notice never
  appeared.

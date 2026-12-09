- An agent that puts a link in its repository's branch logs can no longer make the node write through it when another agent
  starts there: the node refuses the start, and its own git records the node's name instead of the repository's (t-5315).

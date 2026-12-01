- An agent working in a folder that is its own Git repository can no longer make the changes view show files from elsewhere on your
  machine. Before, by pointing that repository's `core.worktree` (or a `commondir` in its `.git`) at another folder of yours, an agent could
  get the node to show that folder's files in the agent's diff. The node now pins its own git to the folder and refuses a `.git` that
  borrows another repository's data.

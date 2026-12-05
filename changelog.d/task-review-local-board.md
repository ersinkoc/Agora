- `agora hub task-review enable` no longer says Review is on for a board kept on one machine (a `folder:` project identity), where
  it changed nothing: it refuses and gives the node policy line that turns Review on there, `board.local_review = …` (t-2417).

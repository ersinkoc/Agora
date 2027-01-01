- Some error messages told you the wrong thing. When a Git lock stopped a task from being handed on, Agora told you to delete the lock file,
  which another Git could still be using. It now says to wait first. Other messages no longer claim that a request was never sent, that an
  agent's program is unsigned or was updated, or that settings will be merged, when Agora does not know that; they say what you can check instead.

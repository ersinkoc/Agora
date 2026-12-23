- **One agent that restarts slowly no longer holds up the others.** After a crash, an agent whose folder is on a drive that does not
  answer, or whose program takes long to start, kept every other agent's restart and state waiting. Each now restarts by itself.

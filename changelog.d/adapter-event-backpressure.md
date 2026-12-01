- An adapter that writes faster than the node can handle now waits for the node instead of filling its memory: the node holds at most
  64 events (8 MiB) of it at a time and reads on as it catches up, and nothing is lost

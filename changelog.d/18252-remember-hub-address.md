- A machine away from the hub no longer waits behind each unreachable address ahead of the working one on every reconnect after the
  hub restarts or a short link drop: it now remembers the address the hub last accepted it on (for the same hub record, in memory only)
  and tries that one first in fast reconnect rounds. The first connection of a freshly started node, and slow rounds after five minutes
  without the hub, still try addresses in their original order.

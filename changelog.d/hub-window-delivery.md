- A hub with many open windows keeps them all connected while the board changes fast: a window no longer waits for the hub's lock
  on every board event, and the hub writes each window's events in a few writes instead of one per event. In a test with 50 windows
  and 5,000 board events a second, none was dropped, where every window was before (t-4538).

- **View stays on an agent's browser that chose its own DevTools port.** It used to disappear after about a minute. (t-12639)
- **View is offered only for a DevTools port that the agent's browser really listens on.** A port named on the browser's command line is
  now checked first, so a wrong one, or one another program holds (two browsers told the same port), is no longer offered. (t-12639)

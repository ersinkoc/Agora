- A program an agent runs can offer a web address to you with `agora open-url ADDRESS` (a sign-in, for example), instead of opening it
  on the agent's machine where nobody sees it. The agent's pane says "<agent> wants to open <address>" with Open, which opens it on your
  computer, or Preview for the agent machine's own server. A machine's policy line `links.open_in = here` turns it off. (ADR-0196)

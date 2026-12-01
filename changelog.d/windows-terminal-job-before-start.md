- On Windows, an agent's terminal process is now in its job before it runs, so programs it starts at once are held to the agent's
  memory and CPU limits and end with it, instead of slipping out in its first moment (t-582 review, W2).

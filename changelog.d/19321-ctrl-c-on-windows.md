- On Windows, Ctrl+C in the console of `agora node run` or `agora hub run` now lets it finish writing before it ends, as closing that
  window does. Before, it was cut off at once, and the last seconds of usage, an agent's last state or the newest activity rows were lost.
  Pressing Ctrl+C again ends it at once.

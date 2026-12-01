- `agora hub releases add VERSION | list | remove VERSION` keeps releases on the hub's machine for its nodes: a release is kept only
  when its signed manifest checks out against the release key and every binary is the one it names; the newest three of each channel
  stay (ADR-0019, t-601).

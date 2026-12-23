- A new hub's first start no longer fails when a command such as `agora hub code` runs at the same moment. Before, the hub could stop
  with "table events already exists", and in rare cases its folder was left with a key that did not fit its certificate, so it never
  started again.

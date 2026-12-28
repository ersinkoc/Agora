- When `agora down` arrives in the instant a node, hub or standby ended by itself, its supervisor now ends as stopped, as asked:
  `agora status` says so and the exit code is 0. Before, it could end as a refusal or as given up instead, with the failure's code.

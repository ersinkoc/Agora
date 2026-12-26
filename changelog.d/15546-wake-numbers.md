- Two lines in a machine's policy file set how often messages from other agents may wake an agent there. `mesh.wakes_per_hour` is the most
  times in an hour (1 to 60, usually 20), and `mesh.wake_quiet` how long nobody may have typed in its terminal before (`30s` to `1h`,
  usually 2 minutes). More wakes use more of your plan. Where Agora knows how much of
  the plan is used, an agent near its limit gets no more than the usual number.
  `agora doctor` names the numbers and a line that Agora did not take.

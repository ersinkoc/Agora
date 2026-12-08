- On Windows, a Git lookup that reaches its deadline also stops the helper processes Git started immediately on launch (t-4569).
  If Windows cannot assign Git a job, the lookup returns an error before Git runs.

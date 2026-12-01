- `agora hub ssh install` gives the new machine its one-time enrollment code on standard input instead of on the command line, where
  other users of either machine could read it from the process list and enroll a machine of their own first. `agora node enroll`
  takes `--code -` for this.

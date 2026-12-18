- On Linux, `agora doctor` no longer reports the root updater as still applying a version after its run was stopped (by its
  timeout or a restart): it says the run stopped and what brings the release in, `agora update --version` when nothing waits, or an
  administrator starting the updater again when the stopped run's submission still waits. An update that was interrupted while it
  was handing the release to the root updater no longer leaves its temporary folder behind: the next update removes it.

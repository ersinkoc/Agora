- Windows, with confinement switched on (it is off by default): a confined agent's permissions are no longer taken back because
  another agent's record of them could not be read for a moment, or because the folder they are on sits on a drive or share that is
  not there right now. Such a record is kept and tried again at the next start, and the node's log names it once. A dead share no
  longer holds up a starting agent while the node tidies old records (F517902, F517903).

- Windows, with confinement switched on (it is off by default): a confined start is refused, naming the file, when a file in a folder
  the agent may write has permissions that cannot be read, instead of being let through as if nobody else could write it (F517830).

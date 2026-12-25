- Adding a person, raising a role, sharing a project with `agora hub user`, and `agora hub metrics-token create` now give access only
  together with the entry in the activity log: when the entry cannot be written, the command fails and nothing has changed. Taking access
  away still works then, with a warning.

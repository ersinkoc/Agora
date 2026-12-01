- Git works again in confined agents on machines with a global ignore file. If you had `~/.config/git/ignore` (or
  `~/.config/git/attributes`, or set `core.excludesFile`), every git command in a confined agent stopped with "cannot use … as an exclude
  file". The node now gives each confined agent a copy of those two files, so your ignore rules apply and your home folder stays closed.

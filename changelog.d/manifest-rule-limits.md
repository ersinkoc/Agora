- A manifest's screen rules are bounded (64 rules a list, 16 conditions a rule, 32 regexes, each within 256 KiB compiled), so a
  short manifest can no longer make the node use hundreds of MiB for each of its agents. A manifest of your own in the manifests
  folder past these limits (or with a regex as large as `\w{20}`) is no longer loaded after this update, and its kind is not
  offered: the node's log says which file and which field (`manifests: <file> is not loaded: manifest field is invalid: rules`),
  and `agora agent explain <kind>` and `agora doctor` name it too. The manifests this release ships are well within the limits

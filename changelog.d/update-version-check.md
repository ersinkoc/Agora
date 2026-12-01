- `agora update` and `agora hub ssh install` check that a downloaded release says it is the version it was fetched as before installing
  it, so a release host cannot pass off an older signed release as a newer one. An older version is installed only when asked for by
  name (`agora update --version X`), and the command says it is older.

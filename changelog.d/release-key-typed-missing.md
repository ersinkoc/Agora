- `agora update` and `agora hub releases add` refuse a `--release-key FILE` that does not exist, instead of checking with the key
  the program carries: a mistyped path never means another release key (ADR-0019).

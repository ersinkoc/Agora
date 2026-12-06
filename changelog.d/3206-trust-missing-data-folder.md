- `agora node trust`, `untrust` and `enroll` given a `--data` folder that does not exist refuse and write nothing, instead of making
  the folder, since a mistyped path looked just like a new data folder; make the folder first to prepare one, or leave `--data` out.
  This Agora home's own data folder is still made when it is missing (t-3206).

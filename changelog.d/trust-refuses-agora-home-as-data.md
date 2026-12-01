- `agora node trust`, `untrust` and `enroll` given the Agora home as `--data` now refuse and name the data folder inside it, instead of
  writing a trust file the node never reads and saying the device could answer approvals (t-673, from t-621).

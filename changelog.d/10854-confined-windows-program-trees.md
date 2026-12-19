- Windows confinement (still off by default): a confined agent's program folder or npm package is opened once and kept open to
  confined agents, so a large npm tool no longer costs seconds at every confined start and stop. `agora doctor` lists each kept folder,
  and `agora confinement forget-programs` closes them all again (ADR-0050 Amendment F).

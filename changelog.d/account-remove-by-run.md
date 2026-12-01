- `agora node account remove` now refuses only while an agent that started with that account runs or waits to be resumed, not while
  any agent of its kind does; the node keeps the account each run started with in its session ledger (ADR-0134)

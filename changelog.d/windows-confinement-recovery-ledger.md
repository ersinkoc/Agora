- On Windows with confinement on, a node that stopped while a confined agent ran no longer leaves that agent's permission record
  behind for good: the next node start takes back what was granted and removes the record, instead of retrying a folder it was never
  allowed to change (`System32`) at every start (ADR-0050).

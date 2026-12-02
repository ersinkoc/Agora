- `agora join` without an address finds a hub that is open for new machines over IPv6 too (link-local multicast on each interface), and
  offers only the hub's address on the link it heard it on; the hub's fingerprint is still what the person confirms (ADR-0065).
- `agora join` without an address now says when the system refused its search for a hub (on macOS: allow `agora` under Privacy &
  Security > Local Network) instead of saying that no hub answered.

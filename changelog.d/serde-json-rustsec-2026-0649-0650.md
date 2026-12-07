- Security: the hub, the machines and the desktop app use serde_json 1.0.157, which fixes two published advisories in reading JSON:
  a crafted value could get past the nesting limit and overflow the stack, and a raw value read from a map could hold more than one
  JSON value (RUSTSEC-2026-0649, RUSTSEC-2026-0650).

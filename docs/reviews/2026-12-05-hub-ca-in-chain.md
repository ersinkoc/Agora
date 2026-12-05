# The hub's CA in its TLS chain (t-2810), 2026-12-05

Evaluation of the [Windows guides review](2026-12-04-guides-windows.md#findings), finding 1: the hub's TLS handshake carried its
leaf alone, so a browser's certificate viewer showed the leaf's fingerprint (which changes at every renewal), while
`agora hub fingerprint` prints the CA's, which no browser received. The comparison `docs/guides/remote-hub.md` asks for could not
succeed.

## Decision

Send the chain leaf, then the CA that issued it (`crates/agora-hub/src/leaf.rs`, `served`), from every place the hub puts a new
certificate in its TLS slot: the start, a renewal, a change of names, the start and the end of a takeover's window. Built, as it is
small and adds no trust.

## Why it is safe

- **No client trusts more.** TLS 1.3 lets a server send the certificate of its trust anchor; a client that does not trust it
  ignores it. Every Agora client either pins this hub's CA (`with_root_certificates` in the uplink, hub notify, deliver, preview net:
  rustls/webpki finds the anchor whether or not the server sends it) or reads only the end-entity certificate (`hub_find`'s
  `AnyCertificate`, pairing's `UnchainedLeaf`, the preview probe's `Seen`). Browsers trust neither certificate, as before.
- **The leaf hash a pairing session freezes is unchanged.** `tls::leaf_hash` hashes the first certificate of the leaf's PEM, which
  the slot still records; a pairing client reads the end-entity certificate, which is still first.
- **The CA before a takeover is never sent.** Only the CA that issued the leaf (this hub's own) follows it; the old root stays a
  client-certificate root for its window only.
- **Cost.** One more certificate (about 0.5 KB) in each handshake.

## What it does not change

- A person who adds the CA to a device's trusted certificates still gives the hub machine the power to pass for any site to that
  device (T85: the CA has no name constraints, and existing CAs cannot gain them). The CA was always readable (`hub/ca.pem`, the
  address card); a viewer that now shows it may make exporting it one click easier. The guides keep saying never to add it, and
  `remote-hub.md` now says what to compare in the viewer instead.
- Nothing for the `https://localhost` first look: the install guide already compares in the address card.

## Proof

- `leaf.rs` `the_hub_serves_its_ca_as_the_issuer_of_its_leaf`: a client pinning the CA connects and is served two certificates,
  the leaf (its hash is the slot's) and then the CA, at the start and after a renewal. It fails without the change (one
  certificate).
- On a clean export of origin plus the change: clippy -p agora-hub --all-targets; all agora-hub tests; agora `cli`, `hub_takeover`,
  `hub_takeover_standby`, `device_trust`, `remote_cli`, `takeover_drill` (real hubs, nodes and a standby connecting).
- Still to see with a person's browser: that Chrome's and Firefox's viewers on the warning list the CA above the leaf with its
  SHA-256 (WHITE, where the finding was made).

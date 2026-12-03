# 0065. Pairing: find a hub, enter a number, connected
Status: Accepted
Date: 2026-11-14
Accepted: 2026-11-14 (maintainer's explicit answer to a question listing each Proposed ADR with its summary and "approve as proposed": they ticked 0064, 0065, 0066, 0069, 0071, 0072 and 0074). The open questions' proposed answers stand. For pairing this accepts rung (a), approving on the hub; the `spake2` dependency for rung (b), typing the number, stays a separate decision as written.

Origin: the maintainer: "I do not want to ask for a key with `agora hub login` again and again; it is my machine. Every node must connect to a hub easily, without a million steps: if there is a hub
somewhere on the network the node should find it, or I type its address; I say connect, it asks for the number shown on the hub's screen, I enter it, the handshake runs, done."
Replaces rung 2 of ADR-0062 (the join string stays as the fallback) and supersedes the typed sign-in codes for the owner's own devices.

## Context
Joining a machine today needs the hub's CA file, an enrollment code and a long command; signing in a browser needs a code from `agora hub login` each time (the browser session also ended after 12 hours or a closed tab: fixed in #450).
Both are the same problem: a new party must prove to the hub's owner that it is the one the owner means, without typing secrets across machines.

## Decision
1. **The owner is never asked for a code on the hub's own machine.** `agora`/`agora web` open the interface already signed in (ADR-0062); sessions last 30 days and are extended on use (#450).
2. **Finding a hub.** A hub answers a small discovery request on the local network (UDP multicast and broadcast on a fixed port, `std` only, no new dependency): its name, address, port, CA fingerprint and whether it accepts new machines right now. A node's "Join" screen lists the hubs found; if none is found, the person types an address (`host[:port]`).
2a. A hub only answers discovery while it is **open for pairing** (a switch in its interface/CLI: "Add a machine" / `agora pair open`, closing by itself after 10 minutes), so a quiet hub is invisible and a rogue request gets nothing.
3. **Two ways to confirm, the person uses whichever screen is in front of them:**
   **(a) Approve on the hub (the default, no new dependency).** The new machine's pairing request shows up in the hub's interface as a **"Needs you" card and a notification** (the web window, the terminal client, and the push channel of ADR-0051 if configured): *"New machine 'laptop' (Windows, 192.168.1.50) wants to join. Number 482-193. [Approve] [Deny]"*. The same number is shown on the new machine's screen: the owner **compares the two numbers** and approves. (Without the comparison a card could be approved for the wrong request: the number is what ties the card to the machine in front of them.)
   **(b) Type the number (a later rung, needs the PAKE decision).** The hub shows a one-time number (6 digits, 5 minutes, 3 tries) and the person types it into the new machine's join screen, for the moments when no interface is open on the hub.
4. **The handshake.** For (a) it is a *short authentication string* exchange with commitment, built from what the tree already has (`ring`: ECDH P-256, HKDF, HMAC; no new crate): the new machine sends a commitment to its public key and a nonce first, the hub answers with its own, the new machine reveals, and both derive the same 6-digit number from the whole transcript; a man in the middle can make the two numbers match only by luck (1 in a million, and one attempt: a mismatch or a deny kills the pairing). After approval the hub sends its **CA certificate and fingerprint over the channel keyed by that exchange**, so the new machine pins the CA with no file to copy, and the hub issues and records its node certificate (today's enrollment, minus the typed code).
   For (b) a password-authenticated key exchange (SPAKE2) is needed so that a recorded handshake cannot be used to guess a 6-digit number offline: that is the one place a new dependency would come in (the RustCrypto `spake2` crate, MIT/Apache-2.0, no network or build script, pinned, `cargo deny` clean) and it is **decided separately, when (b) is built**.
5. **Device trust in the same step (ADR-0061).** The same pairing registers the person's interface devices and asks, on the machine, once: "Trust the owner's devices on this machine? [y/N]" with the fingerprints (so a new machine never needs a trust command typed).
6. **A browser on another machine** signs in the same way: the sign-in page shows "Waiting for the owner to approve… number 731-004"; the owner sees the card "Browser 'Chrome on Mac' (192.168.1.50) wants to sign in. Number 731-004. [Approve] [Deny]" in an interface they are already signed in to. No codes from the command line. (A browser keeps its 30-day session.)
7. **Nothing automatic is trusted:** a hub found on the network is only a candidate; nothing is shared with it before the number is accepted; the node's own policy applies as always; pairing never widens what a machine allows.

## Open questions for the maintainer
- Approve-on-the-hub with number comparison first (proposed), the typed number later? Or both at once?
- Discovery on by default only while "open for pairing" (proposed), or always on in the LAN? (Proposed: only while open.)
- Number length 6 digits, 5 minutes, 3 tries (proposed).

## Consequences
New `agora pair open|close|status` and the join screen (`agora join` with discovery), hub "Add a machine" card in web and TUI, a PAKE step before enrollment, a discovery responder in the hub (std UDP) and a finder in the node, (later, only for the typed number) the `spake2` dependency, tests (a hub and a node in-process, a mismatched number, a denied card, a replayed handshake, a MITM that cannot learn the CA), docs ("Connect a second machine in 30 seconds"), threat model (a LAN attacker can see that a hub is open for pairing and can try 3 numbers; the number is shown only to the owner; the pairing window closes itself).

## Built
Step 2 (hub core), 2026-11-17: the pairing state machine and the machine-pairing handlers in `agora-hub` (`pairing.rs`, `pairing_net.rs`), the owner's
`PairOpen`, `PairClose`, `PairStatus`, `PairApprove` and `PairDeny`, the cards to owner windows, the certificate at approval, audit rows, limits and tests
over the hub's real TLS (`crates/agora/tests/pair_hub.rs`). Not yet built: `agora pair`, provisioning the hub certificate's names, discovery, the node's
side, the push notice and the browser path. See `docs/specs/pairing.md` section 12.

Step 3 (CLI and node side), 2026-11-17: `agora pair open|close|status` on the hub and `agora join [ADDRESS]` on the new machine, the machine's pairing client
(`agora-node`, `pairing_client.rs`: TLS 1.3 with the issuer check relaxed for this connection only, the exporter and leaf hash, the commitment and reveal, the number,
every check of what the hub delivers before anything is kept), front door choice 3, and tests with real processes (`crates/agora/tests/pair_cli.rs`, `pair_node.rs`).
Not yet built: trusting the owner's devices in the same step (decision 5: the result message carries no device list, so it needs a schema addition),
provisioning the hub certificate's names, discovery (the person types the address), the window cards, the push notice and the browser path.
See `docs/specs/pairing.md` section 13.

Step 4 (names and discovery), 2026-11-17: the hub names its own addresses in its certificate (`agora-hub` `names.rs`, `leaf.rs`; the interface list is
`agora_platform::interface_addresses`: `getifaddrs` on Linux and macOS, `GetAdaptersAddresses` on Windows), at start and at every `agora pair open`, re-issued from
the same CA and swapped into the listener without a restart; and the discovery responder (`discovery.rs`, std UDP, only while open for pairing) with the finder in
`agora join` without an address. Tests: `crates/agora-hub/src/{names,discovery}.rs`, `crates/agora/tests/pair_node.rs`, `pair_cli.rs`. Not yet built: the window
cards, the push notice, the browser path, the owner's devices trusted in the same step, and discovery over IPv6. A hub found by discovery is confirmed by the person against a short fingerprint shown on the hub, and the machine refuses a delivered CA that differs from it. See `docs/specs/pairing.md` section 15.

M7.5 step 1 of 3 (the push notice), 2026-12-02: the hub's notifier sends what `Pairing::take_push` says is due (at most one notice a minute for
the hub, the requests in between counted into it) to the owner's ntfy and webhook targets, with a count and the hub's page only, never the
number, the address or the name a request gave (`docs/specs/pairing.md` section 14). Next: the owner's devices trusted in the same step
(`PairResult.devices`), then discovery over IPv6 (`HubAnnouncement.addresses`, `AGORA-DISCO2`).

M7.5 step 2 of 3 (the owner's devices in the same step), 2026-12-02: an approved `PairResult` carries the registered devices (`devices`,
field 4, as `EnrollResponse.devices`), and `agora join` and the front door's join offer them on the machine, fingerprints shown, exactly as
`agora node enroll` does; a machine ignores devices in a result that is not an approval (`docs/specs/pairing.md` section 13).

M7.5 step 3 of 3 (discovery over IPv6), 2026-12-02: `agora_platform::InterfaceAddr::index` (Unix, and Windows in 32822f12c) and
`bind_udp_v6only`; the finder asks `ff02::7446` on each interface beside the IPv4 search; the responder, while open, joins it per
interface on an IPv6-only socket (an interface that will not join is skipped); `AGORA-DISCO2` (512-byte requests) gets replies that list
the hub's dialable certificate addresses (`HubAnnouncement.addresses`, field 6), and the finder offers only one on the link it heard the
reply on (`docs/specs/pairing.md` section 15). Windows answers over IPv6 too since 9586a7ba6 (its IPv6-only socket). The three M7.5
leftovers are built; left from this ADR: the typed number (decision 3b, waits on the PAKE decision).

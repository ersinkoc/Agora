# 0067. Remote access: a screen password, Tailscale and Cloudflare Tunnel, and a phone-sized window
Status: Accepted
Date: 2026-11-14
Accepted: 2026-11-14 (maintainer's explicit approval in chat: "0067'yi onaylıyorum"). The open questions were not answered; the proposed answers stand (Tailscale first, one owner password, idle lock off by default, a passkey may replace the password per device). Built in the five rungs, each alone.
Origin: the maintainer: "our next thing is a screen password for the web UI, remote access through a Cloudflare Tunnel and/or Tailscale, and the mobile interface."
Builds on ADR-0046 (mobile is the web client as a PWA), ADR-0051 (ntfy is the push channel), ADR-0049 (team mode), ADR-0020/0061 (device-signed actions), ADR-0065 (pairing).

## Context
The window is reached today by a LAN address with a self-signed certificate (a browser warning), signed in with a code, and nothing is meant to be reachable from outside. Reaching your own hub from a phone or another city needs three things:
a way to get there safely (a network path with a real certificate), a lock on the door (so that an address someone learns opens nothing), and a window that works on a phone. Three properties already protect the *dangerous* part: an agent start,
an approval or a grant is signed by a device key and checked on the machine, so a stolen session token alone cannot start anything (ADR-0020). What a remote visitor with only a session could do is **watch**: terminals, costs, diffs. That is the data this ADR protects.

## Decision
Built in five small rungs; each ships alone.
1. **Screen password (rung 1).** The owner sets a password (`agora password set`, or in the window under This device). A new sign-in from a non-loopback address needs it (the owner on the hub's own machine is never asked: ADR-0062). Stored as a salted, slow hash (PBKDF2-HMAC-SHA256 through `ring`, 600 000 iterations, no new dependency); a wrong password is rate limited with a growing lockout per address and globally, and is audited. A passkey (already supported) can replace it per device. **Lock now** in the window ends the session; an optional **idle lock** (off by default; e.g. 10 minutes) locks the window until the password is typed again, which does not touch agents. Sessions stay 30 days, extended on use (#450); a locked or signed-out session needs the password.
2. **A phone-sized window (rung 2).** The same web client (ADR-0046), reviewed on phone widths: a single column (machines and agents -> an agent -> its terminal or conversation), "Needs you" first with Approve/Deny reachable in one tap, big tap targets, a terminal key bar (Esc, Tab, Ctrl, arrows, paste) for a touch keyboard, install as a PWA, ntfy pushes that open the right agent, and safe-area/landscape handling. Signing actions with the device key works on phones (WebCrypto non-extractable keys); a phone is trusted like any device (ADR-0061, a card on another device or at the machine).
3. **Tailscale (rung 3, first remote path: private by default).** `agora remote tailscale` detects Tailscale (`tailscale status --json`, no API keys), adds the machine's tailnet name and IP to the hub's certificate names, can publish the hub with `tailscale serve` (a real HTTPS certificate on the machine's MagicDNS name: no browser warning), and prints the URL for the phone. Only devices of the person's tailnet reach it; the screen password still applies to non-loopback sign-ins. Nodes on other machines can use the same names to reach the hub across networks.
4. **Cloudflare Tunnel (rung 4, public hostname: guarded).** `agora remote cloudflare` helps set up `cloudflared` (the user installs it and logs in; Agora does not hold Cloudflare credentials): it writes/prints the tunnel config that points a hostname at the hub on loopback, and can run `cloudflared` as a supervised child. The hub treats the tunnel as a trusted reverse proxy only for the real client address header, accepts only the configured hostname (Host/Origin checks), refuses sign-in without the screen password and **warns that Cloudflare Access (SSO) in front of the hostname is strongly recommended** (a one-line setup note); public exposure is **off until the owner turns it on** and the window shows a persistent "Reachable from the internet at …" banner while it is on.
5. **Hardening and visibility (rung 5).** Remote sign-ins are audited with address, device and result; "Where am I signed in" lists sessions with a revoke button; per-address and global rate limits on the sign-in and websocket upgrade; a remote session cannot register a new device key or change the password without the password again; **no remote command ever bypasses a machine's own trust**: a remote session can watch, and can start/approve only with a device the machine trusts (ADR-0061), exactly like a local one.
6. **Nothing is reachable from outside by default:** loopback or LAN only, until `agora remote ...` is run on purpose; turning a path off removes it (certificate names, `tailscale serve`, the tunnel).

**Built, rung 3 (Tailscale).** `agora remote tailscale [--serve] [--port N]`, `agora remote status`, `agora remote off`; guide `docs/guides/remote-hub.md`; threat-model rows T36 to T39. Choices that the text above left open: (1) the machine's name must be a plain `.ts.net` MagicDNS name and its addresses in the tailnet ranges, else it is refused whole; (2) the names go in `<hub dir>/remote-names`, which the running hub reads every 3 seconds (a new name makes it issue a new certificate from its own CA through the existing leaf path; a removed name leaves at the next start); (3) `--serve` uses HTTPS port 8443 by default (not 443, a person's own rule is likelier there) and never touches a port that already serves something; the one rule is recorded in `<hub dir>/remote-serve` and `off` removes only it; (4) a request from loopback that carries a header only a proxy adds (matched by name and prefix) is not "local", so a proxy on the machine never turns a remote visitor into the owner (T36); (5) a hub does not start on a public address without the screen password, `agora password clear` refuses while a way in is on, `doctor` fails a way in without a password and always warns about a public listen. Not built: rung 5. This note is not an acceptance line.

**Built, rung 4 (a trusted reverse proxy or tunnel).** `agora remote proxy --trust-header NAME --host PUBLIC.NAME [--host ...] [--proxy-addr IP ...]`, `agora remote status`, `agora remote off`; guide section C of `docs/guides/remote-hub.md`; threat-model rows T40 to T43. Choices that the text above left open: (1) the command is `remote proxy`, not `remote cloudflare`, because the hub side is the same for any proxy the owner trusts; it neither installs nor runs `cloudflared` and writes no tunnel config (the owner does, with the steps in the guide), and it holds no Cloudflare credentials; (2) what the owner turned on is the file `<hub dir>/remote-proxy` (header name, up to 4 public names, up to 4 proxy addresses) which the running hub reads again every 2 seconds, and a damaged file trusts nothing; (3) the real client address comes only from the one named header and only from a loopback or listed TCP peer, and is never local; (4) while it is on, a request from that peer must have a configured `Host` or a loopback name and an `Origin` of the same names, WebSocket upgrades included; a peer that is not the proxy is not checked; (5) the persistent warning is in `agora remote status`, `agora doctor` and the hub's start line; **not built:** the "Reachable from the internet at ..." banner in the window (a UI change that needs its own screenshots), the connector's start/stop, and any test against a real tunnel. No schema or protocol message changed.

**Built, rung 5 (part) and rung 4's banner (2026-12-01).** "Where you're signed in" (Settings): `GET /api/sessions` and `DELETE /api/sessions/<id>` beside `/api/session` (`docs/specs/protocol.md`, no protocol message), each person's own sessions only (the same `user_id`), with how and from where each signed in (a new `origin` column, hub store schema 25), Sign out for any but this window's (its connection closes at the next 10 s check, its previews at once; audit `session_end`); threat-model row T92. The banner: every signed-in window says "Reachable from the internet at …" on every screen (Home's status line, the header of Settings, Machines, the audit trail, the catalog and a focused agent, the top of every phone screen) while a proxy name is on, from the same answer (`publicNames`, only to a session). Choices: (1) the list's ids are a separate hash of the token's hash, so the key preview tokens use is never shown; (2) a person can end their own sessions only, the owner too (another person's sessions end by removing or demoting them, as before); (3) the window asks for the names at sign-in and every minute, not on a push. **Not built of rung 5 at that date:** limits on the WebSocket upgrade per address, and the rest of its list (built 2026-12-13, next note). This note is not an acceptance line.

**Built, rung 5 (the rest, 2026-12-13, t-6753).** The WebSocket upgrade is limited per address and for the hub (`crates/agora-hub/src/upgrade_limit.rs`): a token bucket per address (30 at once, then one every 2 seconds; an IPv6 address by its /64, as the sign-in limits count it) and one for the whole hub (300 at once, then ten a second). A refused upgrade is answered `429` with `Retry-After: <seconds>` and the code `ws.rate_limited`, before the hub reads anything more of the connection or keeps it, and the log gets one line a kind every 10 seconds with how many were refused (`ws.upgrade_refused[kind=address|hub,...]`). A refusal takes no token from the other bucket. The hub's own machine (loopback, not forwarded) is never limited; a request a proxy on this machine forwarded without an address the hub trusts counts as an address of its own, not as the hub's machine. The rates are generous on purpose (many windows behind one address reconnect together after a restart); the constants are public and documented. It adds to K16's limit on connections still opening (T111), which counts connections at the same time, not how fast they come. The last unverified point was checked and holds: a remote session cannot change the screen password without giving the current one (`changing_the_password_needs_the_old_one_and_signs_out_everywhere_else`), nor add a passkey from another machine once a password is set (`a_session_alone_adds_no_passkey_from_elsewhere_once_a_password_is_set`); a hub without a password does not listen on a public address (rung 3's choice 5). Rung 5 is built. Threat-model row T146. This note is not an acceptance line.

## Open questions (proposed answers stand)
- Which first: Tailscale (private, simpler, proposed) or Cloudflare Tunnel (public hostname)?
- Password: one for the owner (proposed) or per device? Idle lock default off (proposed) or on?
- Is a screen password *in addition to* passkeys acceptable, or should remote sign-in require a passkey where one is registered? (Proposed: either; both is optional.)
- Do you already use a Cloudflare account/domain and Tailscale? (It decides which helper to build and test first.)

## Consequences
Hub: password store and verification, rate limits, remote-address handling and Host/Origin checks, audit rows, session list; CLI: `agora password`, `agora remote tailscale|cloudflare|off|status`; web: password screen, lock, session list, phone layout, terminal key bar; docs ("Open Agora from your phone in five minutes"), threat model (a remote visitor with only a session can watch but not act; password guessing and lockouts; tunnel misconfiguration; the Cloudflare Access recommendation).

## Amendment A: reach from anywhere, from the window (Accepted 2026-12-10, t-5517)

Status: **Accepted** 2026-12-10 with its schema and networking parts (the maintainer's explicit answer to agent-224, 2026-12-10: "ADR-0067 Amd. A + şema", and step 0's live
`tailscale serve` probe on mac, tailnet only, never Funnel). Proposed the same day by mac/agent-75 for blackview/agent-224, from the
maintainer's request of 2026-12-09 (t-5517). The open questions' proposed answers stand. The findings behind it, with file and line references, and the order of work are in
[the plan](../reviews/2026-12-10-reach-from-anywhere-plan.md).

**Why.** Rungs 3 to 5 are built, but only from a terminal on the hub's machine: `agora remote tailscale --serve`, `agora remote
proxy`, `agora remote status`, and a sign-in code from `agora hub login` for every new browser. The maintainer asked for a place in
the window that does this, for an address that does not break the window, and for an easier way to let a new device in. Under a
`.ts.net` or tunnel name the main window, sign-in, the screen password and the live connection already work (the page builds every
address from its own location, there is no service worker, and the content policy follows the `Host`). What does not: the hub keeps
three separate lists of its names, previews and the new-machine hint assume the hub's own port, notice links come from a
hand-written file, and every name is a new device (passkeys, device keys and the session belong to one origin).

**A1. One list of the names the hub answers.** The hub derives one set: its loopback names, the names in its certificate (interface
addresses and `remote-names`), the proxy's public names, and the host of `public-url`. While any way in is on (a serve rule, a proxy,
a tailnet name), a request from a loopback or listed proxy peer must carry a `Host`, and an `Origin` when present, from that set (the
check of T41, today run only while a proxy is on and only against the proxy's names). So `tailscale serve` and a tunnel can be on
together without naming the `.ts.net` name twice, and a name is answered exactly when it is listed. Nothing new is trusted: the
set only grows by the commands (or A3, A4) that add a name today. The notice link (`public-url`) defaults to the first way in that
is on when the file is absent.

**A2. A "Reach from anywhere" place for the owner** (in Settings, linked from Machines). Read-only, from the hub: screen password set
or not; Tailscale installed, signed in, MagicDNS and HTTPS certificates on; the serve rule Agora recorded, a rule it did not record on
the same port, and Tailscale Funnel on that port (a warning: Agora never turns Funnel on); the proxy's names and header; the hub's
listen address. The hub reads Tailscale with the same bounded, shell-free calls as `agora remote status` (T37). Other people see
nothing of it.

**A3. Turn on Tailscale access, one press.** The press makes a device-signed request (`agora-remote-access-v1`: node id, the
operation `tailscale-on` or `off`, the port, expiry, nonce) that the hub carries to the node on the hub's own machine. That node
verifies it against the devices it trusts, as for an agent start, and runs the same code as `agora remote tailscale --serve` or
`agora remote off` (every refusal of rung 3 stays: no password, a port in use, a name that is not a plain `.ts.net` name). The hub
cannot turn a way in on by itself, and a session alone, which may only watch, cannot either. This widens nothing: a device the
machine trusts may already start agents there, which could run `tailscale serve` themselves. A node's local policy can still forbid
it (`remote.from_window = false`); then the place shows the command to type instead. A node not on the hub's machine refuses
(`remote.not_hub_machine`). After it is on: the https address, a QR code of the address alone (no secret in it), Copy, and Turn off.
Schema: one new request and result to the node (a new message, append-only).

**A4. Cloudflare Tunnel, a guided form; Agora still runs no `cloudflared` and holds no Cloudflare credentials.** The owner types the
public host name (and, for another provider, the header). The form shows the `cloudflared` ingress lines filled in with the name
and the hub's listen port, and the Cloudflare Access warning, which must be ticked as read before Turn on. Turn on is the same signed
request (operation `proxy-on` with the header and names, checked exactly as `agora remote proxy` checks them), and the name joins
the one list (A1). The rung-4 banner then shows on every screen, as today.

**A5. Easier device approval.**
1. **Build ADR-0065 decision 6**, browser sign-in by the owner's approval (Accepted, specified in `docs/specs/pairing.md` section 6;
   the waiting screen exists, the hub's path does not). A new browser at any of the hub's names asks; it shows a number; the
   owner's other windows show the card "A new device wants in" with name, address and the number; one owner press after comparing
   the numbers signs it in. The sign-in code stays as the fallback. The session is the bearer token the window keeps today, returned
   once to the poll that proves the request's token (the spec says a cookie; the window has used a bearer since, and the rule is the
   same).
2. **Allow and trust in the same press.** The new browser sends its device key with the request (it is registered at sign-in
   anyway, ADR-0061 decision 1), and the card shows its fingerprint. When the approving window has a device key that the machines
   trust, the card offers "Also trust it on my machines" (decided: unticked, the owner ticks it after comparing the fingerprints; see `docs/specs/pairing.md`): that device signs the ADR-0061 endorsement of the new
   key in the same press. Without a trusted key on the approving device, the card signs in only, and the new device asks to be
   trusted later as today.
3. **A notice on the owner's other devices**: the card in the window ("Needs you"), and the existing push with a count and the
   hub's page only (never the number, name or address, as for machines).
4. **QR from the phone**: the reach place and the "Add a device" step show the address as a QR code. The phone opens it and asks;
   the owner approves on the screen that shows the code. The QR carries no secret, so a photo of the screen lets nobody in.
5. **Devices with Remove**: the lists exist (Settings > Devices and trust, Where you're signed in); the reach place links them and
   says that each name (LAN, tailnet, tunnel) is a new device for a browser.

**A6. What stays as it is, said in the window instead of failing.** Previews stay on the hub's own port (a name through serve or
a tunnel cannot reach the preview ports; the window says so, instead of `preview.unavailable`). Other machines and the desktop app
connect to the hub directly with its own CA, never through serve or a tunnel: the new-machine steps show the hub's direct address,
not the page's. Pushes still carry no `Click` header (a link in the text only).

**Threat model.** T85: the reach place makes `tailscale serve` (a certificate browsers already trust) the advertised way to lose the
warning. New rows, written when each part is built:
- **A way in turned on from the window** (A3, A4): a hub, a session or a replayed request turns on serve, a proxy or a name the
  owner did not mean, or Funnel. Signed by a device the node trusts, verified on the node, single-use nonce and expiry; the node
  refuses without a password; Agora never runs `funnel`; local policy can forbid it; audited on the hub and the node.
- **Approving the wrong device** (A5): a stranger who reaches the sign-in page (a tunnel without Access) asks, hoping the owner
  presses. The number to compare, name and address on the card, two presses with the 500 ms pause, the rates and the 4 pending
  slots of pairing.md section 7, pushes without the number. A signed-in stranger can only watch; trust in the same press needs the
  owner's trusted device and is never the default without one.
- **The one name list** (A1): a name joins only by a command on the hub's machine or a signed request; a damaged file trusts
  nothing more than today (T43).

**Open questions (proposed answers).**
1. May a trusted device turn a way in on from the window by default (proposed: yes, `remote.from_window = false` forbids it)?
2. "Also trust it on my machines" ticked by default after the numbers were compared? Decided: no, it starts unticked (shipped so since 0.3.77, a56408e4c).
3. The desktop app and other machines through serve or a tunnel (proposed: not now; they connect directly).
4. Previews through serve or a tunnel (proposed: not now; the window says why).

## Status of the build (2026-12-13, t-6777)

Corrections to text above, found by the ADR sweep 0001-0099 (`docs/reviews/2026-12-12-adr-sweep-0001-0099.md`); no decision is changed.

- Decision 4 names `agora remote cloudflare` and a supervised `cloudflared`. The built commands are `agora remote tailscale|proxy|status|off`, and Amendment A4 says Agora runs no `cloudflared` and holds no Cloudflare credentials.

## Amendment B — Authorising the proxy in A4 (Accepted 2026-12-25 as recommended; proposed 2026-12-22, t-6761)

The messages and the signed bytes are in the schema since 2026-12-25; the node, the hub and the window are built (t-15510). The card also gives the lines for `cloudflared` to copy (A4, t-15536).

A4 needs the owner to sign the public name and the client address header. The shipped
[A3 request](../specs/protocol.md#turn-tailscale-access-on-or-off-from-the-window-adr-0067-amendment-a3-t-6760) signs only the machine, operation, port, expiry and nonce.
Its `off` also removes tailnet names and handles the recorded Serve rule. Leave that request, its signing
vectors and the CLI unchanged. This proposal replaces only A4's choice of request.

**Negotiation.** Add a `RemoteProxy` command and a `RemoteProxyResult` (success or a stable refusal code
and parameters) under `remote.proxy.v1` on the hub–node link. Only the unscoped owner can address the
node on the hub's machine. The owner’s `GET /api/reach` gains an optional `proxyFromWindow`, true only
while that node is connected and offers the capability. An older hub omits the flag. With an older node
the new hub reports false and refuses a command with `protocol.capability_missing` before forwarding.
For a missing or false flag the window shows the local CLI instructions and sends nothing. Never infer
support from `fromWindow` or retry with A3.

**Signed bytes.** The device signs the following concatenation using A3's ES256 encoding (64 bytes,
32 each for r and s). The first line is literal ASCII followed by one zero byte. Line breaks, indentation
and spaces between fields contribute no bytes.

```text
agora-remote-proxy-v1
F(node_id) F(signer_device_id) F(operation) F(header) F(host) F(expires_at_ms) F(nonce)
```

`F(x)` is the ASCII decimal byte length of x, a colon byte and the UTF-8 bytes of x. Use the exact
device id and the target node's own id. Operations are ASCII `proxy-on` and `proxy-off`. Both bind one
host and one header. Before signing, the window applies the CLI's `checked_host` (lowercase, one final
dot removed, at most 253 bytes, no scheme, port or wildcard) and lowercases the validated header
(`valid_header`, at most 64 ASCII bytes). Hub and node independently reject invalid or noncanonical
values. Use unsigned decimal milliseconds since the Unix epoch, no leading zeros in any decimal,
and the 16 nonce bytes as 32 lowercase hex characters. Keep A3's device trust and scope checks,
five-minute expiry limit, durable single-use nonce, local `remote.from_window` policy and audit on
both machines. Require a screen password before enabling.

**One local connector.** Serialize the check and write with local proxy changes. Enable only when
the proxy record is absent. Disable only when the record matches the signed host and header exactly
and has no extra names or peer addresses. If the record is already absent, a fresh signed `proxy-off`
returns success. Refuse a changed, damaged or more complex record and
leave it to the local CLI. Remove only `remote-proxy`. A1 recomputes the allowed names from all
remaining sources, including `public-url`. Neither operation changes Serve or runs `cloudflared`.

**Threats.** A stolen session could try to add a name pointing at an attacker's site to the hub's
Host and Origin list. The node requires the trusted device's signature over the exact change. Show
the name and header before signing. Control of an unlocked signing device remains a risk, so the
machine owner can disable window changes locally. A forwarded address header identifies no user.
Without Access, strangers may reach the sign-in page. Require the owner to acknowledge that warning
before enabling, keep the screen password and proxy peer checks, and never claim the tick verifies
Access. The window only supplies ingress text to copy. It collects no provider credentials.

**Maintainer decision.** May the window add or remove one Cloudflare address for this hub, each time
signed by your device? This needs one new protocol message and its reply. I recommend yes.

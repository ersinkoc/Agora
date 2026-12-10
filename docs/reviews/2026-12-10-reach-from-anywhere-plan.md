# Reach Agora from anywhere, from the window: what exists, what breaks, and a plan (t-5517 step 1)

Date: 2026-12-10. By mac/agent-75 for blackview/agent-224, to go to the maintainer. Read-only: nothing was built, and no machine's
network, Tailscale or tunnel settings were changed. The decisions it asks for are in
[ADR-0067 Amendment A](../adr/0067-remote-access-screen-password-and-mobile.md#amendment-a-reach-from-anywhere-from-the-window-proposed-2026-12-10-t-5517)
(Proposed). Nothing networking-related is built before the maintainer's OK.

## The maintainer's request (2026-12-09)

If Tailscale is on the machine and the hub has a screen password, Agora should open from outside at a real Tailscale https address.
There should be a menu for it, for Tailscale and for Cloudflare Tunnel. The address must not break anything ("CORS and the like").
Letting a new screen or device in should be easier.

## What exists (built, all from a terminal on the hub's machine)

- `agora remote tailscale --serve` (rung 3): checks the password, reads `tailscale status --json`, adds the machine's `.ts.net` name
  and tailnet addresses to the hub's certificate (`<hub dir>/remote-names`), and runs `tailscale serve --bg --https=8443
  https+insecure://<the hub's loopback address>` (`crates/agora/src/remotecmd.rs:36,409-450`, `crates/agora/src/tailscale.rs:329-335`).
  It never runs `funnel`. `agora remote off` removes only the rule it recorded.
- `agora remote proxy --trust-header H --host NAME` (rung 4): `<hub dir>/remote-proxy`; the hub then judges `Host` and `Origin` from
  loopback and listed proxy peers, WebSocket upgrades included (`crates/agora-hub/src/proxy.rs`, `web.rs:603`). Cloudflare is a
  guide (`docs/guides/remote-hub.md` section C); Agora runs no `cloudflared` and holds no Cloudflare credentials.
- `agora remote status`, `agora doctor`, the start line, and in the window the "Reachable from the internet at …" banner while a
  proxy name is on (rung 4's banner and rung 5's session list, 2026-12-01).
- The screen password (rung 1), refused-without-password rules (T38), the proxy-header rule that keeps a proxied visitor from
  being "the owner at the machine" (T36).
- Pairing for machines (ADR-0065: the owner's card with a number), device endorsement from a trusted device (ADR-0061 decision 3:
  "Ask another device to approve"), Settings > Devices and trust, Where you're signed in.
- **Not built:** browser sign-in by approval (ADR-0065 decision 6; the waiting screen `SignInWaiting.tsx` exists, the hub's path
  does not: `crates/agora-hub/src/pairing_net.rs:12`). Every new browser still needs `agora hub login` typed on the hub's machine,
  which is the step that makes remote use hard: the person must already have a terminal there.

## What breaks today under a `.ts.net` or tunnel name ("CORS")

Read from the code (file:line for each); "unconfirmed" marks what depends on what Tailscale or Cloudflare actually send, which no
test here covers.

| Area | Verdict | Why |
|---|---|---|
| Page, API calls, live connection | Works | The WebSocket address is the page's own (`apps/web/src/net/session.ts:33-34`); API calls are relative; no hard-coded host or port in `apps/web/src` beyond a placeholder text. |
| Content policy | Works | `connect-src` is built from the request's `Host` (`crates/agora-hub/src/web.rs:1017-1029`), so `wss://x.ts.net:8443` matches the page. |
| CORS, cookies, SameSite | Not involved | There are no cross-origin requests and no session cookie: the session is a bearer kept in `localStorage` (`session.ts:9,62`) and sent as the WebSocket subprotocol (`crates/agora-protocol/src/ws.rs:86-126`). The only cookie is the preview's. |
| Service worker | Not involved | There is none (`web.rs:193`); the manifest is relative (`web.rs:198-202`). |
| Host and Origin check | Works with one trap | With only `tailscale serve` on there is no check at all (it runs only while `remote-proxy` exists, `web.rs:603-605`). With serve and a proxy both on, the `.ts.net` name must also be given as `--host`, or tailnet visitors get `421` (`proxy.rs:256-258`; the guide says so). The port is ignored, so `x.ts.net:8443` matches `x.ts.net` (`proxy.rs:140-143`). |
| Three name lists | Breaks the "one list" request | `remote-names` feeds only the certificate (`crates/agora/src/hubcli.rs:550,844`); the proxy's names only the Host check; `<hub dir>/public-url`, written by hand, is the only source of notice links (`hubcli.rs:466`, `notifier.rs:72-84`). |
| Proxied visitor is not "local" | Works (step 0) | Any `tailscale-*` or `x-forwarded-*` header from loopback makes the address unknown, so the password applies (`web.rs:426-447,665-669`, T36). Step 0 saw `tailscale serve` keep `Host` as `x.ts.net:8443` and add both kinds of header, and the sign-in page asked for the password. |
| Previews | Breaks, by design | The entry check needs the hub's own port in `Host` (`crates/agora-hub/src/preview_net.rs:319-322`); 8443 or a tunnel's 443 is refused with `preview.unavailable`, and the preview ports are not forwarded. |
| Passkeys | Works per name only | `rpId` is the `Host` without its port (`passkey.rs:159-164`), and the origin must equal `Host` exactly (`passkey.rs:190-194`): a passkey made on one name is not offered on another. Browsers never accept an IP address as `rpId`, so the LAN IP never had passkeys. |
| Device key, session | Per name | The device key (IndexedDB `agora-device`, not extractable, `apps/web/src/net/approval.ts:202,279`) and the session belong to one origin: a phone that opens the `.ts.net` name is a new device and must be trusted again. |
| New-machine steps | Breaks | The empty Machines page offers `agora node enroll --hub wss://${host}` with the page's host (`apps/web/src/components/FleetConsole.tsx:311`), which behind serve is `x.ts.net:8443`. Nodes pin the hub's CA and use client certificates (`crates/agora-node/src/hub_notify.rs:51,63`), which cannot pass a proxy that ends TLS. |
| Desktop app | Breaks through serve or a tunnel | It trusts only the hub's CA (`crates/agora-desktop-tunnel/src/lib.rs:276-279`). It works on the tailnet name at the hub's own port, which needs the hub to listen beyond loopback. |
| Both on: rate-limit bucket | Confirmed (step 0) | With a proxy on, a loopback peer's trusted header is believed (`proxy.rs:322-324`). `tailscale serve` passes a visitor's own `Cf-Connecting-Ip` or `X-Real-Ip` through unchanged, so a tailnet visitor can choose their sign-in bucket. Never local (`proxy.rs:344-352`), so only the lockout bucket is at stake. |
| `agora web` link | Works on the machine only | `https://localhost:PORT/#code=…` (`crates/agora/src/frontdoor.rs:1158-1181`); the code itself works on any name. |
| Push links | Partly | Notices put a page link in the text when `public-url` is set; there is no `Click` header (`crates/agora-hub/src/deliver.rs:176-190`). |

**In short:** nothing like CORS breaks; the window works under any name. What surprises a person: two lists to keep in step, a
notice link that does not follow the way in, previews and the new-machine hint that assume the hub's own port, and every name
being a new device. This Mac has Tailscale running with MagicDNS and HTTPS certificates (version 1.104.7), so the unconfirmed rows can
be settled with a real `tailscale serve` on a scratch hub, once the maintainer allows that. Step 0 did that on 2026-12-10 (below).

## The plan

The decisions are in Amendment A. In the order they would be built, each step under an hour, each reviewed (auth and networking
are risky), each with its gates (Rust checks, web typecheck/tests/build, screenshots in both themes, `scripts/check-docs.sh`):

0. **Probe, no code** (needs the maintainer's OK, because it turns on `tailscale serve`): a scratch hub on loopback behind a real
   `tailscale serve` on this Mac's tailnet, opened from a phone on the tailnet. Capture the `Host`, `Origin` and every header that
   arrives, the WebSocket upgrade, the password ask, and `agora remote off` afterwards. Settles the unconfirmed rows.
1. **One name list (A1), no schema.** The hub derives one set and judges `Host`/`Origin` against it while any way in is on; the
   notice link defaults to the way in that is on. Tests: serve and proxy together without `--host` for the tailnet name; a foreign
   `Host` and a look-alike `Origin` refused; a LAN peer unchanged.
2. **Say it instead of failing (A6), no schema.** The new-machine steps show the hub's direct address; previews through a way in
   say why they are unavailable. (The guide's stale line saying the window shows no banner was corrected with this plan.)
3. **Browser sign-in by approval (A5.1, ADR-0065 decision 6).** The hub's HTTP path per `docs/specs/pairing.md` section 6 (rates,
   4 slots, the poll token, the session returned once), the card "A new device wants in", the push with a count. Schema only if the
   card needs a field it lacks; the spec says new messages are append-only.
4. **Allow and trust in one press (A5.2).** The request carries the device key; the card shows the fingerprint and signs the
   ADR-0061 endorsement when the approving device is trusted. Schema: a field for the key on the request (the maintainer's OK).
5. **The reach place, read-only (A2).** Status from the hub with the T37 bounds; the Funnel warning; links to the device lists.
6. **Tailscale on and off from the window (A3).** `agora-remote-access-v1` to the hub machine's node; the node runs the shared code
   of `agora remote`; `remote.from_window` in local policy; audit on both sides. Schema: the new request and result.
7. **The Cloudflare form (A4)** on the same request, with the filled-in `cloudflared` lines and the Access warning to tick.
8. **QR (A5.4)**: the address only, in the reach place and the "Add a device" step.

Each step adds its threat-model row when built (Amendment A lists them), and its changelog fragment when the person sees it.

## Step 0: what a real `tailscale serve` does (2026-12-10)

The person allowed it on this Mac, 2026-12-10. Tailscale 1.104.7. A header-echo server and then a scratch hub (Agora 0.3.64, its
own folder, loopback only, a screen password) were put behind `tailscale serve --https=8443`, tailnet only, never Funnel. The
visitor was this Mac itself on its tailnet name (curl, Node's WebSocket, headless Chrome), not a phone. Afterwards
`tailscale serve status` said "No serve config", the port refused connections, and the scratch hub and its folder were deleted.

- **What arrives.** The hub's peer is loopback. `Host` and `X-Forwarded-Host` are `x.ts.net:8443`, `X-Forwarded-Proto` is
  `https`, and `X-Forwarded-For` holds one value, the visitor's tailnet address. `Tailscale-User-Login`, `-Name`, `-Profile-Pic` and
  `Tailscale-Headers-Info` name the visitor's tailnet account. A visitor's own `X-Forwarded-*` and `Tailscale-User-*` are replaced and
  `Forwarded` is dropped, but `Origin`, `Cf-Connecting-Ip` and `X-Real-Ip` pass through unchanged (the rate-limit row above).
- **The window.** The page is served over HTTP/2 with a Let's Encrypt certificate. `connect-src` names `wss://x.ts.net:8443`. The
  WebSocket upgrade, with its subprotocol, opens on `wss://x.ts.net:8443/`. The sign-in page asks for the screen password ("You are
  signing in from another machine"). A wrong one is refused, and code plus password sign in.
- **The new-machine steps** on the empty Home page say `agora node enroll --hub wss://x.ts.net:8443 …`, as the table predicted.
- **`agora remote`.** `agora remote tailscale --serve` refuses without a password (`remote.password_required`). With one, it adds
  the rule, writes `remote-serve` and `remote-names`, and the running hub takes the names. `agora remote status` then says
  "Tailscale: reachable". `agora remote off` removed only its rule and its names.
- **First open is slow.** The very first request to the name after serve came on waited over 30 s (curl gave up), presumably while
  Tailscale fetched the certificate; every later request answered at once. A guide line for step 5 or 6: the first open can take
  half a minute.
- Not covered: a second device, previews through serve, and serve and a proxy together.

## Questions for the maintainer

The four open questions at the end of Amendment A. (The fifth, whether step 0 may turn on `tailscale serve` on this Mac's tailnet
for a scratch hub, was answered yes by the person on 2026-12-10; the results are above.)

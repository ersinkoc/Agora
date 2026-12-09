# Hub HTTP and WebSocket audit (t-5216)

2026-12-09, macOS. Initial baseline `96a4f76c2`. The audit covers the first request, upgrade, assets, response headers, body
bounds and opening limits. The [front-door audit](2026-12-09-evidence-audit-front-door.md) covers sign-in and device trust, and the
[plugin audit](2026-12-09-evidence-audit-plugins.md) covers the frame's browser sandbox and alias paths.

## F2550 · Private POST refusals kept the ordinary cache policy · Low

The [protocol's HTTP section](../specs/protocol.md) specifies `Cache-Control: private, no-store` for private POST responses.
The body-length guard returned early with the ordinary `no-cache` policy. This affected invalid length headers and requests
over the body limit. Their empty responses carried no private data. The correction sends these responses through the existing
private response writer, preserving the status, body limit and empty response (`e0d61a726`).

The test calls the request router over an in-memory stream. A valid private response is the control. The separate cases assert
the status and private cache header for preview entry, password settings and passkey registration. The fixture uses no real
password, session, preview or passkey.

## Coverage

| Surface | Evidence and scope |
| --- | --- |
| Proxy and WebSocket upgrade | The proxy gate applies before handing an upgrade to the WebSocket parser. Existing live loopback coverage checks the configured public host, foreign host, foreign Origin and proxy file changes. The address and Origin rules are those of T40 and T41 in the [threat model](../security/threat-model.md). |
| Direct requests and loopback TLS | Browsers still need a valid session bearer to subscribe. The direct path does not inherit the configured proxy's Host and Origin policy. The default CLI hub enables TLS; a disposable TLS test examines certificate-name enforcement on a loopback listener without external DNS or a production proxy. |
| CORS and response headers | The HTTP writer does not emit CORS grants. Normal and error responses carry `nosniff`, frame and referrer restrictions, and a CSP. The plugin frame uses its own policy on the exact route, covered independently by t-5146. |
| Asset resolution and MIME types | The shared asset picker checks relative path components and looks up embedded names literally. It does not URL-decode them. Existing asset tests cover the root boundary and the packed and directory-backed assets. Missing extensionless paths use the app shell. |
| Body sizes and writes | The HTTP reader caps heads at 16 KiB and consumes at most 8 KiB for the JSON POST routes it serves. This server has no multipart upload route. File operations and plugin packages use their own wire commands or catalog fetches, with separate bounds. The prior plugin audit covers package installation. |
| Metrics and health | The metrics endpoint is off by default. When enabled it requires the owner or a metrics token. Existing live integration tests cover role, token, revocation and disabled-route behavior. Window health comes from connection heartbeats; there is no dedicated health endpoint in this HTTP router. |
| Slow and idle openings | The read deadline covers the request head and body. Opening slots are bounded per address and in total for counted peers. Loopback and trusted proxies are explicitly exempt, as are recently authenticated addresses. Existing gate and live timeout tests exercise these boundaries with local fixtures. Sustained resource exhaustion testing is outside this audit. |

## Loopback name checks

An address change does not change the name the TLS client authenticates. The disposable hub bound only to `127.0.0.1` and
presented a leaf issued for `localhost`. The test accepted the configured name, read a real HTTP response and verified its
security headers. A connection to the same address with the same CA and an unlisted test name failed during the TLS handshake,
before HTTP. The existing real-socket proxy test independently refused a foreign Host and Origin before WebSocket upgrade.

| Listener | Foreign name or missing credential |
| --- | --- |
| CLI hub HTTP routes and WebSocket on the hub port | Production uses the TLS listener for both. The disposable direct TLS test refuses an unlisted name before HTTP. In the non-TLS test and development path, private answers and window subscriptions still require their corresponding bearer. |
| Desktop tunnel and `agora panel` | These are plain HTTP on an exclusive loopback port and share the same tunnel. It allows exactly one Host naming its own address and port and checks an Origin when present. A foreign Host is refused before dialing the hub. |
| Hub preview ports | The listeners use the hub's TLS acceptor. Entry requires a ticket, and subsequent requests require the corresponding preview session. The node connects outward to the agent application's loopback port after authorization. |
| Optional node GitHub webhook | This receiver is plain HTTP on loopback behind the configured HTTPS proxy. Its parser requires the configured Host, and enqueueing a delivery requires a valid body signature for the configured app. It has no read operation. |
| Node control and mesh | These use local sockets or platform pipes rather than an HTTP listener. |

These checks do not exercise browser DNS caches, certificate warning overrides or an external proxy that terminates TLS.
No live DNS service was needed for the name and Host checks.

## Verification

- The F2550 assertion failed on the baseline and passed three additional targeted runs after the correction.
- The full macOS hub suite passed 1,496 tests. Workspace Clippy, formatting and the documentation check passed.
- The disposable loopback TLS test, the real-socket proxy guard, 40 direct web tests and 13 opening-gate tests passed.
- The existing desktop and panel tests passed against local upstream fixtures. The existing node webhook parser test passed
  for the configured Host, a foreign Host and the request-length checks. These used previously built macOS test binaries.

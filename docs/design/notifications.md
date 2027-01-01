# Notifications

Pipeline: event → rule → channel → delivery.

- **Triggers:** agent `blocked`, agent `done`, approval requested, task completed, node offline, budget
  threshold, update available.
- **Channels:** in-app toast and badge; desktop OS notification (Tauri); phone notifications through ntfy and a link to the PWA (ADR-0051); email;
  webhook (Slack/Discord/Teams through webhooks first).
- **Per-user preferences:** per trigger and channel, quiet hours, "only when I am not looking at it".
- **Dedupe and batching:** collapse repeated states; digest mode for low-priority events.
- **Localization:** notification text rendered in the recipient's locale from Fluent keys.
- Approval notifications include deep links; acting on them still requires a signed approval (ADR-0020).

## Implementation status
`agora-hub::notify` implements the rule step: per-trigger channel preferences, quiet hours (wrapping midnight; only the in-app badge
stays on), "only when I am not looking at it", dedupe over 60 s, and a digest for low-priority triggers. Text is rendered from
`locales/en/notify.ftl`. Delivery: `agora-hub::deliver` sends to `ntfy` topics and `webhook` URLs (Slack and Discord take the same JSON post) over
plain HTTP/1.1 with rustls for `https` (system root certificates), 10 s timeouts, one short request per try. `agora-hub::notifier`
watches the hub's live events (an approval waits, an agent is blocked or done, a machine went offline), routes them through the
rules above and sends from a thread of its own; it also sends a notice when requests to join wait for the owner (ADR-0065, at most one a
minute for the hub, a count and the hub's page only), on purpose outside quiet hours and "only when I am not looking": the owner has just
opened the switch, which closes within minutes. With `<hub dir>/public-url` set to the hub's address, a waiting-approval message ends with a link to it (`/#/approvals/<id>`, ADR-0046), and a message about an agent that waits or finished ends with a link to that agent (`/#/agent/<node>%2F<id>`, ADR-0067 rung 2); on a phone the approval link opens the agent that asks. Targets are listed in `<hub dir>/notify`, one `ntfy URL` or `webhook URL` per line;
`hub run` reads it at start. Web Push is not planned (ADR-0051). Not yet: desktop notifications from the hub, email, Teams-style webhooks, the digest
delivery, stored per-user preferences, the settings screen, (`agora hub notify --ntfy URL | --webhook URL` adds a target, `--test` sends a test message to each, no option lists them).

**A target that is down** (`agora-hub::notify_again`): each notice is sent at once; one that certainly did not arrive (no connection, no TLS
handshake, or the server said 429 or 503) waits in that target's own list, in memory, and is tried again after 15 s, 30 s, 1 min, then every
2 min, for at most 10 min. After a 500 or 502 it is sent at most twice more: a proxy before a stopped server says so, but a server that took
the notice may too, so a rare second ring is possible. Anything else is sent once: when the request left and no answer came (also 504) it may
have arrived. Before each try the hub looks whether the notice is still true: an answered or expired request is never told late, and what is
not true at that moment (the machine is just connecting again) is passed by and looked at again. Requests go before news, one notice per
subject waits, and a target that is down holds up no other. After a restart of the hub the machines say their waiting requests again and they
are told then; other waiting notices are lost. Two limits: a request's end is its machine's time and is compared with the hub's clock, so a
hub whose clock runs ahead gives it up early; and that an agent finished is not told late when the agent ended meanwhile.

Phone delivery uses the ntfy app. For instant delivery on iOS, even a self-hosted ntfy needs an upstream connected to Firebase/APNS;
without that upstream, delivery can take hours. The upstream receives poll requests, including timing and a message identifier;
the phone fetches the notification content from the ntfy server. Self-hosting alone therefore does not promise instant iOS
notifications without third parties. See [ntfy's configuration](https://docs.ntfy.sh/config/#ios-instant-notifications).
- The web window's own notification while it is in the background (a `Notification` of the browser, turned on by a click in This device) is generic and never carries a request's text ([main-window.md](../ux/main-window.md#needs-you-loudly), T44).

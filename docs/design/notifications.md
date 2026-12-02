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
plain HTTP/1.1 with rustls for `https` (system root certificates), 10 s timeouts, one short request per notice. `agora-hub::notifier`
watches the hub's live events (an approval waits, an agent is blocked or done, a machine went offline), routes them through the
rules above and sends from a thread of its own; it also sends a notice when requests to join wait for the owner (ADR-0065, at most one a
minute for the hub, a count and the hub's page only), on purpose outside quiet hours and "only when I am not looking": the owner has just
opened the switch, which closes within minutes. With `<hub dir>/public-url` set to the hub's address, a waiting-approval message ends with a link to it (`/#/approvals/<id>`, ADR-0046), and a message about an agent that waits or finished ends with a link to that agent (`/#/agent/<node>%2F<id>`, ADR-0067 rung 2); on a phone the approval link opens the agent that asks. Targets are listed in `<hub dir>/notify`, one `ntfy URL` or `webhook URL` per line;
`hub run` reads it at start. Web Push is not planned (ADR-0051). Not yet: desktop notifications from the hub, email, Teams-style webhooks, the digest
delivery, stored per-user preferences, the settings screen, (`agora hub notify --ntfy URL | --webhook URL` adds a target, `--test` sends a test message to each, no option lists them).

Phone delivery uses the ntfy app. For instant delivery on iOS, even a self-hosted ntfy needs an upstream connected to Firebase/APNS;
without that upstream, delivery can take hours. The upstream receives poll requests, including timing and a message identifier;
the phone fetches the notification content from the ntfy server. Self-hosting alone therefore does not promise instant iOS
notifications without third parties. See [ntfy's configuration](https://docs.ntfy.sh/config/#ios-instant-notifications).
- The web window's own notification while it is in the background (a `Notification` of the browser, turned on by a click in This device) is generic and never carries a request's text ([main-window.md](../ux/main-window.md#needs-you-loudly), T44).

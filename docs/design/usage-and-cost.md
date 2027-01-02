# Usage, cost, and quotas

Goal: per agent, project, node, and account: tokens in/out, estimated cost, and subscription quota status.
Three separate data sets, each with its own source of truth.

## 1. Usage (what was consumed)

Sources, in order of preference:
1. Adapter or ACP-reported usage (`usage/report`), including the model id.

   However usage arrives (adapter, ACP or the agent's own usage file), the node gathers the reports of one agent, model and currency
   for 5 seconds and logs them as one `AgentUsageReported` (`agora-node::usage_merge`). Token and cost counts are growths, so the sum
   is exact; the context level is the latest. An agent's usage is logged before its end. A node that stops cleanly (`agora down`, a service stop or restart, the restart
   after an update: `SIGTERM`, caught on Unix, ADR-0104 O2; on Windows the node's stop event, M2.6, or Ctrl+C in its console) logs all it was still gathering first; a
   node killed outright (a crash, `SIGKILL`, `TerminateProcess`) does not, and up to 5 seconds of each agent's usage is lost then. This keeps the hub's log, which it replays at every start, from being mostly usage reports (performance.md, R4).
2. Telemetry the agent exports (for example OpenTelemetry). The node runs a local OTLP receiver and injects the
   exporter configuration at launch (`[usage] source = "otel"`).
3. Agent-local usage logs parsed per manifest (`[usage] source = "file"`).
4. None: show "usage unavailable" rather than guessing.

Usage records: `{ agent_id, account, model_id, input_tokens, output_tokens, cache_read, cache_write, at }`.

## 2. Prices and models (what it costs) — models.dev

Decided in ADR-0021.

- Catalog: `https://models.dev/api.json`, fetched by the hub, cached, with a bundled snapshot per release.
- Cost estimate = usage tokens × catalog prices per million tokens (input, output, cache read, cache write).
- Model id mapping: the manifest or adapter maps the agent's reported model id to a models.dev
  `provider/model` id (`[usage.model_map]` in the manifest).
- Overrides: hub-local table for negotiated prices and private models.
- If the agent reports its own cost, that value wins and the estimate is shown only as a comparison.
- Gaps found in models.dev are contributed upstream.

## 3. Quotas (how much is left) — quota profiles

> ADR-0091 (accepted) replaces this section: plan limits are shown from the tools' own output (percentage and reset time), not from profiles or
> estimates. Built so far: the schema (`AgentQuotaObserved`) and the node reader for Codex (`[quota]` in the manifest); the hub table and the
> window follow. The text below is the earlier idea and is kept for the record.

Subscription plans (for example rolling multi-hour windows, weekly caps, per-plan message or credit limits) are
not in models.dev and change often. They are kept as **quota profiles**: versioned data files distributed
through the adapter registry, so they update without a release, exactly like agent manifests.

```toml
id = "example-provider/pro"
display_name = "Example Pro"
version = "2026.11.07.1"
last_verified = "2026-11-07"
confidence = "community"        # official | observed | community | unknown

[[windows]]
kind = "rolling"                # rolling | calendar_week | calendar_month | fixed
duration = "5h"
unit = "messages"               # messages | tokens | requests | credits | usd
limit = 0                       # 0 = unknown; show usage without a bar

[[sources]]
url = "https://example.com/plans"
note = "Official plan page"
```

Precedence for what the window shows:
1. Quota status reported by the agent itself (adapter, ACP, or parsed agent output/limits messages).
2. Observed limits: when an agent reports a rate-limit or quota-exhausted event, the node records the
   consumption at that moment; repeated observations calibrate the profile locally.
3. The quota profile.
4. Unknown: show consumption only, never an invented limit.

Every quota number in the UI shows its confidence and last verification date.

### Building the quota knowledge over time

Quota facts are researched continuously, not decided once (backlog `research.md`):
- Survey open-source projects that already track usage and limits for each agent (log parsers, usage
  dashboards, status-line tools) and record what they read and how.
- Read official plan and rate-limit documentation per provider.
- Collect observed limit events from opt-in users (anonymized: plan id, window, consumption at limit).
- Every profile entry cites its sources; disagreements are recorded, not hidden.

## Implementation status
`agora-hub::usage`: models.dev catalog parsing, overrides, exact micro-USD estimates, reported-cost-wins, totals that keep
reported, estimated and unpriced apart. ADR-0033 is built: the hub embeds a trimmed models.dev snapshot (`crates/agora-hub/data/prices.json`, rebuilt by
`scripts/update-prices.sh`), `agora hub prices update` fetches the live catalog on request into `<hub dir>/prices-catalog.json` (each connect, read or write
at most 10 s, inside TLS too, and the whole fetch at most 120 s), and
`<hub dir>/prices.json` overrides (USD per million tokens) sit on top, edited with `agora hub prices set|unset` and shown with
`agora hub prices show`; an override of `provider/model` also wins for the bare id. Models missing from a fetched catalog keep their
bundled prices, marked as gone; fetched prices win for models still listed. The displayed catalog date belongs to the fetched list,
so an estimate from a bundled fallback may use an older price. ADR-0021's periodic fetch is built and off until
the owner runs `agora hub prices auto on` (about daily, spread by chance, backing off after failures; `<hub dir>/prices-auto`), and a running
hub takes a change of the price files within 5 s (`crates/agora/src/pricefeed.rs`). A kind's `[usage.model_map]` is applied by the node
to the model it reports with the agent's usage. A bare model id (what agents report) takes its first-party
provider's price, or the only provider that lists it; several resellers with different prices give no estimate. The
`usage.report` command returns tokens and the estimate per agent; the window shows it in Focus and per machine, always as an
estimate with the price date. Not yet: quota profiles, per-day totals (the hub keeps no usage history yet; per-project totals are summed in the web client from the hub's per-agent answer), budget alerts, agent-reported costs.

## The bundled snapshot

The snapshot in `crates/agora-hub/data/prices.json` is what a hub prices with until it fetches the live catalog (ADR-0021: a copy per
release). It is refreshed by hand before the release commit: `scripts/update-prices.sh` brings it up to the live catalog (one that does
not parse, or holds no price, changes nothing), and the change is a commit of its own. A model the catalog no longer names keeps its last
price: the hub computes a cost when it is asked, so dropping the model would take away a cost people already saw. It is marked `"gone": true`: it still
answers its exact `provider/model`, but a reseller's such price has no say for a bare model id while any provider still lists it. The script prints what
a person has to look at before the commit: each changed price of a maker (Anthropic, OpenAI, Google, Mistral, DeepSeek, xAI), to be
compared with that maker's own page, since models.dev can carry a price that starts later (then the model and the day go into
`prices.later`, and the script leaves its price alone until that day); and each model whose bare id gets no estimate
any more because providers now disagree. `prices.date` beside the list names the day of the last refresh; a price corrected by hand
never moves it. `scripts/check-prices-age.sh`, a step of `scripts/local-ci.sh`, fails when that day is more than 30 days ago.

Whether the live catalog still has the shape the table reads is checked by `scripts/check-prices-catalog.sh` (it must parse and hold
the providers the usage report needs, Anthropic, OpenAI and Google, with a floor of priced models each, and at least a thousand in
all). It is a step of `scripts/local-ci.sh`, which is the gate before a release is tagged: exit 1 fails the run, so the catalog's
change is fixed (the parser in `agora-hub::usage`, `update-prices.sh`) before the tag; exit 2 (models.dev not reachable from that
machine) is only said. The release workflow's `prices` job runs the same check as a report only (`continue-on-error`): the tag is
already pushed by then, so a third party's catalog never fails a published tag half-built. `scripts/test-check-prices-catalog.sh`
tests the check on small catalogs, with no network.

## Views

Totals per project and day; per agent session; per account; quota bars with confidence; budget alerts through
notification rules.

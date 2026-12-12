# 0091. The plan limits of subscription agents are shown from the tools' own output
Status: Accepted
Date: 2026-11-19

Accepted: 2026-11-19 (the maintainer's explicit message in the merger chat: "ADR-0091'i kabul ediyorum"). The open questions' proposed answers stand: percentage and reset time only, the Claude Code reporter rung is decided when the Codex rung is built (and needs its own acceptance by name), notices at 95 percent off by default.

Builds on ADR-0042 (usage from agent files), ADR-0021 and ADR-0033 (the catalog and price estimate), ADR-0004 (agents are manifests),
`docs/design/usage-and-cost.md` section 3 ("quota profiles", not built). Touches ADR-0020 (approvals, for the Claude Code reporter), the
invariant "Secrets never leave the node" and the threat model.

Origin: the maintainer: agents on a subscription (Claude Code, Codex and others) have plan limits, so the window must show how much of the
limit is used and when it resets. Dollar amounts are not wanted: people on a plan do not pay per token.

## Context
- Agora measures tokens from the agents' own files (ADR-0042) and shows them in the Usage panel. It knows nothing about plan limits.
- Codex writes, in its own session file under the user's home, `token_count` events that carry `rate_limits` (a primary window with
  `used_percent`, `window_minutes`, `resets_at`, optionally a secondary window, and account fields such as `plan_type` and a credit
  balance). The node already reads that file for tokens. There is no official documentation of the format; it is known from the file
  itself and from community sources, so a reader must tolerate change.
- Claude Code documents (statusline input) `rate_limits.five_hour` and `rate_limits.seven_day` with `used_percentage` and `resets_at`
  for subscription users, only after the first reply of a session, each window possibly absent. Its session files carry no limit
  information. Getting the numbers means Agora installs a status line reporter in the user's Claude settings (or starts the agent with
  its own settings file), which edits something the agent trusts and may displace a status line the user already has.
- A vendor usage endpoint with the user's token exists for some tools. Agora does not use it: it needs the user's credential, it is not
  documented as supported, and the secret must never leave the node.

## Decision
1. **A limit observation is a small neutral record:** `{ tool, window, used_percent, resets_at, source, observed_at }`. `window` is
   `five_hour`, `seven_day`, or `minutes:<n>` for anything else (the label is derived from the window length, never from a field name
   such as "primary"). `used_percent` is 0 to 100 and clamped; `resets_at` is a time the node bounds (not in the past by more than a
   day, not more than 31 days ahead). Credits, balances, plan names, account ids, tokens and anything else the tool reports are not part
   of the record and are never forwarded. A strict allow-list of fields, in code, with a test.
2. **Codex first, from the file the node already reads.** The usage reader of ADR-0042 gets an optional `[quota]` mapping in the manifest
   (JSON paths for percent, window length and reset), so no agent-specific Rust is needed, and a malformed or missing field just means
   "unknown". Nothing is installed, nothing is called, no credential is touched.
3. **Claude Code only with its own ADR-gated step.** The first build rung does not touch Claude's settings. A later rung may start Claude
   Code with a settings file written by the node that adds a status line reporter (the node writes to a private path, the reporter writes
   only the allow-listed record to a socket the node owns), after the maintainer accepts that rung by name in its own ADR amendment. It must
   keep a user's own status line working by chaining to it. Until then Claude Code shows "unknown" for limits, and says why.
4. **Fresh, stale and unknown are different things.** A window is shown with "observed N minutes ago". After `resets_at` passes it is shown
   as "reset" (not as the old percentage) until a new observation arrives. With no observation the window shows "unknown". A limit is
   never invented from token counts or from a profile.
5. **A new message, not a changed one** (the schema is append-only): `AgentQuotaObserved` as an event to the window, with a capability
   (`usage.quota`); `AgentUsageReported` is unchanged. The hub keeps the last record per agent kind and machine in its snapshot (a small
   bounded table), nothing else.
6. **Where it shows:** the Usage panel gets one bar per tool and window, with the reset time and the age of the observation; an agent card
   shows a small chip from 80 percent and a stronger one from 95 percent; the start window shows a hint (it does not block) when the chosen
   kind's window is at 95 percent or more, with the reset time. All text in the UI's own words, from `locales/`.
7. **No money anywhere.** The record has no price field, and the UI shows no currency.

## Open questions for the maintainer
- Show the percentage only, or also a rough "enough for about N more minutes" estimate? (Proposed: percentage and reset time only; an estimate
  would be a guess.)
- Accept Claude Code's reporter rung at all, or leave Claude Code at "unknown" until the vendor offers a supported local source?
  (Proposed: decide when the Codex rung is built.)
- Notify (desktop, phone) when a window passes 95 percent? (Proposed: yes, as a normal low-priority notice, off by default.)

## Consequences
Manifest format (`[quota]`, additive, `min_engine` raised), schema (a new event and a capability, golden fixtures, ADR-gated schema PR), the
node reader with tests (a Codex-shaped file with and without the secondary window, malformed fields, a hostile value out of range,
fields that must never appear in the record), the hub (snapshot table), the web client (Usage bars, card chip, start hint), the TUI later,
docs (`docs/design/usage-and-cost.md` section 3 is replaced by this), the threat model (a local file feeding a number the window shows:
untrusted, clamped; the reporter rung: a settings file the agent trusts).

## Build order
1. Schema PR (after acceptance).
2. Node reader and the Codex manifest mapping.
3. Hub snapshot table and the web Usage bars, chip and start hint.
4. Optional, separately accepted: the Claude Code reporter rung.

## Status of the build
- Step 1 (schema): done. `AgentQuotaObserved` is `Event` arm 67 with `node_id`, `tool`, `window`, `used_percent`, `resets_at_ms`, `source`,
  `observed_at_ms` (the record of decision 1 plus the machine it belongs to, which decision 5's table needs as a key), capability
  `usage.quota` (passed by the hub), golden fixtures, `docs/specs/protocol.md`. The hub only routes the event (visible with its machine).
- Step 2 (node reader, Codex mapping): done. Manifest `[quota]` (`[[quota.window]]` with `percent`, `minutes`, `resets` paths; `ENGINE_VERSION` 5, so
  a manifest with it says `min_engine = 5`; only with `[usage.file]`), the shipped `codex` manifest maps `rate_limits.primary` and `.secondary`
  (the label comes from `window_minutes`: 300 five_hour, 10080 seven_day, else `minutes:<n>`; `resets_at` is read as seconds, or as milliseconds
  from 100 000 000 000 up). The reader is `agora-adapters::usage` (an allow-list of three numbers by construction, values must be numbers); the
  node's `usage_quota::QuotaGate` bounds them (percentage clamped, reset time within a day back and 31 days ahead, else dropped), sends on change
  only, at most one per tool and window every 5 seconds (the newest waits and is sent when due), at most 32 windows; only the agent's own file
  counts. The node advertises `usage.quota`. Threat model T50. The Codex mapping was written from this ADR's description and community sources;
  it was not checked against a real rollout file here (no real user data was read), so the first run on a real Codex is the check.
  Checked 2026-12-12 (M2.8, agent-225): a real rollout of codex-cli 0.175.0 on blackview, read for its key paths and window numbers
  only, has `payload.rate_limits.primary` with `used_percent`, `window_minutes` 10080 and `resets_at` in seconds, `secondary` null,
  and keys the reader never takes (`limit_id`, `limit_name`, `credits`, `plan_type`, `individual_limit`, `spend_control_reached`,
  `rate_limit_reached_type`). The shipped mapping reads it as `seven_day`
  (`the_shipped_codex_manifest_reads_the_0_175_rate_limits`, made-up values in that shape).
- Review follow-ups (same PR): a file read from its start sends only the newest report per window, stamped with the line's own time (`[quota] at`, RFC 3339) or
  the file's, never later than now; an observation older than the newest of its window is dropped; `five_hour` and `seven_day` are never evicted by invented
  `minutes:<n>` windows (30 of those, oldest offered goes first); the node prints a line at start when a folder manifest replaces a built-in kind.
- Step 3 (hub table, web Usage bars, chip, start hint): done. The hub keeps the newest `AgentQuotaObserved` per (machine, tool, window), at most 64 per
  machine (the oldest goes), only for the machine that sent it, and replays it after a snapshot at the snapshot's position (as the settings and
  commands of ADR-0090), scoped to the machines a window may see and left out for a forgotten one. The web client folds it into its view and
  draws it from one provider with one clock (30 s): bars in the Usage panel per machine, "Reset" after the reset time, "Out of date" past the
  window's own length, "Unknown" with a reason, the card and row chip from 80 percent (fresh readings only), the start hint from 95 percent
  that never blocks. The tool's name is the agent kind with a capital. No schema change.
- Review follow-ups (same PR): `observed_at_ms` is cut to the receiver's clock plus 2 minutes (hub at the session, web at apply; comparing the cut
  times), and a window with no reset time is "reset", never fresh for ever. "Unknown" became one quiet line ("No limit information from this tool:
  kinds"), only for kinds known to have plan limits (`PLAN_TOOLS` in `net/quota.ts`: codex, claude-code, claude), never one block per machine; an
  agent is matched to its machine by id only, never by display name. Privacy: plan limits go to windows with no project scope only, not to project
  members (`scope.rs`). Bounds are 64 per machine on both sides, found per machine. Units of time are locale strings. Forgotten machines keep their
  last readings until they return (`docs/specs/protocol.md`).
- Step 4 (Claude Code reporter): accepted by name 2026-11-30 (the maintainer, in the merger chat: "evet", answering the recommendation list: "Claude Code plan limits"), as decision 3 describes it: the node
  starts Claude Code with a settings file it writes to a private path that adds a status line reporter, the reporter writes only the
  allow-listed record to a socket the node owns, and a person's own status line keeps working by chaining to it. Built, with the fake
  agent: manifest `[status_line]` (engine 10), the settings file beside the hooks (one file, one flag), `agora agent statusline`, the
  socket line `agora/report_quota` with its own rate, `source = "statusline"`, the person's own status line chained from their
  user-level settings only; `agents.self_report` covers it. Not in the shipped `claude-code` manifest until the maintainer checks it
  on a real version (stdin shape and `--settings` checked on Claude Code 2.1.332's help and documentation, no real session run).

## Amendment A (Accepted 2026-12-12): a tool's plan limits read from a command it offers

Status: Accepted 2026-12-12 (the maintainer, 2026-12-12: "11 öneriyi de kabul ediyorum"). Written for M2.8 by agent-225, at agent-224's request; it waits for the maintainer's acceptance by name, as step 4 did.

### Context

Of the shipped kinds after Codex and Claude Code, only Antigravity has plan windows, and it gives them only through a command:
`agy usage --json` ("Show account quota usage", agy 1.5.28) prints `command.data.groups[].buckets[]`, each with `id`, `name`,
`window` (`weekly`, `5h`), `remaining_fraction` (0 to 1) and `reset_time` (RFC 3339). A real reading on blackview on 2026-12-12 (key
paths and window values only) had the group "Gemini Models" with `gemini-weekly` and `gemini-5h`. Nothing under `~/.gemini` holds it:
the command asks Google's service each time. WrongStack (its session files hold tokens only; `wstack usage` is a token and cost
summary) and OpenCode (provider API keys) have no plan windows to read.

### Decision (proposed)

1. **A command source.** A manifest may give `[quota.command]` instead of a file mapping: `argv` (the kind's own program and its
   arguments, from the manifest only, never from a setting, a repository or the hub; a folder manifest that replaces a built-in kind
   is already said at start), `select` (the path of the array of windows in its JSON output) and per window the same three numbers.
2. **When it runs.** Only while an agent of that kind runs on the machine, at most once every 5 minutes for the kind (not per agent),
   with a 10 second timeout (killed after it), stdout capped at 64 KiB (more is a failed reading), stderr dropped, no stdin, in the
   person's home, with the environment an agent of that kind gets. A failed or timed-out run is "no reading", never retried sooner.
3. **What is kept.** Exactly the allow-listed numbers, as from a file: a percentage, a window and a reset time per window, read as
   numbers or an RFC 3339 time by the manifest's paths. The raw output is never stored, logged or sent; names, ids, descriptions and
   anything else in it are dropped by construction. `remaining_fraction` is a new way to give the percentage
   (`used = (1 − fraction) × 100`, a fraction outside 0..1 drops the window). The window's label comes from a fixed map of the words
   the tool uses (`5h` → `five_hour`, `weekly` → `seven_day`), else `minutes:<n>` when a length is given, else the window is dropped.
   The same `QuotaGate` bounds apply (percentage clamped, reset time a day back to 31 days ahead, 32 windows, on change only, one per
   window every 5 seconds), with `source = "command"`. No schema change: `AgentQuotaObserved` carries it.
4. **The network call.** The command makes a request to the tool's own service with the person's login, on their behalf, as the
   person running `agy usage` would: one every 5 minutes at most, only while they use that tool here. Agora sends nothing of its own
   and reads only what the command prints.
5. **Antigravity first.** The shipped `antigravity` manifest gets `[quota.command] argv = ["agy", "usage", "--json"]` with the map
   above, at an engine version that says so; an older node ignores it.

### Threat model (proposed line for T50)

A command source runs the kind's own program, named by the manifest only, on a timer while that kind runs: it can do nothing an agent
of the kind could not, and it is bounded (5 minutes, 10 seconds, 64 KiB). Its output is untrusted as a file's is: only the
allow-listed numbers leave the reader. **Residual:** a hostile program at the manifest's path runs every 5 minutes as the person (as
it would at the agent's start); the tool's service learns of the polls, as of the person's own `agy usage`.

### Open questions for the maintainer

- Accept the command source and the Antigravity mapping (recommended), or keep plan limits to files and the status line (then
  Antigravity shows none).

### Built (t-6515, 2026-12-12)

`[quota.command]` at engine 35 (`agora-adapters` `manifest::QuotaCommand`, `usage::quota_from_command`), run by the node's
`quota_command` (through `doctor::output_within`); the shipped `antigravity` manifest names `agy usage --json`. Readings feed the
`QuotaGate` and a granted start's plan check, not the owner routes of ADR-0156 (a kind-level command names no account). Tests:
`agora-adapters` `a_commands_windows_are_read_by_the_paths_only`, `a_commands_windows_are_bounded`, `a_quota_command_is_validated`,
`shipped_manifests` `the_quota_command_fixtures_give_the_windows_the_output_says` (`fixtures/antigravity/quota-command.json`);
`agora-node` `quota_command` unit tests and `tests/quota_command.rs`
`a_kinds_usage_command_reaches_the_event_log_as_numbers_only_once_for_the_kind`. Not run against a real agy here: the key paths are the
amendment's reading on blackview.

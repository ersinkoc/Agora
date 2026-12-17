# Quota deduplication: one login on several machines (design note and real-data check)

Status: **decided 2026-12-17** ([ADR-0156 Amendment A](../adr/0156-plan-limits-for-a-project-and-handing-a-task-on-at-a-checkpoint.md)).
The maintainer accepted the twin-readings evidence, the amendment and the one-click "these are one account"; Claude email comparison
comes later. The build is **option A of section 10 with one change**: agent-224 made the maintainer's intent exact, so the fold is **automatic**
while the readings agree (every pair, fresh, no sticky memory) and the owner's "These are one account" is an additional durable
statement, with "Not the same account" as its undo; display only. Where section 10 says "suggest", read "fold automatically". Sections 3 and 8 are superseded by sections 10 and 11 and are kept as the record of how the design
changed after agent-246's attacker read. Written by agent-249 for t-10166; node-side facts are agent-42's
[identity facts page](2026-12-17-quota-account-identity-facts.md).


Read on origin/main d0f39f150: ADR-0091 (+A, B), ADR-0134, ADR-0149, ADR-0156, `docs/specs/protocol.md` (plan limits),
`crates/agora-node/src/{usage_quota,accounts}.rs`, `crates/agora-adapters/src/usage.rs`, `apps/web/src/net/{quota,quotaPlans,quotaView}.ts`,
`apps/web/src/components/Quota.tsx`, `crates/agora-tui/src/usage.rs`. No real account, binary or credential file was touched; section 9 read only the hub's own stored plan-limit readings.

## 1. What happens today (why 4 identical rows)

- A node reads a plan window from the tool's own output (Codex rollout file, Claude Code status line, `agy usage --json`) and sends
  `AgentQuotaObserved {node_id, tool, window, used_percent, resets_at_ms, source, observed_at_ms}`. **No account field exists, on purpose**
  (ADR-0091 decision 1: "account ids ... never forwarded", an allow-list in code with a test).
- The hub keeps the newest reading per `(node_id, tool, window)`. The window folds them per machine (`quotaView`), then into *plans*
  (`plansOf`, `quotaPlans.ts`): a plan is `group:<tool>:<group>` when the owner named a quota group for that machine and kind
  (ADR-0156, signed `QuotaGroupSet`), otherwise `machine:<tool>:<machine id>`. So **without owner groups every machine is its own plan**:
  one login on four machines = four identical cards. That is the maintainer's complaint. With groups the merge already works
  (one card, machines listed); nobody has to name them today, and nothing suggests it.
- Same model feeds the Usage place, the side panel and phone (`Quota.tsx`). The agent chips and the start hint are per machine and stay
  right (an agent runs on one machine). The TUI (`usage.rs`) lists per machine and does not read groups at all. The project view
  (ADR-0156 slice 2) only knows owner groups and treats an ungrouped machine as `coupling unknown`.
- ADR-0156 explicitly **rejects deriving a group from private fields** ("Agora never derives a group from an email, an organisation, a
  token or login output") and records why: a team plan has per-seat limits, so "same organisation" is not "same bucket". ADR-0149
  decision 4: "account-specific quota attribution requires a verified provenance mechanism and a separate decision". Any identity route
  below therefore needs an ADR amendment, not only code.

## 2. What identity can a node compute, per kind (facts vs. unknowns)  (CORRECTED by section 11 with agent-42's measured facts: Codex DOES have a run-bound, non-credential id)

| kind | non-secret identity source | known from the repo | status |
|---|---|---|---|
| claude-code | `claude auth status --json` -> `email` (subscription login only) | ADR-0149 already runs it (read-only, bounded, 16 KiB) and shows the email to the owner only; hub never stores it | usable, **Claude only**; the status line input has no account field that the repo knows of (unverified) |
| codex | none that is not a credential file. `codex login status` text is not parsed by Agora; `~/.codex/auth.json` holds tokens (a JWT with an account claim), which ADR-0091/0149 forbid reading ("never read a credential") | agent-225's real-rollout check lists the keys the reader never takes: `limit_id, limit_name, credits, plan_type, individual_limit, ...`: no account id; whether `limit_id` is account-wide is unknown | **no safe identity today** |
| antigravity / acp | `agy usage --json` keys are groups/buckets/window/fraction/reset; no account field in the amendment's reading | ADR-0091 Amendment A | **no identity today** |
| opencode, wrongstack | no plan windows at all | | n/a |

So an identity hash would cover Claude Code only, needs a new field, and for Codex/Antigravity would need either a credential read
(forbidden by the accepted ADRs) or a probe nobody has verified. The maintainer's examples are all three kinds, so identity alone does
not solve the request.

## 3. The generic signal that needs no identity: the readings agree  (AUTO-FOLD WITHDRAWN after agent-246's read: see section 10; the signal stays useful as evidence for a suggestion)

A plan window belongs to the account at the provider, not to the machine. Two machines signed in to one login therefore report the
**same window boundary**: `resets_at_ms` (all three sources give it to the second: Codex `resets_at` seconds, Claude status line
`resets_at`, agy RFC 3339 `reset_time`; the node's `QuotaGate` bounds it but never rounds it) and nearly the same `used_percent`. Two
different logins do not share a reset instant (a window starts at that login's own first message), and a team plan's per-seat windows are
exactly the case where they differ, so the ADR-0156 concern ("wrong for a team plan with per-seat limits") is handled by the data
itself. This uses only numbers the window already shows. No private field, no schema, no hub change, the same for every kind.

### Rule ("twin readings"), per tool, owner's window only
Two machines M1, M2 are twins for a tool when, for every *evidence window* both report, `|resets_at_ms(M1) - resets_at_ms(M2)| <= 5 s`
(real data, section 9: identical to the second for Antigravity, at most 3 s apart for Codex), **and** at least one evidence window
exists, **and** no shared window contradicts: when the two observations are within 2 minutes of each other their percentages differ
by at most 5 points (real data: at most 3; otherwise they are not one bucket, or one is not synced: never merge).
- **Evidence window** = a reading that is not `reset`, has `used_percent > 0`, and whose reset instant is *anchored*, i.e.
  `resets_at - observed_at` is not within 6 minutes of the window's full length. An idle window (0 %, nothing used yet) reports
  `now + length` and moves with every reading (real data: 124 of the 139 idle Antigravity five-hour readings are exactly that), so
  two **different** idle logins would "match": it is no evidence and must never confirm a merge. It also never contradicts one.
- A window only one machine reports is no evidence either way (Codex shows one window, Claude two).
- Twins form clusters (connected components). A cluster is one plan row: the freshest reading per window (as `plansOf` already does for
  groups), the machine names listed, "also on N machines" in the card's machine list (already rendered for groups).
- **Fallback when evidence is missing** (a window already reset and not observed again, one machine reporting only a window the
  other lacks, stale readings): no merge, rows stay separate. Never merge on a guess.
- **Sticky, so it does not flicker at the reset**: the window remembers a learned cluster (key `tool` + sorted machine ids, in the
  browser's local storage) and keeps it until a newer pair of readings contradicts it (reset instants differ by more than 5 s on a
  window both report as fresh). The sticky memory is a display cache, never sent anywhere.
- **The owner's word wins**: a machine with an explicit group for that kind is never auto-merged into another group; two machines in
  different explicit groups are never merged; the explicit group keeps its card. An owner who sees a wrong merge can name groups (the
  existing signed flow), which splits it.
- **No effect outside the owner's own Usage display**: project views, route advice, quota chips and `quota_changed` notices keep
  using owner groups only (ADR-0156 decision 3 stays true for routing: "two machines are in one group only because the owner said
  so"). Twin folding is a presentation of the owner's own readings, to the owner.

False-merge risk: two different logins whose window boundaries coincide within 5 s **and** whose percentages agree within 5 points
while observed within 2 minutes. For a 7-day window the chance of a coincidence inside 5 s is about 1 in 120 000 per pair; requiring
the percentage test as well makes it smaller. If it happened, the harm is one hidden row showing a number that agrees with the other
within 5 points; the owner can split it with a group.

### Where the logic lives
One pure function over `QuotaObs[]` (+ groups) in `apps/web/src/net/quotaPlans.ts` (`plansOf` calls it), tested without I/O. The TUI
needs the same rule once in `agora-tui/src/usage.rs` (it has its own classify), plus golden cases shared as JSON so both agree. Nothing
in `agora-core`, node, hub or protocol.

## 4. Optional step 3, only if the maintainer wants certainty for Claude: login identity

If "readings agree" is not enough, the one identity that already exists is ADR-0149's `claude auth status` email, which the owner's
window can already fetch with a signed request. The window (not the hub) compares the emails of the machines it asked and folds rows.
Nothing new is stored at the hub, nothing new crosses the wire; the emails stay in window memory like ADR-0149 says. Limits: Claude
only, default login only (a named account's readings are `mixed`), costs one signed request per machine per refresh, and it asserts
"this login" for readings whose provenance ADR-0149 decision 4 says cannot be proven (a running session can use another login). I
would not build it before step 1 shows what is still wrong.

## 5. The hashed-identity design the card asked me to examine (for agent-246's attacker read)

A node could send `account_ref = HMAC-SHA256(K, "agora-quota-identity-v1" || kind || canonical_identity)[0..16]` as a new optional
field (`AgentQuotaObserved` field 8) and the hub/window merges equal refs. Problems found, in order of weight:
1. **Low-entropy input.** An email is guessable. Whoever holds K can test "is alice@corp.com on this machine" by hashing. If K is a
   hub-wide salt, the hub operator (not always the node's owner; ADR-0020 says the hub is not trusted to widen node policy) can confirm
   any email on any member's machine. A per-node K cannot be compared across machines. A per-owner K needs a new signed key
   distribution to the owner's nodes: heavy, and every node holding K can test emails against refs it sees.
2. **Stable across machines needs a shared secret**, which is exactly what makes (1) bite. Truncation does not help against a guess.
3. **Provenance.** The ref says which login the node *probed*, not which login produced a given reading (ADR-0149 decision 4).
4. **Coverage.** Claude only (section 2). Codex/Antigravity would need a credential read that ADR-0091/0149 forbid.
5. **Schema.** New field, ADR-0091 amendment of its "no account id" allow-list rule (a hash of an account id is still an account
   identifier for privacy purposes), golden fixtures, capability, maintainer OK. Section 3 needs none of this.
Recommendation: do not build it. If it is wanted anyway, use section 4 (window-side compare), not a field on the wire.

## 6. Schema / ADR impact

- Section 3 (recommended): **no schema or protocol change.** It changes only presentation of readings the owner's window already has.
  It does touch the *wording* of an accepted ADR (ADR-0156 "Agora never derives a group"): add a short **ADR-0156 Amendment (Proposed)**
  stating that this rule is about routes and project views and that the owner's own Usage display may fold readings that agree
  (twin rule above), with no effect on routes, advice, notices or what any project sees. Needs the maintainer's OK before code.
- Section 4: no schema (uses ADR-0149's request); an ADR-0149 amendment (Proposed) for "the window compares and folds".
- Section 5: schema + ADR-0091 amendment; not recommended.

## 7. Build plan if the maintainer says yes to section 3 (small, web + TUI)

1. ADR-0156 Amendment (Proposed) -> maintainer decision. (docs only)
2. `plansOf`: twin clusters + sticky memory + owner-group precedence; red tests first: four machines one login -> one plan; two logins
   -> two plans; team seats (different resets) -> separate; contradicting percentages -> separate; single-window kinds; reset and
   come back (sticky); explicit groups win. Card text "also on ..." from the existing machine list.
3. TUI rule + shared golden cases; gallery/visual baselines for the Usage place; locales if a hint line is added (en + tr, `cargo
   test -p agora-i18n`); changelog fragment.
4. Gates: tsc, `tsc -p plugins`, vitest, build budget, Docker visual 26 exact (Usage screens), agora-tui tests, fmt, clippy, check-docs.

## 8. Decisions needed from the maintainer

1. Accept "readings agree" as the generic way to fold one login's rows in the owner's Usage display (recommended), with the thresholds
   above (5 s reset match, 5 points / 2 minutes)? Or require the owner's explicit group only (today)?
2. If yes: ADR-0156 Amendment as described (display only; routes/advice/project views keep owner groups only)?
3. Add a one-click "These are one account" suggestion that writes the signed group for what twin detection found (so routing and
   project views benefit too)? That would write an owner-signed word, so it stays the owner's statement; costs one UI element.
4. Claude email comparison (section 4): later or never?

## 9. Checked on real data (the maintainer's four machines, last 48 h)

Method: read-only copy-free query of the hub's own event store (`hub.db`, opened `mode=ro`), selecting only `AgentQuotaObserved`
(Event arm 67) rows and decoding its seven fields (machine id, tool, window, percent, reset instant, source, observed time). Nothing
else was read; no provider, credential, binary or agent was run. 5 933 readings from blackview (BV), gmktec (GM), the Mac, WHITE (WH).
The script and the raw numbers are not kept (numbers and machine ids only).
Pairing: for every reading of one machine, the nearest reading of the other within 2 minutes of observation time.

| tool / window | machine pairs | pairs | reset instants differ (max) | percent differs (max) |
|---|---|---|---|---|
| codex seven_day | all 6 pairs of BV GM MAC WH | 98 .. 1 241 each | **3 s** (median 0-1 s; values 01:21:10..13 for one window) | 2 |
| antigravity seven_day | all 6 | 42 .. 90 each | **0 s** (one instant, 12-20 01:59:48, on all four) | 1 |
| antigravity five_hour, both readings > 0 % | all 6 | 671 together | **0 s** | 3 |
| antigravity five_hour, any (idle ones included) | all 6 | 78 .. 191 each | up to 97 s: **idle windows roll** (`now + 5 h`) | 3 |
| claude-code (five_hour, seven_day) | BV vs GM | none within 2 min | days apart (see below) | n/a |

- **Same login does carry the same reset instant to the second**, on every kind that has a second machine: Antigravity exactly,
  Codex within 3 s (a 1-3 s jitter of the node's file read), at every pair of the four machines. So the twin rule holds on all three
  kinds' real readings; the 5 s tolerance has margin (max 3) and the percent contradiction limit of 5 points has margin (max 3).
- **Idle windows are not evidence** (above): 124 of 139 idle Antigravity five-hour readings have `reset = observed + 300 min`. Without
  the evidence-window rule two idle different logins would look identical. The rule in section 3 includes it; every pair above that
  uses only evidence windows has a reset difference of 0 s (Antigravity) or at most 3 s (Codex).
- **Different logins we have:** Claude Code on blackview and on gmktec are two different logins. Their reset instants differ by days
  (seven_day 12-20 05:00 vs 12-17 17:00; five_hour 09:30 vs 18:50 on adjacent days) and their percent differs (64 vs 39-45), so the
  twin rule does **not** merge them (no false merge). Caveat: the two never reported within 2 minutes of each other in these 48 h, so
  the percent contradiction test was not exercised on them; the reset test alone separates them. No other pair of different logins
  exists in the data (Antigravity and Codex are one login on all four machines), so there is no second false-merge sample; the
  chance estimate in section 3 stays an estimate.
- Earlier readings are consistent too: WHITE's Codex window of 12-13/14 ended 12-19 06:05:18, the same instant GM and the Mac
  reported in that period (the window moved on later for all four together).
- Not verified: whether Codex `limit_id` is account-wide (would give Codex an identity without a credential read); readings for a
  login that signs in to a *named* Agora account (`mixed` readings), because none of these machines uses one.


## 10. Revision after agent-246's attacker read (supersedes the auto-fold of section 3)

agent-246 (read-only, m-...901) found, and I agree: (1) hashed `account_ref` stays off the wire (section 5 stands, with their extra points:
equal refs link even for a hub without the key; ADR-0149's signed request proves what a local CLI said, not which login produced a
reading); (2) the section 3 auto-fold is **not approved**: connected components amplify bad data (A~B and B~C do not give A~C or a shared
current window), "sticky" can preserve a false cluster, my 1-in-120 000 figure assumed a reset-time distribution I did not establish
(withdrawn; the real data only shows same login => same instant, it cannot bound false merges), a lying or stale node can steer the
owner's view, picking the freshest value per window from inconsistent sources can show wrong capacity or reset time, and the
3-point bound does not describe the displayed cluster; (3) signed groups stay the only common-account grouping.

### Finding that explains the complaint: the existing merge is gated off
`QuotaGroupSet/Clear` are answered by a machine **only while its own policy key `quota.share_to_projects` is on (default off)**,
otherwise `protocol.capability_missing`; the hub records a group word only when the machine answered ok. So with default policy an owner
**cannot** create a group at all (`agora quota show` on this hub: "No machine has taken a plan limit group from you yet."). The one
mechanism that dedups today is bound to the project-sharing policy, which a person who only wants a tidy Usage page has no reason to turn on.

### Options now (all need the maintainer; none is built)
- **A. Suggest, owner confirms, display-only (my recommendation).** The window detects *similar readings* with the evidence rule of
  section 3 (anchored non-idle windows, reset <= 5 s, percent contradiction <= 5 points; data in section 9) and shows a quiet line under
  the machine cards: "Codex on blackview, gmktec and Mac report the same plan limits. Show as one account?" The owner's yes is an
  **owner statement**, stored as one new per-user synced setting (`usage_accounts`: per tool, the machine-id sets the owner called one
  account; opaque `UserSettings` value, ADR-0113 decision 6, which needs one line in the hub's `user_settings::known_key` list and no
  protocol/schema change, no node change, no policy gate). The Usage place folds a set into one card only for **that** owner statement
  and only while **every** pair in the set still has fresh, overlapping, agreeing evidence; on staleness, loss or contradiction the
  card falls apart into per-machine cards with a small "readings differ" note, never silently stale. Each machine's row, source and age
  stay visible on expansion ("also on ..."). Nothing about it reaches routes, advice, chips, notices, project views or any other person.
  This keeps agent-246's rule (the owner's statement groups; readings only suggest), needs no `quota.share_to_projects`, and gives the
  maintainer one click per kind instead of four identical cards.
- **B. Decouple the signed group from the project-sharing policy.** Let a machine accept group words for the owner's own Usage display
  without turning on sharing to projects. Touches node policy semantics of ADR-0156 (and the hub/CLI), larger, and the group word keeps
  its routing meaning, so it must stay behind the owner's explicit command. More faithful to "groups are the only grouping", but the
  biggest change.
- **C. Do nothing but tell the owner**: a hint in Usage ("machines X and Y report the same limits; name a group to show them as one")
  that explains the group needs the machine's sharing policy. Smallest; keeps four cards until the owner acts.
- **D (rejected):** hashed `account_ref` on the wire; auto-fold from readings alone.

### Decisions for the maintainer (replaces section 8)
1. Which of A, B, C? (Recommendation: A; B only if "groups are the one grouping" must stay literal.)
2. If A: confirm the new per-user setting `usage_accounts` (hub allow-list line, ADR-0113 note, ADR-0156 amendment (Proposed) that
   says "the owner's display may fold machines the owner called one account; routes, advice, chips, notices, project views keep signed
   groups only").
3. Evidence thresholds for the suggestion (reset <= 5 s; percent <= 5 points within 2 min; idle windows excluded), data in section 9.
4. Claude email comparison (section 4): later or never.

### If A is chosen: build outline (after the ADR)
`usageAccounts.ts` (codec + keyed sync like `agentNamesSync.ts`), a pure `similarReadings(obs, now)` (all-pairs clique, evidence windows,
no sticky), `plansOf` taking the owner's sets, the suggestion line and card expansion in `Quota.tsx`/the Usage place (en + tr, visual
baselines), hub `known_key` + test, TUI unchanged (it shows per-machine rows; the owner statement is a web setting). Red tests first:
four machines one login -> suggestion appears; owner says yes -> one card; one machine's reading goes stale -> card splits with note;
two logins -> no suggestion; idle windows give no suggestion; hostile/contradicting reading -> splits; nothing leaves the window.


## 11. agent-42's node-side facts (d4624f00c) and ADR-0165, which my first pass missed

Read: `docs/reviews/2026-12-17-quota-account-identity-facts.md` (key paths and shapes only, one machine, no values) and
`docs/adr/0165-match-subscription-accounts-across-machines.md`.

**ADR-0165 already exists** (Proposed, t-5514, **deferred 2026-12-13** by the maintainer: "owner-named groups stay in use; revisit when a
provider exposes a supported, stable account id tied to the run; the matching design and its schema await approval"). Its design is the
hashed-identity route: owner opts in, provisions a random 256-bit secret out of band on each participating machine, HMAC-SHA-256 over
provider + stable account id (+ plan scope), an additive capability and a separate account-attributed observation, owner-scoped,
bounded live hub table (<= 7 days), generations and withdrawal; matches are a display hint, never routing. Section 5 of this note
re-derived its main weakness (a shared secret lets any participating machine test guesses) and ADR-0165's threat model already says
so. Tonight's request is therefore "un-defer ADR-0165", not a new idea. Corrections to my section 2 and 5 from the measured facts:

| kind | identity found | run-bound | source kind | verdict against ADR-0165 d1 ("supported output, run-bound, no credential-file probing") |
|---|---|---|---|---|
| codex | `session_meta.payload.creator_account_id` (UUID; = the login's `tokens.account_id` on 135/135 rollouts that have it, 26 of 161 lack it) | **yes, per session** | rollout file the node already reads (undocumented) | the only kind that meets d1 today, with a caveat: it is the ChatGPT **workspace**; a Team/Business workspace is shared by its members, so per-person limits would be merged wrongly (unchecked) |
| claude-code | supported command gives `orgId` + `email`; account UUID only in the undocumented state file / credential file | no | supported command (org only) | `orgId` is an organisation (several people on Team): too coarse; account UUID needs a state-file read: no |
| antigravity | only `id_token_email`, in its OAuth credential file; `agy usage --json` carries no identity | no | credential file | no safe source |

Consequences for this note:
1. **Section 5's blanket "never" is too strong for UUID identities.** The guessing attack applies to emails; a random UUID
   (`creator_account_id`) cannot be dictionary-tested, so for Codex only linkability remains (equal values reveal "same account", which
   is the feature, inside the owner's own deployment). Emails (Claude, agy) stay a no.
2. **No single identity covers all three kinds**; an ADR-0165 build would cover Codex only (Claude: org too coarse; agy: nothing).
   The maintainer's three examples are Claude, Codex and Antigravity, so only the reading-based evidence (sections 3, 9, 10) reaches all
   three today.
3. **Evidence and identity combine well:** for Codex, an identity match proposes a group and agreeing readings (reset <= 5 s) verify it;
   a Team workspace with per-person limits fails the readings test, which catches exactly the case `creator_account_id` gets wrong.
4. `acct-` ids stay node-local random; a default-login reading is not tied to a run (ADR-0165 d1: "the current login cannot establish
   provenance"), which is why every identity route needs a per-reading association step the node does not have today.

### Recommended staging (replaces the "A/B/C" choice in section 10 where they differ)
1. **Now (option A, section 10):** suggestion from agreeing readings + owner confirmation, display-only, per-user setting. Covers all
   three kinds, needs no schema or provider identity. This answers tonight's complaint without reopening ADR-0165.
2. **Later, only if the maintainer wants automatic matching:** un-defer ADR-0165 **for Codex first** (its `creator_account_id` is the one
   run-bound, non-credential id found), keep Claude and agy on step 1, and decide the secret provisioning and retention questions
   ADR-0165 lists. That needs the maintainer's schema OK; I would not start it before he answers.
3. **Open questions that need a real second machine or a real person:** does the same Codex account give the same
   `creator_account_id` on a second machine (expected yes; compare with a keyed hash under a one-off key, as agent-42 proposes, never
   by printing values); are Codex Team limits per person or per workspace; is the Claude status line free of any account field.
